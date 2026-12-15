//! Settings, live data and statistics of the A970 mouse, and the window switching that its red
//! layer hands over.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod curve;
mod icon;
mod layers_view;
mod live;
mod live_view;
mod mouse;
mod numbers;
mod programs;
mod recorder;
mod screen_map;
#[cfg(debug_assertions)]
mod shots;
mod startup;
mod statistics_view;
mod taskbar;
mod tray;
mod wheel_log;
mod window_layer;

use eframe::egui::{self, vec2, Color32, RichText, Slider, Ui, ViewportCommand};
use mouse::{Command, Layer, Settings, Shared, State};
use recorder::Store;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, Sender};
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// The steps of the DPI light, cold to hot, as in cpi_color() in layout/layers.c.
const STEPS: [(u32, Color32); 6] = [
    (400, Color32::from_rgb(50, 95, 255)),
    (800, Color32::from_rgb(20, 190, 235)),
    (1200, Color32::from_rgb(30, 200, 80)),
    (1600, Color32::from_rgb(235, 185, 20)),
    (2000, Color32::from_rgb(245, 110, 30)),
    (3000, Color32::from_rgb(240, 40, 80)),
];

/// What the DPI light shows: in between two steps, a color between theirs.
fn dpi_color(cpi: u32) -> Color32 {
    let above = STEPS.iter().position(|step| step.0 >= cpi).unwrap_or(STEPS.len() - 1);
    let (high, below) = (STEPS[above], STEPS[above.saturating_sub(1)]);
    if cpi >= high.0 || high.0 == below.0 {
        return high.1;
    }
    below.1.lerp_to_gamma(high.1, (cpi - below.0) as f32 / (high.0 - below.0) as f32)
}

#[derive(Clone, Copy, PartialEq)]
enum Page {
    Pointer,
    Scrolling,
    Layers,
    Live,
    Statistics,
}

const PAGES: [(Page, &str); 5] = [
    (Page::Pointer, "Pointer"),
    (Page::Scrolling, "Scrolling"),
    (Page::Layers, "Layers"),
    (Page::Live, "Live"),
    (Page::Statistics, "Statistics"),
];

struct App {
    shared: Arc<Shared>,
    commands: Sender<Command>,
    store: Arc<Store>,
    tray: Option<tray::Tray>,
    show_requested: Arc<AtomicBool>,
    /// Why the red layer is not served here, or the pointer is not followed.
    hotkeys: Arc<Mutex<String>>,
    recording: Arc<Mutex<String>>,
    hidden: bool,
    exiting: bool,
    page: Page,
    /// What the sliders show, and the mouse's answer that they were last taken from.
    edit: Option<Settings>,
    seen: Option<Settings>,
    starts_with_windows: bool,
    message: String,
    live: live_view::View,
    statistics: statistics_view::View,
    #[cfg(debug_assertions)]
    shot_frame: u32,
}

