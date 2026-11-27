//! S-Space by Breakers Audio: four delays (Tape, Throw, Slap, Crowd) and four reverbs (Plate,
//! Room, Hall, Space) on fader strips, with a routing matrix that sends any delay into any
//! reverb and/or the mix. Stereo and mono-to-stereo layouts.

mod editor;
mod factory;
mod params;

use atomic_float::AtomicF32;
use breakers_dsp::space::{EchoSettings, ReverbSettings, RouteSettings, SlapSettings, Space, SpaceMeters, SpaceSettings, StripSettings, TapSettings};
use nice_plug::prelude::*;
use nice_plug_egui::{EguiEditorState, RepaintNotifier};
use params::{EchoParams, SSpaceParams, StripParams};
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
    /// After the input gain, and the output, linear.
    pub input_peak: [AtomicF32; 2],
    pub output_peak: [AtomicF32; 2],
    /// Each processor's output after its fader (delays, then reverbs).
    pub strip_peak: [AtomicF32; 8],
    /// The track is mono (mono-to-stereo layout): one input meter.
    pub mono: AtomicBool,
    pub bpm: AtomicF32,
    pub repaint: RepaintNotifier,
}

pub struct SSpace {
    params: Arc<SSpaceParams>,
    shared: Arc<Shared>,
    editor_state: Arc<EguiEditorState>,
    console: Space,
    sample_rate: f32,
    mono: bool,
    bypass_mix: f32,
    repaint_counter: usize,
    /// Debug builds only: replace the input with a drum and synth loop when `FP_TEST_SIGNAL` is
    /// set, so the standalone's dummy backend can exercise the meters and effects.
    test_signal: bool,
    test_n: u64,
}

impl Default for SSpace {
    fn default() -> Self {
        let params = Arc::new(SSpaceParams::default());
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
                strip_peak: std::array::from_fn(|_| AtomicF32::new(0.0)),
                mono: AtomicBool::new(false),
                bpm: AtomicF32::new(DEFAULT_BPM),
                repaint: RepaintNotifier::new(),
            }),
            editor_state: editor::default_state(),
            console: Space::new(48_000.0),
            sample_rate: 48_000.0,
            mono: false,
            bypass_mix: 0.0,
            repaint_counter: 0,
            test_signal: cfg!(debug_assertions) && std::env::var_os("FP_TEST_SIGNAL").is_some(),
            test_n: 0,
        }
    }
}

/// A two-bar loop at 120 BPM: a kick on 1 and 3, a snare on 2 and 4 and a plucked synth note
/// on every off-beat eighth of the first bar.
fn test_sample(n: &mut u64, sample_rate: f32) -> f32 {
    use std::f32::consts::TAU;
    let t = *n as f32 / sample_rate;
    *n += 1;
    let beat = t % 0.5;
    let index = (t / 0.5) as usize % 8;
    let noise = |k: u64| ((k as f32 * 12.9898).sin() * 43758.547).rem_euclid(1.0) * 2.0 - 1.0;
    let drum = if index % 2 == 0 {
        // Kick: a falling sine
        let f = 50.0 + 90.0 * (-beat * 30.0).exp();
        0.7 * (TAU * f * beat).sin() * (-beat * 9.0).exp()
    } else {
        // Snare: noise and a body tone
        (0.4 * noise(*n) + 0.3 * (TAU * 190.0 * beat).sin()) * (-beat * 22.0).exp()
    };
    let eighth = t % 0.25;
    let pluck = if index < 4 && eighth >= 0.125 {
        let e = eighth - 0.125;
        let note = [392.0, 440.0, 523.3, 587.3][index];
        let saw = 2.0 * (e * note).fract() - 1.0;
        0.18 * saw * (-e * 14.0).exp()
    } else {
        0.0
    };
    0.6 * (drum + pluck)
}

fn strip(p: &StripParams, n: u32) -> StripSettings {
    StripSettings {
        fader_db: p.fader.smoothed.next_step(n),
        hp_hz: p.hp.smoothed.next_step(n),
        lp_hz: p.lp.smoothed.next_step(n),
        solo: p.solo.value(),
        mute: p.mute.value(),
        modulation: p.modulation.smoothed.next_step(n),
    }
}

