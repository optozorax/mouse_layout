//! Puts open windows into the order of the taskbar. The taskbar shows names only, so each window's
//! program is matched by the names it may have there, and by what was seen before: when one of its
//! windows is in front, its button is the active one.

use crate::taskbar::Taskbar;
use std::collections::HashMap;
use std::path::Path;
use windows::core::{w, Interface, HSTRING, PCWSTR, PWSTR};
use windows::Win32::Foundation::{CloseHandle, FILETIME, HWND};
use windows::Win32::Storage::FileSystem::{GetFileVersionInfoSizeW, GetFileVersionInfoW, VerQueryValueW};
use windows::Win32::System::Com::{CoCreateInstance, IPersistFile, CLSCTX_INPROC_SERVER, STGM_READ};
use windows::Win32::System::Threading::{
    GetProcessTimes, OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows::Win32::UI::Shell::{IShellLinkW, ShellLink};
use windows::Win32::UI::WindowsAndMessaging::GetWindowThreadProcessId;

/// An open window as far as its place is concerned.
#[derive(Clone, Debug)]
pub struct Window {
    pub handle: isize,
    pub title: String,
    pub class: String,
    /// Path of the program in lower case.
    pub program: String,
    /// When the program was started.
    pub started: u64,
}

impl Window {
    pub fn new(window: HWND, title: String, class: String) -> Self {
        let (mut program, mut started) = (String::new(), 0);
        // SAFETY: plain queries. The handle is closed before the end of the block.
        unsafe {
            let mut process = 0;
            GetWindowThreadProcessId(window, Some(&mut process));
            if let Ok(handle) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, process) {
                let (mut buffer, mut length) = ([0_u16; 1024], 1024_u32);
                let name = PWSTR(buffer.as_mut_ptr());
                if QueryFullProcessImageNameW(handle, PROCESS_NAME_WIN32, name, &mut length).is_ok() {
                    program = String::from_utf16_lossy(&buffer[..length as usize]).to_lowercase();
                }
                let mut times = [FILETIME::default(); 4];
                let [created, exited, kernel, user] = &mut times;
                if GetProcessTimes(handle, created, exited, kernel, user).is_ok() {
                    started = (created.dwHighDateTime as u64) << 32 | created.dwLowDateTime as u64;
                }
                let _ = CloseHandle(handle);
            }
        }
        Self { handle: window.0 as isize, title, class, program, started }
    }
}

#[derive(Default)]
pub struct Order {
    /// Windows in the order in which they appeared. New ones go to the end of their group, as on
    /// the taskbar.
    seen: Vec<isize>,
    /// Program to its name on the taskbar, learned from the active button.
    learned: HashMap<String, String>,
    described: HashMap<String, String>,
    /// Target and name of the pinned shortcuts.
    pinned: Option<Vec<(String, String)>>,
}

impl Order {
    /// Sorts the windows from left to right. Programs that cannot be placed come last.
    pub fn sort(&mut self, windows: &mut [Window], bar: &Taskbar) {
        self.seen.retain(|seen| windows.iter().any(|window| window.handle == *seen));
        let mut new: Vec<&Window> = windows.iter().filter(|window| !self.seen.contains(&window.handle)).collect();
        new.sort_by_key(|window| window.started);
        self.seen.extend(new.iter().map(|window| window.handle));
        let places: HashMap<isize, usize> =
            windows.iter().map(|window| (window.handle, self.place(window, bar))).collect();
        windows.sort_by_key(|window| {
            let age = self.seen.iter().position(|seen| *seen == window.handle);
            (places[&window.handle], age)
        });
    }

    /// Remembers the button that is active while this window is in front.
    pub fn learn(&mut self, window: &Window, bar: &Taskbar) {
        if let (Some(active), false) = (bar.active, window.program.is_empty()) {
            self.learned.insert(key(window), bar.programs[active].clone());
        }
    }

    fn place(&mut self, window: &Window, bar: &Taskbar) -> usize {
        let names = self.names(window);
        let find = |fits: &dyn Fn(&str, &str) -> bool| {
            names.iter().find_map(|name| bar.programs.iter().position(|program| fits(program, name)))
        };
        // "Telegram" on the taskbar is "Telegram Desktop" in its file.
        find(&|program, name| program.eq_ignore_ascii_case(name))
            .or_else(|| find(&|program, name| name.to_lowercase().starts_with(&format!("{} ", program.to_lowercase()))))
            .unwrap_or(bar.programs.len())
    }

