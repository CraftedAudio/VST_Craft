//! VocalPitch RT by Aldebaran Audio: real-time pitch correction for voices and solo
//! instruments, from transparent to hard-tuned.
//!
//! The engine lives in `aldebaran_dsp::tuner` (shared with the suite's graphical editor); this
//! crate maps the parameters onto it, routes MIDI target notes, keeps a dry path aligned with
//! the latency for bypass, and feeds the display.

mod editor;
mod factory;
mod params;

use aldebaran_dsp::correct::CorrectSettings;
use aldebaran_dsp::notes::Targets;
use aldebaran_dsp::tuner::{Tuner, TunerSettings, TRACE_LEN};
use aldebaran_dsp::vibrato::GenSettings;
use atomic_float::AtomicF32;
use nice_plug::midi::Key;
use nice_plug::prelude::*;
use nice_plug_egui::{EguiEditorState, RepaintNotifier};
use params::VocalPitchRTParams;
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicU64, AtomicU8, AtomicUsize, Ordering};
use std::sync::Arc;

/// Settings are refreshed this often (samples).
const CHUNK: usize = 64;

/// Detection requests from the editor.
pub const REQ_NONE: u8 = 0;
pub const REQ_START: u8 = 1;
pub const REQ_CANCEL: u8 = 2;
/// Range detection result: nothing pitched was heard.
pub const RANGE_NOTHING: i32 = -2;

/// State shared between the audio thread and the editor.
pub struct Shared {
    /// The sung pitch, the output pitch and the target note (MIDI; NaN when there is none).
    pub detected: AtomicF32,
    pub output: AtomicF32,
    pub target: AtomicF32,
    /// The correction applied (cents).
    pub change_cents: AtomicF32,
    /// Detected vibrato depth (cents).
    pub vibrato_depth: AtomicF32,
    /// The output-vibrato trace (semitones around the note), newest at `trace_pos`.
    pub trace: [AtomicF32; TRACE_LEN],
    pub trace_pos: AtomicUsize,
    /// MIDI notes held (bit per note).
    pub held: [AtomicU64; 2],
    pub latency_ms: AtomicF32,
    pub mono: AtomicBool,
    /// Key detection: request, progress (negative when idle) and result (key * 2 + minor, or -1).
    pub key_request: AtomicU8,
    pub key_progress: AtomicF32,
    pub key_result: AtomicI32,
    /// Range detection: request, progress and result (range index, [`RANGE_NOTHING`] or -1).
    pub range_request: AtomicU8,
    pub range_progress: AtomicF32,
    pub range_result: AtomicI32,
    pub repaint: RepaintNotifier,
}

impl Shared {
    fn new() -> Self {
        Self {
            detected: AtomicF32::new(f32::NAN),
            output: AtomicF32::new(f32::NAN),
            target: AtomicF32::new(f32::NAN),
            change_cents: AtomicF32::new(0.0),
            vibrato_depth: AtomicF32::new(0.0),
            trace: std::array::from_fn(|_| AtomicF32::new(0.0)),
            trace_pos: AtomicUsize::new(0),
            held: [AtomicU64::new(0), AtomicU64::new(0)],
            latency_ms: AtomicF32::new(0.0),
            mono: AtomicBool::new(false),
            key_request: AtomicU8::new(REQ_NONE),
            key_progress: AtomicF32::new(-1.0),
            key_result: AtomicI32::new(-1),
            range_request: AtomicU8::new(REQ_NONE),
            range_progress: AtomicF32::new(-1.0),
            range_result: AtomicI32::new(-1),
            repaint: RepaintNotifier::new(),
        }
    }
}

