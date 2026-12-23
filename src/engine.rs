//! The audio-thread half of [`DrumSynth`](crate::DrumSynth): an Ichos
//! [`Plugin`] that plays pre-rendered hits.
//!
//! It mirrors the Web Audio graph of the JS class per hit:
//! `buffer → gain (velocity, choke ramp, 5 ms stop fade) → equal-power stereo panner →
//! master`, with per-hit delay/reverb sends tapped after the panner into the shared
//! [`SendBus`]. Hits are scheduled on the sample clock. Nothing here allocates or
//! frees memory: buffers and retired convolvers go back to the control thread.

use crate::effects::{build_reverb, stereo, EffectSettings, Glide, SendBus, StereoReverb};
use crate::params::Voice;
use ichos::params::NoParams;
use ichos::prelude::*;
use std::sync::atomic::{AtomicU32, AtomicU64, AtomicUsize, Ordering};

/// Control → audio messages.
pub enum Command {
    Trigger(TriggerCommand),
    Stop(u64),
    StopAll,
    SetVolume(f64),
    SetEffects(EffectSettings),
    /// A new impulse, built for the given sample rate.
    SetReverb(f64, Box<StereoReverb>),
    ClearEffects,
    SetChoke {
        enabled: bool,
        fade: f64,
    },
}

pub struct TriggerCommand {
    pub id: u64,
    pub voice: Voice,
    pub modal: bool,
    pub buffer: Arc<[f32]>,
    /// Absolute start frame; `None` plays immediately.
    pub when: Option<u64>,
    pub velocity: f32,
    pub pan: f32,
    pub delay_send: f32,
    pub reverb_send: f32,
}

/// Audio → control: things to free off the audio thread.
pub enum Garbage {
    Buffer(Arc<[f32]>),
    Reverb(Box<StereoReverb>),
}

/// State the audio thread publishes.
#[derive(Default)]
pub struct EngineShared {
    /// Frames processed since start: the clock `when` is measured against.
    pub frame: AtomicU64,
    /// Sample rate as `f64` bits (0 before `prepare`).
    pub sample_rate: AtomicU64,
    /// Hits counted against the polyphony limit (scheduled or playing).
    pub active: AtomicUsize,
    /// Output peak since the UI last read it, as `f32` bits.
    pub peak: AtomicU32,
}

impl EngineShared {
    pub fn sample_rate(&self) -> f64 {
        f64::from_bits(self.sample_rate.load(Ordering::Acquire))
    }
    pub fn take_peak(&self) -> f32 {
        f32::from_bits(self.peak.swap(0, Ordering::Relaxed))
    }
}

const STOP_RAMP: f64 = 0.005;
const STOP_END: f64 = 0.006;

struct Playback {
    id: u64,
    voice: Voice,
    modal: bool,
    buffer: Arc<[f32]>,
    start: u64,
    /// `when + buffer.duration`.
    end: u64,
    velocity: f64,
    gain_l: f32,
    gain_r: f32,
    delay_send: f32,
    reverb_send: f32,
    /// Effects generation the sends are connected to (`None`: dry only).
    sends: Option<u64>,
    choke_at: f64,
    choke_end: f64,
    /// `(gain at stop, stop frame)` once stopped; still fading out.
    stopping: Option<(f64, f64)>,
}

impl Playback {
    /// Gain-node value at absolute frame `n`.
    #[inline]
    fn gain(&self, n: f64, sr: f64) -> f64 {
        if let Some((g, at)) = self.stopping {
            return g * (1.0 - (n - at) / (STOP_RAMP * sr)).max(0.0);
        }
        self.gain_before_stop(n)
    }
    fn gain_before_stop(&self, n: f64) -> f64 {
        if n < self.choke_at {
            self.velocity
        } else {
            self.velocity
                * ((self.choke_end - n) / (self.choke_end - self.choke_at).max(1e-6)).max(0.0)
        }
    }
    /// The frame where the source stops.
    fn stop_frame(&self, sr: f64) -> f64 {
        let mut end = self.end as f64;
        if self.choke_at.is_finite() {
            end = end.min(self.choke_end);
        }
        if let Some((_, at)) = self.stopping {
            end = end.min(at + STOP_END * sr);
        }
        end
    }
}

