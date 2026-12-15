//! The USB side: one thread that owns the mouse, described in layout/README.md and
//! ../DAREU/docs/wheel.md. It announces this program once a second, so that the mouse hands the window
//! layer over, and passes settings both ways. It also collects the counters and live data.

use crate::live::Live;
use crate::numbers::{Counters, COUNTERS};
use crate::recorder::Store;
use crate::wheel_log::{Roll, WheelLog};
use hidapi::{HidApi, HidDevice};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const VENDOR: u16 = 0x260d;
const PRODUCT: u16 = 0x1059;
const CONFIG_INTERFACE: i32 = 2;

const WHEEL: u8 = 18;
const SETTINGS: u8 = 19;
const PRESENCE: u8 = 20;
const RECORDS_FOR: u8 = 16;
const VIDEO: u8 = 21;
const USES: u8 = 22;
const MORE_COUNTERS: u8 = 23;
// Packets that the mouse sends by itself.
const RECORDS: u8 = 0x90;
const CONTACT_LOG: u8 = 0x93;
const PICTURE: u8 = 0x95;
/// The mouse ends the video by itself this many seconds after the last request.
const VIDEO_SECONDS: u8 = 2;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Settings {
    pub cpi: u32,
    pub slow_cpi: u32,
    /// Milliseconds.
    pub smoothness: u8,
    /// Extra distance at full boost, in tenths of the normal one.
    pub boost: u8,
    /// Notches per second.
    pub start: u8,
    pub full: u8,
    /// Tens of milliseconds.
    pub inertia: u8,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Layer {
    #[default]
    None,
    Tabs,
    Windows,
    Both,
    Game,
}

#[derive(Clone, Debug, Default)]
pub struct State {
    pub connected: bool,
    /// Why not, in words for the user.
    pub problem: String,
    /// What the mouse uses now.
    pub settings: Option<Settings>,
    pub saved: bool,
    pub layer: Layer,
    pub cpi_in_use: u32,
    pub rolls: Vec<Roll>,
}

pub enum Command {
    Apply(Settings),
    Save,
    StartVideo,
}

/// What other threads share with the one that talks to the mouse.
#[derive(Default)]
pub struct Shared {
    pub state: Mutex<State>,
    /// The window layer works here, so the mouse may hand it over.
    pub ready: AtomicBool,
    /// Somebody looks at the window: follow the layer and the wheel.
    pub watched: AtomicBool,
    /// The Live page is open.
    pub live_page: AtomicBool,
    pub live: Mutex<Live>,
    /// The Statistics page is open: read the counters often.
    pub statistics_page: AtomicBool,
    /// Nothing is recorded in the layer for games.
    pub gaming: Arc<AtomicBool>,
    /// Windows are being switched. Cleared as soon as the layer button is up.
    pub switching: AtomicBool,
    pub quit: AtomicBool,
}

pub fn cpi_code(cpi: u32) -> u8 {
    (cpi.clamp(100, 12_000) / 50 - 1) as u8
}

fn cpi_value(code: u8) -> u32 {
    (code as u32 + 1) * 50
}

struct Link<'a> {
    device: HidDevice,
    log: WheelLog,
    shared: &'a Shared,
}

impl<'a> Link<'a> {
    fn open(shared: &'a Shared) -> Result<Self, String> {
        let api = HidApi::new().map_err(|error| error.to_string())?;
        let mut found = api.device_list().filter(|device| {
            device.vendor_id() == VENDOR
                && device.product_id() == PRODUCT
                && device.interface_number() == CONFIG_INTERFACE
        });
        let device = found.next().ok_or("The mouse is not connected")?;
        if found.next().is_some() {
            return Err("More than one A970 is connected".into());
        }
        let device = device.open_device(&api).map_err(|error| error.to_string())?;
        let mut link = Self { device, log: WheelLog::default(), shared };
        // An older firmware does not answer, and the stock one speaks another language.
        link.counters().map_err(|_| "This mouse needs the newest firmware".to_owned())?;
        Ok(link)
    }

