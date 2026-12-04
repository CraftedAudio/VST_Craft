//! C-FET 76 by Breakers Audio: a FET compressor/limiter in the style of the classic 1960s
//! units, with two revisions and the all-buttons mode.

mod editor;
mod factory;
mod params;
#[cfg(test)]
mod tuning;

use breakers_dsp::analog::{Color, Hum, Mains as DspMains};
use breakers_dsp::fet::{Fet, FetSettings, Ratio as FetRatio, Revision as FetRevision, OVERSAMPLE};
use craft_dsp::halfband_iir::Oversampler2x;
use breakers_kit::classic::{Mains, MeterLevels};
use nice_plug::prelude::*;
use nice_plug_egui::{EguiEditorState, RepaintNotifier};
use params::{level_gain, CFET76Params, Ratio, Revision, INPUT_GAIN_DB, OUTPUT_GAIN_DB};
use std::sync::Arc;

/// The product line this plugin belongs to (its badge is printed on the faceplate).
pub const SERIES: breakers_kit::Series = breakers_kit::series::CLASSICS;

const HUM_DB: f32 = -88.0;

/// State shared between the audio thread and the editor.
pub struct Shared {
    pub meter: MeterLevels,
    pub repaint: RepaintNotifier,
}

fn fet_settings(p: &CFET76Params) -> FetSettings {
    FetSettings {
        ratio: match p.ratio.value() {
            Ratio::R4 => FetRatio::R4,
            Ratio::R8 => FetRatio::R8,
            Ratio::R12 => FetRatio::R12,
            Ratio::R20 => FetRatio::R20,
            Ratio::All => FetRatio::All,
        },
        attack: p.attack.value(),
        release: p.release.value(),
        revision: match p.revision.value() {
            Revision::Bluey => FetRevision::Early,
            Revision::Blacky => FetRevision::LowNoise,
        },
    }
}

pub struct CFET76 {
    params: Arc<CFET76Params>,
    shared: Arc<Shared>,
    editor_state: Arc<EguiEditorState>,
    fet: Fet,
    color: [Color; 2],
    /// Two cascaded 2x stages per channel (4x), minimum phase, so no latency.
    os: [[Oversampler2x; 2]; 2],
    hum: Hum,
    sample_rate: f32,
    bypass_mix: f32,
    repaint_counter: usize,
    /// Debug builds only: replace the input with drum hits when `FP_TEST_SIGNAL` is set.
    test_signal: bool,
    test_n: u64,
}

impl Default for CFET76 {
    fn default() -> Self {
        let params = Arc::new(CFET76Params::default());
        craft_gui::presets::load_default_at_startup(params.as_ref(), factory::PLUGIN, factory::NOT_IN_PRESETS);
        Self {
            params,
            shared: Arc::new(Shared { meter: MeterLevels::default(), repaint: RepaintNotifier::new() }),
            editor_state: editor::default_state(),
            fet: Fet::new(48_000.0 * OVERSAMPLE as f32),
            color: [Color::oversampled(OVERSAMPLE), Color::oversampled(OVERSAMPLE)],
            os: Default::default(),
            hum: Hum::new(48_000.0, 0x76_76_76),
            sample_rate: 48_000.0,
            bypass_mix: 0.0,
            repaint_counter: 0,
            test_signal: cfg!(debug_assertions) && std::env::var_os("FP_TEST_SIGNAL").is_some(),
            test_n: 0,
        }
    }
}

/// Kick and snare hits over a bass line, around 0 VU.
fn test_sample(n: &mut u64, sample_rate: f32) -> f32 {
    let t = *n as f32 / sample_rate;
    *n += 1;
    let beat = (t * 2.0).fract();
    let kick = 0.5 * (-beat * 18.0).exp() * (std::f32::consts::TAU * 55.0 * t).sin();
    let snare_phase = ((t * 2.0) + 0.5).fract();
    let noise = ((*n as f32 * 12.9898).sin() * 43758.547).rem_euclid(1.0) * 2.0 - 1.0;
    let snare = 0.3 * (-snare_phase * 25.0).exp() * noise;
    let bass = 0.12 * (std::f32::consts::TAU * 82.0 * t).sin();
    kick + snare + bass
}

impl Plugin for CFET76 {
    const NAME: &'static str = "C-FET 76";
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

