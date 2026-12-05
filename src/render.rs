//! Deterministic one-shot synthesis: a line-by-line port of `render()` in
//! `drum-synth.js`. All maths is `f64`; output is `f32`, like the JS Float32Array.
//! Expressions keep the JS evaluation order so results match to within a few ULPs.

use crate::params::{
    check, resolve_params, velocity_params, BodyModel, BodyWaveform, Error, Params, Patch,
    TransientType, Voice,
};
use std::f64::consts::PI;

const TAU: f64 = PI * 2.0;
/// ln(1000): an envelope multiplied by exp(-LN1000·t/decay) reaches −60 dB at `decay`.
const LN1000: f64 = 6.907755;

/// `render()` options.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RenderOptions {
    /// Integer 8000–96000. Default 44100.
    pub sample_rate: u32,
    /// 0–1. Default 1.
    pub velocity: f64,
}

impl Default for RenderOptions {
    fn default() -> Self {
        Self {
            sample_rate: 44_100,
            velocity: 1.0,
        }
    }
}

/// Mono PCM from [`render`].
#[derive(Clone, Debug, PartialEq)]
pub struct Rendered {
    pub samples: Vec<f32>,
    pub sample_rate: u32,
}

impl Rendered {
    pub fn duration(&self) -> f64 {
        self.samples.len() as f64 / self.sample_rate as f64
    }
}

/// `render(voice, overrides, options)`: resolve `overrides` against the voice preset and render.
pub fn render(voice: Voice, overrides: &Patch, options: RenderOptions) -> Result<Rendered, Error> {
    let p = resolve_params(voice, overrides)?;
    render_params(voice, &p, options)
}

#[inline]
fn xorshift(x: &mut u32) -> u32 {
    *x ^= *x << 13;
    *x ^= *x >> 17;
    *x ^= *x << 5;
    *x
}

/// Envelope: linear attack, then exponential decay to −60 dB at `decay` after the attack.
#[inline]
fn env(t: f64, attack: f64, decay: f64) -> f64 {
    if t < 0.0 {
        0.0
    } else {
        (t / attack).min(1.0) * (-LN1000 * (t - attack).max(0.0) / decay).exp()
    }
}

/// Smallest-first `Math.max` over a list that may be empty (JS `Math.max()` is −∞).
fn max_of(values: impl IntoIterator<Item = f64>) -> f64 {
    values.into_iter().fold(f64::NEG_INFINITY, f64::max)
}

struct Resonance {
    ratio: f64,
    level: f64,
    decay: f64,
}

struct Burst {
    time: f64,
    gain: f64,
}