    /// Reads one report. What the mouse sends by itself goes where it belongs.
    fn read(&mut self, timeout: Duration) -> Result<Option<[u8; 64]>, String> {
        let mut report = [0; 64];
        let length = self
            .device
            .read_timeout(&mut report, timeout.as_millis() as i32)
            .map_err(|error| error.to_string())?;
        if length != 64 || &report[..3] != b"PLY" {
            return Ok(None);
        }
        let live = || self.shared.live.lock().unwrap();
        match report[3] {
            RECORDS => live().add_records(&report),
            PICTURE => live().add_picture(&report),
            CONTACT_LOG => {
                live().add_contacts(&report);
                self.log.add(&report);
            }
            _ => {}
        }
        Ok(Some(report))
    }

    fn ask(&mut self, opcode: u8, data: &[u8]) -> Result<[u8; 64], String> {
        let mut report = [0; 65]; // the first byte is the report number
        report[1..5].copy_from_slice(&[b'P', b'L', b'Y', opcode]);
        report[5..5 + data.len()].copy_from_slice(data);
        self.device.write(&report).map_err(|error| error.to_string())?;
        let end = Instant::now() + Duration::from_millis(600);
        while Instant::now() < end {
            match self.read(Duration::from_millis(50))? {
                Some(answer) if answer[3] == opcode => return Ok(answer),
                _ => {}
            }
        }
        Err("The mouse did not answer".into())
    }

    fn settings(&mut self) -> Result<Settings, String> {
        let (wheel, rest) = (self.ask(WHEEL, &[0])?, self.ask(SETTINGS, &[0])?);
        Ok(Settings {
            cpi: cpi_value(rest[9]),
            slow_cpi: cpi_value(rest[10]),
            smoothness: wheel[13],
            boost: wheel[14],
            start: wheel[15],
            full: wheel[16],
            inertia: wheel[17],
        })
    }

    /// What the mouse counted since it got power, and the tag it was given.
    fn counters(&mut self) -> Result<(u32, Counters), String> {
        let (uses, more) = (self.ask(USES, &[])?, self.ask(MORE_COUNTERS, &[0; 4])?);
        let short = |data: &[u8; 64], at: usize| u16::from_le_bytes([data[at], data[at + 1]]) as u32;
        let long = |at: usize| u32::from_le_bytes(more[at..at + 4].try_into().unwrap());
        let mut counters = [0; COUNTERS];
        for (k, count) in counters.iter_mut().enumerate() {
            *count = match k {
                0..30 => short(&uses, 4 + 2 * k),
                30..35 => short(&more, 8 + 2 * (k - 30)),
                _ => long(20 + 4 * (k - 35)),
            };
        }
        Ok((long(4), counters))
    }

    /// Adds what the mouse counted to the sums.
    fn count(&mut self, store: &Store) -> Result<(), String> {
        if store.visiting {
            return Ok(());
        }
        let (tag, counters) = self.counters()?;
        let mut numbers = store.numbers.lock().unwrap().clone();
        if let Some(tag) = numbers.take(tag, &counters) {
            self.ask(MORE_COUNTERS, &tag.to_le_bytes())?;
        }
        *store.numbers.lock().unwrap() = numbers;
        Ok(())
    }

    fn apply(&mut self, s: &Settings) -> Result<(), String> {
        let period = if s.smoothness == 0 && s.inertia == 0 { 1 } else { 4 };
        self.ask(WHEEL, &[2, s.smoothness, s.boost, s.start, s.full, s.inertia, period])?;
        self.ask(SETTINGS, &[2, cpi_code(s.cpi), cpi_code(s.slow_cpi)])?;
        Ok(())
    }
}

fn layer_from(code: u8) -> Layer {
    match code {
        1 => Layer::Tabs,
        2 => Layer::Windows,
        3 => Layer::Both,
        4 => Layer::Game,
        _ => Layer::None,
    }
}

