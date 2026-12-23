# Bromos

A Rust port of [Drum Synth JS](https://github.com/craigdanj/Drum-Synth-JS): deterministic percussion synthesis with a desktop sound lab. Audio runs on **[Ichos](https://github.com/craigdanj/Ichos)** and the interface is built with **crug**.

![The sound lab](docs/sound-lab.png)

Every sound is synthesized from oscillators, filtered seeded noise and envelopes, and none is sampled. The renderer is a line-by-line port of `render()` in `drum-synth.js` and produces the **same samples as the JS library**. All 240 kit renders in the test fixtures match exactly, and `bromos samples` writes WAVs byte-identical to `npm run samples`, apart from the Bromos kit, which is retuned here.

## What's included

- **73 parameters per voice** across eight slots (kick, snare, clap, closed hat, open hat, tom, rim, cowbell): pitch sweep and bend, body oscillator shapes, FM, five body resonances, the modal hand-percussion body, noise and metallic layers with filter sweeps, clap bursts, transients, velocity response and drive.
- **15 sound packs**: the 13 sound-lab kits (Middle Eastern, Latin, West African, Indian I and II, Bromos, 808-inspired, Electro / FM, Minimal, Industrial, Deep / Dub, Retro Arcade, Soft / Dusty), plus the library-only `original` and `808`. The world-percussion packs come with instrument names and their audition grooves.
- **An acoustic Bromos kit.** The JS library's version is electronic; here it is retuned as a natural rock and pop kit, with drum-head modes, decays and spectra set against recordings of a real kit, and a little room reverb on every voice (*Dry kit* removes it). The changes are in `data/bromos-kit.json`.
- **Playback** with sample-accurate scheduling, a 32-voice limit, hi-hat choking, equal-power panning, and shared delay and convolution-reverb sends.

## Run it

Clone this repository next to `Ichos`, `crug` and `shrug`, as in `~/projects`:

```sh
cargo run --release                         # open the sound lab
cargo run --release -- --kit latin          # start on a kit (ids: `bromos kits`)
cargo run --release -- --voice openHat --play
cargo run --release -- --no-audio           # no output device: the engine runs silently
cargo run --release -- --device 2           # pick an output (`bromos devices`)
```

### A Mac app with the icon

`cargo run` shows the Bromos icon in the Dock while it runs. For an app you can keep in the Dock, Launchpad or on the Desktop, build a bundle:

```sh
tools/bundle-macos.sh             # target/bundle/Bromos.app
tools/bundle-macos.sh --shrug     # with the multicolour (shrug) skin
tools/bundle-macos.sh --install   # also copy it to ~/Applications
```

### The sound lab

The sound lab is the JS demo as a native window.

- **Pads.** Click a pad or press `A S D F G H J K` to play and select it. `Space` plays or stops the groove.
- **Kit.** Step through the kits or pick one from the list. Your edits are kept separately for each kit. Hi-hat choking and its fade appear when both hats use the classic model.
- **Sequencer.** A 16-step grid with a playhead. With *Use intensity* on, clicking a step cycles it through off, soft (35 %), normal (65 %) and accent (100 %); scrolling over a step changes its strength. *Starter beat*, *All 8 groove* and the five world-groove buttons load patterns; each world groove also sets its kit and tempo.
- **Delay & reverb.** Eight shared controls and a bypass switch. *Try space* sets an eighth-note delay at the current tempo and adds sends to the kit. *Dry kit* zeroes every send, and *Clear tails* silences both effects.
- **Voice.** Set the hit strength and see the hit's dry waveform. *Play sound* plays it, *Export dry WAV* saves it as a one-shot, and *Save preset* writes its parameters and the effect settings as JSON. Below that are the parameter groups that act on this voice, with the demo's explanations. Hover a knob for its full description, and double-click it to reset it to the kit's value.

![808-inspired kit, open hat selected, groove playing](docs/classic-kit.png)

## The shrug skin

![The shrug skin: 808-inspired kit, open hat selected, groove playing](docs/shrug-skin.png)

`shrug-ui/` is a second sound lab with the same engine, kits, sequencer and controls, drawn with the shrug (`egui_audio`) widgets. It uses shrug's whole palette rather than one accent colour:

- **Every voice has a colour.** Kick coral, snare amber, clap violet, closed hat teal and open hat blue, then the cycle repeats. A voice's colour appears on its pad, its row in the pattern grid, its step editor, the LCD, the hit-strength knob and the waveform.
- **Parameter groups are coloured by role**, using shrug's colour language: amber for tone and body values, violet for modulation (FM, bends, velocity response, clap structure), blue for noise and filters, teal for resonances and sends, and coral for impact and drive. Teal also marks what is active (the playhead and the selected voice).
- **The wordmark** is set in [Michroma](https://github.com/googlefonts/Michroma-font) (SIL OFL 1.1, bundled in `shrug-ui/assets/`), with each letter shaded across the violet-to-magenta gradient of the pitch-bend knobs.
- **The delay is blue and the reverb violet**, and each world-groove button lights in its own colour while its kit is active.

It adds a few things the crug skin doesn't have:

- **A step editor for the selected voice.** It is shrug's step sequencer, and its velocity lane sets each step's intensity.
- **Animated pads.** Pads flash in their colour as the groove plays.
- **Audition sweep.** A playhead sweeps the waveform when you audition a sound.
- **Preset loading.** The preset bar loads presets as well as saving them.

```sh
cargo run --release -p bromos-shrug                 # same options as the crug app
cargo run --release -p bromos-shrug -- --kit latin --play
```

shrug is on egui 0.32 and crug on 0.38, so the shrug skin lives in its own crate in this workspace. It expects `shrug` next to this repository, like `Ichos` and `crug`. Both skins share `bromos::lab`, which holds the sound-lab state, the lookahead sequencer and the parameter-group definitions.

## Command line

```sh
bromos render snare -o snare.wav                       # default preset, 44.1 kHz
bromos render tom --kit electro-fm --velocity 0.65 --sample-rate 48000 \
    --set fmDepth=1 --set fmRatio=1.4 --set transientType=tonal
bromos samples samples/                                # every kit, same layout as `npm run samples`
bromos kits                                            # kit ids, slots and instrument names
bromos devices
```

## Library

```rust
use bromos::*;

// Offline, like render() / encodeWav() in Node.
let audio = render(Voice::Snare, &Patch::new().with("decay", 0.32).with("noise", 0.85).with("seed", 123.0),
                   RenderOptions { sample_rate: 48_000, velocity: 0.9 })?;
std::fs::write("snare.wav", encode_wav(&audio)?)?;

// Real-time playback.
let mut drums = DrumSynth::new(SynthOptions { volume: 0.65, ..Default::default() })?;
drums.configure(Voice::Kick, &Patch::new().with("frequency", 48.0).with("decay", 0.7).with("pitchDrop", 3.5))?;
let start = drums.current_time() + 0.1;
drums.trigger(Voice::Kick, Trigger { when: Some(start), ..Default::default() })?;
let hat = drums.trigger(Voice::ClosedHat, Trigger { when: Some(start + 0.25), pan: Some(-0.2), ..Default::default() })?;
drums.stop(&hat)?;                     // cancel a future hit, or fade a playing one over 5 ms

// A whole kit.
let kit = kits::kit("deep-dub").unwrap();
drums.trigger_params(Voice::Tom, kit.params(Voice::Tom), None, 1.0, 0.0)?;
```

| JS | Rust |
|---|---|
| `render(voice, params, { sampleRate, velocity })` | `render(voice, &patch, RenderOptions)`, or `render_params` for complete `Params` |
| `encodeWav(audio)` | `encode_wav(&rendered)` |
| `resolveParams`, `PRESETS`, `PARAMS` | `resolve_params`, `preset(voice)`, `PARAMS` |
| `KITS`, `KIT_*`, `*_LABELS`, `*_GROOVE`, `REFINEMENT_NOTES` | `kits::all()`, `kits::kit(id)`, `Kit::label`, `Kit::groove`, `kits::refinement_note` |
| `new DrumSynth({ volume, maxVoices, chokeEnabled, chokeFade, effects })` | `DrumSynth::new(SynthOptions { … })` |
| `trigger(voice, { when, velocity, pan, params })` → handle | `trigger(voice, Trigger { … })` → `Hit`; `stop(&hit)` |
| `configure`, `getParams`, `setVolume`, `setChoke`, `stopAll` | `configure`, `params`, `set_volume`, `set_choke`, `stop_all` |
| `getEffects`, `setEffects`, `clearEffects` | `effects`, `set_effects`, `clear_effects` |
| `context.currentTime` | `current_time()` (seconds on the audio clock) |

Parameter names are the JS ones (`"pitchSweepSemitones"`), so JS patches and saved presets load directly through serde. A patch follows the same merge rules as the JS library: legacy macros such as `decay`, `noise`, `tone`, `snap` and `pitchDrop` also set their layer parameters, but explicit layer values win. Errors carry the JS messages, for example `frequency must be between 25 and 4000`.

## How playback works

Hits are rendered on the calling thread and cached, up to 64 parameter combinations, as in the JS class. Each hit reaches the audio thread through a lock-free queue with a start frame on the sample clock. The audio thread runs an Ichos `Plugin` in a standalone `Session`; it rebuilds the Web Audio graph for every hit: gain (velocity, choke ramp, 5 ms stop fade), then an equal-power panner, then the master. Each hit's delay and reverb sends tap off after the panner.

- **Delay.** A filtered feedback delay. The lowpass sits inside the loop, at Q −3.0103 dB as in Web Audio.
- **Reverb.** A pre-delay feeds Ichos's partitioned zero-latency `Convolver`, one per channel, using the same seeded two-channel impulse and Web Audio's `normalize` scaling. The result goes through a lowpass to the return.
- **Changing effects.** Settings glide with a 15 ms time constant. A new reverb length builds its impulse off the audio thread and crossfades in.
- **Hi-hat choking.** As in JS, an open hat closes at the first closed hat scheduled during it, and a closure that has begun is irreversible. Modal (hand-percussion) slots never choke.

The audio thread never allocates or frees memory. Finished buffers and replaced convolvers go back to the control thread.

## Development

```sh
cargo test                # adds a check that the audio thread never allocates (debug builds only)
cargo test --release      # 26 tests: renders vs JS, merges, validation, WAV, scheduling, choke, sends, cache
cargo clippy --all-targets
node tools/export-kits.mjs ../Drum-Synth-JS   # regenerate data/kits.json and tests/data/golden.json
```

- `src/params.rs`: voices, the 73 parameters, presets, merging and validation.
- `src/render.rs`: the synthesizer.
- `src/wav.rs`: the WAV encoder.
- `src/kits.rs`: sound packs, loaded from `data/kits.json`, which is generated from the JS sources so no tuned value is retyped, plus the acoustic Bromos kit in `data/bromos-kit.json`.
- `src/effects.rs`: the delay and reverb buses.
- `src/engine.rs`: the audio-thread processor.
- `src/synth.rs`: `DrumSynth`, the live, preview and offline hosts.
- `src/lab/`: the sound-lab state and lookahead sequencer (scheduling 100 ms ahead every 25 ms), plus the parameter groups. Both skins share it.
- `src/ui/`: the crug sound lab.
- `shrug-ui/`: the shrug sound lab (`bromos-shrug`).

## License

MIT
