//! C-Strip 4000E by Breakers Audio: a large-format console channel strip (E series): filters,
//! four-band EQ, compressor/limiter and expander/gate.

mod editor;
mod factory;
mod params;

use atomic_float::AtomicF32;
use breakers_dsp::console::{ChannelStrip, DynSettings, EqSettings, Routing};
use nice_plug::prelude::*;
use nice_plug_egui::{EguiEditorState, RepaintNotifier};
use params::{hpf, lpf, ratio, CStrip4000EParams};
use std::sync::atomic::Ordering;
use std::sync::Arc;

/// The product line this plugin belongs to (its badge is printed on the faceplate).
pub const SERIES: breakers_kit::Series = breakers_kit::series::CLASSICS;

const BLOCK: usize = 32;

/// State shared between the audio thread and the editor.
pub struct Shared {
    /// Peaks (linear) and gain reductions (dB) since the editor last read them.
    pub input_peak: AtomicF32,
    pub output_peak: AtomicF32,
    pub comp_gr: AtomicF32,
    pub exp_gr: AtomicF32,
    pub repaint: RepaintNotifier,
}

fn eq_settings(p: &CStrip4000EParams) -> EqSettings {
    let n = |f: &FloatParam| f.smoothed.next_step(BLOCK as u32);
    EqSettings {
        hpf: hpf(n(&p.hpf)),
        lpf: lpf(n(&p.lpf)),
        hf: (n(&p.hf_gain), n(&p.hf_freq), p.hf_bell.value()),
        hmf: (n(&p.hmf_gain), n(&p.hmf_freq), n(&p.hmf_q)),
        lmf: (n(&p.lmf_gain), n(&p.lmf_freq), n(&p.lmf_q)),
        lf: (n(&p.lf_gain), n(&p.lf_freq), p.lf_bell.value()),
    }
}

pub struct CStrip4000E {
    params: Arc<CStrip4000EParams>,
    shared: Arc<Shared>,
    editor_state: Arc<EguiEditorState>,
    strip: ChannelStrip,
    sample_rate: f32,
    bypass_mix: f32,
    repaint_counter: usize,
    /// Debug builds only: replace the input with a drum loop when `FP_TEST_SIGNAL` is set.
    test_signal: bool,
    test_n: u64,
}

impl Default for CStrip4000E {
    fn default() -> Self {
        let params = Arc::new(CStrip4000EParams::default());
        craft_gui::presets::load_default_at_startup(params.as_ref(), factory::PLUGIN, factory::NOT_IN_PRESETS);
        Self {
            params,
            shared: Arc::new(Shared {
                input_peak: AtomicF32::new(0.0),
                output_peak: AtomicF32::new(0.0),
                comp_gr: AtomicF32::new(0.0),
                exp_gr: AtomicF32::new(0.0),
                repaint: RepaintNotifier::new(),
            }),
            editor_state: editor::default_state(),
            strip: ChannelStrip::new(48_000.0),
            sample_rate: 48_000.0,
            bypass_mix: 0.0,
            repaint_counter: 0,
            test_signal: cfg!(debug_assertions) && std::env::var_os("FP_TEST_SIGNAL").is_some(),
            test_n: 0,
        }
    }
}

/// Kick, snare and bleed, around 0 dBu.
fn test_sample(n: &mut u64, sample_rate: f32) -> f32 {
    let t = *n as f32 / sample_rate;
    *n += 1;
    let beat = (t * 2.0).fract();
    let kick = 0.5 * (-beat * 18.0).exp() * (std::f32::consts::TAU * 60.0 * t).sin();
    let noise = ((*n as f32 * 12.9898).sin() * 43758.547).rem_euclid(1.0) * 2.0 - 1.0;
    let snare = 0.3 * (-((t * 2.0 + 0.5).fract()) * 22.0).exp() * noise;
    let bleed = 0.01 * noise;
    kick + snare + bleed
}

impl Plugin for CStrip4000E {
    const NAME: &'static str = "C-Strip 4000E";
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

