//! B-Delay by Breakers Audio: a hybrid delay with tape-style time changes, modulation,
//! ping pong, feedback filters, LoFi and analog character.

mod editor;
pub mod engine;
mod factory;
mod params;

use atomic_float::AtomicF32;
use engine::{Engine, Settings};
use nice_plug::prelude::*;
use nice_plug_egui::{EguiEditorState, RepaintNotifier};
use params::{note_ms, BDelayParams, FILTER_MAX, FILTER_MIN, NOTES};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

/// Settings are refreshed every this many samples.
const BLOCK: usize = 32;

/// The product line this plugin belongs to (its badge is printed on the faceplate).
pub const SERIES: breakers_kit::Series = breakers_kit::series::CORE;

/// State shared between the audio thread and the editor.
pub struct Shared {
    /// Output peaks since the editor last read them.
    pub peak: [AtomicF32; 2],
    /// The host tempo (0 when the host doesn't report one).
    pub host_bpm: AtomicF32,
    /// Stereo output (ping pong and phase controls apply).
    pub stereo: AtomicBool,
    /// Mono input into a stereo output.
    pub mono_to_stereo: AtomicBool,
    pub repaint: RepaintNotifier,
}

pub struct BDelay {
    params: Arc<BDelayParams>,
    shared: Arc<Shared>,
    editor_state: Arc<EguiEditorState>,
    engine: Engine,
    sample_rate: f32,
    mono_in: bool,
    bypass_mix: f32,
    repaint_counter: usize,

    /// Debug builds only: replace the input with short plucks when `FP_TEST_SIGNAL` is set, so
    /// the standalone's dummy backend can exercise the meters.
    test_signal: bool,
    test_n: u64,
}

impl Default for BDelay {
    fn default() -> Self {
        let params = Arc::new(BDelayParams::default());
        craft_gui::presets::load_default_at_startup(params.as_ref(), factory::PLUGIN, factory::NOT_IN_PRESETS);
        Self {
            params,
            shared: Arc::new(Shared {
                peak: [AtomicF32::new(0.0), AtomicF32::new(0.0)],
                host_bpm: AtomicF32::new(0.0),
                stereo: AtomicBool::new(true),
                mono_to_stereo: AtomicBool::new(false),
                repaint: RepaintNotifier::new(),
            }),
            editor_state: editor::default_state(),
            engine: Engine::new(48_000.0, true),
            sample_rate: 48_000.0,
            mono_in: false,
            bypass_mix: 0.0,
            repaint_counter: 0,
            test_signal: cfg!(debug_assertions) && std::env::var_os("FP_TEST_SIGNAL").is_some(),
            test_n: 0,
        }
    }
}

/// A plucked note twice a second.
fn test_sample(n: &mut u64, sample_rate: f32) -> f32 {
    let t = *n as f32 / sample_rate;
    *n += 1;
    let phase = (t * 0.5).fract() * 2.0;
    0.4 * (-phase * 9.0).exp() * (std::f32::consts::TAU * 330.0 * t).sin()
}

impl BDelay {
    fn settings(&self, host_bpm: Option<f32>) -> Settings {
        let p = &self.params;
        let mode = p.sync.value();
        let bpm = match mode {
            params::SyncMode::Host => host_bpm.unwrap_or(120.0),
            _ => p.bpm.value(),
        };
        let (delay_ms, rate_hz) = if mode.synced() {
            let rate_beats = NOTES[p.rate_note.value().clamp(0, NOTES.len() as i32 - 1) as usize].1;
            (note_ms(p.time_note.value(), bpm), bpm / 60.0 / rate_beats)
        } else {
            (p.time_ms.value(), p.rate_hz.value())
        };
        let hp = p.hp.value();
        let lp = p.lp.value();
        Settings {
            delay_ms,
            feedback: p.feedback.smoothed.next_step(BLOCK as u32) / 100.0,
            depth: p.depth.smoothed.next_step(BLOCK as u32) / 100.0,
            rate_hz,
            ping_pong: p.ping_pong.value(),
            phase: [p.phase_l.value(), p.phase_r.value()],
            hp: (hp > FILTER_MIN * 1.001).then_some(hp),
            lp: (lp < FILTER_MAX * 0.999).then_some(lp),
            analog: p.analog.value(),
            lofi: p.lofi.value(),
        }
    }
}

