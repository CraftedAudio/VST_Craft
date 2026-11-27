//! B-DeBreath by Breakers Audio: finds breaths in a vocal and reduces or removes them, with
//! the removed part available as its own path.

mod detect;
mod editor;
pub mod engine;
mod factory;
mod params;

use atomic_float::AtomicF32;
use engine::{Decision, Engine, Settings};
use nice_plug::prelude::*;
use nice_plug_egui::{EguiEditorState, RepaintNotifier};
use params::{BDeBreathParams, Monitor, REDUCTION_OFF_DB};
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};

/// The product line this plugin belongs to (its badge is printed on the faceplate).
pub const SERIES: breakers_kit::Series = breakers_kit::series::CORE;

/// State shared between the audio thread and the editor.
pub struct Shared {
    /// Largest breath reduction since the editor last read it (dB, positive).
    pub reduction_db: AtomicF32,
    /// Detector decisions for the history graphs.
    pub history: Mutex<Option<rtrb::Consumer<Decision>>>,
    pub repaint: RepaintNotifier,
}

pub struct BDeBreath {
    params: Arc<BDeBreathParams>,
    shared: Arc<Shared>,
    editor_state: Arc<EguiEditorState>,
    engine: Engine,
    history: rtrb::Producer<Decision>,
    sample_rate: f32,
    bypass_mix: f32,
    repaint_counter: usize,
    /// Debug builds only: replace the input with phrases and breaths when `FP_TEST_SIGNAL` is set.
    test_signal: bool,
    test_n: u64,
}

impl Default for BDeBreath {
    fn default() -> Self {
        let params = Arc::new(BDeBreathParams::default());
        craft_gui::presets::load_default_at_startup(params.as_ref(), factory::PLUGIN, factory::NOT_IN_PRESETS);
        let (history, consumer) = rtrb::RingBuffer::new(2048);
        Self {
            params,
            shared: Arc::new(Shared { reduction_db: AtomicF32::new(0.0), history: Mutex::new(Some(consumer)), repaint: RepaintNotifier::new() }),
            editor_state: editor::default_state(),
            engine: Engine::new(48_000.0),
            history,
            sample_rate: 48_000.0,
            bypass_mix: 0.0,
            repaint_counter: 0,
            test_signal: cfg!(debug_assertions) && std::env::var_os("FP_TEST_SIGNAL").is_some(),
            test_n: 0,
        }
    }
}

/// A sung phrase (1.4 s) followed by an inhale (0.6 s), repeating.
fn test_sample(n: &mut u64, sample_rate: f32) -> f32 {
    let t = *n as f32 / sample_rate;
    *n += 1;
    let cycle = t % 2.0;
    if cycle < 1.4 {
        // Pulse-rich tone with a slow vibrato, like a voice
        let f = 160.0 * (1.0 + 0.01 * (t * 5.0 * std::f32::consts::TAU).sin());
        let ph = (f * t).fract();
        let env = (cycle / 0.05).min(1.0) * ((1.4 - cycle) / 0.05).min(1.0);
        0.2 * env * ((ph * std::f32::consts::TAU).sin() + 0.5 * (ph * 2.0 * std::f32::consts::TAU).sin() + 0.25 * (ph * 3.0 * std::f32::consts::TAU).sin())
    } else {
        let noise = ((*n as f32 * 12.9898).sin() * 43758.547).rem_euclid(1.0) * 2.0 - 1.0;
        let env = ((cycle - 1.4) / 0.15).min(1.0) * ((2.0 - cycle) / 0.1).min(1.0);
        0.02 * env * noise
    }
}

impl Plugin for BDeBreath {
    const NAME: &'static str = "B-DeBreath";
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

    type Editor = nice_plug_egui::EguiEditor<editor::BDeBreathEditor>;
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
        self.engine = Engine::new(self.sample_rate);
        context.set_latency_samples(self.engine.latency() as u32);
        true
    }

    fn reset(&mut self) {
        self.engine.reset();
        self.bypass_mix = if self.params.bypass.value() { 1.0 } else { 0.0 };
    }

    fn process(&mut self, buffer: &mut Buffer, _aux: &mut AuxiliaryBuffers, _context: &mut impl ProcessContext<Self>) -> ProcessStatus {
        let num_samples = buffer.samples();
        let channels = buffer.channels().min(2);
        if num_samples == 0 || channels == 0 {
            return ProcessStatus::Normal;
        }
        let p = self.params.clone();
        let reduction_db = p.reduction.value();
        self.engine.set(&Settings {
            breath_threshold: p.breath_threshold.value(),
            energy_threshold: p.energy_threshold.value(),
            fade_out_ms: p.fade_out.value(),
            fade_in_ms: p.fade_in.value(),
            reduction: if reduction_db <= REDUCTION_OFF_DB + 0.05 { 0.0 } else { util::db_to_gain(reduction_db) },
            room_tone: p.room_tone.value(),
        });
        let breath_monitor = p.monitor.value() == Monitor::Breath;
        let bypass_target = if p.bypass.value() { 1.0 } else { 0.0 };
        let bypass_step = 1.0 / (0.01 * self.sample_rate);
        let editor_open = self.editor_state.is_open();
        let mut min_gain = 1.0f32;
        let io = buffer.as_slice();
        for i in 0..num_samples {
            let mut x = [io[0][i], io[channels - 1][i]];
            if self.test_signal {
                let v = test_sample(&mut self.test_n, self.sample_rate);
                x = [v, v];
            }
            let (f, decision) = self.engine.process(x);
            if let (Some(d), true) = (decision, editor_open) {
                let _ = self.history.push(d);
            }
            self.bypass_mix += (bypass_target - self.bypass_mix).clamp(-bypass_step, bypass_step);
            let out = if breath_monitor { f.breath } else { f.voice };
            for c in 0..channels {
                io[c][i] = out[c] * (1.0 - self.bypass_mix) + f.dry[c] * self.bypass_mix;
            }
            min_gain = min_gain.min(f.gain);
        }

        if editor_open {
            let gr = -20.0 * min_gain.max(1e-4).log10();
            self.shared.reduction_db.fetch_max(gr, Ordering::Relaxed);
            self.repaint_counter += num_samples;
            if self.repaint_counter as f32 > self.sample_rate / 60.0 {
                self.repaint_counter = 0;
                self.shared.repaint.request_repaint();
            }
        }
        ProcessStatus::Normal
    }
}

impl ClapPlugin for BDeBreath {
    const CLAP_ID: &'static str = "com.breakersaudio.b-debreath";
    const CLAP_DESCRIPTION: Option<&'static str> = Some("Breath remover: detects breaths in vocals and reduces them, with separate voice and breath paths");
    const CLAP_MANUAL_URL: Option<&'static str> = None;
    const CLAP_SUPPORT_URL: Option<&'static str> = None;
    const CLAP_FEATURES: &'static [ClapFeature] = &[ClapFeature::AudioEffect, ClapFeature::Restoration, ClapFeature::Mono, ClapFeature::Stereo];
}

impl Vst3Plugin for BDeBreath {
    const VST3_CLASS_ID: [u8; 16] = *b"BreakersBDeBA1D6";
    const VST3_SUBCATEGORIES: &'static [Vst3SubCategory] = &[Vst3SubCategory::Fx, Vst3SubCategory::Restoration];
}

nice_export_clap!(BDeBreath);
nice_export_vst3!(BDeBreath);