pub struct Processor {
    params: Arc<NoParams>,
    shared: Arc<EngineShared>,
    commands: rtrb::Consumer<Command>,
    garbage: rtrb::Producer<Garbage>,
    effects_settings: EffectSettings,
    sr: f64,
    playbacks: Vec<Playback>,
    bus: Option<SendBus>,
    /// Effects exist (JS `_effects !== null`).
    effects_live: bool,
    generation: u64,
    volume: Glide,
    choke_enabled: bool,
    choke_fade: f64,
    max_voices: usize,
    frame: u64,
    // Left and right, one block each.
    dry: [Vec<f32>; 2],
    delay_in: [Vec<f32>; 2],
    reverb_in: [Vec<f32>; 2],
}

pub struct ProcessorOptions {
    pub volume: f64,
    pub max_voices: usize,
    pub choke_enabled: bool,
    pub choke_fade: f64,
    pub effects: EffectSettings,
}

impl Processor {
    pub fn new(
        shared: Arc<EngineShared>,
        commands: rtrb::Consumer<Command>,
        garbage: rtrb::Producer<Garbage>,
        o: ProcessorOptions,
    ) -> Self {
        Self {
            params: Arc::new(NoParams),
            shared,
            commands,
            garbage,
            effects_settings: o.effects,
            sr: 48_000.0,
            playbacks: Vec::with_capacity(256),
            bus: None,
            effects_live: false,
            generation: 0,
            volume: Glide::new(o.volume, 0.01, 48_000.0),
            choke_enabled: o.choke_enabled,
            choke_fade: o.choke_fade,
            max_voices: o.max_voices,
            frame: 0,
            dry: stereo(0),
            delay_in: stereo(0),
            reverb_in: stereo(0),
        }
    }

    fn trash(&mut self, g: Garbage) {
        // A full queue means the control thread stopped collecting; dropping here is the
        // lesser evil.
        let _ = self.garbage.push(g);
    }

    fn active_count(&self) -> usize {
        self.playbacks
            .iter()
            .filter(|p| p.stopping.is_none())
            .count()
    }

    /// `_refreshChokes`: an open hat closes at the first non-modal closed hat that starts
    /// during it (from now on). A closure that has begun is irreversible.
    fn refresh_chokes(&mut self, now: u64) {
        let now_f = now as f64;
        let fade = self.choke_fade * self.sr;
        for i in 0..self.playbacks.len() {
            let r = &self.playbacks[i];
            if r.voice != Voice::OpenHat || r.modal || r.stopping.is_some() || r.choke_at <= now_f {
                continue;
            }
            let (r_start, r_end) = (r.start, r.end);
            let mut at = f64::INFINITY;
            if self.choke_enabled {
                for c in &self.playbacks {
                    if c.voice == Voice::ClosedHat
                        && !c.modal
                        && c.stopping.is_none()
                        && c.start >= now
                        && c.start >= r_start
                        && c.start < r_end
                    {
                        at = at.min(c.start as f64);
                    }
                }
            }
            let end = (r_end as f64).min(at + fade);
            let r = &mut self.playbacks[i];
            r.choke_at = at;
            r.choke_end = end;
        }
    }

    fn stop_index(&mut self, i: usize, now: u64) {
        let now_f = now as f64;
        let p = &mut self.playbacks[i];
        if p.stopping.is_some() {
            return;
        }
        if p.start > now {
            // A future hit is simply cancelled.
            let p = self.playbacks.remove(i);
            self.trash(Garbage::Buffer(p.buffer));
        } else {
            let current = if now_f < p.choke_at {
                p.velocity
            } else {
                p.velocity * ((p.choke_end - now_f) / (p.choke_end - p.choke_at).max(1e-6)).max(0.0)
            };
            p.stopping = Some((current, now_f));
        }
    }

    fn clear_effects(&mut self) {
        if let Some(bus) = &mut self.bus {
            bus.clear();
        }
        self.effects_live = false;
        // Detach sends from the discarded bus, including already scheduled hits.
        self.generation += 1;
    }