/// Serves one connected mouse until it is unplugged.
fn serve(
    link: &mut Link,
    shared: &Shared,
    store: &Store,
    commands: &Receiver<Command>,
    wake: &dyn Fn(),
) -> Result<(), String> {
    let settings = link.settings()?;
    {
        let mut state = shared.state.lock().unwrap();
        *state = State { connected: true, settings: Some(settings), ..State::default() };
    }
    let start = Instant::now();
    let (mut next_presence, mut next_look, mut next_log) = (start, start, start);
    let (mut next_count, mut next_records, mut next_video) = (start, start, start);
    let mut drawn = start;
    loop {
        let quit = shared.quit.load(Ordering::Relaxed);
        if quit {
            let _ = link.ask(VIDEO, &[0]);
            if !store.visiting {
                let _ = link.ask(PRESENCE, &[0]); // back to the mouse's own shortcuts at once
            }
            let _ = link.count(store);
            return Ok(());
        }
        // Only the newest of several waiting settings matters.
        let (mut newest, mut save, mut start_video) = (None, false, false);
        while let Ok(command) = commands.try_recv() {
            match command {
                Command::Apply(settings) => newest = Some(settings),
                Command::Save => save = true,
                Command::StartVideo => start_video = true,
            }
        }
        let changed = newest.is_some() || save;
        if let Some(settings) = newest {
            link.apply(&settings)?;
        }
        if save {
            link.ask(SETTINGS, &[1])?;
        }
        if changed {
            let settings = link.settings()?;
            shared.state.lock().unwrap().settings = Some(settings);
        }

        let now = Instant::now();
        let watched = shared.watched.load(Ordering::Relaxed);
        let live = watched && shared.live_page.load(Ordering::Relaxed);
        let switching = shared.switching.load(Ordering::Relaxed);
        let answer = if now >= next_presence && !store.visiting {
            next_presence = now + Duration::from_secs(1);
            let seconds = if shared.ready.load(Ordering::Relaxed) { 3 } else { 0 };
            Some(link.ask(PRESENCE, &[seconds])?)
        } else if changed || ((watched || switching) && now >= next_look) {
            Some(link.ask(SETTINGS, &[0])?)
        } else {
            None
        };
        if let Some(answer) = answer {
            next_look = now + Duration::from_millis(if switching { 40 } else { 100 });
            let layer = layer_from(answer[11]);
            if layer != Layer::Windows {
                shared.switching.store(false, Ordering::Relaxed);
            }
            shared.gaming.store(layer == Layer::Game, Ordering::Relaxed);
            let mut state = shared.state.lock().unwrap();
            let before = (state.layer, state.cpi_in_use, state.saved, state.rolls.len());
            state.layer = layer;
            state.cpi_in_use = cpi_value(answer[12]);
            shared.live.lock().unwrap().cpi = state.cpi_in_use;
            state.saved = answer[8] == 1;
            state.rolls = link.log.rolls.clone();
            let after = (state.layer, state.cpi_in_use, state.saved, state.rolls.len());
            drop(state);
            if watched && (changed || before != after) {
                wake();
            }
        }
        if watched && now >= next_log {
            next_log = now + Duration::from_secs(3);
            let pins = link.ask(WHEEL, &[1, 6])?[19] >> 2;
            link.log.start(pins);
        }
        if now >= next_count {
            let often = watched && shared.statistics_page.load(Ordering::Relaxed);
            next_count = now + Duration::from_millis(if often { 500 } else { 20_000 });
            link.count(store)?;
            if often {
                wake();
            }
        }
        if live && now >= next_records {
            next_records = now + Duration::from_secs(1);
            link.ask(RECORDS_FOR, &[3])?;
        }
        let video = shared.live.lock().unwrap().video;
        if live && start_video && !video {
            shared.live.lock().unwrap().start_video();
            let running = link.ask(VIDEO, &[VIDEO_SECONDS, 1])?[8] == 1;
            shared.live.lock().unwrap().video = running;
            next_video = now;
        } else if video && now >= next_video {
            // A button ends the video in the mouse. A renewal does not start it again.
            next_video = now + Duration::from_millis(250);
            let running = link.ask(VIDEO, &[if live { VIDEO_SECONDS } else { 0 }])?[8] == 1;
            shared.live.lock().unwrap().video = running;
        }
        let wait = Duration::from_millis(if watched || switching { 10 } else { 100 });
        let kind = link.read(wait)?.map_or(0, |report| report[3]);
        if kind == CONTACT_LOG {
            shared.state.lock().unwrap().rolls = link.log.rolls.clone();
        }
        let news = kind == CONTACT_LOG && watched || live && matches!(kind, RECORDS | PICTURE);
        if news && drawn.elapsed() > Duration::from_millis(12) {
            drawn = now;
            wake();
        }
    }
}

