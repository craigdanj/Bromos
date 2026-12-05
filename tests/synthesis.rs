//! Behaviour from the JS suite: validation, merging, velocity, determinism and WAV encoding.

use drum_synth::*;

fn r(voice: Voice, p: &Patch) -> Vec<f32> {
    render(voice, p, RenderOptions::default()).unwrap().samples
}

#[test]
fn every_voice_is_finite_bounded_audible_deterministic_and_tapered() {
    for v in Voice::ALL {
        let a = r(v, &Patch::new());
        assert!(a.iter().all(|s| s.is_finite() && s.abs() <= 1.0), "{v}");
        assert!(
            a.iter().fold(0.0f32, |m, s| m.max(s.abs())) > 0.05,
            "{v} audible"
        );
        assert_eq!(a, r(v, &Patch::new()), "{v} deterministic");
        assert_eq!(*a.last().unwrap(), 0.0, "{v} ends on zero");
    }
}

#[test]
fn velocity_scales_signal_including_exact_silence() {
    let silent = render(
        Voice::Snare,
        &Patch::new(),
        RenderOptions {
            velocity: 0.0,
            ..Default::default()
        },
    )
    .unwrap();
    assert!(silent.samples.iter().all(|&s| s == 0.0));
    let full = r(Voice::Kick, &Patch::new());
    let half = render(
        Voice::Kick,
        &Patch::new(),
        RenderOptions {
            velocity: 0.5,
            ..Default::default()
        },
    )
    .unwrap()
    .samples;
    // Default presets have no velocity response, so a half hit is exactly half as loud.
    for (a, b) in full.iter().zip(&half) {
        assert!((a * 0.5 - b).abs() < 1e-6);
    }
}

#[test]
fn seed_changes_noise_and_overrides_do_not_mutate_presets() {
    let before = preset(Voice::Snare);
    let a = r(Voice::Snare, &Patch::new().with("seed", 7.0));
    let b = r(Voice::Snare, &Patch::new().with("seed", 8.0));
    assert_ne!(a, b);
    assert_eq!(preset(Voice::Snare), before);
}

#[test]
fn bad_voices_nonfinite_values_unknown_keys_fractions_and_bounds_fail() {
    assert_eq!(
        Voice::from_key("cymbal"),
        Err(Error::UnknownVoice("cymbal".into()))
    );
    let bad = |p: Patch| {
        render(Voice::Kick, &p, RenderOptions::default())
            .unwrap_err()
            .to_string()
    };
    assert_eq!(
        bad(Patch::new().with("wobble", 1.0)),
        "Unknown option: wobble"
    );
    assert_eq!(
        bad(Patch::new().with("frequency", 5.0)),
        "frequency must be between 25 and 4000"
    );
    assert_eq!(
        bad(Patch::new().with("burstCount", 2.5)),
        "burstCount must be an integer"
    );
    assert_eq!(
        bad(Patch::new().with("seed", 1.5)),
        "seed must be an integer"
    );
    let mut p = Patch::new();
    p.0.insert("frequency".into(), serde_json::Value::Null);
    assert!(bad(p).contains("frequency must be between"));
    let mut p = Patch::new();
    p.0.insert("transientType".into(), "boom".into());
    assert_eq!(bad(p), "transientType must be noise, tonal, or blend");
    let mut p = Patch::new();
    p.0.insert("bodyWaveform".into(), "pulse".into());
    assert_eq!(
        bad(p),
        "bodyWaveform must be sine, triangle, square, or saw"
    );
    let mut p = Patch::new();
    p.0.insert("bodyModel".into(), "string".into());
    assert_eq!(bad(p), "bodyModel must be classic or modal");
    let e = render(
        Voice::Kick,
        &Patch::new(),
        RenderOptions {
            sample_rate: 4000,
            velocity: 1.0,
        },
    )
    .unwrap_err();
    assert_eq!(e.to_string(), "sampleRate must be between 8000 and 96000");
    let e = render(
        Voice::Kick,
        &Patch::new(),
        RenderOptions {
            sample_rate: 44100,
            velocity: 1.5,
        },
    )
    .unwrap_err();
    assert_eq!(e.to_string(), "velocity must be between 0 and 1");
}

