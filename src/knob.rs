//! A knob: drag up or down to turn it, double-click to reset, click its
//! value to type one. egui has no knob, so it's painted here, in the active
//! visuals' colours. Also the horizontal slider used for levels.

use crate::graph::Knob;
use egui::text::{CCursor, CCursorRange};
use egui::{Rect, Response, Sense, Stroke, Ui, Vec2, pos2, vec2};
use std::f32::consts::PI;

pub const SIZE: Vec2 = vec2(52.0, 66.0);
const RADIUS: f32 = 15.0;
/// The knob turns 270°, from bottom left to bottom right.
const SWEEP: f32 = 1.5 * PI;

fn to_unit(spec: &Knob, value: f32) -> f32 {
    if spec.log {
        (value / spec.min).ln() / (spec.max / spec.min).ln()
    } else {
        (value - spec.min) / (spec.max - spec.min)
    }
    .clamp(0.0, 1.0)
}

fn from_unit(spec: &Knob, t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    if spec.log { spec.min * (spec.max / spec.min).powf(t) } else { spec.min + t * (spec.max - spec.min) }
}

pub fn format(spec: &Knob, value: f32) -> String {
    let (value, unit) = if spec.unit == "Hz" && value >= 1000.0 { (value / 1000.0, "kHz") } else { (value, spec.unit) };
    let digits = if value.abs() >= 100.0 {
        0
    } else if value.abs() >= 10.0 {
        1
    } else {
        2
    };
    let space = if unit.is_empty() || unit == "%" || unit == "×" || unit.starts_with(':') { "" } else { " " };
    format!("{value:.digits$}{space}{unit}")
}

/// A typed value, in the knob's units or bare ("1.5k", "1.5 kHz", "-6 dB",
/// "35%"), held to the knob's range.
pub fn parse(spec: &Knob, text: &str) -> Option<f32> {
    let text = text.trim().to_lowercase().replace([' ', '×'], "").replace('−', "-");
    let text = text.trim_end_matches(":1").trim_end_matches(['%', 'x']);
    let text = ["db", "ms", "hz", "q"].iter().find_map(|unit| text.strip_suffix(unit)).unwrap_or(text);
    let (text, scale) = match text.strip_suffix('k') {
        Some(text) => (text, 1000.0),
        None => (text, 1.0),
    };
    let value = text.parse::<f32>().ok()? * scale;
    value.is_finite().then(|| value.clamp(spec.min, spec.max))
}