impl App {
    fn new(ctx: &egui::Context, only_one: startup::OnlyOne, store: Arc<Store>, minimized: bool) -> Self {
        let shared = Arc::new(Shared::default());
        let (commands, inbox) = channel();
        let wake = {
            let ctx = ctx.clone();
            move || ctx.request_repaint()
        };
        let hotkeys = Arc::new(Mutex::new(String::new()));
        std::thread::spawn({
            let (shared, hotkeys, wake) = (shared.clone(), hotkeys.clone(), wake.clone());
            move || {
                window_layer::run(shared, |result| {
                    *hotkeys.lock().unwrap() = result.err().unwrap_or_default();
                    wake();
                })
            }
        });
        std::thread::spawn({
            let (shared, store, wake) = (shared.clone(), store.clone(), wake.clone());
            move || mouse::run(shared, store, inbox, wake)
        });
        let recording = Arc::new(Mutex::new(String::new()));
        std::thread::spawn({
            let (store, gaming, recording) = (store.clone(), shared.gaming.clone(), recording.clone());
            move || *recording.lock().unwrap() = recorder::run(store, gaming).err().unwrap_or_default()
        });
        let show_requested = Arc::new(AtomicBool::new(false));
        only_one.on_second_start({
            let (show, wake) = (show_requested.clone(), wake.clone());
            move || {
                show.store(true, Ordering::Relaxed);
                wake();
            }
        });
        let (tray, message) = match tray::Tray::new(wake) {
            Ok(tray) => (Some(tray), String::new()),
            Err(error) => (None, format!("No tray icon: {error}")),
        };
        let message = if store.visiting { message } else { startup::update_copy().err().unwrap_or(message) };
        // Without a tray icon nothing could bring the window back.
        let hidden = minimized && tray.is_some();
        if hidden {
            ctx.send_viewport_cmd(ViewportCommand::Visible(false));
        }
        shared.watched.store(!hidden, Ordering::Relaxed);
        Self {
            shared,
            commands,
            store,
            tray,
            show_requested,
            hotkeys,
            recording,
            hidden,
            exiting: false,
            page: Page::Pointer,
            edit: None,
            seen: None,
            starts_with_windows: startup::enabled(),
            message,
            live: live_view::View::default(),
            statistics: statistics_view::View::default(),
            #[cfg(debug_assertions)]
            shot_frame: 0,
        }
    }

    fn set_hidden(&mut self, ctx: &egui::Context, hidden: bool) {
        self.hidden = hidden;
        self.shared.watched.store(!hidden, Ordering::Relaxed);
        ctx.send_viewport_cmd(ViewportCommand::Visible(!hidden));
        if !hidden {
            ctx.send_viewport_cmd(ViewportCommand::Minimized(false));
            ctx.send_viewport_cmd(ViewportCommand::Focus);
        }
    }

