//! Kiln: multiband distortion and saturation with drag-and-drop modulation.

mod editor;
pub mod engine;
mod factory;
mod params;
mod shared;
mod targets;

use craft_mod::engine::compile;
use craft_mod::patch::Trigger;
use craft_mod::{Level, ModEngine, ModHandle, TickInput, MAX_BAND_INPUTS, MAX_XY};
use engine::band::BandSettings;
use engine::{Engine, Settings};
use nice_plug::midi::Key;
use nice_plug::prelude::*;
use nice_plug_egui::EguiEditorState;
use params::{ChannelMode, KilnParams, MAX_BANDS, MAX_CROSSOVERS, MAX_FREQ, MIN_FREQ};
use shared::Shared;
use std::sync::atomic::Ordering;
use std::sync::Arc;
use targets::t;

const BLOCK: usize = 32;

pub struct Kiln {
    params: Arc<KilnParams>,
    shared: Arc<Shared>,
    mods: Arc<ModHandle>,
    editor_state: Arc<EguiEditorState>,
    spectrum: rtrb::Producer<f32>,

    engine: Engine,
    mod_engine: ModEngine,
    sample_rate: f32,
    stereo: bool,
    latency: usize,
    dry: [craft_dsp::dsp::DelayLine; 2],
    bypass_mix: f32,
    repaint_counter: usize,
    /// Input and output gains (with balance) at the end of the last block, for ramps.
    io_gain: [[f32; 2]; 2],

    /// Debug builds only: replace the input with a synthetic bass line and chords when
    /// `FP_TEST_SIGNAL` is set, so the standalone's dummy backend can exercise the display.
    test_signal: bool,
    test_n: u64,
}

impl Default for Kiln {
    fn default() -> Self {
        let (spectrum, consumer) = shared::spectrum_stream();
        let params = Arc::new(KilnParams::default());
        let mods = Arc::new(ModHandle::new(params.patch.clone(), &targets::TARGETS));
        craft_gui::presets::load_default_at_startup_with(params.as_ref(), factory::PLUGIN, factory::NOT_IN_PRESETS, mods.as_ref());
        if cfg!(debug_assertions) {
            debug_startup(&params, &mods);
        }
        let mut mod_engine = ModEngine::new();
        mod_engine.attach(&mods.shared);
        mod_engine.adopt(&compile(&mods.snapshot(), &targets::TARGETS));
        let max_latency = craft_dsp::oversampling::latency_for_stages(5) + 1;
        Self {
            params,
            shared: Arc::new(Shared::new(consumer)),
            mods,
            editor_state: editor::default_state(),
            spectrum,
            engine: Engine::new(48_000.0, true),
            mod_engine,
            sample_rate: 48_000.0,
            stereo: true,
            latency: 0,
            dry: [craft_dsp::dsp::DelayLine::new(max_latency), craft_dsp::dsp::DelayLine::new(max_latency)],
            bypass_mix: 0.0,
            repaint_counter: 0,
            io_gain: [[1.0; 2]; 2],
            test_signal: cfg!(debug_assertions) && std::env::var_os("FP_TEST_SIGNAL").is_some(),
            test_n: 0,
        }
    }
}

/// Debug builds: `FP_PRESET=<factory preset>` loads a preset (with its modulation), and
/// `FP_DEMO=1` adds one source of every kind, for screenshots.
fn debug_startup(params: &KilnParams, mods: &ModHandle) {
    use craft_gui::presets::{PresetFile, StoredValue, Val};
    if let Ok(name) = std::env::var("FP_PRESET") {
        if let Some(f) = factory::FACTORY.iter().find(|f| f.name == name) {
            let mut preset = PresetFile::new("Kiln", "", f.name);
            for (id, v) in f.values {
                let stored = match v {
                    Val::F(x) => StoredValue { value: *x, text: None },
                    Val::B(b) => StoredValue { value: if *b { 1.0 } else { 0.0 }, text: None },
                    Val::E(e) => StoredValue { value: 0.0, text: Some((*e).into()) },
                };
                preset.params.insert((*id).into(), stored);
            }
            craft_gui::presets::apply_at_startup(params, &preset, factory::NOT_IN_PRESETS);
            use craft_gui::presets::ExtraState;
            mods.restore(factory::factory_state(f.name).as_ref());
        }
    }
    if std::env::var_os("FP_DEMO").is_some() {
        use craft_mod::patch::*;
        let mut p = mods.snapshot();
        let param = |k: &str| Target::Param(k.into());
        if let Some(x) = p.add_source(SourceKind::Xlfo(Xlfo { sync: Some(3), ..Xlfo::default() })) {
            p.connect(x, 0, param("drive_1"), 0.3);
        }
        if let Some(eg) = p.add_source(SourceKind::Eg(Eg { threshold_db: -24.0, ..Eg::default() })) {
            p.connect(eg, 0, param("level_1"), 0.2);
        }
        if let Some(ef) = p.add_source(SourceKind::Ef(Ef { trigger: Trigger::Band(0), ..Ef::default() })) {
            p.connect(ef, 0, param("xfreq_1"), 0.2);
        }
        if let Some(xy) = p.add_source(SourceKind::Xy(Xy { unipolar: true, ..Xy::default() })) {
            p.connect(xy, 0, param("drive_1"), 0.4);
            p.connect(xy, 1, param("fb_1"), 0.5);
        }
        mods.set(p);
    }
}

