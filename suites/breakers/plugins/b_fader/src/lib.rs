//! B-Fader by Breakers Audio: an automatic vocal gain rider. It rides the vocal's level toward a
//! target like an engineer on a fader, without compressing it, and can follow the music through
//! a side chain. The Rider fader's moves can be written to, or read from, host automation.

mod editor;
mod factory;
mod params;

use atomic_float::AtomicF32;
use breakers_dsp::rider::Rider;
use nice_plug::prelude::*;
use nice_plug_egui::{EguiEditorState, RepaintNotifier};
use params::{AutoMode, BFaderParams};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

/// The product line this plugin belongs to (its badge is printed on the faceplate).
pub const SERIES: breakers_kit::Series = breakers_kit::series::CORE;

/// State shared between the audio thread and the editor.
pub struct Shared {
    /// Input and output peaks (linear, all channels) since the editor last read them.
    pub input_peak: AtomicF32,
    pub output_peak: AtomicF32,
    /// The vocal detector's level (dBFS RMS), for the Target strip.
    pub vocal_level: AtomicF32,
    /// The Rider position in use (dB).
    pub rider_db: AtomicF32,
    /// The vocal is active (Ride) rather than idle.
    pub active: AtomicBool,
    /// How much the music is lifting the target, 0 to 1.
    pub music_activity: AtomicF32,
    /// The host connected the music side chain.
    pub sc_connected: AtomicBool,
    /// Set by the editor while the Rider fader is held: the fader's value overrides the engine.
    pub manual: AtomicBool,
    pub repaint: RepaintNotifier,
}

pub struct BFader {
    params: Arc<BFaderParams>,
    shared: Arc<Shared>,
    editor_state: Arc<EguiEditorState>,
    rider: Rider,
    sample_rate: f32,
    bypass_mix: f32,
    repaint_counter: usize,
    /// Debug builds only: replace the input with sung phrases at changing levels (and the side
    /// chain with a band) when `FP_TEST_SIGNAL` is set, so the standalone's dummy backend can
    /// exercise the rider and meters.
    test_signal: bool,
    test_n: u64,
}

impl Default for BFader {
    fn default() -> Self {
        let params = Arc::new(BFaderParams::default());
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
                input_peak: AtomicF32::new(0.0),
                output_peak: AtomicF32::new(0.0),
                vocal_level: AtomicF32::new(-120.0),
                rider_db: AtomicF32::new(0.0),
                active: AtomicBool::new(false),
                music_activity: AtomicF32::new(0.0),
                sc_connected: AtomicBool::new(false),
                manual: AtomicBool::new(false),
                repaint: RepaintNotifier::new(),
            }),
            editor_state: editor::default_state(),
            rider: Rider::new(48_000.0),
            sample_rate: 48_000.0,
            bypass_mix: 0.0,
            repaint_counter: 0,
            test_signal: cfg!(debug_assertions) && std::env::var_os("FP_TEST_SIGNAL").is_some(),
            test_n: 0,
        }
    }
}

/// A sung line over a band: phrases alternating loud and soft with short gaps, and a band that
/// gets louder every other eight bars. Returns (vocal, music).
fn test_sample(n: &mut u64, sample_rate: f32) -> (f32, f32) {
    use std::f32::consts::TAU;
    let t = *n as f32 / sample_rate;
    *n += 1;
    // A 4 s cycle: loud phrase, gap, soft phrase, gap
    let cycle = t % 4.0;
    let (level, on) = match cycle {
        c if c < 1.5 => (0.35, c),
        c if c < 2.0 => (0.0, 0.0),
        c if c < 3.5 => (0.06, c - 2.0),
        _ => (0.0, 0.0),
    };
    // Syllables: a soft envelope at about 5 per second
    let syllable = (0.55 + 0.45 * (TAU * 5.0 * on).sin()) * (on * 20.0).min(1.0) * ((1.5 - on) * 20.0).clamp(0.0, 1.0);
    let f0 = 196.0 * (1.0 + 0.01 * (TAU * 5.5 * t).sin());
    let voice = (1..=6).map(|k| (TAU * f0 * k as f32 * t).sin() / k as f32).sum::<f32>();
    let vocal = level * syllable * voice * 0.6;
    let band = if (t / 16.0) as u32 % 2 == 1 { 0.3 } else { 0.08 };
    let beat = (t * 2.0).fract();
    let music = band * ((-beat * 10.0).exp() * (TAU * 55.0 * t).sin() + 0.5 * (TAU * 110.0 * t).sin() + 0.3 * (TAU * 164.8 * t).sin());
    (vocal, music)
}

impl Plugin for BFader {
    const NAME: &'static str = "B-Fader";
    const VENDOR: &'static str = breakers_kit::SUITE.vendor;
    const URL: &'static str = breakers_kit::SUITE.url;
    const EMAIL: &'static str = breakers_kit::SUITE.email;
    const VERSION: &'static str = env!("CARGO_PKG_VERSION");

