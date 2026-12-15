//! The boost curve: scroll speed across, distance per notch up. Two handles shape it, and the
//! latest rolls lie on it as dots.

use crate::mouse::Settings;
use crate::wheel_log::Roll;
use eframe::egui::{self, pos2, vec2, Align2, Color32, FontId, Pos2, Rect, Sense, Shape, Stroke, Ui};

const MAX_SPEED: f32 = 180.0;
const MAX_TIMES: f32 = 8.0;
pub const MAX_BOOST: u8 = 70;

/// Distance per notch compared to a plain mouse. The same curve as boost_for() in ../DAREU/firmware/wheel.c.
pub fn times(settings: &Settings, speed: f32) -> f32 {
    let (start, full) = (settings.start as f32, settings.full as f32);
    let x = ((speed - start) / (full - start)).clamp(0.0, 1.0);
    1.0 + settings.boost as f32 / 10.0 * x * x * (3.0 - 2.0 * x)
}

/// Keeps the boost's start below its end, by moving the one that was not touched.
pub fn set_start(settings: &mut Settings, start: f32) {
    settings.start = start.round().clamp(5.0, 170.0) as u8;
    settings.full = settings.full.max(settings.start + 5);
}

pub fn set_full(settings: &mut Settings, full: f32) {
    settings.full = full.round().clamp(10.0, MAX_SPEED) as u8;
    settings.start = settings.start.min(settings.full - 5);
}

pub fn show(ui: &mut Ui, settings: &mut Settings, rolls: &[Roll]) -> bool {
    let size = vec2(ui.available_width(), 236.0);
    let (area, _) = ui.allocate_exact_size(size, Sense::hover());
    let visuals = ui.visuals().clone();
    let accent = visuals.hyperlink_color;
    let painter = ui.painter_at(area);
    painter.rect_filled(area, 8.0, visuals.extreme_bg_color);
    let plot = Rect::from_min_max(area.min + vec2(40.0, 30.0), area.max - vec2(16.0, 28.0));
    let at = |speed: f32, times: f32| -> Pos2 {
        pos2(
            plot.left() + plot.width() * speed.min(MAX_SPEED) / MAX_SPEED,
            plot.bottom() - plot.height() * times / (MAX_TIMES + 0.4),
        )
    };
    let small = FontId::proportional(12.0);
    let grid = Stroke::new(1.0, visuals.weak_text_color().gamma_multiply(0.25));
    for line in [1.0, 2.0, 4.0, 6.0, 8.0] {
        painter.line_segment([at(0.0, line), at(MAX_SPEED, line)], grid);
        let label = format!("{line}×");
        painter.text(at(0.0, line) - vec2(6.0, 0.0), Align2::RIGHT_CENTER, label, small.clone(), visuals.weak_text_color());
    }
    for speed in (0..=180).step_by(30) {
        let place = pos2(at(speed as f32, 0.0).x, plot.bottom() + 6.0);
        painter.text(place, Align2::CENTER_TOP, speed, small.clone(), visuals.weak_text_color());
    }
    let note = "notches per second across, distance per notch up";
    painter.text(area.right_top() + vec2(-12.0, 8.0), Align2::RIGHT_TOP, note, small, visuals.weak_text_color());

    let mut changed = false;
    let mut handle = |ui: &mut Ui, name: &str, place: Pos2| -> Option<Pos2> {
        let spot = Rect::from_center_size(place, vec2(26.0, 26.0));
        let response = ui.interact(spot, ui.id().with(name), Sense::drag()).on_hover_cursor(egui::CursorIcon::Grab);
        let pointer = response.dragged().then(|| response.interact_pointer_pos()).flatten();
        changed |= pointer.is_some();
        pointer
    };
    let speed_at = |x: f32| (x - plot.left()) / plot.width() * MAX_SPEED;
    if let Some(pointer) = handle(ui, "start", at(settings.start as f32, 1.0)) {
        set_start(settings, speed_at(pointer.x));
    }
    if let Some(pointer) = handle(ui, "full", at(settings.full as f32, 1.0 + settings.boost as f32 / 10.0)) {
        set_full(settings, speed_at(pointer.x));
        let height = (plot.bottom() - pointer.y) / plot.height() * (MAX_TIMES + 0.4);
        settings.boost = ((height - 1.0) * 10.0).round().clamp(0.0, MAX_BOOST as f32) as u8;
    }

    let line = (0..=180).map(|speed| at(speed as f32, times(settings, speed as f32))).collect();
    painter.add(Shape::line(line, Stroke::new(2.0, accent)));
    let recent: Vec<_> = rolls.iter().filter(|roll| roll.notches > 1).collect();
    let recent = &recent[recent.len().saturating_sub(30)..];
    for (index, roll) in recent.iter().enumerate() {
        let newest = index + 1 == recent.len();
        let age = 0.15 + 0.45 * index as f32 / recent.len() as f32;
        let (radius, color): (f32, Color32) =
            if newest { (6.0, visuals.strong_text_color()) } else { (4.0, visuals.text_color().gamma_multiply(age)) };
        painter.circle_filled(at(roll.speed, times(settings, roll.speed)), radius, color);
    }
    for place in [at(settings.start as f32, 1.0), at(settings.full as f32, 1.0 + settings.boost as f32 / 10.0)] {
        painter.circle(place, 8.0, visuals.extreme_bg_color, Stroke::new(3.0, accent));
    }
    changed
}

#[cfg(test)]
mod tests {
    use super::*;

    const OWNERS: Settings =
        Settings { cpi: 1600, slow_cpi: 400, smoothness: 30, boost: 20, start: 55, full: 140, inertia: 0 };

    #[test]
    fn the_curve_is_flat_outside_the_handles() {
        assert_eq!(times(&OWNERS, 0.0), 1.0);
        assert_eq!(times(&OWNERS, 55.0), 1.0);
        assert_eq!(times(&OWNERS, 140.0), 3.0);
        assert_eq!(times(&OWNERS, 999.0), 3.0);
        assert!((times(&OWNERS, 97.5) - 2.0).abs() < 1e-3);
    }

    #[test]
    fn the_handles_never_cross() {
        let mut s = OWNERS;
        set_start(&mut s, 168.0);
        assert_eq!((s.start, s.full), (168, 173));
        set_full(&mut s, 3.0);
        assert_eq!((s.start, s.full), (5, 10));
        set_start(&mut s, 500.0);
        assert_eq!((s.start, s.full), (170, 175));
    }
}
