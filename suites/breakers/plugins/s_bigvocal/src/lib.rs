//! S-BigVocal by Breakers Audio: a vocal channel on a few knobs. Input with a sensitivity
//! light, LoCut / HiCut / MidDip filters, a 6 kHz de-esser, a one-knob compressor, Lows /
//! Presence / Air EQ, a Focus band, tube and solid-state saturation with their own filters, Mix
//! and Output. Mono and stereo.

mod editor;
mod factory;
mod params;

use atomic_float::AtomicF32;
use breakers_dsp::bigvocal::{BigVocal, BigVocalMeters, BigVocalSettings};
use nice_plug::prelude::*;
use nice_plug_egui::{EguiEditorState, RepaintNotifier};
use params::{FocusMode, SBigVocalParams};
use std::sync::atomic::Ordering;
use std::sync::Arc;

/// The product line this plugin belongs to (its badge is printed on the faceplate).
pub const SERIES: breakers_kit::Series = breakers_kit::series::SESSION;

/// Settings are updated (and smoothed values read) once per this many samples.
const CHUNK: usize = 32;

/// State shared between the audio thread and the editor (maxima since the editor last read
/// them).
pub struct Shared {
    /// Input (after the Input control) and output peaks, linear.
    pub input_peak: [AtomicF32; 2],
    pub output_peak: [AtomicF32; 2],
    /// Compressor and de-esser reduction, dB.
    pub comp_gr: AtomicF32,
    pub deess_gr: AtomicF32,
    pub repaint: RepaintNotifier,
}

pub struct SBigVocal {
    params: Arc<SBigVocalParams>,
    shared: Arc<Shared>,
    editor_state: Arc<EguiEditorState>,
    chain: BigVocal,
    sample_rate: f32,
    mono: bool,
    bypass_mix: f32,
    /// The dry signal for the bypass crossfade, delayed by the latency.
    bypass_delay: Vec<[f32; 2]>,
    bypass_pos: usize,
    repaint_counter: usize,
    /// Debug builds only: replace the input with a sung phrase when `FP_TEST_SIGNAL` is set, so
    /// the standalone's dummy backend can exercise the meters and effects.
    test_signal: bool,
    test_n: u64,
    test_phase: f32,
}

impl Default for SBigVocal {
    fn default() -> Self {
        let params = Arc::new(SBigVocalParams::default());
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
        Self {
            params,
            shared: Arc::new(Shared {
                input_peak: [AtomicF32::new(0.0), AtomicF32::new(0.0)],
                output_peak: [AtomicF32::new(0.0), AtomicF32::new(0.0)],
                comp_gr: AtomicF32::new(0.0),
                deess_gr: AtomicF32::new(0.0),
                repaint: RepaintNotifier::new(),
            }),
            editor_state: editor::default_state(),
            chain: BigVocal::new(48_000.0),
            sample_rate: 48_000.0,
            mono: false,
            bypass_mix: 0.0,
            bypass_delay: vec![[0.0; 2]; breakers_dsp::bigvocal::LATENCY + 1],
            bypass_pos: 0,
            repaint_counter: 0,
            test_signal: cfg!(debug_assertions) && std::env::var_os("FP_TEST_SIGNAL").is_some(),
            test_n: 0,
            test_phase: 0.0,
        }
    }
}

/// A sung phrase at 120 BPM: a buzzy voice with two formants, a note per beat with a breath
/// between phrases, and an "s" on every fourth note.
fn test_sample(n: &mut u64, phase: &mut f32, sample_rate: f32) -> f32 {
    use std::f32::consts::TAU;
    let t = *n as f32 / sample_rate;
    *n += 1;
    let beat = t % 0.5;
    let index = (t / 0.5) as usize % 8;
    let note = [196.0, 220.0, 246.9, 293.7, 329.6, 293.7, 246.9, 220.0][index];
    let vibrato = 1.0 + 0.005 * (TAU * 5.5 * t).sin();
    // Integrate the frequency, so note changes and vibrato don't jump the phase
    *phase = (*phase + note * vibrato / sample_rate) % 1.0;
    let saw = 2.0 * *phase - 1.0;
    let formants = 0.6 * saw + 0.25 * (TAU * 700.0 * t).sin() * saw.abs() + 0.15 * (TAU * 1200.0 * t).sin() * saw.abs();
    let envelope = if index == 7 { 0.0 } else { (beat * 30.0).min(1.0) * (1.0 - (beat - 0.4).max(0.0) * 10.0).max(0.0) };
    // The "s": noise tilted up (the difference of successive samples)
    let noise = |k: u64| ((k as f32 * 12.9898).sin() * 43758.547).rem_euclid(1.0) * 2.0 - 1.0;
    let hiss = noise(*n) - noise(*n - 1);
    let ess = if index % 4 == 3 && beat > 0.38 && beat < 0.48 { 0.2 * hiss } else { 0.0 };
    0.45 * formants * envelope + ess
}

