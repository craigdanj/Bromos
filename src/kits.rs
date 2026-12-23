//! Sound packs — the data of `kits.js`.
//!
//! `data/kits.json` is generated from the JS sources (`tools/export-kits.mjs`), so every
//! hand-tuned value is carried over exactly. The one exception is the Bromos kit
//! (`original-refined`): `data/bromos-kit.json` retunes it here as an acoustic rock/pop kit,
//! and regenerating `kits.json` leaves that file alone. Each kit holds eight fully resolved voices.
//! The five world-percussion packs also carry instrument names, a 16-step audition
//! groove and its tempo.

use crate::params::{merge_params, Params, Patch, Voice};
use serde::Deserialize;
use std::collections::HashMap;
use std::sync::OnceLock;

/// A named instrument occupying one voice slot of a world-percussion pack.
#[derive(Clone, Debug, Deserialize)]
pub struct Instrument {
    /// Stable id, e.g. `"djembeBass"` (also the sample file name).
    pub id: String,
    pub name: String,
    pub voice: Voice,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Kit {
    /// `KITS` key, e.g. `"deep-dub"`.
    pub id: String,
    pub name: String,
    pub description: String,
    /// Offered in the sound lab (the two first-generation kits are library-only).
    pub demo: bool,
    /// One per [`Voice`], in slot order.
    pub voices: Vec<Params>,
    /// Instrument names per slot (world packs only).
    pub labels: Option<Vec<String>>,
    /// `[voice][step]` intensities 0 / .35 / .65 / 1 (world packs only).
    pub groove: Option<Vec<Vec<f64>>>,
    pub groove_bpm: Option<f64>,
    pub instruments: Option<Vec<Instrument>>,
}

impl Kit {
    pub fn params(&self, voice: Voice) -> &Params {
        &self.voices[voice.index()]
    }
    /// The slot's display name: the instrument for world packs, else the voice name.
    pub fn label(&self, voice: Voice) -> &str {
        self.labels
            .as_ref()
            .map(|l| l[voice.index()].as_str())
            .unwrap_or(voice.name())
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Data {
    kits: Vec<Kit>,
    refinement_notes: Vec<String>,
}

/// `data/bromos-kit.json`: per-voice changes to the JS version of the Bromos kit.
#[derive(Deserialize)]
struct Retune {
    description: String,
    voices: HashMap<Voice, Patch>,
}

/// The `KITS` key of the Bromos kit.
const BROMOS: &str = "original-refined";

fn data() -> &'static Data {
    static DATA: OnceLock<Data> = OnceLock::new();
    DATA.get_or_init(|| {
        let mut data: Data =
            serde_json::from_str(include_str!("../data/kits.json")).expect("embedded kit data");
        let retune: Retune = serde_json::from_str(include_str!("../data/bromos-kit.json"))
            .expect("embedded Bromos kit");
        let kit = data
            .kits
            .iter_mut()
            .find(|k| k.id == BROMOS)
            .expect("Bromos kit");
        kit.description = retune.description;
        for (voice, patch) in &retune.voices {
            let params = &mut kit.voices[voice.index()];
            *params = merge_params(params, patch).expect("Bromos kit parameters");
        }
        data
    })
}

/// Every kit: the 13 sound-lab kits in menu order, then `original` and `808`.
pub fn all() -> &'static [Kit] {
    &data().kits
}

/// The kits offered in the sound lab.
pub fn demo_kits() -> impl Iterator<Item = &'static Kit> {
    all().iter().filter(|k| k.demo)
}

/// Look a kit up by its `KITS` key.
pub fn kit(id: &str) -> Option<&'static Kit> {
    all().iter().find(|k| k.id == id)
}

/// `REFINEMENT_NOTES`: what changed per voice in the refined kits.
pub fn refinement_note(voice: Voice) -> &'static str {
    &data().refinement_notes[voice.index()]
}

/// The demo's "All 8" pattern: every instrument plays, open hats off the closed-hat steps.
pub fn all_voices_groove() -> Vec<Vec<f64>> {
    let hits: [&[(usize, f64)]; 8] = [
        &[(0, 1.0), (6, 0.65), (8, 1.0), (14, 0.65)],
        &[(4, 1.0)],
        &[(12, 1.0)],
        &[
            (0, 0.65),
            (2, 0.35),
            (4, 0.65),
            (6, 0.35),
            (8, 0.65),
            (10, 0.35),
            (12, 0.65),
            (14, 0.35),
        ],
        &[(7, 0.65), (15, 0.65)],
        &[(11, 0.35), (14, 0.65)],
        &[(3, 0.65), (9, 0.35)],
        &[(2, 0.65), (10, 0.35)],
    ];
    hits.iter()
        .map(|h| {
            let mut row = vec![0.0; 16];
            for &(s, v) in *h {
                row[s] = v;
            }
            row
        })
        .collect()
}

/// The demo's "Restore" starter beat.
pub fn starter_groove() -> Vec<Vec<f64>> {
    (0..8)
        .map(|i| {
            (0..16)
                .map(|s| {
                    let on = (i == 0 && [0, 6, 8, 14].contains(&s))
                        || (i == 1 && [4, 12].contains(&s))
                        || (i == 3 && s % 2 == 0)
                        || (i == 4 && s == 15);
                    if on {
                        if s % 4 == 0 {
                            1.0
                        } else {
                            0.65
                        }
                    } else if i == 1 && s == 11 {
                        0.35
                    } else {
                        0.0
                    }
                })
                .collect()
        })
        .collect()
}

/// The groove a kit loads with: its own for world packs, otherwise "All 8".
pub fn kit_groove(kit: &Kit) -> Vec<Vec<f64>> {
    kit.groove.clone().unwrap_or_else(all_voices_groove)
}
