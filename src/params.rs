//! Voices, parameters, presets and validation — a port of the parameter half of
//! `drum-synth.js`.
//!
//! A [`Params`] value is always fully resolved: every one of the 73 fields is set.
//! Partial updates are written as a [`Patch`], which follows the JS merge rules,
//! including the legacy macro keys (`decay`, `noise`, `tone`, `snap`, `pitchDrop`, …)
//! that also set their layer parameters unless the patch sets those explicitly.

use serde::{Deserialize, Serialize};
use std::fmt;

/// The eight voice slots. Every kit fills all eight.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Voice {
    Kick,
    Snare,
    Clap,
    ClosedHat,
    OpenHat,
    Tom,
    Rim,
    Cowbell,
}

impl Voice {
    pub const ALL: [Voice; 8] = [
        Voice::Kick,
        Voice::Snare,
        Voice::Clap,
        Voice::ClosedHat,
        Voice::OpenHat,
        Voice::Tom,
        Voice::Rim,
        Voice::Cowbell,
    ];

    /// The key used by the JS library (`"closedHat"`).
    pub fn key(self) -> &'static str {
        match self {
            Voice::Kick => "kick",
            Voice::Snare => "snare",
            Voice::Clap => "clap",
            Voice::ClosedHat => "closedHat",
            Voice::OpenHat => "openHat",
            Voice::Tom => "tom",
            Voice::Rim => "rim",
            Voice::Cowbell => "cowbell",
        }
    }

    /// Display name for the standard kits (`"Closed hat"`).
    pub fn name(self) -> &'static str {
        match self {
            Voice::Kick => "Kick",
            Voice::Snare => "Snare",
            Voice::Clap => "Clap",
            Voice::ClosedHat => "Closed hat",
            Voice::OpenHat => "Open hat",
            Voice::Tom => "Tom",
            Voice::Rim => "Rim",
            Voice::Cowbell => "Cowbell",
        }
    }

    pub fn index(self) -> usize {
        self as usize
    }

    pub fn from_index(i: usize) -> Option<Voice> {
        Voice::ALL.get(i).copied()
    }

    pub fn from_key(key: &str) -> Result<Voice, Error> {
        Voice::ALL
            .into_iter()
            .find(|v| v.key() == key)
            .ok_or_else(|| Error::UnknownVoice(key.to_string()))
    }

    /// `RESONANCE_VOICES`: classic voices that take the five body resonances.
    pub fn has_resonances(self) -> bool {
        matches!(
            self,
            Voice::Kick | Voice::Snare | Voice::Tom | Voice::Rim | Voice::Cowbell
        )
    }
    /// `FM_VOICES`.
    pub fn has_fm(self) -> bool {
        self.has_resonances()
    }
    /// `BODY_WAVEFORM_VOICES`.
    pub fn has_body_waveform(self) -> bool {
        self.has_resonances()
    }
    pub fn is_hat(self) -> bool {
        matches!(self, Voice::ClosedHat | Voice::OpenHat)
    }
}

impl fmt::Display for Voice {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.key())
    }
}

/// `BODY_MODELS`: the classic per-voice designs, or the modal hand-percussion body.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum BodyModel {
    #[default]
    Classic,
    Modal,
}

/// `TRANSIENT_TYPES`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TransientType {
    #[default]
    Noise,
    Tonal,
    Blend,
}

/// `BODY_WAVEFORMS`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum BodyWaveform {
    #[default]
    Sine,
    Triangle,
    Square,
    Saw,
}

impl BodyModel {
    pub const ALL: [BodyModel; 2] = [BodyModel::Classic, BodyModel::Modal];
    pub fn key(self) -> &'static str {
        match self {
            BodyModel::Classic => "classic",
            BodyModel::Modal => "modal",
        }
    }
}
impl TransientType {
    pub const ALL: [TransientType; 3] = [
        TransientType::Noise,
        TransientType::Tonal,
        TransientType::Blend,
    ];
    pub fn key(self) -> &'static str {
        match self {
            TransientType::Noise => "noise",
            TransientType::Tonal => "tonal",
            TransientType::Blend => "blend",
        }
    }
}
impl BodyWaveform {
    pub const ALL: [BodyWaveform; 4] = [
        BodyWaveform::Sine,
        BodyWaveform::Triangle,
        BodyWaveform::Square,
        BodyWaveform::Saw,
    ];
    pub fn key(self) -> &'static str {
        match self {
            BodyWaveform::Sine => "sine",
            BodyWaveform::Triangle => "triangle",
            BodyWaveform::Square => "square",
            BodyWaveform::Saw => "saw",
        }
    }
}