    fn header(&mut self, ui: &mut Ui, state: &State) {
        ui.horizontal(|ui| {
            for (page, name) in PAGES {
                ui.selectable_value(&mut self.page, page, RichText::new(name).size(16.0));
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if !state.connected {
                    return;
                }
                let unsaved = !state.saved;
                let save = egui::Button::new(if unsaved { "Save in the mouse" } else { "Saved in the mouse" });
                let hint = "Keeps these settings when the mouse is unplugged or used on another computer";
                if ui.add_enabled(unsaved, save).on_hover_text(hint).clicked() {
                    mouse::send(&self.commands, Command::Save);
                }
            });
        });
    }

    fn footer(&mut self, ui: &mut Ui, state: &State) {
        ui.horizontal(|ui| {
            let mut on = self.starts_with_windows;
            if ui.checkbox(&mut on, "Start with Windows").changed() {
                self.message = match startup::set(on) {
                    Ok(()) if on => "It will start in the tray.".into(),
                    Ok(()) => String::new(),
                    Err(error) => error,
                };
                self.starts_with_windows = startup::enabled();
            }
            ui.weak(&self.message);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let text = if state.connected { "Mouse connected" } else { "No mouse" };
                let color = if state.connected { Color32::from_rgb(40, 180, 90) } else { ui.visuals().warn_fg_color };
                ui.colored_label(color, text);
            });
        });
        for problem in [&self.hotkeys, &self.recording] {
            let problem = problem.lock().unwrap().clone();
            if !problem.is_empty() {
                ui.colored_label(ui.visuals().warn_fg_color, problem);
            }
        }
    }

    fn pointer(&mut self, ui: &mut Ui, state: &State, settings: &mut Settings) {
        ui.heading("Normal DPI");
        dpi_editor(ui, "normal", &mut settings.cpi, &STEPS.map(|step| step.0), 6000);
        ui.add_space(18.0);
        ui.heading("Slow DPI");
        ui.label("While both side buttons are held, for work that needs precision.");
        dpi_editor(ui, "slow", &mut settings.slow_cpi, &[200, 300, 400, 600, 800], 1600);
        ui.add_space(18.0);
        ui.horizontal(|ui| {
            let (spot, _) = ui.allocate_exact_size(vec2(16.0, 16.0), egui::Sense::hover());
            ui.painter().circle_filled(spot.center(), 7.0, dpi_color(state.cpi_in_use));
            let layer = match state.layer {
                Layer::Both => ", the slow one",
                Layer::Game => ", from the game layer",
                _ => "",
            };
            ui.label(format!("In use now: {}{layer}. The light at the DPI button has this color.", state.cpi_in_use));
        });
    }

    fn scrolling(&mut self, ui: &mut Ui, state: &State, settings: &mut Settings) {
        ui.label("Calm scrolling moves the plain distance. Above the start speed each notch goes further. Drag the circles, and scroll to see your own speed as a dot.");
        curve::show(ui, settings, &state.rolls);
        match state.rolls.iter().rev().find(|roll| roll.notches > 1) {
            Some(roll) => ui.label(format!(
                "Last roll: {} notches, up to {:.0} per second, {:.1}× distance",
                roll.notches, roll.speed, curve::times(settings, roll.speed)
            )),
            None => ui.weak("No roll yet"),
        };
        ui.add_space(8.0);
        egui::Grid::new("scrolling").num_columns(2).spacing([14.0, 8.0]).show(ui, |ui| {
            ui.spacing_mut().slider_width = 360.0;
            let (mut start, mut full) = (settings.start as f32, settings.full as f32);
            ui.label("Boost starts at");
            if ui.add(Slider::new(&mut start, 5.0..=170.0).step_by(1.0).fixed_decimals(0).suffix(" notches/s")).changed() {
                curve::set_start(settings, start);
            }
            ui.end_row();
            ui.label("Full boost at");
            if ui.add(Slider::new(&mut full, 10.0..=180.0).step_by(1.0).fixed_decimals(0).suffix(" notches/s")).changed() {
                curve::set_full(settings, full);
            }
            ui.end_row();
            ui.label("Full boost");
            let mut times = 1.0 + settings.boost as f32 / 10.0;
            let most = 1.0 + curve::MAX_BOOST as f32 / 10.0;
            if ui.add(Slider::new(&mut times, 1.0..=most).step_by(0.1).fixed_decimals(1).suffix("×")).changed() {
                settings.boost = ((times - 1.0) * 10.0).round() as u8;
            }
            ui.end_row();
            ui.label("Inertia");
            let mut inertia = settings.inertia as u32 * 10;
            ui.add(Slider::new(&mut inertia, 0..=1200).step_by(10.0).suffix(" ms"))
                .on_hover_text("How long the boosted part keeps rolling after a flick. Calm scrolling has none.");
            settings.inertia = (inertia / 10) as u8;
            ui.end_row();
            ui.label("Smoothness");
            ui.add(Slider::new(&mut settings.smoothness, 0..=100).suffix(" ms"))
                .on_hover_text("How long one notch is spread out. 0 is one jump per notch.");
            ui.end_row();
        });
    }
}

/// Buttons for the usual values, a slider in between, and a number to drag or type.
fn dpi_editor(ui: &mut Ui, id: &str, cpi: &mut u32, steps: &[u32], slider_end: u32) {
    ui.push_id(id, |ui| {
        ui.horizontal(|ui| {
            for &step in steps {
                let chosen = *cpi == step;
                let color = dpi_color(step);
                let text = RichText::new(step.to_string()).size(15.0);
                let on_color = if color.intensity() > 0.45 { Color32::BLACK } else { Color32::WHITE };
                let text = if chosen { text.color(on_color).strong() } else { text };
                let button = egui::Button::new(text)
                    .min_size(vec2(66.0, 30.0))
                    .fill(if chosen { color } else { color.gamma_multiply(0.16) })
                    .stroke(egui::Stroke::new(1.0, color.gamma_multiply(0.7)));
                if ui.add(button).clicked() {
                    *cpi = step;
                }
            }
        });
        ui.horizontal(|ui| {
            ui.spacing_mut().slider_width = 430.0;
            let mut value = *cpi;
            let slider = Slider::new(&mut value, 100..=slider_end.max(*cpi)).logarithmic(true).show_value(false);
            let moved = ui.add(slider).changed();
            let typed = ui.add(egui::DragValue::new(&mut value).range(100..=12_000).speed(10.0).suffix(" DPI")).changed();
            if moved || typed {
                *cpi = (value + 25) / 50 * 50; // the sensor counts in steps of 50
            }
        });
    });
}

