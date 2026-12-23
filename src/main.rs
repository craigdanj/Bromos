//! `bromos` — the sound lab, plus offline rendering from the command line.
//!
//! ```text
//! bromos                                   open the sound lab
//! bromos --kit latin --no-audio            options: --kit, --voice, --device N, --no-audio, --play,
//!                                          --size 1520x960, --skin shrug|crug (default shrug)
//! bromos render snare -o snare.wav         one hit  [--kit ID] [--velocity V] [--sample-rate N] [--set key=value …]
//! bromos samples DIR                       every kit to DIR/<kit>/<voice or instrument>.wav (npm run samples)
//! bromos kits                              list kits, voices and instruments
//! bromos devices                           list audio outputs
//! ```

use bromos::{kits, render_params, wav, DrumSynth, Patch, RenderOptions, Voice};
use std::path::{Path, PathBuf};

fn arg(args: &[String], key: &str) -> Option<String> {
    args.iter()
        .position(|a| a == key)
        .and_then(|i| args.get(i + 1).cloned())
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let result = match args.first().map(String::as_str) {
        Some("render") => cmd_render(&args[1..]),
        Some("samples") => cmd_samples(&args[1..]),
        Some("kits") => cmd_kits(),
        Some("devices") => {
            for (i, d) in DrumSynth::output_devices().iter().enumerate() {
                println!("{i}: {d}");
            }
            Ok(())
        }
        Some("-h") | Some("--help") | Some("help") => {
            println!(
                "{}",
                include_str!("main.rs")
                    .lines()
                    .skip(2)
                    .take_while(|l| l.starts_with("//!"))
                    .map(|l| l.trim_start_matches("//!").trim_start_matches(' '))
                    .collect::<Vec<_>>()
                    .join("\n")
            );
            Ok(())
        }
        _ => gui(&args),
    };
    if let Err(e) = result {
        eprintln!("bromos: {e}");
        std::process::exit(1);
    }
}

#[cfg(feature = "gui")]
fn gui(args: &[String]) -> Result<(), Box<dyn std::error::Error>> {
    let skin = match arg(args, "--skin") {
        Some(s) => s.parse()?,
        None => Default::default(),
    };
    let size = arg(args, "--size").and_then(|s| {
        let (w, h) = s.split_once('x')?;
        Some([w.parse().ok()?, h.parse().ok()?])
    });
    bromos::ui::run(bromos::ui::Options {
        skin,
        size,
        kit: arg(args, "--kit"),
        voice: arg(args, "--voice"),
        device: arg(args, "--device").and_then(|d| d.parse().ok()),
        no_audio: args.iter().any(|a| a == "--no-audio"),
        play: args.iter().any(|a| a == "--play"),
        screenshot: arg(args, "--screenshot"),
    })
}

#[cfg(not(feature = "gui"))]
fn gui(_: &[String]) -> Result<(), Box<dyn std::error::Error>> {
    Err("built without the `gui` feature; try `bromos render` or `bromos samples`".into())
}

fn cmd_render(args: &[String]) -> Result<(), Box<dyn std::error::Error>> {
    let voice = Voice::from_key(args.first().ok_or(
        "render: which voice? (kick, snare, clap, closedHat, openHat, tom, rim, cowbell)",
    )?)?;
    let kit_id = arg(args, "--kit").unwrap_or_else(|| "original".into());
    let kit =
        kits::kit(&kit_id).ok_or_else(|| format!("unknown kit {kit_id:?} (see `bromos kits`)"))?;
    let mut patch = Patch::new();
    for (i, a) in args.iter().enumerate() {
        if a == "--set" {
            let kv = args.get(i + 1).ok_or("--set key=value")?;
            let (k, v) = kv.split_once('=').ok_or("--set key=value")?;
            match v.parse::<f64>() {
                Ok(n) => patch.set(k, n),
                Err(_) => {
                    patch.0.insert(k.to_string(), v.into());
                }
            }
        }
    }
    let params = bromos::merge_params(kit.params(voice), &patch)?;
    let options = RenderOptions {
        sample_rate: arg(args, "--sample-rate")
            .map(|s| s.parse())
            .transpose()?
            .unwrap_or(44_100),
        velocity: arg(args, "--velocity")
            .map(|s| s.parse())
            .transpose()?
            .unwrap_or(1.0),
    };
    let audio = render_params(voice, &params, options)?;
    let out = arg(args, "-o").unwrap_or_else(|| format!("{}.wav", voice.key()));
    std::fs::write(&out, wav::encode_wav(&audio)?)?;
    println!(
        "{out}: {} from {} ({:.3} s)",
        kit.label(voice),
        kit.name,
        audio.duration()
    );
    Ok(())
}

/// The layout of `npm run samples`: default voices at the top, then one folder per kit.
fn cmd_samples(args: &[String]) -> Result<(), Box<dyn std::error::Error>> {
    let dir = PathBuf::from(args.first().map(String::as_str).unwrap_or("samples"));
    let write =
        |path: &Path, voice: Voice, kit: &kits::Kit| -> Result<(), Box<dyn std::error::Error>> {
            if let Some(parent) = path.parent() {
                std::fs::create_dir_all(parent)?;
            }
            let audio = render_params(voice, kit.params(voice), RenderOptions::default())?;
            std::fs::write(path, wav::encode_wav(&audio)?)?;
            Ok(())
        };
    let mut count = 0;
    for kit in kits::all() {
        for voice in Voice::ALL {
            let file = match &kit.instruments {
                Some(list) => list
                    .iter()
                    .find(|i| i.voice == voice)
                    .map(|i| i.id.clone())
                    .unwrap_or_else(|| voice.key().into()),
                None => voice.key().into(),
            };
            let path = if kit.id == "original" {
                dir.join(format!("{file}.wav"))
            } else {
                dir.join(&kit.id).join(format!("{file}.wav"))
            };
            write(&path, voice, kit)?;
            count += 1;
        }
    }
    println!("Rendered {count} WAVs to {}", dir.display());
    Ok(())
}

fn cmd_kits() -> Result<(), Box<dyn std::error::Error>> {
    for kit in kits::all() {
        println!(
            "{:<17} {}{}",
            kit.id,
            kit.name,
            if kit.demo { "" } else { "  (library only)" }
        );
        let slots: Vec<String> = Voice::ALL
            .iter()
            .map(|v| format!("{}={}", v.key(), kit.label(*v)))
            .collect();
        println!("                  {}", slots.join(", "));
    }
    Ok(())
}
