//! VocalPitch Pro by Aldebaran Audio: precise pitch and time correction for voices and solo
//! instruments.
//!
//! **Auto mode** tunes in real time to the key and scale (the shared tuner from
//! `aldebaran_dsp`), with a Harmony Player of four voices. **Graph mode** tracks a performance
//! from the host's playback and tunes it to correction objects drawn over its pitch, with
//! non-destructive time correction. The two are separate audio paths: only the mode in use is
//! heard.

mod captures;
mod editor;
mod engine;
mod factory;
mod graph_doc;
mod params;

use aldebaran_dsp::correct::{Chooser, CorrectSettings};
use aldebaran_dsp::harmony::{HarmonySettings, VoiceSettings};
use aldebaran_dsp::notes::{Scale, Targets};
use aldebaran_dsp::tuner::{External, LatencyMode, Tuner, TunerSettings, TRACE_LEN};
use aldebaran_dsp::vibrato::{GenSettings, Shape, Threshold};
use aldebaran_dsp::warp::Stretcher;
use engine::{Capture, Published, Shared, Worker, AUDIO_FRAMES, RANGE_NOTHING, REQ_CANCEL, REQ_NONE, REQ_START, TRACK_OFF, TRACK_PITCH_TIME};
use nice_plug::midi::Key;
use nice_plug::prelude::*;
use nice_plug_egui::EguiEditorState;
use params::{ModeParam, ScaleParam, VocalPitchProParams};
use std::sync::atomic::Ordering;
use std::sync::Arc;

/// Settings are refreshed this often (samples).
const CHUNK: usize = 64;

pub(crate) fn tuner_settings(p: &VocalPitchProParams) -> TunerSettings {
    let graph = p.mode.value() == ModeParam::Graph;
    let scale = p.scale.value();
    let key = p.key.value().to_index() as u8;
    let latency = if graph || !p.low_latency.value() { LatencyMode::High } else { LatencyMode::Low };
    let mut voices = [VoiceSettings::default(); 4];
    for (v, vp) in voices.iter_mut().zip(&p.voices) {
        *v = VoiceSettings {
            solo: vp.solo.value(),
            interval: vp.interval.value(),
            formant_pct: vp.formant.value(),
            pan: vp.pan.value() / 100.0,
            width: vp.width.value() / 100.0,
            level_db: vp.level.value(),
            trigger: vp.trigger.value(),
            latch: vp.latch.value(),
        };
        if p.hp_interval_mode.value() == params::IntervalModeParam::Scale {
            v.interval = v.interval.clamp(-7, 7);
        }
    }
    TunerSettings {
        range: p.input_type.value().range(),
        latency,
        correct: CorrectSettings {
            algorithm: p.algorithm.value().algorithm(),
            chooser: if p.ignore_vibrato.value() { Chooser::Center } else { Chooser::Auto },
            retune_s: p.retune.value() * 0.001,
            humanize: p.humanize.value() / 100.0,
            expression: p.expression.value() / 100.0,
            preserve_vibrato: false,
            vibrato_amount: p.natural_vibrato.value() / 100.0,
        },
        threshold: Threshold::Wide,
        transpose: p.transpose.value() as f32,
        formant: p.throat_semis(),
        detune_cents: p.detune.value(),
        tracking: p.tracking.value() / 100.0,
        vibrato_gen: GenSettings {
            on: p.vib_shape.value().shape().is_some(),
            rate_hz: p.vib_rate.value(),
            shape: p.vib_shape.value().shape().unwrap_or(Shape::Sine),
            delay_s: p.vib_delay.value() * 0.001,
            attack_s: p.vib_onset.value() * 0.001,
            variation_s: 0.0,
            pitch_cents: p.vib_pitch.value(),
            amp_db: p.vib_amp.value(),
            timbre_db: 0.0,
            formant_semis: p.vib_formant.value(),
            note_variation: p.vib_variation.value() / 100.0,
        },
        formant_correction: p.formant_on.value(),
        conform: p.conform.value() && matches!(scale, ScaleParam::Major | ScaleParam::Minor),
        scale_mask: scale.scale().mask(key),
        harmony: HarmonySettings {
            on: p.harmony.value() && scale.harmony_ok() && !graph,
            interval_mode: p.hp_interval_mode.value().mode(),
            pan_mode: p.hp_pan_mode.value().mode(),
            naturalize: p.hp_naturalize.value() / 100.0,
            transition_s: p.hp_transition.value() * 0.001,
            pitch_var_cents: p.hp_pitch_var.value(),
            timing_var_s: p.hp_timing_var.value() * 0.001,
            mute_input: p.hp_mute_input.value(),
            solo_input: p.hp_solo_input.value(),
            voices,
            envelope_on: p.hp_env_on.value(),
            attack_s: p.hp_attack.value() * 0.001,
            release_s: p.hp_release.value() * 0.001,
            eq_on: p.hp_eq_on.value(),
            eq_shape: p.hp_eq_shape.value().shape(),
            eq_freq: p.hp_eq_freq.value(),
            eq_slope_db: p.hp_eq_slope.value().db(),
            eq_q: p.hp_eq_q.value(),
            eq_gain_db: p.hp_eq_level.value(),
            gate_on: p.hp_gate_on.value(),
            gate_external: p.hp_gate_ext.value(),
            gate_threshold_db: p.hp_gate_threshold.value(),
            width: p.hp_width.value() / 100.0,
            scale_mask: if scale == ScaleParam::Chromatic { 0xfff } else { scale.scale().mask(key) },
        },
    }
}