/// Validation errors. The messages match the JS library's.
#[derive(Clone, Debug, PartialEq)]
pub enum Error {
    UnknownVoice(String),
    UnknownOption(String),
    /// `name must be between min and max`
    Range {
        name: String,
        min: f64,
        max: f64,
    },
    /// `name must be an integer`
    NotInteger(String),
    /// A wrongly typed value, e.g. `transientType must be noise, tonal, or blend`.
    Type(String),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::UnknownVoice(v) => write!(f, "Unknown voice: {v}"),
            Error::UnknownOption(k) => write!(f, "Unknown option: {k}"),
            Error::Range { name, min, max } => write!(f, "{name} must be between {min} and {max}"),
            Error::NotInteger(name) => write!(f, "{name} must be an integer"),
            Error::Type(m) => f.write_str(m),
        }
    }
}

impl std::error::Error for Error {}

/// `[minimum, maximum, UI step]` for one numeric parameter.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ParamSpec {
    pub key: &'static str,
    pub min: f64,
    pub max: f64,
    pub step: f64,
}

pub(crate) fn check(value: f64, min: f64, max: f64, name: &str) -> Result<f64, Error> {
    if !value.is_finite() || value < min || value > max {
        return Err(Error::Range {
            name: name.to_string(),
            min,
            max,
        });
    }
    Ok(value)
}

