//! [`DrumSynth`]: the playback engine — the native counterpart of the JS `DrumSynth` class.
//!
//! Hits are rendered on the calling thread (cached, up to 64 parameter combinations)
//! and handed to the audio thread's [`Processor`] through a lock-free queue, with an
//! absolute start time on the audio clock. Audio runs on a Soniclaw [`OutputHost`]; if
//! no output device can be opened the same engine runs on a paced thread ("preview"),
//! and [`DrumSynth::offline`] drives it by hand for rendering and tests.

use crate::effects::{build_reverb, EffectSettings};
use crate::engine::{Command, EngineShared, Garbage, Processor, ProcessorOptions, TriggerCommand};
use crate::params::{check, merge_params, velocity_params, BodyModel, Error, Params, Patch, Voice};
use crate::render::{render_params, RenderOptions};
use soniclaw::core::ProcessSpec;
use soniclaw::device::{OutputHost, Telemetry};
use soniclaw::engine::Engine;
use std::collections::{HashMap, VecDeque};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

/// Frames per audio callback block.
pub const BLOCK: usize = 256;
const CACHE_SIZE: usize = 64;

/// Where the audio goes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Output {
    /// The system's default output device.
    #[default]
    Default,
    /// Output device by index (see [`DrumSynth::output_devices`]).
    Device(usize),
    /// No device: run the engine on a paced thread and discard the audio.
    Preview,
}

/// `new DrumSynth({ volume, maxVoices, chokeEnabled, chokeFade, effects })`.
#[derive(Clone, Debug)]
pub struct SynthOptions {
    /// Master volume 0–1 (default 0.7).
    pub volume: f64,
    /// Polyphony limit 1–128 (default 32). The oldest hit is stopped at the limit.
    pub max_voices: usize,
    /// Closed hats cut open hats (default true).
    pub choke_enabled: bool,
    /// Choke fade in seconds, 0.001–0.1 (default 0.005).
    pub choke_fade: f64,
    pub effects: EffectSettings,
    pub output: Output,
}

impl Default for SynthOptions {
    fn default() -> Self {
        Self {
            volume: 0.7,
            max_voices: 32,
            choke_enabled: true,
            choke_fade: 0.005,
            effects: EffectSettings::default(),
            output: Output::Default,
        }
    }
}

/// `trigger()` options.
#[derive(Clone, Debug, Default)]
pub struct Trigger {
    /// Absolute time on the audio clock ([`DrumSynth::current_time`]) in seconds. Past
    /// times and `None` play immediately.
    pub when: Option<f64>,
    /// 0–1, default 1.
    pub velocity: Option<f64>,
    /// −1–1, default 0.
    pub pan: Option<f64>,
    /// Overrides for this hit only, merged onto the voice's configured parameters.
    pub params: Option<Patch>,
}

/// A scheduled or playing hit (`{ voice, when, stop() }`). Stop it with [`DrumSynth::stop`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Hit {
    pub id: u64,
    pub voice: Voice,
    /// Start time in seconds on the audio clock.
    pub when: f64,
}