/// The notes Auto mode tunes to.
pub(crate) fn targets(p: &VocalPitchProParams, held: &[u64; 2], learned: &[u64; 2]) -> Targets {
    if p.midi_notes.value() {
        Targets::from_held(held, p.midi_octaves.value())
    } else if p.midi_learn.value() {
        Targets::from_held(learned, p.midi_octaves.value())
    } else {
        let key = p.key.value().to_index() as u8;
        Targets::from_scale_edits(key, p.scale.value().scale(), |pc| p.degree(pc), |n| p.key_override(n))
    }
}

/// Work for the GUI thread.
pub enum Task {
    /// A key arrived from KeySense.
    ReceiveKey,
}

pub struct VocalPitchPro {
    receiver: Arc<aldebaran_kit::keybus::KeyReceiver>,
    params: Arc<VocalPitchProParams>,
    shared: Arc<Shared>,
    editor_state: Arc<EguiEditorState>,
    tuner: Tuner,
    stretcher: Stretcher,
    sample_rate: f32,
    latency: usize,
    channels: usize,
    held: [u64; 2],
    learned: [u64; 2],
    learning: bool,
    bypass_mix: f32,
    mix: f32,
    repaint_counter: usize,
    trace_copied: usize,
    // Graph mode
    captures: Option<rtrb::Producer<Capture>>,
    published: Option<rtrb::Consumer<Arc<Published>>>,
    returned: Option<rtrb::Producer<Arc<Published>>>,
    current: Option<Arc<Published>>,
    stash: Option<Arc<Published>>,
    worker: Option<Worker>,
    was_tracking: bool,
    last_hop: u64,
    peak: (f32, f32, i64),
    audio: ([[f32; 2]; AUDIO_FRAMES], usize, i64),
    tone_phase: f32,
    test_signal: bool,
    test_n: u64,
    test_phase: f32,
}

impl Default for VocalPitchPro {
    fn default() -> Self {
        let params = Arc::new(VocalPitchProParams::default());
        craft_gui::presets::load_default_at_startup(params.as_ref(), factory::PLUGIN, factory::NOT_IN_PRESETS);
        if cfg!(debug_assertions) {
            debug_startup(&params);
            if std::env::var_os("FP_DEMO").is_some() {
                demo_session(&params);
            }
        }
        let shared = Arc::new(Shared::new());
        // Debug builds only: start with Track Pitch & Time armed
        if cfg!(debug_assertions) && std::env::var_os("FP_TRACK").is_some() {
            shared.tracking.store(TRACK_PITCH_TIME, Ordering::Relaxed);
        }
        let (cap_prod, cap_cons) = rtrb::RingBuffer::new(1 << 14);
        let (pub_prod, pub_cons) = rtrb::RingBuffer::new(8);
        let (ret_prod, ret_cons) = rtrb::RingBuffer::new(32);
        let worker = Worker::spawn(params.graph.clone(), shared.clone(), cap_cons, pub_prod, ret_cons);
        Self {
            receiver: aldebaran_kit::keybus::KeyReceiver::new(params.receive_key.clone()),
            params,
            shared,
            editor_state: editor::default_state(),
            tuner: Tuner::new(48_000.0, 1),
            stretcher: Stretcher::new(48_000.0),
            sample_rate: 48_000.0,
            latency: 0,
            channels: 2,
            held: [0; 2],
            learned: [0; 2],
            learning: false,
            bypass_mix: 0.0,
            mix: 1.0,
            repaint_counter: 0,
            trace_copied: 0,
            captures: Some(cap_prod),
            published: Some(pub_cons),
            returned: Some(ret_prod),
            current: None,
            stash: None,
            worker: Some(worker),
            was_tracking: false,
            last_hop: 0,
            peak: (0.0, 0.0, i64::MIN),
            audio: ([[0.0; 2]; AUDIO_FRAMES], 0, 0),
            tone_phase: 0.0,
            test_signal: cfg!(debug_assertions) && std::env::var_os("FP_TEST_SIGNAL").is_some(),
            test_n: 0,
            test_phase: 0.0,
        }
    }
}

