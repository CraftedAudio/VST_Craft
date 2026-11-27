//! C-Opto 3A by Breakers Audio: a solid-state opto compressor/limiter in the style of the
//! classic late-1960s leveling amplifiers.

mod editor;
mod factory;
mod params;

use breakers_dsp::analog::Mains as DspMains;
use breakers_dsp::opto::{OptoSettings, OptoUnit, UnitCharacter, SOLID_STATE};
use breakers_kit::classic::{Mains, MeterLevels};
use nice_plug::prelude::*;
use nice_plug_egui::{EguiEditorState, RepaintNotifier};
use params::{gain_db, threshold, COpto3AParams, Mode};
use std::sync::Arc;

/// The product line this plugin belongs to (its badge is printed on the faceplate).
pub const SERIES: breakers_kit::Series = breakers_kit::series::CLASSICS;

/// Solid-state output stage: cleaner, mostly odd harmonics, a quieter power supply.
const CHARACTER: UnitCharacter = UnitCharacter { even: 0.02, odd: 1.0, hum_db: -90.0, noise_db: -98.0 };

/// State shared between the audio thread and the editor.
pub struct Shared {
    pub meter: MeterLevels,
    pub repaint: RepaintNotifier,
}

pub fn dsp_mains(m: Mains) -> DspMains {
    match m {
        Mains::Hz50 => DspMains::Hz50,
        Mains::Hz60 => DspMains::Hz60,
        Mains::Off => DspMains::Off,
    }
}

pub struct COpto3A {
    params: Arc<COpto3AParams>,
    shared: Arc<Shared>,
    editor_state: Arc<EguiEditorState>,
    unit: OptoUnit,
    sample_rate: f32,
    bypass_mix: f32,
    repaint_counter: usize,
    /// Debug builds only: replace the input with a vocal-like test signal when `FP_TEST_SIGNAL` is set.
    test_signal: bool,
    test_n: u64,
}

impl Default for COpto3A {
    fn default() -> Self {
        let params = Arc::new(COpto3AParams::default());
        craft_gui::presets::load_default_at_startup(params.as_ref(), factory::PLUGIN, factory::NOT_IN_PRESETS);
        Self {
            params,
            shared: Arc::new(Shared { meter: MeterLevels::default(), repaint: RepaintNotifier::new() }),
            editor_state: editor::default_state(),
            unit: OptoUnit::new(48_000.0, SOLID_STATE, CHARACTER),
            sample_rate: 48_000.0,
            bypass_mix: 0.0,
            repaint_counter: 0,
            test_signal: cfg!(debug_assertions) && std::env::var_os("FP_TEST_SIGNAL").is_some(),
            test_n: 0,
        }
    }
}

/// Phrases of a harmonic tone that swell and fall (around 0 VU).
fn test_sample(n: &mut u64, sample_rate: f32) -> f32 {
    let t = *n as f32 / sample_rate;
    *n += 1;
    let env = 0.5 + 0.5 * (t * 0.7 * std::f32::consts::TAU).sin().max(-0.6);
    let ph = (180.0 * t).fract() * std::f32::consts::TAU;
    0.25 * env * (ph.sin() + 0.5 * (2.0 * ph).sin() + 0.3 * (3.0 * ph).sin())
}

impl Plugin for COpto3A {
    const NAME: &'static str = "C-Opto 3A";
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

    type Editor = nice_plug_egui::EguiEditor<editor::COpto3AEditor>;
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
        self.unit = OptoUnit::new(self.sample_rate, SOLID_STATE, CHARACTER);
        true
    }

    fn reset(&mut self) {
        self.unit.reset();
        self.bypass_mix = if self.params.bypass.value() { 1.0 } else { 0.0 };
    }

    fn process(&mut self, buffer: &mut Buffer, _aux: &mut AuxiliaryBuffers, _context: &mut impl ProcessContext<Self>) -> ProcessStatus {
        let num_samples = buffer.samples();
        let channels = buffer.channels().min(2);
        if num_samples == 0 || channels == 0 {
            return ProcessStatus::Normal;
        }
        let p = self.params.clone();
        let mains = dsp_mains(p.analog.value());
        let limit = p.mode.value() == Mode::Limit;
        let hi_freq = p.hi_freq.value() / 100.0;
        let bypass_target = if p.bypass.value() { 1.0 } else { 0.0 };
        let bypass_step = 1.0 / (0.01 * self.sample_rate);
        let (mut in_ms, mut out_ms, mut max_gr) = (0.0f32, 0.0f32, 0.0f32);
        let io = buffer.as_slice();
        for i in 0..num_samples {
            if i % 32 == 0 {
                let pr = p.peak_reduction.smoothed.next_step(32);
                self.unit.cell.set(&OptoSettings { threshold: threshold(pr), limit, hi_freq });
            }
            let makeup = util::db_to_gain(gain_db(p.gain.smoothed.next()));
            let mut x = [io[0][i], io[channels - 1][i]];
            if self.test_signal {
                let v = test_sample(&mut self.test_n, self.sample_rate);
                x = [v, v];
            }
            let (out, gr) = self.unit.process(x, channels, makeup, mains);
            self.bypass_mix += (bypass_target - self.bypass_mix).clamp(-bypass_step, bypass_step);
            for c in 0..channels {
                io[c][i] = out[c] * (1.0 - self.bypass_mix) + x[c] * self.bypass_mix;
                in_ms += x[c] * x[c];
                out_ms += io[c][i] * io[c][i];
            }
            max_gr = max_gr.max(gr);
        }

        if self.editor_state.is_open() {
            let n = (num_samples * channels) as f32;
            self.shared.meter.report(in_ms / n, out_ms / n, max_gr);
            self.repaint_counter += num_samples;
            if self.repaint_counter as f32 > self.sample_rate / 60.0 {
                self.repaint_counter = 0;
                self.shared.repaint.request_repaint();
            }
        }
        ProcessStatus::Normal
    }
}

impl ClapPlugin for COpto3A {
    const CLAP_ID: &'static str = "com.breakersaudio.c-opto-3a";
    const CLAP_DESCRIPTION: Option<&'static str> = Some("Solid-state opto compressor/limiter with program-dependent two-stage release");
    const CLAP_MANUAL_URL: Option<&'static str> = None;
    const CLAP_SUPPORT_URL: Option<&'static str> = None;
    const CLAP_FEATURES: &'static [ClapFeature] = &[ClapFeature::AudioEffect, ClapFeature::Compressor, ClapFeature::Limiter, ClapFeature::Stereo, ClapFeature::Mono];
}

impl Vst3Plugin for COpto3A {
    const VST3_CLASS_ID: [u8; 16] = *b"BreakersCOpt26BE";
    const VST3_SUBCATEGORIES: &'static [Vst3SubCategory] = &[Vst3SubCategory::Fx, Vst3SubCategory::Dynamics];
}

nice_export_clap!(COpto3A);
nice_export_vst3!(COpto3A);
