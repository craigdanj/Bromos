//! Bromos sound lab — the shrug skin.
//!
//! The same engine, kits and sequencer as the crug sound lab (`bromos::lab`), drawn
//! with the shrug (`egui_audio`) widgets and its full colour language:
//!
//! * every voice owns a colour, used by its pad, its row in the pattern grid, its step
//!   editor, its waveform and its knobs' title strip;
//! * parameter groups are coloured by role, as in the shrug gallery: amber for tone and
//!   body values, violet for modulation (FM, bends, velocity), blue for noise and
//!   filters, teal for resonances and sends, coral for impact and drive;
//! * teal marks what is active (playhead, selection), coral what is loud or stops.
//!
//! ```text
//! bromos-shrug [--kit ID] [--voice KEY] [--device N] [--no-audio] [--play] [--size 1520x960]
//! ```

use bromos::effects::EFFECT_PARAMS;
use bromos::lab::groups::{
    self, effect_format, shows, split, visible, Group, EFFECT_LABELS, GROUPS, GUIRO_NOTE, RES1_NOTE,
};
use bromos::lab::{Core, Shared, LEVELS, STEPS};
use bromos::params::spec;
use bromos::synth::{Output, SynthOptions};
use bromos::{
    kits, render_params, wav, BodyModel, BodyWaveform, DrumSynth, EffectSettings, Params,
    RenderOptions, TransientType, Voice,
};
use egui::{
    pos2, vec2, Align, Align2, Color32, FontId, Layout, Rect, RichText, Sense, Stroke, StrokeKind,
    Ui,
};
use egui_audio::paint::{alpha, glow_rect, mix, white};
use egui_audio::*;
use std::time::Instant;

/// One colour per voice slot, cycling through shrug's five accents.
const VOICE_ACCENTS: [Accent; 8] = [
    Accent::Coral,
    Accent::Amber,
    Accent::Violet,
    Accent::Teal,
    Accent::Blue,
    Accent::Coral,
    Accent::Amber,
    Accent::Violet,
];
const KEYS: [&str; 8] = ["A", "S", "D", "F", "G", "H", "J", "K"];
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
/// World grooves and the colour of their buttons.
const GROOVES: [(&str, &str, Accent); 5] = [
    ("west-african", "West African", Accent::Amber),
    ("middle-eastern", "Middle Eastern", Accent::Violet),
    ("latin", "Latin", Accent::Coral),
    ("indian", "Indian I", Accent::Teal),
    ("indian-2", "Indian II", Accent::Blue),
];

/// The colour of a parameter group, by what its controls do.
fn group_accent(title: &str) -> Accent {
    match title {
        "Effect sends" => Accent::Teal,
        "Sound model" | "Hand percussion" | "Pitch bend" | "FM synthesis" | "Velocity response"
        | "Clap structure" => Accent::Violet,
        "Tone & pitch" | "Body oscillator" | "Body" => Accent::Amber,
        "Noise" | "Noise filter" | "Metallic source" => Accent::Blue,
        "Transient" | "Output" => Accent::Coral,
        t if t.starts_with("Body resonance") => Accent::Teal,
        _ => Accent::Amber,
    }
}

fn accent_color(ui: &Ui, a: Accent) -> Color32 {
    Skin::of(ui).accent(a).solid
}

struct Options {
    kit: Option<String>,
    voice: Option<String>,
    device: Option<usize>,
    no_audio: bool,
    play: bool,
    screenshot: Option<String>,
    size: [f32; 2],
}

struct App {
    shared: Shared,
    selected: Voice,
    strength: f32,
    master: f32,
    choke_fade_ms: f32,
    level: f32,
    pads: Vec<Pad>,
    peaks: Vec<f32>,
    wave_key: Option<(Params, Voice, u32)>,
    wave: WaveState,
    /// When the selected voice was last auditioned, and for how long it sounds.
    audition: Option<Instant>,
    /// Length of the displayed sound in seconds.
    wave_secs: f32,
    pending_decay: Option<f64>,
    frame: u64,
    screenshot: Option<String>,
}

fn arg(args: &[String], key: &str) -> Option<String> {
    args.iter()
        .position(|a| a == key)
        .and_then(|i| args.get(i + 1).cloned())
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let o = Options {
        kit: arg(&args, "--kit"),
        voice: arg(&args, "--voice"),
        device: arg(&args, "--device").and_then(|d| d.parse().ok()),
        no_audio: args.iter().any(|a| a == "--no-audio"),
        play: args.iter().any(|a| a == "--play"),
        screenshot: arg(&args, "--screenshot"),
        size: arg(&args, "--size")
            .and_then(|s| {
                s.split_once('x')
                    .and_then(|(w, h)| Some([w.parse().ok()?, h.parse().ok()?]))
            })
            .unwrap_or([1520.0, 960.0]),
    };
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
    core.message = format!("{}. {}", core.synth.status(), core.message);
    if o.play {
        core.start();
    }
    let app = App {
        shared: Shared::new(core),
        selected: o
            .voice
            .as_deref()
            .and_then(|v| Voice::from_key(v).ok())
            .unwrap_or(Voice::Kick),
        strength: 100.0,
        master: 0.7,
        choke_fade_ms: 5.0,
        level: 0.0,
        pads: (0..8).map(|_| Pad::new("")).collect(),
        peaks: vec![],
        wave_key: None,
        wave: WaveState {
            playhead: 1.0,
            loop_start: 0.0,
            loop_end: 1.0,
            loop_on: false,
        },
        audition: None,
        wave_secs: 0.3,
        pending_decay: None,
        frame: 0,
        screenshot: o.screenshot,
    };
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size(o.size)
            .with_min_inner_size([1280.0, 780.0])
            .with_icon(std::sync::Arc::new(egui::IconData { rgba: bromos::icon::rgba(256), width: 256, height: 256 }))
            .with_title("Bromos"),
        ..Default::default()
    };
    eframe::run_native(
        "Bromos (shrug)",
        options,
        Box::new(|cc| {
            install_fonts(&cc.egui_ctx);
            Skin::skeuomorphic().install_with_visuals(&cc.egui_ctx);
            Ok(Box::new(app))
        }),
    )?;
    Ok(())
}

