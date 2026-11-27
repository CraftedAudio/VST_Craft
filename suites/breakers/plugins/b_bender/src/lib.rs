//! B-Bender by Breakers Audio: a vocal pitch and formant shifter. Pitch moves the notes without
//! changing the voice's character or timing; Formant changes the character (the apparent size
//! of the singer) without changing the notes; Flatten holds the voice on one note. Two LFO /
//! step-sequencer modulators and two that follow the voice (amplitude and pitch) can move every
//! control. Live mode has no latency; HQ looks ahead for cleaner shifts.

mod editor;
pub mod engine;
mod factory;
pub mod modulation;
mod params;
pub mod shapes;

use atomic_float::AtomicF32;
use craft_dsp::dsp::DelayLine;
use engine::{Engine, Settings};
use modulation::{LfoSettings, ModSettings, Slot};
use nice_plug::prelude::*;
use nice_plug_egui::{EguiEditorState, RepaintNotifier};
use params::{BBenderParams, Dest, LfoParams, Quality, Span, DESTS, DEST_COUNT, LFOS, MOD_SLOTS, SYNC_NOTES};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

/// The product line this plugin belongs to (its badge is printed on the faceplate).
pub const SERIES: breakers_kit::Series = breakers_kit::series::CORE;

/// Settings are refreshed this often (samples).
const CHUNK: usize = 64;
const DEFAULT_BPM: f32 = 120.0;

/// State shared between the audio thread and the editor.
pub struct Shared {
    /// The modulators' current values: M1, M2, AM, PT.
    pub mod_values: [AtomicF32; 4],
    /// M1's and M2's cycle positions.
    pub lfo_pos: [AtomicF32; LFOS],
    /// Each control's modulated position (normalized), NaN when not modulated.
    pub live: [AtomicF32; DEST_COUNT],
    /// The latency in effect (ms).
    pub latency_ms: AtomicF32,
    pub mono: AtomicBool,
    pub repaint: RepaintNotifier,
}

pub(crate) fn lfo_settings(l: &LfoParams) -> LfoSettings {
    LfoSettings {
        kind: l.kind.value(),
        shape: l.shape.value(),
        trigger: l.trigger.value(),
        steps: l.steps.value() as usize,
        seq: std::array::from_fn(|k| l.seq[k].step.value() as f32),
        drawn: std::array::from_fn(|k| l.points[k].point.value()),
        smooth_s: l.smooth.value() * 0.001,
        ..LfoSettings::default()
    }
}

fn settings(p: &BBenderParams) -> Settings {
    let mut norm = [0.0; DEST_COUNT];
    for d in DESTS {
        norm[d.index()] = p.dest_param(d).unmodulated_normalized_value();
    }
    let sync = std::array::from_fn(|i| p.lfo(i).sync.value());
    for (i, synced) in sync.iter().enumerate() {
        if *synced {
            // A synced rate is modulated along the note values
            norm[Dest::lfo(i)[0].index()] = p.lfo(i).note.value() as f32 / (SYNC_NOTES.len() - 1) as f32;
        }
    }
    let slots = DESTS.map(|d| {
        let m = p.mods(d);
        std::array::from_fn::<Slot, MOD_SLOTS, _>(|k| Slot { source: m.slots[k].src.value(), depth: m.slots[k].amt.value() / 100.0 })
    });
    Settings {
        hq: p.quality.value() == Quality::Hq,
        flatten: p.flatten.value(),
        flat_note: p.flat_note.value(),
        norm,
        spans: DESTS.map(Span::of),
        slots,
        mods: ModSettings {
            lfo: std::array::from_fn(|i| lfo_settings(p.lfo(i))),
            pt_smooth_s: p.pt_smooth.value() * 0.001,
            pt_offset: p.pt_offset.value(),
            ..ModSettings::default()
        },
        sync,
    }
}

pub struct BBender {
    params: Arc<BBenderParams>,
    shared: Arc<Shared>,
    editor_state: Arc<EguiEditorState>,
    engine: Engine,
    sample_rate: f32,
    latency: usize,
    /// The input, delayed like the shifted voice, for the dry share of the mix and bypass.
    dry: [DelayLine; 2],
    bypass_mix: f32,
    repaint_counter: usize,
    /// Debug builds only: replace the input with a sung phrase when `FP_TEST_SIGNAL` is set.
    test_signal: bool,
    test_n: u64,
    test_phase: f32,
}

