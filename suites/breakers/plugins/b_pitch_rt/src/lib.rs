//! B-Pitch RT by Breakers Audio: real-time pitch correction for vocals and solo instruments.
//!
//! The engine is the shared tuner (`craft_tune::tuner`) with its Speed / Note Transition
//! corrector (`craft_tune::transition`) on the grid the keyboard edits (`craft_tune::grid`).
//! This crate maps the parameters onto it, routes MIDI and on-screen notes (a reference tone or
//! the target pitch), handles MIDI Learn, keeps a dry path aligned for bypass, and feeds the
//! display.

mod editor;
mod factory;
mod keyboard;
mod params;

use breakers_pitch::bus::{self, Listener};
use craft_tune::grid::Grid;
use craft_tune::notes::{a4_for_detune, midi_to_hz};
use craft_tune::transition::TransitionSettings;
use craft_tune::tuner::{Tuner, TunerSettings};
use nice_plug::midi::Key;
use nice_plug::prelude::*;
use nice_plug_egui::{EguiEditorState, RepaintNotifier};
use params::{BPitchRTParams, KeyMode, LEARNABLE};
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicU64, AtomicU8, Ordering};
use std::sync::Arc;

/// Settings are refreshed this often (samples).
const CHUNK: usize = 64;

/// The series this plugin belongs to (also sorts the bundles).
pub const SERIES: breakers_kit::Series = breakers_kit::series::CORE;

/// Detection requests from the editor.
pub const REQ_NONE: u8 = 0;
pub const REQ_START: u8 = 1;
pub const REQ_CANCEL: u8 = 2;

const N_LEARN: usize = LEARNABLE.len();

/// State shared between the audio thread and the editor.
pub struct Shared {
    /// Peak levels of the latest blocks (dBFS).
    pub in_peak: AtomicF32,
    pub out_peak: AtomicF32,
    /// The sung pitch, the target note and its tuned pitch (MIDI; NaN when there is none).
    pub detected: AtomicF32,
    pub target: AtomicF32,
    pub target_pitch: AtomicF32,
    /// The correction applied (cents; positive = raised).
    pub change_cents: AtomicF32,
    pub latency_ms: AtomicF32,
    pub mono: AtomicBool,
    /// Key detection: request, progress (negative when idle) and result (key * 2 + minor, or -1).
    pub key_request: AtomicU8,
    pub key_progress: AtomicF32,
    pub key_result: AtomicI32,
    /// A note held on the on-screen keyboard (-1: none).
    pub gui_note: AtomicI32,
    /// MIDI notes held (bit per note).
    pub held: [AtomicU64; 2],
    /// MIDI Learn: the learnable parameter waiting for a controller (-1: none).
    pub learning: AtomicI32,
    /// Values a controller has set that the host doesn't know yet (normalized; NaN: none).
    pub cc_value: [AtomicF32; N_LEARN],
    /// Scales received from other instances (a count).
    pub received: Arc<AtomicU64>,
    /// This instance on the scale bus.
    pub bus_id: u64,
    pub repaint: RepaintNotifier,
}

impl Shared {
    fn new() -> Self {
        Self {
            in_peak: AtomicF32::new(-150.0),
            out_peak: AtomicF32::new(-150.0),
            detected: AtomicF32::new(f32::NAN),
            target: AtomicF32::new(f32::NAN),
            target_pitch: AtomicF32::new(f32::NAN),
            change_cents: AtomicF32::new(0.0),
            latency_ms: AtomicF32::new(0.0),
            mono: AtomicBool::new(false),
            key_request: AtomicU8::new(REQ_NONE),
            key_progress: AtomicF32::new(-1.0),
            key_result: AtomicI32::new(-1),
            gui_note: AtomicI32::new(-1),
            held: [AtomicU64::new(0), AtomicU64::new(0)],
            learning: AtomicI32::new(-1),
            cc_value: std::array::from_fn(|_| AtomicF32::new(f32::NAN)),
            received: Arc::new(AtomicU64::new(0)),
            bus_id: bus::new_id(),
            repaint: RepaintNotifier::new(),
        }
    }
}

