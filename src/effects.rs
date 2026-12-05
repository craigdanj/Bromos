//! Shared delay and reverb sends — the native counterpart of `SendEffects` in
//! `drum-synth.js`.
//!
//! The JS version is a Web Audio graph; this file reproduces each node:
//!
//! * delay: `DelayNode → lowpass BiquadFilter (Q −3.0103 dB) → feedback GainNode → DelayNode`,
//!   with the filter output also feeding the return gain;
//! * reverb: `pre-delay DelayNode → ConvolverNode (normalize = true) → lowpass → return gain`,
//!   using the same seeded two-channel noise impulse and Web Audio's normalisation, on
//!   Soniclaw's partitioned [`StereoConvolution`];
//! * parameter changes glide like `setTargetAtTime(value, now, 0.015)`.

use crate::params::{check, Error};
use serde::{Deserialize, Serialize};
use soniclaw::core::{AudioBuffer, AudioProcessor, ProcessContext, ProcessSpec, Transport};
use soniclaw::dsp::stereo_convolution::{ConvolutionMode, StereoConvolution, StereoImpulse};
use std::f64::consts::PI;

const TAU: f64 = PI * 2.0;

/// Shared effect settings. Send amounts live in each voice's [`Params`](crate::Params).
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EffectSettings {
    pub enabled: bool,
    pub delay_time: f64,
    pub delay_feedback: f64,
    pub delay_tone: f64,
    pub delay_level: f64,
    pub reverb_decay: f64,
    pub reverb_pre_delay: f64,
    pub reverb_tone: f64,
    pub reverb_level: f64,
}

/// `DEFAULT_EFFECTS`.
impl Default for EffectSettings {
    fn default() -> Self {
        Self {
            enabled: true,
            delay_time: 0.3,
            delay_feedback: 0.32,
            delay_tone: 4500.0,
            delay_level: 0.35,
            reverb_decay: 1.6,
            reverb_pre_delay: 0.015,
            reverb_tone: 6500.0,
            reverb_level: 0.3,
        }
    }
}

/// `EFFECT_PARAMS`: `(key, min, max, step)`.
pub const EFFECT_PARAMS: [(&str, f64, f64, f64); 8] = [
    ("delayTime", 0.01, 2.0, 0.005),
    ("delayFeedback", 0.0, 0.85, 0.01),
    ("delayTone", 200.0, 18000.0, 10.0),
    ("delayLevel", 0.0, 1.0, 0.01),
    ("reverbDecay", 0.1, 6.0, 0.1),
    ("reverbPreDelay", 0.0, 0.2, 0.001),
    ("reverbTone", 200.0, 18000.0, 10.0),
    ("reverbLevel", 0.0, 1.0, 0.01),
];

impl EffectSettings {
    pub fn get(&self, key: &str) -> Option<f64> {
        Some(match key {
            "delayTime" => self.delay_time,
            "delayFeedback" => self.delay_feedback,
            "delayTone" => self.delay_tone,
            "delayLevel" => self.delay_level,
            "reverbDecay" => self.reverb_decay,
            "reverbPreDelay" => self.reverb_pre_delay,
            "reverbTone" => self.reverb_tone,
            "reverbLevel" => self.reverb_level,
            _ => return None,
        })
    }
    pub fn set(&mut self, key: &str, v: f64) -> bool {
        match key {
            "delayTime" => self.delay_time = v,
            "delayFeedback" => self.delay_feedback = v,
            "delayTone" => self.delay_tone = v,
            "delayLevel" => self.delay_level = v,
            "reverbDecay" => self.reverb_decay = v,
            "reverbPreDelay" => self.reverb_pre_delay = v,
            "reverbTone" => self.reverb_tone = v,
            "reverbLevel" => self.reverb_level = v,
            _ => return false,
        }
        true
    }
    /// Range-check every value (`effects.delayTime must be between …`).
    pub fn validate(&self) -> Result<(), Error> {
        for (key, min, max, _) in EFFECT_PARAMS {
            check(
                self.get(key).unwrap_or(f64::NAN),
                min,
                max,
                &format!("effects.{key}"),
            )?;
        }
        Ok(())
    }
}