/// A small wrapped help note.
fn note(ui: &mut Ui, text: &str) {
    let sk = Skin::of(ui);
    ui.add(egui::Label::new(RichText::new(text).size(10.5).color(sk.text_dim)).wrap());
}

/// The wordmark's font family (Michroma, SIL OFL 1.1 — see `assets/Michroma-OFL.txt`).
const LOGO_FONT: &str = "bromos-logo";

/// Register the wordmark font alongside egui's defaults.
fn install_fonts(ctx: &egui::Context) {
    let mut fonts = egui::FontDefinitions::default();
    fonts.font_data.insert(
        LOGO_FONT.into(),
        std::sync::Arc::new(egui::FontData::from_static(include_bytes!(
            "../assets/Michroma-Regular.ttf"
        ))),
    );
    fonts.families.insert(
        egui::FontFamily::Name(LOGO_FONT.into()),
        vec![LOGO_FONT.into()],
    );
    ctx.set_fonts(fonts);
}

/// "BROMOS" in Michroma, shaded letter by letter across the violet → magenta gradient
/// that the pitch-bend knobs use, with the skin's soft glow.
fn wordmark(ui: &mut Ui) {
    let sk = Skin::of(ui);
    let violet = sk.accent(Accent::Violet);
    let font = FontId::new(24.0, egui::FontFamily::Name(LOGO_FONT.into()));
    let text = "BROMOS";
    let tracking = 3.0;
    let widths: Vec<f32> = text
        .chars()
        .map(|c| {
            ui.painter()
                .layout_no_wrap(c.to_string(), font.clone(), Color32::WHITE)
                .size()
                .x
        })
        .collect();
    let width = widths.iter().sum::<f32>() + tracking * (widths.len() - 1) as f32;
    let (rect, _) = ui.allocate_exact_size(vec2(width, 34.0), Sense::hover());
    let p = ui.painter();
    let mut x = rect.left();
    let n = widths.len() as f32 - 1.0;
    for (i, (c, w)) in text.chars().zip(&widths).enumerate() {
        // Start a little into the gradient so the first letter isn't too dark.
        let col = mix(violet.lo, violet.hi, 0.2 + 0.8 * i as f32 / n);
        sk.glow_text(
            p,
            pos2(x, rect.center().y),
            Align2::LEFT_CENTER,
            &c.to_string(),
            font.clone(),
            col,
        );
        x += w + tracking;
    }
}

/// Eight one-pad grids in two rows of four, each in its voice's colour. Returns the pad
/// pressed this frame.
fn pad_rows(ui: &mut Ui, pads: &mut [Pad]) -> Option<usize> {
    let gap = 10.0;
    let w = (ui.available_width() - gap * 3.0) / 4.0;
    let mut hit = None;
    for row in 0..2 {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = gap;
            for c in 0..4 {
                let i = row * 4 + c;
                ui.allocate_ui_with_layout(vec2(w, 66.0), Layout::top_down(Align::Min), |ui| {
                    ui.set_width(w);
                    // PadGrid keys each pad by `ui.id()` and its index in the grid, which is 0
                    // for all eight one-pad grids: give each its own id scope.
                    ui.push_id(("pad-slot", i), |ui| {
                        if PadGrid::new(&mut pads[i..i + 1], 1)
                            .pad_height(62.0)
                            .accent(VOICE_ACCENTS[i])
                            .show(ui)
                            .is_some()
                        {
                            hit = Some(i);
                        }
                    });
                });
            }
        });
    }
    hit
}

/// Knob captions shortened to fit under a knob (the full label is the tooltip).
fn short(caption: &str) -> &str {
    match caption {
        "Brightness response" => "Brightness",
        "Transient response" => "Click",
        "Metal / noise balance" => "Metal mix",
        "Metal sweep decay" => "Sweep decay",
        "Noise sweep decay" => "Sweep decay",
        "Added resonance level" => "Level",
        "Pitch ratio" => "Ratio",
        "Transient level" => "Level",
        "Transient decay" => "Decay",
        c => c,
    }
}

