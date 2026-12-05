//! The voice editor: the demo's parameter groups, shown only where they act on the
//! selected voice, as crug knobs and switches.

use crate::params::{spec, BodyModel, BodyWaveform, Params, TransientType, Voice};
use crug::prelude::*;
use egui::{RichText, Ui};

pub struct Group {
    pub title: &'static str,
    /// `(key, label)`; the label's text before " (" is the knob caption, the rest a tooltip.
    pub keys: &'static [(&'static str, &'static str)],
    pub note: Option<&'static str>,
}

macro_rules! res {
    ($n:literal) => {
        Group {
            title: concat!("Body resonance ", $n),
            keys: &[
                (
                    concat!("resonance", $n, "Ratio"),
                    "Pitch ratio (× body frequency)",
                ),
                (concat!("resonance", $n, "Level"), "Added resonance level"),
                (concat!("resonance", $n, "Decay"), "Ring decay"),
            ],
            note: None,
        }
    };
}

const RES1_NOTE: &str = "Add up to five ringing tones to the existing body. Ratio follows body pitch; each tone has its own decay. Level 0 disables a tone. Body level controls them all.";
const SWEEP_NOTE: &str = "Sweep starts brighter (+) or darker (−), then returns to the low-pass setting. Amount 0 disables it. Works at 100% hit strength too.";