pub(crate) fn tuner_settings(p: &VocalPitchRTParams) -> TunerSettings {
    TunerSettings {
        range: p.range.value().range(),
        latency: p.latency.value().mode(),
        correct: CorrectSettings {
            algorithm: p.algorithm.value().algorithm(),
            retune_s: p.retune.value() * 0.001,
            humanize: p.humanize.value() / 100.0,
            expression: p.expression.value() / 100.0,
            preserve_vibrato: p.preserve.value(),
            vibrato_amount: p.vib_amount.value() / 100.0,
            ..CorrectSettings::default()
        },
        threshold: p.vib_threshold.value().threshold(),
        transpose: p.transpose.value() as f32,
        formant: p.formant.value(),
        detune_cents: p.detune.value(),
        tracking: p.tracking.value() / 100.0,
        vibrato_gen: GenSettings {
            on: p.vfx_on.value(),
            rate_hz: p.vfx_rate.value(),
            shape: p.vfx_shape.value().shape(),
            delay_s: p.vfx_delay.value() * 0.001,
            attack_s: p.vfx_attack.value() * 0.001,
            variation_s: p.vfx_variation.value() * 0.001,
            pitch_cents: p.vfx_pitch.value(),
            amp_db: p.vfx_amp.value(),
            timbre_db: p.vfx_timbre.value(),
            ..GenSettings::default()
        },
        ..TunerSettings::default()
    }
}

/// The notes the voice may be tuned to.
pub(crate) fn targets(p: &VocalPitchRTParams, held: &[u64; 2]) -> Targets {
    if p.midi.value() {
        Targets::from_held(held, p.octave_sync.value())
    } else {
        Targets::from_scale(p.key.value().pitch_class(), p.scale.value().scale(), |n| p.note_override(n))
    }
}

/// Work for the GUI thread.
pub enum Task {
    /// A key arrived from KeySense.
    ReceiveKey,
}

/// Sets a key received from KeySense (on the GUI thread). Like a detected key, it clears the
/// keyboard's note edits.
fn receive_key(params: &VocalPitchRTParams, receiver: &aldebaran_kit::keybus::KeyReceiver) {
    let Some((key, gui)) = receiver.take() else { return };
    let gui = gui.as_ref();
    aldebaran_kit::keybus::apply_key(gui, &params.key, &params.scale, &params.detune, &key);
    for n in params.notes.iter() {
        if n.state.value() != 0 {
            aldebaran_kit::keybus::set_received(gui, &n.state, 0);
        }
    }
}

pub struct VocalPitchRT {
    params: Arc<VocalPitchRTParams>,
    shared: Arc<Shared>,
    receiver: Arc<aldebaran_kit::keybus::KeyReceiver>,
    editor_state: Arc<EguiEditorState>,
    tuner: Tuner,
    sample_rate: f32,
    latency: usize,
    held: [u64; 2],
    bypass_mix: f32,
    repaint_counter: usize,
    trace_copied: usize,
    /// Debug builds only: replace the input with a sung phrase when `FP_TEST_SIGNAL` is set.
    test_signal: bool,
    test_n: u64,
    test_phase: f32,
}

impl Default for VocalPitchRT {
    fn default() -> Self {
        let params = Arc::new(VocalPitchRTParams::default());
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
        // Debug builds only: set parameters by ID for screenshots, e.g. FP_PARAMS="key=A;scale=Minor"
        if let (true, Ok(list)) = (cfg!(debug_assertions), std::env::var("FP_PARAMS")) {
            let map: std::collections::HashMap<String, ParamPtr> = params.param_map().into_iter().map(|(id, p, _)| (id, p)).collect();
            for (id, value) in list.split(';').filter_map(|kv| kv.split_once('=')) {
                if let Some(p) = map.get(id.trim()) {
                    // SAFETY: nothing else uses the parameters while the plugin is being constructed
                    unsafe {
                        if let Some(norm) = p.string_to_normalized_value(value.trim()) {
                            p._internal_set_normalized_value(norm);
                        }
                    }
                }
            }
        }
        Self {
            receiver: aldebaran_kit::keybus::KeyReceiver::new(params.receive_key.clone()),
            params,
            shared: Arc::new(Shared::new()),
            editor_state: editor::default_state(),
            tuner: Tuner::new(48_000.0, 1),
            sample_rate: 48_000.0,
            latency: 0,
            held: [0; 2],
            bypass_mix: 0.0,
            repaint_counter: 0,
            trace_copied: 0,
            test_signal: cfg!(debug_assertions) && std::env::var_os("FP_TEST_SIGNAL").is_some(),
            test_n: 0,
            test_phase: 0.0,
        }
    }
}

