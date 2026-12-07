//! Sound-lab state shared by the window (either skin) and the sequencer thread: the player, the
//! per-kit voice edits, the pattern and the lookahead scheduler (the demo's
//! `schedule()`: every 25 ms, queue hits up to 100 ms ahead on the audio clock).

pub mod groups;

use crate::kits::{self, Kit};
use crate::{DrumSynth, EffectSettings, Params, Voice};
use std::collections::{HashMap, VecDeque};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread::JoinHandle;
use std::time::Duration;

pub const STEPS: usize = 16;
pub const LEVELS: [f64; 4] = [0.0, 0.35, 0.65, 1.0];

pub struct Core {
    pub synth: DrumSynth,
    /// Active kit id.
    pub kit_id: String,
    /// Voice edits, kept separately for each kit.
    edits: HashMap<String, Vec<Params>>,
    /// `[voice][step]` intensities.
    pub pattern: Vec<Vec<f64>>,
    pub use_intensity: bool,
    pub bpm: f64,
    pub running: bool,
    step: usize,
    next_time: f64,
    /// `(time, step)` waiting to be shown by the playhead.
    queue: VecDeque<(f64, usize)>,
    pub current_step: Option<usize>,
    /// Steps that started since the window last looked (to flash pads).
    pub fired: Vec<usize>,
    pub message: String,
}

impl Core {
    pub fn new(synth: DrumSynth, kit_id: &str) -> Self {
        let kit = kits::kit(kit_id)
            .or_else(|| kits::kit("west-african"))
            .expect("kit");
        let mut core = Self {
            synth,
            kit_id: kit.id.clone(),
            edits: HashMap::new(),
            pattern: kits::kit_groove(kit),
            use_intensity: false,
            bpm: 112.0,
            running: false,
            step: 0,
            next_time: 0.0,
            queue: VecDeque::new(),
            current_step: None,
            fired: vec![],
            message: "Press Play groove to listen, or tap a pad to shape its sound.".into(),
        };
        core.edits_mut();
        core
    }

