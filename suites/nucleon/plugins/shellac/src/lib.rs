//! Shellac by Nucleon Audio: a record player emulator. The decade of the player, the record's
//! speed, wear, dust, scratches and warp, the turntable's mechanical noise and the preamp's
//! electrical noise, a spin-down, and a vintage sampler for the sampled-from-vinyl sound.

mod editor;
mod factory;
mod params;

use atomic_float::AtomicF32;
use nice_plug::prelude::*;
use nice_plug_egui::{EguiEditorState, RepaintNotifier};
use nucleon_dsp::util::BlockDelay;
use nucleon_dsp::vinyl::{Vinyl, VinylMeters, VinylSettings};
use params::ShellacParams;
use std::sync::atomic::Ordering;
use std::sync::Arc;

/// Settings are updated (and smoothed values read) once per this many samples.
const CHUNK: usize = 32;

/// State shared between the audio thread and the editor.
pub struct Shared {
    /// Peaks since the editor last read them, linear.
    pub input_peak: [AtomicF32; 2],
    pub output_peak: [AtomicF32; 2],
    /// The platter's angle (rotations, 0..1) and speed (0..1), for the turntable display.
    pub phase: AtomicF32,
    pub speed: AtomicF32,
    pub repaint: RepaintNotifier,
}

pub struct Shellac {
    params: Arc<ShellacParams>,
    shared: Arc<Shared>,
    editor_state: Arc<EguiEditorState>,
    vinyl: Vinyl,
    /// The bypassed signal is delayed like the processed one.
    dry: BlockDelay,
    sample_rate: f32,
    bypass_mix: f32,
    repaint_counter: usize,
    /// Debug builds only: replace the input with a short loop when `FP_TEST_SIGNAL` is set.
    test_signal: bool,
    test_n: u64,
}

impl Default for Shellac {
    fn default() -> Self {
        let params = Arc::new(ShellacParams::default());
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
        let vinyl = Vinyl::new(48_000.0);
        let latency = vinyl.latency();
        let mut dry = BlockDelay::new(latency);
        dry.set_delay(latency);
        Self {
            params,
            shared: Arc::new(Shared {
                input_peak: [AtomicF32::new(0.0), AtomicF32::new(0.0)],
                output_peak: [AtomicF32::new(0.0), AtomicF32::new(0.0)],
                phase: AtomicF32::new(0.0),
                speed: AtomicF32::new(1.0),
                repaint: RepaintNotifier::new(),
            }),
            editor_state: editor::default_state(),
            vinyl,
            dry,
            sample_rate: 48_000.0,
            bypass_mix: 0.0,
            repaint_counter: 0,
            test_signal: cfg!(debug_assertions) && std::env::var_os("FP_TEST_SIGNAL").is_some(),
            test_n: 0,
        }
    }
}

/// Two bars at 90 BPM: a soft kick and snare, a bass line and an electric piano chord.
fn test_sample(n: &mut u64, sample_rate: f32) -> [f32; 2] {
    use std::f32::consts::TAU;
    let t = *n as f32 / sample_rate;
    *n += 1;
    let beat_len = 60.0 / 90.0;
    let beat = t % beat_len;
    let index = (t / beat_len) as usize % 8;
    let noise = ((*n as f32 * 12.9898).sin() * 43758.547).rem_euclid(1.0) * 2.0 - 1.0;
    let kick = if index % 2 == 0 { 0.7 * (TAU * (48.0 + 70.0 * (-beat * 25.0).exp()) * beat).sin() * (-beat * 7.0).exp() } else { 0.0 };
    let snare = if index % 2 == 1 { 0.35 * noise * (-beat * 18.0).exp() } else { 0.0 };
    let root = [55.0, 55.0, 49.0, 49.0, 43.65, 43.65, 49.0, 49.0][index];
    let bass = 0.25 * (TAU * root * t).sin() * (0.5 + 0.5 * (-beat * 3.0).exp());
    let chord: f32 = [4.0, 4.8, 6.0, 7.2].iter().map(|m| (TAU * root * m * t).sin() * (1.0 + 0.3 * (TAU * root * m * 2.0 * t).sin())).sum::<f32>() * 0.05 * (0.4 + 0.6 * (-beat * 2.0).exp());
    let x = 0.6 * (kick + snare + bass);
    [x + chord * 1.1, x + chord * 0.9]
}

