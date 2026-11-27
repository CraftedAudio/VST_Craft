//! B-Double by Breakers Audio: a pitch doubler. Up to six voices, each a copy of the input
//! detuned without changing its length, delayed, leveled and panned, with pitch modulation, an
//! octave-down switch and feedback; shelves color the voices, and the direct signal can be
//! aligned with them. Mono, mono-to-stereo and stereo.

mod editor;
mod factory;
mod params;

use atomic_float::AtomicF32;
use breakers_dsp::doubler::{Doubler, DoublerMeters, VOICES};
use craft_dsp::dsp::DelayLine;
use nice_plug::prelude::*;
use nice_plug_egui::{EguiEditorState, RepaintNotifier};
use params::BDoubleParams;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

/// The product line this plugin belongs to (its badge is printed on the faceplate).
pub const SERIES: breakers_kit::Series = breakers_kit::series::CORE;

/// Settings are refreshed this often (samples).
const CHUNK: usize = 32;

/// State shared between the audio thread and the editor.
pub struct Shared {
    /// Output peaks since the editor last read them, linear.
    pub output_peak: [AtomicF32; 2],
    /// Set when the output reaches 0 dBFS; the editor clears it.
    pub clipped: AtomicBool,
    /// Each voice's current pitch (cents, with modulation and the octave).
    pub cents: [AtomicF32; VOICES],
    /// Whether the plugin runs with a mono input, and a mono output.
    pub mono_in: AtomicBool,
    pub mono_out: AtomicBool,
    pub sample_rate: AtomicF32,
    pub latency: AtomicF32,
    pub repaint: RepaintNotifier,
}

pub struct BDouble {
    params: Arc<BDoubleParams>,
    shared: Arc<Shared>,
    editor_state: Arc<EguiEditorState>,
    doubler: Doubler,
    sample_rate: f32,
    channels_in: usize,
    stereo_out: bool,
    latency: usize,
    /// The bypassed signal, delayed like the processed one.
    dry: [DelayLine; 2],
    bypass_mix: f32,
    mod_reset: bool,
    repaint_counter: usize,
    /// Debug builds only: replace the input with a sung phrase when `FP_TEST_SIGNAL` is set.
    test_signal: bool,
    test_n: u64,
    test_phase: f32,
}

impl Default for BDouble {
    fn default() -> Self {
        let params = Arc::new(BDoubleParams::default());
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
        let capacity = Doubler::latency_for(breakers_dsp::doubler::Range::Hz20, true, 192_000.0) + 1;
        Self {
            params,
            shared: Arc::new(Shared {
                output_peak: [AtomicF32::new(0.0), AtomicF32::new(0.0)],
                clipped: AtomicBool::new(false),
                cents: std::array::from_fn(|_| AtomicF32::new(0.0)),
                mono_in: false.into(),
                mono_out: false.into(),
                sample_rate: AtomicF32::new(48_000.0),
                latency: AtomicF32::new(0.0),
                repaint: RepaintNotifier::new(),
            }),
            editor_state: editor::default_state(),
            doubler: Doubler::new(48_000.0),
            sample_rate: 48_000.0,
            channels_in: 2,
            stereo_out: true,
            latency: 0,
            dry: [DelayLine::new(capacity), DelayLine::new(capacity)],
            bypass_mix: 0.0,
            mod_reset: false,
            repaint_counter: 0,
            test_signal: cfg!(debug_assertions) && std::env::var_os("FP_TEST_SIGNAL").is_some(),
            test_n: 0,
            test_phase: 0.0,
        }
    }
}

/// A sung phrase at 120 BPM: a buzzy voice with two formants and a note per beat.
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

impl BDouble {
    fn set_latency(&mut self, latency: usize) {
        self.latency = latency;
        self.dry.iter_mut().for_each(|d| d.set_delay(latency));
        self.shared.latency.store(latency as f32 / self.sample_rate * 1000.0, Ordering::Relaxed);
    }
}

impl Plugin for BDouble {
    const NAME: &'static str = "B-Double";
    const VENDOR: &'static str = breakers_kit::SUITE.vendor;
    const URL: &'static str = breakers_kit::SUITE.url;
    const EMAIL: &'static str = breakers_kit::SUITE.email;
    const VERSION: &'static str = env!("CARGO_PKG_VERSION");

