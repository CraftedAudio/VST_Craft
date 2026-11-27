//! Cellar: an algorithmic reverb with stepless room models, Decay Rate EQ and Post EQ.

mod editor;
pub mod engine;
mod factory;
mod params;
mod shared;

use engine::curve::{CurveSettings, DecayBand};
use engine::post::PostBand;
use engine::{Engine, Settings};
use nice_plug::prelude::*;
use nice_plug_egui::EguiEditorState;
use params::{CellarParams, NUM_DECAY_BANDS, NUM_POST_BANDS};
use shared::{Producers, Shared};
use std::sync::atomic::Ordering;
use std::sync::Arc;

const BLOCK: usize = 32;

pub struct Cellar {
    params: Arc<CellarParams>,
    shared: Arc<Shared>,
    editor_state: Arc<EguiEditorState>,
    producers: Producers,

    engine: Engine,
    sample_rate: f32,
    stereo: bool,
    bypass_mix: f32,
    repaint_counter: usize,

    /// Debug builds only: replace the input with short synthetic hits when `FP_TEST_SIGNAL` is
    /// set, so the standalone's dummy backend can exercise the displays.
    test_signal: bool,
    test_n: u64,
}

impl Default for Cellar {
    fn default() -> Self {
        let (producers, streams) = shared::streams();
        let params = Arc::new(CellarParams::default());
        craft_gui::presets::load_default_at_startup(params.as_ref(), factory::PLUGIN, factory::NOT_IN_PRESETS);
        Self {
            params,
            shared: Arc::new(Shared::new(streams)),
            editor_state: editor::default_state(),
            producers,
            engine: Engine::new(48_000.0, true),
            sample_rate: 48_000.0,
            stereo: true,
            bypass_mix: 0.0,
            repaint_counter: 0,
            test_signal: cfg!(debug_assertions) && std::env::var_os("FP_TEST_SIGNAL").is_some(),
            test_n: 0,
        }
    }
}

/// Short plucked notes, one per second.
fn test_sample(n: &mut u64, sample_rate: f32) -> [f32; 2] {
    let t = (*n as f64 / sample_rate as f64) as f32;
    *n += 1;
    let tau = std::f32::consts::TAU;
    let phase = t.fract();
    let notes = [220.0, 330.0, 277.0, 440.0];
    let f = notes[(t as usize) % notes.len()];
    let env = (-phase * 25.0).exp();
    let v = 0.4 * env * ((tau * f * t).sin() + 0.4 * (tau * 3.0 * f * t).sin() + 0.2 * (tau * 7.0 * f * t).sin());
    [v, 0.8 * v]
}

fn balance(pan: f32) -> [f32; 2] {
    [(1.0 - pan).min(1.0), (1.0 + pan).min(1.0)]
}

/// The decay curve settings from the parameters (also used by the editor).
pub(crate) fn curve_settings(p: &CellarParams, space: f32, decay_rate: f32) -> CurveSettings {
    let mut bands = [None; NUM_DECAY_BANDS];
    for (out, b) in bands.iter_mut().zip(&p.decay_bands) {
        if b.used.value() && b.enabled.value() {
            *out = Some(DecayBand {
                shape: b.shape.value(),
                freq: b.freq.value(),
                rate_oct: b.rate.value(),
                q: b.q.value(),
            });
        }
    }
    CurveSettings {
        space,
        decay_rate: decay_rate / 100.0,
        brightness: p.brightness.value() / 100.0,
        style: p.style.value(),
        bands,
    }
}

pub(crate) fn post_bands(p: &CellarParams) -> [Option<PostBand>; NUM_POST_BANDS] {
    let mut bands = [None; NUM_POST_BANDS];
    for (out, b) in bands.iter_mut().zip(&p.post_bands) {
        if b.used.value() && b.enabled.value() {
            *out = Some(PostBand {
                shape: b.shape.value(),
                freq: b.freq.value(),
                gain: b.gain.value(),
                q: b.q.value(),
                slope: b.slope.value().db(),
                placement: b.placement.value(),
            });
        }
    }
    bands
}

/// A synced time in ms, or `None` when the sync is off.
pub(crate) fn synced_ms(sync: params::Sync, tempo: f64) -> Option<f32> {
    sync.beats().map(|b| (b * 60.0 / tempo.max(1.0) * 1000.0) as f32)
}

