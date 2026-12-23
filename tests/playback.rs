//! The Ichos playback engine, driven offline: scheduling, cancellation, polyphony,
//! hi-hat choking, effect sends and caching (ported from the JS playback, choke and
//! effects tests).

use bromos::synth::{OfflineEngine, Output};
use bromos::*;

const SR: u32 = 48_000;

fn synth(o: SynthOptions) -> (DrumSynth, OfflineEngine) {
    DrumSynth::offline(
        SynthOptions {
            output: Output::Preview,
            ..o
        },
        SR,
    )
    .unwrap()
}

fn dry() -> SynthOptions {
    SynthOptions {
        volume: 1.0,
        ..Default::default()
    }
}

fn left(stereo: &[f32]) -> Vec<f32> {
    stereo.chunks_exact(2).map(|f| f[0]).collect()
}

fn energy(x: &[f32]) -> f64 {
    x.iter().map(|&s| s as f64 * s as f64).sum()
}

#[test]
fn a_live_hit_matches_offline_rendering_times_velocity_and_pan() {
    let (mut s, mut e) = synth(dry());
    s.trigger(
        Voice::Snare,
        Trigger {
            velocity: Some(0.8),
            ..Default::default()
        },
    )
    .unwrap();
    let out = e.render(48_000);
    // Velocity is applied once, by the gain stage, not twice.
    let offline = render(
        Voice::Snare,
        &Patch::new(),
        RenderOptions {
            sample_rate: SR,
            velocity: 1.0,
        },
    )
    .unwrap()
    .samples;
    let g = 0.8 * std::f32::consts::FRAC_1_SQRT_2;
    for (i, &x) in offline.iter().enumerate() {
        assert!((out[i * 2] - x * g).abs() < 1e-5, "frame {i}");
        assert!((out[i * 2 + 1] - x * g).abs() < 1e-5, "frame {i}");
    }
}

#[test]
fn scheduling_places_hits_on_the_sample_clock_and_hard_pan_works() {
    let (mut s, mut e) = synth(dry());
    s.trigger(
        Voice::Rim,
        Trigger {
            when: Some(0.1),
            pan: Some(-1.0),
            ..Default::default()
        },
    )
    .unwrap();
    let out = e.render(24_000);
    let first = out.chunks_exact(2).position(|f| f[0] != 0.0).unwrap();
    // Every render starts on an exact zero (the attack envelope starts at 0).
    let offline = render(
        Voice::Rim,
        &Patch::new(),
        RenderOptions {
            sample_rate: SR,
            velocity: 1.0,
        },
    )
    .unwrap()
    .samples;
    assert_eq!(
        first,
        4800 + offline.iter().position(|&x| x != 0.0).unwrap()
    );
    assert!(out.chunks_exact(2).all(|f| f[1].abs() < 1e-7), "hard left");
}

#[test]
fn past_times_play_now_and_stopping_a_future_hit_cancels_it() {
    let (mut s, mut e) = synth(dry());
    e.render(4800);
    let h = s
        .trigger(
            Voice::Kick,
            Trigger {
                when: Some(0.0),
                ..Default::default()
            },
        )
        .unwrap();
    assert!((h.when - s.current_time()).abs() < 1e-9);
    let future = s
        .trigger(
            Voice::Clap,
            Trigger {
                when: Some(0.5),
                ..Default::default()
            },
        )
        .unwrap();
    s.stop(&future).unwrap();
    let out = e.render(48_000);
    let kick_len = render(
        Voice::Kick,
        &Patch::new(),
        RenderOptions {
            sample_rate: SR,
            velocity: 1.0,
        },
    )
    .unwrap()
    .samples
    .len();
    assert!(
        out[kick_len * 2..].iter().all(|&x| x == 0.0),
        "cancelled clap never plays"
    );
}