/// A knob bound to one parameter, with the JS range, grid and formatting. Wide ranges in
/// Hz and seconds use a logarithmic travel.
fn param_knob(
    ui: &mut Ui,
    key: &str,
    caption: &str,
    p: &mut Params,
    original: &Params,
    accent: Accent,
) -> egui::Response {
    let s = spec(key).expect("known parameter");
    let log = s.min > 0.0 && s.max / s.min >= 50.0;
    let to_t = |v: f64| {
        if log {
            (v / s.min).ln() / (s.max / s.min).ln()
        } else {
            v
        }
    };
    let from_t = |t: f64| {
        if log {
            s.min * (s.max / s.min).powf(t)
        } else {
            t
        }
    };
    let cur = p.get(key).unwrap_or(s.min);
    let mut t = to_t(cur) as f32;
    let range = if log {
        0.0..=1.0
    } else {
        s.min as f32..=s.max as f32
    };
    let mut k = Knob::new(&mut t, range)
        .size(50.0)
        .accent(accent)
        .label(short(caption))
        .readout(groups::format(key, cur))
        .default_value(to_t(original.get(key).unwrap_or(s.min)) as f32);
    if s.min < 0.0 && s.max > 0.0 {
        k = k.bipolar(true);
    }
    let r = ui
        .allocate_ui_with_layout(vec2(98.0, 112.0), Layout::top_down(Align::Center), |ui| {
            ui.add(k)
        })
        .inner;
    if r.changed() {
        p.set(key, groups::snap(from_t(t as f64), s.min, s.max, s.step));
    }
    r
}

impl App {
    fn hit(&mut self, core: &mut Core, voice: Voice) {
        self.selected = voice;
        core.hit(voice, self.strength as f64 / 100.0);
        self.pads[voice.index()].hit = 1.0;
        self.audition = Some(Instant::now());
    }

