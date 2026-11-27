//! V-ADT 66 by Breakers Audio: artificial double tracking with two tape machines. A source and
//! one or two doubles, each on its own strip (pan, tape drive, mute, phase, level); the doubles'
//! timing set by the ADT position, a hand-ridden Varispeed and an LFO (free or synced to bars);
//! Live mode for zero latency. Mono, mono-to-stereo and stereo.

mod editor;
mod factory;
mod params;

use atomic_float::AtomicF32;
use breakers_dsp::adt::{Adt, AdtMeters, AdtSettings, InputSource as DspInput, Strip};
use craft_dsp::dsp::DelayLine;
use nice_plug::prelude::*;
use nice_plug_egui::{EguiEditorState, RepaintNotifier};
use params::{InputSource, Monitor, StripParams, VAdt66Params};
use std::sync::atomic::Ordering;
use std::sync::Arc;

/// The product line this plugin belongs to (its badge is printed on the faceplate).
pub const SERIES: breakers_kit::Series = breakers_kit::series::VINTAGE;

/// Settings are updated (and smoothed values read) once per this many samples.
const CHUNK: usize = 32;
const DEFAULT_BPM: f32 = 120.0;

/// State shared between the audio thread and the editor.
pub struct Shared {
    /// Peaks since the editor last read them, linear.
    pub input_peak: [AtomicF32; 2],
    pub output_peak: [AtomicF32; 2],
    /// The doubles' current delays relative to the source, ms.
    pub offsets: [AtomicF32; 2],
    /// Whether the plugin runs with a mono input, and a mono output.
    pub mono_in: std::sync::atomic::AtomicBool,
    pub mono_out: std::sync::atomic::AtomicBool,
    pub repaint: RepaintNotifier,
}

pub struct VAdt66 {
    params: Arc<VAdt66Params>,
    shared: Arc<Shared>,
    editor_state: Arc<EguiEditorState>,
    adt: Adt,
    sample_rate: f32,
    channels_in: usize,
    stereo_out: bool,
    latency: usize,
    dry: [DelayLine; 2],
    bypass_mix: f32,
    repaint_counter: usize,
    /// Debug builds only: replace the input with a sung phrase when `FP_TEST_SIGNAL` is set.
    test_signal: bool,
    test_n: u64,
    test_phase: f32,
}

impl Default for VAdt66 {
    fn default() -> Self {
        let params = Arc::new(VAdt66Params::default());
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
        let capacity = Adt::latency_for(false, 192_000.0) + 1;
        Self {
            params,
            shared: Arc::new(Shared {
                input_peak: [AtomicF32::new(0.0), AtomicF32::new(0.0)],
                output_peak: [AtomicF32::new(0.0), AtomicF32::new(0.0)],
                offsets: [AtomicF32::new(0.0), AtomicF32::new(0.0)],
                mono_in: false.into(),
                mono_out: false.into(),
                repaint: RepaintNotifier::new(),
            }),
            editor_state: editor::default_state(),
            adt: Adt::new(48_000.0),
            sample_rate: 48_000.0,
            channels_in: 2,
            stereo_out: true,
            latency: 0,
            dry: [DelayLine::new(capacity), DelayLine::new(capacity)],
            bypass_mix: 0.0,
            repaint_counter: 0,
            test_signal: cfg!(debug_assertions) && std::env::var_os("FP_TEST_SIGNAL").is_some(),
            test_n: 0,
            test_phase: 0.0,
        }
    }
}

/// A sung phrase at 120 BPM: a buzzy voice with two formants and a note per beat.
fn test_sample(n: &mut u64, phase: &mut f32, sample_rate: f32) -> f32 {
    use std::f32::consts::TAU;
    let t = *n as f32 / sample_rate;
    *n += 1;
    let beat = t % 0.5;
    let index = (t / 0.5) as usize % 8;
    let note = [196.0, 220.0, 246.9, 293.7, 329.6, 293.7, 246.9, 220.0][index];
    let vibrato = 1.0 + 0.005 * (TAU * 5.5 * t).sin();
    *phase = (*phase + note * vibrato / sample_rate) % 1.0;
    let saw = 2.0 * *phase - 1.0;
    let voice = 0.6 * saw + 0.25 * (TAU * 700.0 * t).sin() * saw.abs() + 0.15 * (TAU * 1200.0 * t).sin() * saw.abs();
    let envelope = if index == 7 { 0.0 } else { (beat * 30.0).min(1.0) * (1.0 - (beat - 0.4).max(0.0) * 10.0).max(0.0) };
    0.4 * voice * envelope
}

fn strip(p: &StripParams, n: u32) -> Strip {
    Strip {
        pan: p.pan.smoothed.next_step(n) / 100.0,
        drive: p.drive.smoothed.next_step(n),
        mute: p.mute.value(),
        invert: p.phase.value(),
        level_db: p.level.smoothed.next_step(n),
    }
}

impl VAdt66 {
    fn settings(&self, n: u32, lfo_hz: f32) -> AdtSettings {
        let p = &self.params;
        AdtSettings {
            input: match p.input.value() {
                InputSource::Left => DspInput::Left,
                InputSource::Both => DspInput::Both,
                InputSource::Right => DspInput::Right,
            },
            live: p.live.value(),
            adt2: p.adt2.value(),
            position_ms: [p.position.smoothed.next_step(n), p.position2.smoothed.next_step(n)],
            varispeed: p.varispeed.value(),
            varispeed_range_ms: p.vs_range.value() as f32,
            lfo_on: p.lfo_on.value(),
            lfo_range_ms: p.lfo_range.value() as f32,
            lfo_hz,
            lfo_shape: p.lfo_shape.value().dsp(),
            strips: [strip(&p.src, n), strip(&p.adt, n), strip(&p.adt2_strip, n)],
        }
    }

