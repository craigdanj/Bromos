//! The voice editor: the demo's parameter groups, shown only where they act on the
//! selected voice, as crug knobs and switches.

use crate::lab::groups::{shows, split, visible, Group, GROUPS, GUIRO_NOTE, RES1_NOTE};
use crate::params::{spec, BodyModel, BodyWaveform, Params, TransientType, Voice};
use crug::prelude::*;
use egui_crug as egui;
use egui::{RichText, Ui};

/// What changed in the editor this frame.
#[derive(Default)]
pub struct Changes {
    /// A parameter that alters the dry sound (redraw the waveform).
    pub sound: bool,
    /// Only a send changed.
    pub send: bool,
}

pub fn note(ui: &mut Ui, text: &str) {
    let pal = crug::theme(ui.ctx()).palette;
    ui.label(RichText::new(text).size(11.0).color(pal.text_dim));
}

/// Rough height of a group, to balance the two columns.
fn estimate(group: &Group, voice: Voice, p: &Params) -> f32 {
    let n = group
        .keys
        .iter()
        .filter(|(k, _)| shows(k, voice, p))
        .count() as f32;
    let note = if group.note.is_some() || group.title == "Body resonance 1" {
        34.0
    } else {
        0.0
    };
    70.0 + note + (n / 3.0).ceil() * 104.0
}

/// Draw every visible group for `voice`, in two columns. `original` supplies double-click defaults.
pub fn editor(
    ui: &mut Ui,
    voice: Voice,
    p: &mut Params,
    original: &Params,
    kit_id: &str,
    accent: egui::Color32,
) -> Changes {
    let mut ch = Changes::default();
    let groups: Vec<&Group> = GROUPS.iter().filter(|g| visible(g, voice, p)).collect();
    let mut heights = [0.0f32; 2];
    let mut cols: [Vec<&Group>; 2] = [vec![], vec![]];
    for g in groups {
        let c = if heights[0] <= heights[1] { 0 } else { 1 };
        heights[c] += estimate(g, voice, p);
        cols[c].push(g);
    }
    ui.columns(2, |columns| {
        for (col, list) in columns.iter_mut().zip(&cols) {
            for group in list {
                group_ui(col, group, voice, p, original, kit_id, accent, &mut ch);
                col.add_space(8.0);
            }
        }
    });
    ch
}

#[allow(clippy::too_many_arguments)]
fn group_ui(
    ui: &mut Ui,
    group: &Group,
    voice: Voice,
    p: &mut Params,
    original: &Params,
    kit_id: &str,
    accent: egui::Color32,
    ch: &mut Changes,
) {
    let guiro = group.title == "Clap structure" && kit_id == "latin" && voice == Voice::Clap;
    let title = if guiro { "Güiro scrape" } else { group.title };
    Module::new(title.to_uppercase())
        .id_salt(("group", group.title))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            if guiro {
                note(ui, GUIRO_NOTE);
            }
            if let Some(n) = group.note {
                note(ui, n);
            }
            if group.title == "Body resonance 1" {
                note(ui, RES1_NOTE);
            }
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = egui::vec2(6.0, 10.0);
                for &(key, label) in group.keys {
                    if !shows(key, voice, p) {
                        continue;
                    }
                    let (caption, tip) = split(label);
                    match key {
                        "bodyModel" => {
                            let mut i = (p.body_model == BodyModel::Modal) as usize;
                            ui.vertical(|ui| {
                                caption_line(ui, caption);
                                if ui
                                    .add(
                                        Segmented::new(&mut i, &["CLASSIC DRUM", "RESONANT PERC."])
                                            .segment_width(124.0)
                                            .accent(accent),
                                    )
                                    .changed()
                                {
                                    p.body_model = BodyModel::ALL[i];
                                    ch.sound = true;
                                }
                            });
                        }
                        "bodyWaveform" => {
                            let mut i = BodyWaveform::ALL
                                .iter()
                                .position(|w| *w == p.body_waveform)
                                .unwrap_or(0);
                            ui.vertical(|ui| {
                                caption_line(ui, caption);
                                if ui
                                    .add(
                                        Segmented::new(
                                            &mut i,
                                            &["SINE", "TRIANGLE", "SQUARE", "SAW"],
                                        )
                                        .segment_width(72.0)
                                        .accent(accent),
                                    )
                                    .changed()
                                {
                                    p.body_waveform = BodyWaveform::ALL[i];
                                    ch.sound = true;
                                }
                            });
                        }
                        "transientType" => {
                            let mut i = TransientType::ALL
                                .iter()
                                .position(|w| *w == p.transient_type)
                                .unwrap_or(0);
                            ui.vertical(|ui| {
                                caption_line(ui, caption);
                                if ui
                                    .add(
                                        Segmented::new(
                                            &mut i,
                                            &["NOISE CLICK", "TONAL KNOCK", "BLEND"],
                                        )
                                        .segment_width(94.0)
                                        .accent(accent),
                                    )
                                    .changed()
                                {
                                    p.transient_type = TransientType::ALL[i];
                                    ch.sound = true;
                                }
                            });
                        }
                        _ => {
                            let r = param_knob(ui, key, caption, p, original, accent);
                            let r = match tip {
                                Some(t) => r.on_hover_text(format!("{caption}: {t}")),
                                None => r.on_hover_text(label),
                            };
                            if r.changed() {
                                if key.ends_with("Send") {
                                    ch.send = true;
                                } else {
                                    ch.sound = true;
                                }
                            }
                        }
                    }
                }
            });
        });
}

fn caption_line(ui: &mut Ui, text: &str) {
    crug::caption(ui, &text.to_uppercase());
}

/// A knob bound to one numeric parameter, with the JS range, step and formatting.
pub fn param_knob(
    ui: &mut Ui,
    key: &str,
    caption: &str,
    p: &mut Params,
    original: &Params,
    accent: egui::Color32,
) -> egui::Response {
    let s = spec(key).expect("known parameter");
    let mut v = p.get(key).unwrap_or(s.min) as f32;
    let log = s.min > 0.0 && s.max / s.min >= 50.0;
    let key_owned = key.to_string();
    let mut k = Knob::new(&mut v, s.min as f32..=s.max as f32)
        .diameter(42.0)
        .accent(accent)
        .label(caption.to_uppercase())
        .default_value(original.get(key).unwrap_or(s.min) as f32)
        .step(s.step as f32)
        .formatter(move |x| crate::lab::groups::format(&key_owned, x as f64));
    if s.min < 0.0 && s.max > 0.0 {
        k = k.bipolar();
    }
    if log {
        k = k.logarithmic();
    }
    let r = labelled(
        ui,
        k,
        &crate::lab::groups::format(key, p.get(key).unwrap_or(s.min)),
        accent,
    );
    if r.changed() {
        // Snap to the slider grid, as the HTML range inputs do.
        let snapped = (s.min + ((v as f64 - s.min) / s.step).round() * s.step).clamp(s.min, s.max);
        let snapped = (snapped * 1e9).round() / 1e9;
        p.set(key, snapped);
    }
    r
}

/// A knob in a fixed-width cell with its current value printed underneath.
pub fn labelled(ui: &mut Ui, knob: Knob<'_>, value: &str, accent: egui::Color32) -> egui::Response {
    ui.allocate_ui_with_layout(
        egui::vec2(92.0, 96.0),
        egui::Layout::top_down(egui::Align::Center),
        |ui| {
            ui.spacing_mut().item_spacing.y = 2.0;
            let r = ui.add(knob);
            ui.label(RichText::new(value).size(11.0).color(accent));
            r
        },
    )
    .inner
}