impl Drop for VocalPitchPro {
    fn drop(&mut self) {
        // Stop the worker before the rings go away
        self.worker.take();
    }
}

/// Debug builds only: a factory preset (`FP_PRESET`) and parameters by ID (`FP_PARAMS`, e.g.
/// "key=A;scale=Minor") at startup, for screenshots.
fn debug_startup(params: &VocalPitchProParams) {
    let map: std::collections::HashMap<String, ParamPtr> = params.param_map().into_iter().map(|(id, p, _)| (id, p)).collect();
    let set = |id: &str, norm: Option<f32>| {
        if let (Some(p), Some(n)) = (map.get(id), norm) {
            // SAFETY: nothing else uses the parameters while the plugin is being constructed
            unsafe { p._internal_set_normalized_value(n) };
        }
    };
    if let Some(name) = std::env::var_os("FP_PRESET") {
        if let Some(f) = factory::FACTORY.iter().find(|f| std::ffi::OsStr::new(f.name) == name) {
            for (id, v) in f.values {
                let Some(p) = map.get(*id) else { continue };
                // SAFETY: as above
                let norm = unsafe {
                    match v {
                        craft_gui::presets::Val::F(x) => Some(p.preview_normalized(*x)),
                        craft_gui::presets::Val::B(b) => Some(*b as u8 as f32),
                        craft_gui::presets::Val::E(e) => p.string_to_normalized_value(e),
                    }
                };
                set(id, norm);
            }
        }
    }
    if let Ok(list) = std::env::var("FP_PARAMS") {
        for (id, value) in list.split(';').filter_map(|kv| kv.split_once('=')) {
            // SAFETY: as above
            let norm = map.get(id.trim()).and_then(|p| unsafe { p.string_to_normalized_value(value.trim()) });
            set(id.trim(), norm);
        }
    }
}

/// Debug builds only: fills Graph mode with the test phrase tracked over eight seconds and notes
/// made from it, for screenshots.
fn demo_session(params: &VocalPitchProParams) {
    let sr = 48_000.0;
    let mut t = Tuner::new(sr, 1);
    t.set(&TunerSettings { latency: LatencyMode::High, ..TunerSettings::default() });
    t.reset();
    let latency = t.latency() as i64;
    let hop = (aldebaran_dsp::tuner::HOP_S * sr).round() as i64;
    let (mut n, mut ph) = (0u64, 0.0f32);
    let mut doc = params.graph.write().unwrap_or_else(|e| e.into_inner());
    doc.hop = hop as u32;
    let (mut lo, mut hi) = (0.0f32, 0.0f32);
    let mut last = 0;
    for i in 0..(sr as i64 * 8) {
        let x = test_sample(&mut n, &mut ph, sr);
        lo = lo.min(x);
        hi = hi.max(x);
        if (i + 1) % hop == 0 {
            let h = i / hop;
            let p = doc.track.pitch_at(h);
            doc.track.write(h, p, lo, hi);
            lo = 0.0;
            hi = 0.0;
        }
        let mut b = [x];
        t.process(&mut b);
        if t.hops() != last {
            last = t.hops();
            let at = i - latency;
            if at >= 0 {
                let h = at / hop;
                let (l, u) = if (h - doc.track.start) >= 0 && ((h - doc.track.start) as usize) < doc.track.lo.len() { (doc.track.lo[(h - doc.track.start) as usize], doc.track.hi[(h - doc.track.start) as usize]) } else { (0.0, 0.0) };
                doc.track.write(h, t.meters().detected, l, u);
            }
        }
    }
    let targets = Targets::from_scale(9, Scale::Minor, |_| aldebaran_dsp::notes::Override::Scale);
    let mut id = 0;
    let (a, b) = (doc.track.start, doc.track.end());
    doc.objects = aldebaran_dsp::graph::notes_from_audio(&doc.track, a, b, 0.5, &targets, &aldebaran_dsp::graph::Defaults::default(), aldebaran_dsp::tuner::HOP_S, &mut id);
    doc.next_id = id;
    doc.touch();
    // The standalone's transport runs on; keep the view on the phrase
    if let Ok(mut prefs) = params.prefs.write() {
        prefs.auto_scroll = false;
    }
}