    fn set_latency(&mut self, latency: usize) {
        self.latency = latency;
        self.dry.iter_mut().for_each(|d| d.set_delay(latency));
    }
}

impl Plugin for VAdt66 {
    const NAME: &'static str = "V-ADT 66";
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
        AudioIOLayout {
            main_input_channels: NonZeroU32::new(1),
            main_output_channels: NonZeroU32::new(1),
            ..AudioIOLayout::const_default()
        },
    ];

    type Editor = nice_plug_egui::EguiEditor<editor::VAdt66Editor>;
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
        self.channels_in = layout.main_input_channels.map_or(2, |c| c.get() as usize).min(2);
        self.stereo_out = layout.main_output_channels.map_or(2, |c| c.get()) >= 2;
        self.shared.mono_in.store(self.channels_in == 1, Ordering::Relaxed);
        self.shared.mono_out.store(!self.stereo_out, Ordering::Relaxed);
        self.adt = Adt::new(self.sample_rate);
        let s = self.settings(0, self.params.lfo_rate.value());
        let latency = self.adt.set(&s);
        self.adt.snap();
        self.set_latency(latency);
        context.set_latency_samples(latency as u32);
        true
    }

    fn reset(&mut self) {
        self.adt.reset();
        self.dry.iter_mut().for_each(DelayLine::reset);
        self.bypass_mix = if self.params.bypass.value() { 1.0 } else { 0.0 };
    }

    fn process(&mut self, buffer: &mut Buffer, _aux: &mut AuxiliaryBuffers, context: &mut impl ProcessContext<Self>) -> ProcessStatus {
        let num_samples = buffer.samples();
        let channels = buffer.channels().min(2);
        if num_samples == 0 || channels == 0 {
            return ProcessStatus::Normal;
        }
        let p = self.params.clone();

        // LFO rate: free in Hz, or one cycle per so many bars of the host's tempo and meter. While
        // the host plays, a synced LFO follows the song position.
        let transport = context.transport();
        let mut lfo_hz = p.lfo_rate.value();
        let mut lfo_phase = None;
        if p.lfo_sync.value() {
            let bpm = transport.tempo.map_or(DEFAULT_BPM, |t| t as f32);
            let beats_per_bar = match (transport.time_sig_numerator, transport.time_sig_denominator) {
                (Some(n), Some(d)) if n > 0 && d > 0 => n as f32 * 4.0 / d as f32,
                _ => 4.0,
            };
            let cycle_beats = p.lfo_bars.value().bars() * beats_per_bar;
            lfo_hz = bpm / 60.0 / cycle_beats;
            if transport.playing {
                lfo_phase = transport.pos_beats().map(|b| (b / cycle_beats as f64).rem_euclid(1.0) as f32);
            }
        }
        if let Some(phase) = lfo_phase {
            self.adt.set_lfo_phase(phase);
        }

        let bypass_target = if p.bypass.value() { 1.0 } else { 0.0 };
        let bypass_step = 1.0 / (0.01 * self.sample_rate);
        let mono_monitor = p.monitor.value() == Monitor::Mono;
        let mut meters = AdtMeters::default();
        let io = buffer.as_slice();
        let channels_in = self.channels_in.min(channels);
        let mut start = 0;
        while start < num_samples {
            let n = CHUNK.min(num_samples - start);
            let s = self.settings(n as u32, lfo_hz);
            let latency = self.adt.set(&s);
            if latency != self.latency {
                self.set_latency(latency);
                context.set_latency_samples(latency as u32);
            }
            for i in start..start + n {
                let mut x = [io[0][i], io[channels_in.max(1) - 1][i]];
                if self.test_signal {
                    x = [test_sample(&mut self.test_n, &mut self.test_phase, self.sample_rate); 2];
                }
                let y = self.adt.process(x, channels_in, self.stereo_out && channels > 1, mono_monitor, &mut meters);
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
            for c in 0..2 {
                s.input_peak[c].fetch_max(meters.input[c], r);
                s.output_peak[c].fetch_max(meters.output[c] * (1.0 - self.bypass_mix), r);
                s.offsets[c].store(self.adt.offsets_ms()[c], r);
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

impl ClapPlugin for VAdt66 {
    const CLAP_ID: &'static str = "com.breakersaudio.v-adt-66";
    const CLAP_DESCRIPTION: Option<&'static str> = Some("Artificial double tracking with two tape machines: varispeed, LFO, tape drive, flanging and phasing");
    const CLAP_MANUAL_URL: Option<&'static str> = None;
    const CLAP_SUPPORT_URL: Option<&'static str> = None;
    const CLAP_FEATURES: &'static [ClapFeature] = &[ClapFeature::AudioEffect, ClapFeature::Delay, ClapFeature::Flanger, ClapFeature::Phaser, ClapFeature::Stereo, ClapFeature::Mono];
}

impl Vst3Plugin for VAdt66 {
    const VST3_CLASS_ID: [u8; 16] = *b"BreakersVADT6601";
    const VST3_SUBCATEGORIES: &'static [Vst3SubCategory] = &[Vst3SubCategory::Fx, Vst3SubCategory::Modulation, Vst3SubCategory::Delay];
}

nice_export_clap!(VAdt66);
nice_export_vst3!(VAdt66);
