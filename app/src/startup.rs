//! Starting with Windows and running only once, as in OptoTracker.

use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use windows::core::{w, HSTRING};
use windows::Win32::Foundation::{GetLastError, ERROR_ALREADY_EXISTS, HANDLE};
use windows::Win32::System::Threading::{CreateEventW, CreateMutexW, SetEvent, WaitForSingleObject, INFINITE};
use windows::Win32::UI::WindowsAndMessaging::{MessageBoxW, MB_ICONERROR, MB_OK};

const RUN_KEY: &str = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run";
const NAME: &str = "OptoMouse";

/// %APPDATA%\OptoMouse\OptoMouse.exe. The copy there is what Windows starts, so the file that was
/// downloaded or built may be moved or deleted.
fn installed() -> Option<PathBuf> {
    Some(PathBuf::from(std::env::var_os("APPDATA")?).join(NAME).join("OptoMouse.exe"))
}

fn reg(arguments: &[&str]) -> bool {
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    Command::new("reg.exe")
        .creation_flags(CREATE_NO_WINDOW)
        .args(arguments)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|status| status.success())
}

pub fn enabled() -> bool {
    reg(&["query", RUN_KEY, "/v", NAME])
}

fn copy_to(target: &Path) -> Result<(), String> {
    let current = std::env::current_exe().map_err(|error| error.to_string())?;
    if current == target {
        return Ok(());
    }
    let folder = target.parent().unwrap();
    std::fs::create_dir_all(folder)
        .and_then(|()| std::fs::copy(&current, target))
        .map(|_| ())
        .map_err(|error| format!("Could not copy the program to {}: {error}", folder.display()))
}

/// Windows starts the copy, so a newer build takes its place when it is started once. Not a debug
/// build: that is a test, and the copy is the one in daily use.
pub fn update_copy() -> Result<(), String> {
    if cfg!(debug_assertions) {
        return Ok(());
    }
    let Some(target) = installed().filter(|target| target.exists() && enabled()) else { return Ok(()) };
    let built = |path: &Path| std::fs::metadata(path).and_then(|data| data.modified()).ok();
    let newer = std::env::current_exe().is_ok_and(|current| built(&current) > built(&target));
    if newer { copy_to(&target) } else { Ok(()) }
}

pub fn set(on: bool) -> Result<(), String> {
    if !on {
        return reg(&["delete", RUN_KEY, "/v", NAME, "/f"])
            .then_some(())
            .ok_or("Windows did not remove the startup entry".into());
    }
    let target = installed().ok_or("The folder for programs of this user is unknown")?;
    copy_to(&target)?;
    let command = format!("\"{}\" --minimized", target.display());
    reg(&["add", RUN_KEY, "/v", NAME, "/t", "REG_SZ", "/d", &command, "/f"])
        .then_some(())
        .ok_or("Windows did not accept the startup entry".into())
}

/// The first copy waits on this event, a second one sets it and leaves.
pub struct OnlyOne(HANDLE);

impl OnlyOne {
    /// None if a copy runs already. It then shows its window.
    pub fn acquire(visiting: bool) -> Option<Self> {
        let name = if visiting { "OptoMouse-visiting" } else { NAME };
        let (show, running) = (format!("Local\\{name}-show"), format!("Local\\{name}-running"));
        // SAFETY: both names live during the calls, both handles until the process ends.
        unsafe {
            let event = CreateEventW(None, false, false, &HSTRING::from(show)).ok()?;
            let _mutex = CreateMutexW(None, false, &HSTRING::from(running)).ok()?;
            if GetLastError() == ERROR_ALREADY_EXISTS {
                let _ = SetEvent(event);
                return None;
            }
            Some(Self(event))
        }
    }

    pub fn on_second_start(self, show: impl Fn() + Send + 'static) {
        let event = self.0 .0 as usize;
        std::thread::spawn(move || loop {
            // SAFETY: the handle stays open until the process ends.
            unsafe { WaitForSingleObject(HANDLE(event as *mut _), INFINITE) };
            show();
        });
    }
}

pub fn error_box(message: &str) {
    // SAFETY: both strings live for the duration of the call.
    unsafe { MessageBoxW(None, &HSTRING::from(message), w!("OptoMouse"), MB_OK | MB_ICONERROR) };
}
