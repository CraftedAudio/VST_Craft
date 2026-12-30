//! Refrain: a stereo delay with two programmable delay lines, up to 16 taps, five effects, six
//! character filters in the feedback path, and drag-and-drop modulation.

mod editor;
pub mod engine;
mod factory;
mod params;
mod shared;
mod targets;

use craft_mod::engine::compile;
use craft_mod::{Level, ModEngine, ModHandle, TickInput, MAX_XY};
use engine::delay::ReadMode;
use engine::filters::{FilterSettings, MAX_FILTERS};
use engine::{balance, Engine, Settings, TapSettings, TAPS};
use nice_plug::midi::Key;
use nice_plug::prelude::*;
use nice_plug_egui::EguiEditorState;
use params::{ChannelMode, PingPong, PitchRoute, ReadModeParam, RefrainParams, MIN_LEVEL_DB};
use shared::{Producers, Shared, ACTIVITY_HOP};
use std::sync::atomic::Ordering;
use std::sync::Arc;
use targets::t;

const BLOCK: usize = 32;

pub struct Refrain {
    params: Arc<RefrainParams>,
    shared: Arc<Shared>,
    mods: Arc<ModHandle>,
    editor_state: Arc<EguiEditorState>,
    producers: Producers,
    engine: Engine,
    mod_engine: ModEngine,
    sample_rate: f32,
    channels: usize,
    bypass_mix: f32,
    repaint_counter: usize,
    activity_counter: usize,
    /// Debug builds only: replace the input with plucked notes when `FP_TEST_SIGNAL` is set.
    test_signal: bool,
    test_n: u64,
}

impl Default for Refrain {
    fn default() -> Self {
        let (producers, streams) = shared::streams();
        let params = Arc::new(RefrainParams::default());
        let mods = Arc::new(ModHandle::new(params.patch.clone(), &targets::TARGETS));
        craft_gui::presets::load_default_at_startup_with(params.as_ref(), factory::PLUGIN, factory::NOT_IN_PRESETS, mods.as_ref());
        if cfg!(debug_assertions) {
            debug_startup(&params, &mods);
        }
        let mut mod_engine = ModEngine::new();
        mod_engine.attach(&mods.shared);
        mod_engine.adopt(&compile(&mods.snapshot(), &targets::TARGETS));
        Self {
            params,
            shared: Arc::new(Shared::new(streams)),
            mods,
            editor_state: editor::default_state(),
            producers,
            engine: Engine::new(48_000.0),
            mod_engine,
            sample_rate: 48_000.0,
            channels: 2,
            bypass_mix: 0.0,
            repaint_counter: 0,
            activity_counter: 0,
            test_signal: cfg!(debug_assertions) && std::env::var_os("FP_TEST_SIGNAL").is_some(),
            test_n: 0,
        }
    }
}

/// Debug builds: `FP_PRESET=<factory preset>` loads a preset (with its modulation), and
/// `FP_TAPS=1` opens Tap Edit mode, for screenshots.
fn debug_startup(params: &RefrainParams, mods: &ModHandle) {
    use craft_gui::presets::{ExtraState, PresetFile, StoredValue, Val};
    if let Ok(name) = std::env::var("FP_PRESET") {
        if let Some(f) = factory::FACTORY.iter().find(|f| f.name == name) {
            let mut preset = PresetFile::new("Refrain", "", f.name);
            for (id, v) in f.values {
                let stored = match v {
                    Val::F(x) => StoredValue { value: *x, text: None },
                    Val::B(b) => StoredValue { value: if *b { 1.0 } else { 0.0 }, text: None },
                    Val::E(e) => StoredValue { value: 0.0, text: Some((*e).into()) },
                };
                preset.params.insert((*id).into(), stored);
            }
            craft_gui::presets::apply_at_startup(params, &preset, factory::NOT_IN_PRESETS);
            mods.restore(factory::factory_state(f.name).as_ref());
        }
    }
    if std::env::var_os("FP_DEMO").is_some() {
        // One of every kind of source, for the guide's pictures
        use craft_mod::patch::*;
        let mut p = mods.snapshot();
        let param = |k: &str| Target::Param(k.into());
        if !p.sources.iter().any(|s| s.kind.kind() == Kind::Xlfo) {
            if let Some(x) = p.add_source(SourceKind::Xlfo(Xlfo { sync: Some(3), ..Xlfo::default() })) {
                p.connect(x, 0, param("ffreq_1"), 0.2);
            }
        }
        if let Some(eg) = p.add_source(SourceKind::Eg(Eg { threshold_db: -24.0, ..Eg::default() })) {
            p.connect(eg, 0, param("drive"), 0.3);
        }
        if let Some(ef) = p.add_source(SourceKind::Ef(Ef { transient: true, ..Ef::default() })) {
            p.connect(ef, 0, param("diffuse"), 0.6);
        }
        if let Some(m) = p.add_source(SourceKind::Midi(MidiSource { input: MidiInput::ModWheel, ..MidiSource::default() })) {
            p.connect(m, 0, param("wet"), 0.25);
        }
        if let Some(xy) = p.add_source(SourceKind::Xy(Xy { unipolar: true, ..Xy::default() })) {
            p.connect(xy, 0, param("feedback"), 0.35);
            p.connect(xy, 1, param("cross"), 0.5);
        }
        if let Some(sl) = p.add_source(SourceKind::Xy(Xy { slider: true, unipolar: true, ..Xy::default() })) {
            p.connect(sl, 1, param("mix"), 0.3);
        }
        mods.set(p);
    }
    if std::env::var_os("FP_TAPS").is_some() {
        if let Ok(mut d) = params.display.write() {
            d.tap_edit = true;
        }
    }
}

