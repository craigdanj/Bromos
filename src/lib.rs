//! # Bromos
//!
//! A Rust port of Drum Synth JS: deterministic percussion synthesis, a Soniclaw
//! playback engine with scheduling, hi-hat choking and delay/reverb sends, and a
//! crug desktop sound lab.
//!
//! * [`render`] / [`encode_wav`] — offline one-shots, sample-for-sample with the JS library.
//! * [`kits`] — the 15 sound packs, instrument names and audition grooves.
//! * [`icon`] — the app icon, drawn in code for the window and Dock.
//! * [`DrumSynth`] — real-time playback on Soniclaw (`trigger`, `stop`, `set_effects`, …).

pub mod effects;
pub mod engine;
pub mod icon;
pub mod kits;
pub mod lab;
pub mod params;
pub mod render;
pub mod synth;
pub mod wav;

#[cfg(feature = "gui")]
pub mod ui;

pub use effects::{EffectSettings, EFFECT_PARAMS};
pub use params::{
    merge_params, preset, resolve_params, velocity_params, BodyModel, BodyWaveform, Error,
    ParamSpec, Params, Patch, TransientType, Voice, PARAMS,
};
pub use render::{render, render_params, RenderOptions, Rendered};
pub use synth::{DrumSynth, Hit, SynthOptions, Trigger};
pub use wav::encode_wav;