/// Shows a knob; the response is `changed()` when it was turned or typed.
pub fn knob(ui: &mut Ui, spec: &Knob, value: &mut f32) -> Response {
    let (rect, mut response) = ui.allocate_exact_size(SIZE, Sense::click_and_drag());
    let value_rect =
        Rect::from_center_size(pos2(rect.center().x, rect.top() + 2.0 * RADIUS + 26.0), vec2(SIZE.x, 16.0));

    // Clicking the value types one; Enter or clicking away sets it, Escape doesn't.
    let typing_id = response.id.with("typing");
    let edit_id = response.id.with("typed");
    let mut typing: Option<String> = ui.data(|d| d.get_temp(typing_id));
    let mut opened = false;
    if typing.is_none() && response.clicked() && response.interact_pointer_pos().is_some_and(|p| value_rect.contains(p))
    {
        let text = format(spec, *value);
        let mut state = egui::text_edit::TextEditState::load(ui.ctx(), edit_id).unwrap_or_default();
        state.cursor.set_char_range(Some(CCursorRange::two(CCursor::new(0), CCursor::new(text.chars().count()))));
        state.store(ui.ctx(), edit_id);
        typing = Some(text);
        opened = true;
    }
    if let Some(text) = &mut typing {
        let edit = egui::TextEdit::singleline(text)
            .id(edit_id)
            .font(egui::TextStyle::Small)
            .horizontal_align(egui::Align::Center)
            .margin(vec2(2.0, 1.0));
        let edited = ui.put(value_rect, edit);
        if opened {
            edited.request_focus();
        }
        if edited.lost_focus() {
            if !ui.input(|i| i.key_pressed(egui::Key::Escape))
                && let Some(new) = parse(spec, text)
                && new != *value
            {
                *value = new;
                response.mark_changed();
            }
            typing = None;
        }
    }
    ui.data_mut(|d| match &typing {
        Some(text) => {
            d.insert_temp(typing_id, text.clone());
        }
        None => d.remove::<String>(typing_id),
    });

    if response.dragged() {
        // A full turn over 200 px, finer with Shift.
        let fine = if ui.input(|i| i.modifiers.shift) { 0.1 } else { 1.0 };
        let t = to_unit(spec, *value) - response.drag_delta().y / 200.0 * fine;
        let new = from_unit(spec, t);
        if new != *value {
            *value = new;
            response.mark_changed();
        }
    }
    if response.double_clicked() && *value != spec.default {
        *value = spec.default;
        response.mark_changed();
    }
    let response = response.on_hover_text(format!(
        "{}: {}\nDrag to turn, Shift for fine, double-click to reset, click the value to type one",
        spec.name,
        format(spec, *value)
    ));

    if ui.is_rect_visible(rect) {
        let visuals = ui.style().interact(&response);
        let accent = ui.visuals().selection.bg_fill;
        let center = pos2(rect.center().x, rect.top() + RADIUS + 2.0);
        let painter = ui.painter();
        let t = to_unit(spec, *value);
        let start = 0.75 * PI;
        let arc = |from: f32, to: f32| -> Vec<egui::Pos2> {
            let steps = 24;
            (0..=steps)
                .map(|i| {
                    let a = from + (to - from) * i as f32 / steps as f32;
                    center + Vec2::angled(a) * (RADIUS + 3.0)
                })
                .collect()
        };
        painter.add(egui::Shape::line(arc(start, start + SWEEP), Stroke::new(3.0, ui.visuals().extreme_bg_color)));
        if t > 0.0 {
            painter.add(egui::Shape::line(arc(start, start + SWEEP * t), Stroke::new(3.0, accent)));
        }
        painter.circle(center, RADIUS - 1.0, visuals.bg_fill, visuals.bg_stroke);
        let angle = start + SWEEP * t;
        painter.line_segment(
            [center + Vec2::angled(angle) * 4.0, center + Vec2::angled(angle) * (RADIUS - 4.0)],
            Stroke::new(2.5, visuals.fg_stroke.color),
        );
        let small = egui::TextStyle::Small.resolve(ui.style());
        let text = ui.visuals().text_color();
        painter.text(
            pos2(rect.center().x, rect.top() + 2.0 * RADIUS + 8.0),
            egui::Align2::CENTER_TOP,
            spec.name,
            small.clone(),
            text,
        );
        if typing.is_none() {
            painter.text(
                pos2(rect.center().x, rect.top() + 2.0 * RADIUS + 20.0),
                egui::Align2::CENTER_TOP,
                format(spec, *value),
                small,
                ui.visuals().weak_text_color(),
            );
        }
    }
    response
}

/// A level as a horizontal slider, its value typed by clicking it and held
/// to the range; double-click the slider to reset.
pub fn slider(ui: &mut Ui, spec: &Knob, value: &mut f32) -> Response {
    ui.label(egui::RichText::new(spec.name).small());
    let mut response = ui.add(
        egui::Slider::new(value, spec.min..=spec.max)
            .logarithmic(spec.log)
            .custom_formatter(|v, _| format(spec, v as f32))
            .custom_parser(|text| parse(spec, text).map(f64::from)),
    );
    if response.double_clicked() && *value != spec.default {
        *value = spec.default;
        response.mark_changed();
    }
    response.on_hover_text(format!("{}: {}\nDouble-click to reset", spec.name, format(spec, *value)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::graph::Kind;

    #[test]
    fn log_knobs_round_trip() {
        let spec = &Kind::Filter.knobs()[0];
        for v in [20.0, 440.0, 1000.0, 20000.0] {
            assert!((from_unit(spec, to_unit(spec, v)) - v).abs() < v * 1e-4);
        }
    }

    #[test]
    fn typed_values_read_in_units_and_stay_in_range() {
        let freq = &Kind::Filter.knobs()[0];
        assert_eq!(parse(freq, "1.5k"), Some(1500.0));
        assert_eq!(parse(freq, "1.50 kHz"), Some(1500.0));
        assert_eq!(parse(freq, "440 Hz"), Some(440.0));
        assert_eq!(parse(freq, "99999999"), Some(20000.0));
        assert_eq!(parse(freq, "-5"), Some(20.0));
        let gain = &Kind::Gain.knobs()[0];
        assert_eq!(parse(gain, "-6 dB"), Some(-6.0));
        assert_eq!(parse(gain, "−6"), Some(-6.0));
        assert_eq!(parse(gain, "100"), Some(24.0));
        assert_eq!(parse(&Kind::Delay.knobs()[1], "35%"), Some(35.0));
        assert_eq!(parse(gain, "loud"), None);
    }

    #[test]
    fn values_read_naturally() {
        let freq = &Kind::Filter.knobs()[0];
        assert_eq!(format(freq, 1500.0), "1.50 kHz");
        assert_eq!(format(&Kind::Gain.knobs()[0], -6.0), "-6.00 dB");
        assert_eq!(format(&Kind::Delay.knobs()[1], 35.0), "35.0%");
    }
}
