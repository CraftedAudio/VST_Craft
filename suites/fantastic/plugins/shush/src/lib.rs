//! Shush: a de-esser with intelligent single vocal detection.

mod editor;
mod engine;
mod factory;
mod params;
mod shared;

use engine::{Engine, Settings};
use nice_plug::prelude::*;
use nice_plug_egui::EguiEditorState;
use params::{Mode, Processing, ShushParams};
use shared::{LevelFrame, Producers, Shared};
use std::sync::atomic::Ordering;
use std::sync::Arc;

const BLOCK: usize = 32;
/// Level display columns per second.
const HISTORY_RATE: f32 = 150.0;

pub struct Shush {
    params: Arc<ShushParams>,
    shared: Arc<Shared>,
    editor_state: Arc<EguiEditorState>,
    producers: Producers,

    engine: Engine,
    sample_rate: f32,
    stereo: bool,
    latency: usize,
    bypass_mix: f32,
    history_count: usize,
    history: LevelFrame,
    repaint_counter: usize,

    /// Debug builds only: replace the input with a synthetic vocal-like signal when
    /// `FP_TEST_SIGNAL` is set, so the standalone's dummy backend can exercise the displays.
    test_signal: bool,
    test_n: u64,
}

impl Default for Shush {
    fn default() -> Self {
        let (producers, streams) = shared::streams();
        let params = Arc::new(ShushParams::default());
        craft_gui::presets::load_default_at_startup(params.as_ref(), factory::PLUGIN, factory::NOT_IN_PRESETS);
        Self {
            params,
            shared: Arc::new(Shared::new(streams)),
            editor_state: editor::default_state(),
            producers,
            engine: Engine::new(48_000.0, true),
            sample_rate: 48_000.0,
            stereo: true,
            latency: 0,
            bypass_mix: 0.0,
            history_count: 0,
            history: LevelFrame::EMPTY,
            repaint_counter: 0,
            test_signal: cfg!(debug_assertions) && std::env::var_os("FP_TEST_SIGNAL").is_some(),
            test_n: 0,
        }
    }
}

/// Vowel-like tones interrupted by noisy "s" bursts.
fn test_sample(n: &mut u64, sample_rate: f32) -> [f32; 2] {
    let t = (*n as f64 / sample_rate as f64) as f32;
    *n += 1;
    let tau = std::f32::consts::TAU;
    let phase = (t * 1.25).fract();
    let vowel_env = if phase < 0.6 { (phase * 20.0).min(1.0) * ((0.6 - phase) * 20.0).min(1.0) } else { 0.0 };
    let vowel = 0.3 * (tau * 180.0 * t).sin() + 0.15 * (tau * 360.0 * t).sin() + 0.08 * (tau * 720.0 * t).sin() + 0.01 * (tau * 7000.0 * t).sin();
    let s_env = if (0.65..0.85).contains(&phase) { ((phase - 0.65) * 30.0).min(1.0) * ((0.85 - phase) * 30.0).min(1.0) } else { 0.0 };
    // Noise shaped towards the highs by a first difference
    let noise = |k: u64| ((k as f32 * 12.9898).sin() * 43758.547).rem_euclid(1.0) * 2.0 - 1.0;
    let hiss = 0.5 * (noise(*n) - noise(*n - 1));
    let v = vowel_env * vowel + s_env * hiss;
    [v, v]
}

fn balance(pan: f32) -> [f32; 2] {
    [(1.0 - pan).min(1.0), (1.0 + pan).min(1.0)]
}

impl Shush {
    fn settings(&self) -> Settings {
        let p = &self.params;
        Settings {
            threshold: p.threshold.smoothed.next_step(BLOCK as u32),
            range: p.range.smoothed.next_step(BLOCK as u32),
            single_vocal: p.mode.value() == Mode::SingleVocal,
            hp: p.hp_freq.value(),
            lp: p.lp_freq.value(),
            split: p.processing.value() == Processing::SplitBand,
            external: p.sc_ext.value(),
            audition_trigger: p.audition_trigger.value(),
            audition_sidechain: p.audition_sidechain.value(),
            link: p.link.value() / 100.0,
            link_side: p.link_side.value(),
            lookahead_ms: p.lookahead.value(),
        }
    }
}

