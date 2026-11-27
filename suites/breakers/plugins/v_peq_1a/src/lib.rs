//! V-PEQ 1A by Breakers Audio: a passive tube program equalizer of the 1950s, with the
//! boost-and-cut low shelf trick, a high bell with bandwidth and a high shelf cut.

mod editor;
mod factory;
mod params;

use atomic_float::AtomicF32;
use breakers_dsp::analog::{Hum, Mains as DspMains};
use breakers_dsp::passive::{PassiveEq, PassiveSettings};
use breakers_kit::classic::Mains;
use nice_plug::prelude::*;
use nice_plug_egui::{EguiEditorState, RepaintNotifier};
use params::VPEQ1AParams;
use std::sync::atomic::Ordering;
use std::sync::Arc;

/// The product line this plugin belongs to (its badge is printed on the faceplate).
pub const SERIES: breakers_kit::Series = breakers_kit::series::VINTAGE;

const BLOCK: usize = 32;

/// State shared between the audio thread and the editor.
pub struct Shared {
    /// Output peak since the editor last read it (linear).
    pub output_peak: AtomicF32,
    pub repaint: RepaintNotifier,
}

pub fn settings(p: &VPEQ1AParams, smoothed: bool) -> PassiveSettings {
    let v = |f: &FloatParam| if smoothed { f.smoothed.next_step(BLOCK as u32) } else { f.value() };
    PassiveSettings {
        low_boost: v(&p.low_boost),
        low_atten: v(&p.low_atten),
        low_freq: p.low_freq.value() as usize,
        high_boost: v(&p.high_boost),
        bandwidth: v(&p.bandwidth),
        high_boost_freq: p.high_freq.value() as usize,
        high_atten: v(&p.high_atten),
        high_atten_freq: p.atten_sel.value() as usize,
        eq_in: p.eq_in.value(),
    }
}

pub struct VPEQ1A {
    params: Arc<VPEQ1AParams>,
    shared: Arc<Shared>,
    editor_state: Arc<EguiEditorState>,
    eq: PassiveEq,
    hum: Hum,
    sample_rate: f32,
    bypass_mix: f32,
    repaint_counter: usize,
    /// Debug builds only: replace the input with a mix-like test signal when `FP_TEST_SIGNAL` is set.
    test_signal: bool,
    test_n: u64,
}

impl Default for VPEQ1A {
    fn default() -> Self {
        let params = Arc::new(VPEQ1AParams::default());
        craft_gui::presets::load_default_at_startup(params.as_ref(), factory::PLUGIN, factory::NOT_IN_PRESETS);
        Self {
            params,
            shared: Arc::new(Shared { output_peak: AtomicF32::new(0.0), repaint: RepaintNotifier::new() }),
            editor_state: editor::default_state(),
            eq: PassiveEq::new(48_000.0),
            hum: Hum::new(48_000.0, 0xE0_1A),
            sample_rate: 48_000.0,
            bypass_mix: 0.0,
            repaint_counter: 0,
            test_signal: cfg!(debug_assertions) && std::env::var_os("FP_TEST_SIGNAL").is_some(),
            test_n: 0,
        }
    }
}

/// Bass, chords and hats.
fn test_sample(n: &mut u64, sample_rate: f32) -> f32 {
    let t = *n as f32 / sample_rate;
    *n += 1;
    let noise = ((*n as f32 * 12.9898).sin() * 43758.547).rem_euclid(1.0) * 2.0 - 1.0;
    let hat = 0.05 * (-(t * 4.0).fract() * 30.0).exp() * noise;
    let bass = 0.2 * (std::f32::consts::TAU * 55.0 * t).sin();
    let chord = 0.08 * ((std::f32::consts::TAU * 330.0 * t).sin() + (std::f32::consts::TAU * 415.0 * t).sin());
    bass + chord + hat
}

impl Plugin for VPEQ1A {
    const NAME: &'static str = "V-PEQ 1A";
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

    type Editor = nice_plug_egui::EguiEditor<editor::VPEQ1AEditor>;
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
        self.eq = PassiveEq::new(self.sample_rate);
        self.hum = Hum::new(self.sample_rate, 0xE0_1A);
        true
    }

    fn reset(&mut self) {
        self.eq.reset();
        self.bypass_mix = if self.params.bypass.value() { 1.0 } else { 0.0 };
    }

    fn process(&mut self, buffer: &mut Buffer, _aux: &mut AuxiliaryBuffers, _context: &mut impl ProcessContext<Self>) -> ProcessStatus {
        let num_samples = buffer.samples();
        let channels = buffer.channels().min(2);
        if num_samples == 0 || channels == 0 {
            return ProcessStatus::Normal;
        }
        let p = self.params.clone();
        let mains = match p.mains.value() {
            Mains::Hz50 => DspMains::Hz50,
            Mains::Hz60 => DspMains::Hz60,
            Mains::Off => DspMains::Off,
        };
        let bypass_target = if p.bypass.value() { 1.0 } else { 0.0 };
        let bypass_step = 1.0 / (0.01 * self.sample_rate);
        let mut peak = 0.0f32;
        let io = buffer.as_slice();
        for i in 0..num_samples {
            if i % BLOCK == 0 {
                self.eq.set(&settings(&p, true));
            }
            let gain = util::db_to_gain(p.gain.smoothed.next());
            let mut x = [io[0][i], io[channels - 1][i]];
            if self.test_signal {
                let v = test_sample(&mut self.test_n, self.sample_rate);
                x = [v, v];
            }
            let y = self.eq.process(x, channels);
            let n = self.hum.next(mains, -92.0, -100.0);
            self.bypass_mix += (bypass_target - self.bypass_mix).clamp(-bypass_step, bypass_step);
            for c in 0..channels {
                io[c][i] = ((y[c] + n) * gain) * (1.0 - self.bypass_mix) + x[c] * self.bypass_mix;
                peak = peak.max(io[c][i].abs());
            }
        }

        if self.editor_state.is_open() {
            self.shared.output_peak.fetch_max(peak, Ordering::Relaxed);
            self.repaint_counter += num_samples;
            if self.repaint_counter as f32 > self.sample_rate / 60.0 {
                self.repaint_counter = 0;
                self.shared.repaint.request_repaint();
            }
        }
        ProcessStatus::Normal
    }
}

impl ClapPlugin for VPEQ1A {
    const CLAP_ID: &'static str = "com.breakersaudio.v-peq-1a";
    const CLAP_DESCRIPTION: Option<&'static str> = Some("Passive tube program equalizer with the boost-and-cut low shelf");
    const CLAP_MANUAL_URL: Option<&'static str> = None;
    const CLAP_SUPPORT_URL: Option<&'static str> = None;
    const CLAP_FEATURES: &'static [ClapFeature] = &[ClapFeature::AudioEffect, ClapFeature::Equalizer, ClapFeature::Stereo, ClapFeature::Mono];
}

impl Vst3Plugin for VPEQ1A {
    const VST3_CLASS_ID: [u8; 16] = *b"BreakersVPEQ1A01";
    const VST3_SUBCATEGORIES: &'static [Vst3SubCategory] = &[Vst3SubCategory::Fx, Vst3SubCategory::Eq];
}

nice_export_clap!(VPEQ1A);
nice_export_vst3!(VPEQ1A);