/// Plucked notes in a loose rhythm, with a few silent bars so the repeats can be heard.
fn test_sample(n: &mut u64, sample_rate: f32) -> [f32; 2] {
    let t = (*n as f64 / sample_rate as f64) as f32;
    *n += 1;
    let tau = std::f32::consts::TAU;
    let bar = (t / 4.0) as usize;
    if bar % 2 == 1 {
        return [0.0; 2];
    }
    let beat = t * 2.0;
    let phase = beat.fract() / 2.0;
    let notes = [220.0, 330.0, 277.2, 440.0, 392.0, 293.7];
    let f = notes[(beat as usize) % notes.len()];
    let env = (-phase * 18.0).exp();
    let v = 0.35 * env * ((tau * f * t).sin() + 0.35 * (tau * 2.0 * f * t).sin() + 0.15 * (tau * 3.0 * f * t).sin());
    [v, 0.9 * v]
}

fn db_gain(db: f32) -> f32 {
    if db <= MIN_LEVEL_DB + 0.01 {
        0.0
    } else {
        10f32.powf(db / 20.0)
    }
}

impl Refrain {
    /// A float parameter's value for this block, with its modulation.
    fn m(&self, p: &FloatParam, target: usize) -> f32 {
        let smoothed = p.smoothed.next_step(BLOCK as u32);
        let off = self.mod_engine.offset(target);
        if off == 0.0 {
            smoothed
        } else {
            p.preview_plain((p.unmodulated_normalized_value() + off).clamp(0.0, 1.0))
        }
    }