/// A sung phrase at 100 BPM, sung a little out of tune: a voice of harmonics under two
/// formants, vibrato on the longer notes and a scoop into each one.
fn test_sample(n: &mut u64, phase: &mut f32, sample_rate: f32) -> f32 {
    use std::f32::consts::TAU;
    let t = *n as f32 / sample_rate;
    *n += 1;
    let beat_s = 0.6;
    let index = (t / beat_s) as usize % 8;
    let pos = t % beat_s;
    // An A minor phrase from A2 (MIDI 57), each note off by up to ±40 cents
    let notes = [57.0, 60.3, 64.0 - 0.35, 62.2, 60.0 - 0.25, 59.4, 57.0 + 0.3, 57.0];
    let scoop = -0.6 * (-pos / 0.05).exp();
    let vibrato = 0.25 * (TAU * 5.5 * t).sin() * (pos / 0.3).min(1.0);
    let midi = notes[index] + scoop + vibrato;
    let f = 440.0 * ((midi - 69.0) / 12.0).exp2();
    *phase = (*phase + f / sample_rate) % 1.0;
    let voice: f32 = (1..24)
        .map(|h| {
            let fh = f * h as f32;
            let env = (-((fh - 700.0) / 300.0).powi(2)).exp() + 0.6 * (-((fh - 1200.0) / 400.0).powi(2)).exp() + 0.05;
            env * (TAU * (*phase * h as f32).fract()).sin() / (h as f32).sqrt()
        })
        .sum();
    let envelope = if index == 7 { 0.0 } else { (pos * 30.0).min(1.0) * (1.0 - (pos - 0.5).max(0.0) * 10.0).max(0.0) };
    0.25 * voice * envelope
}

impl VocalPitchRT {
    fn set_latency(&mut self, latency: usize) {
        self.latency = latency;
        self.shared.latency_ms.store(latency as f32 / self.sample_rate * 1000.0, Ordering::Relaxed);
    }

    fn note_event(&mut self, note: u8, on: bool) {
        let n = note as usize & 127;
        let bit = 1u64 << (n % 64);
        if on {
            self.held[n / 64] |= bit;
        } else {
            self.held[n / 64] &= !bit;
        }
    }

    fn midi_event<S>(&mut self, event: &NoteEvent<S>) {
        match *event {
            NoteEvent::NoteOn { key: Key::Number(note), velocity, .. } => self.note_event(note, velocity > 0.0),
            NoteEvent::NoteOff { key: Key::Number(note), .. } => self.note_event(note, false),
            // A wildcard note off releases everything
            NoteEvent::NoteOff { key: Key::Wildcard, .. } => self.held = [0; 2],
            _ => {}
        }
    }

    /// Detection requests from the editor, and results back to it.
    fn detection(&mut self) {
        let s = &self.shared;
        let r = Ordering::Relaxed;
        match s.key_request.swap(REQ_NONE, r) {
            REQ_START => self.tuner.start_key_detection(),
            REQ_CANCEL => self.tuner.cancel_key_detection(),
            _ => {}
        }
        match s.range_request.swap(REQ_NONE, r) {
            REQ_START => self.tuner.start_range_detection(),
            REQ_CANCEL => self.tuner.cancel_range_detection(),
            _ => {}
        }
        if let Some((key, scale)) = self.tuner.take_key_result() {
            let minor = scale == aldebaran_dsp::notes::Scale::Minor;
            s.key_result.store(key as i32 * 2 + minor as i32, r);
        }
        if let Some(range) = self.tuner.take_range_result() {
            s.range_result.store(range.map_or(RANGE_NOTHING, |v| v.index() as i32), r);
        }
        s.key_progress.store(self.tuner.key_progress().unwrap_or(-1.0), r);
        s.range_progress.store(self.tuner.range_progress().unwrap_or(-1.0), r);
    }
}

