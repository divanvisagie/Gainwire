//! The visualiser along the bottom: the note being played, how far off it
//! is, and an oscilloscope. Not a tuner with a target, just what the guitar
//! is doing; A4's frequency is set in the strip itself.

use serde::{Deserialize, Serialize};

/// What the scope draws.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Scope {
    Input,
    #[default]
    Output,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub shown: bool,
    /// The frequency of A above middle C.
    pub a4: f32,
    pub scope: Scope,
}

impl Default for Settings {
    fn default() -> Self {
        Self { shown: true, a4: 440.0, scope: Scope::Output }
    }
}

const NAMES: [&str; 12] = ["C", "C♯", "D", "D♯", "E", "F", "F♯", "G", "G♯", "A", "A♯", "B"];

/// How much of the signal to keep and look at, in samples.
const HISTORY: usize = 4096;
/// The pitch detector's window: two of the lowest periods it finds.
const WINDOW: usize = 2048;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Note {
    pub name: &'static str,
    pub octave: i32,
    /// -50 to +50.
    pub cents: f32,
    pub freq: f32,
}

impl Note {
    pub fn from_freq(freq: f32, a4: f32) -> Note {
        let midi = 69.0 + 12.0 * (freq / a4).log2();
        let nearest = midi.round();
        let n = nearest as i32;
        Note {
            name: NAMES[n.rem_euclid(12) as usize],
            octave: n.div_euclid(12) - 1,
            cents: (midi - nearest) * 100.0,
            freq,
        }
    }
}

/// The fundamental of `x`, by YIN (de Cheveigné and Kawahara, 2002), or
/// `None` for silence or noise.
pub fn pitch(x: &[f32], rate: f32) -> Option<f32> {
    let rms = (x.iter().map(|v| v * v).sum::<f32>() / x.len() as f32).sqrt();
    if rms < 0.004 {
        return None;
    }
    let half = x.len() / 2;
    // Nothing above 1.4 kHz: past a guitar's highest fundamental.
    let min_tau = (rate / 1400.0) as usize;
    let mut d = vec![0f32; half];
    for (tau, slot) in d.iter_mut().enumerate().skip(1) {
        *slot = x[..half].iter().zip(&x[tau..tau + half]).map(|(a, b)| (a - b) * (a - b)).sum();
    }
    // Cumulative mean normalised difference.
    let mut sum = 0.0;
    d[0] = 1.0;
    for (tau, slot) in d.iter_mut().enumerate().skip(1) {
        sum += *slot;
        *slot = if sum > 0.0 { *slot * tau as f32 / sum } else { 1.0 };
    }
    let mut tau = min_tau.max(2);
    while tau < half - 1 {
        if d[tau] < 0.15 {
            while tau + 1 < half - 1 && d[tau + 1] < d[tau] {
                tau += 1;
            }
            // Between samples, by a parabola through the minimum.
            let (a, b, c) = (d[tau - 1], d[tau], d[tau + 1]);
            let shift = (a - c) / (2.0 * (a - 2.0 * b + c));
            let tau = tau as f32 + if shift.is_finite() { shift.clamp(-1.0, 1.0) } else { 0.0 };
            return Some(rate / tau);
        }
        tau += 1;
    }
    None
}

/// The signal as the visualiser has seen it, and the note in it.
pub struct Analyser {
    input: Vec<f32>,
    output: Vec<f32>,
    note: Option<Note>,
    /// When the last note was heard, to let it fade rather than flicker.
    heard: f64,
}

impl Default for Analyser {
    fn default() -> Self {
        Self { input: vec![0.0; HISTORY], output: vec![0.0; HISTORY], note: None, heard: 0.0 }
    }
}

