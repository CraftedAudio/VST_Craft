//! Canopy: a true peak limiter with multiple styles, loudness metering and dithering.

mod editor;
mod engine;
mod factory;
mod params;
mod shared;

use engine::{model, BlockSettings, Engine};
use craft_dsp::loudness::LoudnessAnalyzer;
use craft_dsp::truepeak::TruePeakDetector;
use nice_plug::prelude::*;
use nice_plug_egui::EguiEditorState;
use params::CanopyParams;
use shared::{LevelFrame, Shared};
use std::sync::atomic::Ordering;
use std::sync::Arc;

const BLOCK: usize = 32;
const HISTORY_RATE: f32 = 200.0;

pub struct Canopy {
    params: Arc<CanopyParams>,
    shared: Arc<Shared>,
    editor_state: Arc<EguiEditorState>,
    levels: rtrb::Producer<LevelFrame>,

    engine: Engine,
    sample_rate: f32,
    stereo: bool,
    latency: usize,
    loudness: LoudnessAnalyzer,
    true_peak_meters: [TruePeakDetector; 2],
    bypass_mix: f32,
    was_playing: bool,

    history_count: usize,
    history: LevelFrame,
    repaint_counter: usize,

    /// Debug builds only: replace the input with a synthetic beat when `FP_TEST_SIGNAL` is set,
    /// so the standalone's dummy backend can exercise the meters and display.
    test_signal: bool,
    test_n: u64,
}

impl Default for Canopy {
    fn default() -> Self {
        let (levels, consumer) = rtrb::RingBuffer::new(4096);
        let params = Arc::new(CanopyParams::default());
        // New instances start from the user's "Default Setting" preset; a host restoring a
        // saved project overrides this afterwards
        craft_gui::presets::load_default_at_startup(params.as_ref(), factory::PLUGIN, factory::NOT_IN_PRESETS);
        Self {
            params,
            shared: Arc::new(Shared::new(consumer)),
            editor_state: editor::default_state(),
            levels,
            engine: Engine::new(48_000.0, true),
            sample_rate: 48_000.0,
            stereo: true,
            latency: 0,
            loudness: LoudnessAnalyzer::new(48_000.0),
            true_peak_meters: Default::default(),
            bypass_mix: 0.0,
            was_playing: false,
            history_count: 0,
            history: LevelFrame::EMPTY,
            repaint_counter: 0,
            test_signal: cfg!(debug_assertions) && std::env::var_os("FP_TEST_SIGNAL").is_some(),
            test_n: 0,
        }
    }
}

fn test_sample(n: &mut u64, sample_rate: f32) -> [f32; 2] {
    {
        let t = (*n as f64 / sample_rate as f64) as f32;
        *n += 1;
        let beat = (t * 2.0).fract();
        let kick = (-beat * 18.0).exp() * (std::f32::consts::TAU * 55.0 * t).sin();
        let swell = 0.25 + 0.15 * (std::f32::consts::TAU * 0.1 * t).sin();
        let tone = swell * (std::f32::consts::TAU * 220.0 * t).sin();
        let v = 0.6 * kick + tone;
        [v, v * 0.9]
    }
}

impl Canopy {
    fn block_settings(&self) -> BlockSettings {
        let p = &self.params;
        BlockSettings {
            model: model(p.style.value()),
            ceiling: util::db_to_gain(p.output.smoothed.previous_value()),
            lookahead_ms: p.lookahead.value(),
            attack_ms: p.attack.value(),
            release_ms: p.release.value(),
            link_transient: p.link_transient.value() / 100.0,
            link_release: p.link_release.value() / 100.0,
            true_peak: p.true_peak.value(),
            dc_filter: p.dc_filter.value(),
            sidechain: p.sidechain_trigger.value(),
            unity_gain: p.unity_gain.value(),
            audition: p.audition.value(),
            dither: p.dither.value().bits().map(|bits| (bits, p.shaping.value().shaping())),
        }
    }
}

impl Plugin for Canopy {
    const NAME: &'static str = "Canopy";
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

