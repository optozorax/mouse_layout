//! The Statistics page: the screen map and the sums, all for all time.

use crate::mouse::Layer;
use crate::numbers::{Numbers, Use};
use crate::recorder::{today, Store};
use eframe::egui::{
    self, pos2, vec2, Align2, Color32, ColorImage, FontId, Rect, RichText, Sense, TextureHandle, TextureOptions, Ui,
};
use std::io::BufWriter;
use std::os::windows::process::CommandExt;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use windows::Win32::System::Com::CoTaskMemFree;
use windows::Win32::UI::Shell::{FOLDERID_Pictures, SHGetKnownFolderPath, KF_FLAG_DEFAULT};

#[derive(Default)]
pub struct View {
    pub clicks: bool,
    texture: Option<TextureHandle>,
    /// What the texture shows: clicks or paths, and the version of the map.
    shown: Option<(bool, u64)>,
    drawn: Option<Instant>,
    visited: f64,
    /// The picture that is being written, then where it is or why not.
    picture: Arc<Mutex<Picture>>,
}

#[derive(Clone, Default)]
enum Picture {
    #[default]
    None,
    Writing,
    Done(PathBuf),
    Failed(String),
}

impl View {
    pub fn show(&mut self, ui: &mut Ui, store: &Arc<Store>) {
        self.refresh(ui.ctx(), store);
        let numbers = store.numbers.lock().unwrap().clone();
        ui.horizontal(|ui| {
            ui.selectable_value(&mut self.clicks, false, "Paths");
            ui.selectable_value(&mut self.clicks, true, "Clicks");
            ui.weak(if self.clicks {
                "Where you pressed buttons".to_owned()
            } else {
                format!("Every pass over a pixel counts once. {:.1} % of the screen visited.", self.visited * 100.0)
            });
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| self.export(ui, store));
        });
        if let Some(texture) = &self.texture {
            let [width, height] = texture.size();
            let across = ui.available_width();
            let (area, _) = ui.allocate_exact_size(vec2(across, across * height as f32 / width as f32), Sense::hover());
            let all = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
            ui.painter().image(texture.id(), area, all, Color32::WHITE);
        }
        self.message(ui);
        let problem = store.problem.lock().unwrap().clone();
        if !problem.is_empty() {
            ui.colored_label(ui.visuals().warn_fg_color, problem);
        }
        ui.add_space(6.0);
        tiles(ui, &numbers);
        ui.add_space(10.0);
        table(ui, &numbers);
        ui.add_space(6.0);
        ui.weak(format!(
            "Since {}. The mouse counts by itself, also while this program is closed. The map needs the program \
             and stops in the Games layer. Everything stays on this PC.",
            numbers.since
        ));
    }

    /// Draws the map again when it changed, at most once a second.
    fn refresh(&mut self, ctx: &egui::Context, store: &Store) {
        let map = store.map.lock().unwrap();
        let want = Some((self.clicks, map.version));
        let other_page = self.shown.map(|shown| shown.0) != Some(self.clicks);
        let waited = self.drawn.is_none_or(|drawn| drawn.elapsed() > Duration::from_secs(1));
        if self.shown == want || !(waited || other_page) {
            return;
        }
        let image = ColorImage::new(map.small_size(), map.small_picture(self.clicks));
        if !self.clicks {
            self.visited = map.visited();
        }
        drop(map);
        match &mut self.texture {
            Some(texture) => texture.set(image, TextureOptions::LINEAR),
            none => *none = Some(ctx.load_texture("screen map", image, TextureOptions::LINEAR)),
        }
        (self.shown, self.drawn) = (want, Some(Instant::now()));
    }

    fn export(&self, ui: &mut Ui, store: &Arc<Store>) {
        let writing = matches!(*self.picture.lock().unwrap(), Picture::Writing);
        let button = egui::Button::new("Save as picture");
        if !ui.add_enabled(!writing, button).on_hover_text("In full resolution, into your Pictures folder").clicked() {
            return;
        }
        *self.picture.lock().unwrap() = Picture::Writing;
        let (store, picture, clicks, ctx) = (store.clone(), self.picture.clone(), self.clicks, ui.ctx().clone());
        std::thread::spawn(move || {
            let result = write_picture(&store, clicks);
            *picture.lock().unwrap() = match result {
                Ok(path) => Picture::Done(path),
                Err(error) => Picture::Failed(error),
            };
            ctx.request_repaint();
        });
    }

    fn message(&self, ui: &mut Ui) {
        let picture = self.picture.lock().unwrap().clone();
        if matches!(picture, Picture::None) {
            return;
        }
        ui.horizontal(|ui| match &picture {
            Picture::None => {}
            Picture::Writing => drop(ui.label("Saving the picture")),
            Picture::Failed(error) => drop(ui.colored_label(ui.visuals().warn_fg_color, error)),
            Picture::Done(path) => {
                ui.label(format!("Saved as {}", path.display()));
                if ui.button("Show in folder").clicked() {
                    let place = format!("/select,\"{}\"", path.display());
                    let _ = std::process::Command::new("explorer.exe").raw_arg(place).spawn();
                }
            }
        });
    }
}

fn pictures_folder() -> Result<PathBuf, String> {
    // SAFETY: the text is copied before its memory is given back.
    unsafe {
        let text = SHGetKnownFolderPath(&FOLDERID_Pictures, KF_FLAG_DEFAULT, None).map_err(|error| error.to_string())?;
        let path = text.to_string().map_err(|error| error.to_string());
        CoTaskMemFree(Some(text.as_ptr().cast()));
        path.map(PathBuf::from)
    }
}