impl eframe::App for App {
    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        let mut show = self.show_requested.swap(false, Ordering::Relaxed);
        for action in self.tray.iter().flat_map(|tray| tray.actions.try_iter()) {
            match action {
                tray::Action::Show => show = true,
                tray::Action::Exit => self.exiting = true,
            }
        }
        if self.exiting {
            return ctx.send_viewport_cmd(ViewportCommand::Close);
        }
        if show {
            self.set_hidden(ctx, false);
        }
        let (closing, minimized) =
            ctx.input(|input| (input.viewport().close_requested(), input.viewport().minimized == Some(true)));
        if closing && self.tray.is_some() {
            ctx.send_viewport_cmd(ViewportCommand::CancelClose);
            self.set_hidden(ctx, true);
        }
        self.shared.watched.store(!self.hidden && !minimized, Ordering::Relaxed);
    }

    fn ui(&mut self, ui: &mut Ui, _frame: &mut eframe::Frame) {
        #[cfg(debug_assertions)]
        if let Some(folder) = shots::folder() {
            self.tray = None; // so that the window may close
            let step = shots::step(ui.ctx(), &folder, &mut self.shot_frame, PAGES.len() as u32 + 1) as usize;
            let page = PAGES.get(step).map_or(Page::Statistics, |page| page.0);
            if page == Page::Live && self.page != page {
                mouse::send(&self.commands, Command::StartVideo);
            }
            self.page = page;
            self.statistics.clicks = step == PAGES.len();
        }
        self.shared.live_page.store(self.page == Page::Live, Ordering::Relaxed);
        self.shared.statistics_page.store(self.page == Page::Statistics, Ordering::Relaxed);
        let state = self.shared.state.lock().unwrap().clone();
        if state.settings != self.seen {
            (self.seen, self.edit) = (state.settings, state.settings);
        }
        let margin = egui::Frame::side_top_panel(ui.style()).inner_margin(egui::Margin::symmetric(18, 10));
        egui::Panel::top("header").frame(margin).show(ui, |ui| self.header(ui, &state));
        egui::Panel::bottom("footer").frame(margin).show(ui, |ui| self.footer(ui, &state));
        // The scroll bar stands in the right margin.
        let margin = egui::Margin { left: 18, right: 5, top: 14, bottom: 14 };
        let body = egui::Frame::central_panel(ui.style()).inner_margin(margin);
        egui::CentralPanel::default().frame(body).show(ui, |ui| {
            let always = egui::scroll_area::ScrollBarVisibility::AlwaysVisible;
            egui::ScrollArea::vertical().auto_shrink(false).scroll_bar_visibility(always).show(ui, |ui| {
                match self.page {
                    Page::Layers => return layers_view::show(ui, state.layer),
                    Page::Statistics => return self.statistics.show(ui, &self.store),
                    _ => {}
                }
                let Some(before) = self.edit else {
                    ui.add_space(60.0);
                    ui.vertical_centered(|ui| {
                        ui.heading(if state.problem.is_empty() { "Looking for the mouse" } else { &state.problem });
                    });
                    return;
                };
                let mut settings = before;
                match self.page {
                    Page::Pointer => self.pointer(ui, &state, &mut settings),
                    Page::Scrolling => self.scrolling(ui, &state, &mut settings),
                    Page::Live => self.live.show(ui, &self.shared, &self.commands),
                    Page::Layers | Page::Statistics => {}
                }
                if settings != before {
                    self.edit = Some(settings);
                    mouse::send(&self.commands, Command::Apply(settings));
                }
            });
        });
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        // The mouse goes back to its own shortcuts at once instead of three seconds later.
        self.shared.quit.store(true, Ordering::Relaxed);
        std::thread::sleep(Duration::from_millis(350));
        self.store.save();
    }
}