/// A phrase sung a little out of tune (see VocalPitch RT's test signal).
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

impl VocalPitchPro {
    fn set_latency(&mut self, latency: usize) {
        self.latency = latency;
        self.shared.latency.store(latency, Ordering::Relaxed);
        self.shared.latency_ms.store(latency as f32 / self.sample_rate * 1000.0, Ordering::Relaxed);
    }

    fn midi_event<S>(&mut self, event: &NoteEvent<S>, at: Option<i64>, tracking: bool) {
        let (note, on) = match *event {
            NoteEvent::NoteOn { key: Key::Number(n), velocity, .. } => (n, velocity > 0.0),
            NoteEvent::NoteOff { key: Key::Number(n), .. } => (n, false),
            NoteEvent::NoteOff { key: Key::Wildcard, .. } => {
                self.held = [0; 2];
                return;
            }
            _ => return,
        };
        let n = note as usize & 127;
        let bit = 1u64 << (n % 64);
        if on {
            self.held[n / 64] |= bit;
            if self.learning {
                self.learned[n / 64] |= bit;
                if let Ok(mut l) = self.params.learned.try_write() {
                    *l = self.learned;
                }
            }
        } else {
            self.held[n / 64] &= !bit;
        }
        if let (true, Some(at), Some(c)) = (tracking, at, self.captures.as_mut()) {
            let _ = c.push(Capture::Midi { at, note, on });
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
        match s.range_request.swap(REQ_NONE, r) {
            REQ_START => self.tuner.start_range_detection(),
            REQ_CANCEL => self.tuner.cancel_range_detection(),
            _ => {}
        }
        if let Some((key, scale)) = self.tuner.take_key_result() {
            s.key_result.store(key as i32 * 2 + (scale == Scale::Minor) as i32, r);
        }
        if let Some(range) = self.tuner.take_range_result() {
            s.range_result.store(range.map_or(RANGE_NOTHING, |v| v.index() as i32), r);
        }
        s.key_progress.store(self.tuner.key_progress().unwrap_or(-1.0), r);
        s.range_progress.store(self.tuner.range_progress().unwrap_or(-1.0), r);
    }

    /// Takes the newest table from the worker, sending the old one back to be freed.
    fn receive(&mut self) {
        if let (Some(old), Some(ret)) = (self.stash.take(), self.returned.as_mut()) {
            if let Err(rtrb::PushError::Full(old)) = ret.push(old) {
                self.stash = Some(old);
                return;
            }
        }
        while let Some(p) = self.published.as_mut().and_then(|c| c.pop().ok()) {
            if let Some(old) = self.current.replace(p) {
                if let Some(ret) = self.returned.as_mut() {
                    if let Err(rtrb::PushError::Full(old)) = ret.push(old) {
                        self.stash = Some(old);
                        return;
                    }
                }
            }
        }
    }

    fn push_capture(&mut self, c: Capture) {
        if let Some(p) = self.captures.as_mut() {
            let _ = p.push(c);
        }
    }

    fn flush_audio(&mut self) {
        let (frames, len, at) = self.audio;
        if len > 0 {
            let channels = self.channels;
            self.push_capture(Capture::Audio { at, len, channels, frames });
            self.audio.1 = 0;
        }
    }
}

impl Plugin for VocalPitchPro {
    const NAME: &'static str = "VocalPitch Pro";
    const VENDOR: &'static str = aldebaran_kit::SUITE.vendor;
    const URL: &'static str = aldebaran_kit::SUITE.url;
    const EMAIL: &'static str = aldebaran_kit::SUITE.email;
    const VERSION: &'static str = env!("CARGO_PKG_VERSION");