/// The notes held, most recent last (no allocation on the audio thread).
#[derive(Clone, Copy)]
struct NoteStack {
    notes: [u8; 16],
    len: usize,
}

impl NoteStack {
    fn new() -> Self {
        Self { notes: [0; 16], len: 0 }
    }

    fn on(&mut self, n: u8) {
        self.off(n);
        if self.len == self.notes.len() {
            self.notes.copy_within(1.., 0);
            self.len -= 1;
        }
        self.notes[self.len] = n;
        self.len += 1;
    }

    fn off(&mut self, n: u8) {
        if let Some(i) = self.notes[..self.len].iter().position(|&x| x == n) {
            self.notes.copy_within(i + 1..self.len, i);
            self.len -= 1;
        }
    }

    fn last(&self) -> Option<u8> {
        (self.len > 0).then(|| self.notes[self.len - 1])
    }

    fn bits(&self) -> [u64; 2] {
        let mut b = [0u64; 2];
        for &n in &self.notes[..self.len] {
            b[n as usize / 64] |= 1 << (n % 64);
        }
        b
    }
}

/// The reference tone: a soft organ-like note.
struct Tone {
    phase: f32,
    env: f32,
    hz: f32,
}

impl Tone {
    fn sample(&mut self, hz: Option<f32>, gain: f32, sr: f32) -> f32 {
        let target = if hz.is_some() { 1.0 } else { 0.0 };
        if let Some(h) = hz {
            self.hz = h;
        }
        self.env += (target - self.env) * (1.0 - (-1.0 / (0.01 * sr)).exp());
        if self.env < 1e-5 {
            self.phase = 0.0;
            return 0.0;
        }
        self.phase = (self.phase + self.hz / sr).fract();
        let t = std::f32::consts::TAU * self.phase;
        (t.sin() + 0.35 * (2.0 * t).sin() + 0.15 * (3.0 * t).sin()) * 0.2 * gain * self.env
    }
}

pub struct BPitchRT {
    params: Arc<BPitchRTParams>,
    shared: Arc<Shared>,
    editor_state: Arc<EguiEditorState>,
    tuner: Tuner,
    sample_rate: f32,
    latency: usize,
    grid: Grid,
    grid_seen: u64,
    notes: NoteStack,
    tone: Tone,
    bypass_mix: f32,
    repaint_counter: usize,
    /// The learnable parameters, and controller values the host doesn't know yet (with the
    /// parameter's value when they arrived, so host changes win).
    learn_ptrs: [ParamPtr; N_LEARN],
    cc_override: [f32; N_LEARN],
    cc_base: [f32; N_LEARN],
    listener: Option<Listener>,
    /// Debug builds only: replace the input with a sung phrase when `FP_TEST_SIGNAL` is set.
    test_signal: bool,
    test_n: u64,
    test_phase: f32,
}