macro_rules! params {
    ($( $field:ident : $key:literal = [$min:expr, $max:expr, $step:expr] ),* $(,)?) => {
        /// One fully resolved voice: 70 numeric parameters and three mode switches.
        #[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
        pub struct Params {
            $( #[serde(rename = $key)] pub $field: f64, )*
            #[serde(rename = "bodyModel")]
            pub body_model: BodyModel,
            #[serde(rename = "transientType")]
            pub transient_type: TransientType,
            #[serde(rename = "bodyWaveform")]
            pub body_waveform: BodyWaveform,
        }

        /// `PARAMS`: every numeric parameter with its range and UI step, in the JS order.
        pub const PARAMS: &[ParamSpec] = &[ $( ParamSpec { key: $key, min: $min, max: $max, step: $step } ),* ];

        impl Params {
            /// Read a numeric parameter by its JS key.
            pub fn get(&self, key: &str) -> Option<f64> {
                match key { $( $key => Some(self.$field), )* _ => None }
            }
            /// Write a numeric parameter by its JS key (unvalidated). Returns false for an unknown key.
            pub fn set(&mut self, key: &str, value: f64) -> bool {
                match key { $( $key => { self.$field = value; true } )* _ => false }
            }
        }
    };
}

params! {
    frequency: "frequency" = [25.0, 4000.0, 1.0],
    decay: "decay" = [0.03, 3.0, 0.01],
    attack: "attack" = [0.0005, 0.1, 0.0005],
    pitch_drop: "pitchDrop" = [0.0, 8.0, 0.05],
    pitch_decay: "pitchDecay" = [0.005, 0.5, 0.005],
    tone: "tone" = [0.0, 1.0, 0.01],
    pitch_sweep_semitones: "pitchSweepSemitones" = [-48.0, 48.0, 0.1],
    pitch_curve: "pitchCurve" = [0.25, 4.0, 0.05],
    pitch_bend_semitones: "pitchBendSemitones" = [-24.0, 24.0, 0.1],
    pitch_bend_time: "pitchBendTime" = [0.005, 0.5, 0.005],
    pitch_bend_release: "pitchBendRelease" = [0.01, 2.0, 0.01],
    strike_position: "strikePosition" = [0.0, 1.0, 0.01],
    damping: "damping" = [0.0, 1.0, 0.01],
    noise_highpass: "noiseHighpass" = [0.0, 18000.0, 10.0],
    noise_lowpass: "noiseLowpass" = [20.0, 20000.0, 10.0],
    noise_resonance: "noiseResonance" = [0.0, 1.0, 0.01],
    noise: "noise" = [0.0, 1.0, 0.01],
    snap: "snap" = [0.0, 1.0, 0.01],
    drive: "drive" = [0.0, 10.0, 0.1],
    body_level: "bodyLevel" = [0.0, 1.0, 0.01],
    body_decay: "bodyDecay" = [0.03, 3.0, 0.01],
    body_pulse_width: "bodyPulseWidth" = [0.05, 0.95, 0.01],
    body_waveform_mix: "bodyWaveformMix" = [0.0, 1.0, 0.01],
    noise_level: "noiseLevel" = [0.0, 1.0, 0.01],
    noise_attack: "noiseAttack" = [0.0005, 0.1, 0.0005],
    noise_decay: "noiseDecay" = [0.03, 3.0, 0.01],
    transient_tone: "transientTone" = [0.0, 1.0, 0.01],
    transient_frequency: "transientFrequency" = [40.0, 12000.0, 10.0],
    transient_mix: "transientMix" = [0.0, 1.0, 0.01],
    transient_level: "transientLevel" = [0.0, 1.0, 0.01],
    transient_decay: "transientDecay" = [0.001, 0.3, 0.001],
    burst_count: "burstCount" = [1.0, 8.0, 1.0],
    burst_spacing: "burstSpacing" = [0.002, 0.06, 0.001],
    burst_decay: "burstDecay" = [0.003, 0.12, 0.001],
    tail_level: "tailLevel" = [0.0, 1.0, 0.01],
    tail_decay: "tailDecay" = [0.03, 3.0, 0.01],
    burst_variation: "burstVariation" = [0.0, 1.0, 0.01],
    metal_mix: "metalMix" = [0.0, 1.0, 0.01],
    metal_detune: "metalDetune" = [0.0, 100.0, 1.0],
    metal_damping: "metalDamping" = [0.0, 1.0, 0.01],
    metal_highpass: "metalHighpass" = [0.0, 18000.0, 10.0],
    metal_lowpass: "metalLowpass" = [20.0, 20000.0, 10.0],
    noise_filter_env_amount: "noiseFilterEnvAmount" = [-4.0, 4.0, 0.05],
    noise_filter_env_decay: "noiseFilterEnvDecay" = [0.005, 3.0, 0.005],
    metal_filter_env_amount: "metalFilterEnvAmount" = [-4.0, 4.0, 0.05],
    metal_filter_env_decay: "metalFilterEnvDecay" = [0.005, 3.0, 0.005],
    velocity_to_brightness: "velocityToBrightness" = [0.0, 1.0, 0.01],
    velocity_to_transient: "velocityToTransient" = [0.0, 1.0, 0.01],
    resonance1_ratio: "resonance1Ratio" = [0.5, 8.0, 0.01],
    resonance1_level: "resonance1Level" = [0.0, 1.0, 0.01],
    resonance1_decay: "resonance1Decay" = [0.01, 3.0, 0.01],
    resonance2_ratio: "resonance2Ratio" = [0.5, 8.0, 0.01],
    resonance2_level: "resonance2Level" = [0.0, 1.0, 0.01],
    resonance2_decay: "resonance2Decay" = [0.01, 3.0, 0.01],
    resonance3_ratio: "resonance3Ratio" = [0.5, 8.0, 0.01],
    resonance3_level: "resonance3Level" = [0.0, 1.0, 0.01],
    resonance3_decay: "resonance3Decay" = [0.01, 3.0, 0.01],
    resonance4_ratio: "resonance4Ratio" = [0.5, 8.0, 0.01],
    resonance4_level: "resonance4Level" = [0.0, 1.0, 0.01],
    resonance4_decay: "resonance4Decay" = [0.01, 3.0, 0.01],
    resonance5_ratio: "resonance5Ratio" = [0.5, 8.0, 0.01],
    resonance5_level: "resonance5Level" = [0.0, 1.0, 0.01],
    resonance5_decay: "resonance5Decay" = [0.01, 3.0, 0.01],
    fm_depth: "fmDepth" = [0.0, 4.0, 0.01],
    fm_ratio: "fmRatio" = [0.25, 8.0, 0.01],
    fm_decay: "fmDecay" = [0.005, 3.0, 0.005],
    volume: "volume" = [0.0, 1.0, 0.01],
    seed: "seed" = [1.0, 4294967295.0, 1.0],
    delay_send: "delaySend" = [0.0, 1.0, 0.01],
    reverb_send: "reverbSend" = [0.0, 1.0, 0.01],
}

/// The three non-numeric keys a patch may carry.
pub const ENUM_KEYS: [&str; 3] = ["transientType", "bodyWaveform", "bodyModel"];

/// Range and step of a numeric parameter.
pub fn spec(key: &str) -> Option<&'static ParamSpec> {
    PARAMS.iter().find(|s| s.key == key)
}