    const AUDIO_IO_LAYOUTS: &'static [AudioIOLayout] = &[
        AudioIOLayout {
            main_input_channels: NonZeroU32::new(2),
            main_output_channels: NonZeroU32::new(2),
            aux_input_ports: &[new_nonzero_u32(2)],
            names: PortNames { aux_inputs: &["Side Chain"], ..PortNames::const_default() },
            ..AudioIOLayout::const_default()
        },
        AudioIOLayout {
            main_input_channels: NonZeroU32::new(1),
            main_output_channels: NonZeroU32::new(2),
            aux_input_ports: &[new_nonzero_u32(1)],
            names: PortNames { aux_inputs: &["Side Chain"], ..PortNames::const_default() },
            ..AudioIOLayout::const_default()
        },
        AudioIOLayout {
            main_input_channels: NonZeroU32::new(1),
            main_output_channels: NonZeroU32::new(1),
            aux_input_ports: &[new_nonzero_u32(1)],
            names: PortNames { aux_inputs: &["Side Chain"], ..PortNames::const_default() },
            ..AudioIOLayout::const_default()
        },
    ];

    const MIDI_INPUT: MidiConfig = MidiConfig::Basic;

    type Editor = nice_plug_egui::EguiEditor<editor::VocalPitchProEditor>;
    type SysExMessage = ();
    type BackgroundTask = Task;

    fn params(&self) -> Arc<dyn Params> {
        self.params.clone()
    }

    fn task_executor(&mut self) -> TaskExecutor<Self> {
        let (params, receiver) = (self.params.clone(), self.receiver.clone());
        Box::new(move |task| match task {
            // A key from KeySense: set on the GUI thread
            Task::ReceiveKey => {
                if let Some((key, gui)) = receiver.take() {
                    aldebaran_kit::keybus::apply_key(gui.as_ref(), &params.key, &params.scale, &params.detune, &key);
                }
            }
        })
    }

    fn editor(&mut self, async_executor: AsyncExecutor<Self>) -> Option<Self::Editor> {
        // Called once, when the plugin is created: keys can arrive whether or not the editor opens
        self.receiver.start(move || async_executor.execute_gui(Task::ReceiveKey));
        editor::create(self.params.clone(), self.shared.clone(), self.receiver.clone(), craft_gui::window::remember(&self.editor_state, &self.params.window, factory::PLUGIN))
    }

    fn activate(&mut self, layout: &AudioIOLayout, buffer_config: &BufferConfig, context: &mut impl ActivateContext<Self>) -> bool {
        self.sample_rate = buffer_config.sample_rate;
        let inputs = layout.main_input_channels.map_or(2, |c| c.get()) as usize;
        let outputs = layout.main_output_channels.map_or(2, |c| c.get()) as usize;
        self.channels = outputs.clamp(1, 2);
        self.shared.mono.store(inputs < 2, Ordering::Relaxed);
        self.shared.stereo_out.store(outputs >= 2, Ordering::Relaxed);
        self.shared.sample_rate.store(self.sample_rate, Ordering::Relaxed);
        self.shared.hop.store((aldebaran_dsp::tuner::HOP_S * self.sample_rate).round() as usize, Ordering::Relaxed);
        self.tuner = Tuner::new(self.sample_rate, self.channels);
        self.stretcher = Stretcher::new(self.sample_rate);
        self.tuner.set(&tuner_settings(&self.params));
        self.tuner.reset();
        self.learned = *self.params.learned.read().unwrap_or_else(|e| e.into_inner());
        let latency = self.tuner.latency();
        self.set_latency(latency);
        context.set_latency_samples(latency as u32);
        true
    }

    fn reset(&mut self) {
        self.tuner.reset();
        self.stretcher.reset();
        self.held = [0; 2];
        self.bypass_mix = if self.params.bypass.value() { 1.0 } else { 0.0 };
        self.mix = self.params.mix.value() / 100.0;
    }

