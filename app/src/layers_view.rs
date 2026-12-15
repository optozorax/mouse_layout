//! A picture of each layer. They are fixed in the firmware, see layout/README.md.

use crate::mouse::Layer;
use eframe::egui::{self, pos2, vec2, Align2, Color32, CornerRadius, FontId, Rect, RichText, Sense, Stroke, StrokeKind, Ui};

struct Picture {
    layer: Layer,
    name: &'static str,
    how: &'static str,
    color: Color32,
    /// Left, right, wheel, wheel button, DPI button.
    actions: [&'static str; 5],
    note: &'static str,
}

const PICTURES: [Picture; 4] = [
    Picture {
        layer: Layer::Tabs,
        name: "Tabs",
        how: "Hold the back side button",
        color: Color32::from_rgb(24, 190, 70),
        actions: ["New tab", "Close tab", "Previous / next tab", "Reopen closed tab", "Screenshot"],
        note: "",
    },
    Picture {
        layer: Layer::Windows,
        name: "Windows",
        how: "Hold the forward side button",
        color: Color32::from_rgb(235, 60, 50),
        actions: ["Drag the window", "Close the window", "Previous / next window", "Minimize", "Screenshot"],
        note: "Acts on the window under the pointer. The wheel follows the taskbar.",
    },
    Picture {
        layer: Layer::Both,
        name: "Volume and precision",
        how: "Hold both side buttons",
        color: Color32::from_rgb(50, 120, 255),
        actions: ["Click", "Click", "Volume", "Play / pause", "Screenshot"],
        note: "The pointer is slow.",
    },
    Picture {
        layer: Layer::Game,
        name: "Games",
        how: "Underside button, on and off",
        color: Color32::from_rgb(245, 80, 160),
        actions: ["Click", "Click", "Plain steps", "Click", "Next DPI"],
        note: "The side buttons are ordinary buttons 4 and 5. The DPI is only for this layer.",
    },
];

/// Name and color of each layer, for the statistics.
pub fn names() -> impl Iterator<Item = (Layer, &'static str, Option<Color32>)> {
    let layers = PICTURES.iter().map(|picture| (picture.layer, picture.name, Some(picture.color)));
    std::iter::once((Layer::None, "No layer", None)).chain(layers)
}

pub fn show(ui: &mut Ui, active: Layer) {
    ui.label("What the buttons do. Without a layer the DPI button takes a screenshot and the side buttons do nothing.");
    ui.add_space(4.0);
    let width = (ui.available_width() - 12.0) / 2.0;
    for pair in PICTURES.chunks(2) {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 12.0;
            for picture in pair {
                card(ui, picture, width, picture.layer == active);
            }
        });
        ui.add_space(12.0);
    }
}

fn card(ui: &mut Ui, picture: &Picture, width: f32, active: bool) {
    let (area, _) = ui.allocate_exact_size(vec2(width, 244.0), Sense::hover());
    let visuals = ui.visuals().clone();
    let edge = if active { Stroke::new(2.5, picture.color) } else { visuals.widgets.noninteractive.bg_stroke };
    ui.painter().rect(area, 10.0, visuals.extreme_bg_color, edge, StrokeKind::Inside);
    draw_mouse(ui, Rect::from_min_size(area.min + vec2(16.0, 34.0), vec2(86.0, 150.0)), picture);
    let text = Rect::from_min_max(area.min + vec2(122.0, 14.0), area.max - vec2(12.0, 10.0));
    let builder = egui::UiBuilder::new().max_rect(text).layout(egui::Layout::top_down(egui::Align::LEFT));
    // Painted over the space of the card, so it does not move what comes next.
    let ui = &mut ui.new_child(builder);
    ui.spacing_mut().item_spacing.y = 3.0;
    ui.spacing_mut().interact_size.y = 18.0;
    ui.label(RichText::new(picture.name).strong().size(17.0).color(picture.color));
    ui.label(RichText::new(picture.how).weak());
    ui.add_space(5.0);
    for (input, action) in ["Left", "Right", "Wheel", "Wheel click", "DPI button"].iter().zip(picture.actions) {
        ui.horizontal(|ui| {
            let (cell, _) = ui.allocate_exact_size(vec2(74.0, 19.0), Sense::hover());
            let font = egui::TextStyle::Body.resolve(ui.style());
            ui.painter().text(cell.left_center(), Align2::LEFT_CENTER, input, font, ui.visuals().weak_text_color());
            ui.label(action);
        });
    }
    if !picture.note.is_empty() {
        ui.add_space(3.0);
        ui.add(egui::Label::new(RichText::new(picture.note).weak().small()).wrap());
    }
}

/// From above, with the lit strip around the back and the buttons that switch the layer on.
fn draw_mouse(ui: &Ui, area: Rect, picture: &Picture) {
    let visuals = ui.visuals();
    let painter = ui.painter();
    let line = Stroke::new(1.5, visuals.weak_text_color());
    let body = area.shrink2(vec2(6.0, 0.0));
    let round = CornerRadius { nw: 34, ne: 34, sw: 38, se: 38 };
    painter.rect(body, round, visuals.faint_bg_color, line, StrokeKind::Inside);
    let split = body.top() + body.height() * 0.42;
    painter.line_segment([pos2(body.left() + 2.0, split), pos2(body.right() - 2.0, split)], line);
    painter.line_segment([pos2(body.center().x, body.top() + 2.0), pos2(body.center().x, split)], line);
    let wheel = Rect::from_center_size(pos2(body.center().x, body.top() + 32.0), vec2(11.0, 28.0));
    painter.rect(wheel, 5.0, picture.color, line, StrokeKind::Outside);
    let dpi = Rect::from_center_size(pos2(body.center().x, split + 11.0), vec2(10.0, 7.0));
    painter.rect(dpi, 2.0, visuals.extreme_bg_color, line, StrokeKind::Inside);
    for (k, held) in [(0.0, Layer::Windows), (1.0, Layer::Tabs)] {
        let key = Rect::from_min_size(pos2(body.left() - 5.0, body.top() + 52.0 + 27.0 * k), vec2(8.0, 24.0));
        let on = picture.layer == held || picture.layer == Layer::Both;
        painter.rect(key, 3.0, if on { picture.color } else { visuals.extreme_bg_color }, line, StrokeKind::Inside);
    }
    for k in 0..11 {
        let angle = std::f32::consts::PI * (k as f32 + 0.5) / 11.0;
        let center = pos2(body.center().x, body.bottom() - 36.0);
        let spot = center + vec2(angle.cos() * 29.0, angle.sin() * 28.0);
        let shade = if k % 3 == 0 { 1.0 } else { 0.4 };
        painter.circle_filled(spot, 3.4, picture.color.gamma_multiply(shade));
    }
    if picture.layer == Layer::Game {
        let below = pos2(area.center().x, area.bottom() + 12.0);
        painter.text(below, Align2::CENTER_CENTER, "underside", FontId::proportional(12.0), visuals.weak_text_color());
    }
}
