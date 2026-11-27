//! B-Max3 by Breakers Audio: a five-band mastering peak maximizer. Linear-phase crossovers split
//! the program into five bands, and one central limiter decides how far each band is turned
//! down so that their sum stays under the threshold: loud bands give way while the rest of the
//! spectrum keeps its level. Per band Gain, Priority and Release, Separation and the release
//! behavior shape how the reduction is shared; Profiles set them all at once. A requantizer
//! with dither and noise shaping prepares the final word length.

mod editor;
mod factory;
mod params;

use atomic_float::AtomicF32;
use breakers_dsp::maximizer::Requantizer;
use breakers_dsp::multimax::{MultiMax, BANDS};
use nice_plug::prelude::*;
use nice_plug_egui::{EguiEditorState, RepaintNotifier};
use params::BMax3Params;
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::Arc;

/// The product line this plugin belongs to (its badge is printed on the faceplate).
pub const SERIES: breakers_kit::Series = breakers_kit::series::CORE;

/// State shared between the audio thread and the editor.
pub struct Shared {
    /// Peaks (linear) and reductions (dB) since the editor last read them.
    pub input_peak: [AtomicF32; 2],
    pub output_peak: [AtomicF32; 2],
    pub attenuation: AtomicF32,
    pub band_gr: [AtomicF32; BANDS],
    /// Per band peak going into the limiter, relative to the threshold (linear).
    pub band_level: [AtomicF32; BANDS],
    /// Soloed bands (bit per band), set by the editor while it's open.
    pub solo: AtomicU8,
    /// For drawing the crossover shapes.
    pub sample_rate: AtomicF32,
    pub repaint: RepaintNotifier,
}

pub struct BMax3 {
    params: Arc<BMax3Params>,
    shared: Arc<Shared>,
    editor_state: Arc<EguiEditorState>,
    engine: Box<MultiMax>,
    requantizers: [Requantizer; 2],
    /// The bypassed signal is delayed like the processed one.
    bypass_delay: [Vec<f32>; 2],
    bypass_pos: usize,
    sample_rate: f32,
    bypass_mix: f32,
    repaint_counter: usize,
    /// Debug builds only: replace the input with a loud drum and bass loop when
    /// `FP_TEST_SIGNAL` is set, so the standalone's dummy backend can exercise the meters.
    test_signal: bool,
    test_n: u64,
}

impl Default for BMax3 {
    fn default() -> Self {
        let params = Arc::new(BMax3Params::default());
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
        let engine = Box::new(MultiMax::new(48_000.0));
        let latency = engine.latency();
        Self {
            params,
            shared: Arc::new(Shared {
                input_peak: Default::default(),
                output_peak: Default::default(),
                attenuation: AtomicF32::new(0.0),
                band_gr: Default::default(),
                band_level: Default::default(),
                solo: AtomicU8::new(0),
                sample_rate: AtomicF32::new(48_000.0),
                repaint: RepaintNotifier::new(),
            }),
            editor_state: editor::default_state(),
            engine,
            requantizers: [Requantizer::new(0x4C33), Requantizer::new(0x0B3A)],
            bypass_delay: [vec![0.0; latency + 1], vec![0.0; latency + 1]],
            bypass_pos: 0,
            sample_rate: 48_000.0,
            bypass_mix: 0.0,
            repaint_counter: 0,
            test_signal: cfg!(debug_assertions) && std::env::var_os("FP_TEST_SIGNAL").is_some(),
            test_n: 0,
        }
    }
}

/// A mix peaking around -3 dBFS: kick, snare, bass and a pad.
fn test_sample(n: &mut u64, sample_rate: f32) -> [f32; 2] {
    let t = *n as f32 / sample_rate;
    *n += 1;
    let beat = (t * 2.0).fract();
    let kick = 0.45 * (-beat * 12.0).exp() * (std::f32::consts::TAU * 52.0 * t).sin();
    let noise = ((*n as f32 * 12.9898).sin() * 43758.547).rem_euclid(1.0) * 2.0 - 1.0;
    let snare = 0.3 * (-((t * 2.0 + 0.5).fract()) * 16.0).exp() * noise;
    let bass = 0.15 * (std::f32::consts::TAU * 82.4 * t).sin();
    let pad = 0.05 * (std::f32::consts::TAU * 440.0 * t).sin();
    [kick + snare + bass + pad, kick + 0.8 * snare + bass - pad]
}

impl BMax3 {
    fn update_settings(&mut self) {
        let p = &self.params;
        let s = &mut self.engine.settings;
        s.crossovers = p.crossovers();
        s.separation = p.separation.value() / 100.0;
        for k in 0..BANDS {
            s.priority[k] = p.band(k).priority.value();
            s.release[k] = p.band(k).release.value();
        }
        s.master_release = p.release.value();
        s.behavior = p.behavior.value().dsp();
        s.solo = if self.editor_state.is_open() { self.shared.solo.load(Ordering::Relaxed) } else { 0 };
    }
}

impl Plugin for BMax3 {
    const NAME: &'static str = "B-Max3";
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