    fn header(&mut self, ui: &mut Ui, core: &mut Core) {
        Panel::module().fill_width().show(ui, |ui| {
            ui.horizontal(|ui| {
                wordmark(ui);
                ui.add_space(18.0);
                // Transport.
                let mut playing = core.running;
                if ui
                    .add(
                        TransportKey::new(&mut playing, Icon::Play)
                            .accent(Accent::Teal)
                            .name("Play groove (Space)"),
                    )
                    .changed()
                {
                    core.toggle();
                }
                if ui
                    .add(
                        TransportKey::action(Icon::Stop)
                            .accent(Accent::Coral)
                            .name("Stop"),
                    )
                    .clicked()
                {
                    core.stop();
                }
                let step = core
                    .current_step
                    .map_or("--".to_string(), |s| format!("{:02}", s + 1));
                ui.add(
                    Lcd::new(format!("{step}/16"))
                        .label("STEP")
                        .accent(Accent::Blue)
                        .size(vec2(128.0, 58.0)),
                );
                let mut bpm = core.bpm as f32;
                if ui
                    .add(
                        NumberField::new(&mut bpm, 40.0..=240.0)
                            .label("TEMPO")
                            .suffix(" BPM")
                            .decimals(0)
                            .accent(Accent::Amber)
                            .width(150.0),
                    )
                    .changed()
                {
                    core.bpm = bpm.round().clamp(40.0, 240.0) as f64;
                }
                ui.add(
                    PushButton::toggle(&mut core.use_intensity, "Intensity").accent(Accent::Violet),
                );
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let readout = format!("{:.0}%", self.master * 100.0);
                    let r = ui.add(
                        Knob::new(&mut self.master, 0.0..=1.0)
                            .size(52.0)
                            .accent(Accent::Amber)
                            .label("Master")
                            .readout(readout)
                            .default_value(0.7),
                    );
                    if r.changed() {
                        let _ = core.synth.set_volume(self.master as f64);
                    }
                    let peak = core.synth.take_peak();
                    self.level = peak.max(self.level * 0.86);
                    ui.add(Meter::new(&[self.level, self.level * 0.97]).size(vec2(22.0, 72.0)));
                    ui.add(
                        Chip::new("Voices", core.synth.active_voices().to_string())
                            .accent(Accent::Teal),
                    );
                });
            });
            ui.label(
                RichText::new(&core.message)
                    .size(11.5)
                    .color(Skin::of(ui).text_dim),
            );
        });
    }

    fn kit_panel(&mut self, ui: &mut Ui, core: &mut Core) {
        let demo: Vec<&kits::Kit> = kits::demo_kits().collect();
        let idx = demo.iter().position(|k| k.id == core.kit_id).unwrap_or(0);
        Panel::module()
            .title(format!("KIT  {}/{}", idx + 1, demo.len()))
            .fill_width()
            .show(ui, |ui| {
                ui.horizontal(
                    |ui| match PresetBar::new(&demo[idx].name).width(300.0).show(ui) {
                        PresetAction::Prev => {
                            core.change_kit(&demo[(idx + demo.len() - 1) % demo.len()].id)
                        }
                        PresetAction::Next => core.change_kit(&demo[(idx + 1) % demo.len()].id),
                        PresetAction::Save => self.save_preset(core),
                        PresetAction::Load => self.load_preset(core),
                        _ => {}
                    },
                );
                ui.horizontal(|ui| {
                    egui::ComboBox::from_id_salt("kit-list")
                        .selected_text(&demo[idx].name)
                        .width(220.0)
                        .show_ui(ui, |ui| {
                            for (i, k) in demo.iter().enumerate() {
                                if ui.selectable_label(i == idx, &k.name).clicked() {
                                    core.change_kit(&k.id);
                                }
                            }
                        });
                    let classic_hats = [Voice::ClosedHat, Voice::OpenHat]
                        .iter()
                        .all(|v| core.params(*v).body_model == BodyModel::Classic);
                    if classic_hats {
                        let (mut on, _) = core.synth.choke();
                        if ui.add(Switch::new(&mut on).accent(Accent::Teal)).changed() {
                            let _ = core.synth.set_choke(Some(on), None);
                        }
                        ui.label(
                            RichText::new("HAT CHOKE")
                                .size(10.0)
                                .color(Skin::of(ui).label),
                        );
                        let fade_text = format!("{:.0} ms", self.choke_fade_ms);
                        let r = ui.add(
                            Knob::new(&mut self.choke_fade_ms, 1.0..=100.0)
                                .size(34.0)
                                .accent(Accent::Coral)
                                .default_value(5.0)
                                .readout(fade_text),
                        );
                        if r.changed() {
                            self.choke_fade_ms = self.choke_fade_ms.round();
                            let _ = core
                                .synth
                                .set_choke(None, Some(self.choke_fade_ms as f64 / 1000.0));
                        }
                    }
                });
                note(ui, &core.kit().description);
            });
    }

    fn pads(&mut self, ui: &mut Ui, core: &mut Core) {
        let kit = core.kit();
        for (i, pad) in self.pads.iter_mut().enumerate() {
            let v = Voice::ALL[i];
            pad.name = format!("{}  {}", KEYS[i], kit.label(v));
            pad.selected = v == self.selected;
            // The LED shows the slot has steps in the pattern.
            pad.latched = core.pattern[i].iter().any(|&x| x > 0.0);
        }
        Panel::module().title("PADS").fill_width().show(ui, |ui| {
            let hit = pad_rows(ui, &mut self.pads);
            if let Some(i) = hit {
                self.hit(core, Voice::ALL[i]);
            }
        });
    }

    /// The 8 × 16 pattern: each row in its voice's colour, brightness by intensity.
    #[allow(clippy::needless_range_loop)]
    fn pattern(&mut self, ui: &mut Ui, core: &mut Core) {
        let kit = core.kit();
        Panel::module().title("PATTERN").fill_width().show(ui, |ui| {
            let sk = Skin::of(ui);
            let (label_w, gap, cell_h) = (118.0, 4.0, 21.0);
            let w = ui.available_width();
            let cell_w = ((w - label_w) / STEPS as f32 - gap).max(10.0);
            let (rect, resp) = ui.allocate_exact_size(vec2(w, 8.0 * (cell_h + gap)), Sense::click());
            let at = |pos: egui::Pos2| -> (usize, Option<usize>) {
                let v = (((pos.y - rect.top()) / (cell_h + gap)) as usize).min(7);
                let x = pos.x - rect.left() - label_w;
                let s = if x < 0.0 { None } else { Some(((x / (cell_w + gap)) as usize).min(STEPS - 1)) };
                (v, s)
            };
            if resp.clicked() {
                if let Some(pos) = resp.interact_pointer_pos() {
                    match at(pos) {
                        (v, Some(s)) => core.click_step(v, s),
                        (v, None) => self.selected = Voice::ALL[v],
                    }
                }
            }
            // Scroll over a step to step its intensity.
            if core.use_intensity && resp.hovered() {
                let dy = ui.input(|i| i.raw_scroll_delta.y);
                if dy != 0.0 {
                    if let Some(pos) = ui.input(|i| i.pointer.hover_pos()) {
                        if let (v, Some(s)) = at(pos) {
                            let i = LEVELS.iter().position(|l| (*l - core.pattern[v][s]).abs() < 1e-9).unwrap_or(0) as i32;
                            let n = (i + if dy > 0.0 { 1 } else { -1 }).clamp(0, 3) as usize;
                            core.pattern[v][s] = LEVELS[n];
                        }
                    }
                }
            }
            let p = ui.painter();
            let teal = sk.accent(Accent::Teal).solid;
            for v in 0..8 {
                let acc = sk.accent(VOICE_ACCENTS[v]);
                let y = rect.top() + v as f32 * (cell_h + gap);
                let selected = v == self.selected.index();
                let lab = Rect::from_min_size(pos2(rect.left(), y), vec2(label_w - 8.0, cell_h));
                if selected {
                    p.rect_filled(lab, 6.0, alpha(acc.solid, 0.16));
                }
                sk.led(p, pos2(lab.left() + 9.0, lab.center().y), 3.5, Some(acc.solid));
                p.text(
                    pos2(lab.left() + 20.0, lab.center().y),
                    Align2::LEFT_CENTER,
                    kit.label(Voice::ALL[v]),
                    FontId::proportional(11.0),
                    if selected { acc.solid } else { sk.label },
                );
                for s in 0..STEPS {
                    let x = rect.left() + label_w + s as f32 * (cell_w + gap);
                    let cell = Rect::from_min_size(pos2(x, y), vec2(cell_w, cell_h));
                    let stored = core.pattern[v][s] as f32;
                    let k = if stored > 0.0 { if core.use_intensity { stored } else { 1.0 } } else { 0.0 };
                    if k > 0.0 {
                        let t = 0.25 + 0.75 * k;
                        glow_rect(p, cell, 5.0, acc.solid, sk.glow * 0.35 * k);
                        sk.grad_rect(p, cell, 5.0, (mix(sk.key.0, acc.hi, t), mix(sk.key.1, acc.lo, t)));
                        p.rect_stroke(cell, 5.0, Stroke::new(1.0_f32, sk.edge), StrokeKind::Inside);
                    } else {
                        sk.raised_rect(p, cell, 5.0, false);
                        if (s / 4) % 2 == 0 {
                            p.rect_filled(cell, 5.0, white(0.035));
                        }
                    }
                    if core.current_step == Some(s) {
                        p.rect_stroke(cell.expand(1.5), 6.0, Stroke::new(1.5_f32, teal), StrokeKind::Outside);
                    }
                }
            }
            note(
                ui,
                if core.use_intensity {
                    "Click a step to cycle off → soft (35%) → normal (65%) → accent (100%). Scroll over a step to change its strength. Click a name to edit that voice."
                } else {
                    "Click a step to toggle it. Turn on Intensity for soft, normal and accented hits. Click a name to edit that voice."
                },
            );
        });
    }

    /// shrug's step sequencer for the selected voice, with its velocity lane as intensity.
    fn step_editor(&mut self, ui: &mut Ui, core: &mut Core) {
        let v = self.selected.index();
        let title = format!("STEPS — {}", core.kit().label(self.selected).to_uppercase());
        Panel::module().title(title).fill_width().show(ui, |ui| {
            let mut steps: Vec<Step> = core.pattern[v]
                .iter()
                .map(|&x| Step {
                    on: x > 0.0,
                    velocity: if x > 0.0 { x as f32 } else { 0.65 },
                })
                .collect();
            let before = steps.clone();
            let r = ui.add(
                StepSequencer::new(&mut steps)
                    .accent(VOICE_ACCENTS[v])
                    .playhead(core.current_step)
                    .key_height(30.0),
            );
            if r.changed() {
                for s in 0..STEPS {
                    if steps[s] == before[s] {
                        continue;
                    }
                    if !steps[s].on {
                        core.pattern[v][s] = 0.0;
                    } else if !before[s].on {
                        core.pattern[v][s] = if core.use_intensity { 0.65 } else { 1.0 };
                    } else {
                        core.set_strength(v, s, steps[s].velocity as f64);
                        if !core.use_intensity {
                            core.use_intensity = true;
                            core.message =
                                "Intensity turned on: each step now plays at its own strength."
                                    .into();
                        }
                    }
                }
            }
            ui.horizontal_wrapped(|ui| {
                if ui.add(PushButton::new("Clear")).clicked() {
                    core.pattern = vec![vec![0.0; STEPS]; 8];
                }
                if ui.add(PushButton::new("Starter beat")).clicked() {
                    core.pattern = kits::starter_groove();
                }
                if ui
                    .add(PushButton::new("All 8").accent(Accent::Teal))
                    .clicked()
                {
                    let resume = core.running;
                    core.stop();
                    core.pattern = kits::kit_groove(core.kit());
                    if resume {
                        core.start();
                    }
                    core.message = "All 8 groove loaded — every instrument plays.".into();
                }
                ui.add_space(8.0);
                for (id, name, accent) in GROOVES {
                    // Lit in its colour while its kit is the active one.
                    let mut lit = core.kit_id == id;
                    if ui
                        .add(PushButton::toggle(&mut lit, name).accent(accent))
                        .on_hover_text(format!("{name} groove: kit, pattern and tempo"))
                        .clicked()
                    {
                        core.load_kit_groove(id);
                    }
                }
            });
        });
    }

    fn effects(&mut self, ui: &mut Ui, core: &mut Core) {
        let mut fx = core.synth.effects();
        Panel::module()
            .title("DELAY  &  REVERB")
            .fill_width()
            .show(ui, |ui| {
                let mut enabled = fx.enabled;
                let mut changed = false;
                let mut decay_now = None;
                ui.horizontal(|ui| {
                    if ui
                        .add(
                            IconButton::new(&mut enabled, Icon::Power)
                                .accent(Accent::Teal)
                                .name("Effects on / bypass"),
                        )
                        .changed()
                    {
                        changed = true;
                        core.message = if enabled {
                            "Effects enabled — raise a voice send or use Try space.".into()
                        } else {
                            "Effects bypassed; tails cleared.".into()
                        };
                    }
                    ui.add(
                        Chip::new("Delay", effect_format("delayTime", fx.delay_time))
                            .accent(Accent::Blue),
                    );
                    ui.add(
                        Chip::new(
                            "Reverb",
                            effect_format(
                                "reverbDecay",
                                self.pending_decay.unwrap_or(fx.reverb_decay),
                            ),
                        )
                        .accent(Accent::Violet),
                    );
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if ui
                            .add(PushButton::new("Clear tails").accent(Accent::Coral))
                            .clicked()
                        {
                            let _ = core.synth.clear_effects();
                            core.message =
                                "Effect tails cleared. New hits can feed the effects again.".into();
                        }
                        if ui.add(PushButton::new("Dry kit")).clicked() {
                            core.dry_kit();
                        }
                        if ui
                            .add(PushButton::new("Try space").accent(Accent::Teal))
                            .clicked()
                        {
                            core.try_space();
                            fx = core.synth.effects();
                        }
                    });
                });
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = vec2(0.0, 4.0);
                    for ((key, min, max, step), label) in
                        EFFECT_PARAMS.into_iter().zip(EFFECT_LABELS)
                    {
                        let accent = if key.starts_with("delay") {
                            Accent::Blue
                        } else {
                            Accent::Violet
                        };
                        let cur = if key == "reverbDecay" {
                            self.pending_decay.unwrap_or(fx.reverb_decay)
                        } else {
                            fx.get(key).unwrap_or(min)
                        };
                        let mut v = cur as f32;
                        let (caption, _) = split(label);
                        let k =
                            Knob::new(&mut v, min as f32..=max as f32)
                                .size(44.0)
                                .accent(accent)
                                .label(caption)
                                .readout(effect_format(key, cur))
                                .default_value(
                                    EffectSettings::default().get(key).unwrap_or(min) as f32
                                );
                        let r = ui
                            .allocate_ui_with_layout(
                                vec2(76.0, 100.0),
                                Layout::top_down(Align::Center),
                                |ui| ui.add(k),
                            )
                            .inner
                            .on_hover_text(label);
                        if r.changed() {
                            let val = groups::snap(v as f64, min, max, step);
                            if key == "reverbDecay" {
                                // Rebuild the impulse on release, like the demo's `change` event.
                                self.pending_decay = Some(val);
                                if !r.dragged() {
                                    decay_now = Some(val);
                                }
                            } else {
                                fx.set(key, val);
                                changed = true;
                            }
                        }
                        if key == "reverbDecay" && r.drag_stopped() {
                            decay_now = self.pending_decay;
                        }
                    }
                });
                if let Some(d) = decay_now {
                    fx.reverb_decay = d;
                    self.pending_decay = None;
                    changed = true;
                }
                if changed {
                    fx.enabled = enabled;
                    if let Err(e) = core.synth.set_effects(fx) {
                        core.message = e.to_string();
                    }
                }
            });
    }

    fn voice_panel(&mut self, ui: &mut Ui, core: &mut Core) {
        let voice = self.selected;
        let accent = VOICE_ACCENTS[voice.index()];
        let kit = core.kit();
        let original = kit.params(voice).clone();
        // Refresh the waveform when the sound or the strength changes.
        let key = (core.params(voice).dry(), voice, self.strength as u32);
        if self.wave_key.as_ref() != Some(&key) {
            let samples = render_params(
                voice,
                &key.0,
                RenderOptions {
                    sample_rate: 44_100,
                    velocity: self.strength as f64 / 100.0,
                },
            )
            .map(|r| r.samples)
            .unwrap_or_default();
            let n = 240;
            let chunk = samples.len().div_ceil(n).max(1);
            let raw: Vec<f32> = samples
                .chunks(chunk)
                .map(|c| c.iter().fold(0.0f32, |m, s| m.max(s.abs())))
                .collect();
            let top = raw.iter().fold(0.05f32, |m, x| m.max(*x));
            self.peaks = raw.iter().map(|x| (x / top).sqrt()).collect();
            self.wave_secs = samples.len() as f32 / 44_100.0;
            self.wave_key = Some(key);
        }
        self.wave.playhead = match self.audition {
            Some(t) => {
                let p = t.elapsed().as_secs_f32() / self.wave_secs.max(0.05);
                if p >= 1.0 {
                    self.audition = None;
                    1.0
                } else {
                    ui.ctx().request_repaint();
                    p
                }
            }
            None => 1.0,
        };
        self.wave.loop_on = false;

        Panel::module()
            .title(voice.name().to_uppercase())
            .fill_width()
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.vertical(|ui| {
                        ui.add(
                            Lcd::new(kit.label(voice))
                                .label(format!(
                                    "{} · {}",
                                    KEYS[voice.index()],
                                    kit.name.to_uppercase()
                                ))
                                .accent(accent)
                                .size(vec2(300.0, 66.0)),
                        );
                        ui.horizontal(|ui| {
                            if ui
                                .add(PushButton::new("Play sound").accent(accent))
                                .clicked()
                            {
                                self.hit(core, voice);
                            }
                            if ui
                                .add(PushButton::new("Export WAV").accent(Accent::Blue))
                                .clicked()
                            {
                                self.export_wav(core);
                            }
                            if ui
                                .add(PushButton::new("Reset").accent(Accent::Coral))
                                .clicked()
                            {
                                *core.params_mut(voice) = original.clone();
                            }
                        });
                    });
                    let strength_text = format!("{:.0}", self.strength);
                    ui.add(
                        Knob::new(&mut self.strength, 1.0..=100.0)
                            .size(76.0)
                            .accent(accent)
                            .label("Hit strength")
                            .center_text(strength_text, "%")
                            .default_value(100.0),
                    );
                    self.strength = self.strength.round();
                    let w = ui.available_width();
                    let mut wave = self.wave;
                    ui.add(
                        Waveform::new(&self.peaks, &mut wave)
                            .size(vec2(w, 128.0))
                            .bars(8)
                            .accent(accent),
                    );
                    if self.audition.is_none() {
                        // Clicking the display auditions the sound.
                        if wave.playhead != self.wave.playhead {
                            self.hit(core, voice);
                        }
                    }
                });
            });
        ui.add_space(8.0);
        egui::ScrollArea::vertical()
            .id_salt("groups")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                let kit_id = core.kit_id.clone();
                let mut p = core.params(voice).clone();
                editor(ui, voice, &mut p, &original, &kit_id);
                if p != *core.params(voice) {
                    *core.params_mut(voice) = p;
                }
            });
    }

    fn export_wav(&mut self, core: &mut Core) {
        let voice = self.selected;
        let name = format!(
            "bromos-{}-{}-v{}.wav",
            core.kit_id,
            voice.key(),
            self.strength.round()
        );
        match render_params(
            voice,
            core.params(voice),
            RenderOptions {
                sample_rate: 44_100,
                velocity: self.strength as f64 / 100.0,
            },
        )
        .and_then(|a| wav::encode_wav(&a))
        {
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
            core.message = match std::fs::write(
                &path,
                serde_json::to_string_pretty(&doc).unwrap_or_default(),
            ) {
                Ok(()) => format!("Preset saved to {}", path.display()),
                Err(e) => format!("Couldn't save: {e}"),
            };
        }
    }

    /// Load a saved preset onto the voice it was saved from (in the current kit).
    fn load_preset(&mut self, core: &mut Core) {
        let Some(path) = rfd::FileDialog::new()
            .add_filter("Preset", &["json"])
            .pick_file()
        else {
            return;
        };
        let result = (|| -> Result<Voice, String> {
            let text = std::fs::read_to_string(&path).map_err(|e| e.to_string())?;
            let doc: serde_json::Value = serde_json::from_str(&text).map_err(|e| e.to_string())?;
            let voice = doc["voice"]
                .as_str()
                .map(Voice::from_key)
                .transpose()
                .map_err(|e| e.to_string())?
                .unwrap_or(self.selected);
            let params: Params = serde_json::from_value(doc["params"].clone())
                .map_err(|e| format!("not a Bromos preset ({e})"))?;
            params.validate().map_err(|e| e.to_string())?;
            *core.params_mut(voice) = params;
            Ok(voice)
        })();
        match result {
            Ok(v) => {
                self.selected = v;
                core.message = format!("Preset loaded onto {}.", core.kit().label(v));
            }
            Err(e) => core.message = format!("Couldn't load: {e}"),
        }
    }

    fn keys(&mut self, ctx: &egui::Context, core: &mut Core) {
        if ctx.wants_keyboard_input() {
            return;
        }
        let (pressed, space) = ctx.input(|i| {
            let mods = i.modifiers.ctrl || i.modifiers.command || i.modifiers.alt;
            let down = |k: egui::Key| !mods && i.events.iter().any(|e| matches!(e, egui::Event::Key { key, pressed: true, repeat: false, .. } if *key == k));
            (SHORTCUTS.iter().enumerate().filter(|(_, k)| down(**k)).map(|(n, _)| n).collect::<Vec<_>>(), down(egui::Key::Space))
        });
        for n in pressed {
            self.hit(core, Voice::ALL[n]);
        }
        if space {
            core.toggle();
        }
    }
}