/// The reverb's impulse response: two independent seeded noise channels, low-passed at
/// 8 kHz, decaying to −60 dB over `decay` seconds. Interleaved stereo, already scaled
/// by Web Audio's convolver normalisation.
pub fn reverb_impulse(sample_rate: f64, decay: f64) -> Vec<f32> {
    let length = (sample_rate * decay).ceil() as usize;
    let mut data = vec![0.0f32; length * 2];
    for channel in 0..2 {
        let mut seed: u32 = if channel == 0 {
            0x1234_5678
        } else {
            0x8765_4321
        };
        let mut low = 0.0f64;
        let alpha = 1.0 - (-TAU * 8000f64.min(sample_rate * 0.4) / sample_rate).exp();
        for i in 0..length {
            seed ^= seed << 13;
            seed ^= seed >> 17;
            seed ^= seed << 5;
            low += alpha * (seed as f64 / 2147483648.0 - 1.0 - low);
            let t = i as f64 / sample_rate;
            let s = low
                * (-6.907755 * t / decay).exp()
                * (t / 0.005).min(1.0)
                * ((length - 1 - i) as f64 / (sample_rate * 0.01)).min(1.0);
            data[i * 2 + channel] = s as f32;
        }
    }
    let scale = normalization_scale(&data, 2, sample_rate);
    data.iter_mut().for_each(|x| *x *= scale);
    data
}

/// Web Audio `ConvolverNode` normalisation (`normalize = true`).
fn normalization_scale(data: &[f32], channels: usize, sample_rate: f64) -> f32 {
    const GAIN_CALIBRATION: f64 = 0.00125;
    const GAIN_CALIBRATION_SAMPLE_RATE: f64 = 44100.0;
    const MIN_POWER: f64 = 0.000125;
    let frames = data.len() / channels;
    let mut power: f64 = data.iter().map(|&x| (x as f64) * (x as f64)).sum();
    power = (power / (channels * frames) as f64).sqrt();
    if !power.is_finite() || power < MIN_POWER {
        power = MIN_POWER;
    }
    (1.0 / power * GAIN_CALIBRATION * GAIN_CALIBRATION_SAMPLE_RATE / sample_rate) as f32
}

/// A prepared stereo convolver for `decay` seconds at `spec` (control thread only).
pub fn build_reverb(
    spec_rate: f64,
    max_block: usize,
    decay: f64,
) -> Option<Box<StereoConvolution>> {
    let impulse = StereoImpulse::new(reverb_impulse(spec_rate, decay), 2, spec_rate).ok()?;
    let mut conv = StereoConvolution::new(impulse, ConvolutionMode::ZeroLatency, 0).ok()?;
    conv.prepare(ProcessSpec {
        sample_rate: spec_rate,
        max_block_frames: max_block,
        channels: 2,
    })
    .ok()?;
    Some(Box::new(conv))
}

/// `setTargetAtTime` with a fixed time constant.
#[derive(Clone, Copy)]
pub(crate) struct Glide {
    pub value: f64,
    pub target: f64,
    coef: f64,
}

impl Glide {
    pub fn new(value: f64, tau: f64, sample_rate: f64) -> Self {
        Self {
            value,
            target: value,
            coef: 1.0 - (-1.0 / (tau * sample_rate)).exp(),
        }
    }
    #[inline]
    pub fn next(&mut self) -> f64 {
        self.value += (self.target - self.value) * self.coef;
        self.value
    }
    pub fn jump(&mut self, v: f64) {
        self.value = v;
        self.target = v;
    }
    pub fn settled(&self) -> bool {
        (self.value - self.target).abs() <= 1e-9 * self.target.abs().max(1.0)
    }
}

/// Web Audio lowpass `BiquadFilterNode` (Q in dB), one channel.
#[derive(Clone, Copy, Default)]
struct Lowpass {
    b0: f64,
    b1: f64,
    b2: f64,
    a1: f64,
    a2: f64,
    x1: f64,
    x2: f64,
    y1: f64,
    y2: f64,
}

impl Lowpass {
    fn set(&mut self, freq: f64, q_db: f64, sample_rate: f64) {
        let w0 = TAU * (freq / sample_rate).clamp(0.0, 0.5);
        let alpha = w0.sin() / (2.0 * 10f64.powf(q_db / 20.0));
        let cos = w0.cos();
        let a0 = 1.0 + alpha;
        self.b0 = (1.0 - cos) / 2.0 / a0;
        self.b1 = (1.0 - cos) / a0;
        self.b2 = self.b0;
        self.a1 = -2.0 * cos / a0;
        self.a2 = (1.0 - alpha) / a0;
    }
    #[inline]
    fn tick(&mut self, x: f64) -> f64 {
        let y = self.b0 * x + self.b1 * self.x1 + self.b2 * self.x2
            - self.a1 * self.y1
            - self.a2 * self.y2;
        self.x2 = self.x1;
        self.x1 = x;
        self.y2 = self.y1;
        self.y1 = y;
        y
    }
    fn clear(&mut self) {
        self.x1 = 0.0;
        self.x2 = 0.0;
        self.y1 = 0.0;
        self.y2 = 0.0;
    }
}

