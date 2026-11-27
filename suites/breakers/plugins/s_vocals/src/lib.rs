//! S-Vocals by Breakers Audio: a complete vocal chain on six faders. Input sensitivity with a
//! level light, then Bass, Treble, Compress, Reverb, Delay and Pitch, each with three colors and
//! a clear position, and the output. A fixed high-pass and de-esser always run. Mono-to-stereo
//! and stereo layouts.

mod editor;
mod factory;
mod params;

use atomic_float::AtomicF32;
use breakers_dsp::vocals::{VocalMeters, VocalSettings, Vocals};
use nice_plug::prelude::*;
use nice_plug_egui::{EguiEditorState, RepaintNotifier};
use params::SVocalsParams;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

/// The product line this plugin belongs to (its badge is printed on the faceplate).
pub const SERIES: breakers_kit::Series = breakers_kit::series::SESSION;

/// Settings are updated (and smoothed values read) once per this many samples.
const CHUNK: usize = 32;
/// Tempo when the host doesn't report one.
const DEFAULT_BPM: f32 = 120.0;

/// State shared between the audio thread and the editor (maxima since the editor last read
/// them).
pub struct Shared {
    /// Input after balance and sensitivity, and output peaks, linear.
    pub input_peak: [AtomicF32; 2],
    pub output_peak: [AtomicF32; 2],
    /// Compressor and de-esser reduction, dB.
    pub comp_gr: AtomicF32,
    pub deess_gr: AtomicF32,
    /// The track is mono (mono-to-stereo layout): the balance knob does nothing.
    pub mono: AtomicBool,
    /// The tempo the delay follows.
    pub bpm: AtomicF32,
    pub repaint: RepaintNotifier,
}

pub struct SVocals {
    params: Arc<SVocalsParams>,
    shared: Arc<Shared>,
    editor_state: Arc<EguiEditorState>,
    chain: Vocals,
    sample_rate: f32,
    mono: bool,
    bypass_mix: f32,
    repaint_counter: usize,
    /// Debug builds only: replace the input with a sung phrase when `FP_TEST_SIGNAL` is set, so
    /// the standalone's dummy backend can exercise the meters and effects.
    test_signal: bool,
    test_n: u64,
}

impl Default for SVocals {
    fn default() -> Self {
        let params = Arc::new(SVocalsParams::default());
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
                mono: AtomicBool::new(false),
                bpm: AtomicF32::new(DEFAULT_BPM),
                repaint: RepaintNotifier::new(),
            }),
            editor_state: editor::default_state(),
            chain: Vocals::new(48_000.0),
            sample_rate: 48_000.0,
            mono: false,
            bypass_mix: 0.0,
            repaint_counter: 0,
            test_signal: cfg!(debug_assertions) && std::env::var_os("FP_TEST_SIGNAL").is_some(),
            test_n: 0,
        }
    }
}

/// A sung phrase at 120 BPM: a buzzy voice with two formants, a note per beat with a breath
/// between phrases, and an "s" on every fourth note.
fn test_sample(n: &mut u64, sample_rate: f32) -> f32 {
    use std::f32::consts::TAU;
    let t = *n as f32 / sample_rate;
    *n += 1;
    let beat = t % 0.5;
    let index = (t / 0.5) as usize % 8;
    let note = [220.0, 246.9, 261.6, 293.7, 329.6, 293.7, 261.6, 246.9][index];
    let vibrato = 1.0 + 0.004 * (TAU * 5.5 * t).sin();
    let phase = (t * note * vibrato) % 1.0;
    let saw = 2.0 * phase - 1.0;
    let formants = 0.6 * saw + 0.25 * (TAU * 700.0 * t).sin() * saw.abs() + 0.15 * (TAU * 1200.0 * t).sin() * saw.abs();
    let envelope = if index == 7 { 0.0 } else { (beat * 30.0).min(1.0) * (1.0 - (beat - 0.4).max(0.0) * 10.0).max(0.0) };
    // The "s": noise tilted up (the difference of successive samples)
    let noise = |k: u64| ((k as f32 * 12.9898).sin() * 43758.547).rem_euclid(1.0) * 2.0 - 1.0;
    let hiss = noise(*n) - noise(*n - 1);
    let ess = if index % 4 == 3 && beat > 0.38 && beat < 0.48 { 0.15 * hiss } else { 0.0 };
    0.35 * formants * envelope + ess
}

fn settings(p: &SVocalsParams, n: u32, bpm: f32, mono: bool) -> VocalSettings {
    let f = |x: &FloatParam| x.smoothed.next_step(n);
    VocalSettings {
        sens: f(&p.sens),
        bass: f(&p.bass),
        treble: f(&p.treble),
        compress: f(&p.compress),
        reverb: f(&p.reverb),
        delay: f(&p.delay),
        pitch: f(&p.pitch),
        bass_color: p.bass_color.value() as usize,
        treble_color: p.treble_color.value() as usize,
        comp_color: p.comp_color.value() as usize,
        reverb_color: p.reverb_color.value() as usize,
        delay_color: p.delay_color.value() as usize,
        pitch_color: p.pitch_color.value() as usize,
        balance_db: f(&p.balance),
        output_db: f(&p.output),
        bpm,
        mono_in: mono,
    }
}

