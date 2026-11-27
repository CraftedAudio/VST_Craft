//! G-Tube2 by Breakers Audio: a dual-stage tube saturator. Beauty adds mostly even harmonics,
//! Beast mostly odd ones (two tube types); Sensitivity (compensated at the output), Bass Relief,
//! a transformer, pre and post high-frequency shelves, Mix and Out, a THD meter and up to 8x
//! oversampling. Mono and stereo.

mod editor;
mod factory;
mod params;

use atomic_float::AtomicF32;
use breakers_dsp::tubes::{Tubes, TubesMeters, TubesSettings};
use nice_plug::prelude::*;
use nice_plug_egui::{EguiEditorState, RepaintNotifier};
use params::{GTube2Params, TubeType};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::Arc;

/// The product line this plugin belongs to (its badge is printed on the faceplate).
pub const SERIES: breakers_kit::Series = breakers_kit::series::GUILD;

/// Settings are updated (and smoothed values read) once per this many samples.
const CHUNK: usize = 32;

/// State shared between the audio thread and the editor.
pub struct Shared {
    /// Peak level into the tubes since the editor last read it, linear.
    pub input_peak: AtomicF32,
    /// The latest distortion reading (0.01 = 1 %).
    pub thd: AtomicF32,
    /// The oversampling factor in use (lower than asked for at high sample rates).
    pub factor: AtomicU32,
    pub sample_rate: AtomicF32,
    pub repaint: RepaintNotifier,
}

pub struct GTube2 {
    params: Arc<GTube2Params>,
    shared: Arc<Shared>,
    editor_state: Arc<EguiEditorState>,
    tubes: Tubes,
    sample_rate: f32,
    latency: usize,
    bypass_mix: f32,
    repaint_counter: usize,
    /// Debug builds only: replace the input with a riff when `FP_TEST_SIGNAL` is set, so the
    /// standalone's dummy backend can exercise the meters.
    test_signal: bool,
    test_n: u64,
}

impl Default for GTube2 {
    fn default() -> Self {
        let params = Arc::new(GTube2Params::default());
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
        Self {
            params,
            shared: Arc::new(Shared {
                input_peak: AtomicF32::new(0.0),
                thd: AtomicF32::new(0.0),
                factor: AtomicU32::new(2),
                sample_rate: AtomicF32::new(48_000.0),
                repaint: RepaintNotifier::new(),
            }),
            editor_state: editor::default_state(),
            tubes: Tubes::new(48_000.0),
            sample_rate: 48_000.0,
            latency: 0,
            bypass_mix: 0.0,
            repaint_counter: 0,
            test_signal: cfg!(debug_assertions) && std::env::var_os("FP_TEST_SIGNAL").is_some(),
            test_n: 0,
        }
    }
}

/// A picked bass-and-guitar riff at 120 BPM: plucked notes with a fast attack and a decay, a
/// fifth above each, and a kick on the beat.
fn test_sample(n: &mut u64, sample_rate: f32) -> [f32; 2] {
    use std::f32::consts::TAU;
    let t = *n as f32 / sample_rate;
    *n += 1;
    let eighth = t % 0.25;
    let note = [82.4, 82.4, 98.0, 110.0, 82.4, 123.5, 110.0, 98.0][(t / 0.25) as usize % 8];
    let pluck = (eighth * 400.0).min(1.0) * (-eighth * 9.0).exp();
    let string = |f: f32| (1..6).map(|h| (TAU * f * h as f32 * t).sin() / h as f32).sum::<f32>();
    let riff = 0.22 * pluck * (string(note) + 0.6 * string(note * 1.5));
    let beat = t % 0.5;
    let kick = 0.4 * (-beat * 18.0).exp() * (TAU * (50.0 + 60.0 * (-beat * 40.0).exp()) * beat).sin();
    [riff + kick, 0.9 * riff + kick]
}

fn settings(p: &GTube2Params, n: u32) -> TubesSettings {
    let f = |x: &FloatParam| x.smoothed.next_step(n);
    TubesSettings {
        sensitivity_db: f(&p.sensitivity),
        beauty: f(&p.beauty),
        beast: f(&p.beast),
        type_b: p.tube_type.value() == TubeType::B,
        bass_relief: f(&p.bass_relief),
        transformer: p.transformer.value(),
        tone_pre_db: f(&p.tone_pre),
        tone_post_db: f(&p.tone_post),
        mix: f(&p.mix),
        out_db: f(&p.out),
        upsample: p.upsample.value().stages(),
    }
}