    type Editor = nice_plug_egui::EguiEditor<editor::BMax3Editor>;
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
        self.shared.sample_rate.store(self.sample_rate, Ordering::Relaxed);
        self.engine = Box::new(MultiMax::new(self.sample_rate));
        self.update_settings();
        // Start with the crossovers as set, not the defaults faded into them
        self.engine.reset();
        let latency = self.engine.latency();
        self.bypass_delay = [vec![0.0; latency + 1], vec![0.0; latency + 1]];
        self.bypass_pos = 0;
        context.set_latency_samples(latency as u32);
        true
    }

    fn reset(&mut self) {
        self.update_settings();
        self.engine.reset();
        self.requantizers.iter_mut().for_each(Requantizer::reset);
        self.bypass_delay.iter_mut().for_each(|d| d.fill(0.0));
        self.bypass_mix = if self.params.bypass.value() { 1.0 } else { 0.0 };
    }

    fn process(&mut self, buffer: &mut Buffer, _aux: &mut AuxiliaryBuffers, _context: &mut impl ProcessContext<Self>) -> ProcessStatus {
        let num_samples = buffer.samples();
        let channels = buffer.channels().min(2);
        if num_samples == 0 || channels == 0 {
            return ProcessStatus::Normal;
        }
        self.update_settings();
        let p = self.params.clone();
        let bits = p.quantize.value().bits();
        let dither = p.dither.value().dsp();
        let shaping = p.shaping.value().dsp();
        let bypass_target = if p.bypass.value() { 1.0 } else { 0.0 };
        let bypass_step = 1.0 / (0.01 * self.sample_rate);
        let mut in_peak = [0.0f32; 2];
        let mut out_peak = [0.0f32; 2];
        let mut max_att = 0.0f32;
        let mut band_gr = [0.0f32; BANDS];
        let mut band_level = [0.0f32; BANDS];
        let io = buffer.as_slice();
        for i in 0..num_samples {
            {
                let s = &mut self.engine.settings;
                s.threshold = p.threshold.smoothed.next();
                s.ceiling = p.ceiling.smoothed.next();
                for k in 0..BANDS {
                    s.gain[k] = p.band(k).gain.smoothed.next();
                }
            }
            let mut x = [io[0][i], io[channels - 1][i]];
            if self.test_signal {
                x = test_sample(&mut self.test_n, self.sample_rate);
            }
            let limited = self.engine.process(x);
            let m = &self.engine.meter;
            max_att = max_att.max(m.attenuation);
            for k in 0..BANDS {
                band_gr[k] = band_gr[k].max(m.band_gr[k]);
                band_level[k] = band_level[k].max(m.band_level[k]);
            }
            // The dry signal, delayed like the processed one
            let len = self.bypass_delay[0].len();
            let read = (self.bypass_pos + 1) % len;
            let dry = [self.bypass_delay[0][read], self.bypass_delay[1][read]];
            self.bypass_delay[0][self.bypass_pos] = x[0];
            self.bypass_delay[1][self.bypass_pos] = x[1];
            self.bypass_pos = read;
            self.bypass_mix += (bypass_target - self.bypass_mix).clamp(-bypass_step, bypass_step);
            for c in 0..channels {
                in_peak[c] = in_peak[c].max(x[c].abs());
                // Requantizing is the very last step
                let wet = self.requantizers[c].process(limited[c], bits, dither, shaping);
                let y = if self.bypass_mix <= 0.0 { wet } else { wet * (1.0 - self.bypass_mix) + dry[c] * self.bypass_mix };
                io[c][i] = y;
                out_peak[c] = out_peak[c].max(y.abs());
            }
        }

        if self.editor_state.is_open() {
            let s = &self.shared;
            let bypassed = p.bypass.value();
            for c in 0..2 {
                let k = c.min(channels - 1);
                s.input_peak[c].fetch_max(in_peak[k], Ordering::Relaxed);
                s.output_peak[c].fetch_max(out_peak[k], Ordering::Relaxed);
            }
            s.attenuation.fetch_max(if bypassed { 0.0 } else { max_att }, Ordering::Relaxed);
            for k in 0..BANDS {
                s.band_gr[k].fetch_max(if bypassed { 0.0 } else { band_gr[k] }, Ordering::Relaxed);
                s.band_level[k].fetch_max(band_level[k], Ordering::Relaxed);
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

impl ClapPlugin for BMax3 {
    const CLAP_ID: &'static str = "com.breakersaudio.b-max3";
    const CLAP_DESCRIPTION: Option<&'static str> = Some("Five-band mastering peak maximizer: linear-phase bands under one central limiter, dither and noise shaping");
    const CLAP_MANUAL_URL: Option<&'static str> = None;
    const CLAP_SUPPORT_URL: Option<&'static str> = None;
    const CLAP_FEATURES: &'static [ClapFeature] = &[ClapFeature::AudioEffect, ClapFeature::Limiter, ClapFeature::Mastering, ClapFeature::Stereo, ClapFeature::Mono];
}

impl Vst3Plugin for BMax3 {
    const VST3_CLASS_ID: [u8; 16] = *b"BreakersBMax3001";
    const VST3_SUBCATEGORIES: &'static [Vst3SubCategory] = &[Vst3SubCategory::Fx, Vst3SubCategory::Dynamics, Vst3SubCategory::Mastering];
}

nice_export_clap!(BMax3);
nice_export_vst3!(BMax3);