impl Cellar {
    fn settings(&self, tempo: f64) -> Settings {
        let p = &self.params;
        let step = BLOCK as u32;
        let predelay_ms = match synced_ms(p.predelay_sync.value(), tempo) {
            Some(ms) => ms * p.predelay_offset.value() / 100.0,
            None => p.predelay.smoothed.next_step(step),
        };
        let gate_ms = p
            .gate
            .value()
            .then(|| synced_ms(p.gate_sync.value(), tempo).unwrap_or(p.gate_time.value()));
        Settings {
            curve: curve_settings(p, p.space.smoothed.next_step(step), p.decay_rate.smoothed.next_step(step)),
            predelay_ms: predelay_ms.min(params::MAX_PREDELAY_MS),
            character: p.character.smoothed.next_step(step) / 100.0,
            thickness: p.thickness.smoothed.next_step(step) / 100.0,
            distance: p.distance.smoothed.next_step(step) / 100.0,
            width: p.width.smoothed.next_step(step) / 100.0,
            ducking: p.ducking.smoothed.next_step(step) / 100.0,
            gate_ms,
            freeze: p.freeze.value(),
            mix: p.mix.smoothed.next_step(step) / 100.0,
            post: post_bands(p),
        }
    }
}

impl Plugin for Cellar {
    const NAME: &'static str = "Cellar";
    const VENDOR: &'static str = fantastic_kit::SUITE.vendor;
    const URL: &'static str = fantastic_kit::SUITE.url;
    const EMAIL: &'static str = fantastic_kit::SUITE.email;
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
        AudioIOLayout {
            main_input_channels: NonZeroU32::new(1),
            main_output_channels: NonZeroU32::new(2),
            ..AudioIOLayout::const_default()
        },
    ];

    type Editor = nice_plug_egui::EguiEditor<editor::CellarEditor>;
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
        _context: &mut impl ActivateContext<Self>,
    ) -> bool {
        self.sample_rate = buffer_config.sample_rate;
        let channels = audio_io_layout.main_output_channels.map(NonZeroU32::get).unwrap_or(2);
        self.stereo = channels >= 2;
        self.engine = Engine::new(self.sample_rate, self.stereo);
        self.shared.sample_rate.store(self.sample_rate, Ordering::Relaxed);
        self.shared.channels.store(channels, Ordering::Relaxed);
        true
    }

    fn reset(&mut self) {
        self.engine.reset();
        self.bypass_mix = if self.params.bypass.value() { 1.0 } else { 0.0 };
    }

    fn process(
        &mut self,
        buffer: &mut Buffer,
        _aux: &mut AuxiliaryBuffers,
        context: &mut impl ProcessContext<Self>,
    ) -> ProcessStatus {
        let num_samples = buffer.samples();
        let channels = buffer.channels().min(2);
        if num_samples == 0 || channels == 0 {
            return ProcessStatus::Normal;
        }
        let params = self.params.clone();
        let tempo = context.transport().tempo.unwrap_or(120.0);
        self.shared.tempo.store(tempo as f32, Ordering::Relaxed);
        let editor_open = self.editor_state.is_open();
        let bypass_target = if params.bypass.value() { 1.0 } else { 0.0 };
        let bypass_step = 1.0 / (0.01 * self.sample_rate);
        let io = buffer.as_slice();
        let s = &self.shared;

        let mut start = 0;
        while start < num_samples {
            let len = BLOCK.min(num_samples - start);
            let settings = self.settings(tempo);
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
                let wet = self.engine.process(input);
                self.bypass_mix += (bypass_target - self.bypass_mix).clamp(-bypass_step, bypass_step);
                for c in 0..channels {
                    let out = if channels > 1 { wet[c] * out_gain * out_bal[c] } else { wet[c] * out_gain };
                    io[c][i] = out * (1.0 - self.bypass_mix) + raw[c] * self.bypass_mix;
                    s.output_peak[c].fetch_max(io[c][i].abs(), Ordering::Relaxed);
                }
                if editor_open {
                    let mono = |v: [f32; 2]| if channels > 1 { 0.5 * (v[0] + v[1]) } else { v[0] };
                    let p = &mut self.producers;
                    let _ = p.input.push(mono(input));
                    let _ = p.output.push(mono([io[0][i], io[channels - 1][i]]));
                    let _ = p.wet.push(self.engine.wet_out);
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

impl ClapPlugin for Cellar {
    const CLAP_ID: &'static str = "com.fantasticplugins.cellar";
    const CLAP_DESCRIPTION: Option<&'static str> =
        Some("Algorithmic reverb with stepless room models, Decay Rate EQ and Post EQ");
    const CLAP_MANUAL_URL: Option<&'static str> = None;
    const CLAP_SUPPORT_URL: Option<&'static str> = None;
    const CLAP_FEATURES: &'static [ClapFeature] = &[
        ClapFeature::AudioEffect,
        ClapFeature::Reverb,
        ClapFeature::Stereo,
        ClapFeature::Mono,
    ];
}

impl Vst3Plugin for Cellar {
    const VST3_CLASS_ID: [u8; 16] = *b"FantasticCellar1";
    const VST3_SUBCATEGORIES: &'static [Vst3SubCategory] = &[Vst3SubCategory::Fx, Vst3SubCategory::Reverb];
}

nice_export_clap!(Cellar);
nice_export_vst3!(Cellar);