/// Render a fully resolved voice. Layer decay times reach roughly −60 dB.
// The JS writes 0.70710678 (not 1/√2) and indexes by sample; both are kept for exactness.
#[allow(clippy::approx_constant, clippy::needless_range_loop)]
pub fn render_params(
    voice: Voice,
    params: &Params,
    options: RenderOptions,
) -> Result<Rendered, Error> {
    params.validate()?;
    let sr_u = options.sample_rate;
    if !(8000..=96000).contains(&sr_u) {
        return Err(Error::Range {
            name: "sampleRate".into(),
            min: 8000.0,
            max: 96000.0,
        });
    }
    let velocity = check(options.velocity, 0.0, 1.0, "velocity")?;
    let p = velocity_params(params, velocity);
    let sr = sr_u as f64;

    let modal = p.body_model == BodyModel::Modal;
    let is_hat = !modal && voice.is_hat();
    // Centered balance preserves the independent layer levels at 0.5.
    let metal_gain = if is_hat { 2.0 * p.metal_mix } else { 1.0 };
    let noise_gain = if is_hat {
        2.0 * (1.0 - p.metal_mix)
    } else {
        1.0
    };
    let is_clap = !modal && voice == Voice::Clap;
    // A perceptual damping/strike approximation, not a physical membrane solver.
    let ring_decay = |decay: f64, ratio: f64| {
        if modal {
            decay / (1.0 + 12.0 * p.damping * ratio.sqrt())
        } else {
            decay
        }
    };
    let body_decay = ring_decay(p.body_decay, 1.0);
    let resonances: Vec<Resonance> = if modal || voice.has_resonances() {
        (1..=5)
            .map(|n| {
                let (ratio, level, decay) = p.resonance(n);
                Resonance {
                    ratio,
                    level,
                    decay: ring_decay(decay, ratio),
                }
            })
            .filter(|r| r.level > 0.0)
            .collect()
    } else {
        Vec::new()
    };
    let body_end =
        p.attack + max_of(std::iter::once(body_decay).chain(resonances.iter().map(|r| r.decay)));

    // Separate random stream: changing burst structure never shifts the noise sequence.
    let mut burst_seed = (p.seed as u32) ^ 0x9e37_79b9;
    if burst_seed == 0 {
        burst_seed = 1;
    }
    let mut random_burst = || xorshift(&mut burst_seed) as f64 / 4294967296.0;
    let mut onset = 0.0;
    let mut bursts: Vec<Burst> = Vec::new();
    if is_clap {
        for i in 0..p.burst_count as usize {
            if i > 0 {
                onset += p.burst_spacing
                    * (1.0 + (random_burst() * 2.0 - 1.0) * 0.35 * p.burst_variation);
            }
            let gain = 0.85f64.powf(i as f64)
                * (1.0 + (random_burst() * 2.0 - 1.0) * 0.2 * p.burst_variation);
            bursts.push(Burst { time: onset, gain });
        }
    }
    let tail_start = if is_clap {
        onset + p.burst_spacing
    } else {
        0.0
    };
    let noise_end = if is_clap {
        (onset + p.noise_attack + p.burst_decay).max(if p.tail_level > 0.0 {
            tail_start + p.noise_attack + p.tail_decay
        } else {
            0.0
        })
    } else {
        p.noise_attack + p.noise_decay
    };
    let duration = max_of([
        if p.body_level * metal_gain > 0.0 {
            body_end
        } else {
            0.0
        },
        if p.noise_level * noise_gain > 0.0 {
            noise_end
        } else {
            0.0
        },
        if p.transient_level > 0.0 {
            p.transient_decay
        } else {
            0.0
        },
        0.03,
    ]) + 0.015;
    let len = (duration * sr).ceil() as usize;
    let mut samples = vec![0.0f32; len];

    let mut seed = p.seed as u32;
    let (mut phase, mut low, mut body_low, mut dc_in, mut dc_out) =
        (0.0f64, 0.0f64, 0.0f64, 0.0f64, 0.0f64);
    let cutoff = (sr * 0.4).min(p.noise_lowpass);
    let mut alpha = 1.0 - (-TAU * cutoff / sr).exp();
    let hp_alpha = 1.0 - (-TAU * (sr * 0.4).min(p.noise_highpass) / sr).exp();
    // Parallel resonant low-pass, blended with the original one-pole at zero resonance.
    let w = TAU * cutoff / sr;
    let c = w.cos();
    let q = 0.70710678 + 7.3 * p.noise_resonance;
    let a = w.sin() / (2.0 * q);
    let a0 = 1.0 + a;
    let mut b0 = (1.0 - c) / 2.0 / a0;
    let mut b1 = (1.0 - c) / a0;
    let mut b2 = b0;
    let mut a1 = -2.0 * c / a0;
    let mut a2 = (1.0 - a) / a0;
    let (mut x1, mut x2, mut y1, mut y2) = (0.0f64, 0.0f64, 0.0f64, 0.0f64);
    let mut metal_lp = 1.0 - (-TAU * (sr * 0.4).min(p.metal_lowpass) / sr).exp();
    let metal_hp = 1.0 - (-TAU * (sr * 0.4).min(p.metal_highpass) / sr).exp();
    let (mut metal_low, mut metal_bass) = (0.0f64, 0.0f64);
    // Odd-harmonic oscillator bank: six inharmonic ratios with symmetric fixed detuning.
    const RATIOS: [f64; 6] = [1.0, 1.342, 1.79, 2.13, 2.67, 3.17];
    const OFFSETS: [f64; 6] = [-1.0, 0.6, -0.35, 1.0, -0.7, 0.45];
    let partials: Vec<(f64, f64)> = if is_hat {
        RATIOS
            .iter()
            .enumerate()
            .flat_map(|(index, ratio)| {
                [1.0, 3.0, 5.0, 7.0].map(|harmonic: f64| {
                    (
                        ratio * 2f64.powf(OFFSETS[index] * p.metal_detune / 1200.0) * harmonic,
                        1.0 / harmonic,
                    )
                })
            })
            .collect()
    } else {
        Vec::new()
    };
    let transient_cutoff = (sr * 0.4).min(200.0 * 100f64.powf(p.transient_tone));
    let transient_alpha = 1.0 - (-TAU * transient_cutoff / sr).exp();
    let transient_bypass = p.transient_tone.powf(8.0);
    let transient_hz = (sr * 0.4).min(p.transient_frequency);
    let mut transient_low = 0.0f64;
    let sweep_ratio = 2f64.powf(p.pitch_sweep_semitones / 12.0) - 1.0;
    let fm_enabled = !modal && voice.has_fm() && p.fm_depth > 0.0;
    let (mut fm_phase, mut modulator_phase) = (0.0f64, 0.0f64);
    let shape_enabled = !modal
        && voice.has_body_waveform()
        && p.body_level > 0.0
        && p.body_waveform != BodyWaveform::Sine
        && p.body_waveform_mix > 0.0;
    // Finite Fourier series, with no DC term. Square duty cycle is centered on the
    // sine peak, so a 50% square and the sine blend share fundamental phase.
    let harmonics: Vec<[f64; 2]> = if shape_enabled {
        (0..32)
            .map(|i| {
                let n = (i + 1) as f64;
                match p.body_waveform {
                    BodyWaveform::Triangle => {
                        if (i + 1) % 2 == 1 {
                            [
                                8.0 / PI.powf(2.0) * (-1f64).powf((n - 1.0) / 2.0) / n.powf(2.0),
                                0.0,
                            ]
                        } else {
                            [0.0, 0.0]
                        }
                    }
                    BodyWaveform::Saw => [2.0 / PI * (-1f64).powf(n + 1.0) / n, 0.0],
                    _ => {
                        let a = 4.0 * (PI * n * p.body_pulse_width).sin()
                            / (PI * n)
                            / (2.0 * p.body_pulse_width.max(1.0 - p.body_pulse_width));
                        [a * (n * PI / 2.0).sin(), a * (n * PI / 2.0).cos()]
                    }
                }
            })
            .collect()
    } else {
        Vec::new()
    };
    let limit = sr * 0.45;
    let fade_band = sr * 0.1;
    let body_mix = p.body_waveform_mix;

    let clap_noise_env = |t: f64| {
        bursts.iter().fold(0.0, |sum, burst| {
            sum + burst.gain * env(t - burst.time, p.noise_attack, p.burst_decay)
        }) + p.tail_level * env(t - tail_start, p.noise_attack, p.tail_decay)
    };

    for i in 0..len {
        let t = i as f64 / sr;
        // Octave offsets decay toward zero; the base cutoff is already velocity-adjusted.
        if p.noise_filter_env_amount != 0.0 {
            let moving_cutoff = (sr * 0.4)
                .min(
                    p.noise_lowpass
                        * 2f64.powf(
                            p.noise_filter_env_amount
                                * (-LN1000 * t / p.noise_filter_env_decay).exp(),
                        ),
                )
                .max(20.0);
            alpha = 1.0 - (-TAU * moving_cutoff / sr).exp();
            let angle = TAU * moving_cutoff / sr;
            let cosine = angle.cos();
            let resonance_alpha = angle.sin() / (2.0 * q);
            let divisor = 1.0 + resonance_alpha;
            b0 = (1.0 - cosine) / 2.0 / divisor;
            b1 = (1.0 - cosine) / divisor;
            b2 = b0;
            a1 = -2.0 * cosine / divisor;
            a2 = (1.0 - resonance_alpha) / divisor;
        }
        if is_hat && p.metal_filter_env_amount != 0.0 {
            let moving_cutoff = (sr * 0.4)
                .min(
                    p.metal_lowpass
                        * 2f64.powf(
                            p.metal_filter_env_amount
                                * (-LN1000 * t / p.metal_filter_env_decay).exp(),
                        ),
                )
                .max(20.0);
            metal_lp = 1.0 - (-TAU * moving_cutoff / sr).exp();
        }
        let white = xorshift(&mut seed) as f64 / 2147483648.0 - 1.0;
        low += alpha * (white - low);
        let resonant = b0 * white + b1 * x1 + b2 * x2 - a1 * y1 - a2 * y2;
        x2 = x1;
        x1 = white;
        y2 = y1;
        y1 = resonant;
        let filtered = low * (1.0 - p.noise_resonance) + resonant * p.noise_resonance;
        body_low += hp_alpha * (filtered - body_low);
        let bright_noise = filtered - body_low;
        // Smooth rise to the pressure bend, then return to the unbent pitch.
        let mut bend = 0.0;
        if p.pitch_bend_semitones != 0.0 && t < p.pitch_bend_time + p.pitch_bend_release {
            bend = if t < p.pitch_bend_time {
                0.5 - 0.5 * (PI * t / p.pitch_bend_time).cos()
            } else {
                0.5 + 0.5 * (PI * (t - p.pitch_bend_time) / p.pitch_bend_release).cos()
            };
        }
        let f = (sr * 0.18).min(
            p.frequency
                * (1.0 + sweep_ratio * (-((t / p.pitch_decay).powf(p.pitch_curve))).exp())
                * 2f64.powf(bend * p.pitch_bend_semitones / 12.0),
        );
        phase += TAU * f / sr;
        let mut body_bandwidth = f;
        let mut fm_margin = 0.0;
        if fm_enabled {
            let modulator_hz = (sr * 0.2).min(f * p.fm_ratio);
            modulator_phase += TAU * modulator_hz / sr;
            let index = p.fm_depth * (-LN1000 * t / p.fm_decay).exp();
            // Limit fundamental deviation near the sample-rate ceiling; negative instantaneous
            // frequencies are valid through-zero FM and do not require rectification.
            let deviation = (index * modulator_hz).min((sr * 0.4 - f).max(0.0));
            fm_phase += TAU * (f + deviation * modulator_phase.sin()) / sr;
            body_bandwidth += deviation;
            fm_margin = index.min(1.0) * modulator_hz * 2.0;
        }
        let carrier = if fm_enabled { fm_phase } else { phase };
        let sine = |mult: f64| (carrier * mult).sin();
        let oscillator = |mult: f64| -> f64 {
            if !shape_enabled {
                return sine(mult);
            }
            let angle = carrier * mult;
            let fundamental = angle.sin();
            let cosine = angle.cos();
            let (mut sn, mut cs, mut shaped) = (fundamental, cosine, 0.0);
            for (i, h) in harmonics.iter().enumerate() {
                // Leave room for FM sidebands as well as each harmonic's carrier. This is
                // a conservative bandwidth estimate, not an alias-free guarantee for FM.
                let edge = (i + 1) as f64 * body_bandwidth * mult + fm_margin;
                if edge >= limit {
                    break;
                }
                let fade = ((limit - edge) / fade_band).min(1.0);
                let taper = fade * fade * (3.0 - 2.0 * fade);
                shaped += (h[0] * sn + h[1] * cs) * taper;
                let next_sin = sn * cosine + cs * fundamental;
                cs = cs * cosine - sn * fundamental;
                sn = next_sin;
            }
            fundamental * (1.0 - body_mix) + shaped * body_mix
        };
        let body = if modal {
            sine(1.0) * (1.0 - 0.55 * p.strike_position)
        } else {
            match voice {
                Voice::Kick => oscillator(1.0) + p.tone * 0.18 * oscillator(2.0),
                Voice::Tom => 0.8 * oscillator(1.0) + 0.2 * oscillator(1.5),
                Voice::Snare => 0.65 * oscillator(1.0) + 0.35 * oscillator(1.47),
                Voice::Clap => 0.25 * sine(1.0),
                Voice::Rim => {
                    (oscillator(1.0) + oscillator(2.37) * 0.7 + oscillator(3.1) * 0.3) / 2.0
                }
                Voice::Cowbell => {
                    (oscillator(1.0)
                        + oscillator(1.48)
                        + p.tone * 0.3 * (oscillator(3.0) + oscillator(4.44)))
                        / 2.6
                }
                Voice::ClosedHat | Voice::OpenHat => {
                    let mut metal = 0.0;
                    for &(ratio, amplitude) in &partials {
                        // Fade partials out before Nyquist, including during pitch sweeps.
                        let taper = ((limit - f * ratio) / (sr * 0.05)).clamp(0.0, 1.0);
                        let damping = (-p.metal_damping * 3.0 * (ratio - 1.0).max(0.0) * t
                            / p.body_decay)
                            .exp();
                        metal += sine(ratio) * amplitude * taper * damping;
                    }
                    metal_low += metal_lp * (metal / 3.5 - metal_low);
                    metal_bass += metal_hp * (metal_low - metal_bass);
                    metal_low - metal_bass
                }
            }
        };
        transient_low += transient_alpha * (white - transient_low);
        let click_noise = if p.transient_tone == 1.0 {
            white
        } else {
            transient_low + (white - transient_low) * transient_bypass
        };
        let knock = (TAU * transient_hz * t).sin();
        let impact = match p.transient_type {
            TransientType::Noise => click_noise,
            TransientType::Tonal => knock,
            TransientType::Blend => click_noise * (1.0 - p.transient_mix) + knock * p.transient_mix,
        };
        let transient = impact
            * p.transient_level
            * (-LN1000 * t / p.transient_decay).exp()
            * (t / 0.0005).min(1.0);
        let mut body_signal = body * env(t, p.attack, body_decay);
        for r in &resonances {
            let taper = ((limit - f * r.ratio) / (sr * 0.05)).clamp(0.0, 1.0);
            body_signal += (phase * r.ratio).sin()
                * r.level
                * (if modal {
                    0.25 + 0.75 * p.strike_position
                } else {
                    1.0
                })
                * taper
                * env(t, p.attack, r.decay);
        }
        let noise_env = if is_clap {
            clap_noise_env(t)
        } else {
            env(t, p.noise_attack, p.noise_decay)
        };
        let mut value = metal_gain * p.body_level * body_signal
            + noise_gain * p.noise_level * bright_noise * noise_env
            + transient;
        // DC blocker, saturation, and a final fade prevent offset and truncation clicks.
        let dc = value - dc_in + 0.995 * dc_out;
        dc_in = value;
        dc_out = dc;
        value = (dc * (1.0 + p.drive)).tanh() / (1.0 + p.drive).tanh();
        let fade = ((len - 1 - i) as f64 / (sr * 0.01)).min(1.0);
        samples[i] = (value * p.volume * velocity * fade).clamp(-1.0, 1.0) as f32;
    }
    Ok(Rendered {
        samples,
        sample_rate: sr_u,
    })
}
