//! F-Comp by Breakers Audio: a classic program compressor and expander. Five controls
//! (threshold, ratio, attack, release, gain), automatic or manual release, the Electro or Opto
//! release behavior, the Warm or Smooth character, and a limiter that keeps the output under
//! 0 dBFS.

mod editor;
mod factory;
mod params;

use atomic_float::AtomicF32;
use breakers_dsp::florence::{ProgramCompressor, ProgramSettings};
use nice_plug::prelude::*;
use nice_plug_egui::{EguiEditorState, RepaintNotifier};
use params::{Behavior, Character, FCompParams};
use std::sync::atomic::Ordering;
use std::sync::Arc;

/// The product line this plugin belongs to (its badge is printed on the faceplate).
pub const SERIES: breakers_kit::Series = breakers_kit::series::FLORENCE;

/// State shared between the audio thread and the editor (maxima since the editor last read
/// them).
pub struct Shared {
    /// Input and output peaks, linear.
    pub input_peak: [AtomicF32; 2],
    pub output_peak: [AtomicF32; 2],
    /// Total reduction (compressor plus limiter) and expansion, dB (positive).
    pub reduction: AtomicF32,
    pub boost: AtomicF32,
    /// The limiter's reduction, dB.
    pub limiter: AtomicF32,
    pub repaint: RepaintNotifier,
}

pub struct FComp {
    params: Arc<FCompParams>,
    shared: Arc<Shared>,
    editor_state: Arc<EguiEditorState>,
    comp: ProgramCompressor,
    /// The bypassed signal is delayed like the processed one.
    bypass_delay: [Vec<f32>; 2],
    bypass_pos: usize,
    sample_rate: f32,
    bypass_mix: f32,
    repaint_counter: usize,
    /// Debug builds only: replace the input with a drum-and-bass loop when `FP_TEST_SIGNAL`
    /// is set, so the standalone's dummy backend can exercise the meters.
    test_signal: bool,
    test_n: u64,
}

impl Default for FComp {
    fn default() -> Self {
        let params = Arc::new(FCompParams::default());
        craft_gui::presets::load_default_at_startup(params.as_ref(), factory::PLUGIN, factory::NOT_IN_PRESETS);
        // Debug builds only: start with a factory preset (by name), for screenshots
        if let (true, Some(name)) = (cfg!(debug_assertions), std::env::var_os("FP_PRESET")) {
            if let Some(f) = factory::FACTORY.iter().find(|f| std::ffi::OsStr::new(f.name) == name) {
                let map: std::collections::HashMap<String, ParamPtr> = params.param_map().into_iter().map(|(id, p, _)| (id, p)).collect();
                for (id, v) in f.values {
                    let p = map[*id];
                    // SAFETY: nothing else uses the parameters while the plugin is being constructed
                    unsafe {
                        let norm = match v {
                            craft_gui::presets::Val::F(x) => p.preview_normalized(*x),
                            craft_gui::presets::Val::B(b) => *b as u8 as f32,
                            craft_gui::presets::Val::E(e) => p.string_to_normalized_value(e).unwrap_or(0.0),
                        };
                        p._internal_set_normalized_value(norm);
                    }
                }
            }
        }
        let comp = ProgramCompressor::new(48_000.0);
        let latency = comp.latency();
        Self {
            params,
            shared: Arc::new(Shared {
                input_peak: [AtomicF32::new(0.0), AtomicF32::new(0.0)],
                output_peak: [AtomicF32::new(0.0), AtomicF32::new(0.0)],
                reduction: AtomicF32::new(0.0),
                boost: AtomicF32::new(0.0),
                limiter: AtomicF32::new(0.0),
                repaint: RepaintNotifier::new(),
            }),
            editor_state: editor::default_state(),
            comp,
            bypass_delay: [vec![0.0; latency + 1], vec![0.0; latency + 1]],
            bypass_pos: 0,
            sample_rate: 48_000.0,
            bypass_mix: 0.0,
            repaint_counter: 0,
            test_signal: cfg!(debug_assertions) && std::env::var_os("FP_TEST_SIGNAL").is_some(),
            test_n: 0,
        }
    }
}

/// A two-bar loop at 120 BPM: kick on the beats, a snare on two and four, and a bass line.
fn test_sample(n: &mut u64, sample_rate: f32) -> [f32; 2] {
    use std::f32::consts::TAU;
    let t = *n as f32 / sample_rate;
    *n += 1;
    let beat = t % 0.5;
    let noise = ((*n as f32 * 12.9898).sin() * 43758.547).rem_euclid(1.0) * 2.0 - 1.0;
    let kick = 0.8 * (TAU * (50.0 + 90.0 * (-beat * 30.0).exp()) * beat).sin() * (-beat * 9.0).exp();
    let snare = if (t / 0.5) as u32 % 2 == 1 { 0.5 * noise * (-beat * 22.0).exp() } else { 0.0 };
    let note = [55.0, 55.0, 65.4, 49.0][(t / 1.0) as usize % 4];
    let bass = 0.22 * (TAU * note * t).sin() * (0.6 + 0.4 * (-(t % 0.25) * 6.0).exp());
    let x = 0.5 * (kick + bass + snare * 0.8);
    [x + 0.08 * snare, x - 0.08 * snare]
}