    fn handle(&mut self, cmd: Command, now: u64) {
        match cmd {
            Command::Trigger(t) => {
                let wants_sends = t.delay_send > 0.0 || t.reverb_send > 0.0;
                if self.effects_settings.enabled && wants_sends && !self.effects_live {
                    self.effects_live = true;
                    if let Some(bus) = &mut self.bus {
                        bus.clear();
                        bus.snap(&self.effects_settings);
                    }
                }
                while self.active_count() >= self.max_voices {
                    if let Some(i) = self.playbacks.iter().position(|p| p.stopping.is_none()) {
                        self.stop_index(i, now);
                    } else {
                        break;
                    }
                }
                if self.playbacks.len() == self.playbacks.capacity() {
                    // Never reallocate on the audio thread.
                    self.trash(Garbage::Buffer(t.buffer));
                    return;
                }
                let start = t.when.map_or(now, |w| w.max(now));
                let len = t.buffer.len() as u64;
                // Equal-power StereoPannerNode for a mono input.
                let x = (t.pan as f64 + 1.0) / 2.0;
                let (gl, gr) = (
                    (x * std::f64::consts::FRAC_PI_2).cos(),
                    (x * std::f64::consts::FRAC_PI_2).sin(),
                );
                self.playbacks.push(Playback {
                    id: t.id,
                    voice: t.voice,
                    modal: t.modal,
                    buffer: t.buffer,
                    start,
                    end: start + len,
                    velocity: t.velocity as f64,
                    gain_l: gl as f32,
                    gain_r: gr as f32,
                    delay_send: t.delay_send,
                    reverb_send: t.reverb_send,
                    sends: if self.effects_live && wants_sends {
                        Some(self.generation)
                    } else {
                        None
                    },
                    choke_at: f64::INFINITY,
                    choke_end: f64::INFINITY,
                    stopping: None,
                });
                self.refresh_chokes(now);
            }
            Command::Stop(id) => {
                if let Some(i) = self.playbacks.iter().position(|p| p.id == id) {
                    self.stop_index(i, now);
                    self.refresh_chokes(now);
                }
            }
            Command::StopAll => {
                let mut i = 0;
                while i < self.playbacks.len() {
                    let before = self.playbacks.len();
                    self.stop_index(i, now);
                    if self.playbacks.len() == before {
                        i += 1;
                    }
                }
                self.clear_effects();
            }
            Command::SetVolume(v) => self.volume.target = v,
            Command::SetEffects(s) => {
                self.effects_settings = s;
                if !s.enabled {
                    self.clear_effects();
                } else if let Some(bus) = &mut self.bus {
                    if self.effects_live {
                        bus.update(&s);
                    } else {
                        bus.snap(&s);
                    }
                }
            }
            Command::SetReverb(rate, conv) => {
                if (rate - self.sr).abs() > 0.5 {
                    self.trash(Garbage::Reverb(conv));
                } else if let Some(bus) = &mut self.bus {
                    if let Some(old) = bus.replace_reverb(conv) {
                        self.trash(Garbage::Reverb(old));
                    }
                } else {
                    self.trash(Garbage::Reverb(conv));
                }
            }
            Command::ClearEffects => self.clear_effects(),
            Command::SetChoke { enabled, fade } => {
                self.choke_enabled = enabled;
                self.choke_fade = fade;
                self.refresh_chokes(now);
            }
        }
    }
}

impl Default for Processor {
    /// A player nothing is connected to: it stays silent. [`DrumSynth`](crate::DrumSynth)
    /// makes connected ones with [`Processor::new`].
    fn default() -> Self {
        let options = crate::SynthOptions::default();
        Self::new(
            Arc::default(),
            rtrb::RingBuffer::new(1).1,
            rtrb::RingBuffer::new(1).0,
            ProcessorOptions {
                volume: options.volume,
                max_voices: options.max_voices,
                choke_enabled: options.choke_enabled,
                choke_fade: options.choke_fade,
                effects: options.effects,
            },
        )
    }
}

impl Plugin for Processor {
    const INFO: PluginInfo = PluginInfo {
        name: "Bromos",
        vendor: "Bromos",
        id: "dev.bromos.drums",
        version: env!("CARGO_PKG_VERSION"),
        wants_midi: false,
        ..PluginInfo::instrument()
    };
    type Params = NoParams;