/// Rough height of a group, to balance the two columns.
fn estimate(group: &Group, voice: Voice, p: &Params) -> f32 {
    let n = group
        .keys
        .iter()
        .filter(|(k, _)| shows(k, voice, p))
        .count() as f32;
    let note = if group.note.is_some() || group.title == "Body resonance 1" {
        40.0
    } else {
        0.0
    };
    60.0 + note + (n / 3.0).ceil() * 116.0
}

/// Every visible parameter group for `voice`, in two balanced columns.
fn editor(ui: &mut Ui, voice: Voice, p: &mut Params, original: &Params, kit_id: &str) {
    let mut heights = [0.0f32; 2];
    let mut cols: [Vec<&Group>; 2] = [vec![], vec![]];
    for g in GROUPS.iter().filter(|g| visible(g, voice, p)) {
        let c = if heights[0] <= heights[1] { 0 } else { 1 };
        heights[c] += estimate(g, voice, p);
        cols[c].push(g);
    }
    ui.columns(2, |columns| {
        for (col, list) in columns.iter_mut().zip(&cols) {
            col.spacing_mut().item_spacing.y = 10.0;
            for g in list {
                group_ui(col, g, voice, p, original, kit_id);
            }
        }
    });
}

fn group_ui(
    ui: &mut Ui,
    group: &Group,
    voice: Voice,
    p: &mut Params,
    original: &Params,
    kit_id: &str,
) {
    let accent = group_accent(group.title);
    let guiro = group.title == "Clap structure" && kit_id == "latin" && voice == Voice::Clap;
    let title = if guiro { "Güiro scrape" } else { group.title };
    let color = accent_color(ui, accent);
    Panel::module().fill_width().show(ui, |ui| {
        // A coloured title strip in the group's colour.
        ui.horizontal(|ui| {
            let (r, _) = ui.allocate_exact_size(vec2(4.0, 14.0), Sense::hover());
            ui.painter().rect_filled(r, 2.0, color);
            ui.label(
                RichText::new(title.to_uppercase())
                    .size(11.5)
                    .strong()
                    .color(color),
            );
        });
        if guiro {
            note(ui, GUIRO_NOTE);
        }
        if let Some(n) = group.note {
            note(ui, n);
        }
        if group.title == "Body resonance 1" {
            note(ui, RES1_NOTE);
        }
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(0.0, 4.0);
            for &(key, label) in group.keys {
                if !shows(key, voice, p) {
                    continue;
                }
                let (caption, tip) = split(label);
                match key {
                    "bodyModel" => {
                        let mut i = (p.body_model == BodyModel::Modal) as usize;
                        if ui
                            .add(
                                Segmented::new(
                                    &mut i,
                                    &["Classic drum voice", "Resonant percussion"],
                                )
                                .accent(accent),
                            )
                            .changed()
                        {
                            p.body_model = BodyModel::ALL[i];
                        }
                    }
                    "bodyWaveform" => {
                        let mut i = BodyWaveform::ALL
                            .iter()
                            .position(|w| *w == p.body_waveform)
                            .unwrap_or(0);
                        if ui
                            .add(
                                Segmented::new(&mut i, &["Sine", "Triangle", "Square", "Saw"])
                                    .accent(accent),
                            )
                            .changed()
                        {
                            p.body_waveform = BodyWaveform::ALL[i];
                        }
                        ui.end_row();
                    }
                    "transientType" => {
                        let mut i = TransientType::ALL
                            .iter()
                            .position(|w| *w == p.transient_type)
                            .unwrap_or(0);
                        let r = ui.allocate_ui_with_layout(
                            vec2(98.0, 112.0),
                            Layout::top_down(Align::Center),
                            |ui| {
                                ui.add(
                                    Rocker::new(&mut i, &["NOISE", "TONAL", "BLEND"])
                                        .accent(accent),
                                )
                            },
                        );
                        if r.inner.changed() {
                            p.transient_type = TransientType::ALL[i];
                        }
                    }
                    _ => {
                        let r = param_knob(ui, key, caption, p, original, accent);
                        match tip {
                            Some(t) => r.on_hover_text(format!("{caption}: {t}")),
                            None => r.on_hover_text(label),
                        };
                    }
                }
            }
        });
    });
}

impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        let handle = self.shared.handle();
        let mut core = handle.lock().unwrap_or_else(|e| e.into_inner());
        core.animate();
        for step in std::mem::take(&mut core.fired) {
            for v in 0..8 {
                if core.pattern[v][step] > 0.0 {
                    self.pads[v].hit = 1.0;
                }
            }
        }
        self.keys(ctx, &mut core);
        let bg = Skin::skeuomorphic().bg.0;
        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(bg).inner_margin(14.0))
            .show(ctx, |ui| {
                ui.spacing_mut().item_spacing = vec2(10.0, 10.0);
                self.header(ui, &mut core);
                ui.horizontal_top(|ui| {
                    let left_w = (ui.available_width() * 0.45).clamp(560.0, 700.0);
                    ui.allocate_ui_with_layout(
                        vec2(left_w, ui.available_height()),
                        Layout::top_down(Align::Min),
                        |ui| {
                            egui::ScrollArea::vertical()
                                .id_salt("left")
                                .auto_shrink([false, false])
                                .show(ui, |ui| {
                                    ui.set_width(left_w - 12.0);
                                    self.kit_panel(ui, &mut core);
                                    self.pads(ui, &mut core);
                                    self.pattern(ui, &mut core);
                                    self.step_editor(ui, &mut core);
                                    self.effects(ui, &mut core);
                                });
                        },
                    );
                    let size = ui.available_size();
                    ui.allocate_ui_with_layout(size, Layout::top_down(Align::Min), |ui| {
                        ui.set_max_width(size.x);
                        self.voice_panel(ui, &mut core);
                    });
                });
            });
        drop(core);
        self.frame += 1;
        ctx.request_repaint_after(std::time::Duration::from_millis(16));
        if let Some(path) = &self.screenshot {
            if self.frame == 40 {
                ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::UserData::default()));
            }
            let shot = ctx.input(|i| {
                i.events.iter().find_map(|e| {
                    if let egui::Event::Screenshot { image, .. } = e {
                        Some(image.clone())
                    } else {
                        None
                    }
                })
            });
            if let Some(img) = shot {
                let [w, h] = img.size;
                let mut out = format!("P6\n{w} {h}\n255\n").into_bytes();
                for px in &img.pixels {
                    out.extend_from_slice(&[px.r(), px.g(), px.b()]);
                }
                let _ = std::fs::write(path, out);
                std::process::exit(0);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Context, Event, Modifiers, PointerButton, RawInput};

    fn frame(ctx: &Context, events: Vec<Event>, pads: &mut [Pad], hit: &mut Option<usize>) {
        let input = RawInput {
            screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(800.0, 400.0))),
            events,
            ..Default::default()
        };
        let _ = ctx.run(input, |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                if let Some(i) = pad_rows(ui, pads) {
                    *hit = Some(i);
                }
            });
        });
    }

    fn button(pos: egui::Pos2, pressed: bool) -> Event {
        Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        }
    }

    /// Clicking the middle of each pad triggers that pad, and only that pad.
    #[test]
    fn every_pad_responds_to_a_click() {
        let ctx = Context::default();
        let mut pads: Vec<Pad> = (0..8).map(|i| Pad::new(format!("p{i}"))).collect();
        let mut none = None;
        frame(&ctx, vec![], &mut pads, &mut none);
        // Central panel margin 8; width 784 → four pads of (784 - 30) / 4.
        let w = (800.0 - 16.0 - 30.0) / 4.0;
        for i in 0..8 {
            let (row, col) = (i / 4, i % 4);
            let pos = pos2(
                8.0 + col as f32 * (w + 10.0) + w / 2.0,
                8.0 + row as f32 * 69.0 + 31.0,
            );
            let mut hit = None;
            frame(&ctx, vec![Event::PointerMoved(pos)], &mut pads, &mut hit);
            frame(&ctx, vec![button(pos, true)], &mut pads, &mut hit);
            frame(&ctx, vec![button(pos, false)], &mut pads, &mut hit);
            frame(&ctx, vec![], &mut pads, &mut hit);
            assert_eq!(hit, Some(i), "clicking pad {i}");
        }
    }
}