pub const GROUPS: &[Group] = &[
    Group {
        title: "Effect sends",
        keys: &[("delaySend", "Delay send (amount sent to echo)"), ("reverbSend", "Reverb send (amount sent to room)")],
        note: Some("0% is dry. Raise a send to add echo or space to this instrument’s next hits. Shared effect settings are beside the sequencer. WAV export and the waveform remain dry."),
    },
    Group { title: "Sound model", keys: &[("bodyModel", "Body model (source of the ringing tone)")], note: None },
    Group {
        title: "Hand percussion",
        keys: &[("strikePosition", "Strike position (centre → edge)"), ("damping", "Damping (open → muted)")],
        note: Some("Centre favours the low body; edge emphasises upper ringing tones. Damping shortens the body and damps higher tones faster. These are synthesized approximations."),
    },
    Group {
        title: "Pitch bend",
        keys: &[
            ("pitchBendSemitones", "Bend amount (down − / up +)"),
            ("pitchBendTime", "Bend rise (time to reach peak)"),
            ("pitchBendRelease", "Bend return (time back to tuning)"),
        ],
        note: Some("A second pitch motion: rises or falls to the bend amount, then returns to the tuning. Amount 0 switches it off. Try Bayan bend with 0 versus +7 semitones."),
    },
    Group {
        title: "Tone & pitch",
        keys: &[
            ("frequency", "Frequency"),
            ("pitchSweepSemitones", "Pitch sweep"),
            ("pitchDecay", "Sweep time"),
            ("pitchCurve", "Sweep curve"),
            ("tone", "Body tone"),
        ],
        note: None,
    },
    Group {
        title: "Body oscillator",
        keys: &[
            ("bodyWaveform", "Waveform (raw tonal character)"),
            ("bodyWaveformMix", "Shape blend (original → selected wave)"),
            ("bodyPulseWidth", "Pulse width (square shape / hollow tone)"),
        ],
        note: Some("Sine is round; triangle adds gentle edges; square is hollow; saw is buzzy. Blend 0% keeps the original sine-based body; 100% uses the selected wave. Pulse width only affects square (50% is symmetric). Raise Body level to hear it; works at 100% hit strength. Added resonances keep their sine tone."),
    },
    Group {
        title: "FM synthesis",
        keys: &[("fmDepth", "FM depth (0 = off)"), ("fmRatio", "FM ratio (× body frequency)"), ("fmDecay", "FM decay (attack complexity)")],
        note: Some("Adds a complex or metallic attack to the original tonal body. Depth 0 is off; larger depth adds more modulation. Ratio changes character; decay sets how quickly it settles. Try Tom: depth 1, ratio 1.4, decay 120 ms. Works at 100% intensity."),
    },
    Group { title: "Body", keys: &[("bodyLevel", "Body level"), ("attack", "Body attack"), ("bodyDecay", "Body decay")], note: None },
    res!(1),
    res!(2),
    res!(3),
    res!(4),
    res!(5),
    Group { title: "Noise", keys: &[("noiseLevel", "Noise level"), ("noiseAttack", "Noise attack"), ("noiseDecay", "Noise decay")], note: None },
    Group {
        title: "Clap structure",
        keys: &[
            ("burstCount", "Burst count"),
            ("burstSpacing", "Burst spacing"),
            ("burstDecay", "Burst decay"),
            ("tailLevel", "Tail level"),
            ("tailDecay", "Tail decay"),
            ("burstVariation", "Burst variation"),
        ],
        note: None,
    },
    Group {
        title: "Metallic source",
        keys: &[
            ("metalMix", "Metal / noise balance"),
            ("metalDetune", "Detune"),
            ("metalDamping", "Damping"),
            ("metalHighpass", "Metal high-pass"),
            ("metalLowpass", "Metal low-pass"),
            ("metalFilterEnvAmount", "Metal sweep (+ bright / − dark start)"),
            ("metalFilterEnvDecay", "Metal sweep decay"),
        ],
        note: Some(SWEEP_NOTE),
    },
    Group {
        title: "Noise filter",
        keys: &[
            ("noiseHighpass", "High-pass"),
            ("noiseLowpass", "Low-pass"),
            ("noiseResonance", "Resonance"),
            ("noiseFilterEnvAmount", "Noise sweep (+ bright / − dark start)"),
            ("noiseFilterEnvDecay", "Noise sweep decay"),
        ],
        note: Some(SWEEP_NOTE),
    },
    Group {
        title: "Transient",
        keys: &[
            ("transientType", "Impact type"),
            ("transientTone", "Noise tone (dark → bright)"),
            ("transientFrequency", "Knock frequency"),
            ("transientMix", "Blend (noise → tonal)"),
            ("transientLevel", "Transient level"),
            ("transientDecay", "Transient decay"),
        ],
        note: Some("Shapes the initial impact, even at 100% strength. Raise Transient level to hear it clearly; it does not change the drum body."),
    },
    Group {
        title: "Velocity response",
        keys: &[
            ("velocityToBrightness", "Brightness response (darker on softer hits)"),
            ("velocityToTransient", "Transient response (gentler click on softer hits)"),
        ],
        note: Some("Only affects hits below 100% strength. Higher values soften quiet hits more. Try 35% Hit strength and compare 0 with 1. In the sequencer, each step uses its own strength."),
    },
    Group { title: "Output", keys: &[("drive", "Drive"), ("volume", "Level")], note: None },
];

/// Whether the demo shows `group` for this voice.
pub fn visible(group: &Group, voice: Voice, p: &Params) -> bool {
    let modal = p.body_model == BodyModel::Modal;
    match group.title {
        "Hand percussion" => modal,
        "Body oscillator" | "FM synthesis" => !modal && voice.has_fm(),
        "Metallic source" => !modal && voice.is_hat(),
        "Clap structure" => !modal && voice == Voice::Clap,
        t if t.starts_with("Body resonance") => modal || voice.has_resonances(),
        _ => true,
    }
}

/// Whether the demo shows a control inside a visible group.
fn shows(key: &str, voice: Voice, p: &Params) -> bool {
    let modal = p.body_model == BodyModel::Modal;
    match key {
        "tone" => !modal,
        "noiseDecay" => modal || voice != Voice::Clap,
        "bodyWaveformMix" => p.body_waveform != BodyWaveform::Sine,
        "bodyPulseWidth" => p.body_waveform == BodyWaveform::Square,
        "transientTone" => p.transient_type != TransientType::Tonal,
        "transientFrequency" => p.transient_type != TransientType::Noise,
        "transientMix" => p.transient_type == TransientType::Blend,
        _ => true,
    }
}