pub fn run(shared: Arc<Shared>, store: Arc<Store>, commands: Receiver<Command>, wake: impl Fn()) {
    while !shared.quit.load(Ordering::Relaxed) {
        let problem = match Link::open(&shared) {
            Ok(mut link) => serve(&mut link, &shared, &store, &commands, &wake)
                .err()
                .unwrap_or_default(),
            Err(problem) => problem,
        };
        shared.switching.store(false, Ordering::Relaxed);
        shared.gaming.store(false, Ordering::Relaxed);
        *shared.live.lock().unwrap() = Live::default();
        let mut state = shared.state.lock().unwrap();
        let news = state.connected || state.problem != problem;
        *state = State { problem, ..State::default() };
        drop(state);
        if news {
            wake();
        }
        for _ in 0..10 {
            if !shared.quit.load(Ordering::Relaxed) {
                std::thread::sleep(Duration::from_millis(100));
            }
        }
    }
}

pub fn send(commands: &Sender<Command>, command: Command) {
    let _ = commands.send(command);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cpi_codes_round_trip() {
        for cpi in [100, 400, 800, 1200, 1600, 2000, 3000, 12_000] {
            assert_eq!(cpi_value(cpi_code(cpi)), cpi);
        }
        assert_eq!(cpi_value(cpi_code(1234)), 1200);
        assert_eq!(cpi_value(cpi_code(7)), 100);
        assert_eq!(cpi_value(cpi_code(99_999)), 12_000);
    }

    /// With the mouse connected: cargo test -- --ignored
    /// Changes every setting, reads them back and restores them. Saves nothing.
    #[test]
    #[ignore]
    fn real_mouse_takes_settings() {
        let shared = Shared::default();
        let mut link = Link::open(&shared).unwrap();
        let saved = |link: &mut Link| link.ask(SETTINGS, &[0]).unwrap()[8];
        let (before, state) = (link.settings().unwrap(), saved(&mut link));
        let other = Settings { cpi: 1350, slow_cpi: 250, smoothness: 21, boost: 33, start: 41, full: 99, inertia: 17 };
        let result = link.apply(&other).and_then(|()| link.settings());
        link.apply(&before).unwrap();
        assert_eq!(result.unwrap(), other);
        assert_eq!(link.settings().unwrap(), before);
        assert_eq!(saved(&mut link), state);
        println!("restored {before:?}, saved state {state}");
    }
    /// With the mouse connected and in nobody's hand. Plays two seconds of video and ends it.
    #[test]
    #[ignore]
    fn real_mouse_sends_live_data() {
        let shared = Shared::default();
        let mut link = Link::open(&shared).unwrap();
        shared.live.lock().unwrap().cpi = link.settings().unwrap().cpi;
        let listen = |link: &mut Link, ms| {
            let end = Instant::now() + Duration::from_millis(ms);
            while Instant::now() < end {
                link.read(Duration::from_millis(10)).unwrap();
            }
        };
        link.ask(RECORDS_FOR, &[1]).unwrap();
        listen(&mut link, 900);
        let records = shared.live.lock().unwrap().records.len();
        shared.live.lock().unwrap().start_video();
        assert_eq!(link.ask(VIDEO, &[VIDEO_SECONDS, 1]).unwrap()[8], 1);
        listen(&mut link, 1500);
        assert_eq!(link.ask(VIDEO, &[0]).unwrap()[8], 0);
        let live = shared.live.lock().unwrap();
        let (number, pixels) = live.picture.clone().expect("a picture");
        println!("{records} records, picture {number}, {:?} per second", live.pictures_per_second());
        drop(live);
        assert!(records > 800 && number > 25 && pixels.iter().max() > pixels.iter().min());
        let (tag, counters) = link.counters().unwrap();
        println!("tag {tag:08x}, counters {counters:?}");
    }
}