impl Params {
    /// `[ratio, level, decay]` of body resonance `n` (1–5).
    pub fn resonance(&self, n: usize) -> (f64, f64, f64) {
        match n {
            1 => (
                self.resonance1_ratio,
                self.resonance1_level,
                self.resonance1_decay,
            ),
            2 => (
                self.resonance2_ratio,
                self.resonance2_level,
                self.resonance2_decay,
            ),
            3 => (
                self.resonance3_ratio,
                self.resonance3_level,
                self.resonance3_decay,
            ),
            4 => (
                self.resonance4_ratio,
                self.resonance4_level,
                self.resonance4_decay,
            ),
            _ => (
                self.resonance5_ratio,
                self.resonance5_level,
                self.resonance5_decay,
            ),
        }
    }

    /// Range-check every numeric parameter, and the integer ones.
    pub fn validate(&self) -> Result<(), Error> {
        for s in PARAMS {
            check(self.get(s.key).unwrap_or(f64::NAN), s.min, s.max, s.key)?;
        }
        if self.burst_count.fract() != 0.0 {
            return Err(Error::NotInteger("burstCount".into()));
        }
        if self.seed.fract() != 0.0 {
            return Err(Error::NotInteger("seed".into()));
        }
        Ok(())
    }

    /// The parameters with both effect sends zeroed: what the dry render depends on.
    pub fn dry(&self) -> Params {
        Params {
            delay_send: 0.0,
            reverb_send: 0.0,
            ..self.clone()
        }
    }

    /// Every key and value, numeric ones as numbers and mode switches as strings.
    pub fn to_patch(&self) -> Patch {
        match serde_json::to_value(self) {
            Ok(serde_json::Value::Object(map)) => Patch(map),
            _ => Patch::default(),
        }
    }
}

/// A partial parameter update, keyed by the JS names. Serialises as a JSON object.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Patch(pub serde_json::Map<String, serde_json::Value>);

impl Patch {
    pub fn new() -> Self {
        Self::default()
    }
    /// Builder: set a numeric parameter.
    pub fn with(mut self, key: &str, value: f64) -> Self {
        self.set(key, value);
        self
    }
    pub fn set(&mut self, key: &str, value: f64) {
        self.0.insert(key.to_string(), serde_json::json!(value));
    }
    pub fn with_body_model(mut self, m: BodyModel) -> Self {
        self.0.insert("bodyModel".into(), m.key().into());
        self
    }
    pub fn with_transient_type(mut self, t: TransientType) -> Self {
        self.0.insert("transientType".into(), t.key().into());
        self
    }
    pub fn with_body_waveform(mut self, w: BodyWaveform) -> Self {
        self.0.insert("bodyWaveform".into(), w.key().into());
        self
    }
    pub fn has(&self, key: &str) -> bool {
        self.0.contains_key(key)
    }
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
    /// Parse JSON text such as `{"decay": 0.32, "noise": 0.85}`.
    pub fn from_json(text: &str) -> Result<Patch, Error> {
        serde_json::from_str(text)
            .map_err(|e| Error::Type(format!("parameters must be an object: {e}")))
    }
}

