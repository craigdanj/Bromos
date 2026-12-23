//! [`DrumSynth`]: the playback engine — the native counterpart of the JS `DrumSynth` class.
//!
//! Hits are rendered on the calling thread (cached, up to 64 parameter combinations)
//! and handed to the audio thread's [`Processor`] through a lock-free queue, with an
//! absolute start time on the audio clock. Audio runs in an Ichos [`Session`]; if no
//! output device can be opened the session runs in real time without one ("preview"),
//! and [`DrumSynth::offline`] drives the engine by hand for rendering and tests.

use crate::effects::{build_reverb, EffectSettings};
use crate::engine::{Command, EngineShared, Garbage, Processor, ProcessorOptions, TriggerCommand};
use crate::params::{check, merge_params, velocity_params, BodyModel, Error, Params, Patch, Voice};
use crate::render::{render_params, RenderOptions};
use ichos::standalone::{Session, SessionState};
use ichos::{EventOutput, OwnedBuffer, Plugin, ProcessConfig, ProcessContext};
use std::collections::{HashMap, VecDeque};
use std::sync::atomic::Ordering;
use std::sync::Arc;

/// Frames per block of an [`OfflineEngine`].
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
    /// No device: run the engine in real time and discard the audio.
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

enum Host {
    /// A device, or preview. Dropping the session stops the audio.
    Session(Box<Session<Processor>>),
    Offline,
}

/// Drives an offline [`DrumSynth`] engine: pull audio a block at a time.
pub struct OfflineEngine {
    processor: Processor,
    buffer: OwnedBuffer,
    events: EventOutput,
    sample_rate: f64,
}

impl OfflineEngine {
    /// Render `frames` frames of interleaved stereo.
    pub fn render(&mut self, frames: usize) -> Vec<f32> {
        let mut out = vec![0.0f32; frames * 2];
        for chunk in out.chunks_mut(BLOCK * 2) {
            let Self {
                processor,
                buffer,
                events,
                sample_rate,
            } = self;
            buffer.with_buffer(chunk.len() / 2, |b| {
                let mut context = ProcessContext::new(&[], events, *sample_rate);
                // As a host does: the guard reports allocations in debug builds.
                let _audio_thread = ichos::audio_thread::enter();
                processor.process(b, &mut context);
                for (n, frame) in chunk.chunks_exact_mut(2).enumerate() {
                    frame[0] = b.channel(0)[n];
                    frame[1] = b.channel(1)[n];
                }
            });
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
    /// Output device names, the system default first.
    pub fn output_devices() -> Vec<String> {
        Session::<Processor>::output_devices()
    }

    /// Start a player on `options.output`. If the device can't be opened it falls back
    /// to preview mode; [`status`](Self::status) says which.
    pub fn new(options: SynthOptions) -> Result<Self, Error> {
        validate(&options)?;
        let (mut synth, processor) = Self::parts(&options);
        let mut session = Session::new(processor);
        let started = match options.output {
            Output::Default => session.start(None).map_err(|e| e.to_string()),
            Output::Device(i) => match Self::output_devices().get(i) {
                Some(name) => session.start(Some(name)).map_err(|e| e.to_string()),
                None => Err(format!("no output device {i}")),
            },
            Output::Preview => Err(String::new()),
        };
        // `start` prepares the engine, so the sample rate is known before the first render.
        synth.status = match (started, session.state()) {
            (
                Ok(()),
                SessionState::Live {
                    device,
                    sample_rate,
                },
            ) => format!("{device} · {sample_rate} Hz"),
            (Err(e), _) if !e.is_empty() => format!("No audio output ({e}); running silently"),
            _ => "Audio disabled (preview)".into(),
        };
        if !matches!(session.state(), SessionState::Live { .. }) {
            session.start_preview();
        }
        synth.host = Host::Session(Box::new(session));
        Ok(synth)
    }

    /// A player with no device, driven by the returned [`OfflineEngine`].
    pub fn offline(
        options: SynthOptions,
        sample_rate: u32,
    ) -> Result<(Self, OfflineEngine), Error> {
        validate(&options)?;
        let (mut synth, mut processor) = Self::parts(&options);
        let config = ProcessConfig {
            sample_rate: sample_rate as f64,
            max_block_frames: BLOCK,
            input_channels: 0,
            output_channels: 2,
            realtime: false,
        };
        if !processor.prepare(&config) {
            return Err(Error::Type(format!(
                "engine: can't run at {sample_rate} Hz"
            )));
        }
        synth.status = format!("Offline · {sample_rate} Hz");
        Ok((
            synth,
            OfflineEngine {
                processor,
                buffer: OwnedBuffer::new(2, BLOCK),
                events: EventOutput::with_capacity(0),
                sample_rate: config.sample_rate,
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

    /// Device name and rate, or why there's no sound.
    pub fn status(&self) -> &str {
        &self.status
    }
    /// Playing through a real output device.
    pub fn is_live(&self) -> bool {
        matches!(&self.host, Host::Session(s) if matches!(s.state(), SessionState::Live { .. }))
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
            build_reverb(self.sample_rate(), settings.reverb_decay)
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
