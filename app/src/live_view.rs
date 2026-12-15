//! The Live page: what the sensor and the wheel's contacts report at this moment.

use crate::live::{Contacts, Live, Surface, KEPT, SIDE};
use crate::mouse::{Command, Shared};
use eframe::egui::{
    self, pos2, vec2, Align2, Color32, ColorImage, FontId, Painter, Pos2, Rect, RichText, Sense, Shape, Stroke, StrokeKind,
    TextureHandle, TextureOptions, Ui, Vec2,
};
use std::sync::mpsc::Sender;

#[derive(Default)]
pub struct View {
    texture: Option<(u16, TextureHandle)>,
}

const GAP: f32 = 12.0;

impl View {
    pub fn show(&mut self, ui: &mut Ui, shared: &Shared, commands: &Sender<Command>) {
        let live = shared.live.lock().unwrap();
        let half = (ui.available_width() - GAP) / 2.0;
        ui.horizontal(|ui| {
            let newest = live.records.back().map(|record| record.surface);
            let (mark, text) = match newest {
                _ if live.video => ("●", "The sensor makes video. The pointer stands still."),
                Some(Surface::Touching) => ("●", "On the surface"),
                Some(Surface::Lifted) => ("▲", "Lifted"),
                _ => ("○", "Waiting for the sensor"),
            };
            ui.label(RichText::new(mark).color(ui.visuals().hyperlink_color));
            ui.label(text);
        });
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = GAP;
            let size = vec2(half, 262.0);
            trail(ui, &live, size);
            self.camera(ui, &live, size, commands);
        });
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = GAP;
            let size = vec2(half, 112.0);
            let quality = Chart { title: "Surface quality", hint: "Details the sensor recognizes", least: 100.0 };
            quality.show(ui, &live, size, |record| record.quality as f32);
            let exposure = Chart { title: "Exposure", hint: "Rises on dark surfaces and when lifted", least: 400.0 };
            exposure.show(ui, &live, size, |record| record.exposure as f32);
        });
        ui.add_space(4.0);
        contacts(ui, &live);
    }

    /// The picture of the surface under the mouse, or the button that starts it.
    fn camera(&mut self, ui: &mut Ui, live: &Live, size: Vec2, commands: &Sender<Command>) {
        let (area, painter) = card(ui, size, "Camera", "36 × 36 pixels, straight from the sensor");
        // Nothing is ever drawn over the picture. Words and the button have the column beside it.
        let spot = Rect::from_min_size(area.min, Vec2::splat(area.height()));
        let column = Rect::from_min_max(pos2(spot.right() + 14.0, area.top()), area.max);
        let (strong, weak) = (ui.visuals().strong_text_color(), ui.visuals().weak_text_color());
        painter.rect_stroke(spot, 0.0, Stroke::new(1.0, weak.gamma_multiply(0.4)), StrokeKind::Inside);
        if let Some((number, pixels)) = &live.picture {
            if self.texture.as_ref().is_none_or(|(shown, _)| shown != number) {
                let low = *pixels.iter().min().unwrap() as f32;
                let span = (*pixels.iter().max().unwrap() as f32 - low).max(1.0);
                let gray = |&pixel: &u8| Color32::from_gray(((pixel as f32 - low) / span * 255.0) as u8);
                let image = ColorImage::new([SIDE, SIDE], pixels.iter().map(gray).collect());
                match &mut self.texture {
                    Some((shown, texture)) => {
                        *shown = *number;
                        texture.set(image, TextureOptions::NEAREST);
                    }
                    none => *none = Some((*number, ui.ctx().load_texture("camera", image, TextureOptions::NEAREST))),
                }
            }
            if let Some((_, texture)) = &self.texture {
                let all = Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0));
                painter.image(texture.id(), spot, all, Color32::WHITE);
            }
        }
        let words = |top: f32, text: &str| {
            let text = painter.layout(text.to_owned(), FontId::proportional(13.0), weak, column.width());
            painter.galley(pos2(column.left(), top), text, weak);
        };
        if live.video {
            let rate = live.pictures_per_second().map_or("–".into(), |rate| format!("{rate:.0}"));
            let large = FontId::proportional(28.0);
            let rate = painter.text(column.min, Align2::LEFT_TOP, rate, large, strong);
            words(rate.bottom(), "pictures per second");
            words(rate.bottom() + 44.0, "Press any mouse button to stop.");
            return;
        }
        let button = Rect::from_min_size(column.min, vec2(column.width(), 34.0));
        if ui.put(button, egui::Button::new("Start video")).clicked() {
            crate::mouse::send(commands, Command::StartVideo);
        }
        words(button.bottom() + 10.0, "The pointer stands still meanwhile. Any mouse button ends it.");
        if live.picture.is_some() {
            words(button.bottom() + 84.0, "This is the last picture.");
        }
    }
}