    type Editor = nice_plug_egui::EguiEditor<editor::CanopyEditor>;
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
        let channels = audio_io_layout
            .main_output_channels
            .map(NonZeroU32::get)
            .unwrap_or(2);
        self.stereo = channels >= 2;
        self.engine = Engine::new(self.sample_rate, self.stereo);
        self.latency = self
            .engine
            .configure(self.params.oversampling.value().stages(), self.params.true_peak.value());
        context.set_latency_samples(self.latency as u32);
        self.loudness = LoudnessAnalyzer::new(self.sample_rate as f64);
        self.shared.sample_rate.store(self.sample_rate, Ordering::Relaxed);
        self.shared.channels.store(channels, Ordering::Relaxed);
        self.shared.latency.store(self.latency as u32, Ordering::Relaxed);
        true
    }

    fn reset(&mut self) {
        self.engine.reset();
        self.true_peak_meters.iter_mut().for_each(TruePeakDetector::reset);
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
            .configure(params.oversampling.value().stages(), params.true_peak.value());
        if latency != self.latency {
            self.latency = latency;
            context.set_latency_samples(latency as u32);
            self.shared.latency.store(latency as u32, Ordering::Relaxed);
        }

        // Loudness reset requests from the editor, and the optional auto-reset on playback start
        let playing = context.transport().playing;
        let s = &self.shared;
        if s.reset_loudness.swap(false, Ordering::Relaxed)
            || (playing && !self.was_playing && s.auto_reset.load(Ordering::Relaxed))
        {
            self.loudness.reset();
            s.reset_meters.store(true, Ordering::Relaxed);
        }
        self.was_playing = playing;
        let paused = s.pause_loudness.load(Ordering::Relaxed);

        let sidechain = aux
            .inputs
            .first()
            .map(|b| b.as_slice_immutable())
            .filter(|s| !s.is_empty() && s[0].len() >= num_samples);
        let editor_open = self.editor_state.is_open();
        let bypass_target = if params.bypass.value() { 1.0 } else { 0.0 };
        let bypass_step = 1.0 / (0.01 * self.sample_rate);
        let history_hop = (self.sample_rate / HISTORY_RATE) as usize;
        let tp_metering = s.true_peak_metering.load(Ordering::Relaxed);
        let io = buffer.as_slice();

        let mut start = 0;
        while start < num_samples {
            let len = BLOCK.min(num_samples - start);
            let b = self.block_settings();
            for i in start..start + len {
                let gain = util::db_to_gain(params.gain.smoothed.next());
                let _ = params.output.smoothed.next();
                let mut input = [io[0][i], if channels > 1 { io[1][i] } else { io[0][i] }];
                if self.test_signal {
                    input = test_sample(&mut self.test_n, self.sample_rate);
                }
                let sc = sidechain.map(|sc| [sc[0][i], sc[sc.len().min(2) - 1][i]]);
                let (out, meters) = self.engine.process(input, sc, gain, &b);
                let dry = self.engine.bypass_signal(input);
                self.bypass_mix += (bypass_target - self.bypass_mix).clamp(-bypass_step, bypass_step);
                for c in 0..channels {
                    io[c][i] = out[c] * (1.0 - self.bypass_mix) + dry[c] * self.bypass_mix;
                }

                // Metering shows the limited output at its normal level
                let mut out_peak = [0.0f32; 2];
                for c in 0..channels {
                    let v = meters.output[c];
                    out_peak[c] = if tp_metering {
                        self.true_peak_meters[c].process(v)
                    } else {
                        v.abs()
                    };
                    s.output_peak[c].fetch_max(out_peak[c], Ordering::Relaxed);
                    s.input_peak[c].fetch_max(meters.input[c].abs(), Ordering::Relaxed);
                }
                s.gain_change.fetch_min(meters.gain_db, Ordering::Relaxed);
                if !paused && self.loudness.push(&meters.output[..channels]) {
                    s.publish_loudness(&self.loudness);
                }

                if editor_open {
                    let h = &mut self.history;
                    h.input_db = h.input_db.max(util::gain_to_db(meters.input[0].abs().max(meters.input[1].abs())));
                    h.output_db = h.output_db.max(util::gain_to_db(out_peak[0].max(out_peak[1])));
                    h.gain_db = h.gain_db.min(meters.gain_db);
                    self.history_count += 1;
                    if self.history_count >= history_hop {
                        h.loudness = self.loudness.short_term;
                        let _ = self.levels.push(*h);
                        *h = LevelFrame::EMPTY;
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

impl ClapPlugin for Canopy {
    const CLAP_ID: &'static str = "com.fantasticplugins.canopy";
    const CLAP_DESCRIPTION: Option<&'static str> =
        Some("True peak limiter with multiple styles, loudness metering and dithering");
    const CLAP_MANUAL_URL: Option<&'static str> = None;
    const CLAP_SUPPORT_URL: Option<&'static str> = None;
    const CLAP_FEATURES: &'static [ClapFeature] = &[
        ClapFeature::AudioEffect,
        ClapFeature::Limiter,
        ClapFeature::Mastering,
        ClapFeature::Stereo,
        ClapFeature::Mono,
    ];
}

impl Vst3Plugin for Canopy {
    const VST3_CLASS_ID: [u8; 16] = *b"FantasticCanopy1";
    const VST3_SUBCATEGORIES: &'static [Vst3SubCategory] =
        &[Vst3SubCategory::Fx, Vst3SubCategory::Dynamics, Vst3SubCategory::Mastering];
}

nice_export_clap!(Canopy);
nice_export_vst3!(Canopy);
