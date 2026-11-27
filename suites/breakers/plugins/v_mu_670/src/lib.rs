//! V-Mu 670 by Breakers Audio: a stereo variable-mu tube limiter of the 1950s, with linked,
//! independent and lateral/vertical (mid/side) operation.

mod editor;
mod factory;
mod params;

use atomic_float::AtomicF32;
use breakers_dsp::analog::{Color, Hum, Mains as DspMains};
use breakers_dsp::varimu::VariMu;
use breakers_kit::classic::Mains;
use craft_dsp::filter::Svf;
use nice_plug::prelude::*;
use nice_plug_egui::{EguiEditorState, RepaintNotifier};
use params::{threshold, Link, VMu670Params, INPUT_UNITY};
use std::sync::atomic::Ordering;
use std::sync::Arc;

/// The product line this plugin belongs to (its badge is printed on the faceplate).
pub const SERIES: breakers_kit::Series = breakers_kit::series::VINTAGE;

/// State shared between the audio thread and the editor.
pub struct Shared {
    /// Largest gain reduction per channel (upper, lower) since the editor last read it.
    pub gain_reduction: [AtomicF32; 2],
    pub repaint: RepaintNotifier,
}

pub struct VMu670 {
    params: Arc<VMu670Params>,
    shared: Arc<Shared>,
    editor_state: Arc<EguiEditorState>,
    cells: [VariMu; 2],
    color: [Color; 2],
    low_cut: [Svf; 2],
    high_cut: [Svf; 2],
    hum: Hum,
    sample_rate: f32,
    bypass_mix: f32,
    repaint_counter: usize,
    /// Debug builds only: replace the input with a drum loop when `FP_TEST_SIGNAL` is set.
    test_signal: bool,
    test_n: u64,
}

impl Default for VMu670 {
    fn default() -> Self {
        let params = Arc::new(VMu670Params::default());
        craft_gui::presets::load_default_at_startup(params.as_ref(), factory::PLUGIN, factory::NOT_IN_PRESETS);
        let mut plugin = Self {
            params,
            shared: Arc::new(Shared { gain_reduction: [AtomicF32::new(0.0), AtomicF32::new(0.0)], repaint: RepaintNotifier::new() }),
            editor_state: editor::default_state(),
            cells: [VariMu::new(48_000.0), VariMu::new(48_000.0)],
            color: Default::default(),
            low_cut: [Svf::default(); 2],
            high_cut: [Svf::default(); 2],
            hum: Hum::new(48_000.0, 0x670),
            sample_rate: 48_000.0,
            bypass_mix: 0.0,
            repaint_counter: 0,
            test_signal: cfg!(debug_assertions) && std::env::var_os("FP_TEST_SIGNAL").is_some(),
            test_n: 0,
        };
        plugin.prepare(48_000.0);
        plugin
    }
}

/// Drums with a sustained chord, a little wider on one side.
fn test_sample(n: &mut u64, sample_rate: f32) -> [f32; 2] {
    let t = *n as f32 / sample_rate;
    *n += 1;
    let beat = (t * 2.0).fract();
    let kick = 0.6 * (-beat * 16.0).exp() * (std::f32::consts::TAU * 58.0 * t).sin();
    let chord = 0.12 * ((std::f32::consts::TAU * 196.0 * t).sin() + (std::f32::consts::TAU * 247.0 * t).sin());
    [kick + chord, kick + 0.7 * chord]
}

impl VMu670 {
    fn prepare(&mut self, sample_rate: f32) {
        self.sample_rate = sample_rate;
        self.cells = [VariMu::new(sample_rate), VariMu::new(sample_rate)];
        self.hum = Hum::new(sample_rate, 0x670);
        // Four transformers: a little low and very high frequency roll-off
        for f in &mut self.low_cut {
            f.set(14.0, 0.6, sample_rate);
        }
        for f in &mut self.high_cut {
            f.set(19_000.0f32.min(sample_rate * 0.45), 0.6, sample_rate);
        }
    }
}