    fn settings(&self, tempo: f64) -> Settings {
        let p = &self.params;
        let time = self.m(&p.time, t::TIME);
        let offset = self.m(&p.offset, t::OFFSET);
        let base_ms = match p.sync.value().beats() {
            Some(b) => (b * 60_000.0 / tempo.max(1.0)) as f32 * offset / 100.0,
            None => time,
        };
        let pan = self.m(&p.time_pan, t::TIME_PAN);
        let longer = 1.0 + 3.0 * pan.abs();
        let delay_ms = [base_ms * if pan < 0.0 { longer } else { 1.0 }, base_ms * if pan > 0.0 { longer } else { 1.0 }];
        let freeze_base = if p.freeze.value() { 1.0 } else { 0.0 };
        let freeze = freeze_base + self.mod_engine.offset(t::FREEZE) > 0.5;

        let mut filters = [FilterSettings::default(); MAX_FILTERS];
        for (i, (f, fp)) in filters.iter_mut().zip(&p.filters).enumerate() {
            let freq = self.m(&fp.freq, t::filter(i, 0));
            let gain = self.m(&fp.gain, t::filter(i, 1));
            let q = self.m(&fp.q, t::filter(i, 2));
            let fpan = self.m(&fp.pan, t::filter(i, 3));
            *f = FilterSettings {
                on: fp.used.value() && fp.enabled.value(),
                ty: fp.ty.value().ty(),
                style: fp.style.value().style(),
                freq,
                gain_db: gain,
                q,
                slope: fp.slope.value().db(),
                pan: fpan,
            };
        }

        let mut taps = [TapSettings::default(); TAPS];
        taps[0] = TapSettings { on: p.tap_on.value(), factor: 1.0, gain: db_gain(self.m(&p.tap_level, t::TAP_LEVEL)), pan: self.m(&p.tap_pan, t::TAP_PAN) };
        for (i, tp) in p.taps.iter().enumerate() {
            let level = self.m(&tp.level, t::tap(i, 0));
            let factor = self.m(&tp.factor, t::tap(i, 1));
            let tpan = self.m(&tp.pan, t::tap(i, 2));
            taps[i + 1] = TapSettings { on: tp.used.value() && tp.enabled.value(), factor: factor.max(0.001), gain: db_gain(level), pan: tpan };
        }

        let drive = self.m(&p.drive, t::DRIVE);
        let lofi = self.m(&p.lofi, t::LOFI);
        let diffuse = self.m(&p.diffuse, t::DIFFUSE);
        let dynamics = self.m(&p.dynamics, t::DYNAMICS);
        let pitch = self.m(&p.pitch, t::PITCH);
        let in_level = self.m(&p.input_level, t::IN_LEVEL);
        let in_pan = self.m(&p.input_pan, t::IN_PAN);
        let out_level = self.m(&p.output_level, t::OUT_LEVEL);
        let out_pan = self.m(&p.output_pan, t::OUT_PAN);
        let ib = balance(in_pan);
        let ob = balance(out_pan);
        let (ig, og) = (util::db_to_gain(in_level), util::db_to_gain(out_level));
        let stereo = self.channels > 1;

        Settings {
            delay_ms,
            read_mode: match p.read_mode.value() {
                ReadModeParam::Tape => ReadMode::Tape,
                ReadModeParam::Stretch => ReadMode::Stretch,
            },
            freeze,
            ping_pong: match p.ping_pong.value() {
                PingPong::Off => None,
                PingPong::Left => Some(0),
                PingPong::Right => Some(1),
            },
            feedback: self.m(&p.feedback, t::FEEDBACK) / 100.0,
            feedback_pan: self.m(&p.feedback_pan, t::FB_PAN),
            cross: self.m(&p.cross, t::CROSS) / 100.0,
            invert: [p.invert_l.value(), p.invert_r.value()],
            width: if stereo { self.m(&p.width, t::WIDTH) / 100.0 } else { 1.0 },
            wet: db_gain(self.m(&p.wet, t::WET)),
            wet_pan: if stereo { self.m(&p.wet_pan, t::WET_PAN) } else { 0.0 },
            mix: self.m(&p.mix, t::MIX) / 100.0,
            mid_side: stereo && p.channel_mode.value() == ChannelMode::MidSide,
            drive: if p.drive_on.value() { drive / 100.0 } else { 0.0 },
            lofi: if p.lofi_on.value() { lofi / 100.0 } else { 0.0 },
            diffuse: if p.diffuse_on.value() { diffuse / 100.0 } else { 0.0 },
            dynamics: if p.dynamics_on.value() { dynamics / 100.0 } else { 0.0 },
            pitch_on: p.pitch_on.value(),
            pitch,
            pitch_mirror: p.pitch_mirror.value(),
            pitch_in_loop: p.pitch_route.value() == PitchRoute::InLoop,
            filters,
            routing: p.routing.value().routing(),
            auto_mute: p.auto_mute.value(),
            taps,
            duck: self.m(&p.duck, t::DUCK) / 100.0,
            duck_release: self.m(&p.duck_release, t::DUCK_RELEASE) / 1000.0,
            wow: self.m(&p.wow, t::WOW) / 100.0,
            age: self.m(&p.age, t::AGE) / 100.0,
            in_gain: if stereo { [ig * ib[0], ig * ib[1]] } else { [ig; 2] },
            out_gain: if stereo { [og * ob[0], og * ob[1]] } else { [og; 2] },
        }
    }
}

fn level(samples: &[&[f32]], from: usize, len: usize) -> Level {
    let mut peak = 0.0f32;
    let mut sum = 0.0f32;
    for ch in samples {
        for &v in &ch[from..from + len] {
            peak = peak.max(v.abs());
            sum += v * v;
        }
    }
    let n = (len * samples.len().max(1)) as f32;
    Level { peak, rms: (sum / n.max(1.0)).sqrt() }
}

impl Plugin for Refrain {
    const NAME: &'static str = "Refrain";
    const VENDOR: &'static str = fantastic_kit::SUITE.vendor;
    const URL: &'static str = fantastic_kit::SUITE.url;
    const EMAIL: &'static str = fantastic_kit::SUITE.email;
    const VERSION: &'static str = env!("CARGO_PKG_VERSION");