/// Linearly interpolated delay line (`DelayNode`), one channel.
struct DelayLine {
    buf: Vec<f64>,
    pos: usize,
}

impl DelayLine {
    fn new(max_frames: usize) -> Self {
        Self {
            buf: vec![0.0; max_frames + 4],
            pos: 0,
        }
    }
    fn write(&mut self, x: f64) {
        self.pos = (self.pos + 1) % self.buf.len();
        self.buf[self.pos] = x;
    }
    /// Read `delay` frames behind the most recent write.
    fn read(&self, delay: f64) -> f64 {
        let n = self.buf.len();
        let d = delay.clamp(0.0, (n - 2) as f64);
        let i = d.floor();
        let frac = d - i;
        let a = self.buf[(self.pos + n - i as usize) % n];
        let b = self.buf[(self.pos + n - i as usize - 1) % n];
        a + (b - a) * frac
    }
    fn clear(&mut self) {
        self.buf.fill(0.0);
    }
}

const Q_DB: f64 = -3.0103;
const TAU_PARAM: f64 = 0.015;

/// The two send buses on the audio thread. Allocated in `new` (prepare time).
pub struct SendBus {
    sr: f64,
    delay: [DelayLine; 2],
    delay_filter: [Lowpass; 2],
    pre_delay: [DelayLine; 2],
    reverb_filter: [Lowpass; 2],
    reverb: Option<Box<StereoConvolution>>,
    /// The convolver being replaced, faded out over [`XFADE`] frames.
    old_reverb: Option<Box<StereoConvolution>>,
    xfade: usize,
    delay_time: Glide,
    feedback: Glide,
    delay_tone: Glide,
    delay_level: Glide,
    pre_delay_time: Glide,
    reverb_tone: Glide,
    reverb_level: Glide,
    tones: (f64, f64),
    scratch: Vec<f32>,
    scratch_old: Vec<f32>,
}

const XFADE: usize = 1024;

impl SendBus {
    pub fn new(
        sr: f64,
        max_block: usize,
        settings: &EffectSettings,
        reverb: Option<Box<StereoConvolution>>,
    ) -> Self {
        let g = |v: f64| Glide::new(v, TAU_PARAM, sr);
        let mut bus = Self {
            sr,
            delay: [
                DelayLine::new((2.0 * sr) as usize + 8),
                DelayLine::new((2.0 * sr) as usize + 8),
            ],
            delay_filter: [Lowpass::default(); 2],
            pre_delay: [
                DelayLine::new((0.2 * sr) as usize + 8),
                DelayLine::new((0.2 * sr) as usize + 8),
            ],
            reverb_filter: [Lowpass::default(); 2],
            reverb,
            old_reverb: None,
            xfade: XFADE,
            delay_time: g(settings.delay_time),
            feedback: g(settings.delay_feedback),
            delay_tone: g(settings.delay_tone),
            delay_level: g(settings.delay_level),
            pre_delay_time: g(settings.reverb_pre_delay),
            reverb_tone: g(settings.reverb_tone),
            reverb_level: g(settings.reverb_level),
            tones: (f64::NAN, f64::NAN),
            scratch: vec![0.0; max_block * 2],
            scratch_old: vec![0.0; max_block * 2],
        };
        bus.update_filters(true);
        bus
    }

    /// Glide toward new settings (`SendEffects.update`).
    pub fn update(&mut self, s: &EffectSettings) {
        self.delay_time.target = s.delay_time;
        self.feedback.target = s.delay_feedback;
        self.delay_tone.target = s.delay_tone;
        self.delay_level.target = s.delay_level;
        self.pre_delay_time.target = s.reverb_pre_delay;
        self.reverb_tone.target = s.reverb_tone;
        self.reverb_level.target = s.reverb_level;
    }

    /// Jump straight to `s` (a freshly created bus in JS).
    pub fn snap(&mut self, s: &EffectSettings) {
        self.delay_time.jump(s.delay_time);
        self.feedback.jump(s.delay_feedback);
        self.delay_tone.jump(s.delay_tone);
        self.delay_level.jump(s.delay_level);
        self.pre_delay_time.jump(s.reverb_pre_delay);
        self.reverb_tone.jump(s.reverb_tone);
        self.reverb_level.jump(s.reverb_level);
        self.update_filters(true);
    }

