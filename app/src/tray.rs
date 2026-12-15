//! The icon in the notification area. A click shows the window, the menu ends the program.

use crate::icon;
use std::sync::mpsc::{channel, Receiver};
use std::sync::Arc;
use tray_icon::menu::{Menu, MenuEvent, MenuItem};
use tray_icon::{Icon, MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Action {
    Show,
    Exit,
}

pub struct Tray {
    _icon: TrayIcon,
    pub actions: Receiver<Action>,
}

impl Tray {
    pub fn new(wake: impl Fn() + Send + Sync + 'static) -> Result<Self, String> {
        let words = |error: &dyn std::fmt::Display| error.to_string();
        let (sender, actions) = channel();
        let wake = Arc::new(wake);
        let (open, exit) = (MenuItem::new("Open", true, None), MenuItem::new("Exit", true, None));
        let menu = Menu::new();
        menu.append_items(&[&open, &exit]).map_err(|error| words(&error))?;
        // The handlers must exist before the icon: both libraries settle on "no handler" with
        // their first event.
        MenuEvent::set_event_handler(Some({
            let (sender, wake, exit) = (sender.clone(), wake.clone(), exit.id().clone());
            move |event: MenuEvent| {
                let _ = sender.send(if event.id == exit { Action::Exit } else { Action::Show });
                wake();
            }
        }));
        TrayIconEvent::set_event_handler(Some(move |event: TrayIconEvent| {
            let clicked = matches!(
                event,
                TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. }
            );
            if clicked && sender.send(Action::Show).is_ok() {
                wake();
            }
        }));
        let picture = Icon::from_rgba(icon::rgba(32), 32, 32).map_err(|error| words(&error))?;
        let tray = TrayIconBuilder::new()
            .with_menu(Box::new(menu))
            .with_menu_on_left_click(false)
            .with_tooltip("OptoMouse")
            .with_icon(picture)
            .build()
            .map_err(|error| words(&error))?;
        Ok(Self { _icon: tray, actions })
    }
}
