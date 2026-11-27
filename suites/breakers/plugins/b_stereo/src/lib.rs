//! B-Stereo by Breakers Audio: a stereo image processor. Width, Asymmetry and Rotation reshape
//! and move the stereo image without coloring mono sounds, and a phase-compensated shuffler
//! widens the bass. Input polarity, swap and M/S decoding fix faulty sources first.

mod editor;
mod factory;
mod params;

use atomic_float::AtomicF32;
use breakers_dsp::imager::{Correlation, Imager};
use nice_plug::prelude::*;
use nice_plug_egui::{EguiEditorState, RepaintNotifier};
use params::BStereoParams;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::Arc;

/// The product line this plugin belongs to (its badge is printed on the faceplate).
pub const SERIES: breakers_kit::Series = breakers_kit::series::CORE;

/// Settings are refreshed this often (samples).
const CHUNK: usize = 32;
/// Input points kept for the display's scope trace, and the decimation feeding it.
pub const SCOPE_POINTS: usize = 1024;
const SCOPE_EVERY: usize = 2;

/// State shared between the audio thread and the editor.
pub struct Shared {
    /// Output peaks (linear) since the editor last read them: L and R, and M and S.
    pub output_peak: [AtomicF32; 2],
    pub output_ms_peak: [AtomicF32; 2],
    /// The output's channel correlation (-1 to +1).
    pub correlation: AtomicF32,
    /// Recent input sample pairs (two f32s packed as bits) for the scope trace, a ring written
    /// at `scope_pos`.
    pub scope: Box<[AtomicU64]>,
    pub scope_pos: AtomicUsize,
    pub repaint: RepaintNotifier,
}

impl Shared {
    pub fn scope_point(&self, i: usize) -> [f32; 2] {
        let bits = self.scope[i % SCOPE_POINTS].load(Ordering::Relaxed);
        [f32::from_bits(bits as u32), f32::from_bits((bits >> 32) as u32)]
    }
}

pub struct BStereo {
    params: Arc<BStereoParams>,
    shared: Arc<Shared>,
    editor_state: Arc<EguiEditorState>,
    imager: Imager,
    correlation: Correlation,
    sample_rate: f32,
    bypass_mix: f32,
    scope_count: usize,
    repaint_counter: usize,
    /// Debug builds only: replace the input with a panned stereo mix when `FP_TEST_SIGNAL` is
    /// set, so the standalone's dummy backend can exercise the meters and scope.
    test_signal: bool,
    test_n: u64,
}

impl Default for BStereo {
    fn default() -> Self {
        let params = Arc::new(BStereoParams::default());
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
                output_peak: [AtomicF32::new(0.0), AtomicF32::new(0.0)],
                output_ms_peak: [AtomicF32::new(0.0), AtomicF32::new(0.0)],
                correlation: AtomicF32::new(1.0),
                scope: (0..SCOPE_POINTS).map(|_| AtomicU64::new(0)).collect(),
                scope_pos: AtomicUsize::new(0),
                repaint: RepaintNotifier::new(),
            }),
            editor_state: editor::default_state(),
            imager: Imager::new(48_000.0),
            correlation: Correlation::new(48_000.0),
            sample_rate: 48_000.0,
            bypass_mix: 0.0,
            scope_count: 0,
            repaint_counter: 0,
            test_signal: cfg!(debug_assertions) && std::env::var_os("FP_TEST_SIGNAL").is_some(),
            test_n: 0,
        }
    }
}

/// A stereo mix at 120 BPM: a centred kick and bass, a guitar-like chord panned left, a pluck
/// panned right and a wide pad.
fn test_sample(n: &mut u64, sample_rate: f32) -> [f32; 2] {
    use std::f32::consts::TAU;
    let t = *n as f32 / sample_rate;
    *n += 1;
    let beat = (t * 2.0).fract();
    let kick = 0.4 * (-beat * 12.0).exp() * (TAU * 55.0 * t).sin();
    let bass = 0.12 * (TAU * 82.4 * t).sin();
    let chord = 0.12 * ((TAU * 196.0 * t).sin() + (TAU * 247.0 * t).sin() + (TAU * 294.0 * t).sin()) * (0.6 + 0.4 * (TAU * 0.5 * t).sin());
    let pluck = 0.25 * (-((t * 4.0).fract()) * 9.0).exp() * (TAU * 660.0 * t).sin();
    let pad = 0.06 * (TAU * 440.0 * t + 0.8 * (TAU * 0.3 * t).sin()).sin();
    let pad_r = 0.06 * (TAU * 441.5 * t).sin();
    let centre = kick + bass;
    [centre + 0.9 * chord + 0.3 * pluck + pad, centre + 0.25 * chord + 0.9 * pluck + pad_r]
}

impl Plugin for BStereo {
    const NAME: &'static str = "B-Stereo";
    const VENDOR: &'static str = breakers_kit::SUITE.vendor;
    const URL: &'static str = breakers_kit::SUITE.url;
    const EMAIL: &'static str = breakers_kit::SUITE.email;
    const VERSION: &'static str = env!("CARGO_PKG_VERSION");

