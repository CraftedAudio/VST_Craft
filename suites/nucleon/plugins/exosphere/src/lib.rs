//! Exosphere by Nucleon Audio: a complete mastering suite of twenty modules in a free chain,
//! with a mastering navigator, source focus, referencing, a codec monitor and dither.

mod editor;
mod engine;
mod factory;
mod module_factory;
mod modules;
mod navigator;
mod params;
mod reference;
mod shared;

use engine::Engine;
use nice_plug::prelude::*;
use nice_plug_egui::EguiEditorState;
use nucleon_dsp::util::MAX_BLOCK;
use params::ExosphereParams;
use shared::{Producers, Shared};
use std::sync::atomic::Ordering;
use std::sync::Arc;

pub struct Exosphere {
    params: Arc<ExosphereParams>,
    shared: Arc<Shared>,
    editor_state: Arc<EguiEditorState>,
    producers: Producers,
    engine: Box<Engine>,
    sample_rate: f32,
    latency: usize,
    repaint_counter: usize,

    /// Debug builds only: replace the input with a synthetic mix when `FP_TEST_SIGNAL` is set,
    /// so the standalone's dummy backend can exercise the modules and meters.
    test_signal: bool,
    test_n: u64,
}

impl Default for Exosphere {
    fn default() -> Self {
        let (producers, streams) = shared::streams();
        let params = Arc::new(ExosphereParams::default());
        // New instances start from the user's "Default Setting" preset; a host restoring a
        // saved project overrides this afterwards
        craft_gui::presets::load_default_at_startup(params.as_ref(), factory::PLUGIN, factory::NOT_IN_PRESETS);
        engine::init_targets();
        // Debug builds only: start with every module in the chain (for checking the panels)
        if cfg!(debug_assertions) && std::env::var_os("FP_ALL_MODULES").is_some() {
            for (i, k) in params::ModuleKind::ALL.iter().enumerate() {
                let p = &params.slots[i].kind;
                // SAFETY: nothing else uses the parameters while the plugin is being constructed
                unsafe {
                    let ptr = p.as_ptr();
                    ptr._internal_set_normalized_value(p.preview_normalized(*k));
                }
            }
        }
        // Debug builds only: start on chain slot N, or the Navigator with "nav" (for screenshots)
        if let (true, Some(view)) = (cfg!(debug_assertions), std::env::var("FP_VIEW").ok()) {
            if let Ok(mut v) = params.view.write() {
                match view.parse::<usize>() {
                    Ok(n) => v.selected = n,
                    Err(_) => v.navigator = view == "nav",
                }
            }
        }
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
            shared: Arc::new(Shared::new(streams)),
            editor_state: editor::default_state(),
            producers,
            engine: Box::new(Engine::new(48_000.0)),
            sample_rate: 48_000.0,
            latency: 0,
            repaint_counter: 0,
            test_signal: cfg!(debug_assertions) && std::env::var_os("FP_TEST_SIGNAL").is_some(),
            test_n: 0,
        }
    }
}

/// A small synthetic mix: kick, bass, chords, hats and a vocal-like line, lightly limited.
fn test_sample(n: &mut u64, sr: f32) -> [f32; 2] {
    let t = (*n as f64 / sr as f64) as f32;
    *n += 1;
    let tau = std::f32::consts::TAU;
    let beat = (t * 2.0).fract();
    let bar = (t / 2.0) as u32 % 4;
    let root = [55.0, 43.65, 49.0, 41.2][bar as usize];
    let kick = (-beat * 16.0).exp() * (tau * (50.0 + 70.0 * (-beat * 40.0).exp()) * t).sin();
    let bass = 0.35 * (tau * root * t).sin() * (1.0 - (-beat * 8.0).exp() * 0.6);
    let chord: f32 = [2.0, 2.52, 3.0, 4.0].iter().map(|m| (tau * root * 4.0 * m * t).sin()).sum::<f32>() * 0.04;
    let noise = ((t * 12_345.0).sin() * 43_758.5).rem_euclid(1.0) * 2.0 - 1.0;
    let hat = (-((t * 4.0 + 0.5).fract()) * 50.0).exp() * noise * 0.12;
    let vib = 1.0 + 0.004 * (tau * 5.5 * t).sin();
    let f0 = root * 8.0 * vib;
    let vox = (0.08 * (tau * f0 * t).sin() + 0.04 * (tau * 2.0 * f0 * t).sin() + 0.03 * (tau * 3.0 * f0 * t).sin()) * (0.6 + 0.4 * (tau * 0.25 * t).sin());
    let pan = 0.15 * (tau * 0.1 * t).sin();
    let l = 0.5 * kick + bass + chord * (1.0 + pan) + hat * 0.8 + vox;
    let r = 0.5 * kick + bass + chord * (1.0 - pan) + hat * 1.2 + vox;
    [(l * 0.6).tanh(), (r * 0.6).tanh()]
}