    type Editor = nice_plug_egui::EguiEditor<editor::CFET76Editor>;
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
        self.fet = Fet::new(self.sample_rate * OVERSAMPLE as f32);
        self.hum = Hum::new(self.sample_rate, 0x76_76_76);
        true
    }

    fn reset(&mut self) {
        self.fet.reset();
        self.color.iter_mut().for_each(Color::reset);
        self.os.iter_mut().flatten().for_each(Oversampler2x::reset);
        self.bypass_mix = if self.params.bypass.value() { 1.0 } else { 0.0 };
    }

    fn process(&mut self, buffer: &mut Buffer, _aux: &mut AuxiliaryBuffers, _context: &mut impl ProcessContext<Self>) -> ProcessStatus {
        let num_samples = buffer.samples();
        let channels = buffer.channels().min(2);
        if num_samples == 0 || channels == 0 {
            return ProcessStatus::Normal;
        }
        let p = self.params.clone();
        let settings = fet_settings(&p);
        self.fet.set(&settings);
        let (_, even, odd, noise_db) = settings.revision.character();
        let all = settings.ratio == FetRatio::All;
        let comp_on = !p.comp_off.value();
        let mains = match p.analog.value() {
            Mains::Hz50 => DspMains::Hz50,
            Mains::Hz60 => DspMains::Hz60,
            Mains::Off => DspMains::Off,
        };
        let bypass_target = if p.bypass.value() { 1.0 } else { 0.0 };
        let bypass_step = 1.0 / (0.01 * self.sample_rate);
        let (mut in_ms, mut out_ms, mut max_gr) = (0.0f32, 0.0f32, 0.0f32);
        let io = buffer.as_slice();
        for i in 0..num_samples {
            let in_gain = level_gain(p.input.smoothed.next(), INPUT_GAIN_DB);
            let out_gain = level_gain(p.output.smoothed.next(), OUTPUT_GAIN_DB);
            let mut x = [io[0][i], io[channels - 1][i]];
            if self.test_signal {
                let v = test_sample(&mut self.test_n, self.sample_rate);
                x = [v, v];
            }
            let driven = [x[0] * in_gain, x[1] * in_gain];
            // The gain cell and the amplifiers run at 4x: the fastest attack moves the gain
            // within a cycle, and the saturation makes harmonics, both of which would alias
            let mut up = [[0.0f32; OVERSAMPLE]; 2];
            for c in 0..2 {
                let [a, b] = self.os[c][0].up(driven[c]);
                let [a0, a1] = self.os[c][1].up(a);
                let [b0, b1] = self.os[c][1].up(b);
                up[c] = [a0, a1, b0, b1];
            }
            for k in 0..OVERSAMPLE {
                let (y, gr) = if comp_on { self.fet.process([up[0][k], up[1][k]]) } else { ([up[0][k], up[1][k]], 0.0) };
                // The FET and amplifiers color more as they work harder; All mode most of all
                let work = gr / 20.0;
                let (even, odd) = if all { (even * 2.5 + 0.02 * work, odd * 1.6 + 0.4 * work) } else { (even + 0.01 * work, odd + 0.2 * work) };
                for c in 0..2 {
                    up[c][k] = self.color[c].process(y[c], even, odd);
                }
                max_gr = max_gr.max(gr);
            }
            let mut wet = [0.0f32; 2];
            for c in 0..2 {
                let a = self.os[c][1].down([up[c][0], up[c][1]]);
                let b = self.os[c][1].down([up[c][2], up[c][3]]);
                wet[c] = self.os[c][0].down([a, b]);
            }
            let n = self.hum.next(mains, HUM_DB, noise_db);
            self.bypass_mix += (bypass_target - self.bypass_mix).clamp(-bypass_step, bypass_step);
            for c in 0..channels {
                let y = wet[c] * out_gain + n;
                io[c][i] = y * (1.0 - self.bypass_mix) + x[c] * self.bypass_mix;
                in_ms += x[c] * x[c];
                out_ms += io[c][i] * io[c][i];
            }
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

impl ClapPlugin for CFET76 {
    const CLAP_ID: &'static str = "com.breakersaudio.c-fet-76";
    const CLAP_DESCRIPTION: Option<&'static str> = Some("FET compressor/limiter with two revisions and the all-buttons mode");
    const CLAP_MANUAL_URL: Option<&'static str> = None;
    const CLAP_SUPPORT_URL: Option<&'static str> = None;
    const CLAP_FEATURES: &'static [ClapFeature] = &[ClapFeature::AudioEffect, ClapFeature::Compressor, ClapFeature::Limiter, ClapFeature::Stereo, ClapFeature::Mono];
}

impl Vst3Plugin for CFET76 {
    const VST3_CLASS_ID: [u8; 16] = *b"BreakersCFET7601";
    const VST3_SUBCATEGORIES: &'static [Vst3SubCategory] = &[Vst3SubCategory::Fx, Vst3SubCategory::Dynamics];
}

nice_export_clap!(CFET76);
nice_export_vst3!(CFET76);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_are_about_unity_below_threshold() {
        // Input -30 and Output -18 cancel their amplifiers
        let p = CFET76Params::default();
        let g = level_gain(p.input.value(), INPUT_GAIN_DB) * level_gain(p.output.value(), OUTPUT_GAIN_DB);
        assert!((g - 1.0).abs() < 1e-4);
    }
}