fn style(ctx: &egui::Context) {
    if let Ok(font) = std::fs::read(r"C:\Windows\Fonts\segoeui.ttf") {
        let mut fonts = egui::FontDefinitions::default();
        fonts.font_data.insert("segoe".into(), Arc::new(egui::FontData::from_owned(font)));
        fonts.families.get_mut(&egui::FontFamily::Proportional).unwrap().insert(0, "segoe".into());
        ctx.set_fonts(fonts);
    }
    ctx.all_styles_mut(|style| {
        for (kind, size) in [
            (egui::TextStyle::Body, 14.5),
            (egui::TextStyle::Button, 14.5),
            (egui::TextStyle::Heading, 19.0),
            (egui::TextStyle::Small, 12.5),
        ] {
            style.text_styles.get_mut(&kind).unwrap().size = size;
        }
        style.spacing.item_spacing = vec2(8.0, 7.0);
        style.spacing.button_padding = vec2(10.0, 5.0);
        style.spacing.interact_size.y = 29.0; // as high as a button, so that rows line up
        style.visuals.handle_shape = egui::style::HandleShape::Rect { aspect_ratio: 0.35 };
        style.visuals.slider_trailing_fill = true;
        // Beside the content, never over it.
        style.spacing.scroll =
            egui::style::ScrollStyle { bar_width: 10.0, bar_inner_margin: 8.0, ..egui::style::ScrollStyle::solid() };
    });
}

fn main() {
    #[cfg(debug_assertions)]
    if std::env::args().any(|argument| argument == "--windows") {
        return println!("{}", window_layer::describe());
    }
    let minimized = std::env::args().any(|argument| argument == "--minimized");
    let visiting = std::env::var_os("OPTOMOUSE_DATA").is_some();
    let Some(only_one) = startup::OnlyOne::acquire(visiting) else { return };
    let store = match Store::open() {
        Ok(store) => Arc::new(store),
        Err(error) => return startup::error_box(&error),
    };
    let viewport = egui::ViewportBuilder::default()
        .with_title("OptoMouse")
        .with_icon(egui::IconData { rgba: icon::rgba(64), width: 64, height: 64 })
        .with_inner_size([820.0, 760.0])
        .with_min_inner_size([820.0, 420.0]);
    #[cfg(debug_assertions)]
    let viewport = if shots::folder().is_some() {
        viewport.with_inner_size([820.0, 1000.0]).with_position([-4000.0, 100.0]).with_active(false).with_taskbar(false)
    } else {
        viewport
    };
    let options = eframe::NativeOptions { viewport, ..Default::default() };
    let result = eframe::run_native(
        "OptoMouse",
        options,
        Box::new(move |cc| {
            style(&cc.egui_ctx);
            Ok(Box::new(App::new(&cc.egui_ctx, only_one, store, minimized)))
        }),
    );
    if let Err(error) = result {
        startup::error_box(&format!("The window could not be opened. {error}"));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dpi_colors_meet_the_steps() {
        for (cpi, color) in STEPS {
            assert_eq!(dpi_color(cpi), color);
        }
        assert_eq!(dpi_color(100), STEPS[0].1);
        assert_eq!(dpi_color(9000), STEPS[5].1);
        assert_ne!(dpi_color(1000), dpi_color(800));
    }
}