    pub fn kit(&self) -> &'static Kit {
        kits::kit(&self.kit_id).expect("active kit")
    }

    fn edits_mut(&mut self) -> &mut Vec<Params> {
        let kit = self.kit();
        self.edits
            .entry(self.kit_id.clone())
            .or_insert_with(|| kit.voices.clone())
    }

    /// The edited parameters of `voice` in the active kit.
    pub fn params(&self, voice: Voice) -> &Params {
        self.edits
            .get(&self.kit_id)
            .map(|e| &e[voice.index()])
            .unwrap_or(self.kit().params(voice))
    }
    pub fn params_mut(&mut self, voice: Voice) -> &mut Params {
        &mut self.edits_mut()[voice.index()]
    }
    /// Every voice of the active kit, edited.
    pub fn kit_params_mut(&mut self) -> &mut Vec<Params> {
        self.edits_mut()
    }

    /// Hit a voice now.
    pub fn hit(&mut self, voice: Voice, velocity: f64) {
        let p = self.params(voice).clone();
        if let Err(e) = self.synth.trigger_params(voice, &p, None, velocity, 0.0) {
            self.message = e.to_string();
        }
    }

    /// Switch kits; edits made to the previous kit are kept.
    pub fn change_kit(&mut self, id: &str) {
        let resume = self.running;
        self.stop();
        if let Some(k) = kits::kit(id) {
            self.kit_id = k.id.clone();
            self.edits_mut();
            self.message = format!("{} kit loaded", k.name);
        }
        if resume {
            self.start();
        }
    }

    /// A world groove: select its kit, load the pattern, set its tempo and intensities.
    pub fn load_kit_groove(&mut self, id: &str) {
        let resume = self.running;
        self.stop();
        self.change_kit(id);
        let kit = self.kit();
        self.pattern = kits::kit_groove(kit);
        self.bpm = kit.groove_bpm.unwrap_or(self.bpm);
        self.use_intensity = true;
        self.message = format!(
            "{} groove loaded at {} BPM with expressive intensities.{}",
            kit.name,
            self.bpm,
            if resume { "" } else { " Press Play groove." }
        );
        if resume {
            self.start();
        }
    }

    pub fn start(&mut self) {
        self.running = true;
        self.step = 0;
        self.next_time = self.synth.current_time() + 0.06;
        self.schedule();
    }

    pub fn stop(&mut self) {
        self.running = false;
        self.queue.clear();
        self.current_step = None;
        let _ = self.synth.stop_all();
    }

    pub fn toggle(&mut self) {
        if self.running {
            self.stop();
        } else {
            self.start();
        }
    }

    /// Queue every hit due within the next 100 ms.
    pub fn schedule(&mut self) {
        if !self.running {
            return;
        }
        let now = self.synth.current_time();
        // If scheduling stalled, restart from now instead of emitting a burst of old hits.
        if self.next_time < now {
            self.next_time = now + 0.02;
        }
        while self.next_time < now + 0.1 {
            for voice in Voice::ALL {
                let v = self.pattern[voice.index()][self.step];
                if v > 0.0 {
                    let p = self.params(voice).clone();
                    let velocity = if self.use_intensity { v } else { 1.0 };
                    if let Err(e) =
                        self.synth
                            .trigger_params(voice, &p, Some(self.next_time), velocity, 0.0)
                    {
                        self.message = e.to_string();
                    }
                }
            }
            self.queue.push_back((self.next_time, self.step));
            self.step = (self.step + 1) % STEPS;
            self.next_time += 60.0 / self.bpm / 4.0;
        }
    }

    /// A click on a pattern step: with intensity on, cycle off → soft → normal → accent →
    /// off; otherwise toggle between off and 100 %.
    pub fn click_step(&mut self, voice: usize, step: usize) {
        let stored = self.pattern[voice][step];
        self.pattern[voice][step] = if self.use_intensity {
            let i = LEVELS
                .iter()
                .position(|l| (*l - stored).abs() < 1e-9)
                .unwrap_or(0);
            LEVELS[(i + 1) % LEVELS.len()]
        } else if stored > 0.0 {
            0.0
        } else {
            1.0
        };
    }

    /// Set a step's strength, snapped to the nearest intensity (0 turns it off).
    pub fn set_strength(&mut self, voice: usize, step: usize, v: f64) {
        self.pattern[voice][step] = if v <= 0.0 {
            0.0
        } else {
            *LEVELS[1..]
                .iter()
                .min_by(|a, b| (**a - v).abs().total_cmp(&(**b - v).abs()))
                .unwrap()
        };
    }

    /// Advance the playhead to the step now sounding.
    pub fn animate(&mut self) {
        if !self.running {
            return;
        }
        let now = self.synth.current_time();
        while let Some(&(t, step)) = self.queue.front() {
            if t > now {
                break;
            }
            self.queue.pop_front();
            self.current_step = Some(step);
            self.fired.push(step);
        }
    }

    /// "Try space": an eighth-note delay at the current tempo and sends on this kit.
    pub fn try_space(&mut self) {
        let settings = EffectSettings {
            delay_time: 60.0 / self.bpm / 2.0,
            ..EffectSettings::default()
        };
        if let Err(e) = self.synth.set_effects(settings) {
            self.message = e.to_string();
            return;
        }
        let sends = [
            (0.0, 0.0),
            (0.12, 0.28),
            (0.18, 0.35),
            (0.0, 0.07),
            (0.05, 0.18),
            (0.28, 0.22),
            (0.35, 0.12),
            (0.24, 0.2),
        ];
        for (p, (d, r)) in self.kit_params_mut().iter_mut().zip(sends) {
            p.delay_send = d;
            p.reverb_send = r;
        }
        self.message = "Space sends applied to this kit. Press Play groove or tap a pad.".into();
    }

    /// "Dry kit": every send in this kit to 0 %, and clear the tails.
    pub fn dry_kit(&mut self) {
        for p in self.kit_params_mut() {
            p.delay_send = 0.0;
            p.reverb_send = 0.0;
        }
        let _ = self.synth.clear_effects();
        self.message = "All sends in this kit set to 0%.".into();
    }
}

/// The core behind a mutex, plus the 25 ms scheduler thread.
pub struct Shared {
    core: Arc<Mutex<Core>>,
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl Shared {
    pub fn new(core: Core) -> Self {
        let core = Arc::new(Mutex::new(core));
        let stop = Arc::new(AtomicBool::new(false));
        let (c, s) = (core.clone(), stop.clone());
        let thread = std::thread::Builder::new()
            .name("drum-synth-sequencer".into())
            .spawn(move || {
                while !s.load(Ordering::Relaxed) {
                    if let Ok(mut core) = c.lock() {
                        core.schedule();
                        core.synth.collect();
                    }
                    std::thread::sleep(Duration::from_millis(25));
                }
            })
            .ok();
        Self { core, stop, thread }
    }

    /// A handle to lock without borrowing the owner.
    pub fn handle(&self) -> Arc<Mutex<Core>> {
        self.core.clone()
    }

    pub fn lock(&self) -> MutexGuard<'_, Core> {
        self.core.lock().unwrap_or_else(|e| e.into_inner())
    }
}

impl Drop for Shared {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
        self.lock().stop();
    }
}
