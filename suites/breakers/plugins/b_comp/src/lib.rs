//! B-Comp by Breakers Audio: a compressor with Punch, tempo-synced release, automatic makeup
//! gain, parallel mix, analog character and an output limiter.

mod editor;
pub mod engine;
mod factory;
mod params;

use atomic_float::AtomicF32;
use engine::{Engine, Settings};
use nice_plug::prelude::*;
use nice_plug_egui::{EguiEditorState, RepaintNotifier};
use params::{note_release_ms, BCompParams, SyncMode};
use std::sync::atomic::Ordering;
use std::sync::Arc;

/// The product line this plugin belongs to (its badge is printed on the faceplate).
pub const SERIES: breakers_kit::Series = breakers_kit::series::CORE;

const BLOCK: usize = 32;

/// State shared between the audio thread and the editor.
pub struct Shared {
    /// Peaks since the editor last read them (linear).
    pub input_peak: AtomicF32,
    pub output_peak: AtomicF32,
    /// Largest total gain reduction since the editor last read it (dB, positive).
    pub gain_reduction: AtomicF32,
    pub host_bpm: AtomicF32,
    pub repaint: RepaintNotifier,
}

/// The release time in milliseconds for the current settings.
pub fn release_ms(p: &BCompParams, host_bpm: Option<f32>) -> f32 {
    match p.sync.value() {
        SyncMode::Ms => p.release.value(),
        SyncMode::Host => note_release_ms(p.release_note.value(), host_bpm.filter(|b| *b > 0.0).unwrap_or(120.0)),
        SyncMode::Bpm => note_release_ms(p.release_note.value(), p.bpm.value()),
    }
}

pub struct BComp {
    params: Arc<BCompParams>,
    shared: Arc<Shared>,
    editor_state: Arc<EguiEditorState>,
    engine: Engine,
    sample_rate: f32,
    bypass_mix: f32,
    repaint_counter: usize,
    /// Debug builds only: replace the input with a drum loop when `FP_TEST_SIGNAL` is set.
    test_signal: bool,
    test_n: u64,
}

impl Default for BComp {
    fn default() -> Self {
        let params = Arc::new(BCompParams::default());
        craft_gui::presets::load_default_at_startup(params.as_ref(), factory::PLUGIN, factory::NOT_IN_PRESETS);
        Self {
            params,
            shared: Arc::new(Shared {
                input_peak: AtomicF32::new(0.0),
                output_peak: AtomicF32::new(0.0),
                gain_reduction: AtomicF32::new(0.0),
                host_bpm: AtomicF32::new(0.0),
                repaint: RepaintNotifier::new(),
            }),
            editor_state: editor::default_state(),
            engine: Engine::new(48_000.0),
            sample_rate: 48_000.0,
            bypass_mix: 0.0,
            repaint_counter: 0,
            test_signal: cfg!(debug_assertions) && std::env::var_os("FP_TEST_SIGNAL").is_some(),
            test_n: 0,
        }
    }
}

/// Kick and snare hits over a sustained tone.
fn test_sample(n: &mut u64, sample_rate: f32) -> f32 {
    let t = *n as f32 / sample_rate;
    *n += 1;
    let beat = (t * 2.0).fract();
    let kick = 0.7 * (-beat * 20.0).exp() * (std::f32::consts::TAU * 60.0 * t).sin();
    let tone = 0.15 * (std::f32::consts::TAU * 220.0 * t).sin();
    kick + tone
}

impl Plugin for BComp {
    const NAME: &'static str = "B-Comp";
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

    type Editor = nice_plug_egui::EguiEditor<editor::BCompEditor>;
    type SysExMessage = ();
    type BackgroundTask = ();

    fn params(&self) -> Arc<dyn Params> {
        self.params.clone()
    }

    fn editor(&mut self, _async_executor: AsyncExecutor<Self>) -> Option<Self::Editor> {
        editor::create(self.params.clone(), self.shared.clone(), craft_gui::window::remember(&self.editor_state, &self.params.window, factory::PLUGIN))
    }

    fn activate(&mut self, _layout: &AudioIOLayout, buffer_config: &BufferConfig, _context: &mut impl ActivateContext<Self>) -> bool {
        self.sample_rate = buffer_config.sample_rate;
        self.engine = Engine::new(self.sample_rate);
        true
    }