fn echo(p: &EchoParams, n: u32) -> EchoSettings {
    EchoSettings {
        taps: [
            TapSettings { ms: p.t1.smoothed.next_step(n), sync: p.sync1.value(), note: p.note1.value() as usize, feedback: p.fb1.smoothed.next_step(n) / 100.0 },
            TapSettings { ms: p.t2.smoothed.next_step(n), sync: p.sync2.value(), note: p.note2.value() as usize, feedback: p.fb2.smoothed.next_step(n) / 100.0 },
        ],
        offset: p.offset.smoothed.next_step(n) / 100.0,
    }
}

fn settings(p: &SSpaceParams, n: u32, bpm: f32, mono: bool) -> SpaceSettings {
    let strips = p.strips();
    let routes = p.routes();
    let verbs = p.verbs();
    SpaceSettings {
        input_db: p.input.smoothed.next_step(n),
        output_db: p.output.smoothed.next_step(n),
        mix: p.mix.smoothed.next_step(n) / 100.0,
        bpm,
        delay_strips: std::array::from_fn(|i| strip(strips[i], n)),
        routes: std::array::from_fn(|i| {
            let r = routes[i];
            RouteSettings {
                to: r.to().map(|b| b.value()),
                send_db: r.sends().map(|s| s.smoothed.next_step(n)),
                out: r.to_out.value(),
                out_db: r.out_level.smoothed.next_step(n),
            }
        }),
        tape: echo(&p.tape_echo, n),
        throw: echo(&p.throw_echo, n),
        throw_gated: p.throw_trig_on.value(),
        throw_trigger: p.throw_trigger.value(),
        slap: SlapSettings {
            tap: TapSettings { ms: p.slap_time.smoothed.next_step(n), sync: p.slap_sync.value(), note: p.slap_note.value() as usize, feedback: p.slap_fb.smoothed.next_step(n) / 100.0 },
            vso: p.slap_vso.value() as usize,
        },
        crowd_width: p.crowd_width.smoothed.next_step(n) / 100.0,
        reverb_strips: std::array::from_fn(|i| strip(strips[4 + i], n)),
        reverbs: std::array::from_fn(|i| {
            let v = verbs[i];
            ReverbSettings {
                predelay_ms: v.predelay.smoothed.next_step(n),
                time_s: v.time.smoothed.next_step(n),
                rt_low: v.rt_low.smoothed.next_step(n),
                rt_high: v.rt_high.smoothed.next_step(n),
                decay: if i == 3 { p.space_decay.smoothed.next_step(n) } else { breakers_dsp::space::DECAY_MIN },
            }
        }),
        mono_in: mono,
    }
}

impl Plugin for SSpace {
    const NAME: &'static str = "S-Space";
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

    type Editor = nice_plug_egui::EguiEditor<editor::SSpaceEditor>;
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
        self.console = Space::new(self.sample_rate);
        self.console.set(&settings(&self.params, 0, DEFAULT_BPM, self.mono));
        self.console.snap();
        true
    }

    fn reset(&mut self) {
        self.console.reset();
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
        let mut meters = SpaceMeters::default();
        let io = buffer.as_slice();
        let mut start = 0;
        while start < num_samples {
            let n = CHUNK.min(num_samples - start);
            self.console.set(&settings(&p, n as u32, bpm, mono));
            for i in start..start + n {
                let mut x = if mono { [io[0][i]; 2] } else { [io[0][i], io[1][i]] };
                if self.test_signal {
                    x = [test_sample(&mut self.test_n, self.sample_rate); 2];
                }
                let y = self.console.process(x, &mut meters);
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
            for (a, v) in s.strip_peak.iter().zip(meters.strips) {
                a.fetch_max(v, r);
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

impl ClapPlugin for SSpace {
    const CLAP_ID: &'static str = "com.breakersaudio.s-space";
    const CLAP_DESCRIPTION: Option<&'static str> = Some("Four delays and four reverbs on fader strips, with a routing matrix from any delay into any reverb");
    const CLAP_MANUAL_URL: Option<&'static str> = None;
    const CLAP_SUPPORT_URL: Option<&'static str> = None;
    const CLAP_FEATURES: &'static [ClapFeature] = &[ClapFeature::AudioEffect, ClapFeature::Reverb, ClapFeature::Delay, ClapFeature::Stereo, ClapFeature::Mono];
}

impl Vst3Plugin for SSpace {
    const VST3_CLASS_ID: [u8; 16] = *b"BreakersSSpace01";
    const VST3_SUBCATEGORIES: &'static [Vst3SubCategory] = &[Vst3SubCategory::Fx, Vst3SubCategory::Reverb, Vst3SubCategory::Delay];
}

nice_export_clap!(SSpace);
nice_export_vst3!(SSpace);