fn test_sample(n: &mut u64, sample_rate: f32) -> [f32; 2] {
    let t = (*n as f64 / sample_rate as f64) as f32;
    *n += 1;
    let tau = std::f32::consts::TAU;
    let notes = [55.0, 55.0, 65.4, 49.0];
    let f = notes[((t * 2.0) as usize) % notes.len()];
    let env = (-(t * 2.0).fract() * 3.0).exp();
    let bass = 0.4 * env * (tau * f * t).sin();
    let chord = 0.08 * ((tau * 220.0 * t).sin() + (tau * 277.2 * t).sin() + (tau * 329.6 * t).sin());
    let hat = 0.05 * (-((t * 4.0).fract()) * 60.0).exp() * (((t * 9973.0).sin() * 43758.5).rem_euclid(1.0) * 2.0 - 1.0);
    let v = bass + chord + hat;
    [v, v]
}

fn balance(pan: f32) -> [f32; 2] {
    [(1.0 - pan).min(1.0), (1.0 + pan).min(1.0)]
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

impl Kiln {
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

    /// Like [`Kiln::m`] for parameters without smoothing.
    fn m_plain(&self, p: &FloatParam, target: usize) -> f32 {
        let off = self.mod_engine.offset(target);
        if off == 0.0 {
            p.value()
        } else {
            p.preview_plain((p.unmodulated_normalized_value() + off).clamp(0.0, 1.0))
        }
    }

    fn settings(&self) -> Settings {
        let p = &self.params;
        let count = (p.band_count.value() as usize).clamp(1, MAX_BANDS);
        let any_solo = p.bands[..count].iter().any(|b| b.solo.value());
        let mut s = Settings {
            count,
            stages: p.quality.value().stages(),
            unrestricted_feedback: p.unrestricted_feedback.value(),
            mid_side: p.channel_mode.value() == ChannelMode::MidSide,
            mix: self.m(&p.mix, t::MIX) / 100.0,
            ..Settings::default()
        };
        for (k, (out, b)) in s.bands.iter_mut().zip(&p.bands).enumerate().take(count) {
            let m = |param: &FloatParam, which: usize| self.m(param, t::band(k, which));
            let mp = |param: &FloatParam, which: usize| self.m_plain(param, t::band(k, which));
            *out = BandSettings {
                enabled: b.enabled.value(),
                audible: !b.mute.value() && (!any_solo || b.solo.value()),
                style: b.style.value(),
                drive: m(&b.drive, t::DRIVE) / 100.0,
                drive_pan: m(&b.drive_pan, t::DRIVE_PAN),
                mix: m(&b.mix, t::BAND_MIX) / 100.0,
                feedback: m(&b.feedback, t::FEEDBACK) / 100.0,
                feedback_freq: m(&b.feedback_freq, t::FEEDBACK_FREQ),
                dynamics: m(&b.dynamics, t::DYNAMICS) / 100.0,
                tone: [mp(&b.bass, t::BASS), mp(&b.mid, t::MID), mp(&b.treble, t::TREBLE), mp(&b.presence, t::PRESENCE)],
                level_db: m(&b.level, t::LEVEL),
                level_pan: m(&b.level_pan, t::LEVEL_PAN),
            };
        }
        // Crossovers stay in order and inside the audible range
        let mut lowest = MIN_FREQ;
        for (j, (out, x)) in s.crossovers.iter_mut().zip(&p.crossovers).enumerate().take(MAX_CROSSOVERS) {
            let f = self.m_plain(&x.freq, t::crossover(j)).clamp(lowest * 1.02, MAX_FREQ);
            *out = (f, x.slope.value());
            lowest = f;
        }
        s
    }

    /// Input and output gains with balance for this block.
    fn io_gains(&self) -> [[f32; 2]; 2] {
        let p = &self.params;
        let gain = |level: f32, pan: f32| {
            let g = util::db_to_gain(level);
            let b = if self.stereo { balance(pan) } else { [1.0; 2] };
            [g * b[0], g * b[1]]
        };
        [
            gain(self.m(&p.input_level, t::IN_LEVEL), self.m(&p.input_pan, t::IN_PAN)),
            gain(self.m(&p.output_level, t::OUT_LEVEL), self.m(&p.output_pan, t::OUT_PAN)),
        ]
    }

    fn handle_event(&mut self, event: NoteEvent<()>) {
        match event {
            NoteEvent::NoteOn { key: Key::Number(note), velocity, .. } => self.mod_engine.note_on(note, velocity),
            NoteEvent::NoteOff { key: Key::Number(note), .. } | NoteEvent::Choke { key: Key::Number(note), .. } => self.mod_engine.note_off(note),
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
    }
}

impl Plugin for Kiln {
    const NAME: &'static str = "Kiln";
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
            main_output_channels: NonZeroU32::new(1),
            aux_input_ports: &[new_nonzero_u32(1)],
            ..AudioIOLayout::const_default()
        },
    ];

    const MIDI_INPUT: MidiConfig = MidiConfig::MidiCCs;
    const SAMPLE_ACCURATE_AUTOMATION: bool = false;

    type Editor = nice_plug_egui::EguiEditor<editor::KilnEditor>;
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
            // Sizes remembered before the modulation section was added would squeeze the display
            craft_gui::window::remember_at_least(&self.editor_state, &self.params.window, factory::PLUGIN, editor::MIN_SIZE),
        )
    }

    fn activate(&mut self, audio_io_layout: &AudioIOLayout, buffer_config: &BufferConfig, context: &mut impl ActivateContext<Self>) -> bool {
        self.sample_rate = buffer_config.sample_rate;
        let channels = audio_io_layout.main_output_channels.map(NonZeroU32::get).unwrap_or(2);
        self.stereo = channels >= 2;
        self.engine = Engine::new(self.sample_rate, self.stereo);
        // The host may have restored a project: hand its patch to the engine
        self.mod_engine.adopt(&compile(&self.mods.snapshot(), &targets::TARGETS));
        self.mods.changed_externally();
        let s = self.settings();
        self.latency = self.engine.set(&s);
        self.dry.iter_mut().for_each(|d| d.set_delay(self.latency));
        self.io_gain = self.io_gains();
        context.set_latency_samples(self.latency as u32);
        self.shared.sample_rate.store(self.sample_rate, Ordering::Relaxed);
        self.shared.channels.store(channels, Ordering::Relaxed);
        self.shared.latency.store(self.latency as u32, Ordering::Relaxed);
        true
    }

    fn reset(&mut self) {
        self.engine.reset();
        self.mod_engine.reset();
        self.dry.iter_mut().for_each(craft_dsp::dsp::DelayLine::reset);
        self.bypass_mix = if self.params.bypass.value() { 1.0 } else { 0.0 };
    }

    fn process(&mut self, buffer: &mut Buffer, aux: &mut AuxiliaryBuffers, context: &mut impl ProcessContext<Self>) -> ProcessStatus {
        let num_samples = buffer.samples();
        let channels = buffer.channels().min(2);
        if num_samples == 0 || channels == 0 {
            return ProcessStatus::Normal;
        }
        let params = self.params.clone();
        let transport = context.transport();
        let tempo = transport.tempo.filter(|t| *t > 0.0).unwrap_or(120.0);
        let beats = if transport.playing { transport.pos_beats() } else { None };
        self.mod_engine.sync();
        let editor_open = self.editor_state.is_open();
        let bypass_target = if params.bypass.value() { 1.0 } else { 0.0 };
        let bypass_step = 1.0 / (0.01 * self.sample_rate);
        let audition = if editor_open { self.shared.audition() } else { None };
        self.engine.listen = match audition {
            Some(Trigger::Band(k)) => Some(k as usize),
            _ => None,
        };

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
                self.handle_event(event);
                next_event = context.next_event();
            }

            let mut test = [[0.0f32; 2]; BLOCK];
            if self.test_signal {
                for t in test.iter_mut().take(len) {
                    *t = test_sample(&mut self.test_n, self.sample_rate);
                }
            }

            // Modulation for this block (the band levels are those of the previous block)
            let band_levels = self.engine.take_band_levels();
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
                let xy: [[f32; 2]; MAX_XY] = std::array::from_fn(|k| [params.xy[k].x.unmodulated_normalized_value(), params.xy[k].y.unmodulated_normalized_value()]);
                let bands: [Level; MAX_BAND_INPUTS] = std::array::from_fn(|k| band_levels.get(k).map_or(Level::default(), |&(peak, rms)| Level { peak, rms }));
                let block_beats = beats.map(|b| b + start as f64 / self.sample_rate as f64 * tempo / 60.0);
                self.mod_engine.tick(&TickInput { samples: len, sample_rate: self.sample_rate, tempo, beats: block_beats, input, sidechain: sc, bands, xy });
                if editor_open {
                    self.mod_engine.publish(&self.mods.shared.live);
                }
            }

            let settings = self.settings();
            let latency = self.engine.set(&settings);
            if latency != self.latency {
                self.latency = latency;
                self.dry.iter_mut().for_each(|d| d.set_delay(latency));
                context.set_latency_samples(latency as u32);
                self.shared.latency.store(latency as u32, Ordering::Relaxed);
            }
            let from = self.io_gain;
            let to = self.io_gains();
            self.io_gain = to;

            for i in start..start + len {
                let u = (i - start + 1) as f32 / len as f32;
                let g = |w: usize, c: usize| from[w][c] + (to[w][c] - from[w][c]) * u;
                let raw = if self.test_signal { test[i - start] } else { [io[0][i], if channels > 1 { io[1][i] } else { io[0][i] }] };
                let input = if channels > 1 { [raw[0] * g(0, 0), raw[1] * g(0, 1)] } else { [raw[0] * g(0, 0); 2] };
                let wet = self.engine.process(input);
                self.bypass_mix += (bypass_target - self.bypass_mix).clamp(-bypass_step, bypass_step);
                for c in 0..channels {
                    let dry = self.dry[c].process(raw[c]);
                    let out = if self.engine.listen.is_some() { wet[c] } else { wet[c] * g(1, c) };
                    let mut y = out * (1.0 - self.bypass_mix) + dry * self.bypass_mix;
                    if audition == Some(Trigger::Sidechain) {
                        y = if has_side { sidechain[c.min(1)][i] } else { raw[c] };
                    }
                    io[c][i] = y;
                    self.shared.output_peak[c].fetch_max(y.abs(), Ordering::Relaxed);
                }
                if editor_open {
                    let mono = if channels > 1 { 0.5 * (io[0][i] + io[1][i]) } else { io[0][i] };
                    let _ = self.spectrum.push(mono);
                }
            }
            start += len;
        }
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

impl ClapPlugin for Kiln {
    const CLAP_ID: &'static str = "com.fantasticplugins.kiln";
    const CLAP_DESCRIPTION: Option<&'static str> = Some("Multiband distortion and saturation with tube, tape, amp, transformer and FX styles");
    const CLAP_MANUAL_URL: Option<&'static str> = None;
    const CLAP_SUPPORT_URL: Option<&'static str> = None;
    const CLAP_FEATURES: &'static [ClapFeature] = &[ClapFeature::AudioEffect, ClapFeature::Distortion, ClapFeature::Stereo, ClapFeature::Mono];
}

impl Vst3Plugin for Kiln {
    const VST3_CLASS_ID: [u8; 16] = *b"FantasticKiln001";
    const VST3_SUBCATEGORIES: &'static [Vst3SubCategory] = &[Vst3SubCategory::Fx, Vst3SubCategory::Distortion];
}

nice_export_clap!(Kiln);
nice_export_vst3!(Kiln);
