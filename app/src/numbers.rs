//! Sums for all time. The mouse counts by itself since it got power, so what happens while this
//! program is closed is not lost. ../DAREU/docs/sensor.md describes the counters.

use crate::mouse::Layer;
use std::path::Path;

/// Five layers with six counts each, then how often each layer was switched on, then the distance
/// in micrometers, raw contact changes of the wheel and those that passed the filter.
pub const COUNTERS: usize = 38;
const NARROW: usize = 35; // these wrap at 16 bits, the others at 32
const DISTANCE: usize = 35;
const FLIPS: usize = 36;
const CHANGES: usize = 37;
pub type Counters = [u32; COUNTERS];

#[derive(Clone, Copy)]
pub enum Use {
    Left,
    Right,
    Middle,
    NotchUp,
    NotchDown,
    Dpi,
}

#[derive(Clone)]
pub struct Numbers {
    pub since: String,
    /// Marks the counters in the mouse that `last` belongs to. The mouse forgets it without power.
    tag: u32,
    last: Counters,
    totals: [u64; COUNTERS],
}

impl Numbers {
    pub fn new(today: String) -> Self {
        Self { since: today, tag: 0, last: [0; COUNTERS], totals: [0; COUNTERS] }
    }

    /// Adds what happened since the last look. Returns a new tag if the mouse started over. Keep the
    /// result only once the mouse has taken that tag: then no crash in between can lose a count or
    /// add it twice, because a file with another tag makes the mouse's counters count in full.
    pub fn take(&mut self, tag: u32, now: &Counters) -> Option<u32> {
        let fresh = tag == 0 || tag != self.tag;
        if fresh {
            self.last = [0; COUNTERS];
            let clock = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default();
            self.tag = (clock.as_nanos() as u32 ^ self.tag.rotate_left(7)) | 1;
        }
        for k in 0..COUNTERS {
            let more = now[k].wrapping_sub(self.last[k]);
            self.totals[k] += if k < NARROW { more & 0xffff } else { more } as u64;
        }
        self.last = *now;
        fresh.then_some(self.tag)
    }

    pub fn used(&self, layer: Layer, what: Use) -> u64 {
        self.totals[layer as usize * 6 + what as usize]
    }

    pub fn used_anywhere(&self, what: Use) -> u64 {
        (0..5).map(|layer| self.totals[layer * 6 + what as usize]).sum()
    }

    pub fn switched_on(&self, layer: Layer) -> u64 {
        self.totals[30 + layer as usize]
    }

    pub fn meters(&self) -> f64 {
        self.totals[DISTANCE] as f64 / 1e6
    }

    pub fn notches(&self) -> u64 {
        self.used_anywhere(Use::NotchUp) + self.used_anywhere(Use::NotchDown)
    }

    /// Contact changes that the filter removed, for each notch. A new wheel has nearly none.
    pub fn flicker(&self) -> Option<f64> {
        let removed = self.totals[FLIPS].saturating_sub(self.totals[CHANGES]);
        let notches = self.totals[CHANGES] as f64 / 2.0;
        (notches >= 1.0).then(|| removed as f64 / notches)
    }

    pub fn write(&self) -> String {
        let list = |numbers: &mut dyn Iterator<Item = u64>| {
            numbers.map(|number| number.to_string()).collect::<Vec<_>>().join(" ")
        };
        format!(
            "OptoMouse numbers 1\nsince {}\ntag {}\nlast {}\ntotals {}\n",
            self.since,
            self.tag,
            list(&mut self.last.iter().map(|&number| number as u64)),
            list(&mut self.totals.iter().copied()),
        )
    }

    pub fn read(text: &str) -> Option<Self> {
        fn list<T: std::str::FromStr>(line: &str) -> Option<[T; COUNTERS]> {
            let numbers: Result<Vec<T>, _> = line.split(' ').map(str::parse).collect();
            numbers.ok()?.try_into().ok()
        }
        let mut lines = text.lines();
        if lines.next()? != "OptoMouse numbers 1" {
            return None;
        }
        Some(Self {
            since: lines.next()?.strip_prefix("since ")?.to_owned(),
            tag: lines.next()?.strip_prefix("tag ")?.parse().ok()?,
            last: list(lines.next()?.strip_prefix("last ")?)?,
            totals: list(lines.next()?.strip_prefix("totals ")?)?,
        })
    }

    pub fn load(path: &Path, today: String) -> std::io::Result<Self> {
        let text = match std::fs::read_to_string(path) {
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Self::new(today)),
            text => text?,
        };
        if let Some(numbers) = Self::read(&text) {
            return Ok(numbers);
        }
        std::fs::rename(path, path.with_extension("unreadable"))?;
        Ok(Self::new(today))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counts_go_on_wrap_and_start_over() {
        let mut numbers = Numbers::new("2026-12-15".into());
        let mut mouse = [0; COUNTERS];
        (mouse[0], mouse[DISTANCE]) = (65_530, u32::MAX - 5);
        let tag = numbers.take(0, &mouse).expect("a mouse without a tag gets one");
        assert_ne!(tag, 0);
        (mouse[0], mouse[DISTANCE]) = (4, 10);
        assert_eq!(numbers.take(tag, &mouse), None);
        assert_eq!(numbers.used(Layer::None, Use::Left), 65_540);
        assert_eq!(numbers.totals[DISTANCE], u32::MAX as u64 - 5 + 16);

        // The program ends without saving and starts again: the saved state catches up.
        let mut again = Numbers::read(&numbers.write()).unwrap();
        mouse[0] = 9;
        numbers.take(tag, &mouse);
        again.take(tag, &mouse);
        assert_eq!(again.totals, numbers.totals);

        // The mouse was unplugged, and the program crashed after tagging it but before saving.
        let mut crashed = Numbers::read(&numbers.write()).unwrap();
        let after = [2; COUNTERS];
        let new_tag = crashed.clone().take(0, &after).unwrap();
        crashed.take(new_tag, &after);
        assert_eq!(crashed.used(Layer::None, Use::Left), 65_547);

        // The mouse was unplugged.
        let mut mouse = [0; COUNTERS];
        mouse[6 + Use::NotchDown as usize] = 3;
        let other = numbers.take(0, &mouse).unwrap();
        assert_ne!(other, tag);
        assert_eq!((numbers.used(Layer::None, Use::Left), numbers.used(Layer::Tabs, Use::NotchDown)), (65_545, 3));
        assert_eq!(numbers.notches(), 3);
    }

    #[test]
    fn flicker_needs_notches() {
        let mut numbers = Numbers::new(String::new());
        assert_eq!(numbers.flicker(), None);
        let mut mouse = [0; COUNTERS];
        (mouse[FLIPS], mouse[CHANGES]) = (260, 200);
        numbers.take(0, &mouse);
        assert_eq!(numbers.flicker(), Some(0.6));
    }

    #[test]
    fn damaged_files_are_refused() {
        let text = Numbers::new("2026-12-15".into()).write();
        assert!(Numbers::read(&text).is_some());
        assert!(Numbers::read(&text[..text.len() - 10]).is_none());
        assert!(Numbers::read("").is_none());
    }
}