    const AUDIO_IO_LAYOUTS: &'static [AudioIOLayout] = &[
        AudioIOLayout {
            main_input_channels: NonZeroU32::new(2),
            main_output_channels: NonZeroU32::new(2),
            ..AudioIOLayout::const_default()
        },
        AudioIOLayout {
            main_input_channels: NonZeroU32::new(1),
            main_output_channels: NonZeroU32::new(2),
            ..AudioIOLayout::const_default()
        },
        AudioIOLayout {
            main_input_channels: NonZeroU32::new(1),
            main_output_channels: NonZeroU32::new(1),
            ..AudioIOLayout::const_default()
        },
    ];

    type Editor = nice_plug_egui::EguiEditor<editor::BDoubleEditor>;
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
        self.channels_in = layout.main_input_channels.map_or(2, |c| c.get() as usize).min(2);
        self.stereo_out = layout.main_output_channels.map_or(2, |c| c.get()) >= 2;
        self.shared.mono_in.store(self.channels_in == 1, Ordering::Relaxed);
        self.shared.mono_out.store(!self.stereo_out, Ordering::Relaxed);
        self.shared.sample_rate.store(self.sample_rate, Ordering::Relaxed);
        self.doubler = Doubler::new(self.sample_rate);
        self.doubler.set(&self.params.settings());
        self.doubler.snap();
        let latency = self.doubler.latency();
        self.set_latency(latency);
        context.set_latency_samples(latency as u32);
        true
    }

    fn reset(&mut self) {
        self.doubler.reset();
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
        // Mod Reset restarts the modulators when it goes on
        let reset = p.mod_reset.value();
        if reset && !self.mod_reset {
            self.doubler.reset_modulation();
        }
        self.mod_reset = reset;

        let bypass_target = if p.bypass.value() { 1.0 } else { 0.0 };
        let bypass_step = 1.0 / (0.01 * self.sample_rate);
        let mut meters = DoublerMeters::default();
        let io = buffer.as_slice();
        let channels_in = self.channels_in.min(channels);
        let stereo_out = self.stereo_out && channels > 1;
        let mut start = 0;
        while start < num_samples {
            let n = CHUNK.min(num_samples - start);
            let latency = self.doubler.set(&p.settings());
            if latency != self.latency {
                self.set_latency(latency);
                context.set_latency_samples(latency as u32);
            }
            for i in start..start + n {
                let mut x = [io[0][i], io[channels_in.max(1) - 1][i]];
                if self.test_signal {
                    x = [test_sample(&mut self.test_n, &mut self.test_phase, self.sample_rate); 2];
                }
                let y = self.doubler.process(x, channels_in, stereo_out, &mut meters);
                let dry = [self.dry[0].process(x[0]), self.dry[1].process(x[1])];
                self.bypass_mix += (bypass_target - self.bypass_mix).clamp(-bypass_step, bypass_step);
                for c in 0..channels {
                    io[c][i] = y[c] * (1.0 - self.bypass_mix) + dry[c] * self.bypass_mix;
                }
            }
            start += n;
        }

        if self.editor_state.is_open() {
            let s = &self.shared;
            let r = Ordering::Relaxed;
            let wet = 1.0 - self.bypass_mix;
            for c in 0..2 {
                s.output_peak[c].fetch_max(meters.output[c] * wet, r);
            }
            if meters.output.iter().any(|v| v * wet >= 1.0) {
                s.clipped.store(true, r);
            }
            for (k, cents) in meters.cents.iter().enumerate() {
                s.cents[k].store(*cents, r);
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

impl ClapPlugin for BDouble {
    const CLAP_ID: &'static str = "com.breakersaudio.b-double";
    const CLAP_DESCRIPTION: Option<&'static str> = Some("Six-voice detuner for doubling: detuned, delayed and panned voices with modulation, octave, feedback and shelving EQ");
    const CLAP_MANUAL_URL: Option<&'static str> = None;
    const CLAP_SUPPORT_URL: Option<&'static str> = None;
    const CLAP_FEATURES: &'static [ClapFeature] = &[ClapFeature::AudioEffect, ClapFeature::PitchShifter, ClapFeature::Chorus, ClapFeature::Delay, ClapFeature::Stereo, ClapFeature::Mono];
}

impl Vst3Plugin for BDouble {
    const VST3_CLASS_ID: [u8; 16] = *b"BreakersBDouble1";
    const VST3_SUBCATEGORIES: &'static [Vst3SubCategory] = &[Vst3SubCategory::Fx, Vst3SubCategory::PitchShift, Vst3SubCategory::Modulation];
}

nice_export_clap!(BDouble);
nice_export_vst3!(BDouble);