impl Default for BBender {
    fn default() -> Self {
        let params = Arc::new(BBenderParams::default());
        craft_gui::presets::load_default_at_startup(params.as_ref(), factory::PLUGIN, factory::NOT_IN_PRESETS);
        // Debug builds only: start with a factory preset (by name), for screenshots
        if let (true, Some(name)) = (cfg!(debug_assertions), std::env::var_os("FP_PRESET")) {
            if let Some(f) = factory::FACTORY.iter().find(|f| std::ffi::OsStr::new(f.name) == name) {
                let map: std::collections::HashMap<String, ParamPtr> = params.param_map().into_iter().map(|(id, p, _)| (id, p)).collect();
                for (id, v) in f.values {
                    let p = map[*id];
                    // SAFETY: nothing else uses the parameters while the plugin is being constructed
                    unsafe {
                        let norm = match v {
                            craft_gui::presets::Val::F(x) => p.preview_normalized(*x),
                            craft_gui::presets::Val::B(b) => *b as u8 as f32,
                            craft_gui::presets::Val::E(e) => p.string_to_normalized_value(e).unwrap_or(0.0),
                        };
                        p._internal_set_normalized_value(norm);
                    }
                }
            }
        }
        let capacity = Engine::latency_for(true, 192_000.0) + 1;
        Self {
            params,
            shared: Arc::new(Shared {
                mod_values: std::array::from_fn(|_| AtomicF32::new(0.0)),
                lfo_pos: std::array::from_fn(|_| AtomicF32::new(0.0)),
                live: std::array::from_fn(|_| AtomicF32::new(f32::NAN)),
                latency_ms: AtomicF32::new(0.0),
                mono: false.into(),
                repaint: RepaintNotifier::new(),
            }),
            editor_state: editor::default_state(),
            engine: Engine::new(48_000.0),
            sample_rate: 48_000.0,
            latency: 0,
            dry: [DelayLine::new(capacity), DelayLine::new(capacity)],
            bypass_mix: 0.0,
            repaint_counter: 0,
            test_signal: cfg!(debug_assertions) && std::env::var_os("FP_TEST_SIGNAL").is_some(),
            test_n: 0,
            test_phase: 0.0,
        }
    }
}

/// A sung phrase at 120 BPM: a buzzy voice with two formants, a note per beat and a little
/// vibrato.
fn test_sample(n: &mut u64, phase: &mut f32, sample_rate: f32) -> f32 {
    use std::f32::consts::TAU;
    let t = *n as f32 / sample_rate;
    *n += 1;
    let beat = t % 0.5;
    let index = (t / 0.5) as usize % 8;
    let note = [196.0, 220.0, 246.9, 293.7, 329.6, 293.7, 246.9, 220.0][index];
    let vibrato = 1.0 + 0.005 * (TAU * 5.5 * t).sin();
    *phase = (*phase + note * vibrato / sample_rate) % 1.0;
    let saw = 2.0 * *phase - 1.0;
    let voice = 0.6 * saw + 0.25 * (TAU * 700.0 * t).sin() * saw.abs() + 0.15 * (TAU * 1200.0 * t).sin() * saw.abs();
    let envelope = if index == 7 { 0.0 } else { (beat * 30.0).min(1.0) * (1.0 - (beat - 0.4).max(0.0) * 10.0).max(0.0) };
    0.3 * voice * envelope
}

impl BBender {
    fn set_latency(&mut self, latency: usize) {
        self.latency = latency;
        self.dry.iter_mut().for_each(|d| d.set_delay(latency));
        self.shared.latency_ms.store(latency as f32 / self.sample_rate * 1000.0, Ordering::Relaxed);
    }
}

impl Plugin for BBender {
    const NAME: &'static str = "B-Bender";
    const VENDOR: &'static str = breakers_kit::SUITE.vendor;
    const URL: &'static str = breakers_kit::SUITE.url;
    const EMAIL: &'static str = breakers_kit::SUITE.email;
    const VERSION: &'static str = env!("CARGO_PKG_VERSION");