fn settings(p: &SBigVocalParams, n: u32) -> BigVocalSettings {
    let f = |x: &FloatParam| x.smoothed.next_step(n);
    BigVocalSettings {
        input_db: f(&p.input),
        lo_cut_hz: f(&p.lo_cut),
        hi_cut_hz: f(&p.hi_cut),
        mid_dip_hz: f(&p.mid_dip),
        deesser: f(&p.deesser),
        compress: f(&p.compress),
        lows_db: f(&p.lows),
        presence_db: f(&p.presence),
        air_db: f(&p.air),
        focus: match p.focus.value() {
            FocusMode::Off => 0,
            FocusMode::One => 1,
            FocusMode::Two => 2,
        },
        focus_amount: f(&p.focus_amount),
        tube: f(&p.tube),
        solid_state: f(&p.solid_state),
        sat_lo_cut_hz: f(&p.sat_lo_cut),
        sat_hi_cut_hz: f(&p.sat_hi_cut),
        mix: f(&p.mix),
        output_db: f(&p.output),
    }
}

impl Plugin for SBigVocal {
    const NAME: &'static str = "S-BigVocal";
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

    type Editor = nice_plug_egui::EguiEditor<editor::SBigVocalEditor>;
    type SysExMessage = ();
    type BackgroundTask = ();

    fn params(&self) -> Arc<dyn Params> {
        self.params.clone()
    }

    fn editor(&mut self, _async_executor: AsyncExecutor<Self>) -> Option<Self::Editor> {
        editor::create(self.params.clone(), self.shared.clone(), craft_gui::window::remember(&self.editor_state, &self.params.window, factory::PLUGIN))
    }

    fn activate(&mut self, layout: &AudioIOLayout, buffer_config: &BufferConfig, context: &mut impl ActivateContext<Self>) -> bool {
        self.sample_rate = buffer_config.sample_rate;
        self.mono = layout.main_input_channels.map_or(2, |c| c.get()) == 1;
        self.chain = BigVocal::new(self.sample_rate);
        let s = settings(&self.params, 0);
        self.chain.set(&s, CHUNK);
        self.chain.snap();
        context.set_latency_samples(self.chain.latency() as u32);
        true
    }

    fn reset(&mut self) {
        self.chain.reset();
        self.bypass_delay.iter_mut().for_each(|v| *v = [0.0; 2]);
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
        let mono = self.mono || channels == 1;
        let mut meters = BigVocalMeters::default();
        let io = buffer.as_slice();
        let delay_len = self.bypass_delay.len();
        let mut start = 0;
        while start < num_samples {
            let n = CHUNK.min(num_samples - start);
            self.chain.set(&settings(&p, n as u32), n);
            for i in start..start + n {
                let mut x = if mono { [io[0][i]; 2] } else { [io[0][i], io[1][i]] };
                if self.test_signal {
                    x = [test_sample(&mut self.test_n, &mut self.test_phase, self.sample_rate); 2];
                }
                let y = self.chain.process(x, &mut meters);
                // Bypass crossfades to the dry signal delayed like the processed one
                self.bypass_delay[self.bypass_pos] = x;
                self.bypass_pos = (self.bypass_pos + 1) % delay_len;
                let dry = self.bypass_delay[self.bypass_pos];
                self.bypass_mix += (bypass_target - self.bypass_mix).clamp(-bypass_step, bypass_step);
                for c in 0..channels {
                    io[c][i] = y[c] * (1.0 - self.bypass_mix) + dry[c] * self.bypass_mix;
                }
            }
            start += n;
        }

        if self.editor_state.is_open() {
            let s = &self.shared;
            let r = Ordering::Relaxed;
            for c in 0..2 {
                s.input_peak[c].fetch_max(meters.input[c], r);
                s.output_peak[c].fetch_max(meters.output[c] * (1.0 - self.bypass_mix), r);
            }
            if !p.bypass.value() {
                s.comp_gr.fetch_max(meters.comp_gr, r);
                s.deess_gr.fetch_max(meters.deess_gr, r);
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

impl ClapPlugin for SBigVocal {
    const CLAP_ID: &'static str = "com.breakersaudio.s-bigvocal";
    const CLAP_DESCRIPTION: Option<&'static str> = Some("Vocal channel on a few knobs: filters, de-esser, one-knob compressor, fixed EQ, Focus band and tube / solid-state saturation");
    const CLAP_MANUAL_URL: Option<&'static str> = None;
    const CLAP_SUPPORT_URL: Option<&'static str> = None;
    const CLAP_FEATURES: &'static [ClapFeature] = &[ClapFeature::AudioEffect, ClapFeature::Equalizer, ClapFeature::Compressor, ClapFeature::Distortion, ClapFeature::Stereo, ClapFeature::Mono];
}

impl Vst3Plugin for SBigVocal {
    const VST3_CLASS_ID: [u8; 16] = *b"BreakersSBig3163";
    const VST3_SUBCATEGORIES: &'static [Vst3SubCategory] = &[Vst3SubCategory::Fx, Vst3SubCategory::Eq, Vst3SubCategory::Dynamics, Vst3SubCategory::Distortion];
}

nice_export_clap!(SBigVocal);
nice_export_vst3!(SBigVocal);
