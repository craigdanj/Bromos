//! The Drum Synth sound lab: the JS demo as a native crug window.
//!
//! Left: kit, pads, step sequencer and the shared effects. Right: the selected voice —
//! hit strength, its waveform, audition / export, and every parameter group that acts
//! on it.

mod core;
mod voice;

use self::core::{Core, Shared, LEVELS, STEPS};
use crate::effects::EFFECT_PARAMS;
use crate::kits;
use crate::render::{render_params, RenderOptions};
use crate::synth::{Output, SynthOptions};
use crate::{wav, DrumSynth, Params, Voice};
use crug::prelude::*;
use egui::{Color32, RichText, Ui, Vec2};
use std::time::Instant;

pub const WIDTH: f32 = 1480.0;
pub const HEIGHT: f32 = 940.0;
const LIME: Color32 = Color32::from_rgb(212, 246, 122);
const SHORTCUTS: [egui::Key; 8] = [
    egui::Key::A,
    egui::Key::S,
    egui::Key::D,
    egui::Key::F,
    egui::Key::G,
    egui::Key::H,
    egui::Key::J,
    egui::Key::K,
];

pub struct Options {
    pub kit: Option<String>,
    pub voice: Option<String>,
    pub device: Option<usize>,
    pub no_audio: bool,
    pub play: bool,
    /// Save a PPM screenshot after a few frames and quit.
    pub screenshot: Option<String>,
}

pub fn install_theme(ctx: &egui::Context) {
    let mut palette = Palette::slate();
    palette.accent = LIME;
    let theme = Theme::skeuomorphic().with_palette(palette);
    theme.apply_to_egui(ctx);
    crug::set_theme(ctx, theme);
}

struct App {
    shared: Shared,
    selected: Voice,
    /// Hit strength 1–100 %.
    strength: f32,
    master: f32,
    choke_fade_ms: f32,
    /// Cached waveform: the parameters and strength it was drawn for.
    wave: Vec<f32>,
    wave_key: Option<(Params, Voice, u32)>,
    flash: [Option<Instant>; 8],
    frame: u64,
    screenshot: Option<String>,
}

pub fn run(o: Options) -> Result<(), Box<dyn std::error::Error>> {
    let output = if o.no_audio {
        Output::Preview
    } else {
        o.device.map(Output::Device).unwrap_or_default()
    };
    let synth = DrumSynth::new(SynthOptions {
        output,
        ..Default::default()
    })?;
    let mut core = Core::new(synth, o.kit.as_deref().unwrap_or("west-african"));
    let status = core.synth.status().to_string();
    core.message = format!("{status}. {}", core.message);
    if o.play {
        core.start();
    }
    let selected = o
        .voice
        .as_deref()
        .and_then(|v| Voice::from_key(v).ok())
        .unwrap_or(Voice::Kick);
    let app = App {
        shared: Shared::new(core),
        selected,
        strength: 100.0,
        master: 0.7,
        choke_fade_ms: 5.0,
        wave: vec![],
        wave_key: None,
        flash: [None; 8],
        frame: 0,
        screenshot: o.screenshot,
    };
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([WIDTH, HEIGHT])
            .with_min_inner_size([1240.0, 760.0])
            .with_title("Drum Synth"),
        ..Default::default()
    };
    eframe::run_native(
        "Drum Synth",
        options,
        Box::new(|cc| {
            install_theme(&cc.egui_ctx);
            Ok(Box::new(app))
        }),
    )?;
    Ok(())
}

fn button(ui: &mut Ui, text: &str) -> bool {
    ui.add(PillButton::new(text)).clicked()
}

impl App {
    fn hit(&mut self, core: &mut Core, voice: Voice) {
        self.selected = voice;
        core.hit(voice, self.strength as f64 / 100.0);
        self.flash[voice.index()] = Some(Instant::now());
    }