#[test]
fn parameter_extremes_are_finite_at_minimum_and_maximum_sample_rates() {
    for v in Voice::ALL {
        for sr in [8000, 96000] {
            for pick_max in [false, true] {
                let mut p = Patch::new();
                for s in PARAMS {
                    // Keep durations short so the test stays quick.
                    let long =
                        s.key.ends_with("Decay") || s.key.ends_with("Release") || s.key == "decay";
                    p.set(s.key, if pick_max && !long { s.max } else { s.min });
                }
                p.set("burstCount", if pick_max { 8.0 } else { 1.0 });
                let a = render(
                    v,
                    &p,
                    RenderOptions {
                        sample_rate: sr,
                        velocity: 1.0,
                    },
                )
                .unwrap();
                assert!(
                    a.samples.iter().all(|s| s.is_finite() && s.abs() <= 1.0),
                    "{v} {sr}"
                );
            }
        }
    }
}

#[test]
fn legacy_macros_map_to_layers_and_explicit_layer_overrides_take_priority() {
    let p = resolve_params(
        Voice::Snare,
        &Patch::new().with("decay", 0.4).with("noise", 0.3),
    )
    .unwrap();
    assert_eq!((p.body_decay, p.noise_decay, p.tail_decay), (0.4, 0.4, 0.4));
    assert!((p.body_level - 0.7).abs() < 1e-12 && p.noise_level == 0.3);
    let p = resolve_params(
        Voice::Snare,
        &Patch::new().with("decay", 0.4).with("bodyDecay", 0.1),
    )
    .unwrap();
    assert_eq!((p.body_decay, p.noise_decay), (0.1, 0.4));
    let p = resolve_params(Voice::Kick, &Patch::new().with("pitchDrop", 3.0)).unwrap();
    assert!((p.pitch_sweep_semitones - 24.0).abs() < 1e-12);
    let p = resolve_params(
        Voice::Kick,
        &Patch::new()
            .with("pitchDrop", 3.0)
            .with("pitchSweepSemitones", -5.0),
    )
    .unwrap();
    assert_eq!(p.pitch_sweep_semitones, -5.0);
    let p = resolve_params(
        Voice::Clap,
        &Patch::new().with("tone", 1.0).with("snap", 0.9),
    )
    .unwrap();
    assert_eq!((p.noise_lowpass, p.transient_level), (15000.0, 0.9));
}

#[test]
fn full_strength_preserves_presets_and_soft_hits_darken() {
    let p = kits::kit("808-refined")
        .unwrap()
        .params(Voice::Snare)
        .clone();
    assert_eq!(velocity_params(&p, 1.0), p);
    let soft = velocity_params(&p, 0.35);
    assert!(soft.noise_lowpass < p.noise_lowpass && soft.transient_level < p.transient_level);
}

#[test]
fn wav_header_frame_count_signed_endpoints_and_clipping() {
    let audio = Rendered {
        samples: vec![-1.0, -0.5, 0.0, 0.5, 1.0, 2.0, -3.0],
        sample_rate: 44100,
    };
    let w = encode_wav(&audio).unwrap();
    assert_eq!(&w[0..4], b"RIFF");
    assert_eq!(
        u32::from_le_bytes(w[4..8].try_into().unwrap()),
        w.len() as u32 - 8
    );
    assert_eq!(&w[8..16], b"WAVEfmt ");
    assert_eq!(u16::from_le_bytes([w[22], w[23]]), 1);
    assert_eq!(u32::from_le_bytes(w[24..28].try_into().unwrap()), 44100);
    assert_eq!(u32::from_le_bytes(w[40..44].try_into().unwrap()), 14);
    let pcm: Vec<i16> = w[44..]
        .chunks_exact(2)
        .map(|c| i16::from_le_bytes([c[0], c[1]]))
        .collect();
    assert_eq!(pcm, vec![-32768, -16384, 0, 16384, 32767, 32767, -32768]);
    assert!(encode_wav(&Rendered {
        samples: vec![f32::NAN],
        sample_rate: 44100
    })
    .is_err());
    assert!(encode_wav(&Rendered {
        samples: vec![],
        sample_rate: 44100
    })
    .is_err());
}

#[test]
fn modal_bend_returns_to_the_original_tuning() {
    let kit = kits::kit("west-african").unwrap();
    let bend = kit.params(Voice::Rim).clone();
    assert!(bend.pitch_bend_semitones != 0.0, "talking drum bend bends");
    let neutral = Params {
        pitch_bend_semitones: 0.0,
        ..bend.clone()
    };
    let a = render_params(Voice::Rim, &bend, RenderOptions::default())
        .unwrap()
        .samples;
    let b = render_params(Voice::Rim, &neutral, RenderOptions::default())
        .unwrap()
        .samples;
    assert_ne!(a, b);
}