impl Plugin for Exosphere {
    const NAME: &'static str = "Exosphere";
    const VENDOR: &'static str = nucleon_kit::SUITE.vendor;
    const URL: &'static str = nucleon_kit::SUITE.url;
    const EMAIL: &'static str = nucleon_kit::SUITE.email;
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

    type Editor = nice_plug_egui::EguiEditor<editor::ExosphereEditor>;
    type SysExMessage = ();
    type BackgroundTask = ();

    fn params(&self) -> Arc<dyn Params> {
        self.params.clone()
    }

    fn editor(&mut self, _async_executor: AsyncExecutor<Self>) -> Option<Self::Editor> {
        editor::create(self.params.clone(), self.shared.clone(), craft_gui::window::remember(&self.editor_state, &self.params.window, factory::PLUGIN))
    }

    fn activate(&mut self, _layout: &AudioIOLayout, buffer_config: &BufferConfig, context: &mut impl ActivateContext<Self>) -> bool {
        if (buffer_config.sample_rate - self.sample_rate).abs() > 0.5 {
            self.sample_rate = buffer_config.sample_rate;
            self.engine = Box::new(Engine::new(self.sample_rate));
        }
        self.shared.sample_rate.store(self.sample_rate, Ordering::Relaxed);
        self.shared.publish_match_curves(&self.params);
        // Settle the latency for the restored settings before the first block
        let mut l = [0.0f32; MAX_BLOCK];
        let mut r = [0.0f32; MAX_BLOCK];
        self.latency = self.engine.process(&mut l, &mut r, &self.params, &self.shared, None, 120.0);
        self.engine.reset();
        context.set_latency_samples(self.latency as u32);
        self.shared.latency.store(self.latency as u32, Ordering::Relaxed);
        true
    }

    fn reset(&mut self) {
        self.engine.reset();
    }

    fn process(&mut self, buffer: &mut Buffer, _aux: &mut AuxiliaryBuffers, context: &mut impl ProcessContext<Self>) -> ProcessStatus {
        let num_samples = buffer.samples();
        let channels = buffer.channels();
        if num_samples == 0 || channels == 0 {
            return ProcessStatus::Normal;
        }
        let tempo = context.transport().tempo.unwrap_or(120.0);
        let editor_open = self.editor_state.is_open();
        let io = buffer.as_slice();
        let mut start = 0;
        while start < num_samples {
            let len = MAX_BLOCK.min(num_samples - start);
            let mut l = [0.0f32; MAX_BLOCK];
            let mut r = [0.0f32; MAX_BLOCK];
            for i in 0..len {
                let (a, b) = if self.test_signal {
                    let s = test_sample(&mut self.test_n, self.sample_rate);
                    (s[0], s[1])
                } else {
                    (io[0][start + i], io[channels.min(2) - 1][start + i])
                };
                l[i] = a;
                r[i] = b;
            }
            let producers = if editor_open { Some(&mut self.producers) } else { None };
            let latency = self.engine.process(&mut l[..len], &mut r[..len], &self.params, &self.shared, producers, tempo);
            if channels >= 2 {
                io[0][start..start + len].copy_from_slice(&l[..len]);
                io[1][start..start + len].copy_from_slice(&r[..len]);
            } else {
                for i in 0..len {
                    io[0][start + i] = (l[i] + r[i]) * 0.5;
                }
            }
            if latency != self.latency {
                self.latency = latency;
                context.set_latency_samples(latency as u32);
                self.shared.latency.store(latency as u32, Ordering::Relaxed);
            }
            start += len;
        }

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

impl ClapPlugin for Exosphere {
    const CLAP_ID: &'static str = "com.nucleonaudio.exosphere";
    const CLAP_DESCRIPTION: Option<&'static str> = Some("A complete mastering suite: twenty modules, a mastering navigator, referencing, codec monitor and dither");
    const CLAP_MANUAL_URL: Option<&'static str> = None;
    const CLAP_SUPPORT_URL: Option<&'static str> = None;
    const CLAP_FEATURES: &'static [ClapFeature] = &[ClapFeature::AudioEffect, ClapFeature::Mastering, ClapFeature::Stereo, ClapFeature::Mono];
}

impl Vst3Plugin for Exosphere {
    const VST3_CLASS_ID: [u8; 16] = *b"NucleonExospE4F7";
    const VST3_SUBCATEGORIES: &'static [Vst3SubCategory] = &[Vst3SubCategory::Fx, Vst3SubCategory::Mastering];
}

nice_export_clap!(Exosphere);
nice_export_vst3!(Exosphere);
