//! The red layer. The mouse sends F13 to F18 while this program runs, and Windows hands them to
//! the thread below as hotkeys. That matters: only the program that received the last input may
//! bring another window to the front.

use crate::mouse::Shared;
use crate::programs::{Order, Window};
use crate::taskbar::Taskbar;
use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::time::Duration;
use windows::core::BOOL;
use windows::Win32::Foundation::{HWND, LPARAM, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Dwm::{DwmFlush, DwmGetWindowAttribute, DWMWA_CLOAKED};
use windows::Win32::Graphics::Gdi::{GetMonitorInfoW, MonitorFromWindow, MONITORINFO, MONITOR_DEFAULTTONEAREST};
use windows::Win32::System::Com::{CoInitializeEx, COINIT_APARTMENTTHREADED};
use windows::Win32::UI::Input::KeyboardAndMouse::{RegisterHotKey, MOD_NOREPEAT, VK_F13};
use windows::Win32::UI::WindowsAndMessaging::*;

// The order of the mouse's inputs, see layout/README.md.
const LEFT_DOWN: i32 = 0;
const RIGHT: i32 = 1;
const WHEEL_BUTTON: i32 = 2;
const WHEEL_UP: i32 = 3;
const WHEEL_DOWN: i32 = 4;
const LEFT_UP: i32 = 5;
const KEYS: i32 = 6;

const TEST_TITLE: &str = "OptoMouse test";

pub struct WindowLayer {
    shared: Arc<Shared>,
    /// A minimized window that this round of switching opened. It goes back when the next one
    /// comes to the front, so only the window where you stop stays open.
    opened: Option<HWND>,
    /// Where this round of switching is. Windows needs a moment to bring a window to the front,
    /// and the next notch may come before that.
    at: Option<isize>,
    order: Order,
    /// OPTOMOUSE_TEST is set in a debug build: touch no window whose title does not start with
    /// TEST_TITLE, so that a test can press the mouse's virtual buttons on a desktop in use.
    testing: bool,
}

/// Registers the keys and serves them until the program ends.
pub fn run(shared: Arc<Shared>, registered: impl FnOnce(Result<(), String>)) {
    // SAFETY: first COM call of this thread.
    let _ = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
    for key in 0..KEYS {
        // SAFETY: no window, so the messages come to this thread.
        let result = unsafe { RegisterHotKey(None, key, MOD_NOREPEAT, VK_F13.0 as u32 + key as u32) };
        if let Err(error) = result {
            return registered(Err(format!(
                "Another program uses F{}, so the red layer keeps Windows' own shortcuts. {error}",
                13 + key
            )));
        }
    }
    shared.ready.store(true, Ordering::Relaxed);
    registered(Ok(()));
    let testing = cfg!(debug_assertions) && std::env::var_os("OPTOMOUSE_TEST").is_some();
    let mut layer = WindowLayer { shared, opened: None, at: None, order: Order::default(), testing };
    let mut waiting = None;
    while let Some(key) = waiting.take().or_else(wait_for_key) {
        match key {
            WHEEL_UP | WHEEL_DOWN => {
                let mut steps = if key == WHEEL_DOWN { 1 } else { -1 };
                // Fast notches go straight to where they lead.
                while let Some(next) = next_key() {
                    match next {
                        WHEEL_UP => steps -= 1,
                        WHEEL_DOWN => steps += 1,
                        _ => {
                            waiting = Some(next);
                            break;
                        }
                    }
                }
                layer.switch(steps);
            }
            LEFT_DOWN => layer.drag(),
            RIGHT => layer.command(SC_CLOSE),
            WHEEL_BUTTON => layer.command(SC_MINIMIZE),
            _ => {}
        }
    }
}

fn wait_for_key() -> Option<i32> {
    let mut message = MSG::default();
    // SAFETY: the message lives on this stack frame.
    while unsafe { GetMessageW(&mut message, None, 0, 0) }.as_bool() {
        if message.message == WM_HOTKEY {
            return Some(message.wParam.0 as i32);
        }
        // SAFETY: COM needs its messages delivered.
        unsafe { DispatchMessageW(&message) };
    }
    None
}

fn next_key() -> Option<i32> {
    let mut message = MSG::default();
    // SAFETY: as above.
    unsafe { PeekMessageW(&mut message, None, WM_HOTKEY, WM_HOTKEY, PM_REMOVE) }
        .as_bool()
        .then_some(message.wParam.0 as i32)
}

fn class_of(window: HWND) -> String {
    let mut name = [0; 128];
    // SAFETY: the call writes at most the length of the buffer.
    let length = unsafe { GetClassNameW(window, &mut name) };
    String::from_utf16_lossy(&name[..length.max(0) as usize])
}

fn title_of(window: HWND) -> String {
    let mut name = [0; 256];
    // SAFETY: as above.
    let length = unsafe { GetWindowTextW(window, &mut name) };
    String::from_utf16_lossy(&name[..length.max(0) as usize])
}

/// The desktop, the taskbar and the menus of Windows itself.
fn belongs_to_shell(window: HWND) -> bool {
    matches!(
        class_of(window).as_str(),
        "Progman" | "WorkerW" | "Shell_TrayWnd" | "Shell_SecondaryTrayWnd" | "NotifyIconOverflowWindow"
            | "Windows.UI.Core.CoreWindow" | "MultitaskingViewFrame" | "TaskListThumbnailWnd" | "#32768"
    )
}

fn pointer() -> POINT {
    let mut point = POINT::default();
    // SAFETY: the point lives on this stack frame.
    let _ = unsafe { GetCursorPos(&mut point) };
    point
}

fn rectangle(window: HWND) -> RECT {
    let mut rect = RECT::default();
    // SAFETY: as above.
    let _ = unsafe { GetWindowRect(window, &mut rect) };
    rect
}

unsafe extern "system" fn collect(window: HWND, list: LPARAM) -> BOOL {
    // SAFETY: the callers below pass a vector that outlives the enumeration.
    unsafe { (*(list.0 as *mut Vec<HWND>)).push(window) };
    true.into()
}

fn top_windows() -> Vec<HWND> {
    let mut list: Vec<HWND> = Vec::new();
    // SAFETY: the callback only touches the vector during this call.
    let _ = unsafe { EnumWindows(Some(collect), LPARAM(&raw mut list as isize)) };
    list
}

/// What Alt+Tab would show.
fn is_switchable(window: HWND) -> bool {
    // SAFETY: plain queries. A window that has gone away only answers no.
    unsafe {
        let style = WINDOW_EX_STYLE(GetWindowLongPtrW(window, GWL_EXSTYLE) as u32);
        let owned = GetWindow(window, GW_OWNER).is_ok_and(|owner| !owner.is_invalid());
        let mut cloaked = 0_u32;
        let _ = DwmGetWindowAttribute(window, DWMWA_CLOAKED, (&raw mut cloaked).cast(), 4);
        IsWindowVisible(window).as_bool()
            && cloaked == 0
            && !style.contains(WS_EX_TOOLWINDOW)
            && !style.contains(WS_EX_NOACTIVATE)
            && (!owned || style.contains(WS_EX_APPWINDOW))
            && GetWindowTextLengthW(window) > 0
            && !belongs_to_shell(window)
    }
}

fn open_windows() -> Vec<Window> {
    let windows = top_windows().into_iter().filter(|window| is_switchable(*window));
    windows.map(|window| Window::new(window, title_of(window), class_of(window))).collect()
}

/// The open windows from left to right, for a look from outside.
#[cfg(debug_assertions)]
pub fn describe() -> String {
    // SAFETY: first COM call of this thread.
    let _ = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
    let (bar, mut windows) = (Taskbar::read(), open_windows());
    Order::default().sort(&mut windows, &bar);
    let name = |window: &Window| window.program.rsplit('\\').next().unwrap_or_default().to_owned();
    let lines: Vec<_> = windows.iter().map(|window| format!("{:28} {}", name(window), window.class)).collect();
    format!("{:?}\n{}", bar.programs, lines.join("\n"))
}

impl WindowLayer {
    fn under_pointer(&self) -> Option<HWND> {
        // SAFETY: plain queries.
        let window = unsafe { GetAncestor(WindowFromPoint(pointer()), GA_ROOT) };
        let allowed = !self.testing || title_of(window).starts_with(TEST_TITLE);
        (!window.is_invalid() && !belongs_to_shell(window) && allowed).then_some(window)
    }

    /// Asks the window under the pointer, as its own title bar buttons do. It may still ask about
    /// unsaved work, or hide in the tray.
    fn command(&self, what: u32) {
        if let Some(window) = self.under_pointer() {
            // SAFETY: posting to a window that has gone away only fails.
            let _ = unsafe { PostMessageW(Some(window), WM_SYSCOMMAND, WPARAM(what as usize), LPARAM(0)) };
        }
    }

    fn switch(&mut self, steps: i32) {
        // The mouse thread clears the mark when the layer button is up.
        if !self.shared.switching.swap(true, Ordering::Relaxed) {
            self.opened = None;
            self.at = None;
        }
        // SAFETY: plain query.
        let front = unsafe { GetForegroundWindow() }.0 as isize;
        let mut windows = open_windows();
        windows.retain(|window| !self.testing || window.title.starts_with(TEST_TITLE));
        let bar = Taskbar::read();
        if let Some(window) = windows.iter().find(|window| window.handle == front) {
            self.order.learn(window, &bar);
        }
        self.order.sort(&mut windows, &bar);
        if windows.is_empty() {
            return;
        }
        let count = windows.len() as i32;
        let place = |handle: isize| windows.iter().position(|window| window.handle == handle);
        let from = self.at.and_then(place).or_else(|| place(front)).map(|index| index as i32);
        let next = (from.unwrap_or(if steps > 0 { -1 } else { count }) + steps).rem_euclid(count);
        if Some(next) == from {
            return;
        }
        self.at = Some(windows[next as usize].handle);
        let window = HWND(windows[next as usize].handle as *mut _);
        // SAFETY: requests to a window that has gone away only fail.
        unsafe {
            let minimized = IsIconic(window).as_bool();
            if minimized {
                let _ = ShowWindowAsync(window, SW_RESTORE);
            }
            let _ = SetForegroundWindow(window);
            if let Some(passed) = self.opened.take().filter(|passed| *passed != window) {
                let _ = ShowWindowAsync(passed, SW_SHOWMINNOACTIVE);
            }
            self.opened = minimized.then_some(window);
        }
    }

    /// Moves the window under the pointer until the left button is up.
    fn drag(&self) {
        let Some(window) = self.under_pointer() else { return };
        let start = pointer();
        let mut rect = rectangle(window);
        // SAFETY: requests and queries on a window that has gone away only fail. The structures
        // live on this stack frame.
        unsafe {
            let mut monitor = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
            let _ = GetMonitorInfoW(MonitorFromWindow(window, MONITOR_DEFAULTTONEAREST), &mut monitor);
            if IsZoomed(window).as_bool() {
                // Under the pointer at the same share of its width, as when dragging the title bar.
                let share = (start.x - rect.left) as f32 / (rect.right - rect.left).max(1) as f32;
                let below = (start.y - rect.top).clamp(0, 200);
                let _ = ShowWindow(window, SW_RESTORE);
                let size = rectangle(window);
                rect.left = start.x - ((size.right - size.left) as f32 * share) as i32;
                rect.top = start.y - below.min((size.bottom - size.top) / 2);
                let _ = SetWindowPos(window, None, rect.left, rect.top, 0, 0, SWP_NOSIZE | SWP_NOZORDER);
            } else if rect == monitor.rcMonitor {
                return; // fullscreen video or a game
            }
            let _ = SetForegroundWindow(window);
        }
        let mut last = start;
        loop {
            if next_key() == Some(LEFT_UP) || !self.shared.state.lock().unwrap().connected {
                return;
            }
            let now = pointer();
            if now != last {
                last = now;
                let (x, y) = (rect.left + now.x - start.x, rect.top + now.y - start.y);
                // SAFETY: as above.
                let moved = unsafe {
                    SetWindowPos(window, None, x, y, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_ASYNCWINDOWPOS)
                };
                if moved.is_err() {
                    return;
                }
            }
            // SAFETY: waits for the next frame of the desktop.
            if unsafe { DwmFlush() }.is_err() {
                std::thread::sleep(Duration::from_millis(8));
            }
        }
    }
}