impl Analyser {
    /// Takes in what the audio thread tapped since the last frame.
    pub fn feed(&mut self, taps: &mut rtrb::Consumer<[f32; 2]>, rate: f32, a4: f32, now: f64) {
        let n = taps.slots();
        if n == 0 {
            return;
        }
        if let Ok(chunk) = taps.read_chunk(n) {
            let (a, b) = chunk.as_slices();
            for [i, o] in a.iter().chain(b).copied() {
                self.input.push(i);
                self.output.push(o);
            }
            chunk.commit_all();
        }
        let extra = self.input.len().saturating_sub(HISTORY);
        self.input.drain(..extra);
        self.output.drain(..extra);
        let window = &self.input[HISTORY - WINDOW..];
        match pitch(window, rate) {
            Some(freq) => {
                let note = Note::from_freq(freq, a4);
                // Ease the needle, unless the note itself changed.
                self.note = Some(match self.note {
                    Some(old) if old.name == note.name && old.octave == note.octave => {
                        Note { cents: old.cents + (note.cents - old.cents) * 0.35, ..note }
                    }
                    _ => note,
                });
                self.heard = now;
            }
            None if now - self.heard > 0.6 => self.note = None,
            None => {}
        }
    }

    /// For screenshots (`GAINWIRE_DEMO_NOTE=110.6`): as if that note were
    /// being played through the default rig's shaper.
    pub fn demo(freq: f32, a4: f32) -> Self {
        let rate = 48_000.0;
        let input: Vec<f32> = (0..HISTORY)
            .map(|i| {
                let t = i as f32 / rate;
                (1..6).map(|h| (std::f32::consts::TAU * freq * h as f32 * t).sin() / h as f32).sum::<f32>() * 0.3
            })
            .collect();
        let output = input.iter().map(|x| (x * 8.0).tanh() * 0.25).collect();
        let note = pitch(&input[HISTORY - WINDOW..], rate).map(|f| Note::from_freq(f, a4));
        Self { input, output, note, heard: f64::MAX }
    }

    pub fn clear(&mut self) {
        *self = Self::default();
    }

    pub fn show(&self, ui: &mut egui::Ui, settings: &mut Settings, running: bool) -> bool {
        let mut changed = false;
        let visuals = ui.visuals().clone();
        let accent = visuals.selection.bg_fill;
        let height = ui.available_height();
        ui.horizontal(|ui| {
            ui.set_height(height);
            // The note.
            ui.vertical(|ui| {
                ui.set_width(150.0);
                let (name, detail) = match self.note {
                    Some(n) => (format!("{}{}", n.name, n.octave), format!("{:+.0} cents · {:.1} Hz", n.cents, n.freq)),
                    None if running => ("–".into(), "Play a note".into()),
                    None => ("–".into(), "Amp off".into()),
                };
                ui.label(egui::RichText::new(name).size(34.0).strong());
                ui.weak(detail);
                // How far off, -50 to +50 cents.
                let (rect, _) = ui.allocate_exact_size(egui::vec2(140.0, 10.0), egui::Sense::hover());
                let painter = ui.painter();
                painter.rect_filled(rect, 3.0, visuals.extreme_bg_color);
                painter.line_segment(
                    [rect.center_top(), rect.center_bottom()],
                    egui::Stroke::new(1.0, visuals.weak_text_color()),
                );
                if let Some(n) = self.note {
                    let x = rect.center().x + n.cents / 50.0 * rect.width() / 2.0;
                    let close = n.cents.abs() < 5.0;
                    let color = if close { accent } else { visuals.warn_fg_color };
                    painter.rect_filled(
                        egui::Rect::from_center_size(egui::pos2(x, rect.center().y), egui::vec2(4.0, 12.0)),
                        1.0,
                        color,
                    );
                }
            });
            ui.separator();
            // Its settings.
            ui.vertical(|ui| {
                // Labels as tall as the buttons beside them, as in the device bar.
                let height = ui.text_style_height(&egui::TextStyle::Button) + 2.0 * ui.spacing().button_padding.y;
                let label = |ui: &mut egui::Ui, text: &str| {
                    ui.allocate_ui_with_layout(
                        egui::vec2(44.0, height),
                        egui::Layout::left_to_right(egui::Align::Center),
                        |ui| ui.label(text),
                    );
                };
                ui.with_layout(egui::Layout::left_to_right(egui::Align::Min), |ui| {
                    label(ui, "A4");
                    changed |= ui
                        .add(egui::DragValue::new(&mut settings.a4).range(400.0..=480.0).speed(0.1).suffix(" Hz"))
                        .on_hover_text("The pitch notes are named from")
                        .changed();
                });
                ui.with_layout(egui::Layout::left_to_right(egui::Align::Min), |ui| {
                    label(ui, "Scope");
                    for (scope, label) in [(Scope::Input, "Input"), (Scope::Output, "Output")] {
                        if ui.selectable_label(settings.scope == scope, label).clicked() && settings.scope != scope {
                            settings.scope = scope;
                            changed = true;
                        }
                    }
                });
            });
            ui.separator();
            self.scope(ui, settings.scope);
        });
        changed
    }

