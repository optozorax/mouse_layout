//! Follows the pointer for the screen map. Windows passes on every report of this mouse, also
//! while other windows are in front, without delaying it on its way. Only positions are kept.

use crate::numbers::Numbers;
use crate::screen_map::{replace, ScreenMap};
use std::cell::RefCell;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use windows::core::w;
use windows::Win32::Foundation::{HANDLE, HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::SystemInformation::GetLocalTime;
use windows::Win32::UI::HiDpi::{SetThreadDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2};
use windows::Win32::UI::Input::{
    GetRawInputData, GetRawInputDeviceInfoW, RegisterRawInputDevices, HRAWINPUT, RAWINPUT, RAWINPUTDEVICE,
    RAWINPUTHEADER, RIDEV_INPUTSINK, RIDI_DEVICENAME, RID_INPUT,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DispatchMessageW, GetCursorPos, GetMessageW, GetSystemMetrics, RegisterClassW,
    SetTimer, MSG, SM_CXSCREEN, SM_CYSCREEN, WINDOW_EX_STYLE, WM_DISPLAYCHANGE, WM_ENDSESSION, WM_INPUT, WM_TIMER,
    WNDCLASSW, WS_POPUP,
};

const DEVICE: &str = "VID_260D&PID_1059";
const SAVE_EVERY_MS: u32 = 60 * 60 * 1000;
/// Presses in a raw report: left, right, wheel button, back, forward.
const PRESSES: [u16; 5] = [0x0001, 0x0004, 0x0010, 0x0040, 0x0100];

/// Everything that is kept for all time, in %LOCALAPPDATA%\OptoMouse.
pub struct Store {
    folder: PathBuf,
    /// Started for a test beside the real program, with data of its own in OPTOMOUSE_DATA. It may
    /// look at the mouse but not announce itself or tag the counters, which the real one relies on.
    pub visiting: bool,
    pub map: Mutex<ScreenMap>,
    pub numbers: Mutex<Numbers>,
    /// What went wrong with the files, for the Statistics page.
    pub problem: Mutex<String>,
}

fn screen() -> (usize, usize) {
    // SAFETY: plain queries. With this awareness sizes and positions are real pixels, whatever the
    // scaling is.
    unsafe {
        SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        (GetSystemMetrics(SM_CXSCREEN).max(1) as usize, GetSystemMetrics(SM_CYSCREEN).max(1) as usize)
    }
}

pub fn today() -> String {
    // SAFETY: a plain query.
    let now = unsafe { GetLocalTime() };
    format!("{:04}-{:02}-{:02}", now.wYear, now.wMonth, now.wDay)
}

impl Store {
    pub fn open() -> Result<Self, String> {
        let other = std::env::var_os("OPTOMOUSE_DATA");
        let visiting = other.is_some();
        let folder = match other {
            Some(folder) => PathBuf::from(folder),
            None => PathBuf::from(std::env::var_os("LOCALAPPDATA").ok_or("No folder for data")?).join("OptoMouse"),
        };
        let words = |error: std::io::Error| format!("The statistics cannot be read: {error}");
        std::fs::create_dir_all(&folder).map_err(words)?;
        let (width, height) = screen();
        let map = ScreenMap::load(&Self::map_file(&folder, width, height), width, height).map_err(words)?;
        let numbers = Numbers::load(&folder.join("numbers.txt"), today()).map_err(words)?;
        Ok(Self { folder, visiting, map: Mutex::new(map), numbers: Mutex::new(numbers), problem: Mutex::default() })
    }

    fn map_file(folder: &std::path::Path, width: usize, height: usize) -> PathBuf {
        folder.join(format!("screen-{width}x{height}.map"))
    }

    pub fn save_numbers(&self) -> Result<(), String> {
        let text = self.numbers.lock().unwrap().write();
        replace(&self.folder.join("numbers.txt"), text.as_bytes())
            .map_err(|error| format!("The statistics were not saved: {error}"))
    }

    pub fn save(&self) {
        let map = {
            let mut map = self.map.lock().unwrap();
            let path = Self::map_file(&self.folder, map.width, map.height);
            map.save(&path).map_err(|error| format!("The screen map was not saved: {error}"))
        };
        *self.problem.lock().unwrap() = self.save_numbers().and(map).err().unwrap_or_default();
    }

    /// Another resolution has a map of its own.
    fn screen_changed(&self) {
        let (width, height) = screen();
        let mut map = self.map.lock().unwrap();
        if (map.width, map.height) == (width, height) {
            return;
        }
        let before = Self::map_file(&self.folder, map.width, map.height);
        let saved = map.save(&before);
        let other = saved.and_then(|()| ScreenMap::load(&Self::map_file(&self.folder, width, height), width, height));
        match other {
            Ok(other) => *map = other,
            Err(error) => *self.problem.lock().unwrap() = format!("The screen map was not changed: {error}"),
        }
    }
}

/// Turns reports and positions into lines on the map.
#[derive(Default)]
struct Tracker {
    at: Option<(i32, i32)>,
    moved: i32,
}

impl Tracker {
    /// `moved` is what the mouse itself reported. Programs also put the pointer somewhere else,
    /// and that is no path.
    fn report(&mut self, map: &mut ScreenMap, moved: (i32, i32), presses: u16, place: (i32, i32)) {
        let distance = moved.0.abs() + moved.1.abs();
        let reach = 64 + 16 * (distance + self.moved);
        self.moved = distance;
        if self.at != Some(place) {
            match self.at {
                Some(at) if (place.0 - at.0).abs().max((place.1 - at.1).abs()) <= reach => map.line(at, place),
                _ => map.pass(place),
            }
            self.at = Some(place);
        }
        for (button, flag) in PRESSES.iter().enumerate() {
            if presses & flag != 0 {
                map.click(place, button as u8);
            }
        }
    }
}

struct Recorder {
    store: Arc<Store>,
    paused: Arc<AtomicBool>,
    tracker: Tracker,
    /// Whether a device handle is our mouse.
    ours: HashMap<isize, bool>,
}

thread_local! {
    static RECORDER: RefCell<Option<Recorder>> = const { RefCell::new(None) };
}

fn is_ours(device: HANDLE) -> bool {
    let mut name = [0u16; 260];
    let mut length = name.len() as u32;
    // SAFETY: the buffer has the length that is passed along.
    let written =
        unsafe { GetRawInputDeviceInfoW(Some(device), RIDI_DEVICENAME, Some(name.as_mut_ptr().cast()), &mut length) };
    let written = if written == u32::MAX { 0 } else { written as usize };
    String::from_utf16_lossy(&name[..written.min(name.len())]).to_uppercase().contains(DEVICE)
}

impl Recorder {
    fn input(&mut self, handle: HRAWINPUT) {
        let mut data = RAWINPUT::default();
        let mut size = size_of::<RAWINPUT>() as u32;
        let mut place = POINT::default();
        // SAFETY: only mice are registered, and their reports fit into RAWINPUT. The size is passed.
        let (read, known) = unsafe {
            let target = Some((&raw mut data).cast());
            (
                GetRawInputData(handle, RID_INPUT, target, &mut size, size_of::<RAWINPUTHEADER>() as u32),
                GetCursorPos(&mut place),
            )
        };
        let device = data.header.hDevice;
        if read == u32::MAX || known.is_err() || device.0.is_null() {
            return;
        }
        if !*self.ours.entry(device.0 as isize).or_insert_with(|| is_ours(device)) {
            return;
        }
        if self.paused.load(Ordering::Relaxed) {
            self.tracker = Tracker::default();
            return;
        }
        // SAFETY: the reports of mice fill this part of the union.
        let (mouse, presses) = unsafe { (data.data.mouse, data.data.mouse.Anonymous.Anonymous.usButtonFlags) };
        let mut map = self.store.map.lock().unwrap();
        self.tracker.report(&mut map, (mouse.lLastX, mouse.lLastY), presses, (place.x, place.y));
    }
}

unsafe extern "system" fn window_proc(window: HWND, message: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    RECORDER.with_borrow_mut(|recorder| {
        let Some(recorder) = recorder else { return };
        match message {
            WM_INPUT => recorder.input(HRAWINPUT(lparam.0 as *mut _)),
            WM_TIMER => recorder.store.save(),
            // Windows is about to end this program without asking it.
            WM_ENDSESSION if wparam.0 != 0 => recorder.store.save(),
            WM_DISPLAYCHANGE => recorder.store.screen_changed(),
            _ => {}
        }
    });
    // SAFETY: passes on what the system sent.
    unsafe { DefWindowProcW(window, message, wparam, lparam) }
}

/// Never returns. Nothing is recorded while `paused`.
pub fn run(store: Arc<Store>, paused: Arc<AtomicBool>) -> Result<(), String> {
    screen(); // sets this thread to real pixels
    let words = |error: windows::core::Error| format!("The pointer cannot be followed: {error}");
    RECORDER.set(Some(Recorder { store, paused, tracker: Tracker::default(), ours: HashMap::new() }));
    // SAFETY: static names, and the window lives on this thread, which serves its messages.
    unsafe {
        let module = GetModuleHandleW(None).map_err(words)?;
        let class = WNDCLASSW {
            lpfnWndProc: Some(window_proc),
            hInstance: module.into(),
            lpszClassName: w!("OptoMouse-recorder"),
            ..Default::default()
        };
        RegisterClassW(&class);
        // A hidden window of the ordinary kind: only those hear about the end of the session.
        let window = CreateWindowExW(
            WINDOW_EX_STYLE::default(),
            w!("OptoMouse-recorder"),
            w!("OptoMouse recorder"),
            WS_POPUP,
            0,
            0,
            0,
            0,
            None,
            None,
            Some(module.into()),
            None,
        )
        .map_err(words)?;
        let mice =
            RAWINPUTDEVICE { usUsagePage: 1, usUsage: 2, dwFlags: RIDEV_INPUTSINK, hwndTarget: window };
        RegisterRawInputDevices(&[mice], size_of::<RAWINPUTDEVICE>() as u32).map_err(words)?;
        SetTimer(Some(window), 1, SAVE_EVERY_MS, None);
        let mut message = MSG::default();
        while GetMessageW(&mut message, None, 0, 0).as_bool() {
            DispatchMessageW(&message);
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paths_but_no_leaps() {
        let mut map = ScreenMap::new(2000, 1000);
        let mut tracker = Tracker::default();
        tracker.report(&mut map, (5, 0), 0, (100, 100));
        assert_eq!(map.version, 1, "the first position is one pixel");
        tracker.report(&mut map, (30, 0), 0, (150, 100));
        assert_eq!(map.version, 51);
        tracker.report(&mut map, (1, 0), 0, (1900, 900)); // a program moved the pointer
        assert_eq!(map.version, 52);
        tracker.report(&mut map, (0, 0), 0x0001, (1900, 900));
        assert_eq!((map.version, map.clicks()), (53, 1));
        tracker.report(&mut map, (0, 0), 0x0002, (1900, 900)); // the release
        assert_eq!(map.version, 53);
    }

    #[test]
    fn the_screen_is_measured_in_real_pixels() {
        let (width, height) = screen();
        println!("{width}x{height}");
        assert!(width >= 800 && height >= 600);
    }
}