impl Plugin for BDelay {
    const NAME: &'static str = "B-Delay";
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

    type Editor = nice_plug_egui::EguiEditor<editor::BDelayEditor>;
    type SysExMessage = ();
    type BackgroundTask = ();

    fn params(&self) -> Arc<dyn Params> {
        self.params.clone()
    }

    fn editor(&mut self, _async_executor: AsyncExecutor<Self>) -> Option<Self::Editor> {
        editor::create(self.params.clone(), self.shared.clone(), craft_gui::window::remember(&self.editor_state, &self.params.window, factory::PLUGIN))
    }

    fn activate(&mut self, layout: &AudioIOLayout, buffer_config: &BufferConfig, _context: &mut impl ActivateContext<Self>) -> bool {
        self.sample_rate = buffer_config.sample_rate;
        let outputs = layout.main_output_channels.map(NonZeroU32::get).unwrap_or(2);
        let inputs = layout.main_input_channels.map(NonZeroU32::get).unwrap_or(2);
        let stereo = outputs >= 2;
        self.mono_in = inputs < 2;
        self.engine = Engine::new(self.sample_rate, stereo);
        self.shared.stereo.store(stereo, Ordering::Relaxed);
        self.shared.mono_to_stereo.store(stereo && self.mono_in, Ordering::Relaxed);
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
        let mut peak = [0.0f32; 2];
        let io = buffer.as_slice();

        let mut start = 0;
        while start < num_samples {
            let len = BLOCK.min(num_samples - start);
            let settings = self.settings(host_bpm);
            self.engine.set(&settings);
            for i in start..start + len {
                let mix = params.mix.smoothed.next() / 100.0;
                let out_gain = util::db_to_gain(params.output.smoothed.next());
                let mut dry = [io[0][i], if channels > 1 && !self.mono_in { io[1][i] } else { io[0][i] }];
                if self.test_signal {
                    let v = test_sample(&mut self.test_n, self.sample_rate);
                    dry = [v, v];
                }
                let wet = self.engine.process(dry);
                self.bypass_mix += (bypass_target - self.bypass_mix).clamp(-bypass_step, bypass_step);
                for c in 0..channels {
                    let out = (dry[c] * (1.0 - mix) + wet[c] * mix) * out_gain;
                    io[c][i] = out * (1.0 - self.bypass_mix) + dry[c] * self.bypass_mix;
                    peak[c] = peak[c].max(io[c][i].abs());
                }
            }
            start += len;
        }

        if self.editor_state.is_open() {
            for c in 0..2 {
                self.shared.peak[c].fetch_max(peak[c.min(channels - 1)], Ordering::Relaxed);
            }
            self.repaint_counter += num_samples;
            if self.repaint_counter as f32 > self.sample_rate / 60.0 {
                self.repaint_counter = 0;
                self.shared.repaint.request_repaint();
            }
        }
        ProcessStatus::Normal
    }
}

impl ClapPlugin for BDelay {
    const CLAP_ID: &'static str = "com.breakersaudio.b-delay";
    const CLAP_DESCRIPTION: Option<&'static str> = Some("Hybrid delay: tape-style time changes, modulation, ping pong, filters, LoFi and analog character");
    const CLAP_MANUAL_URL: Option<&'static str> = None;
    const CLAP_SUPPORT_URL: Option<&'static str> = None;
    const CLAP_FEATURES: &'static [ClapFeature] = &[ClapFeature::AudioEffect, ClapFeature::Delay, ClapFeature::Stereo, ClapFeature::Mono];
}

impl Vst3Plugin for BDelay {
    const VST3_CLASS_ID: [u8; 16] = *b"BreakersBDelay01";
    const VST3_SUBCATEGORIES: &'static [Vst3SubCategory] = &[Vst3SubCategory::Fx, Vst3SubCategory::Delay];
}

nice_export_clap!(BDelay);
nice_export_vst3!(BDelay);