    fn header(&mut self, ui: &mut Ui, core: &mut Core) {
        let pal = crug::theme(ui.ctx()).palette;
        ui.horizontal(|ui| {
            ui.label(RichText::new("DRUM SYNTH").size(22.0).strong().color(LIME));
            ui.label(RichText::new("NATIVE").size(11.0).color(pal.text_dim));
            ui.add_space(10.0);
            ui.label(
                RichText::new("SYNTHESIZED. NOT SAMPLED.")
                    .size(11.0)
                    .color(pal.text_dim),
            );
            ui.add_space(24.0);
            ui.label(RichText::new(&core.message).size(12.0).color(pal.text));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let r = ui.add(
                    Knob::new(&mut self.master, 0.0..=1.0)
                        .diameter(34.0)
                        .accent(LIME)
                        .default_value(0.7)
                        .formatter(|v| format!("{:.0}%", v * 100.0)),
                );
                if r.changed() {
                    let _ = core.synth.set_volume(self.master as f64);
                }
                crug::caption(ui, "MASTER");
                let peak = core.synth.take_peak();
                ui.add(Led::new(peak.min(1.0)).color(if peak >= 0.99 {
                    Accent::RED
                } else {
                    LIME
                }));
            });
        });
    }

    fn kit_panel(&mut self, ui: &mut Ui, core: &mut Core) {
        let demo: Vec<&kits::Kit> = kits::demo_kits().collect();
        let names: Vec<&str> = demo.iter().map(|k| k.name.as_str()).collect();
        let mut idx = demo.iter().position(|k| k.id == core.kit_id).unwrap_or(0);
        Module::new("KIT").id_salt("kit").show(ui, |ui| {
            ui.set_width(ui.available_width());
            let w = ui.available_width();
            if ui
                .add(
                    Selector::new(&mut idx, &names)
                        .caption("KIT")
                        .size(Vec2::new(w, 60.0))
                        .wrap(true)
                        .tint(LIME),
                )
                .changed()
            {
                core.change_kit(&demo[idx].id);
            }
            ui.add_space(4.0);
            egui::ComboBox::from_id_salt("kit-list")
                .selected_text(&demo[idx].name)
                .width(w - 8.0)
                .show_ui(ui, |ui| {
                    for (i, k) in demo.iter().enumerate() {
                        if ui.selectable_label(i == idx, &k.name).clicked() {
                            core.change_kit(&k.id);
                        }
                    }
                });
            voice::note(ui, &core.kit().description);
            // Choke only applies when both hats use the classic model.
            let classic_hats = [Voice::ClosedHat, Voice::OpenHat]
                .iter()
                .all(|v| core.params(*v).body_model == crate::BodyModel::Classic);
            if classic_hats {
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    let (mut enabled, _) = core.synth.choke();
                    if ui.add(Switch::new(&mut enabled).accent(LIME)).changed() {
                        let _ = core.synth.set_choke(Some(enabled), None);
                    }
                    crug::caption(ui, "HI-HAT CHOKING");
                });
                ui.horizontal(|ui| {
                    let r = ui.add(
                        Knob::new(&mut self.choke_fade_ms, 1.0..=100.0)
                            .diameter(30.0)
                            .accent(LIME)
                            .step(1.0)
                            .default_value(5.0)
                            .formatter(|v| format!("{v:.0} ms")),
                    );
                    if r.changed() {
                        let _ = core
                            .synth
                            .set_choke(None, Some(self.choke_fade_ms as f64 / 1000.0));
                    }
                    crug::caption(ui, &format!("FADE {:.0} MS", self.choke_fade_ms));
                });
            }
        });
    }

    fn pads(&mut self, ui: &mut Ui, core: &mut Core) {
        let kit = core.kit();
        // DrumPads numbers pads from the bottom-left; show 01–04 on the top row like the demo.
        let slot = |pad: usize| (pad + 4) % 8;
        let labels: Vec<String> = (0..8)
            .map(|pad| {
                let v = Voice::ALL[slot(pad)];
                let name = kit.label(v);
                // Two lines for long instrument names.
                let name = match name.rfind(' ') {
                    Some(i) if name.len() > 13 => format!("{}\n{}", &name[..i], &name[i + 1..]),
                    _ => name.to_string(),
                };
                format!(
                    "0{}  {}\n{}",
                    v.index() + 1,
                    ["A", "S", "D", "F", "G", "H", "J", "K"][v.index()],
                    name
                )
            })
            .collect();
        let label_refs: Vec<&str> = labels.iter().map(String::as_str).collect();
        let lit: Vec<f32> = (0..8)
            .map(|pad| {
                let v = slot(pad);
                let f = self.flash[v]
                    .map_or(0.0, |t| (1.0 - t.elapsed().as_secs_f32() / 0.18).max(0.0));
                if v == self.selected.index() {
                    f.max(0.22)
                } else {
                    f
                }
            })
            .collect();
        Module::new("PADS").id_salt("pads").show(ui, |ui| {
            ui.set_width(ui.available_width());
            let size = ((ui.available_width() - 30.0) / 4.0).min(96.0);
            let hits = DrumPads::new(4, 2)
                .labels(&label_refs)
                .lit(&lit)
                .pad_size(size)
                .colors(&[LIME])
                .show(ui);
            for (pad, _) in hits {
                self.hit(core, Voice::ALL[slot(pad)]);
            }
        });
    }

    fn sequencer(&mut self, ui: &mut Ui, core: &mut Core) {
        let kit = core.kit();
        let names: Vec<&str> = Voice::ALL.iter().map(|v| kit.label(*v)).collect();
        Module::new("SEQUENCER").id_salt("seq").show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                let mut playing = core.running;
                if ui.add(IconButton::toggle(&mut playing, Icon::Play).diameter(34.0).accent(Accent::GREEN).tooltip("Play groove (Space)")).changed() {
                    core.toggle();
                }
                crug::caption(ui, if core.running { "STOP GROOVE" } else { "PLAY GROOVE" });
                ui.add_space(8.0);
                let mut bpm = core.bpm as f32;
                if ui.add(NumberBox::new(&mut bpm, 40.0..=240.0).label("BPM").decimals(0).width(64.0)).changed() {
                    core.bpm = bpm.round().clamp(40.0, 240.0) as f64;
                }
                ui.add_space(8.0);
                ui.add(Switch::new(&mut core.use_intensity).accent(LIME));
                crug::caption(ui, "USE INTENSITY");
                ui.add_space(8.0);
                if button(ui, "Clear") {
                    core.pattern = vec![vec![0.0; STEPS]; 8];
                }
                if button(ui, "Starter beat") {
                    core.pattern = kits::starter_groove();
                }
                if button(ui, "All 8 groove") {
                    let resume = core.running;
                    core.stop();
                    core.pattern = kits::kit_groove(core.kit());
                    if resume {
                        core.start();
                    }
                    core.message = "All 8 groove loaded — every instrument plays.".into();
                }
            });
            ui.add_space(6.0);
            // What the grid shows: with intensity off every step plays at 100 %.
            let mut rows: Vec<Vec<f32>> = core
                .pattern
                .iter()
                .map(|r| r.iter().map(|&v| if v > 0.0 { if core.use_intensity { v as f32 } else { 1.0 } } else { 0.0 }).collect())
                .collect();
            let before = rows.clone();
            let cell = ((ui.available_width() - 150.0) / 16.0 - 6.0).clamp(18.0, 30.0);
            let mut grid = StepSequencer::new(&mut rows).labels(&names).cell_size(Vec2::new(cell, 22.0)).colors(&[LIME; 8]);
            if let Some(s) = core.current_step {
                grid = grid.playhead(s);
            }
            let r = ui.add(grid);
            for (v, (row, old)) in rows.iter().zip(&before).enumerate() {
                for (s, (&new, &was)) in row.iter().zip(old).enumerate() {
                    if new == was {
                        continue;
                    }
                    let stored = core.pattern[v][s];
                    core.pattern[v][s] = if r.clicked() {
                        if core.use_intensity {
                            // off → soft · → normal •• → accent ! → off
                            let i = LEVELS.iter().position(|l| (*l - stored).abs() < 1e-9).unwrap_or(0);
                            LEVELS[(i + 1) % LEVELS.len()]
                        } else if stored > 0.0 {
                            0.0
                        } else {
                            1.0
                        }
                    } else if new <= 0.0 {
                        0.0
                    } else if !core.use_intensity {
                        if was > 0.0 { stored } else { 1.0 }
                    } else if was > 0.0 {
                        // Scrolling: snap to the nearest intensity.
                        *LEVELS[1..].iter().min_by(|a, b| ((**a - new as f64).abs()).total_cmp(&(**b - new as f64).abs())).unwrap()
                    } else {
                        0.65
                    };
                }
            }
            voice::note(
                ui,
                if core.use_intensity {
                    "Click a step to cycle: off → soft · (35%) → normal •• (65%) → accent ! (100%) → off. Scroll a step to change its strength."
                } else {
                    "Click a step to toggle off / 100% intensity. Turn on Use intensity for soft, normal, and accented hits."
                },
            );
            ui.add_space(4.0);
            ui.horizontal_wrapped(|ui| {
                for (id, label) in [
                    ("west-african", "West African groove"),
                    ("middle-eastern", "Middle Eastern groove"),
                    ("latin", "Latin groove"),
                    ("indian", "Indian I groove"),
                    ("indian-2", "Indian II groove"),
                ] {
                    if button(ui, label) {
                        core.load_kit_groove(id);
                    }
                }
            });
        });
    }

    fn effects(&mut self, ui: &mut Ui, core: &mut Core) {
        let mut fx = core.synth.effects();
        let toggled = std::cell::Cell::new(false);
        let was_enabled = fx.enabled;
        Module::new("DELAY & REVERB")
            .id_salt("fx")
            .header(|ui| {
                let mut on = was_enabled;
                if ui.add(IconButton::toggle(&mut on, Icon::Power).diameter(24.0).accent(LIME).tooltip("Effects on / bypass")).changed() {
                    toggled.set(true);
                }
            })
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                let enabled = was_enabled != toggled.get();
                let labels = [
                    "Delay time (space between repeats)",
                    "Feedback (number of repeats)",
                    "Delay tone (repeat brightness)",
                    "Delay return (echo level)",
                    "Reverb length (tail duration)",
                    "Pre-delay (gap before the room)",
                    "Reverb tone (tail brightness)",
                    "Reverb return (room level)",
                ];
                let mut changed = false;
                let mut decay_released = false;
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = egui::vec2(12.0, 8.0);
                    for ((key, min, max, step), label) in EFFECT_PARAMS.into_iter().zip(labels) {
                        let mut v = fx.get(key).unwrap_or(min) as f32;
                        let k = key.to_string();
                        let (caption, _) = label.split_once(" (").unwrap_or((label, ""));
                        let mut knob = Knob::new(&mut v, min as f32..=max as f32)
                            .diameter(38.0)
                            .accent(LIME)
                            .step(step as f32)
                            .label(caption.to_uppercase())
                            .default_value(crate::EffectSettings::default().get(key).unwrap_or(min) as f32)
                            .formatter(move |x| effect_format(&k, x as f64));
                        if key.ends_with("Tone") {
                            knob = knob.logarithmic();
                        }
                        let r = voice::labelled(ui, knob, &effect_format(key, fx.get(key).unwrap_or(min)), LIME).on_hover_text(label);
                        if r.changed() {
                            fx.set(key, (min + ((v as f64 - min) / step).round() * step).clamp(min, max));
                            changed = true;
                        }
                        // The reverb impulse is rebuilt when the knob is released, like the demo's `change`.
                        if key == "reverbDecay" && (r.drag_stopped() || (r.changed() && !r.dragged())) {
                            decay_released = true;
                        }
                    }
                });
                voice::note(ui, "Choose a pad, then raise its Delay send or Reverb send. These settings shape the shared effects for every kit. Send 0% is dry; return levels control the wet sound. Changes to sends affect new hits.");
                ui.horizontal(|ui| {
                    if button(ui, "Try space") {
                        core.try_space();
                        fx = core.synth.effects();
                    }
                    if button(ui, "Dry kit") {
                        core.dry_kit();
                    }
                    if button(ui, "Clear tails") {
                        let _ = core.synth.clear_effects();
                        core.message = "Effect tails cleared. New hits can feed the effects again.".into();
                    }
                });
                let pending_id = ui.scope_id().with("pending-decay");
                if changed || decay_released || enabled != fx.enabled {
                    let pending = ui.ctx().data_mut(|d| d.get_temp::<f64>(pending_id));
                    let mut next = fx;
                    next.enabled = enabled;
                    // Hold the reverb length back until release so the impulse isn't rebuilt mid-drag.
                    if !decay_released && next.reverb_decay != core.synth.effects().reverb_decay {
                        ui.ctx().data_mut(|d| d.insert_temp(pending_id, next.reverb_decay));
                        next.reverb_decay = core.synth.effects().reverb_decay;
                    } else if decay_released {
                        next.reverb_decay = pending.unwrap_or(next.reverb_decay);
                        ui.ctx().data_mut(|d| d.remove::<f64>(pending_id));
                    }
                    if enabled != core.synth.effects().enabled {
                        core.message = if enabled {
                            "Effects enabled — raise a voice send or use Try space.".into()
                        } else {
                            "Effects bypassed; tails cleared.".into()
                        };
                    }
                    if let Err(e) = core.synth.set_effects(next) {
                        core.message = e.to_string();
                    }
                }
            });
    }

    fn voice_panel(&mut self, ui: &mut Ui, core: &mut Core) {
        let voice = self.selected;
        let kit = core.kit();
        let name = kit.label(voice).to_string();
        let original = kit.params(voice).clone();
        let reset = std::cell::Cell::new(false);
        let title = if name == voice.name() {
            name.to_uppercase()
        } else {
            format!(
                "{}  ·  {}",
                name.to_uppercase(),
                voice.name().to_uppercase()
            )
        };
        Module::new(title)
            .id_salt("voice")
            .header(|ui| {
                if ui.add(PillButton::new("Reset voice")).clicked() {
                    reset.set(true);
                }
            })
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    ui.vertical(|ui| {
                        ui.add(
                            Knob::new(&mut self.strength, 1.0..=100.0)
                                .diameter(54.0)
                                .accent(LIME)
                                .step(1.0)
                                .default_value(100.0)
                                .label("HIT STRENGTH")
                                .formatter(|v| format!("{v:.0}%")),
                        );
                    });
                    let key = (core.params(voice).dry(), voice, self.strength as u32);
                    if self.wave_key.as_ref() != Some(&key) {
                        self.wave = render_params(
                            voice,
                            &key.0,
                            RenderOptions {
                                sample_rate: 44_100,
                                velocity: self.strength as f64 / 100.0,
                            },
                        )
                        .map(|r| r.samples)
                        .unwrap_or_default();
                        self.wave_key = Some(key);
                    }
                    let secs = self.wave.len() as f32 / 44_100.0;
                    let w = ui.available_width() - 160.0;
                    ui.add(
                        WaveformView::new(&self.wave)
                            .size(Vec2::new(w, 110.0))
                            .duration(secs)
                            .accent(LIME),
                    );
                    ui.vertical(|ui| {
                        if ui
                            .add(
                                PillButton::new("Play sound")
                                    .size(Vec2::new(140.0, 30.0))
                                    .accent(LIME),
                            )
                            .clicked()
                        {
                            self.hit(core, voice);
                        }
                        if ui
                            .add(PillButton::new("Export dry WAV").size(Vec2::new(140.0, 30.0)))
                            .clicked()
                        {
                            self.export_wav(core);
                        }
                        if ui
                            .add(PillButton::new("Save preset").size(Vec2::new(140.0, 30.0)))
                            .clicked()
                        {
                            self.save_preset(core);
                        }
                    });
                });
            });
        if reset.get() {
            *core.params_mut(voice) = original.clone();
        }
        ui.add_space(8.0);
        egui::ScrollArea::vertical()
            .id_salt("voice-groups")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                let kit_id = core.kit_id.clone();
                let mut p = core.params(voice).clone();
                let ch = voice::editor(ui, voice, &mut p, &original, &kit_id, LIME);
                if ch.sound || ch.send || p != *core.params(voice) {
                    *core.params_mut(voice) = p;
                }
            });
    }

    fn export_wav(&mut self, core: &mut Core) {
        let voice = self.selected;
        let v = self.strength as f64 / 100.0;
        let name = format!(
            "drum-synth-{}-{}-v{}.wav",
            core.kit_id,
            voice.key(),
            self.strength.round()
        );
        let result = render_params(
            voice,
            core.params(voice),
            RenderOptions {
                sample_rate: 44_100,
                velocity: v,
            },
        )
        .and_then(|a| wav::encode_wav(&a));
        match result {
            Ok(bytes) => {
                if let Some(path) = rfd::FileDialog::new()
                    .set_file_name(&name)
                    .add_filter("WAV audio", &["wav"])
                    .save_file()
                {
                    core.message = match std::fs::write(&path, bytes) {
                        Ok(()) => "Dry WAV exported — playback effects are not included.".into(),
                        Err(e) => format!("Couldn't save: {e}"),
                    };
                }
            }
            Err(e) => core.message = e.to_string(),
        }
    }

    fn save_preset(&mut self, core: &mut Core) {
        let voice = self.selected;
        let doc = serde_json::json!({
            "kit": core.kit_id,
            "name": core.kit().label(voice),
            "voice": voice.key(),
            "params": core.params(voice),
            "effects": core.synth.effects(),
        });
        let name = format!("{}-{}-preset.json", core.kit_id, voice.key());
        if let Some(path) = rfd::FileDialog::new()
            .set_file_name(&name)
            .add_filter("Preset", &["json"])
            .save_file()
        {
            let text = serde_json::to_string_pretty(&doc).unwrap_or_default();
            core.message = match std::fs::write(&path, text) {
                Ok(()) => format!("Preset saved to {}", path.display()),
                Err(e) => format!("Couldn't save: {e}"),
            };
        }
    }

    fn keys(&mut self, ctx: &egui::Context, core: &mut Core) {
        if ctx.egui_wants_keyboard_input() {
            return;
        }
        let (pressed, space) = ctx.input(|i| {
            let mods = i.modifiers.ctrl || i.modifiers.command || i.modifiers.alt;
            let pressed: Vec<usize> = if mods {
                vec![]
            } else {
                SHORTCUTS
                    .iter()
                    .enumerate()
                    .filter(|(_, k)| i.events.iter().any(|e| matches!(e, egui::Event::Key { key, pressed: true, repeat: false, .. } if key == *k)))
                    .map(|(n, _)| n)
                    .collect()
            };
            let space = !mods && i.events.iter().any(|e| matches!(e, egui::Event::Key { key: egui::Key::Space, pressed: true, repeat: false, .. }));
            (pressed, space)
        });
        for n in pressed {
            self.hit(core, Voice::ALL[n]);
        }
        if space {
            core.toggle();
        }
    }
}