    fn process(&mut self, buffer: &mut Buffer, aux: &mut AuxiliaryBuffers, context: &mut impl ProcessContext<Self>) -> ProcessStatus {
        let num_samples = buffer.samples();
        let out_channels = buffer.channels().min(2);
        if num_samples == 0 || out_channels == 0 {
            return ProcessStatus::Normal;
        }
        let p = self.params.clone();
        let channels = self.channels.min(out_channels);
        let mono_in = self.shared.mono.load(Ordering::Relaxed);
        self.detection();
        self.receive();

        // Transport
        let transport = context.transport();
        let playing = transport.playing;
        let block_pos = transport.pos_samples();
        self.shared.playing.store(playing, Ordering::Relaxed);
        if let Some(pos) = block_pos {
            self.shared.playhead.store(pos, Ordering::Relaxed);
        }
        if let Some(t) = transport.tempo {
            self.shared.tempo.store(t as f32, Ordering::Relaxed);
        }
        if let Some(n) = transport.time_sig_numerator {
            self.shared.sig_num.store(n.clamp(1, 32) as u8, Ordering::Relaxed);
        }
        let graph = p.mode.value() == ModeParam::Graph;
        let want = self.shared.tracking.load(Ordering::Relaxed);
        let tracking = graph && want != TRACK_OFF && playing && block_pos.is_some();
        let with_audio = tracking && want == TRACK_PITCH_TIME;
        if self.was_tracking && !tracking {
            self.flush_audio();
            self.push_capture(Capture::Stop);
        }
        self.was_tracking = tracking;
        // Learn Scale starts from nothing
        let learn = p.midi_learn.value();
        if learn && !self.learning {
            self.learned = [0; 2];
            if let Ok(mut l) = p.learned.try_write() {
                *l = self.learned;
            }
        }
        self.learning = learn;

        let bypass_target = if p.bypass.value() { 1.0 } else { 0.0 };
        let bypass_step = 1.0 / (0.01 * self.sample_rate);
        let mix_target = p.mix.value() / 100.0;
        let side: Option<&[&mut [f32]]> = aux.inputs.first().map(|b| &*b.as_slice_immutable());
        let hop = self.shared.hop.load(Ordering::Relaxed).max(1) as i64;
        let io = buffer.as_slice();
        let mut next_event = context.next_event();
        let mut start = 0;
        while start < num_samples {
            let n = CHUNK.min(num_samples - start);
            while let Some(event) = next_event {
                if event.timing() as usize >= start + n {
                    break;
                }
                let at = block_pos.map(|b| b + event.timing() as i64);
                self.midi_event(&event, at, tracking);
                next_event = context.next_event();
            }
            let settings = tuner_settings(&p);
            let latency = self.tuner.set(&settings);
            self.tuner.set_targets(&targets(&p, &self.held, &self.learned));
            if latency != self.latency {
                self.set_latency(latency);
                context.set_latency_samples(latency as u32);
            }
            let tone = self.shared.tone_hz.load(Ordering::Relaxed);
            for i in start..start + n {
                let pos = block_pos.map(|b| b + i as i64);
                let mut x = [0.0f32; 2];
                for (c, v) in x.iter_mut().enumerate().take(channels) {
                    *v = io[if mono_in { 0 } else { c }][i];
                }
                if self.test_signal {
                    let s = test_sample(&mut self.test_n, &mut self.test_phase, self.sample_rate);
                    x = [s, s];
                }
                let live = x;

                // Graph mode: time-corrected audio in, the graph's correction applied
                if graph {
                    let mut ext = External::default();
                    if let (Some(pos), Some(pub_)) = (pos, self.current.as_deref()) {
                        let time = pub_.time_enabled && !pub_.warp.anchors.is_empty();
                        if time {
                            let (a, b) = (pub_.warp.anchors[0].0, pub_.warp.anchors[pub_.warp.anchors.len() - 1].0);
                            let segs = &pub_.segments;
                            // Where no captured audio is loaded (files missing), the input plays
                            // with its original timing instead of silence
                            let covered = || {
                                let s = pub_.warp.map(pos as f64) as i64;
                                segs.iter().any(|g| s >= g.start && s < g.end())
                            };
                            if (pos as f64) >= a && (pos as f64) <= b && covered() {
                                let src = |ch: usize, s: i64| segs.iter().rev().find(|g| s >= g.start && s < g.end()).map_or(0.0, |g| g.sample(ch, s));
                                let y = self.stretcher.render(pos, &pub_.warp, &src, channels);
                                x[..channels].copy_from_slice(&y[..channels]);
                            } else {
                                self.stretcher.reset();
                            }
                        }
                        let out_t = (pos - self.latency as i64) as f64;
                        let src_t = if time { pub_.warp.map(out_t) } else { out_t };
                        let (change, formant) = pub_.render.at(src_t / pub_.hop as f64);
                        ext = External { change, formant };
                    }
                    self.tuner.set_external(Some(ext));
                } else {
                    self.tuner.set_external(None);
                }
                let sc = side.map_or(0.0, |s| s.iter().map(|c| c[i]).fold(0.0f32, |a, v| a.max(v.abs())));
                self.tuner.set_sidechain(sc);
                let input = x;
                self.tuner.process(&mut x[..channels]);

                // Tracking: pitch per hop, peaks, audio, all keyed to the timeline
                if tracking {
                    if let Some(pos) = pos {
                        let hops = self.tuner.hops();
                        if hops != self.last_hop {
                            self.last_hop = hops;
                            let pitch = self.tuner.meters().detected.unwrap_or(f32::NAN);
                            self.push_capture(Capture::Pitch { at: pos - self.latency as i64, pitch });
                        }
                        let h = pos.div_euclid(hop);
                        let m = if channels == 2 { 0.5 * (live[0] + live[1]) } else { live[0] };
                        if h != self.peak.2 {
                            if self.peak.2 != i64::MIN {
                                let (lo, hi, ph) = self.peak;
                                self.push_capture(Capture::Peak { at: ph * hop, lo, hi });
                            }
                            self.peak = (m, m, h);
                        } else {
                            self.peak.0 = self.peak.0.min(m);
                            self.peak.1 = self.peak.1.max(m);
                        }
                        if with_audio {
                            if self.audio.1 > 0 && self.audio.2 + self.audio.1 as i64 != pos {
                                self.flush_audio();
                            }
                            if self.audio.1 == 0 {
                                self.audio.2 = pos;
                            }
                            self.audio.0[self.audio.1] = live;
                            self.audio.1 += 1;
                            if self.audio.1 == AUDIO_FRAMES {
                                self.flush_audio();
                            }
                        }
                    }
                }

                self.bypass_mix += (bypass_target - self.bypass_mix).clamp(-bypass_step, bypass_step);
                self.mix += (mix_target - self.mix) * 0.002;
                let dry_gain = self.tuner.dry_gain();
                let tone_s = if tone.is_finite() {
                    self.tone_phase = (self.tone_phase + tone / self.sample_rate) % 1.0;
                    0.12 * (std::f32::consts::TAU * self.tone_phase).sin()
                } else {
                    0.0
                };
                for (c, out) in io.iter_mut().enumerate().take(out_channels) {
                    let ch = c.min(channels - 1);
                    // The dry signal is the input delayed like the tuned one (time edits kept)
                    let dry = if self.latency == 0 { input[ch] } else { self.tuner.delayed(ch) } * dry_gain;
                    let wet = x[ch] * self.mix + dry * (1.0 - self.mix);
                    out[i] = wet * (1.0 - self.bypass_mix) + dry * self.bypass_mix + tone_s;
                }
            }
            start += n;
        }
        while let Some(event) = next_event {
            let at = block_pos.map(|b| b + event.timing() as i64);
            self.midi_event(&event, at, tracking);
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
            for (k, v) in self.tuner.take_harmony_peaks().into_iter().enumerate() {
                let prev = s.harmony_peak[k].load(r);
                s.harmony_peak[k].store(prev.max(v), r);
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

impl ClapPlugin for VocalPitchPro {
    const CLAP_ID: &'static str = "com.aldebaranaudio.vocalpitch-pro";
    const CLAP_DESCRIPTION: Option<&'static str> = Some("Pitch and time correction with graphical editing and a harmony player");
    const CLAP_MANUAL_URL: Option<&'static str> = None;
    const CLAP_SUPPORT_URL: Option<&'static str> = None;
    const CLAP_FEATURES: &'static [ClapFeature] = &[ClapFeature::AudioEffect, ClapFeature::PitchShifter, ClapFeature::Mono, ClapFeature::Stereo];
}

impl Vst3Plugin for VocalPitchPro {
    const VST3_CLASS_ID: [u8; 16] = *b"AldebrnVocal2464";
    const VST3_SUBCATEGORIES: &'static [Vst3SubCategory] = &[Vst3SubCategory::Fx, Vst3SubCategory::PitchShift];
}

nice_export_clap!(VocalPitchPro);
nice_export_vst3!(VocalPitchPro);