/// Background, title and the area below them.
fn card(ui: &mut Ui, size: Vec2, title: &str, hint: &str) -> (Rect, Painter) {
    let (area, _) = ui.allocate_exact_size(size, Sense::hover());
    let painter = ui.painter_at(area);
    let visuals = ui.visuals();
    painter.rect_filled(area, 8.0, visuals.extreme_bg_color);
    let place = area.min + vec2(12.0, 8.0);
    let name = painter.text(place, Align2::LEFT_TOP, title, FontId::proportional(14.0), visuals.strong_text_color());
    let place = pos2(name.right() + 10.0, name.bottom());
    painter.text(place, Align2::LEFT_BOTTOM, hint, FontId::proportional(12.0), visuals.weak_text_color());
    (Rect::from_min_max(area.min + vec2(12.0, 32.0), area.max - vec2(12.0, 10.0)), painter)
}

/// The way of the mouse over the surface in the last seconds, in real size units.
fn trail(ui: &mut Ui, live: &Live, size: Vec2) {
    const SECONDS: u64 = 3;
    let (area, painter) = card(ui, size, "Movement", "The last 3 seconds");
    let (strong, weak, accent) =
        (ui.visuals().strong_text_color(), ui.visuals().weak_text_color(), ui.visuals().hyperlink_color);
    let Some(now) = live.records.back().map(|record| record.ms) else { return };
    let (mut at, mut points) = (Vec2::ZERO, vec![(now, Vec2::ZERO)]);
    for record in live.records.iter().filter(|record| record.ms + SECONDS * 1000 >= now) {
        if record.x != 0.0 || record.y != 0.0 {
            at += vec2(record.x, record.y);
            points.push((record.ms, at));
        }
    }
    let mut bounds = Rect::from_min_max(points[0].1.to_pos2(), points[0].1.to_pos2());
    points.iter().for_each(|(_, point)| bounds.extend_with(point.to_pos2()));
    // Points per millimeter. No closer than 40 mm across, so that small movements look small.
    let scale = (area.width() / bounds.width().max(40.0)).min((area.height() - 18.0) / bounds.height().max(20.0));
    let middle = area.center() - vec2(0.0, 8.0);
    let place = |point: Vec2| middle + (point - bounds.center().to_vec2()) * scale;
    for pair in points.windows(2) {
        let age = (now - pair[1].0) as f32 / (SECONDS * 1000) as f32;
        let color = accent.gamma_multiply(1.0 - 0.85 * age.clamp(0.0, 1.0));
        painter.line_segment([place(pair[0].1), place(pair[1].1)], Stroke::new(2.0, color));
    }
    painter.circle_filled(place(at), 4.5, strong);
    let unit = [1.0, 2.0, 5.0, 10.0, 20.0, 50.0, 100.0, 200.0];
    let bar = unit.into_iter().find(|unit| unit * scale > 36.0).unwrap_or(500.0);
    let left = area.left_bottom() - vec2(0.0, 4.0);
    painter.line_segment([left, left + vec2(bar * scale, 0.0)], Stroke::new(2.0, weak));
    let text = format!("{bar} mm");
    painter.text(left + vec2(bar * scale + 6.0, 4.0), Align2::LEFT_BOTTOM, text, FontId::proportional(12.0), weak);
    let speed: f32 = {
        let recent = live.records.iter().rev().take_while(|record| record.ms + 100 > now);
        recent.map(|record| record.x.hypot(record.y)).sum::<f32>() / 0.1 / 1000.0
    };
    let text = format!("{speed:.2} m/s");
    painter.text(area.right_bottom(), Align2::RIGHT_BOTTOM, text, FontId::proportional(13.0), strong);
}

struct Chart {
    title: &'static str,
    hint: &'static str,
    /// The scale shows at least this much.
    least: f32,
}