impl Plugin for FComp {
    const NAME: &'static str = "F-Comp";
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

    type Editor = nice_plug_egui::EguiEditor<editor::FCompEditor>;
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
        self.comp = ProgramCompressor::new(self.sample_rate);
        let latency = self.comp.latency();
        self.bypass_delay = [vec![0.0; latency + 1], vec![0.0; latency + 1]];
        self.bypass_pos = 0;
        context.set_latency_samples(latency as u32);
        true
    }

    fn reset(&mut self) {
        self.comp.reset();
        self.bypass_delay.iter_mut().for_each(|d| d.fill(0.0));
        self.bypass_mix = if self.params.bypass.value() { 1.0 } else { 0.0 };
    }

    fn process(&mut self, buffer: &mut Buffer, _aux: &mut AuxiliaryBuffers, _context: &mut impl ProcessContext<Self>) -> ProcessStatus {
        let num_samples = buffer.samples();
        let channels = buffer.channels().min(2);
        if num_samples == 0 || channels == 0 {
            return ProcessStatus::Normal;
        }
        let p = self.params.clone();
        let bypass_target = if p.bypass.value() { 1.0 } else { 0.0 };
        let bypass_step = 1.0 / (0.01 * self.sample_rate);
        let (arc, opto, warm) = (p.arc.value(), p.behavior.value() == Behavior::Opto, p.character.value() == Character::Warm);
        let (attack_ms, release_ms) = (p.attack.value(), p.release.value());
        let (mut in_peak, mut out_peak) = ([0.0f32; 2], [0.0f32; 2]);
        let (mut reduction, mut boost, mut limiter) = (0.0f32, 0.0f32, 0.0f32);
        let io = buffer.as_slice();
        for i in 0..num_samples {
            self.comp.settings = ProgramSettings {
                threshold: p.threshold.smoothed.next(),
                ratio: p.ratio.smoothed.next(),
                attack_ms,
                release_ms,
                gain_db: p.gain.smoothed.next(),
                mix: p.mix.smoothed.next() * 0.01,
                trim_db: p.trim.smoothed.next(),
                arc,
                opto,
                warm,
            };
            let mut x = [io[0][i], io[channels - 1][i]];
            if self.test_signal {
                x = test_sample(&mut self.test_n, self.sample_rate);
            }
            let (y, m) = self.comp.process(x);
            in_peak[0] = in_peak[0].max(x[0].abs());
            in_peak[1] = in_peak[1].max(x[1].abs());
            let total = m.gain_db - m.limiter_db;
            reduction = reduction.max(-total);
            boost = boost.max(total);
            limiter = limiter.max(m.limiter_db);
            let len = self.bypass_delay[0].len();
            let read = (self.bypass_pos + 1) % len;
            let dry = [self.bypass_delay[0][read], self.bypass_delay[1][read]];
            self.bypass_delay[0][self.bypass_pos] = x[0];
            self.bypass_delay[1][self.bypass_pos] = x[1];
            self.bypass_pos = read;
            self.bypass_mix += (bypass_target - self.bypass_mix).clamp(-bypass_step, bypass_step);
            for c in 0..channels {
                let out = y[c] * (1.0 - self.bypass_mix) + dry[c] * self.bypass_mix;
                io[c][i] = out;
                out_peak[c] = out_peak[c].max(out.abs());
            }
        }

        if self.editor_state.is_open() {
            let s = &self.shared;
            let active = !p.bypass.value();
            for c in 0..2 {
                s.input_peak[c].fetch_max(in_peak[c.min(channels - 1)], Ordering::Relaxed);
                s.output_peak[c].fetch_max(out_peak[c.min(channels - 1)], Ordering::Relaxed);
            }
            if active {
                s.reduction.fetch_max(reduction, Ordering::Relaxed);
                s.boost.fetch_max(boost, Ordering::Relaxed);
                s.limiter.fetch_max(limiter, Ordering::Relaxed);
            }
            self.repaint_counter += num_samples;
            if self.repaint_counter as f32 > self.sample_rate / 60.0 {
                self.repaint_counter = 0;
                s.repaint.request_repaint();
            }
        }
        ProcessStatus::Normal
    }
}

impl ClapPlugin for FComp {
    const CLAP_ID: &'static str = "com.breakersaudio.f-comp";
    const CLAP_DESCRIPTION: Option<&'static str> = Some("Classic program compressor and expander with automatic release, Electro and Opto behaviors, Warm character and output limiter");
    const CLAP_MANUAL_URL: Option<&'static str> = None;
    const CLAP_SUPPORT_URL: Option<&'static str> = None;
    const CLAP_FEATURES: &'static [ClapFeature] = &[ClapFeature::AudioEffect, ClapFeature::Compressor, ClapFeature::Expander, ClapFeature::Limiter, ClapFeature::Stereo, ClapFeature::Mono];
}

impl Vst3Plugin for FComp {
    const VST3_CLASS_ID: [u8; 16] = *b"BreakersFComp001";
    const VST3_SUBCATEGORIES: &'static [Vst3SubCategory] = &[Vst3SubCategory::Fx, Vst3SubCategory::Dynamics];
}

nice_export_clap!(FComp);
nice_export_vst3!(FComp);