impl Plugin for Shush {
    const NAME: &'static str = "Shush";
    const VENDOR: &'static str = fantastic_kit::SUITE.vendor;
    const URL: &'static str = fantastic_kit::SUITE.url;
    const EMAIL: &'static str = fantastic_kit::SUITE.email;
    const VERSION: &'static str = env!("CARGO_PKG_VERSION");

    const AUDIO_IO_LAYOUTS: &'static [AudioIOLayout] = &[
        AudioIOLayout {
            main_input_channels: NonZeroU32::new(2),
            main_output_channels: NonZeroU32::new(2),
            aux_input_ports: &[new_nonzero_u32(2)],
            names: PortNames {
                aux_inputs: &["Side Chain"],
                ..PortNames::const_default()
            },
            ..AudioIOLayout::const_default()
        },
        AudioIOLayout {
            main_input_channels: NonZeroU32::new(1),
            main_output_channels: NonZeroU32::new(1),
            aux_input_ports: &[new_nonzero_u32(1)],
            names: PortNames {
                aux_inputs: &["Side Chain"],
                ..PortNames::const_default()
            },
            ..AudioIOLayout::const_default()
        },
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

    type Editor = nice_plug_egui::EguiEditor<editor::ShushEditor>;
    type SysExMessage = ();
    type BackgroundTask = ();

    fn params(&self) -> Arc<dyn Params> {
        self.params.clone()
    }

    fn editor(&mut self, _async_executor: AsyncExecutor<Self>) -> Option<Self::Editor> {
        editor::create(self.params.clone(), self.shared.clone(), craft_gui::window::remember(&self.editor_state, &self.params.window, factory::PLUGIN))
    }

    fn activate(
        &mut self,
        audio_io_layout: &AudioIOLayout,
        buffer_config: &BufferConfig,
        context: &mut impl ActivateContext<Self>,
    ) -> bool {
        self.sample_rate = buffer_config.sample_rate;
        let channels = audio_io_layout.main_output_channels.map(NonZeroU32::get).unwrap_or(2);
        self.stereo = channels >= 2;
        self.engine = Engine::new(self.sample_rate, self.stereo);
        self.latency = self
            .engine
            .configure(self.params.oversampling.value().stages(), self.params.lookahead_on.value());
        context.set_latency_samples(self.latency as u32);
        self.shared.sample_rate.store(self.sample_rate, Ordering::Relaxed);
        self.shared.channels.store(channels, Ordering::Relaxed);
        self.shared.latency.store(self.latency as u32, Ordering::Relaxed);
        true
    }

    fn reset(&mut self) {
        self.engine.reset();
        self.bypass_mix = if self.params.bypass.value() { 1.0 } else { 0.0 };
    }