impl Chart {
    fn show(&self, ui: &mut Ui, live: &Live, size: Vec2, value: impl Fn(&crate::live::Record) -> f32) {
        const SPAN: u64 = KEPT - 1000;
        const BIN: u64 = 10;
        let (area, painter) = card(ui, size, self.title, self.hint);
        let (strong, weak, accent) =
            (ui.visuals().strong_text_color(), ui.visuals().weak_text_color(), ui.visuals().hyperlink_color);
        let Some(now) = live.records.back().map(|record| record.ms) else { return };
        // The mean of every 10 ms. Gaps stay empty.
        let mut bins: Vec<(u64, f32, u32)> = Vec::new();
        for record in &live.records {
            if record.surface == Surface::Unknown || record.ms + SPAN < now {
                continue;
            }
            match bins.last_mut() {
                Some(bin) if bin.0 == record.ms / BIN => (bin.1, bin.2) = (bin.1 + value(record), bin.2 + 1),
                _ => bins.push((record.ms / BIN, value(record), 1)),
            }
        }
        let bins: Vec<(u64, f32)> = bins.iter().map(|&(time, sum, count)| (time, sum / count as f32)).collect();
        let most = bins.iter().map(|bin| bin.1).fold(self.least, f32::max);
        let top = [100.0, 150.0, 200.0, 400.0, 800.0, 1500.0, 3000.0, 4100.0];
        let top = top.into_iter().find(|&top| top >= most).unwrap_or(most);
        let plot = Rect::from_min_max(area.min + vec2(34.0, 4.0), area.max - vec2(44.0, 2.0));
        let at = |(time, value): (u64, f32)| {
            let ago = now.saturating_sub(time * BIN) as f32 / SPAN as f32;
            pos2(plot.right() - plot.width() * ago, plot.bottom() - plot.height() * value / top)
        };
        let small = FontId::proportional(11.5);
        for line in [0.0, top] {
            let y = at((0, line)).y;
            painter.hline(plot.x_range(), y, Stroke::new(1.0, weak.gamma_multiply(0.25)));
            painter.text(pos2(plot.left() - 6.0, y), Align2::RIGHT_CENTER, line, small.clone(), weak);
        }
        for part in bins.chunk_by(|a, b| b.0 - a.0 < 8) {
            let points = part.iter().map(|&bin| at(bin)).collect();
            painter.add(Shape::line(points, Stroke::new(2.0, accent)));
        }
        let Some(&last) = bins.last() else { return };
        painter.circle_filled(at(last), 3.5, accent);
        let pointed = ui.input(|input| input.pointer.hover_pos()).filter(|place| plot.contains(*place));
        let shown = pointed.and_then(|place| {
            let near = |bin: &&(u64, f32)| (at(**bin).x - place.x).abs();
            bins.iter().min_by(|a, b| near(a).total_cmp(&near(b)))
        });
        if let Some(&bin) = shown {
            painter.vline(at(bin).x, plot.y_range(), Stroke::new(1.0, weak));
            painter.circle_filled(at(bin), 4.0, strong);
        }
        let text = format!("{:.0}", shown.unwrap_or(&last).1);
        let place = pos2(plot.right() + 8.0, at(*shown.unwrap_or(&last)).y.clamp(plot.top() + 6.0, plot.bottom() - 6.0));
        painter.text(place, Align2::LEFT_CENTER, text, FontId::proportional(14.0), strong);
    }
}

/// The last contact changes like on a logic analyzer: raw contacts thin, filtered ones thick.
fn contacts(ui: &mut Ui, live: &Live) {
    const SPAN: u64 = 400_000;
    let size = vec2(ui.available_width(), 118.0);
    let hint = "0.4 seconds up to the last change. Thin: the contacts. Thick: after the filter.";
    let (area, painter) = card(ui, size, "Wheel contacts", hint);
    let (text, weak, accent) =
        (ui.visuals().text_color(), ui.visuals().weak_text_color(), ui.visuals().hyperlink_color);
    let Some(last) = live.contacts.back() else {
        let place = area.center();
        painter.text(place, Align2::CENTER_CENTER, "Turn the wheel", FontId::proportional(14.0), weak);
        return;
    };
    let plot = Rect::from_min_max(area.min + vec2(20.0, 4.0), area.max - vec2(150.0, 4.0));
    let end = last.us + SPAN / 50;
    let x = |us: u64| plot.right() - plot.width() * (end - us) as f32 / SPAN as f32;
    let from = live.contacts.iter().rposition(|change| change.us + SPAN < end).unwrap_or(0);
    let shown: Vec<Contacts> = live.contacts.iter().skip(from).copied().collect();
    let lane = plot.height() / 2.0;
    for bit in 0..2 {
        let low = plot.top() + lane * (bit as f32 + 1.0) - 6.0;
        let steps = |pins: fn(&Contacts) -> u8, height: f32, stroke: Stroke| {
            let level = |change: &Contacts| low - height * (pins(change) >> bit & 1) as f32;
            let mut points: Vec<Pos2> = Vec::new();
            for change in &shown {
                let left = x(change.us.max(end.saturating_sub(SPAN)));
                if let Some(before) = points.last() {
                    points.push(pos2(left, before.y));
                }
                points.push(pos2(left, level(change)));
            }
            points.push(pos2(plot.right(), points.last().unwrap().y));
            painter.add(Shape::line(points, stroke));
        };
        steps(|change| change.filtered, lane - 16.0, Stroke::new(3.0, accent.gamma_multiply(0.75)));
        steps(|change| change.raw, lane - 16.0, Stroke::new(1.0, text));
        let name = ["A", "B"][bit];
        let place = pos2(area.left(), low - (lane - 16.0) / 2.0);
        painter.text(place, Align2::LEFT_CENTER, name, FontId::proportional(13.0), weak);
    }
    let place = pos2(plot.right() + 14.0, plot.center().y);
    painter.text(place, Align2::LEFT_BOTTOM, live.removed, FontId::proportional(20.0), ui.visuals().strong_text_color());
    painter.text(place, Align2::LEFT_TOP, "flickers filtered out", FontId::proportional(12.0), weak);
}