#[test]
fn stop_fades_a_playing_hit_within_six_ms() {
    let (mut s, mut e) = synth(dry());
    let h = s.trigger(Voice::OpenHat, Trigger::default()).unwrap();
    e.render(4800);
    s.stop(&h).unwrap();
    s.stop(&h).unwrap(); // idempotent
    let out = left(&e.render(4800));
    assert!(out[0].abs() > 0.0);
    assert!(out[(0.006 * SR as f64) as usize + 256..]
        .iter()
        .all(|&x| x == 0.0));
}

#[test]
fn polyphony_limit_stops_the_oldest_hit() {
    let (mut s, mut e) = synth(SynthOptions {
        max_voices: 2,
        ..dry()
    });
    for v in [Voice::Kick, Voice::Tom, Voice::Cowbell] {
        s.trigger(v, Trigger::default()).unwrap();
    }
    e.render(256);
    assert_eq!(s.active_voices(), 2);
}

/// Left channel of: an open hat at 0, optionally a closed hat at `closed_at`.
fn hats(choke: bool, closed_at: Option<f64>, open_kit: &str) -> Vec<f32> {
    let (mut s, mut e) = synth(SynthOptions {
        choke_enabled: choke,
        ..dry()
    });
    let kit = kits::kit(open_kit).unwrap();
    s.trigger_params(
        Voice::OpenHat,
        kit.params(Voice::OpenHat),
        Some(0.0),
        1.0,
        0.0,
    )
    .unwrap();
    if let Some(t) = closed_at {
        s.trigger(
            Voice::ClosedHat,
            Trigger {
                when: Some(t),
                ..Default::default()
            },
        )
        .unwrap();
    }
    left(&e.render(48_000))
}

#[test]
fn closed_hat_chokes_an_open_hat_at_its_scheduled_time() {
    let open = hats(true, None, "original");
    let both = hats(true, Some(0.1), "original");
    let closed_only = {
        let (mut s, mut e) = synth(dry());
        s.trigger(
            Voice::ClosedHat,
            Trigger {
                when: Some(0.1),
                ..Default::default()
            },
        )
        .unwrap();
        left(&e.render(48_000))
    };
    let at = 4800;
    // Identical before the closure…
    assert_eq!(&both[..at], &open[..at]);
    // …and only the closed hat remains once the 5 ms fade is over.
    let after = at + 240 + 1;
    for i in after..both.len() {
        assert!((both[i] - closed_only[i]).abs() < 1e-6, "frame {i}");
    }
    assert!(energy(&open[after..]) > 1e-3);
}

#[test]
fn disabled_choke_and_modal_hats_do_not_choke() {
    let open = hats(false, None, "original");
    let both = hats(false, Some(0.1), "original");
    assert!(energy(&both[6000..]) > energy(&open[6000..]) * 0.5);
    // Riq shake (modal) keeps ringing over a classic closed hat.
    let modal = hats(true, None, "middle-eastern");
    let modal_both = hats(true, Some(0.1), "middle-eastern");
    assert_eq!(&modal_both[..4800], &modal[..4800]);
    assert!(energy(&modal_both[6000..]) >= energy(&modal[6000..]) * 0.99);
}

#[test]
fn sends_add_wet_tails_bypass_clears_them_and_dry_output_is_unchanged() {
    let mut p = preset(Voice::Rim);
    p.reverb_send = 0.5;
    p.delay_send = 0.5;
    let len = render(
        Voice::Rim,
        &Patch::new(),
        RenderOptions {
            sample_rate: SR,
            velocity: 1.0,
        },
    )
    .unwrap()
    .samples
    .len();

    let (mut s, mut e) = synth(dry());
    s.trigger_params(Voice::Rim, &p, None, 1.0, 0.0).unwrap();
    let wet = e.render(48_000);
    assert!(
        energy(&wet[len * 2 + 2000..]) > 1e-4,
        "tail rings after the dry hit"
    );

    let (mut s, mut e) = synth(SynthOptions {
        effects: EffectSettings {
            enabled: false,
            ..Default::default()
        },
        ..dry()
    });
    s.trigger_params(Voice::Rim, &p, None, 1.0, 0.0).unwrap();
    let bypassed = e.render(48_000);
    assert!(
        bypassed[len * 2..].iter().all(|&x| x == 0.0),
        "no wet signal when disabled"
    );

    let (mut s, mut e) = synth(dry());
    s.trigger_params(Voice::Rim, &p, None, 1.0, 0.0).unwrap();
    e.render(len + 4800);
    s.clear_effects().unwrap();
    let after = e.render(9600);
    assert!(after.iter().all(|&x| x == 0.0), "tails cleared");
}

