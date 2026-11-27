//! V-Tape 37 by Breakers Audio: a one-inch four-track tube tape machine. Three tape formulas, two
//! speeds, three bias settings and two modeled playback tracks; tube saturation, wow, flutter and
//! hiss; a slap, feedback or ping-pong tape delay with its own filters; VU meters; and an HQ
//! switch that oversamples the saturation. Mono and stereo.

mod editor;
mod factory;
mod params;

use atomic_float::AtomicF32;
use breakers_dsp::fourtrack::{self as ft, DelaySettings, FourTrack, Meters, Settings, Track};
use craft_dsp::dsp::DelayLine;
use nice_plug::prelude::*;
use nice_plug_egui::{EguiEditorState, RepaintNotifier};
use params::{Bias, DelayMode, DelayType, Formula, Speed, Tracks, VTape37Params, HP_OFF, LP_OFF, NOISE_OFF};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

/// The product line this plugin belongs to (its badge is printed on the faceplate).
pub const SERIES: breakers_kit::Series = breakers_kit::series::VINTAGE;

/// Settings are updated (and smoothed values read) once per this many samples.
const CHUNK: usize = 32;
const DEFAULT_BPM: f32 = 120.0;
/// Below this the machine counts as idle (the reels stop).
const IDLE_LEVEL: f32 = 1e-4;

/// State shared between the audio thread and the editor.
pub struct Shared {
    /// Mean squares since the editor last read them (the input after the Input level, and the
    /// output), per channel.
    pub input_ms: [AtomicF32; 2],
    pub output_ms: [AtomicF32; 2],
    /// The output reached full scale since the editor last looked.
    pub clip: AtomicBool,
    /// Audio is running through the machine (the host plays or there is signal).
    pub running: AtomicBool,
    pub mono: AtomicBool,
    /// The host tempo, for the synced delay times.
    pub bpm: AtomicF32,
    pub repaint: RepaintNotifier,
}

pub struct VTape37 {
    params: Arc<VTape37Params>,
    shared: Arc<Shared>,
    editor_state: Arc<EguiEditorState>,
    tape: FourTrack,
    dry: [DelayLine; 2],
    sample_rate: f32,
    channels: usize,
    bypass_mix: f32,
    repaint_counter: usize,
    /// Debug builds only: replace the input with plucked chords when `FP_TEST_SIGNAL` is set, so
    /// the standalone's dummy backend can exercise the meters.
    test_signal: bool,
    test_n: u64,
}

impl Default for VTape37 {
    fn default() -> Self {
        let params = Arc::new(VTape37Params::default());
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
        let capacity = FourTrack::latency_for(192_000.0) + 1;
        Self {
            params,
            shared: Arc::new(Shared {
                input_ms: [AtomicF32::new(0.0), AtomicF32::new(0.0)],
                output_ms: [AtomicF32::new(0.0), AtomicF32::new(0.0)],
                clip: AtomicBool::new(false),
                running: AtomicBool::new(false),
                mono: AtomicBool::new(false),
                bpm: AtomicF32::new(DEFAULT_BPM),
                repaint: RepaintNotifier::new(),
            }),
            editor_state: editor::default_state(),
            tape: FourTrack::new(48_000.0),
            dry: [DelayLine::new(capacity), DelayLine::new(capacity)],
            sample_rate: 48_000.0,
            channels: 2,
            bypass_mix: 0.0,
            repaint_counter: 0,
            test_signal: cfg!(debug_assertions) && std::env::var_os("FP_TEST_SIGNAL").is_some(),
            test_n: 0,
        }
    }
}

/// Plucked chords around 0 VU, with a little more on the left.
fn test_sample(n: &mut u64, sample_rate: f32) -> [f32; 2] {
    let t = *n as f32 / sample_rate;
    *n += 1;
    let beat = (t * 1.5).fract();
    let env = 0.4 + 0.6 * (-beat * 3.0).exp();
    let chord = [[110.0f32, 165.0, 220.0, 277.2], [98.0, 147.0, 196.0, 246.9]][(t / 2.67) as usize % 2];
    let mut v = 0.0;
    for (k, f) in chord.iter().enumerate() {
        v += (std::f32::consts::TAU * f * t).sin() / (k as f32 + 1.0);
    }
    let v = 0.22 * env * v;
    [v, 0.8 * v]
}

