//! Debug builds only: OPTOMOUSE_SHOTS=folder opens the window beyond the edge of the screen,
//! writes a picture of every page into the folder and ends. The files are raw RGBA with the size
//! in their name. Set OPTOMOUSE_DATA too, so that a running OptoMouse stays undisturbed. The video
//! starts as well: the pointer stands still for a second.

use eframe::egui::{self, Context, Event, ViewportCommand};

pub fn folder() -> Option<String> {
    std::env::var("OPTOMOUSE_SHOTS").ok()
}

/// Call once per frame. Returns the number of the page to show.
pub fn step(ctx: &Context, folder: &str, frame: &mut u32, pages: u32) -> u32 {
    const SETTLE: u32 = 80;
    *frame += 1;
    ctx.request_repaint();
    let page = *frame / SETTLE;
    if page < pages && *frame % SETTLE == SETTLE - 5 {
        ctx.send_viewport_cmd(ViewportCommand::Screenshot(egui::UserData::default()));
    }
    ctx.input(|input| {
        for event in &input.raw.events {
            if let Event::Screenshot { image, .. } = event {
                let [width, height] = image.size;
                let bytes: Vec<u8> = image.pixels.iter().flat_map(|pixel| pixel.to_array()).collect();
                let _ = std::fs::write(format!("{folder}/page{page}-{width}x{height}.rgba"), bytes);
            }
        }
    });
    if page >= pages {
        ctx.send_viewport_cmd(ViewportCommand::Close);
    }
    page.min(pages - 1)
}