fn effect_format(key: &str, v: f64) -> String {
    match key {
        "delayTime" | "reverbPreDelay" => format!("{} ms", (v * 1000.0).round()),
        "reverbDecay" => format!("{v:.1} s"),
        k if k.ends_with("Tone") => format!("{} Hz", v.round()),
        _ => format!("{}%", (v * 100.0).round()),
    }
}

impl eframe::App for App {
    fn ui(&mut self, root: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = root.ctx().clone();
        let handle = self.shared.handle();
        {
            let mut core = handle.lock().unwrap_or_else(|e| e.into_inner());
            core.animate();
            for step in std::mem::take(&mut core.fired) {
                for v in Voice::ALL {
                    if core.pattern[v.index()][step] > 0.0 {
                        self.flash[v.index()] = Some(Instant::now());
                    }
                }
            }
            self.keys(&ctx, &mut core);
            let pal = crug::theme(&ctx).palette;
            egui::Frame::new()
                .fill(pal.background)
                .inner_margin(12.0)
                .show(root, |ui| {
                    Chassis::new().id_salt("body").show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        self.header(ui, &mut core);
                        ui.add_space(8.0);
                        let left_w = (ui.available_width() * 0.47).clamp(560.0, 700.0);
                        ui.horizontal_top(|ui| {
                            ui.allocate_ui_with_layout(
                                Vec2::new(left_w, ui.available_height()),
                                egui::Layout::top_down(egui::Align::Min),
                                |ui| {
                                    egui::ScrollArea::vertical()
                                        .id_salt("left")
                                        .auto_shrink([false, false])
                                        .show(ui, |ui| {
                                            ui.horizontal_top(|ui| {
                                                let pads_w =
                                                    (ui.available_width() * 0.62).min(446.0);
                                                ui.allocate_ui_with_layout(
                                                    Vec2::new(pads_w, 0.0),
                                                    egui::Layout::top_down(egui::Align::Min),
                                                    |ui| {
                                                        self.pads(ui, &mut core);
                                                    },
                                                );
                                                ui.add_space(4.0);
                                                ui.vertical(|ui| self.kit_panel(ui, &mut core));
                                            });
                                            ui.add_space(8.0);
                                            self.sequencer(ui, &mut core);
                                            ui.add_space(8.0);
                                            self.effects(ui, &mut core);
                                        });
                                },
                            );
                            ui.add_space(10.0);
                            let size = ui.available_size();
                            ui.allocate_ui_with_layout(
                                size,
                                egui::Layout::top_down(egui::Align::Min),
                                |ui| {
                                    ui.set_max_width(size.x);
                                    self.voice_panel(ui, &mut core);
                                },
                            );
                        });
                    });
                });
        }
        self.frame += 1;
        ctx.request_repaint_after(std::time::Duration::from_millis(16));
        if let Some(path) = &self.screenshot {
            if self.frame == 40 {
                let path = path.clone();
                ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(
                    egui::ScreenshotCallback::new(move |img| {
                        let [w, h] = img.resolution();
                        let mut out = format!("P6\n{w} {h}\n255\n").into_bytes();
                        for px in img.pixels() {
                            out.extend_from_slice(&[px.r(), px.g(), px.b()]);
                        }
                        let _ = std::fs::write(&path, out);
                        std::process::exit(0);
                    }),
                ));
            }
        }
    }
}