    fn process(
        &mut self,
        buffer: &mut Buffer,
        aux: &mut AuxiliaryBuffers,
        context: &mut impl ProcessContext<Self>,
    ) -> ProcessStatus {
        let num_samples = buffer.samples();
        let channels = buffer.channels().min(2);
        if num_samples == 0 || channels == 0 {
            return ProcessStatus::Normal;
        }
        let params = self.params.clone();

        let latency = self
            .engine
            .configure(params.oversampling.value().stages(), params.lookahead_on.value());
        if latency != self.latency {
            self.latency = latency;
            context.set_latency_samples(latency as u32);
            self.shared.latency.store(latency as u32, Ordering::Relaxed);
        }

        let sidechain = aux
            .inputs
            .first()
            .map(|b| b.as_slice_immutable())
            .filter(|s| !s.is_empty() && s[0].len() >= num_samples);
        let editor_open = self.editor_state.is_open();
        let bypass_target = if params.bypass.value() { 1.0 } else { 0.0 };
        let bypass_step = 1.0 / (0.01 * self.sample_rate);
        let history_hop = (self.sample_rate / HISTORY_RATE) as usize;
        let io = buffer.as_slice();
        let s = &self.shared;

        let mut start = 0;
        while start < num_samples {
            let len = BLOCK.min(num_samples - start);
            let settings = self.settings();
            self.engine.set(&settings);
            for i in start..start + len {
                let in_gain = util::db_to_gain(params.input_level.smoothed.next());
                let in_bal = balance(params.input_pan.smoothed.next());
                let out_gain = util::db_to_gain(params.output_level.smoothed.next());
                let out_bal = balance(params.output_pan.smoothed.next());

                let mut raw = [io[0][i], if channels > 1 { io[1][i] } else { io[0][i] }];
                if self.test_signal {
                    raw = test_sample(&mut self.test_n, self.sample_rate);
                }
                let input = if channels > 1 {
                    [raw[0] * in_gain * in_bal[0], raw[1] * in_gain * in_bal[1]]
                } else {
                    [raw[0] * in_gain; 2]
                };
                let sc = sidechain.map(|sc| [sc[0][i], sc[sc.len().min(2) - 1][i]]);
                let wet = self.engine.process(input, sc);
                let dry = self.engine.bypass_signal(raw);
                self.bypass_mix += (bypass_target - self.bypass_mix).clamp(-bypass_step, bypass_step);
                for c in 0..channels {
                    let out = if channels > 1 { wet[c] * out_gain * out_bal[c] } else { wet[c] * out_gain };
                    io[c][i] = out * (1.0 - self.bypass_mix) + dry[c] * self.bypass_mix;
                    s.output_peak[c].fetch_max(io[c][i].abs(), Ordering::Relaxed);
                }

                if editor_open {
                    let _ = self.producers.trigger.push(self.engine.trigger_out);
                    let peak = input[0].abs().max(input[channels - 1].abs());
                    self.history.input_db = self.history.input_db.max(util::gain_to_db(peak));
                    self.history_count += 1;
                    if self.history_count >= history_hop {
                        let m = self.engine.take_meters();
                        self.history.reduction_db = m.reduction_db;
                        s.reduction_db.fetch_max(m.reduction_db, Ordering::Relaxed);
                        s.detector_db.fetch_max(m.detector_db, Ordering::Relaxed);
                        let _ = self.producers.levels.push(self.history);
                        self.history = LevelFrame::EMPTY;
                        self.history_count = 0;
                    }
                }
            }
            start += len;
        }

        if editor_open {
            self.repaint_counter += num_samples;
            if self.repaint_counter as f32 > self.sample_rate / 60.0 {
                self.repaint_counter = 0;
                s.repaint.request_repaint();
            }
        }

        ProcessStatus::Normal
    }
}

impl ClapPlugin for Shush {
    const CLAP_ID: &'static str = "com.fantasticplugins.shush";
    const CLAP_DESCRIPTION: Option<&'static str> =
        Some("De-esser with intelligent single vocal detection and split band processing");
    const CLAP_MANUAL_URL: Option<&'static str> = None;
    const CLAP_SUPPORT_URL: Option<&'static str> = None;
    const CLAP_FEATURES: &'static [ClapFeature] = &[
        ClapFeature::AudioEffect,
        ClapFeature::Custom("de-esser"),
        ClapFeature::Compressor,
        ClapFeature::Stereo,
        ClapFeature::Mono,
    ];
}

impl Vst3Plugin for Shush {
    const VST3_CLASS_ID: [u8; 16] = *b"FantasticShush01";
    const VST3_SUBCATEGORIES: &'static [Vst3SubCategory] =
        &[Vst3SubCategory::Fx, Vst3SubCategory::Dynamics];
}

nice_export_clap!(Shush);
nice_export_vst3!(Shush);