impl Default for BPitchRT {
    fn default() -> Self {
        let params = Arc::new(BPitchRTParams::default());
        craft_gui::presets::load_default_at_startup(params.as_ref(), factory::PLUGIN, factory::NOT_IN_PRESETS);
        let map: std::collections::HashMap<String, ParamPtr> = params.param_map().into_iter().map(|(id, p, _)| (id, p)).collect();
        // Debug builds only: start with a factory preset (by name), for screenshots
        if let (true, Some(name)) = (cfg!(debug_assertions), std::env::var_os("FP_PRESET")) {
            if let Some(f) = factory::FACTORY.iter().find(|f| std::ffi::OsStr::new(f.name) == name) {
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
        // Debug builds only: a scale for screenshots, e.g. FP_SCALE="9:Natural Minor"
        if let (true, Ok(s)) = (cfg!(debug_assertions), std::env::var("FP_SCALE")) {
            if let Some((root, name)) = s.split_once(':') {
                if let (Ok(r), Some(i)) = (root.trim().parse::<u8>(), craft_tune::grid::PRESETS.iter().position(|p| p.name == name.trim())) {
                    params.scale.edit(|st| {
                        st.root = r % 12;
                        st.set_preset(i);
                        st.set_range(45, 76);
                    });
                }
            }
        }
        let learn_ptrs = std::array::from_fn(|i| map[LEARNABLE[i]]);
        Self {
            params,
            shared: Arc::new(Shared::new()),
            editor_state: editor::default_state(),
            tuner: Tuner::new(48_000.0, 1),
            sample_rate: 48_000.0,
            latency: 0,
            grid: Grid::default(),
            grid_seen: 0,
            notes: NoteStack::new(),
            tone: Tone { phase: 0.0, env: 0.0, hz: 440.0 },
            bypass_mix: 0.0,
            repaint_counter: 0,
            learn_ptrs,
            cc_override: [f32::NAN; N_LEARN],
            cc_base: [0.0; N_LEARN],
            listener: None,
            test_signal: cfg!(debug_assertions) && std::env::var_os("FP_TEST_SIGNAL").is_some(),
            test_n: 0,
            test_phase: 0.0,
        }
    }
}

/// A sung phrase at 100 BPM, a little out of tune: harmonics under two formants, vibrato on
/// the longer notes and a scoop into each one.
fn test_sample(n: &mut u64, phase: &mut f32, sample_rate: f32) -> f32 {
    use std::f32::consts::TAU;
    let t = *n as f32 / sample_rate;
    *n += 1;
    let beat_s = 0.6;
    let index = (t / beat_s) as usize % 8;
    let pos = t % beat_s;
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

impl BPitchRT {
    fn set_latency(&mut self, latency: usize) {
        self.latency = latency;
        self.shared.latency_ms.store(latency as f32 / self.sample_rate * 1000.0, Ordering::Relaxed);
    }

    /// A learnable parameter's value (plain), a controller's value winning until the host
    /// hears of it.
    fn val(&self, i: usize) -> f32 {
        let p = self.learn_ptrs[i];
        // SAFETY: the pointers point into `self.params`, which lives as long as the plugin
        unsafe {
            if self.cc_override[i].is_finite() {
                p.preview_plain(self.cc_override[i])
            } else {
                p.modulated_plain_value()
            }
        }
    }

    fn on(&self, i: usize) -> bool {
        self.val(i) > 0.5
    }

    fn controller(&mut self, cc: u8, value: f32) {
        let learning = self.shared.learning.load(Ordering::Relaxed);
        let map = &self.params.midi_map;
        if learning >= 0 && (learning as usize) < N_LEARN {
            map.assign(cc, learning as usize);
            self.shared.learning.store(-1, Ordering::Relaxed);
        }
        if let Some(i) = map.get(cc) {
            // SAFETY: see `val`
            self.cc_base[i] = unsafe { self.learn_ptrs[i].unmodulated_normalized_value() };
            self.cc_override[i] = value.clamp(0.0, 1.0);
        }
    }

    fn midi_event<S>(&mut self, event: &NoteEvent<S>) {
        match *event {
            NoteEvent::NoteOn { key: Key::Number(note), velocity, .. } if velocity > 0.0 => self.notes.on(note),
            NoteEvent::NoteOn { key: Key::Number(note), .. } | NoteEvent::NoteOff { key: Key::Number(note), .. } => self.notes.off(note),
            NoteEvent::NoteOff { key: Key::Wildcard, .. } => self.notes = NoteStack::new(),
            NoteEvent::MidiCC { cc, value, .. } => self.controller(cc, value),
            _ => {}
        }
    }

    /// Controller values the host has since overruled (automation, the editor) are dropped.
    fn settle_controllers(&mut self) {
        for i in 0..N_LEARN {
            if self.cc_override[i].is_finite() {
                // SAFETY: see `val`
                let now = unsafe { self.learn_ptrs[i].unmodulated_normalized_value() };
                if (now - self.cc_base[i]).abs() > 1e-5 {
                    self.cc_override[i] = f32::NAN;
                }
            }
            self.shared.cc_value[i].store(self.cc_override[i], Ordering::Relaxed);
        }
    }

    fn detection(&mut self) {
        let s = &self.shared;
        let r = Ordering::Relaxed;
        match s.key_request.swap(REQ_NONE, r) {
            REQ_START => self.tuner.start_key_detection(),
            REQ_CANCEL => self.tuner.cancel_key_detection(),
            _ => {}
        }
        if let Some((key, scale)) = self.tuner.take_key_result() {
            let minor = scale == craft_tune::notes::Scale::Minor;
            s.key_result.store(key as i32 * 2 + minor as i32, r);
        }
        s.key_progress.store(self.tuner.key_progress().unwrap_or(-1.0), r);
    }

    fn tuner_settings(&self) -> TunerSettings {
        let a4 = a4_for_detune(self.val(10));
        TunerSettings { range: self.grid.vocal_range(a4), latency: self.params.quality.value().mode(), formant_correction: self.on(9), detune_cents: self.val(10), ..TunerSettings::default() }
    }

    fn transition_settings(&self) -> TransitionSettings {
        TransitionSettings {
            on: self.on(7),
            speed_s: self.val(0) * 0.001,
            transition_s: self.val(1) * 0.001,
            tol_cents: self.val(3),
            tol_s: self.val(4) * 0.001,
            vibrato: self.on(5),
            vibrato_depth: self.val(6) / 100.0,
            vibrato_attack_s: 0.0,
            ratio: self.val(8) / 100.0,
        }
    }

    /// The note played on the keyboard or by MIDI, if any.
    fn played(&self) -> Option<u8> {
        let gui = self.shared.gui_note.load(Ordering::Relaxed);
        if gui >= 0 {
            Some(gui as u8)
        } else {
            self.notes.last()
        }
    }
}

impl Plugin for BPitchRT {
    const NAME: &'static str = "B-Pitch RT";
    const VENDOR: &'static str = breakers_kit::SUITE.vendor;
    const URL: &'static str = breakers_kit::SUITE.url;
    const EMAIL: &'static str = breakers_kit::SUITE.email;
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

    const MIDI_INPUT: MidiConfig = MidiConfig::MidiCCs;

    type Editor = nice_plug_egui::EguiEditor<editor::BPitchRTEditor>;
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
        let channels = layout.main_input_channels.map_or(2, |c| c.get()) as usize;
        self.shared.mono.store(channels < 2, Ordering::Relaxed);
        // (A loaded project bumps the scale's version itself; this just starts in step.)
        self.grid = self.params.scale.get().grid();
        self.grid_seen = 0;
        self.tuner = Tuner::new(self.sample_rate, channels.clamp(1, 2));
        self.tuner.set(&self.tuner_settings());
        self.tuner.set_transition(Some((self.transition_settings(), self.grid)));
        self.tuner.reset();
        let latency = self.tuner.latency();
        self.set_latency(latency);
        context.set_latency_samples(latency as u32);
        if self.listener.is_none() {
            let p = self.params.clone();
            let listener = Listener::spawn(self.shared.bus_id, self.params.scale.clone(), Arc::new(move || p.receive_key.value()));
            // The editor watches this instance's count
            let count = listener.received.load(Ordering::Relaxed);
            self.shared.received.store(count, Ordering::Relaxed);
            self.listener = Some(listener);
        }
        true
    }

    fn reset(&mut self) {
        self.tuner.reset();
        self.notes = NoteStack::new();
        self.bypass_mix = if self.params.bypass.value() { 1.0 } else { 0.0 };
    }

    fn process(&mut self, buffer: &mut Buffer, _aux: &mut AuxiliaryBuffers, context: &mut impl ProcessContext<Self>) -> ProcessStatus {
        let num_samples = buffer.samples();
        let channels = buffer.channels().min(self.tuner.channels());
        if num_samples == 0 || channels == 0 {
            return ProcessStatus::Normal;
        }
        self.detection();
        let p = self.params.clone();
        let bypass_target = if p.bypass.value() { 1.0 } else { 0.0 };
        let bypass_step = 1.0 / (0.01 * self.sample_rate);
        let io = buffer.as_slice();
        let mut next_event = context.next_event();
        let mut start = 0;
        let (mut in_peak, mut out_peak) = (0.0f32, 0.0f32);
        while start < num_samples {
            let n = CHUNK.min(num_samples - start);
            while let Some(event) = next_event {
                if event.timing() as usize >= start + n {
                    break;
                }
                self.midi_event(&event);
                next_event = context.next_event();
            }
            self.settle_controllers();
            if let Some(g) = p.scale.try_grid(&mut self.grid_seen) {
                self.grid = g;
            }
            let latency = self.tuner.set(&self.tuner_settings());
            if latency != self.latency {
                self.set_latency(latency);
                context.set_latency_samples(latency as u32);
            }
            let played = self.played();
            let mode = p.key_mode.value();
            let force = match (mode, played) {
                (KeyMode::Target, Some(n)) => Some((n as i32, self.grid.pitch(n as i32))),
                _ => None,
            };
            self.tuner.set_force_target(force);
            self.tuner.set_transition(Some((self.transition_settings(), self.grid)));
            let a4 = a4_for_detune(self.val(10));
            let tone_hz = match (mode, played) {
                (KeyMode::Tone, Some(n)) => Some(midi_to_hz(self.grid.pitch(n as i32), a4)),
                _ => None,
            };
            let tone_gain = util::db_to_gain(self.val(11));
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
                for v in &input[..channels] {
                    in_peak = in_peak.max(v.abs());
                }
                self.tuner.process(&mut x[..channels]);
                self.bypass_mix += (bypass_target - self.bypass_mix).clamp(-bypass_step, bypass_step);
                let dry_gain = self.tuner.dry_gain();
                let tone = self.tone.sample(tone_hz, tone_gain, self.sample_rate);
                for c in 0..channels {
                    let dry = if self.latency == 0 { input[c] } else { self.tuner.delayed(c) } * dry_gain;
                    let y = x[c] * (1.0 - self.bypass_mix) + dry * self.bypass_mix + tone;
                    io[c][i] = y;
                    out_peak = out_peak.max(y.abs());
                }
            }
            start += n;
        }
        while let Some(event) = next_event {
            self.midi_event(&event);
            next_event = context.next_event();
        }

        if self.editor_state.is_open() {
            let s = &self.shared;
            let r = Ordering::Relaxed;
            let m = self.tuner.meters();
            let to_db = |v: f32| if v > 1e-7 { 20.0 * v.log10() } else { -150.0 };
            s.in_peak.store(s.in_peak.load(r).max(to_db(in_peak)), r);
            s.out_peak.store(s.out_peak.load(r).max(to_db(out_peak)), r);
            s.detected.store(m.detected.unwrap_or(f32::NAN), r);
            s.target.store(m.target.map_or(f32::NAN, |t| t as f32), r);
            s.target_pitch.store(m.target.map_or(f32::NAN, |t| self.grid.pitch(t)), r);
            s.change_cents.store(m.change_cents, r);
            let held = self.notes.bits();
            s.held[0].store(held[0], r);
            s.held[1].store(held[1], r);
            if let Some(l) = &self.listener {
                s.received.store(l.received.load(r), r);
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

impl ClapPlugin for BPitchRT {
    const CLAP_ID: &'static str = "com.breakersaudio.b-pitch-rt";
    const CLAP_DESCRIPTION: Option<&'static str> = Some("Real-time pitch correction for vocals and solo instruments");
    const CLAP_MANUAL_URL: Option<&'static str> = None;
    const CLAP_SUPPORT_URL: Option<&'static str> = None;
    const CLAP_FEATURES: &'static [ClapFeature] = &[ClapFeature::AudioEffect, ClapFeature::PitchShifter, ClapFeature::Mono, ClapFeature::Stereo];
}

impl Vst3Plugin for BPitchRT {
    const VST3_CLASS_ID: [u8; 16] = *b"BreakersBPitB437";
    const VST3_SUBCATEGORIES: &'static [Vst3SubCategory] = &[Vst3SubCategory::Fx, Vst3SubCategory::PitchShift];
}

nice_export_clap!(BPitchRT);
nice_export_vst3!(BPitchRT);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_note_stack_keeps_the_latest_held_note() {
        let mut s = NoteStack::new();
        s.on(60);
        s.on(64);
        s.on(67);
        assert_eq!(s.last(), Some(67));
        s.off(67);
        assert_eq!(s.last(), Some(64));
        s.on(60);
        assert_eq!(s.last(), Some(60));
        s.off(60);
        s.off(64);
        assert_eq!(s.last(), None);
    }
}
