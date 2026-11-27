//! S-Tame by Breakers Audio: a vocal smoother. Three dynamic bands in series take out boxiness
//! (De-Box), harshness (De-Harsh) and sibilance (De-Ess) only when they stick out, each with a
//! threshold, frequency, listen, bypass and attenuation meter, between input and output gains.

mod editor;
mod factory;
mod params;

use atomic_float::AtomicF32;
use breakers_dsp::tame::{BandSettings, Tame, TameMeters, TameSettings};
use nice_plug::prelude::*;
use nice_plug_egui::{EguiEditorState, RepaintNotifier};
use params::STameParams;
use std::sync::atomic::Ordering;
use std::sync::Arc;

/// The product line this plugin belongs to (its badge is printed on the faceplate).
pub const SERIES: breakers_kit::Series = breakers_kit::series::SESSION;

/// Settings are updated (and smoothed values read) once per this many samples.
const CHUNK: usize = 32;

/// State shared between the audio thread and the editor (maxima since the editor last read
/// them).
pub struct Shared {
    /// Input (after the input gain) and output peaks, linear.
    pub input_peak: [AtomicF32; 2],
    pub output_peak: [AtomicF32; 2],
    /// Each band's attenuation, dB.
    pub gr: [AtomicF32; 3],
    pub repaint: RepaintNotifier,
}

pub struct STame {
    params: Arc<STameParams>,
    shared: Arc<Shared>,
    editor_state: Arc<EguiEditorState>,
    tame: Tame,
    sample_rate: f32,
    bypass_mix: f32,
    repaint_counter: usize,
    /// Debug builds only: replace the input with a sung phrase when `FP_TEST_SIGNAL` is set.
    test_signal: bool,
    test_n: u64,
}

impl Default for STame {
    fn default() -> Self {
        let params = Arc::new(STameParams::default());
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
                gr: [AtomicF32::new(0.0), AtomicF32::new(0.0), AtomicF32::new(0.0)],
                repaint: RepaintNotifier::new(),
            }),
            editor_state: editor::default_state(),
            tame: Tame::new(48_000.0),
            sample_rate: 48_000.0,
            bypass_mix: 0.0,
            repaint_counter: 0,
            test_signal: cfg!(debug_assertions) && std::env::var_os("FP_TEST_SIGNAL").is_some(),
            test_n: 0,
        }
    }
}

/// A sung phrase at 120 BPM: a buzzy voice with a boxy low-mid formant, an edgy upper-mid one,
/// a note per beat, and an "s" on every fourth note.
fn test_sample(n: &mut u64, sample_rate: f32) -> f32 {
    use std::f32::consts::TAU;
    let t = *n as f32 / sample_rate;
    *n += 1;
    let beat = t % 0.5;
    let index = (t / 0.5) as usize % 8;
    let note = [220.0, 246.9, 261.6, 293.7, 329.6, 293.7, 261.6, 246.9][index];
    let vibrato = 1.0 + 0.004 * (TAU * 5.5 * t).sin();
    let saw = 2.0 * ((t * note * vibrato) % 1.0) - 1.0;
    let voice = 0.55 * saw + 0.35 * (TAU * 450.0 * t).sin() * saw.abs() + 0.25 * (TAU * 2500.0 * t).sin() * saw.abs();
    let envelope = if index == 7 { 0.0 } else { (beat * 30.0).min(1.0) * (1.0 - (beat - 0.4).max(0.0) * 10.0).max(0.0) };
    let noise = |k: u64| ((k as f32 * 12.9898).sin() * 43758.547).rem_euclid(1.0) * 2.0 - 1.0;
    let ess = if index % 4 == 3 && beat > 0.38 && beat < 0.48 { 0.2 * (noise(*n) - noise(*n - 1)) } else { 0.0 };
    0.35 * voice * envelope + ess
}

fn settings(p: &STameParams, n: u32) -> TameSettings {
    let f = |x: &FloatParam| x.smoothed.next_step(n);
    TameSettings {
        input_db: f(&p.input),
        output_db: f(&p.output),
        bands: p.bands().map(|b| BandSettings { threshold: f(&b.threshold), freq: f(&b.freq), bypass: b.bypass.value(), listen: b.listen.value() }),
    }
}

impl Plugin for STame {
    const NAME: &'static str = "S-Tame";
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

    type Editor = nice_plug_egui::EguiEditor<editor::STameEditor>;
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
        self.tame = Tame::new(self.sample_rate);
        self.tame.set(&settings(&self.params, 0));
        self.tame.snap();
        true
    }

    fn reset(&mut self) {
        self.tame.reset();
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
        let mut meters = TameMeters::default();
        let io = buffer.as_slice();
        let mut start = 0;
        while start < num_samples {
            let n = CHUNK.min(num_samples - start);
            self.tame.set(&settings(&p, n as u32));
            for i in start..start + n {
                let mut x = [io[0][i], io[channels - 1][i]];
                if self.test_signal {
                    x = [test_sample(&mut self.test_n, self.sample_rate); 2];
                }
                let y = self.tame.process(x, &mut meters);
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
                s.input_peak[c].fetch_max(meters.input[c.min(channels - 1)], r);
                s.output_peak[c].fetch_max(meters.output[c.min(channels - 1)], r);
            }
            if !p.bypass.value() {
                for (k, g) in s.gr.iter().enumerate() {
                    g.fetch_max(meters.gr[k], r);
                }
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

impl ClapPlugin for STame {
    const CLAP_ID: &'static str = "com.breakersaudio.s-tame";
    const CLAP_DESCRIPTION: Option<&'static str> = Some("Vocal smoother: dynamic de-boxing, de-harshing and de-essing, each with threshold, frequency, listen and bypass");
    const CLAP_MANUAL_URL: Option<&'static str> = None;
    const CLAP_SUPPORT_URL: Option<&'static str> = None;
    const CLAP_FEATURES: &'static [ClapFeature] = &[ClapFeature::AudioEffect, ClapFeature::Equalizer, ClapFeature::Compressor, ClapFeature::Stereo, ClapFeature::Mono];
}

impl Vst3Plugin for STame {
    const VST3_CLASS_ID: [u8; 16] = *b"BreakersSTame001";
    const VST3_SUBCATEGORIES: &'static [Vst3SubCategory] = &[Vst3SubCategory::Fx, Vst3SubCategory::Dynamics, Vst3SubCategory::Eq];
}

nice_export_clap!(STame);
nice_export_vst3!(STame);