impl Plugin for VMu670 {
    const NAME: &'static str = "V-Mu 670";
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

    type Editor = nice_plug_egui::EguiEditor<editor::VMu670Editor>;
    type SysExMessage = ();
    type BackgroundTask = ();

    fn params(&self) -> Arc<dyn Params> {
        self.params.clone()
    }

    fn editor(&mut self, _async_executor: AsyncExecutor<Self>) -> Option<Self::Editor> {
        editor::create(self.params.clone(), self.shared.clone(), craft_gui::window::remember(&self.editor_state, &self.params.window, factory::PLUGIN))
    }

    fn activate(&mut self, _layout: &AudioIOLayout, buffer_config: &BufferConfig, _context: &mut impl ActivateContext<Self>) -> bool {
        self.prepare(buffer_config.sample_rate);
        true
    }

    fn reset(&mut self) {
        self.cells.iter_mut().for_each(VariMu::reset);
        self.color.iter_mut().for_each(Color::reset);
        self.low_cut.iter_mut().chain(self.high_cut.iter_mut()).for_each(Svf::reset);
        self.bypass_mix = if self.params.bypass.value() { 1.0 } else { 0.0 };
    }

    fn process(&mut self, buffer: &mut Buffer, _aux: &mut AuxiliaryBuffers, _context: &mut impl ProcessContext<Self>) -> ProcessStatus {
        let num_samples = buffer.samples();
        let channels = buffer.channels().min(2);
        if num_samples == 0 || channels == 0 {
            return ProcessStatus::Normal;
        }
        let p = self.params.clone();
        // A mono unit uses the upper (left) channel
        let link = if channels == 1 { Link::LeftRight } else { p.link.value() };
        let linked = link == Link::Linked;
        let on = p.on.value();
        let mains = match p.mains.value() {
            Mains::Hz50 => DspMains::Hz50,
            Mains::Hz60 => DspMains::Hz60,
            Mains::Off => DspMains::Off,
        };
        // Upper and lower controls (the upper set both when linked)
        let lower_input = if linked { p.input_l.value() } else { p.input_r.value() };
        let in_gain = [util::db_to_gain(p.input_l.value() - INPUT_UNITY), util::db_to_gain(lower_input - INPUT_UNITY)];
        let tc = [p.time_l.value() as u8, if linked { p.time_l.value() } else { p.time_r.value() } as u8];
        self.cells[0].set_time_constant(tc[0]);
        self.cells[1].set_time_constant(tc[1]);
        let bypass_target = if p.bypass.value() { 1.0 } else { 0.0 };
        let bypass_step = 1.0 / (0.01 * self.sample_rate);
        let mut max_gr = [0.0f32; 2];
        let io = buffer.as_slice();
        for i in 0..num_samples {
            let thr_l = threshold(p.threshold_l.smoothed.next());
            let thr_r_raw = threshold(p.threshold_r.smoothed.next());
            let thr = [thr_l, if linked { thr_l } else { thr_r_raw }];
            let out_l = util::db_to_gain(p.output_l.smoothed.next());
            let out_r_raw = util::db_to_gain(p.output_r.smoothed.next());
            let out_gain = [out_l, if linked { out_l } else { out_r_raw }];
            let mut x = [io[0][i], io[channels - 1][i]];
            if self.test_signal {
                x = test_sample(&mut self.test_n, self.sample_rate);
            }
            // Into the two compression paths (through the sum/difference matrix for Lat/Vert)
            let mut path = if link == Link::LatVert { [0.5 * (x[0] + x[1]), 0.5 * (x[0] - x[1])] } else { x };
            path[0] *= in_gain[0];
            path[1] *= in_gain[1];
            let gr = if !on {
                [0.0, 0.0]
            } else if linked {
                let g = self.cells[0].process(path[0].abs().max(path[1].abs()), thr[0]);
                [g, g]
            } else {
                [self.cells[0].process(path[0].abs(), thr[0]), if channels > 1 { self.cells[1].process(path[1].abs(), thr[1]) } else { 0.0 }]
            };
            let n = self.hum.next(mains, -90.0, -96.0);
            let paths = if channels > 1 { 2 } else { 1 };
            for c in 0..paths {
                // The tubes color more as their bias shifts under gain reduction
                let v = path[c] * breakers_dsp::db_to_gain(-gr[c]);
                let v = self.color[c].process(v, 0.03 + 0.004 * gr[c], 0.6);
                let v = self.high_cut[c].lowpass(self.low_cut[c].highpass(v));
                path[c] = v * out_gain[c];
                max_gr[c] = max_gr[c].max(gr[c]);
            }
            let y = if link == Link::LatVert { [path[0] + path[1], path[0] - path[1]] } else { path };
            self.bypass_mix += (bypass_target - self.bypass_mix).clamp(-bypass_step, bypass_step);
            for c in 0..channels {
                io[c][i] = (y[c] + n) * (1.0 - self.bypass_mix) + x[c] * self.bypass_mix;
            }
        }

        if self.editor_state.is_open() {
            for c in 0..2 {
                self.shared.gain_reduction[c].fetch_max(max_gr[c], Ordering::Relaxed);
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

#[cfg(test)]
mod tests {
    use super::*;

    /// Gain reduction (dB, average and peak) for the drum test signal scaled to `peak_db`.
    fn gr_at(setting: f32, peak_db: f32, tc: u8) -> (f32, f32) {
        let sr = 48_000.0;
        let mut v = VariMu::new(sr);
        v.set_time_constant(tc);
        let scale = 10f32.powf(peak_db / 20.0) / 0.85;
        let mut n = 0;
        let (mut sum, mut peak, mut count) = (0.0, 0.0f32, 0);
        for i in 0..(4.0 * sr) as usize {
            let x = test_sample(&mut n, sr);
            let g = v.process(x[0].abs().max(x[1].abs()) * scale, threshold(setting));
            if i > sr as usize {
                sum += g;
                count += 1;
                peak = peak.max(g);
            }
        }
        (sum / count as f32, peak)
    }

    /// The Threshold knob works across its range on program material (peaks at -6 dBFS),
    /// filling the meters' 0-20 dB scale: nothing at 0, a few dB in the middle, heavy at 10.
    #[test]
    fn threshold_covers_the_meter_range() {
        let gr = |s: f32| gr_at(s, -6.0, 5).0;
        assert!(gr(0.0) < 0.05, "{}", gr(0.0));
        assert!((1.5..5.0).contains(&gr(3.5)), "{}", gr(3.5));
        assert!((4.0..9.0).contains(&gr(5.0)), "{}", gr(5.0));
        assert!((15.0..24.0).contains(&gr(10.0)), "{}", gr(10.0));
    }
}

impl ClapPlugin for VMu670 {
    const CLAP_ID: &'static str = "com.breakersaudio.v-mu-670";
    const CLAP_DESCRIPTION: Option<&'static str> = Some("Variable-mu tube limiter with six time constants and lateral/vertical mode");
    const CLAP_MANUAL_URL: Option<&'static str> = None;
    const CLAP_SUPPORT_URL: Option<&'static str> = None;
    const CLAP_FEATURES: &'static [ClapFeature] = &[ClapFeature::AudioEffect, ClapFeature::Compressor, ClapFeature::Limiter, ClapFeature::Stereo, ClapFeature::Mono];
}

impl Vst3Plugin for VMu670 {
    const VST3_CLASS_ID: [u8; 16] = *b"BreakersVMu67001";
    const VST3_SUBCATEGORIES: &'static [Vst3SubCategory] = &[Vst3SubCategory::Fx, Vst3SubCategory::Dynamics];
}

nice_export_clap!(VMu670);
nice_export_vst3!(VMu670);
