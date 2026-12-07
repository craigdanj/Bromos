//! The sound lab's parameter groups: which controls appear for which voice, their
//! labels, help notes and value formatting (the demo's `groups`, `visible` and `format`).
//! Shared by both skins.

use crate::params::{BodyModel, BodyWaveform, Params, TransientType, Voice};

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

pub const RES1_NOTE: &str = "Add up to five ringing tones to the existing body. Ratio follows body pitch; each tone has its own decay. Level 0 disables a tone. Body level controls them all.";
pub const SWEEP_NOTE: &str = "Sweep starts brighter (+) or darker (−), then returns to the low-pass setting. Amount 0 disables it. Works at 100% hit strength too.";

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
pub fn shows(key: &str, voice: Voice, p: &Params) -> bool {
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

pub fn split(label: &str) -> (&str, Option<&str>) {
    match label.find(" (") {
        Some(i) => (&label[..i], Some(&label[i + 2..label.len() - 1])),
        None => (label, None),
    }
}

/// Note shown instead of "Clap structure" for the Latin kit's güiro.
pub const GUIRO_NOTE: &str = "Each noise burst represents a scrape across a ridge. Burst count sets the number of ridges; spacing sets scrape speed; burst decay sets the rasp length. Tail level adds residual rubbing.";

/// Labels for `EFFECT_PARAMS`, in order.
pub const EFFECT_LABELS: [&str; 8] = [
    "Delay time (space between repeats)",
    "Feedback (number of repeats)",
    "Delay tone (repeat brightness)",
    "Delay return (echo level)",
    "Reverb length (tail duration)",
    "Pre-delay (gap before the room)",
    "Reverb tone (tail brightness)",
    "Reverb return (room level)",
];

/// The demo's formatting for the shared effect settings.
pub fn effect_format(key: &str, v: f64) -> String {
    match key {
        "delayTime" | "reverbPreDelay" => format!("{} ms", (v * 1000.0).round()),
        "reverbDecay" => format!("{v:.1} s"),
        k if k.ends_with("Tone") => format!("{} Hz", v.round()),
        _ => format!("{}%", (v * 100.0).round()),
    }
}

/// Snap a dragged value to a parameter's slider grid, as the HTML range inputs do.
pub fn snap(v: f64, min: f64, max: f64, step: f64) -> f64 {
    let s = (min + ((v - min) / step).round() * step).clamp(min, max);
    (s * 1e9).round() / 1e9
}