#[test]
fn send_only_edits_reuse_the_dry_buffer_and_the_cache_is_bounded() {
    let (mut s, mut e) = synth(dry());
    let mut p = preset(Voice::Tom);
    s.trigger_params(Voice::Tom, &p, None, 1.0, 0.0).unwrap();
    p.delay_send = 0.4;
    s.trigger_params(Voice::Tom, &p, None, 1.0, 0.0).unwrap();
    assert_eq!(s.cached(), 1);
    s.trigger_params(Voice::Tom, &p, None, 0.5, 0.0).unwrap();
    assert_eq!(
        s.cached(),
        1,
        "default presets ignore velocity, so the buffer is shared"
    );
    for i in 0..70 {
        let q = Patch::new().with("frequency", 100.0 + i as f64);
        s.trigger(
            Voice::Kick,
            Trigger {
                params: Some(q),
                velocity: Some(0.0),
                ..Default::default()
            },
        )
        .unwrap();
        e.render(256);
    }
    assert_eq!(s.cached(), 64);
}

#[test]
fn configure_merges_and_invalid_values_are_rejected() {
    let (mut s, _e) = synth(dry());
    s.configure(Voice::Kick, &Patch::new().with("decay", 0.9))
        .unwrap();
    assert_eq!(s.params(Voice::Kick).body_decay, 0.9);
    assert!(s
        .configure(Voice::Kick, &Patch::new().with("decay", 9.0))
        .is_err());
    assert_eq!(
        s.params(Voice::Kick).decay,
        0.9,
        "a failed configure changes nothing"
    );
    assert!(s.set_volume(2.0).is_err());
    assert!(s.set_choke(None, Some(1.0)).is_err());
    assert!(s
        .trigger(
            Voice::Kick,
            Trigger {
                pan: Some(3.0),
                ..Default::default()
            }
        )
        .is_err());
    let mut fx = s.effects();
    fx.delay_feedback = 0.95;
    assert_eq!(
        s.set_effects(fx).unwrap_err().to_string(),
        "effects.delayFeedback must be between 0 and 0.85"
    );
}

#[test]
fn reverb_impulse_is_deterministic_stereo_and_decays() {
    let [l, r] = effects::reverb_impulse(48_000.0, 1.6);
    assert_eq!(
        [l.clone(), r.clone()],
        effects::reverb_impulse(48_000.0, 1.6)
    );
    assert_eq!(l.len(), (48_000.0f64 * 1.6).ceil() as usize);
    assert_eq!(l.len(), r.len());
    assert_ne!(l, r);
    let n = l.len();
    assert!(energy(&l[..n / 4]) > 100.0 * energy(&l[n * 3 / 4..]));
    assert_eq!(*l.last().unwrap(), 0.0);
}

/// Debug builds only: Ichos's guard panics if the audio thread allocates or frees.
#[cfg(debug_assertions)]
#[test]
fn the_audio_thread_never_allocates() {
    use ichos::audio_thread::{set_mode, GuardMode};
    set_mode(GuardMode::Panic);
    let (mut s, mut e) = synth(dry());
    let kit = kits::kit("original-refined").unwrap();
    for round in 0..4 {
        for v in Voice::ALL {
            let mut p = kit.params(v).clone();
            p.delay_send = 0.3;
            s.trigger_params(v, &p, None, 1.0, 0.0).unwrap();
        }
        e.render(4_800);
        // A new impulse, its crossfade, then a stop while everything rings.
        s.set_effects(EffectSettings {
            reverb_decay: 0.5 + round as f64 * 0.3,
            ..Default::default()
        })
        .unwrap();
        e.render(9_600);
        s.stop_all().unwrap();
        e.render(4_800);
    }
}