impl Plugin for VocalPitchRT {
    const NAME: &'static str = "VocalPitch RT";
    const VENDOR: &'static str = aldebaran_kit::SUITE.vendor;
    const URL: &'static str = aldebaran_kit::SUITE.url;
    const EMAIL: &'static str = aldebaran_kit::SUITE.email;
    const VERSION: &'static str = env!("CARGO_PKG_VERSION");

    const AUDIO_IO_LAYOUTS: &'static [AudioIOLayout] = &[
        AudioIOLayout {
            main_input_channels: NonZeroU32::new(1),
            main_output_channels: NonZeroU32::new(1),
            ..AudioIOLayout::const_default()
        },
        AudioIOLayout {
            main_input_channels: NonZeroU32::new(2),
            main_output_channels: NonZeroU32::new(2),
            ..AudioIOLayout::const_default()
        },
    ];

    const MIDI_INPUT: MidiConfig = MidiConfig::Basic;

    type Editor = nice_plug_egui::EguiEditor<editor::VocalPitchRTEditor>;
    type SysExMessage = ();
    type BackgroundTask = Task;

    fn params(&self) -> Arc<dyn Params> {
        self.params.clone()
    }

    fn task_executor(&mut self) -> TaskExecutor<Self> {
        let (params, receiver) = (self.params.clone(), self.receiver.clone());
        Box::new(move |task| match task {
            Task::ReceiveKey => receive_key(&params, &receiver),
        })
    }

    fn editor(&mut self, async_executor: AsyncExecutor<Self>) -> Option<Self::Editor> {
        // Called once, when the plugin is created: keys can arrive whether or not the editor opens
        self.receiver.start(move || async_executor.execute_gui(Task::ReceiveKey));
        editor::create(self.params.clone(), self.shared.clone(), self.receiver.clone(), craft_gui::window::remember(&self.editor_state, &self.params.window, factory::PLUGIN))
    }

    fn activate(&mut self, layout: &AudioIOLayout, buffer_config: &BufferConfig, context: &mut impl ActivateContext<Self>) -> bool {
        self.sample_rate = buffer_config.sample_rate;
        let channels = layout.main_input_channels.map_or(2, |c| c.get()) as usize;
        self.shared.mono.store(channels < 2, Ordering::Relaxed);
        self.tuner = Tuner::new(self.sample_rate, channels.clamp(1, 2));
        self.tuner.set(&tuner_settings(&self.params));
        self.tuner.reset();
        let latency = self.tuner.latency();
        self.set_latency(latency);
        context.set_latency_samples(latency as u32);
        true
    }

    fn reset(&mut self) {
        self.tuner.reset();
        self.held = [0; 2];
        self.bypass_mix = if self.params.bypass.value() { 1.0 } else { 0.0 };
    }

    fn process(&mut self, buffer: &mut Buffer, _aux: &mut AuxiliaryBuffers, context: &mut impl ProcessContext<Self>) -> ProcessStatus {
        let num_samples = buffer.samples();
        let channels = buffer.channels().min(self.tuner.channels());
        if num_samples == 0 || channels == 0 {
            return ProcessStatus::Normal;
        }
        let p = self.params.clone();
        self.detection();

        let bypass_target = if p.bypass.value() { 1.0 } else { 0.0 };
        let bypass_step = 1.0 / (0.01 * self.sample_rate);
        let io = buffer.as_slice();
        let mut next_event = context.next_event();
        let mut start = 0;
        while start < num_samples {
            let n = CHUNK.min(num_samples - start);
            // MIDI notes up to the end of this chunk
            while let Some(event) = next_event {
                if event.timing() as usize >= start + n {
                    break;
                }
                self.midi_event(&event);
                next_event = context.next_event();
            }
            let latency = self.tuner.set(&tuner_settings(&p));
            self.tuner.set_targets(&targets(&p, &self.held));
            if latency != self.latency {
                self.set_latency(latency);
                context.set_latency_samples(latency as u32);
            }
            for i in start..start + n {
                let mut x = [0.0f32; 2];
                for (c, v) in x.iter_mut().enumerate().take(channels) {
                    *v = io[c][i];
                }
                if self.test_signal {
                    let s = test_sample(&mut self.test_n, &mut self.test_phase, self.sample_rate);
                    x = [s, s];
                }
                let input = x;
                self.tuner.process(&mut x[..channels]);
                self.bypass_mix += (bypass_target - self.bypass_mix).clamp(-bypass_step, bypass_step);
                let dry_gain = self.tuner.dry_gain();
                for c in 0..channels {
                    // The input delayed like the tuned voice (bypass stays in time)
                    let dry = if self.latency == 0 { input[c] } else { self.tuner.delayed(c) } * dry_gain;
                    io[c][i] = x[c] * (1.0 - self.bypass_mix) + dry * self.bypass_mix;
                }
            }
            start += n;
        }
        // Notes that arrive at the very end of the buffer
        while let Some(event) = next_event {
            self.midi_event(&event);
            next_event = context.next_event();
        }

        if self.editor_state.is_open() {
            let s = &self.shared;
            let r = Ordering::Relaxed;
            let m = self.tuner.meters();
            s.detected.store(m.detected.unwrap_or(f32::NAN), r);
            s.output.store(m.output.unwrap_or(f32::NAN), r);
            s.target.store(m.target.map_or(f32::NAN, |t| t as f32), r);
            s.change_cents.store(m.change_cents, r);
            s.vibrato_depth.store(m.vibrato_depth, r);
            let (trace, pos) = self.tuner.trace();
            let mut k = self.trace_copied;
            let mut guard = 0;
            while k != pos && guard < TRACE_LEN {
                k = (k + 1) % TRACE_LEN;
                s.trace[k].store(trace[k], r);
                guard += 1;
            }
            self.trace_copied = pos;
            s.trace_pos.store(pos, r);
            s.held[0].store(self.held[0], r);
            s.held[1].store(self.held[1], r);
            self.repaint_counter += num_samples;
            if self.repaint_counter as f32 > self.sample_rate / 60.0 {
                self.repaint_counter = 0;
                s.repaint.request_repaint();
            }
        }
        ProcessStatus::Normal
    }
}

impl ClapPlugin for VocalPitchRT {
    const CLAP_ID: &'static str = "com.aldebaranaudio.vocalpitch-rt";
    const CLAP_DESCRIPTION: Option<&'static str> = Some("Real-time pitch correction for voices and solo instruments");
    const CLAP_MANUAL_URL: Option<&'static str> = None;
    const CLAP_SUPPORT_URL: Option<&'static str> = None;
    const CLAP_FEATURES: &'static [ClapFeature] = &[ClapFeature::AudioEffect, ClapFeature::PitchShifter, ClapFeature::Mono, ClapFeature::Stereo];
}

impl Vst3Plugin for VocalPitchRT {
    const VST3_CLASS_ID: [u8; 16] = *b"AldebrnVocal9C81";
    const VST3_SUBCATEGORIES: &'static [Vst3SubCategory] = &[Vst3SubCategory::Fx, Vst3SubCategory::PitchShift];
}

nice_export_clap!(VocalPitchRT);
nice_export_vst3!(VocalPitchRT);