fn enum_value<T: Copy>(
    value: &serde_json::Value,
    all: &[T],
    key: fn(T) -> &'static str,
    msg: &str,
) -> Result<T, Error> {
    value
        .as_str()
        .and_then(|s| all.iter().copied().find(|v| key(*v) == s))
        .ok_or_else(|| Error::Type(msg.to_string()))
}

/// `mergeParams`: apply `overrides` to a resolved `base`. Legacy macros update their
/// corresponding layers; explicit layer values win.
pub fn merge_params(base: &Params, overrides: &Patch) -> Result<Params, Error> {
    let mut p = base.clone();
    for (key, value) in &overrides.0 {
        match key.as_str() {
            "transientType" => {
                p.transient_type = enum_value(
                    value,
                    &TransientType::ALL,
                    TransientType::key,
                    "transientType must be noise, tonal, or blend",
                )?
            }
            "bodyWaveform" => {
                p.body_waveform = enum_value(
                    value,
                    &BodyWaveform::ALL,
                    BodyWaveform::key,
                    "bodyWaveform must be sine, triangle, square, or saw",
                )?
            }
            "bodyModel" => {
                p.body_model = enum_value(
                    value,
                    &BodyModel::ALL,
                    BodyModel::key,
                    "bodyModel must be classic or modal",
                )?
            }
            k => {
                let s = spec(k).ok_or_else(|| Error::UnknownOption(k.to_string()))?;
                let v = value.as_f64().ok_or(Error::Range {
                    name: k.to_string(),
                    min: s.min,
                    max: s.max,
                })?;
                p.set(k, v);
            }
        }
    }
    let has = |k: &str| overrides.has(k);
    // layer(key, macro, value): set key from its macro when only the macro was given.
    if !has("pitchSweepSemitones") && has("pitchDrop") {
        p.pitch_sweep_semitones = 12.0 * (1.0 + p.pitch_drop).log2();
    }
    if !has("noiseLowpass") && has("tone") {
        p.noise_lowpass = 500.0 + p.tone * 14500.0;
    }
    if !has("bodyLevel") && has("noise") {
        p.body_level = 1.0 - p.noise;
    }
    if !has("noiseLevel") && has("noise") {
        p.noise_level = p.noise;
    }
    if !has("bodyDecay") && has("decay") {
        p.body_decay = p.decay;
    }
    if !has("noiseDecay") && has("decay") {
        p.noise_decay = p.decay;
    }
    if !has("noiseAttack") && has("attack") {
        p.noise_attack = p.attack;
    }
    if !has("tailDecay") && has("noiseDecay") {
        p.tail_decay = p.noise_decay;
    }
    if has("decay") && !has("noiseDecay") && !has("tailDecay") {
        p.tail_decay = p.noise_decay;
    }
    if !has("transientLevel") && has("snap") {
        p.transient_level = p.snap;
    }
    Ok(p)
}

/// `PRESETS`: the default parameters of each voice (the "original" kit).
pub fn preset(voice: Voice) -> Params {
    crate::kits::kit("original").expect("original kit").voices[voice.index()].clone()
}

/// `resolveParams(voice, overrides)`: the voice's preset with `overrides` merged and validated.
pub fn resolve_params(voice: Voice, overrides: &Patch) -> Result<Params, Error> {
    let p = merge_params(&preset(voice), overrides)?;
    p.validate()?;
    Ok(p)
}

/// Full-strength hits retain the preset; softer hits darken and soften their attack.
pub fn velocity_params(p: &Params, velocity: f64) -> Params {
    let brightness = 2f64.powf(-3.0 * p.velocity_to_brightness * (1.0 - velocity));
    Params {
        noise_lowpass: (p.noise_lowpass * brightness).max(20.0),
        metal_lowpass: (p.metal_lowpass * brightness).max(20.0),
        transient_level: p.transient_level * (1.0 - p.velocity_to_transient * (1.0 - velocity)),
        ..p.clone()
    }
}
