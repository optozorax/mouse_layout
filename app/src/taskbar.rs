//! The programs with open windows in the order of the taskbar. Windows has no interface for this,
//! but the taskbar describes its buttons to screen readers: next to each button there is one hidden
//! entry per open window, named like "Firefox - 2 running windows". Pinned programs without a
//! window have no such entry.

use windows::core::{w, Interface, PCWSTR};
use windows::Win32::Foundation::HWND;
use windows::Win32::System::Variant::VARIANT;
use windows::Win32::UI::Accessibility::{AccessibleObjectFromWindow, IAccessible};
use windows::Win32::UI::WindowsAndMessaging::{FindWindowExW, OBJID_CLIENT};

const PRESSED: u32 = 0x8;
const HIDDEN: u32 = 0x8000;

#[derive(Debug, Default)]
pub struct Taskbar {
    /// Names without the number of windows, from left to right.
    pub programs: Vec<String>,
    /// The program whose window is in front.
    pub active: Option<usize>,
}

fn child_window(parent: Option<HWND>, class: PCWSTR) -> Option<HWND> {
    // SAFETY: the class names are terminated static strings.
    unsafe { FindWindowExW(parent, None, class, None) }.ok()
}

/// "Firefox - 2 running windows" to "Firefox", in any language that puts the number after a dash.
fn program_name(entry: &str) -> &str {
    match entry.rsplit_once(" - ") {
        Some((name, rest)) if rest.chars().any(|c| c.is_ascii_digit()) => name,
        _ => entry,
    }
}

impl Taskbar {
    /// Empty where the taskbar is built differently, as on Windows 11.
    pub fn read() -> Self {
        Self::try_read().unwrap_or_default()
    }

    fn try_read() -> Option<Self> {
        let bar = child_window(None, w!("Shell_TrayWnd"))?;
        let rebar = child_window(Some(bar), w!("ReBarWindow32"))?;
        let switcher = child_window(Some(rebar), w!("MSTaskSwWClass"))?;
        let list_window = child_window(Some(switcher), w!("MSTaskListWClass"))?;
        let mut raw = std::ptr::null_mut();
        // SAFETY: on success the call stores an owned IAccessible, which from_raw takes over.
        let list = unsafe {
            AccessibleObjectFromWindow(list_window, OBJID_CLIENT.0 as u32, &IAccessible::IID, &mut raw).ok()?;
            IAccessible::from_raw(raw)
        };
        // SAFETY: plain calls on a live COM object, here and below.
        let count = unsafe { list.accChildCount() }.ok()?;
        let mut result = Self::default();
        for child in 1..=count {
            let id = VARIANT::from(child);
            let state = unsafe { list.get_accState(&id) }
                .ok()
                .and_then(|state| i32::try_from(&state).ok())
                .unwrap_or(0) as u32;
            if state & HIDDEN == 0 {
                continue;
            }
            let entry = unsafe { list.get_accName(&id) }.map(|name| name.to_string()).unwrap_or_default();
            let name = program_name(&entry);
            if result.programs.last().is_none_or(|last| last != name) {
                result.programs.push(name.to_owned());
            }
            if state & PRESSED != 0 {
                result.active = Some(result.programs.len() - 1);
            }
        }
        Some(result)
    }
}

#[cfg(test)]
mod tests {
    use super::program_name;

    #[test]
    fn names_without_the_count() {
        assert_eq!(program_name("Firefox - 1 running window"), "Firefox");
        assert_eq!(program_name("A - B - 12 running windows"), "A - B");
        assert_eq!(program_name("Paint"), "Paint");
        assert_eq!(program_name("Foo - Bar"), "Foo - Bar");
    }
}