    // Stereo only: dual mono sources are routed to a stereo track first
    const AUDIO_IO_LAYOUTS: &'static [AudioIOLayout] = &[AudioIOLayout {
        main_input_channels: NonZeroU32::new(2),
        main_output_channels: NonZeroU32::new(2),
        ..AudioIOLayout::const_default()
    }];

    type Editor = nice_plug_egui::EguiEditor<editor::BStereoEditor>;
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
        self.imager = Imager::new(self.sample_rate);
        self.correlation = Correlation::new(self.sample_rate);
        context.set_latency_samples(self.imager.latency() as u32);
        true
    }

    fn reset(&mut self) {
        self.imager.set(&self.params.settings(0));
        self.imager.reset();
        self.correlation.reset();
        self.bypass_mix = if self.params.bypass.value() { 1.0 } else { 0.0 };
    }

    fn process(&mut self, buffer: &mut Buffer, _aux: &mut AuxiliaryBuffers, _context: &mut impl ProcessContext<Self>) -> ProcessStatus {
        let num_samples = buffer.samples();
        if num_samples == 0 || buffer.channels() < 2 {
            return ProcessStatus::Normal;
        }
        let p = self.params.clone();
        let open = self.editor_state.is_open();
        let bypass_target = if p.bypass.value() { 1.0 } else { 0.0 };
        let bypass_step = 1.0 / (0.01 * self.sample_rate);
        let mut peak = [0.0f32; 2];
        let mut ms_peak = [0.0f32; 2];
        let io = buffer.as_slice();
        let mut start = 0;
        while start < num_samples {
            let len = CHUNK.min(num_samples - start);
            self.imager.set(&p.settings(len as u32));
            for i in start..start + len {
                let mut x = [io[0][i], io[1][i]];
                if self.test_signal {
                    x = test_sample(&mut self.test_n, self.sample_rate);
                }
                let wet = self.imager.process(x);
                self.bypass_mix += (bypass_target - self.bypass_mix).clamp(-bypass_step, bypass_step);
                let y = if self.bypass_mix <= 0.0 { wet } else { [0, 1].map(|c| wet[c] * (1.0 - self.bypass_mix) + x[c] * self.bypass_mix) };
                io[0][i] = y[0];
                io[1][i] = y[1];
                if open {
                    self.correlation.process(y);
                    peak = [peak[0].max(y[0].abs()), peak[1].max(y[1].abs())];
                    ms_peak = [ms_peak[0].max((0.5 * (y[0] + y[1])).abs()), ms_peak[1].max((0.5 * (y[0] - y[1])).abs())];
                    self.scope_count += 1;
                    if self.scope_count >= SCOPE_EVERY {
                        self.scope_count = 0;
                        let pos = self.shared.scope_pos.load(Ordering::Relaxed);
                        let bits = x[0].to_bits() as u64 | (x[1].to_bits() as u64) << 32;
                        self.shared.scope[pos % SCOPE_POINTS].store(bits, Ordering::Relaxed);
                        self.shared.scope_pos.store((pos + 1) % SCOPE_POINTS, Ordering::Relaxed);
                    }
                }
            }
            start += len;
        }

        if open {
            let s = &self.shared;
            for c in 0..2 {
                s.output_peak[c].fetch_max(peak[c], Ordering::Relaxed);
                s.output_ms_peak[c].fetch_max(ms_peak[c], Ordering::Relaxed);
            }
            s.correlation.store(self.correlation.value(), Ordering::Relaxed);
            self.repaint_counter += num_samples;
            if self.repaint_counter as f32 > self.sample_rate / 60.0 {
                self.repaint_counter = 0;
                s.repaint.request_repaint();
            }
        }
        ProcessStatus::Normal
    }
}

impl ClapPlugin for BStereo {
    const CLAP_ID: &'static str = "com.breakersaudio.b-stereo";
    const CLAP_DESCRIPTION: Option<&'static str> = Some("Stereo image processor: width, asymmetry, rotation and a phase-compensated bass shuffler, with M/S input and correction");
    const CLAP_MANUAL_URL: Option<&'static str> = None;
    const CLAP_SUPPORT_URL: Option<&'static str> = None;
    const CLAP_FEATURES: &'static [ClapFeature] = &[ClapFeature::AudioEffect, ClapFeature::Stereo, ClapFeature::Utility, ClapFeature::Mastering, ClapFeature::Mixing];
}

impl Vst3Plugin for BStereo {
    const VST3_CLASS_ID: [u8; 16] = *b"BreakersBStereo1";
    const VST3_SUBCATEGORIES: &'static [Vst3SubCategory] = &[Vst3SubCategory::Fx, Vst3SubCategory::Spatial, Vst3SubCategory::Mastering];
}

nice_export_clap!(BStereo);
nice_export_vst3!(BStereo);