fn settings(p: &ShellacParams, n: u32) -> VinylSettings {
    let f = |x: &FloatParam| x.smoothed.next_step(n);
    VinylSettings {
        input_db: f(&p.input),
        output_db: f(&p.output),
        decade: p.decade.value() as usize,
        rpm: p.rpm.value().value(),
        spindown: p.spindown.value(),
        lofi: p.lofi.value(),
        wear: f(&p.wear) * 0.01,
        mechanical_db: f(&p.mechanical),
        electrical_db: f(&p.electrical),
        dust: f(&p.dust) * 0.01,
        dust_db: f(&p.dust_gain),
        scratch: f(&p.scratch) * 0.01,
        scratch_db: f(&p.scratch_gain),
        warp: f(&p.warp) * 0.01,
        warp_model: p.warp_model.value() as usize,
        mono: p.mono.value(),
    }
}

impl Plugin for Shellac {
    const NAME: &'static str = "Shellac";
    const VENDOR: &'static str = nucleon_kit::SUITE.vendor;
    const URL: &'static str = nucleon_kit::SUITE.url;
    const EMAIL: &'static str = nucleon_kit::SUITE.email;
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

    type Editor = nice_plug_egui::EguiEditor<editor::ShellacEditor>;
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
        self.vinyl = Vinyl::new(self.sample_rate);
        self.vinyl.set(settings(&self.params, 0), CHUNK);
        self.vinyl.snap();
        let latency = self.vinyl.latency();
        self.dry = BlockDelay::new(latency);
        self.dry.set_delay(latency);
        context.set_latency_samples(latency as u32);
        true
    }

    fn reset(&mut self) {
        self.vinyl.reset();
        self.dry.reset();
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
        let mut meters = VinylMeters::default();
        let io = buffer.as_slice();
        let mut start = 0;
        while start < num_samples {
            let n = CHUNK.min(num_samples - start);
            self.vinyl.set(settings(&p, n as u32), n);
            for i in start..start + n {
                let mut x = [io[0][i], io[channels - 1][i]];
                if self.test_signal {
                    x = test_sample(&mut self.test_n, self.sample_rate);
                }
                let y = self.vinyl.process(x, &mut meters);
                let dry = self.dry.process(x[0], x[1]);
                self.bypass_mix += (bypass_target - self.bypass_mix).clamp(-bypass_step, bypass_step);
                let b = self.bypass_mix;
                if channels == 1 {
                    io[0][i] = 0.5 * (y[0] + y[1]) * (1.0 - b) + dry.0 * b;
                } else {
                    io[0][i] = y[0] * (1.0 - b) + dry.0 * b;
                    io[1][i] = y[1] * (1.0 - b) + dry.1 * b;
                }
            }
            start += n;
        }

        if self.editor_state.is_open() {
            let s = &self.shared;
            let r = Ordering::Relaxed;
            for c in 0..2 {
                s.input_peak[c].fetch_max(meters.input[c], r);
                s.output_peak[c].fetch_max(meters.output[c], r);
            }
            s.phase.store(meters.phase, r);
            s.speed.store(meters.speed, r);
            self.repaint_counter += num_samples;
            if self.repaint_counter as f32 > self.sample_rate / 60.0 {
                self.repaint_counter = 0;
                s.repaint.request_repaint();
            }
        }
        ProcessStatus::Normal
    }
}

impl ClapPlugin for Shellac {
    const CLAP_ID: &'static str = "com.nucleonaudio.shellac";
    const CLAP_DESCRIPTION: Option<&'static str> = Some("Record player emulator: decade, wear, dust, scratches, warp, turntable and electrical noise, spin-down and a vintage sampler");
    const CLAP_MANUAL_URL: Option<&'static str> = None;
    const CLAP_SUPPORT_URL: Option<&'static str> = None;
    const CLAP_FEATURES: &'static [ClapFeature] = &[ClapFeature::AudioEffect, ClapFeature::Distortion, ClapFeature::Filter, ClapFeature::Stereo, ClapFeature::Mono];
}

impl Vst3Plugin for Shellac {
    const VST3_CLASS_ID: [u8; 16] = *b"NucleonShellac01";
    const VST3_SUBCATEGORIES: &'static [Vst3SubCategory] = &[Vst3SubCategory::Fx, Vst3SubCategory::Distortion];
}

nice_export_clap!(Shellac);
nice_export_vst3!(Shellac);