    const AUDIO_IO_LAYOUTS: &'static [AudioIOLayout] = &[
        AudioIOLayout {
            main_input_channels: NonZeroU32::new(1),
            main_output_channels: NonZeroU32::new(1),
            ..AudioIOLayout::const_default()
        },
        AudioIOLayout {
            main_input_channels: NonZeroU32::new(2),
            main_output_channels: NonZeroU32::new(2),
            ..AudioIOLayout::const_default()
        },
    ];

    type Editor = nice_plug_egui::EguiEditor<editor::BBenderEditor>;
    type SysExMessage = ();
    type BackgroundTask = ();

    fn params(&self) -> Arc<dyn Params> {
        self.params.clone()
    }

    fn editor(&mut self, _async_executor: AsyncExecutor<Self>) -> Option<Self::Editor> {
        editor::create(self.params.clone(), self.shared.clone(), craft_gui::window::remember(&self.editor_state, &self.params.window, factory::PLUGIN))
    }

    fn activate(&mut self, layout: &AudioIOLayout, buffer_config: &BufferConfig, context: &mut impl ActivateContext<Self>) -> bool {
        self.sample_rate = buffer_config.sample_rate;
        self.shared.mono.store(layout.main_input_channels.map_or(2, |c| c.get()) < 2, Ordering::Relaxed);
        self.engine = Engine::new(self.sample_rate);
        self.engine.set(&settings(&self.params));
        self.engine.reset();
        let latency = self.engine.latency();
        self.set_latency(latency);
        context.set_latency_samples(latency as u32);
        true
    }

    fn reset(&mut self) {
        self.engine.reset();
        self.dry.iter_mut().for_each(DelayLine::reset);
        self.bypass_mix = if self.params.bypass.value() { 1.0 } else { 0.0 };
    }

    fn process(&mut self, buffer: &mut Buffer, _aux: &mut AuxiliaryBuffers, context: &mut impl ProcessContext<Self>) -> ProcessStatus {
        let num_samples = buffer.samples();
        let channels = buffer.channels().min(2);
        if num_samples == 0 || channels == 0 {
            return ProcessStatus::Normal;
        }
        let p = self.params.clone();
        let transport = context.transport();
        let bpm = transport.tempo.map_or(DEFAULT_BPM, |t| t as f32);
        let beats = if transport.playing { transport.pos_beats() } else { None };
        self.engine.set_transport(beats, bpm);

        let bypass_target = if p.bypass.value() { 1.0 } else { 0.0 };
        let bypass_step = 1.0 / (0.01 * self.sample_rate);
        let io = buffer.as_slice();
        let mut start = 0;
        while start < num_samples {
            let n = CHUNK.min(num_samples - start);
            let latency = self.engine.set(&settings(&p));
            if latency != self.latency {
                self.set_latency(latency);
                context.set_latency_samples(latency as u32);
            }
            for i in start..start + n {
                let mut x = [io[0][i], io[channels - 1][i]];
                if self.test_signal {
                    x = [test_sample(&mut self.test_n, &mut self.test_phase, self.sample_rate); 2];
                }
                let voice = if channels > 1 { 0.5 * (x[0] + x[1]) } else { x[0] };
                let wet = self.engine.process(voice);
                let (mix, dry_gain) = (self.engine.mix(), self.engine.dry_gain());
                self.bypass_mix += (bypass_target - self.bypass_mix).clamp(-bypass_step, bypass_step);
                for c in 0..channels {
                    let dry = self.dry[c].process(x[c]);
                    let y = dry * (1.0 - mix) * dry_gain + wet * mix;
                    io[c][i] = y * (1.0 - self.bypass_mix) + dry * self.bypass_mix;
                }
            }
            start += n;
        }

        if self.editor_state.is_open() {
            let s = &self.shared;
            let r = Ordering::Relaxed;
            let m = &self.engine.mods;
            for (k, v) in [m.lfo_out[0], m.lfo_out[1], m.am_out, m.pt_out].into_iter().enumerate() {
                s.mod_values[k].store(v, r);
            }
            for (k, u) in self.engine.lfo_positions().into_iter().enumerate() {
                s.lfo_pos[k].store(u, r);
            }
            for (k, v) in self.engine.live_norm.iter().enumerate() {
                s.live[k].store(*v, r);
            }
            self.repaint_counter += num_samples;
            if self.repaint_counter as f32 > self.sample_rate / 60.0 {
                self.repaint_counter = 0;
                s.repaint.request_repaint();
            }
        }
        ProcessStatus::Normal
    }
}

impl ClapPlugin for BBender {
    const CLAP_ID: &'static str = "com.breakersaudio.b-bender";
    const CLAP_DESCRIPTION: Option<&'static str> = Some("Vocal pitch and formant shifter with flatten, LFO/sequencer and voice-following modulators");
    const CLAP_MANUAL_URL: Option<&'static str> = None;
    const CLAP_SUPPORT_URL: Option<&'static str> = None;
    const CLAP_FEATURES: &'static [ClapFeature] = &[ClapFeature::AudioEffect, ClapFeature::PitchShifter, ClapFeature::Mono, ClapFeature::Stereo];
}

impl Vst3Plugin for BBender {
    const VST3_CLASS_ID: [u8; 16] = *b"BreakersBBender1";
    const VST3_SUBCATEGORIES: &'static [Vst3SubCategory] = &[Vst3SubCategory::Fx, Vst3SubCategory::PitchShift];
}

nice_export_clap!(BBender);
nice_export_vst3!(BBender);