    // Mono or stereo vocals, with a mono or stereo music bus on the side chain
    const AUDIO_IO_LAYOUTS: &'static [AudioIOLayout] = &[
        AudioIOLayout {
            main_input_channels: NonZeroU32::new(2),
            main_output_channels: NonZeroU32::new(2),
            aux_input_ports: &[new_nonzero_u32(2)],
            names: PortNames { aux_inputs: &["Music"], ..PortNames::const_default() },
            ..AudioIOLayout::const_default()
        },
        AudioIOLayout {
            main_input_channels: NonZeroU32::new(1),
            main_output_channels: NonZeroU32::new(1),
            aux_input_ports: &[new_nonzero_u32(2)],
            names: PortNames { aux_inputs: &["Music"], ..PortNames::const_default() },
            ..AudioIOLayout::const_default()
        },
        AudioIOLayout {
            main_input_channels: NonZeroU32::new(1),
            main_output_channels: NonZeroU32::new(1),
            aux_input_ports: &[new_nonzero_u32(1)],
            names: PortNames { aux_inputs: &["Music"], ..PortNames::const_default() },
            ..AudioIOLayout::const_default()
        },
        AudioIOLayout {
            main_input_channels: NonZeroU32::new(2),
            main_output_channels: NonZeroU32::new(2),
            aux_input_ports: &[new_nonzero_u32(1)],
            names: PortNames { aux_inputs: &["Music"], ..PortNames::const_default() },
            ..AudioIOLayout::const_default()
        },
    ];

    type Editor = nice_plug_egui::EguiEditor<editor::BFaderEditor>;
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
        self.rider = Rider::new(self.sample_rate);
        true
    }

    fn reset(&mut self) {
        self.rider.set(&self.params.settings());
        self.rider.reset();
        self.bypass_mix = if self.params.bypass.value() { 1.0 } else { 0.0 };
    }

    fn process(&mut self, buffer: &mut Buffer, aux: &mut AuxiliaryBuffers, _context: &mut impl ProcessContext<Self>) -> ProcessStatus {
        let num_samples = buffer.samples();
        let channels = buffer.channels().min(2);
        if num_samples == 0 || channels == 0 {
            return ProcessStatus::Normal;
        }
        let p = self.params.clone();
        self.rider.set(&p.settings());
        let sidechain = aux.inputs.first().map(|b| b.as_slice_immutable()).filter(|s| !s.is_empty() && s[0].len() >= num_samples);
        self.shared.sc_connected.store(sidechain.is_some() || self.test_signal, Ordering::Relaxed);
        let mode = p.automation.value();
        let manual = self.shared.manual.load(Ordering::Relaxed);
        let bypass_target = if p.bypass.value() { 1.0 } else { 0.0 };
        let bypass_step = 1.0 / (0.01 * self.sample_rate);
        let mut in_peak = 0.0f32;
        let mut out_peak = 0.0f32;
        let mut ride = 0.0;
        let io = buffer.as_slice();
        for i in 0..num_samples {
            let mut x = [io[0][i], io[channels - 1][i]];
            let mut music = sidechain.map(|sc| 0.5 * (sc[0][i] + sc[sc.len().min(2) - 1][i]));
            if self.test_signal {
                let (v, m) = test_sample(&mut self.test_n, self.sample_rate);
                x = [v, v];
                music = Some(m);
            }
            let engine = self.rider.process(0.5 * (x[0] + x[channels - 1]), music);
            let fader = p.rider.smoothed.next();
            // Reading automation or held by hand, the fader wins, and the engine carries on
            // from wherever it was left
            ride = if mode == AutoMode::Read || manual {
                self.rider.set_gain(fader);
                fader
            } else {
                engine
            };
            let gain = ((ride + p.output.smoothed.next()) * std::f32::consts::LN_10 / 20.0).exp();
            self.bypass_mix += (bypass_target - self.bypass_mix).clamp(-bypass_step, bypass_step);
            for c in 0..channels {
                let y = x[c] * gain * (1.0 - self.bypass_mix) + x[c] * self.bypass_mix;
                in_peak = in_peak.max(x[c].abs());
                out_peak = out_peak.max(y.abs());
                io[c][i] = y;
            }
        }

        let s = &self.shared;
        // The editor needs the position to write automation, so it's always published
        s.rider_db.store(ride, Ordering::Relaxed);
        if self.editor_state.is_open() {
            s.input_peak.fetch_max(in_peak, Ordering::Relaxed);
            s.output_peak.fetch_max(out_peak, Ordering::Relaxed);
            s.vocal_level.store(self.rider.level_db(), Ordering::Relaxed);
            s.active.store(self.rider.active(), Ordering::Relaxed);
            s.music_activity.store(if sidechain.is_some() || self.test_signal { self.rider.music_activity() } else { 0.0 }, Ordering::Relaxed);
            self.repaint_counter += num_samples;
            if self.repaint_counter as f32 > self.sample_rate / 60.0 {
                self.repaint_counter = 0;
                s.repaint.request_repaint();
            }
        }
        ProcessStatus::Normal
    }
}

impl ClapPlugin for BFader {
    const CLAP_ID: &'static str = "com.breakersaudio.b-fader";
    const CLAP_DESCRIPTION: Option<&'static str> = Some("Automatic vocal gain rider: rides the vocal toward a target level, follows the music side chain, writes or reads its fader as automation");
    const CLAP_MANUAL_URL: Option<&'static str> = None;
    const CLAP_SUPPORT_URL: Option<&'static str> = None;
    const CLAP_FEATURES: &'static [ClapFeature] = &[ClapFeature::AudioEffect, ClapFeature::Stereo, ClapFeature::Mono, ClapFeature::Utility, ClapFeature::Mixing];
}

impl Vst3Plugin for BFader {
    const VST3_CLASS_ID: [u8; 16] = *b"BreakersBFader01";
    const VST3_SUBCATEGORIES: &'static [Vst3SubCategory] = &[Vst3SubCategory::Fx, Vst3SubCategory::Dynamics];
}

nice_export_clap!(BFader);
nice_export_vst3!(BFader);
