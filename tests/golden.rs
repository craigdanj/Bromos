//! The Rust renderer against Drum Synth JS. `tests/data/golden.json` was produced by
//! `tools/export-kits.mjs` from the JS sources: for every kit, voice and two velocities
//! it records the length, sums, peak and every 97th sample at 22.05 kHz.

use bromos::*;
use serde_json::Value;

fn golden() -> Value {
    serde_json::from_str(include_str!("data/golden.json")).unwrap()
}

// Renders are bit-identical on x86-64 Linux; allow a little libm slack elsewhere.
const TOL: f64 = 2e-5;

#[test]
fn every_kit_voice_matches_the_js_renderer() {
    let g = golden();
    let renders = g["renders"].as_array().unwrap();
    assert_eq!(renders.len(), 15 * 8 * 2);
    // The JS kit data itself: `kits::kit` retunes the Bromos kit.
    let js: Value = serde_json::from_str(include_str!("../data/kits.json")).unwrap();
    let js_kits: Vec<kits::Kit> = serde_json::from_value(js["kits"].clone()).unwrap();
    for r in renders {
        let id = r["kit"].as_str().unwrap();
        let kit = js_kits.iter().find(|k| k.id == id).unwrap();
        let voice = Voice::from_key(r["voice"].as_str().unwrap()).unwrap();
        let velocity = r["velocity"].as_f64().unwrap();
        let out = render_params(
            voice,
            kit.params(voice),
            RenderOptions {
                sample_rate: 22050,
                velocity,
            },
        )
        .unwrap();
        let name = format!("{} {} v{}", kit.id, voice, velocity);
        assert_eq!(
            out.samples.len() as u64,
            r["len"].as_u64().unwrap(),
            "{name}: length"
        );
        for (i, pick) in r["picks"].as_array().unwrap().iter().enumerate() {
            let js = pick.as_f64().unwrap();
            let rs = out.samples[i * 97] as f64;
            assert!(
                (js - rs).abs() <= TOL,
                "{name}: sample {} is {rs}, JS {js}",
                i * 97
            );
        }
        let sumsq: f64 = out.samples.iter().map(|&s| s as f64 * s as f64).sum();
        let js_sumsq = r["sumsq"].as_f64().unwrap();
        assert!(
            (sumsq - js_sumsq).abs() <= 1e-6 * js_sumsq.max(1.0),
            "{name}: energy {sumsq} vs {js_sumsq}"
        );
        let peak = out.samples.iter().fold(0.0f32, |m, s| m.max(s.abs())) as f64;
        assert!(
            (peak - r["peak"].as_f64().unwrap()).abs() <= TOL,
            "{name}: peak"
        );
    }
}

#[test]
fn presets_match_js() {
    let g = golden();
    for voice in Voice::ALL {
        let js: Params = serde_json::from_value(g["presets"][voice.key()].clone()).unwrap();
        assert_eq!(preset(voice), js, "{voice}");
    }
}

#[test]
fn legacy_macro_merges_match_js() {
    let g = golden();
    for m in g["merges"].as_array().unwrap() {
        let voice = Voice::from_key(m["voice"].as_str().unwrap()).unwrap();
        let overrides: Patch = serde_json::from_value(m["overrides"].clone()).unwrap();
        let js: Params = serde_json::from_value(m["resolved"].clone()).unwrap();
        let rs = resolve_params(voice, &overrides).unwrap();
        for spec in PARAMS {
            let (a, b) = (rs.get(spec.key).unwrap(), js.get(spec.key).unwrap());
            assert!(
                (a - b).abs() <= 1e-12 * b.abs().max(1.0),
                "{voice} {overrides:?}: {} = {a}, JS {b}",
                spec.key
            );
        }
        assert_eq!(
            (rs.body_model, rs.transient_type, rs.body_waveform),
            (js.body_model, js.transient_type, js.body_waveform)
        );
    }
}

#[test]
fn kit_catalogue() {
    assert_eq!(kits::all().len(), 15);
    assert_eq!(kits::demo_kits().count(), 13);
    for kit in kits::all() {
        assert_eq!(kit.voices.len(), 8, "{}", kit.id);
        for v in Voice::ALL {
            kit.params(v).validate().unwrap();
        }
        if let Some(g) = &kit.groove {
            assert_eq!(g.len(), 8);
            assert!(g.iter().all(
                |row| row.len() == 16 && row.iter().all(|v| [0.0, 0.35, 0.65, 1.0].contains(v))
            ));
            assert!(
                kit.labels.is_some()
                    && kit.instruments.as_ref().unwrap().len() == 8
                    && kit.groove_bpm.is_some()
            );
        }
    }
    let wa = kits::kit("west-african").unwrap();
    assert_eq!(wa.label(Voice::Kick), "Djembe bass");
    assert_eq!(wa.groove_bpm, Some(112.0));
    assert_eq!(
        kits::kit("deep-dub").unwrap().label(Voice::ClosedHat),
        "Closed hat"
    );
}

/// Every kit but Bromos is the JS kit; Bromos is retuned as an acoustic kit that never clips.
#[test]
fn only_the_bromos_kit_is_retuned() {
    let js: Value = serde_json::from_str(include_str!("../data/kits.json")).unwrap();
    let js_kits: Vec<kits::Kit> = serde_json::from_value(js["kits"].clone()).unwrap();
    for (kit, js) in kits::all().iter().zip(&js_kits) {
        assert_eq!(kit.id, js.id);
        for v in Voice::ALL {
            let same = kit.params(v) == js.params(v);
            assert_eq!(same, kit.id != "original-refined", "{} {v}", kit.id);
        }
    }
    let bromos = kits::kit("original-refined").unwrap();
    for v in Voice::ALL {
        for sample_rate in [44_100, 48_000] {
            let options = RenderOptions {
                sample_rate,
                velocity: 1.0,
            };
            let out = render_params(v, bromos.params(v), options).unwrap();
            let peak = out.samples.iter().fold(0.0f32, |m, s| m.max(s.abs()));
            assert!((0.2..0.99).contains(&peak), "{v} peaks at {peak}");
        }
    }
}