struct Preview {
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl Drop for Preview {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

/// The device stream lives on its own thread (cpal streams can't move between
/// threads), which keeps `DrumSynth` `Send`.
struct LiveHost {
    stop: std::sync::mpsc::Sender<()>,
    thread: Option<JoinHandle<()>>,
}

impl Drop for LiveHost {
    fn drop(&mut self) {
        let _ = self.stop.send(());
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

/// Open `device` on a thread that owns the stream until the returned host is dropped.
fn start_live(engine: Engine, device: Option<usize>) -> Result<(LiveHost, String), String> {
    let (ready_tx, ready_rx) = std::sync::mpsc::channel::<Result<String, String>>();
    let (stop_tx, stop_rx) = std::sync::mpsc::channel::<()>();
    let thread = std::thread::Builder::new()
        .name("drum-synth-output".into())
        .spawn(move || {
            match OutputHost::start(
                engine,
                device,
                BLOCK,
                vec![],
                Arc::new(Telemetry::default()),
            ) {
                Ok(host) => {
                    let _ = ready_tx.send(Ok(format!(
                        "{} · {} Hz",
                        host.device_name, host.spec.sample_rate
                    )));
                    let _ = stop_rx.recv();
                    drop(host);
                }
                Err(e) => {
                    let _ = ready_tx.send(Err(e.to_string()));
                }
            }
        })
        .map_err(|e| e.to_string())?;
    match ready_rx.recv() {
        Ok(Ok(status)) => Ok((
            LiveHost {
                stop: stop_tx,
                thread: Some(thread),
            },
            status,
        )),
        Ok(Err(e)) => {
            let _ = thread.join();
            Err(e)
        }
        Err(_) => Err("the output thread stopped".into()),
    }
}

enum Host {
    Live(#[allow(dead_code)] LiveHost),
    Preview(#[allow(dead_code)] Preview),
    Offline,
}

/// Drives an offline [`DrumSynth`] engine: pull audio a block at a time.
pub struct OfflineEngine {
    engine: Engine,
    block: usize,
}

impl OfflineEngine {
    /// Render `frames` frames of interleaved stereo.
    pub fn render(&mut self, frames: usize) -> Vec<f32> {
        let mut out = vec![0.0f32; frames * 2];
        for chunk in out.chunks_mut(self.block * 2) {
            let _ = self.engine.process(chunk, &[]);
        }
        out
    }
}

/// The real-time drum player.
pub struct DrumSynth {
    kit: Vec<Params>,
    cache: HashMap<String, Arc<[f32]>>,
    cache_order: VecDeque<String>,
    commands: rtrb::Producer<Command>,
    garbage: rtrb::Consumer<Garbage>,
    shared: Arc<EngineShared>,
    effects: EffectSettings,
    volume: f64,
    choke_enabled: bool,
    choke_fade: f64,
    max_voices: usize,
    next_id: u64,
    host: Host,
    status: String,
}

fn validate(o: &SynthOptions) -> Result<(), Error> {
    check(o.volume, 0.0, 1.0, "volume")?;
    check(o.max_voices as f64, 1.0, 128.0, "maxVoices")?;
    check(o.choke_fade, 0.001, 0.1, "chokeFade")?;
    o.effects.validate()
}

impl DrumSynth {
    /// Output device names.
    pub fn output_devices() -> Vec<String> {
        OutputHost::devices().unwrap_or_default()
    }

    /// Start a player on `options.output`. If the device can't be opened it falls back
    /// to preview mode; [`status`](Self::status) says which.
    pub fn new(options: SynthOptions) -> Result<Self, Error> {
        validate(&options)?;
        let (mut synth, processor) = Self::parts(&options);
        let mut engine = Engine::default();
        engine.push(processor);
        let device = match options.output {
            Output::Default => Some(None),
            Output::Device(i) => Some(Some(i)),
            Output::Preview => None,
        };
        if let Some(device) = device {
            match start_live(engine, device) {
                Ok((host, status)) => {
                    // Wait for `prepare` so the sample rate is known before the first render.
                    for _ in 0..200 {
                        if synth.shared.sample_rate() > 0.0 {
                            break;
                        }
                        std::thread::sleep(Duration::from_millis(5));
                    }
                    synth.status = status;
                    synth.host = Host::Live(host);
                    return Ok(synth);
                }
                Err(e) => {
                    synth.status = format!("No audio output ({e}); running silently");
                    // The failed host consumed the engine (and its queues): start over.
                    let (mut s2, processor) = Self::parts(&options);
                    s2.status = std::mem::take(&mut synth.status);
                    synth = s2;
                    engine = Engine::default();
                    engine.push(processor);
                }
            }
        } else {
            synth.status = "Audio disabled (preview)".into();
        }
        synth.start_preview(engine);
        Ok(synth)
    }

    /// A player with no device, driven by the returned [`OfflineEngine`].
    pub fn offline(
        options: SynthOptions,
        sample_rate: u32,
    ) -> Result<(Self, OfflineEngine), Error> {
        validate(&options)?;
        let (mut synth, processor) = Self::parts(&options);
        let mut engine = Engine::default();
        engine.push(processor);
        engine
            .prepare(ProcessSpec {
                sample_rate: sample_rate as f64,
                max_block_frames: BLOCK,
                channels: 2,
            })
            .map_err(|e| Error::Type(format!("engine: {e:?}")))?;
        synth.host = Host::Offline;
        synth.status = format!("Offline · {sample_rate} Hz");
        Ok((
            synth,
            OfflineEngine {
                engine,
                block: BLOCK,
            },
        ))
    }

    fn parts(o: &SynthOptions) -> (Self, Processor) {
        let (tx, rx) = rtrb::RingBuffer::new(1024);
        let (gtx, grx) = rtrb::RingBuffer::new(4096);
        let shared = Arc::new(EngineShared::default());
        let processor = Processor::new(
            shared.clone(),
            rx,
            gtx,
            ProcessorOptions {
                volume: o.volume,
                max_voices: o.max_voices,
                choke_enabled: o.choke_enabled,
                choke_fade: o.choke_fade,
                effects: o.effects,
            },
        );
        let synth = Self {
            kit: Voice::ALL
                .iter()
                .map(|v| crate::params::preset(*v))
                .collect(),
            cache: HashMap::new(),
            cache_order: VecDeque::new(),
            commands: tx,
            garbage: grx,
            shared,
            effects: o.effects,
            volume: o.volume,
            choke_enabled: o.choke_enabled,
            choke_fade: o.choke_fade,
            max_voices: o.max_voices,
            next_id: 1,
            host: Host::Offline,
            status: String::new(),
        };
        (synth, processor)
    }

    fn start_preview(&mut self, mut engine: Engine) {
        let sr = 48_000.0;
        if engine
            .prepare(ProcessSpec {
                sample_rate: sr,
                max_block_frames: BLOCK,
                channels: 2,
            })
            .is_err()
        {
            return;
        }
        let stop = Arc::new(AtomicBool::new(false));
        let s2 = stop.clone();
        let thread = std::thread::Builder::new()
            .name("drum-synth-preview".into())
            .spawn(move || {
                let mut buf = vec![0.0f32; BLOCK * 2];
                let block = Duration::from_secs_f64(BLOCK as f64 / sr);
                let mut next = Instant::now();
                while !s2.load(Ordering::Relaxed) {
                    let _ = engine.process(&mut buf, &[]);
                    next += block;
                    let now = Instant::now();
                    if next > now {
                        std::thread::sleep(next - now);
                    } else {
                        next = now;
                    }
                }
            })
            .ok();
        self.host = Host::Preview(Preview { stop, thread });
    }

    /// Device name and rate, or why there's no sound.
    pub fn status(&self) -> &str {
        &self.status
    }
    /// Playing through a real output device.
    pub fn is_live(&self) -> bool {
        matches!(self.host, Host::Live(_))
    }
    /// The engine's sample rate (48 kHz before it starts).
    pub fn sample_rate(&self) -> f64 {
        let sr = self.shared.sample_rate();
        if sr > 0.0 {
            sr
        } else {
            48_000.0
        }
    }
    /// The audio clock in seconds (`context.currentTime`).
    pub fn current_time(&self) -> f64 {
        self.shared.frame.load(Ordering::Acquire) as f64 / self.sample_rate()
    }
    /// Hits counted against the polyphony limit.
    pub fn active_voices(&self) -> usize {
        self.shared.active.load(Ordering::Relaxed)
    }
    /// Highest output sample since the last call.
    pub fn take_peak(&self) -> f32 {
        self.shared.take_peak()
    }
    pub fn max_voices(&self) -> usize {
        self.max_voices
    }

    fn send(&mut self, c: Command) -> Result<(), Error> {
        self.collect();
        self.commands
            .push(c)
            .map_err(|_| Error::Type("the audio command queue is full".into()))
    }

    /// Free buffers and convolvers the audio thread has finished with.
    pub fn collect(&mut self) {
        while let Ok(g) = self.garbage.pop() {
            drop(g);
        }
    }

    /// Smoothly change the master volume (0–1).
    pub fn set_volume(&mut self, value: f64) -> Result<(), Error> {
        check(value, 0.0, 1.0, "volume")?;
        self.volume = value;
        self.send(Command::SetVolume(value))
    }
    pub fn volume(&self) -> f64 {
        self.volume
    }

    /// A copy of the shared effect settings.
    pub fn effects(&self) -> EffectSettings {
        self.effects
    }

    /// Replace the shared effect settings. Disabling clears the tails. Changing the
    /// reverb length rebuilds its impulse here, before anything audible changes.
    pub fn set_effects(&mut self, settings: EffectSettings) -> Result<(), Error> {
        settings.validate()?;
        let rebuild = settings.reverb_decay != self.effects.reverb_decay;
        let reverb = if rebuild {
            let max_block = self.shared.max_block.load(Ordering::Acquire).max(BLOCK);
            build_reverb(self.sample_rate(), max_block, settings.reverb_decay)
        } else {
            None
        };
        self.send(Command::SetEffects(settings))?;
        if let Some(r) = reverb {
            let sr = self.sample_rate();
            self.send(Command::SetReverb(sr, r))?;
        }
        self.effects = settings;
        Ok(())
    }

    /// Clear both wet tails without changing the settings or dry voices.
    pub fn clear_effects(&mut self) -> Result<(), Error> {
        self.send(Command::ClearEffects)
    }

    /// `setChoke({ chokeEnabled, chokeFade })`.
    pub fn set_choke(&mut self, enabled: Option<bool>, fade: Option<f64>) -> Result<(), Error> {
        let fade = check(fade.unwrap_or(self.choke_fade), 0.001, 0.1, "chokeFade")?;
        let enabled = enabled.unwrap_or(self.choke_enabled);
        self.choke_enabled = enabled;
        self.choke_fade = fade;
        self.send(Command::SetChoke { enabled, fade })
    }
    pub fn choke(&self) -> (bool, f64) {
        (self.choke_enabled, self.choke_fade)
    }

    /// Merge changes into a voice's configured parameters.
    pub fn configure(&mut self, voice: Voice, patch: &Patch) -> Result<(), Error> {
        let p = merge_params(&self.kit[voice.index()], patch)?;
        p.validate()?;
        self.kit[voice.index()] = p;
        Ok(())
    }
    /// Replace a voice's parameters wholesale.
    pub fn set_params(&mut self, voice: Voice, params: Params) -> Result<(), Error> {
        params.validate()?;
        self.kit[voice.index()] = params;
        Ok(())
    }
    /// A copy of the voice's current parameters.
    pub fn params(&self, voice: Voice) -> Params {
        self.kit[voice.index()].clone()
    }

    /// Schedule a hit; overrides in `t.params` affect only this hit.
    pub fn trigger(&mut self, voice: Voice, t: Trigger) -> Result<Hit, Error> {
        let p = merge_params(
            &self.kit[voice.index()],
            t.params.as_ref().unwrap_or(&Patch::default()),
        )?;
        self.trigger_params(
            voice,
            &p,
            t.when,
            t.velocity.unwrap_or(1.0),
            t.pan.unwrap_or(0.0),
        )
    }

    /// Schedule a hit with complete parameters (as the sound lab does with its edited kit).
    pub fn trigger_params(
        &mut self,
        voice: Voice,
        p: &Params,
        when: Option<f64>,
        velocity: f64,
        pan: f64,
    ) -> Result<Hit, Error> {
        p.validate()?;
        let now = self.current_time();
        let when = match when {
            Some(w) => check(w, 0.0, f64::MAX, "when")?.max(now),
            None => now,
        };
        let velocity = check(velocity, 0.0, 1.0, "velocity")?;
        let pan = check(pan, -1.0, 1.0, "pan")?;
        let effective = velocity_params(p, velocity);
        let dry = effective.dry();
        let key = format!(
            "{}{}",
            voice.key(),
            serde_json::to_string(&dry).unwrap_or_default()
        );
        let buffer = match self.cache.get(&key) {
            Some(b) => b.clone(),
            None => {
                let sr = self.sample_rate().round() as u32;
                let audio = render_params(
                    voice,
                    &dry,
                    RenderOptions {
                        sample_rate: sr,
                        velocity: 1.0,
                    },
                )?;
                let b: Arc<[f32]> = audio.samples.into();
                if self.cache.len() >= CACHE_SIZE {
                    if let Some(old) = self.cache_order.pop_front() {
                        self.cache.remove(&old);
                    }
                }
                self.cache.insert(key.clone(), b.clone());
                self.cache_order.push_back(key);
                b
            }
        };
        let id = self.next_id;
        self.next_id += 1;
        let sr = self.sample_rate();
        let frame = (when * sr).round() as u64;
        self.send(Command::Trigger(TriggerCommand {
            id,
            voice,
            modal: p.body_model == BodyModel::Modal,
            buffer,
            when: Some(frame),
            velocity: velocity as f32,
            pan: pan as f32,
            delay_send: effective.delay_send as f32,
            reverb_send: effective.reverb_send as f32,
        }))?;
        Ok(Hit { id, voice, when })
    }

    /// Cancel a future hit, or fade a playing one over 5 ms. Idempotent.
    pub fn stop(&mut self, hit: &Hit) -> Result<(), Error> {
        self.send(Command::Stop(hit.id))
    }

    /// Stop all active and scheduled hits and clear the effect tails.
    pub fn stop_all(&mut self) -> Result<(), Error> {
        self.send(Command::StopAll)
    }

    /// Number of cached renders.
    pub fn cached(&self) -> usize {
        self.cache.len()
    }
}
