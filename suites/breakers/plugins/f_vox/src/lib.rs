//! F-Vox by Breakers Audio: vocal dynamics in three controls. A gentle downward expander
//! (Gate), a vocal compressor whose ratio and makeup follow its one control (Comp), and a
//! look-ahead limiter whose ceiling is the output (Gain).

mod editor;
mod factory;
mod params;

use atomic_float::AtomicF32;
use breakers_dsp::florence::{Vox, VoxSettings};
use nice_plug::prelude::*;
use nice_plug_egui::{EguiEditorState, RepaintNotifier};
use params::FVoxParams;
use std::sync::atomic::Ordering;
use std::sync::Arc;

/// The product line this plugin belongs to (its badge is printed on the faceplate).
pub const SERIES: breakers_kit::Series = breakers_kit::series::FLORENCE;

/// State shared between the audio thread and the editor (maxima since the editor last read
/// them).
pub struct Shared {
    /// The input energy, linear.
    pub energy: AtomicF32,
    /// Gate plus compressor reduction, dB.
    pub reduction: AtomicF32,
    /// Output peaks, linear.
    pub output_peak: [AtomicF32; 2],
    pub repaint: RepaintNotifier,
}

pub struct FVox {
    params: Arc<FVoxParams>,
    shared: Arc<Shared>,
    editor_state: Arc<EguiEditorState>,
    vox: Vox,
    /// The bypassed signal is delayed like the processed one.
    bypass_delay: [Vec<f32>; 2],
    bypass_pos: usize,
    sample_rate: f32,
    bypass_mix: f32,
    repaint_counter: usize,
    /// Debug builds only: replace the input with sung phrases over a noise floor when
    /// `FP_TEST_SIGNAL` is set, so the standalone's dummy backend can exercise the meters.
    test_signal: bool,
    test_n: u64,
}

impl Default for FVox {
    fn default() -> Self {
        let params = Arc::new(FVoxParams::default());
        craft_gui::presets::load_default_at_startup(params.as_ref(), factory::PLUGIN, factory::NOT_IN_PRESETS);
        let vox = Vox::new(48_000.0);
        let latency = vox.latency();
        Self {
            params,
            shared: Arc::new(Shared {
                energy: AtomicF32::new(0.0),
                reduction: AtomicF32::new(0.0),
                output_peak: [AtomicF32::new(0.0), AtomicF32::new(0.0)],
                repaint: RepaintNotifier::new(),
            }),
            editor_state: editor::default_state(),
            vox,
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

/// Sung phrases: a voice-like harmonic tone with vibrato and a swelling level, two seconds on
/// and half a second of quiet room noise between them.
fn test_sample(n: &mut u64, sample_rate: f32) -> f32 {
    let t = *n as f32 / sample_rate;
    *n += 1;
    let noise = ((*n as f32 * 12.9898).sin() * 43758.547).rem_euclid(1.0) * 2.0 - 1.0;
    let phrase = t % 2.5;
    let room = 0.004 * noise;
    if phrase > 2.0 {
        return room;
    }
    let f0 = 196.0 * (1.0 + 0.012 * (std::f32::consts::TAU * 5.5 * t).sin()) * if (t / 2.5) as u32 % 2 == 0 { 1.0 } else { 1.26 };
    let phase = std::f32::consts::TAU * f0 * t;
    let voice: f32 = (1..=8).map(|k| (phase * k as f32).sin() / k as f32).sum();
    let env = (phrase * 6.0).min(1.0) * ((2.0 - phrase) * 8.0).min(1.0) * (0.35 + 0.25 * (std::f32::consts::TAU * 0.9 * t).sin().abs());
    0.45 * env * voice + room
}

impl Plugin for FVox {
    const NAME: &'static str = "F-Vox";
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

    type Editor = nice_plug_egui::EguiEditor<editor::FVoxEditor>;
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
        self.vox = Vox::new(self.sample_rate);
        let latency = self.vox.latency();
        self.bypass_delay = [vec![0.0; latency + 1], vec![0.0; latency + 1]];
        self.bypass_pos = 0;
        context.set_latency_samples(latency as u32);
        true
    }

    fn reset(&mut self) {
        self.vox.reset();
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
        let (mut energy, mut reduction, mut out_peak) = (0.0f32, 0.0f32, [0.0f32; 2]);
        let io = buffer.as_slice();
        for i in 0..num_samples {
            self.vox.settings = VoxSettings { gate: p.gate.smoothed.next(), comp: p.comp.smoothed.next(), gain: p.gain.smoothed.next() };
            let mut x = [io[0][i], io[channels - 1][i]];
            if self.test_signal {
                let s = test_sample(&mut self.test_n, self.sample_rate);
                x = [s, s];
            }
            let (y, m) = self.vox.process(x);
            energy = energy.max(breakers_dsp::db_to_gain(m.energy_db));
            reduction = reduction.max(m.reduction_db);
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
            s.energy.fetch_max(energy, Ordering::Relaxed);
            s.reduction.fetch_max(if p.bypass.value() { 0.0 } else { reduction }, Ordering::Relaxed);
            for c in 0..2 {
                s.output_peak[c].fetch_max(out_peak[c.min(channels - 1)], Ordering::Relaxed);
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

impl ClapPlugin for FVox {
    const CLAP_ID: &'static str = "com.breakersaudio.f-vox";
    const CLAP_DESCRIPTION: Option<&'static str> = Some("Vocal dynamics in three controls: gate, compressor with automatic makeup, and output limiter");
    const CLAP_MANUAL_URL: Option<&'static str> = None;
    const CLAP_SUPPORT_URL: Option<&'static str> = None;
    const CLAP_FEATURES: &'static [ClapFeature] = &[ClapFeature::AudioEffect, ClapFeature::Compressor, ClapFeature::Gate, ClapFeature::Limiter, ClapFeature::Stereo, ClapFeature::Mono];
}

impl Vst3Plugin for FVox {
    const VST3_CLASS_ID: [u8; 16] = *b"BreakersFVox0001";
    const VST3_SUBCATEGORIES: &'static [Vst3SubCategory] = &[Vst3SubCategory::Fx, Vst3SubCategory::Dynamics];
}

nice_export_clap!(FVox);
nice_export_vst3!(FVox);