    type Editor = nice_plug_egui::EguiEditor<editor::CStrip4000EEditor>;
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
        self.strip = ChannelStrip::new(self.sample_rate);
        true
    }

    fn reset(&mut self) {
        self.strip.reset();
        self.bypass_mix = if self.params.bypass.value() { 1.0 } else { 0.0 };
    }

    fn process(&mut self, buffer: &mut Buffer, _aux: &mut AuxiliaryBuffers, _context: &mut impl ProcessContext<Self>) -> ProcessStatus {
        let num_samples = buffer.samples();
        let channels = buffer.channels().min(2);
        if num_samples == 0 || channels == 0 {
            return ProcessStatus::Normal;
        }
        let p = self.params.clone();
        self.strip.routing = Routing {
            split: p.split.value(),
            dyn_bypass: p.dyn_bypass.value(),
            ch_out: p.dyn_ch_out.value(),
            eq_bypass: p.eq_bypass.value(),
            dyn_sc: p.eq_dyn_sc.value(),
        };
        self.strip.analog = p.analog.value();
        let phase = if p.phase.value() { -1.0 } else { 1.0 };
        let bypass_target = if p.bypass.value() { 1.0 } else { 0.0 };
        let bypass_step = 1.0 / (0.01 * self.sample_rate);
        let (mut in_peak, mut out_peak, mut comp_gr, mut exp_gr) = (0.0f32, 0.0f32, 0.0f32, 0.0f32);
        let io = buffer.as_slice();
        for i in 0..num_samples {
            if i % BLOCK == 0 {
                self.strip.set_eq(&eq_settings(&p));
                self.strip.dynamics.settings = DynSettings {
                    ratio: ratio(p.ratio.value()),
                    comp_threshold: p.comp_threshold.smoothed.next_step(BLOCK as u32),
                    comp_release_s: p.comp_release.value(),
                    comp_fast: p.comp_fast.value(),
                    exp_threshold: p.exp_threshold.value(),
                    exp_range: p.exp_range.value(),
                    exp_release_s: p.exp_release.value(),
                    exp_fast: p.exp_fast.value(),
                    gate: p.gate.value(),
                };
            }
            let trim = util::db_to_gain(p.input.smoothed.next()) * phase;
            let out_gain = util::db_to_gain(p.output.smoothed.next());
            let mut x = [io[0][i], io[channels - 1][i]];
            if self.test_signal {
                let v = test_sample(&mut self.test_n, self.sample_rate);
                x = [v, v];
            }
            let input = [x[0] * trim, x[1] * trim];
            let f = self.strip.process(input, channels);
            self.bypass_mix += (bypass_target - self.bypass_mix).clamp(-bypass_step, bypass_step);
            for c in 0..channels {
                io[c][i] = f.out[c] * out_gain * (1.0 - self.bypass_mix) + x[c] * self.bypass_mix;
                in_peak = in_peak.max(input[c].abs());
                out_peak = out_peak.max(io[c][i].abs());
            }
            comp_gr = comp_gr.max(f.comp_gr);
            exp_gr = exp_gr.max(f.exp_gr);
        }

        if self.editor_state.is_open() {
            let s = &self.shared;
            s.input_peak.fetch_max(in_peak, Ordering::Relaxed);
            s.output_peak.fetch_max(out_peak, Ordering::Relaxed);
            s.comp_gr.fetch_max(comp_gr, Ordering::Relaxed);
            s.exp_gr.fetch_max(exp_gr, Ordering::Relaxed);
            self.repaint_counter += num_samples;
            if self.repaint_counter as f32 > self.sample_rate / 60.0 {
                self.repaint_counter = 0;
                s.repaint.request_repaint();
            }
        }
        ProcessStatus::Normal
    }
}

impl ClapPlugin for CStrip4000E {
    const CLAP_ID: &'static str = "com.breakersaudio.c-strip-4000e";
    const CLAP_DESCRIPTION: Option<&'static str> = Some("Console channel strip: filters, four-band EQ, compressor/limiter and expander/gate");
    const CLAP_MANUAL_URL: Option<&'static str> = None;
    const CLAP_SUPPORT_URL: Option<&'static str> = None;
    const CLAP_FEATURES: &'static [ClapFeature] = &[ClapFeature::AudioEffect, ClapFeature::Equalizer, ClapFeature::Compressor, ClapFeature::Gate, ClapFeature::Stereo, ClapFeature::Mono];
}

impl Vst3Plugin for CStrip4000E {
    const VST3_CLASS_ID: [u8; 16] = *b"BreakersCStr6F41";
    const VST3_SUBCATEGORIES: &'static [Vst3SubCategory] = &[Vst3SubCategory::Fx, Vst3SubCategory::Eq, Vst3SubCategory::Dynamics];
}

nice_export_clap!(CStrip4000E);
nice_export_vst3!(CStrip4000E);