    const AUDIO_IO_LAYOUTS: &'static [AudioIOLayout] = &[
        AudioIOLayout {
            main_input_channels: NonZeroU32::new(2),
            main_output_channels: NonZeroU32::new(2),
            aux_input_ports: &[new_nonzero_u32(2)],
            ..AudioIOLayout::const_default()
        },
        AudioIOLayout {
            main_input_channels: NonZeroU32::new(1),
            main_output_channels: NonZeroU32::new(2),
            aux_input_ports: &[new_nonzero_u32(1)],
            ..AudioIOLayout::const_default()
        },
        AudioIOLayout {
            main_input_channels: NonZeroU32::new(1),
            main_output_channels: NonZeroU32::new(1),
            aux_input_ports: &[new_nonzero_u32(1)],
            ..AudioIOLayout::const_default()
        },
    ];

    const MIDI_INPUT: MidiConfig = MidiConfig::MidiCCs;
    const SAMPLE_ACCURATE_AUTOMATION: bool = false;

    type Editor = nice_plug_egui::EguiEditor<editor::RefrainEditor>;
    type SysExMessage = ();
    type BackgroundTask = ();

    fn params(&self) -> Arc<dyn Params> {
        self.params.clone()
    }

    fn editor(&mut self, _async_executor: AsyncExecutor<Self>) -> Option<Self::Editor> {
        editor::create(
            self.params.clone(),
            self.shared.clone(),
            self.mods.clone(),
            craft_gui::window::remember(&self.editor_state, &self.params.window, factory::PLUGIN),
        )
    }

    fn activate(&mut self, audio_io_layout: &AudioIOLayout, buffer_config: &BufferConfig, _context: &mut impl ActivateContext<Self>) -> bool {
        self.sample_rate = buffer_config.sample_rate;
        self.channels = audio_io_layout.main_output_channels.map(NonZeroU32::get).unwrap_or(2) as usize;
        self.engine = Engine::new(self.sample_rate);
        self.shared.sample_rate.store(self.sample_rate, Ordering::Relaxed);
        self.shared.channels.store(self.channels as u32, Ordering::Relaxed);
        // The host may have restored a project: hand its patch to the engine
        self.mod_engine.adopt(&compile(&self.mods.snapshot(), &targets::TARGETS));
        self.mods.changed_externally();
        true
    }

    fn reset(&mut self) {
        self.engine.reset();
        self.mod_engine.reset();
        self.bypass_mix = if self.params.bypass.value() { 1.0 } else { 0.0 };
    }

    fn process(&mut self, buffer: &mut Buffer, aux: &mut AuxiliaryBuffers, context: &mut impl ProcessContext<Self>) -> ProcessStatus {
        let num_samples = buffer.samples();
        let channels = buffer.channels().min(2);
        if num_samples == 0 || channels == 0 {
            return ProcessStatus::Normal;
        }
        let transport = context.transport();
        let tempo = transport.tempo.filter(|t| *t > 0.0).unwrap_or(120.0);
        let beats = if transport.playing { transport.pos_beats() } else { None };
        self.shared.tempo.store(tempo as f32, Ordering::Relaxed);
        self.mod_engine.sync();
        let editor_open = self.editor_state.is_open();
        let audition = self.shared.audition.load(Ordering::Relaxed);
        let bypass_target = if self.params.bypass.value() { 1.0 } else { 0.0 };
        let bypass_step = 1.0 / (0.01 * self.sample_rate);

        let mut sidechain: [&[f32]; 2] = [&[], &[]];
        let mut has_side = false;
        if let Some(sc) = aux.inputs.first() {
            let s = sc.as_slice_immutable();
            if !s.is_empty() && s[0].len() >= num_samples {
                sidechain = [s[0], s[s.len() - 1]];
                has_side = true;
            }
        }

        let mut next_event = context.next_event();
        let io = buffer.as_slice();
        let mut start = 0;
        while start < num_samples {
            let len = BLOCK.min(num_samples - start);
            while let Some(event) = next_event {
                if event.timing() as usize >= start + len {
                    break;
                }
                match event {
                    NoteEvent::NoteOn { key: Key::Number(note), velocity, .. } => self.mod_engine.note_on(note, velocity),
                    NoteEvent::NoteOff { key: Key::Number(note), .. } | NoteEvent::Choke { key: Key::Number(note), .. } => self.mod_engine.note_off(note),
                    // A wildcard note off releases everything
                    NoteEvent::NoteOff { key: Key::Wildcard, .. } => self.mod_engine.all_notes_off(),
                    NoteEvent::MidiCC { cc, value, .. } => {
                        self.mod_engine.cc(cc, value);
                        if cc == 123 {
                            self.mod_engine.all_notes_off();
                        }
                    }
                    NoteEvent::MidiPitchBend { value, .. } => self.mod_engine.pitch_bend(value * 2.0 - 1.0),
                    NoteEvent::MidiChannelPressure { pressure, .. } | NoteEvent::PolyPressure { pressure, .. } => self.mod_engine.pressure(pressure),
                    _ => {}
                }
                next_event = context.next_event();
            }

            // The test signal replaces the input (debug builds), so the sources hear it too
            let mut test = [[0.0f32; 2]; BLOCK];
            if self.test_signal {
                for t in test.iter_mut().take(len) {
                    *t = test_sample(&mut self.test_n, self.sample_rate);
                }
            }

            // Modulation for this block
            if self.mod_engine.is_active() || editor_open {
                let input = {
                    let mut peak = 0.0f32;
                    let mut sum = 0.0f32;
                    for k in 0..len {
                        for c in 0..channels {
                            let v = if self.test_signal { test[k][c] } else { io[c][start + k] };
                            peak = peak.max(v.abs());
                            sum += v * v;
                        }
                    }
                    Level { peak, rms: (sum / (len * channels) as f32).sqrt() }
                };
                let sc = if has_side { level(&sidechain, start, len) } else { Level::default() };
                let xy: [[f32; 2]; MAX_XY] = std::array::from_fn(|k| [self.params.xy[k].x.unmodulated_normalized_value(), self.params.xy[k].y.unmodulated_normalized_value()]);
                let block_beats = beats.map(|b| b + start as f64 / self.sample_rate as f64 * tempo / 60.0);
                self.mod_engine.tick(&TickInput { samples: len, sample_rate: self.sample_rate, tempo, beats: block_beats, input, sidechain: sc, bands: Default::default(), xy });
                if editor_open {
                    self.mod_engine.publish(&self.mods.shared.live);
                }
            }
            let settings = self.settings(tempo);
            self.engine.set(&settings);
            if editor_open {
                self.shared.delay_ms[0].store(settings.delay_ms[0], Ordering::Relaxed);
                self.shared.delay_ms[1].store(settings.delay_ms[1], Ordering::Relaxed);
            }

            for i in start..start + len {
                let raw = if self.test_signal { test[i - start] } else { [io[0][i], io[channels - 1][i]] };
                let out = self.engine.process(raw);
                self.bypass_mix += (bypass_target - self.bypass_mix).clamp(-bypass_step, bypass_step);
                let listen = audition.then(|| if has_side { [sidechain[0][i], sidechain[1][i]] } else { raw });
                for c in 0..channels {
                    let mut y = out[c] * (1.0 - self.bypass_mix) + raw[c] * self.bypass_mix;
                    if let Some(l) = listen {
                        y = l[c];
                    }
                    io[c][i] = y;
                    self.shared.output_peak[c].fetch_max(y.abs(), Ordering::Relaxed);
                }
                if editor_open {
                    let _ = self.producers.wet.push(self.engine.wet_out);
                    self.activity_counter += 1;
                    if self.activity_counter >= ACTIVITY_HOP {
                        self.activity_counter = 0;
                        let _ = self.producers.activity.push((self.engine.in_peak, self.engine.wet_peak));
                        self.engine.in_peak = 0.0;
                        self.engine.wet_peak = 0.0;
                    }
                }
            }
            start += len;
        }
        // "Connected" means signal arrives, not just that the host offers the input
        let side_active = has_side && sidechain[0].iter().take(num_samples).any(|v| v.abs() > 1e-4);
        self.shared.sidechain.store(side_active, Ordering::Relaxed);

        if editor_open {
            self.repaint_counter += num_samples;
            if self.repaint_counter as f32 > self.sample_rate / 60.0 {
                self.repaint_counter = 0;
                self.shared.repaint.request_repaint();
            }
        }
        ProcessStatus::Normal
    }
}

impl ClapPlugin for Refrain {
    const CLAP_ID: &'static str = "com.fantasticplugins.refrain";
    const CLAP_DESCRIPTION: Option<&'static str> = Some("Stereo delay with taps, character filters, effects and drag-and-drop modulation");
    const CLAP_MANUAL_URL: Option<&'static str> = None;
    const CLAP_SUPPORT_URL: Option<&'static str> = None;
    const CLAP_FEATURES: &'static [ClapFeature] = &[ClapFeature::AudioEffect, ClapFeature::Delay, ClapFeature::Stereo, ClapFeature::Mono];
}

impl Vst3Plugin for Refrain {
    const VST3_CLASS_ID: [u8; 16] = *b"FantasticRef1A40";
    const VST3_SUBCATEGORIES: &'static [Vst3SubCategory] = &[Vst3SubCategory::Fx, Vst3SubCategory::Delay];
}

nice_export_clap!(Refrain);
nice_export_vst3!(Refrain);