    fn reset(&mut self) {
        self.engine.reset();
        self.bypass_mix = if self.params.bypass.value() { 1.0 } else { 0.0 };
    }

    fn process(&mut self, buffer: &mut Buffer, _aux: &mut AuxiliaryBuffers, context: &mut impl ProcessContext<Self>) -> ProcessStatus {
        let num_samples = buffer.samples();
        let channels = buffer.channels().min(2);
        if num_samples == 0 || channels == 0 {
            return ProcessStatus::Normal;
        }
        let host_bpm = context.transport().tempo.map(|t| t as f32);
        self.shared.host_bpm.store(host_bpm.unwrap_or(0.0), Ordering::Relaxed);
        let params = self.params.clone();
        let bypass_target = if params.bypass.value() { 1.0 } else { 0.0 };
        let bypass_step = 1.0 / (0.01 * self.sample_rate);
        let (mut in_peak, mut out_peak, mut max_gr) = (0.0f32, 0.0f32, 0.0f32);
        let io = buffer.as_slice();

        let mut start = 0;
        while start < num_samples {
            let len = BLOCK.min(num_samples - start);
            self.engine.set(&Settings {
                threshold: params.threshold.smoothed.next_step(BLOCK as u32),
                ratio: params.ratio.value(),
                attack_ms: params.attack.value(),
                release_ms: release_ms(&params, host_bpm),
                punch: params.punch.value(),
                analog: params.analog.value(),
                limiter: params.limiter.value(),
            });
            for i in start..start + len {
                let mix = params.mix.smoothed.next() / 100.0;
                let out_gain = util::db_to_gain(params.output.smoothed.next());
                let mut dry = [io[0][i], io[channels - 1][i]];
                if self.test_signal {
                    let v = test_sample(&mut self.test_n, self.sample_rate);
                    dry = [v, v];
                }
                let f = self.engine.process(dry, mix, out_gain, channels);
                self.bypass_mix += (bypass_target - self.bypass_mix).clamp(-bypass_step, bypass_step);
                for c in 0..channels {
                    io[c][i] = f.out[c] * (1.0 - self.bypass_mix) + dry[c] * self.bypass_mix;
                    in_peak = in_peak.max(dry[c].abs());
                    out_peak = out_peak.max(io[c][i].abs());
                }
                // Total attenuation: compression as heard through the mix, plus the limiter
                let effective = (1.0 - mix) + mix * f.comp_gain;
                let gr = -20.0 * (effective * f.limiter_gain).max(1e-6).log10();
                max_gr = max_gr.max(gr);
            }
            start += len;
        }

        if self.editor_state.is_open() {
            let s = &self.shared;
            s.input_peak.fetch_max(in_peak, Ordering::Relaxed);
            s.output_peak.fetch_max(out_peak, Ordering::Relaxed);
            s.gain_reduction.fetch_max(max_gr, Ordering::Relaxed);
            self.repaint_counter += num_samples;
            if self.repaint_counter as f32 > self.sample_rate / 60.0 {
                self.repaint_counter = 0;
                s.repaint.request_repaint();
            }
        }
        ProcessStatus::Normal
    }
}

impl ClapPlugin for BComp {
    const CLAP_ID: &'static str = "com.breakersaudio.b-comp";
    const CLAP_DESCRIPTION: Option<&'static str> = Some("Compressor with Punch, tempo-synced release, auto makeup, parallel mix, analog character and limiter");
    const CLAP_MANUAL_URL: Option<&'static str> = None;
    const CLAP_SUPPORT_URL: Option<&'static str> = None;
    const CLAP_FEATURES: &'static [ClapFeature] = &[ClapFeature::AudioEffect, ClapFeature::Compressor, ClapFeature::Stereo, ClapFeature::Mono];
}

impl Vst3Plugin for BComp {
    const VST3_CLASS_ID: [u8; 16] = *b"BreakersBComp001";
    const VST3_SUBCATEGORIES: &'static [Vst3SubCategory] = &[Vst3SubCategory::Fx, Vst3SubCategory::Dynamics];
}

nice_export_clap!(BComp);
nice_export_vst3!(BComp);