impl VTape37 {
    fn settings(&self, n: u32, bpm: f32) -> Settings {
        let p = &self.params;
        let f = |x: &FloatParam| x.smoothed.next_step(n);
        let tracks = match (p.tracks.value(), self.channels) {
            (Tracks::Three, _) => [Track::Three; 2],
            (Tracks::TwoThree, 2) => [Track::Two, Track::Three],
            _ => [Track::Two; 2],
        };
        let noise = p.noise.value();
        let (hp, lp) = (f(&p.delay_hp), f(&p.delay_lp));
        let time_ms = if p.delay_sync.value() {
            [p.delay_note_l.value().ms(bpm), p.delay_note_r.value().ms(bpm)]
        } else {
            [p.delay_time_l.value(), p.delay_time_r.value()]
        };
        Settings {
            formula: match p.formula.value() {
                Formula::F62 => ft::Formula::F62,
                Formula::F67 => ft::Formula::F67,
                Formula::F72 => ft::Formula::F72,
            },
            speed: match p.speed.value() {
                Speed::Low => ft::Speed::Low,
                Speed::High => ft::Speed::High,
            },
            bias: match p.bias.value() {
                Bias::Nominal => ft::Bias::Nominal,
                Bias::Plus3 => ft::Bias::Plus3,
                Bias::Plus5 => ft::Bias::Plus5,
            },
            tracks,
            input_db: f(&p.input),
            output_db: f(&p.output),
            sat: f(&p.sat),
            wow_depth: f(&p.wow_depth),
            wow_rate: f(&p.wow_rate),
            flutter_depth: f(&p.flutter_depth),
            flutter_rate: f(&p.flutter_rate),
            noise_db: (noise > NOISE_OFF + 0.05).then_some(noise),
            hq: p.hq.value(),
            delay: DelaySettings {
                kind: match p.delay_type.value() {
                    DelayType::Slap => ft::DelayType::Slap,
                    DelayType::Feedback => ft::DelayType::Feedback,
                    DelayType::PingPong => ft::DelayType::PingPong,
                },
                send_return: p.delay_mode.value() == DelayMode::SendReturn,
                level: [f(&p.delay_level_l) / 100.0, f(&p.delay_level_r) / 100.0].map(|l| if l < 0.01 { 0.0 } else { l }),
                time_ms,
                hp_hz: (hp > HP_OFF + 0.5).then_some(hp),
                lp_hz: (lp < LP_OFF - 0.5).then_some(lp),
            },
        }
    }
}

impl Plugin for VTape37 {
    const NAME: &'static str = "V-Tape 37";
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

    type Editor = nice_plug_egui::EguiEditor<editor::VTape37Editor>;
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
        self.channels = layout.main_output_channels.map_or(2, |c| c.get() as usize).min(2);
        self.shared.mono.store(self.channels == 1, Ordering::Relaxed);
        self.tape = FourTrack::new(self.sample_rate);
        let s = self.settings(0, DEFAULT_BPM);
        self.tape.set(&s);
        self.tape.snap();
        let latency = self.tape.latency();
        self.dry.iter_mut().for_each(|d| d.set_delay(latency));
        context.set_latency_samples(latency as u32);
        true
    }

    fn reset(&mut self) {
        self.tape.reset();
        self.dry.iter_mut().for_each(DelayLine::reset);
        self.bypass_mix = if self.params.bypass.value() { 1.0 } else { 0.0 };
    }

    fn process(&mut self, buffer: &mut Buffer, _aux: &mut AuxiliaryBuffers, context: &mut impl ProcessContext<Self>) -> ProcessStatus {
        let num_samples = buffer.samples();
        let channels = buffer.channels().min(2);
        if num_samples == 0 || channels == 0 {
            return ProcessStatus::Normal;
        }
        let transport = context.transport();
        let bpm = transport.tempo.map_or(DEFAULT_BPM, |t| t as f32);
        let playing = transport.playing;
        let p = self.params.clone();
        let bypass_target = if p.bypass.value() { 1.0 } else { 0.0 };
        let bypass_step = 1.0 / (0.01 * self.sample_rate);
        let mut meters = Meters::default();
        let mut loudest = 0.0f32;
        let io = buffer.as_slice();
        let mut start = 0;
        while start < num_samples {
            let n = CHUNK.min(num_samples - start);
            let s = self.settings(n as u32, bpm);
            self.tape.set(&s);
            for i in start..start + n {
                let mut x = [io[0][i], io[channels - 1][i]];
                if self.test_signal {
                    x = test_sample(&mut self.test_n, self.sample_rate);
                }
                loudest = loudest.max(x[0].abs()).max(x[1].abs());
                let y = self.tape.process(x, channels, &mut meters);
                let dry = [self.dry[0].process(x[0]), self.dry[1].process(x[1])];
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
            let count = meters.samples.max(1) as f32;
            for c in 0..2 {
                s.input_ms[c].fetch_max(meters.input_sum[c] / count, r);
                s.output_ms[c].fetch_max(meters.output_sum[c] / count, r);
            }
            if meters.output_peak.iter().any(|&p| p >= 1.0) {
                s.clip.store(true, r);
            }
            s.running.store(playing || loudest > IDLE_LEVEL, r);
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

impl ClapPlugin for VTape37 {
    const CLAP_ID: &'static str = "com.breakersaudio.v-tape-37";
    const CLAP_DESCRIPTION: Option<&'static str> = Some("One-inch four-track tube tape machine: three tape formulas, speed, bias, wow, flutter, hiss, saturation and a tape delay");
    const CLAP_MANUAL_URL: Option<&'static str> = None;
    const CLAP_SUPPORT_URL: Option<&'static str> = None;
    const CLAP_FEATURES: &'static [ClapFeature] = &[ClapFeature::AudioEffect, ClapFeature::Distortion, ClapFeature::Delay, ClapFeature::Stereo, ClapFeature::Mono];
}

impl Vst3Plugin for VTape37 {
    const VST3_CLASS_ID: [u8; 16] = *b"BreakersVTape371";
    const VST3_SUBCATEGORIES: &'static [Vst3SubCategory] = &[Vst3SubCategory::Fx, Vst3SubCategory::Distortion, Vst3SubCategory::Delay];
}

nice_export_clap!(VTape37);
nice_export_vst3!(VTape37);