impl Plugin for GTube2 {
    const NAME: &'static str = "G-Tube2";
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
            main_output_channels: NonZeroU32::new(1),
            ..AudioIOLayout::const_default()
        },
    ];

    type Editor = nice_plug_egui::EguiEditor<editor::GTube2Editor>;
    type SysExMessage = ();
    type BackgroundTask = ();

    fn params(&self) -> Arc<dyn Params> {
        self.params.clone()
    }

    fn editor(&mut self, _async_executor: AsyncExecutor<Self>) -> Option<Self::Editor> {
        editor::create(self.params.clone(), self.shared.clone(), craft_gui::window::remember(&self.editor_state, &self.params.window, factory::PLUGIN))
    }

    fn activate(&mut self, _layout: &AudioIOLayout, buffer_config: &BufferConfig, context: &mut impl ActivateContext<Self>) -> bool {
        self.sample_rate = buffer_config.sample_rate;
        self.tubes = Tubes::new(self.sample_rate);
        self.latency = self.tubes.set(&settings(&self.params, 0));
        context.set_latency_samples(self.latency as u32);
        self.shared.factor.store(self.tubes.factor() as u32, Ordering::Relaxed);
        self.shared.sample_rate.store(self.sample_rate, Ordering::Relaxed);
        true
    }

    fn reset(&mut self) {
        self.tubes.reset();
        self.bypass_mix = if self.params.bypass.value() { 1.0 } else { 0.0 };
    }

    fn process(&mut self, buffer: &mut Buffer, _aux: &mut AuxiliaryBuffers, context: &mut impl ProcessContext<Self>) -> ProcessStatus {
        let num_samples = buffer.samples();
        let channels = buffer.channels().min(2);
        if num_samples == 0 || channels == 0 {
            return ProcessStatus::Normal;
        }
        let p = self.params.clone();
        let bypass_target = if p.bypass.value() { 1.0 } else { 0.0 };
        let bypass_step = 1.0 / (0.01 * self.sample_rate);
        let mut meters = TubesMeters::default();
        let io = buffer.as_slice();
        let mut start = 0;
        while start < num_samples {
            let n = CHUNK.min(num_samples - start);
            let latency = self.tubes.set(&settings(&p, n as u32));
            if latency != self.latency {
                self.latency = latency;
                context.set_latency_samples(latency as u32);
                self.shared.factor.store(self.tubes.factor() as u32, Ordering::Relaxed);
            }
            for i in start..start + n {
                let mut x = [io[0][i], io[channels - 1][i]];
                if self.test_signal {
                    x = test_sample(&mut self.test_n, self.sample_rate);
                }
                let y = self.tubes.process(x, channels, &mut meters);
                // Bypass crossfades to the dry signal, delayed like the processed one
                let dry = self.tubes.last_dry();
                self.bypass_mix += (bypass_target - self.bypass_mix).clamp(-bypass_step, bypass_step);
                for c in 0..channels {
                    io[c][i] = y[c] * (1.0 - self.bypass_mix) + dry[c] * self.bypass_mix;
                }
            }
            start += n;
        }

        if self.editor_state.is_open() {
            let s = &self.shared;
            s.input_peak.fetch_max(meters.input, Ordering::Relaxed);
            s.thd.store(if p.bypass.value() { 0.0 } else { self.tubes.thd() }, Ordering::Relaxed);
            self.repaint_counter += num_samples;
            if self.repaint_counter as f32 > self.sample_rate / 60.0 {
                self.repaint_counter = 0;
                s.repaint.request_repaint();
            }
        }
        ProcessStatus::Normal
    }
}

impl ClapPlugin for GTube2 {
    const CLAP_ID: &'static str = "com.breakersaudio.g-tube2";
    const CLAP_DESCRIPTION: Option<&'static str> = Some("Dual-stage tube saturator: even-harmonic Beauty and odd-harmonic Beast stages, transformer, bass relief and tone shelves");
    const CLAP_MANUAL_URL: Option<&'static str> = None;
    const CLAP_SUPPORT_URL: Option<&'static str> = None;
    const CLAP_FEATURES: &'static [ClapFeature] = &[ClapFeature::AudioEffect, ClapFeature::Distortion, ClapFeature::Stereo, ClapFeature::Mono];
}

impl Vst3Plugin for GTube2 {
    const VST3_CLASS_ID: [u8; 16] = *b"BreakersGTube201";
    const VST3_SUBCATEGORIES: &'static [Vst3SubCategory] = &[Vst3SubCategory::Fx, Vst3SubCategory::Distortion];
}

nice_export_clap!(GTube2);
nice_export_vst3!(GTube2);