    /// Swap in a new impulse; returns the convolver to dispose of off the audio thread.
    pub fn replace_reverb(
        &mut self,
        next: Box<StereoConvolution>,
    ) -> Option<Box<StereoConvolution>> {
        let retired = self.old_reverb.take();
        self.old_reverb = self.reverb.replace(next);
        self.xfade = 0;
        retired
    }

    /// Take the convolver whose crossfade has finished, if any.
    pub fn retire(&mut self) -> Option<Box<StereoConvolution>> {
        if self.xfade >= XFADE {
            self.old_reverb.take()
        } else {
            None
        }
    }

    /// Silence both tails (`clearEffects`).
    pub fn clear(&mut self) {
        for d in self.delay.iter_mut().chain(self.pre_delay.iter_mut()) {
            d.clear();
        }
        for f in self
            .delay_filter
            .iter_mut()
            .chain(self.reverb_filter.iter_mut())
        {
            f.clear();
        }
        if let Some(r) = &mut self.reverb {
            r.reset();
        }
        if let Some(r) = &mut self.old_reverb {
            r.reset();
        }
    }

    fn update_filters(&mut self, force: bool) {
        let (dt, rt) = (self.delay_tone.value, self.reverb_tone.value);
        if force || dt != self.tones.0 {
            let f = dt.min(self.sr * 0.45);
            for l in &mut self.delay_filter {
                l.set(f, Q_DB, self.sr);
            }
        }
        if force || rt != self.tones.1 {
            let f = rt.min(self.sr * 0.45);
            for l in &mut self.reverb_filter {
                l.set(f, Q_DB, self.sr);
            }
        }
        self.tones = (dt, rt);
    }

    /// Process one block. `delay_in`/`reverb_in` are interleaved stereo sends; the wet
    /// returns are added to `out` (interleaved stereo).
    pub fn process(&mut self, delay_in: &[f32], reverb_in: &[f32], out: &mut [f32]) {
        let frames = out.len() / 2;
        // Delay: read → filter → feedback + return.
        for n in 0..frames {
            let d = self.delay_time.next() * self.sr;
            let fb = self.feedback.next();
            let level = self.delay_level.next();
            self.delay_tone.next();
            self.reverb_tone.next();
            if !self.delay_tone.settled() || !self.reverb_tone.settled() || n == 0 {
                self.update_filters(false);
            }
            for c in 0..2 {
                let y = self.delay_filter[c].tick(self.delay[c].read(d - 1.0));
                self.delay[c].write(delay_in[n * 2 + c] as f64 + fb * y);
                out[n * 2 + c] += (level * y) as f32;
            }
            // Pre-delay into the convolver input.
            let pd = self.pre_delay_time.next() * self.sr;
            for c in 0..2 {
                self.pre_delay[c].write(reverb_in[n * 2 + c] as f64);
                self.scratch[n * 2 + c] = self.pre_delay[c].read(pd) as f32;
            }
        }
        let wet = &mut self.scratch[..frames * 2];
        let ctx = ProcessContext {
            events: &[],
            transport: Transport::default(),
        };
        if let Some(old) = &mut self.old_reverb {
            if self.xfade < XFADE {
                let old_wet = &mut self.scratch_old[..frames * 2];
                old_wet.copy_from_slice(wet);
                if let Ok(mut b) = AudioBuffer::new(old_wet, 2) {
                    old.process(&mut b, &ctx);
                }
            }
        }
        match &mut self.reverb {
            Some(r) => {
                if let Ok(mut b) = AudioBuffer::new(wet, 2) {
                    r.process(&mut b, &ctx);
                }
            }
            None => wet.fill(0.0),
        }
        for n in 0..frames {
            let level = self.reverb_level.next();
            let mix_new = if self.old_reverb.is_some() && self.xfade < XFADE {
                let t = self.xfade as f32 / XFADE as f32;
                self.xfade += 1;
                t
            } else {
                1.0
            };
            for c in 0..2 {
                let mut x = self.scratch[n * 2 + c];
                if mix_new < 1.0 {
                    x = x * mix_new + self.scratch_old[n * 2 + c] * (1.0 - mix_new);
                }
                let y = self.reverb_filter[c].tick(x as f64);
                out[n * 2 + c] += (level * y) as f32;
            }
        }
    }
}