fn write_picture(store: &Store, clicks: bool) -> Result<PathBuf, String> {
    let (width, height, pixels) = {
        let map = store.map.lock().unwrap();
        (map.width, map.height, map.full_picture(clicks))
    };
    let folder = pictures_folder()?;
    let name = format!("OptoMouse {} {}", if clicks { "clicks" } else { "paths" }, today());
    let free = |number: &u32| {
        let end = if *number > 1 { format!(" ({number})") } else { String::new() };
        Some(folder.join(format!("{name}{end}.png"))).filter(|path| !path.exists())
    };
    let path = (1..1000).find_map(|number| free(&number)).ok_or("Too many pictures with this name")?;
    encode(&path, width, height, &pixels).map_err(|error| format!("The picture was not saved: {error}"))?;
    Ok(path)
}

fn encode(path: &std::path::Path, width: usize, height: usize, pixels: &[Color32]) -> Result<(), String> {
    let file = std::fs::File::create(path).map_err(|error| error.to_string())?;
    let mut encoder = png::Encoder::new(BufWriter::new(file), width as u32, height as u32);
    encoder.set_color(png::ColorType::Rgb);
    let data: Vec<u8> = pixels.iter().flat_map(|color| [color.r(), color.g(), color.b()]).collect();
    let mut writer = encoder.write_header().map_err(|error| error.to_string())?;
    writer.write_image_data(&data).and_then(|()| writer.finish()).map_err(|error| error.to_string())
}

/// 1234567 as 1 234 567.
fn grouped(number: u64) -> String {
    let digits = number.to_string();
    let first = digits.len() % 3;
    let mut groups: Vec<&str> = if first > 0 { vec![&digits[..first]] } else { vec![] };
    groups.extend((first..digits.len()).step_by(3).map(|at| &digits[at..at + 3]));
    groups.join("\u{2009}")
}

fn tiles(ui: &mut Ui, numbers: &Numbers) {
    let meters = numbers.meters();
    let distance = if meters < 1000.0 { format!("{meters:.1} m") } else { format!("{:.2} km", meters / 1000.0) };
    let clicks = [Use::Left, Use::Right, Use::Middle].map(|button| numbers.used_anywhere(button)).iter().sum();
    let flicker = numbers.flicker().map_or("–".into(), |flicker| format!("{flicker:.2} per notch"));
    let tiles = [
        ("Distance on the desk", distance, ""),
        ("Clicks", grouped(clicks), ""),
        ("Wheel notches", grouped(numbers.notches()), ""),
        ("Wheel wear", flicker, "False contact changes that the filter removed. A new wheel has nearly none."),
    ];
    let gap = 12.0;
    let width = (ui.available_width() - 3.0 * gap) / 4.0;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = gap;
        for (name, value, hint) in tiles {
            let (area, response) = ui.allocate_exact_size(vec2(width, 64.0), Sense::hover());
            let visuals = ui.visuals();
            ui.painter().rect_filled(area, 8.0, visuals.extreme_bg_color);
            let place = area.min + vec2(12.0, 9.0);
            let (weak, strong) = (visuals.weak_text_color(), visuals.strong_text_color());
            ui.painter().text(place, Align2::LEFT_TOP, name, FontId::proportional(12.5), weak);
            ui.painter().text(place + vec2(0.0, 18.0), Align2::LEFT_TOP, value, FontId::proportional(23.0), strong);
            if !hint.is_empty() {
                response.on_hover_text(hint);
            }
        }
    });
}

fn table(ui: &mut Ui, numbers: &Numbers) {
    const COLUMNS: [(&str, Use); 6] = [
        ("Left", Use::Left),
        ("Right", Use::Right),
        ("Wheel button", Use::Middle),
        ("DPI button", Use::Dpi),
        ("Wheel up", Use::NotchUp),
        ("Wheel down", Use::NotchDown),
    ];
    let cell = |ui: &mut Ui, text: RichText| {
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| ui.label(text));
    };
    let number = |count: u64| if count == 0 { RichText::new("–").weak() } else { RichText::new(grouped(count)) };
    egui::Grid::new("uses").num_columns(8).striped(true).min_col_width(72.0).spacing([8.0, 6.0]).show(ui, |ui| {
        ui.weak("Layer");
        cell(ui, RichText::new("Switched on").weak());
        for (name, _) in COLUMNS {
            cell(ui, RichText::new(name).weak());
        }
        ui.end_row();
        for (layer, name, color) in crate::layers_view::names() {
            ui.horizontal(|ui| {
                let (spot, _) = ui.allocate_exact_size(vec2(10.0, 10.0), Sense::hover());
                if let Some(color) = color {
                    ui.painter().circle_filled(spot.center(), 4.5, color);
                }
                ui.label(name);
            });
            cell(ui, if layer == Layer::None { RichText::new("") } else { number(numbers.switched_on(layer)) });
            for (_, what) in COLUMNS {
                cell(ui, number(numbers.used(layer, what)));
            }
            ui.end_row();
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_in_groups() {
        assert_eq!(grouped(0), "0");
        assert_eq!(grouped(123), "123");
        assert_eq!(grouped(1234), "1\u{2009}234");
        assert_eq!(grouped(1234567), "1\u{2009}234\u{2009}567");
    }

    #[test]
    fn pictures_are_png_files() {
        let path = std::env::temp_dir().join(format!("optomouse-{}.png", std::process::id()));
        encode(&path, 3, 2, &[Color32::RED; 6]).unwrap();
        let reader = png::Decoder::new(std::io::BufReader::new(std::fs::File::open(&path).unwrap())).read_info().unwrap();
        assert_eq!((reader.info().width, reader.info().height), (3, 2));
        drop(reader);
        std::fs::remove_file(path).unwrap();
    }
}