/// The demo's value formatting.
pub fn format(key: &str, v: f64) -> String {
    let ms = |v: f64| format!("{} ms", (v * 1000.0).round());
    let pct = |v: f64| format!("{}%", (v * 100.0).round());
    match key {
        "pitchBendSemitones" => format!("{}{:.1} st", if v > 0.0 { "+" } else { "" }, v),
        "pitchBendTime" | "pitchBendRelease" => ms(v),
        "strikePosition" | "damping" | "delaySend" | "reverbSend" | "bodyWaveformMix"
        | "bodyPulseWidth" => pct(v),
        "fmRatio" => format!("{v:.2}×"),
        k if k.starts_with("resonance") && k.ends_with("Ratio") => format!("{v:.2}×"),
        k if k.starts_with("resonance") && k.ends_with("Decay") => ms(v),
        k if k.ends_with("FilterEnvAmount") => {
            format!("{}{:.2} oct", if v > 0.0 { "+" } else { "" }, v)
        }
        "metalDetune" => format!("{v} cents"),
        "metalMix" => format!("{}% metal", (v * 100.0).round()),
        "burstCount" => format!("{v}"),
        "fmDecay"
        | "noiseFilterEnvDecay"
        | "metalFilterEnvDecay"
        | "burstSpacing"
        | "burstDecay"
        | "tailDecay"
        | "attack"
        | "bodyDecay"
        | "noiseAttack"
        | "noiseDecay"
        | "transientDecay"
        | "pitchDecay" => ms(v),
        "transientFrequency" | "frequency" | "noiseHighpass" | "noiseLowpass" | "metalHighpass"
        | "metalLowpass" => {
            format!("{} Hz", v.round())
        }
        "pitchSweepSemitones" => format!("{v:.1} st"),
        _ => format!("{v:.2}"),
    }
}

fn split(label: &str) -> (&str, Option<&str>) {
    match label.find(" (") {
        Some(i) => (&label[..i], Some(&label[i + 2..label.len() - 1])),
        None => (label, None),
    }
}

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
    Module::new(title.to_uppercase()).id_salt(("group", group.title)).show(ui, |ui| {
            ui.set_width(ui.available_width());
            if guiro {
                note(ui, "Each noise burst represents a scrape across a ridge. Burst count sets the number of ridges; spacing sets scrape speed; burst decay sets the rasp length. Tail level adds residual rubbing.");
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
                                if ui.add(Segmented::new(&mut i, &["CLASSIC DRUM", "RESONANT PERC."]).segment_width(124.0).accent(accent)).changed() {
                                    p.body_model = BodyModel::ALL[i];
                                    ch.sound = true;
                                }
                            });
                        }
                        "bodyWaveform" => {
                            let mut i = BodyWaveform::ALL.iter().position(|w| *w == p.body_waveform).unwrap_or(0);
                            ui.vertical(|ui| {
                                caption_line(ui, caption);
                                if ui.add(Segmented::new(&mut i, &["SINE", "TRIANGLE", "SQUARE", "SAW"]).segment_width(72.0).accent(accent)).changed() {
                                    p.body_waveform = BodyWaveform::ALL[i];
                                    ch.sound = true;
                                }
                            });
                        }
                        "transientType" => {
                            let mut i = TransientType::ALL.iter().position(|w| *w == p.transient_type).unwrap_or(0);
                            ui.vertical(|ui| {
                                caption_line(ui, caption);
                                if ui.add(Segmented::new(&mut i, &["NOISE CLICK", "TONAL KNOCK", "BLEND"]).segment_width(94.0).accent(accent)).changed() {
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
        .formatter(move |x| format(&key_owned, x as f64));
    if s.min < 0.0 && s.max > 0.0 {
        k = k.bipolar();
    }
    if log {
        k = k.logarithmic();
    }
    let r = labelled(ui, k, &format(key, p.get(key).unwrap_or(s.min)), accent);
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