impl Plugin for SVocals {
    const NAME: &'static str = "S-Vocals";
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
            main_output_channels: NonZeroU32::new(2),
            ..AudioIOLayout::const_default()
        },
    ];

    type Editor = nice_plug_egui::EguiEditor<editor::SVocalsEditor>;
    type SysExMessage = ();
    type BackgroundTask = ();

    fn params(&self) -> Arc<dyn Params> {
        self.params.clone()
    }

    fn editor(&mut self, _async_executor: AsyncExecutor<Self>) -> Option<Self::Editor> {
        editor::create(self.params.clone(), self.shared.clone(), craft_gui::window::remember(&self.editor_state, &self.params.window, factory::PLUGIN))
    }

    fn activate(&mut self, layout: &AudioIOLayout, buffer_config: &BufferConfig, _context: &mut impl ActivateContext<Self>) -> bool {
        self.sample_rate = buffer_config.sample_rate;
        self.mono = layout.main_input_channels.map_or(2, |c| c.get()) == 1;
        self.shared.mono.store(self.mono, Ordering::Relaxed);
        self.chain = Vocals::new(self.sample_rate);
        let s = settings(&self.params, 0, DEFAULT_BPM, self.mono);
        self.chain.set(s, CHUNK);
        self.chain.snap();
        true
    }

    fn reset(&mut self) {
        self.chain.reset();
        self.bypass_mix = if self.params.bypass.value() { 1.0 } else { 0.0 };
    }

    fn process(&mut self, buffer: &mut Buffer, _aux: &mut AuxiliaryBuffers, context: &mut impl ProcessContext<Self>) -> ProcessStatus {
        let num_samples = buffer.samples();
        let channels = buffer.channels().min(2);
        if num_samples == 0 || channels == 0 {
            return ProcessStatus::Normal;
        }
        let p = self.params.clone();
        let bpm = context.transport().tempo.map_or(DEFAULT_BPM, |t| t as f32);
        let bypass_target = if p.bypass.value() { 1.0 } else { 0.0 };
        let bypass_step = 1.0 / (0.01 * self.sample_rate);
        let mono = self.mono || channels == 1;
        let mut meters = VocalMeters::default();
        let io = buffer.as_slice();
        let mut start = 0;
        while start < num_samples {
            let n = CHUNK.min(num_samples - start);
            self.chain.set(settings(&p, n as u32, bpm, mono), n);
            for i in start..start + n {
                let mut x = if mono { [io[0][i]; 2] } else { [io[0][i], io[1][i]] };
                if self.test_signal {
                    x = [test_sample(&mut self.test_n, self.sample_rate); 2];
                }
                let y = self.chain.process(x, &mut meters);
                self.bypass_mix += (bypass_target - self.bypass_mix).clamp(-bypass_step, bypass_step);
                for c in 0..channels {
                    io[c][i] = y[c] * (1.0 - self.bypass_mix) + x[c] * self.bypass_mix;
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
            s.bpm.store(bpm, r);
            self.repaint_counter += num_samples;
            if self.repaint_counter as f32 > self.sample_rate / 60.0 {
                self.repaint_counter = 0;
                s.repaint.request_repaint();
            }
        }
        ProcessStatus::Normal
    }
}

impl ClapPlugin for SVocals {
    const CLAP_ID: &'static str = "com.breakersaudio.s-vocals";
    const CLAP_DESCRIPTION: Option<&'static str> = Some("Vocal chain on six faders: bass, treble, compression, reverb, tempo delay and pitch doubling, each with three colors");
    const CLAP_MANUAL_URL: Option<&'static str> = None;
    const CLAP_SUPPORT_URL: Option<&'static str> = None;
    const CLAP_FEATURES: &'static [ClapFeature] = &[ClapFeature::AudioEffect, ClapFeature::Equalizer, ClapFeature::Compressor, ClapFeature::Reverb, ClapFeature::Delay, ClapFeature::Chorus, ClapFeature::Stereo, ClapFeature::Mono];
}

impl Vst3Plugin for SVocals {
    const VST3_CLASS_ID: [u8; 16] = *b"BreakersSVocl001";
    const VST3_SUBCATEGORIES: &'static [Vst3SubCategory] = &[Vst3SubCategory::Fx, Vst3SubCategory::Reverb, Vst3SubCategory::Delay];
}

nice_export_clap!(SVocals);
nice_export_vst3!(SVocals);