    fn params(&self) -> Arc<NoParams> {
        self.params.clone()
    }

    fn prepare(&mut self, config: &ProcessConfig) -> bool {
        if config.output_channels != 2 {
            return false;
        }
        self.sr = config.sample_rate;
        let block = config.max_block_frames.max(1);
        self.dry = stereo(block);
        self.delay_in = stereo(block);
        self.reverb_in = stereo(block);
        let reverb = build_reverb(self.sr, self.effects_settings.reverb_decay);
        self.bus = Some(SendBus::new(self.sr, block, &self.effects_settings, reverb));
        self.volume = Glide::new(self.volume.target, 0.01, self.sr);
        self.shared
            .sample_rate
            .store(self.sr.to_bits(), Ordering::Release);
        true
    }

    fn reset(&mut self) {
        if let Some(bus) = &mut self.bus {
            bus.clear();
        }
    }

    fn tail(&self) -> Tail {
        Tail::Infinite
    }

    fn process(
        &mut self,
        buffer: &mut Buffer<'_, '_>,
        _context: &mut ProcessContext<'_>,
    ) -> ProcessStatus {
        let frames = buffer.frames();
        let now = self.frame;
        while let Ok(cmd) = self.commands.pop() {
            self.handle(cmd, now);
        }
        if let Some(bus) = &mut self.bus {
            if let Some(old) = bus.retire() {
                let _ = self.garbage.push(Garbage::Reverb(old));
            }
        }
        if self.dry[0].len() < frames {
            return ProcessStatus::Error("process called before prepare");
        }
        let sr = self.sr;
        let Self {
            dry,
            delay_in,
            reverb_in,
            ..
        } = self;
        for block in [&mut *dry, &mut *delay_in, &mut *reverb_in] {
            block.iter_mut().for_each(|c| c[..frames].fill(0.0));
        }
        let block_end = now + frames as u64;
        let mut finished = false;
        for p in &self.playbacks {
            let stop = p.stop_frame(sr);
            if p.start >= block_end {
                continue;
            }
            let sends = p.sends == Some(self.generation) && self.effects_live;
            let from = p.start.max(now);
            for n in from..block_end {
                let nf = n as f64;
                if nf >= stop {
                    break;
                }
                let idx = (n - p.start) as usize;
                let Some(&s) = p.buffer.get(idx) else { break };
                let v = s * p.gain(nf, sr) as f32;
                let k = (n - now) as usize;
                for (c, x) in [v * p.gain_l, v * p.gain_r].into_iter().enumerate() {
                    dry[c][k] += x;
                    if sends {
                        delay_in[c][k] += x * p.delay_send;
                        reverb_in[c][k] += x * p.reverb_send;
                    }
                }
            }
            if stop <= block_end as f64 {
                finished = true;
            }
        }
        if self.effects_live {
            if let Some(bus) = &mut self.bus {
                bus.process(delay_in, reverb_in, dry, frames);
            }
        }
        if finished {
            let mut i = 0;
            while i < self.playbacks.len() {
                if self.playbacks[i].stop_frame(sr) <= block_end as f64 {
                    let p = self.playbacks.remove(i);
                    let _ = self.garbage.push(Garbage::Buffer(p.buffer));
                } else {
                    i += 1;
                }
            }
            self.refresh_chokes(block_end);
        }
        // Master gain. Ichos copies left and right to the device.
        let mut peak = 0.0f32;
        for n in 0..frames {
            let g = self.volume.next() as f32;
            for (c, dry) in self.dry.iter().enumerate() {
                let x = (dry[n] * g).clamp(-1.0, 1.0);
                peak = peak.max(x.abs());
                buffer.channel_mut(c)[n] = x;
            }
        }
        self.frame = block_end;
        self.shared.frame.store(block_end, Ordering::Release);
        self.shared
            .active
            .store(self.active_count(), Ordering::Relaxed);
        let prev = f32::from_bits(self.shared.peak.load(Ordering::Relaxed));
        if peak > prev {
            self.shared.peak.store(peak.to_bits(), Ordering::Relaxed);
        }
        ProcessStatus::Normal
    }
}