    /// The waveform, lined up on a rising zero crossing so it holds still.
    fn scope(&self, ui: &mut egui::Ui, scope: Scope) {
        let size = ui.available_size();
        let (rect, _) = ui.allocate_exact_size(size, egui::Sense::hover());
        let visuals = ui.visuals();
        let painter = ui.painter_at(rect);
        painter.rect_filled(rect, 4.0, visuals.extreme_bg_color);
        painter.line_segment([rect.left_center(), rect.right_center()], egui::Stroke::new(1.0, visuals.faint_bg_color));
        let x = match scope {
            Scope::Input => &self.input,
            Scope::Output => &self.output,
        };
        let shown = 1024;
        let search = &x[HISTORY - shown - 1024..HISTORY - shown];
        let start = search.windows(2).rposition(|w| w[0] <= 0.0 && w[1] > 0.0).unwrap_or(0) + HISTORY - shown - 1024;
        let peak = x[start..start + shown].iter().fold(0.05f32, |m, v| m.max(v.abs()));
        let points: Vec<egui::Pos2> = x[start..start + shown]
            .iter()
            .enumerate()
            .map(|(i, v)| {
                egui::pos2(
                    rect.left() + i as f32 / shown as f32 * rect.width(),
                    rect.center().y - v / peak * rect.height() * 0.45,
                )
            })
            .collect();
        painter.add(egui::Shape::line(points, egui::Stroke::new(1.5, visuals.selection.bg_fill)));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f32::consts::TAU;

    fn guitar(freq: f32, rate: f32) -> Vec<f32> {
        // A fundamental with strong harmonics, as a plucked string has.
        (0..WINDOW)
            .map(|i| {
                let t = i as f32 / rate;
                (1..6).map(|h| (TAU * freq * h as f32 * t).sin() / h as f32).sum::<f32>() * 0.3
            })
            .collect()
    }

    #[test]
    fn finds_the_strings_of_a_guitar() {
        let rate = 48_000.0;
        for freq in [82.41, 110.0, 146.83, 196.0, 246.94, 329.63] {
            let found = pitch(&guitar(freq, rate), rate).expect("a pitch");
            assert!((found - freq).abs() / freq < 0.005, "{freq} heard as {found}");
        }
    }

    #[test]
    fn silence_has_no_pitch() {
        assert_eq!(pitch(&vec![0.0; WINDOW], 48_000.0), None);
    }

    #[test]
    fn names_notes_from_a4() {
        let e = Note::from_freq(82.41, 440.0);
        assert_eq!((e.name, e.octave), ("E", 2));
        assert!(e.cents.abs() < 1.0);
        let a = Note::from_freq(432.0, 432.0);
        assert_eq!((a.name, a.octave), ("A", 4));
        let sharp = Note::from_freq(440.0 * 2f32.powf(20.0 / 1200.0), 440.0);
        assert!((sharp.cents - 20.0).abs() < 0.5);
    }
}