    /// The names that this window's button may have, the most certain first.
    fn names(&mut self, window: &Window) -> Vec<String> {
        let mut names: Vec<String> = self.learned.get(&key(window)).cloned().into_iter().collect();
        if window.class == "CabinetWClass" {
            names.push("File Explorer".into());
        }
        let pinned = self.pinned.get_or_insert_with(pinned_programs);
        names.extend(pinned.iter().filter(|(target, _)| *target == window.program).map(|(_, name)| name.clone()));
        if !window.program.is_empty() {
            let described = self.described.entry(window.program.clone());
            names.push(described.or_insert_with(|| description(&window.program)).clone());
            let stem = Path::new(&window.program).file_stem().unwrap_or_default();
            names.push(stem.to_string_lossy().into_owned());
        }
        names.push(window.title.clone()); // programs from the Store run inside a shared host
        names.retain(|name| !name.is_empty());
        names
    }
}

/// Store programs share one host, so there the title tells them apart.
fn key(window: &Window) -> String {
    if window.class == "ApplicationFrameWindow" { window.title.clone() } else { window.program.clone() }
}

/// The program's name for itself, from the version information in its file.
fn description(path: &str) -> String {
    let path = HSTRING::from(path);
    // SAFETY: the buffer is as large as Windows asked for, and the pointers that VerQueryValueW
    // returns point into it.
    unsafe {
        let size = GetFileVersionInfoSizeW(&path, None);
        let mut data = vec![0_u8; size as usize];
        if size == 0 || GetFileVersionInfoW(&path, None, size, data.as_mut_ptr().cast()).is_err() {
            return String::new();
        }
        let (mut value, mut length) = (std::ptr::null_mut(), 0);
        let found = VerQueryValueW(data.as_ptr().cast(), w!("\\VarFileInfo\\Translation"), &mut value, &mut length);
        if !found.as_bool() || length < 4 {
            return String::new();
        }
        let language = value.cast::<[u16; 2]>().read_unaligned();
        let query = format!("\\StringFileInfo\\{:04x}{:04x}\\FileDescription", language[0], language[1]);
        if !VerQueryValueW(data.as_ptr().cast(), &HSTRING::from(query), &mut value, &mut length).as_bool() || length == 0 {
            return String::new();
        }
        PCWSTR(value.cast()).to_string().unwrap_or_default()
    }
}

fn pinned_programs() -> Vec<(String, String)> {
    let folder = std::env::var_os("APPDATA")
        .map(|data| Path::new(&data).join(r"Microsoft\Internet Explorer\Quick Launch\User Pinned\TaskBar"));
    let files = folder.and_then(|folder| std::fs::read_dir(folder).ok()).into_iter().flatten().flatten();
    files
        .filter_map(|file| {
            let path = file.path();
            let name = path.file_stem()?.to_string_lossy().into_owned();
            let mut target = [0_u16; 1024];
            // SAFETY: COM objects that live in this block, and a buffer whose length is passed.
            unsafe {
                let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).ok()?;
                link.cast::<IPersistFile>().ok()?.Load(&HSTRING::from(path.as_path()), STGM_READ).ok()?;
                link.GetPath(&mut target, std::ptr::null_mut(), 0).ok()?;
            }
            let length = target.iter().position(|c| *c == 0)?;
            Some((String::from_utf16_lossy(&target[..length]).to_lowercase(), name))
        })
        .filter(|(target, _)| !target.is_empty())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn window(handle: isize, program: &str, started: u64) -> Window {
        Window { handle, title: format!("window {handle}"), class: String::new(), program: program.into(), started }
    }

    fn handles(windows: &[Window]) -> Vec<isize> {
        windows.iter().map(|window| window.handle).collect()
    }

    #[test]
    fn order_of_the_taskbar_then_age_then_learning() {
        let mut order = Order { pinned: Some(vec![(r"c:\w\wezterm-gui.exe".into(), "WezTerm".into())]), ..Order::default() };
        let mut bar = Taskbar { programs: ["Odd name", "WezTerm", "editor"].map(String::from).into(), active: None };
        let mut windows = vec![
            window(1, r"c:\e\editor.exe", 5),
            window(2, r"c:\w\wezterm-gui.exe", 9),
            window(3, r"c:\x\other.exe", 1),
            window(4, r"c:\w\wezterm-gui.exe", 7),
        ];
        order.sort(&mut windows, &bar);
        assert_eq!(handles(&windows), [4, 2, 1, 3]); // 3 has no known button
        bar.active = Some(0);
        order.learn(&window(3, r"c:\x\other.exe", 1), &bar);
        windows.push(window(5, r"c:\w\wezterm-gui.exe", 1)); // new here, although its program is old
        order.sort(&mut windows, &bar);
        assert_eq!(handles(&windows), [3, 4, 2, 5, 1]);
    }
}
