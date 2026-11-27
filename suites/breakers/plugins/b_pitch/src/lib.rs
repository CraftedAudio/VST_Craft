//! B-Pitch by Breakers Audio: graphical pitch correction for vocals and monophonic sources.
//!
//! B-Pitch follows the host's timeline. Playing a stretch it hasn't heard yet **scans** it: the
//! pitch is tracked and stored (the audio passes through uncorrected meanwhile), then cut into
//! notes with a default correction. From then on that stretch plays back corrected by the
//! notes, which can be edited in the piano-roll editor.
//!
//! The engine is the shared tuner (`craft_tune::tuner`) at High Quality alignment, driven by the
//! rendered correction (`craft_tune::segment`) through its external-correction input. With
//! Receive MIDI on, a MIDI note held during playback sets the target live instead.

mod doc;
mod editor;
mod engine;
mod factory;
mod params;

use craft_tune::grid::Grid;
use craft_tune::notes::a4_for_detune;
use craft_tune::transition::TransitionSettings;
use craft_tune::tuner::{External, LatencyMode, Tuner, TunerSettings, HOP_S};
use engine::{Capture, Published, Shared, Worker, REQ_CANCEL, REQ_NONE, REQ_START};
use breakers_pitch::bus::Listener;
use nice_plug::midi::Key;
use nice_plug::prelude::*;
use nice_plug_egui::EguiEditorState;
use params::BPitchParams;
use std::sync::atomic::Ordering;
use std::sync::Arc;

/// Settings are refreshed this often (samples).
const CHUNK: usize = 64;

/// The series this plugin belongs to (also sorts the bundles).
pub const SERIES: breakers_kit::Series = breakers_kit::series::CORE;

fn detune_cents(hz: f32) -> f32 {
    1200.0 * (hz.max(1.0) / 440.0).log2()
}

pub struct BPitch {
    params: Arc<BPitchParams>,
    shared: Arc<Shared>,
    editor_state: Arc<EguiEditorState>,
    tuner: Tuner,
    sample_rate: f32,
    latency: usize,
    channels: usize,
    grid: Grid,
    grid_seen: u64,
    held: Option<u8>,
    bypass_mix: f32,
    repaint_counter: usize,
    captures: Option<rtrb::Producer<Capture>>,
    published: Option<rtrb::Consumer<Arc<Published>>>,
    returned: Option<rtrb::Producer<Arc<Published>>>,
    current: Option<Arc<Published>>,
    stash: Option<Arc<Published>>,
    worker: Option<Worker>,
    listener: Option<Listener>,
    was_scanning: bool,
    last_hop: u64,
    peak: (f32, f32, i64),
    tone_phase: f32,
    /// Debug builds only: replace the input with a sung phrase when `FP_TEST_SIGNAL` is set.
    test_signal: bool,
    test_n: u64,
    test_phase: f32,
}

impl Default for BPitch {
    fn default() -> Self {
        let params = Arc::new(BPitchParams::default());
        craft_gui::presets::load_default_at_startup(params.as_ref(), factory::PLUGIN, factory::NOT_IN_PRESETS);
        let shared = Arc::new(Shared::new());
        if cfg!(debug_assertions) {
            debug_startup(&params);
        }
        let (cap_prod, cap_cons) = rtrb::RingBuffer::new(1 << 14);
        let (pub_prod, pub_cons) = rtrb::RingBuffer::new(8);
        let (ret_prod, ret_cons) = rtrb::RingBuffer::new(32);
        let p = params.clone();
        let worker = Worker::spawn(params.doc.clone(), params.scale.clone(), shared.clone(), Arc::new(move || p.reference.value()), cap_cons, pub_prod, ret_cons);
        Self {
            params,
            shared,
            editor_state: editor::default_state(),
            tuner: Tuner::new(48_000.0, 1),
            sample_rate: 48_000.0,
            latency: 0,
            channels: 2,
            grid: Grid::default(),
            grid_seen: 0,
            held: None,
            bypass_mix: 0.0,
            repaint_counter: 0,
            captures: Some(cap_prod),
            published: Some(pub_cons),
            returned: Some(ret_prod),
            current: None,
            stash: None,
            worker: Some(worker),
            listener: None,
            was_scanning: false,
            last_hop: 0,
            peak: (0.0, 0.0, i64::MIN),
            tone_phase: 0.0,
            test_signal: cfg!(debug_assertions) && std::env::var_os("FP_TEST_SIGNAL").is_some(),
            test_n: 0,
            test_phase: 0.0,
        }
    }
}

impl Drop for BPitch {
    fn drop(&mut self) {
        // Stop the worker before the rings go away
        self.worker.take();
        self.listener.take();
    }
}

/// Debug builds only: a scanned demo performance (`FP_DEMO`) and a scale (`FP_SCALE`, e.g.
/// "9:Natural Minor"), for screenshots.
fn debug_startup(params: &BPitchParams) {
    if let Ok(s) = std::env::var("FP_SCALE") {
        if let Some((root, name)) = s.split_once(':') {
            if let (Ok(r), Some(i)) = (root.trim().parse::<u8>(), craft_tune::grid::PRESETS.iter().position(|p| p.name == name.trim())) {
                params.scale.edit(|st| {
                    st.root = r % 12;
                    st.set_preset(i);
                });
            }
        }
    }
    if std::env::var_os("FP_DEMO").is_none() {
        return;
    }
    let sr = 48_000.0;
    let mut t = Tuner::new(sr, 1);
    t.set(&TunerSettings { latency: LatencyMode::High, ..TunerSettings::default() });
    t.reset();
    let latency = t.latency() as i64;
    let hop = (HOP_S * sr).round() as i64;
    let (mut n, mut ph) = (0u64, 0.0f32);
    let total = sr as i64 * 8;
    let hops = (total / hop) as usize;
    // Peaks of the phrase, and its pitch as the tuner tracks it (keyed like a scan)
    let mut peaks = vec![(0.0f32, 0.0f32); hops + 1];
    let mut pitch = vec![None; hops + 1];
    let mut last = 0;
    for i in 0..total {
        let x = test_sample(&mut n, &mut ph, sr);
        let pk = &mut peaks[(i / hop) as usize];
        *pk = (pk.0.min(x), pk.1.max(x));
        let mut b = [x];
        t.process(&mut b);
        if t.hops() != last {
            last = t.hops();
            let at = i - latency;
            if at >= 0 {
                pitch[(at / hop) as usize] = t.meters().detected;
            }
        }
    }
    let mut doc = params.doc.write().unwrap_or_else(|e| e.into_inner());
    doc.hop = hop as u32;
    doc.scan_ref_hz = 440.0;
    for h in 0..hops {
        doc.track.write(h as i64, pitch[h], peaks[h].0, peaks[h].1);
    }
    let grid = params.scale.get().grid();
    let end = doc.track.end();
    let start = doc.track.start;
    // Something to show in the editor: the phrase's vibrato found and kept
    let seg = doc.new_seg;
    doc.new_seg.vibrato = true;
    doc.segment_uncovered(&grid, start, end, HOP_S);
    doc.new_seg = seg;
    for nt in doc.notes.iter_mut().filter(|n| n.vibrato) {
        nt.params.natural_on = true;
    }
    doc.touch();
    if let Ok(mut prefs) = params.prefs.write() {
        prefs.follow = false;
    }
}

/// A phrase sung a little out of tune (the same test phrase as B-Pitch RT's).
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

impl BPitch {
    fn set_latency(&mut self, latency: usize) {
        self.latency = latency;
        self.shared.latency.store(latency, Ordering::Relaxed);
    }

    fn tuner_settings(&self) -> TunerSettings {
        let detune = detune_cents(self.params.reference.value());
        let a4 = a4_for_detune(detune);
        TunerSettings { range: self.grid.vocal_range(a4), latency: LatencyMode::High, formant_correction: self.params.formant.value(), detune_cents: detune, ..TunerSettings::default() }
    }

    fn midi_event<S>(&mut self, event: &NoteEvent<S>) {
        match *event {
            NoteEvent::NoteOn { key: Key::Number(n), velocity, .. } if velocity > 0.0 => self.held = Some(n),
            NoteEvent::NoteOn { key: Key::Number(n), .. } | NoteEvent::NoteOff { key: Key::Number(n), .. } => {
                if self.held == Some(n) {
                    self.held = None;
                }
            }
            NoteEvent::NoteOff { key: Key::Wildcard, .. } => self.held = None,
            _ => {}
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
            s.key_result.store(key as i32 * 2 + (scale == craft_tune::notes::Scale::Minor) as i32, r);
        }
        s.key_progress.store(self.tuner.key_progress().unwrap_or(-1.0), r);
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
}

impl Plugin for BPitch {
    const NAME: &'static str = "B-Pitch";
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

    const MIDI_INPUT: MidiConfig = MidiConfig::Basic;

    type Editor = nice_plug_egui::EguiEditor<editor::BPitchEditor>;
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
        self.channels = layout.main_input_channels.map_or(2, |c| c.get()).clamp(1, 2) as usize;
        self.shared.sample_rate.store(self.sample_rate, Ordering::Relaxed);
        self.shared.hop.store((HOP_S * self.sample_rate).round() as usize, Ordering::Relaxed);
        self.grid = self.params.scale.get().grid();
        self.grid_seen = 0;
        self.tuner = Tuner::new(self.sample_rate, self.channels);
        self.tuner.set(&self.tuner_settings());
        self.tuner.reset();
        let latency = self.tuner.latency();
        self.set_latency(latency);
        context.set_latency_samples(latency as u32);
        if self.listener.is_none() {
            let p = self.params.clone();
            self.listener = Some(Listener::spawn(self.shared.bus_id, self.params.scale.clone(), Arc::new(move || p.receive_key.value())));
        }
        true
    }

    fn reset(&mut self) {
        self.tuner.reset();
        self.held = None;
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
        self.receive();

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
        let hop = self.shared.hop.load(Ordering::Relaxed).max(1) as i64;
        let shift = p.shift.value() as f32;
        let bypass_target = if p.bypass.value() { 1.0 } else { 0.0 };
        let bypass_step = 1.0 / (0.01 * self.sample_rate);
        let tone = self.shared.tone_hz.load(Ordering::Relaxed);
        let receive_midi = p.receive_midi.value();
        let io = buffer.as_slice();
        let mut next_event = context.next_event();
        let mut start = 0;
        let mut scanning = false;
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
            if let Some(g) = p.scale.try_grid(&mut self.grid_seen) {
                self.grid = g;
            }
            let latency = self.tuner.set(&self.tuner_settings());
            if latency != self.latency {
                self.set_latency(latency);
                context.set_latency_samples(latency as u32);
            }
            // Receive MIDI: a held note sets the target live
            let midi_target = if receive_midi { self.held } else { None };
            match midi_target {
                Some(nt) => {
                    self.tuner.set_transition(Some((TransitionSettings { vibrato: true, ..TransitionSettings::default() }, self.grid)));
                    self.tuner.set_force_target(Some((nt as i32, self.grid.pitch(nt as i32))));
                }
                None => {
                    self.tuner.set_transition(None);
                    self.tuner.set_force_target(None);
                }
            }
            for i in start..start + n {
                let pos = block_pos.map(|b| b + i as i64);
                let mut x = [0.0f32; 2];
                for (c, v) in x.iter_mut().enumerate().take(channels) {
                    *v = io[c][i];
                }
                if self.test_signal {
                    let s = test_sample(&mut self.test_n, &mut self.test_phase, self.sample_rate);
                    x = [s, s];
                }
                let live = x;
                for v in &live[..channels] {
                    in_peak = in_peak.max(v.abs());
                }
                // The moment being output, and whether it has been scanned
                let out_t = pos.filter(|_| playing).map(|p| p - self.latency as i64);
                let scanned = match (out_t, self.current.as_deref()) {
                    (Some(t), Some(pb)) => pb.is_scanned(t.div_euclid(pb.hop as i64)),
                    _ => false,
                };
                let capture = playing && out_t.is_some() && !scanned;
                scanning |= capture;
                if midi_target.is_some() {
                    self.tuner.set_external(None);
                } else {
                    let ext = match (out_t, self.current.as_deref()) {
                        (Some(t), Some(pb)) if scanned => {
                            let (change, formant) = pb.render.at(t as f64 / pb.hop as f64);
                            External { change: change + shift, formant }
                        }
                        // Scanning, stopped, or nothing scanned: as sung
                        _ => External::default(),
                    };
                    self.tuner.set_external(Some(ext));
                }
                let input = x;
                self.tuner.process(&mut x[..channels]);

                if capture {
                    let hops = self.tuner.hops();
                    if hops != self.last_hop {
                        self.last_hop = hops;
                        let pitch = self.tuner.meters().detected.unwrap_or(f32::NAN);
                        if let Some(t) = out_t {
                            self.push_capture(Capture::Pitch { at: t, pitch });
                        }
                    }
                }
                // Waveform peaks of the input, keyed to its own timeline position
                if let (true, Some(pos)) = (playing, pos) {
                    let h = pos.div_euclid(hop);
                    let m = if channels == 2 { 0.5 * (live[0] + live[1]) } else { live[0] };
                    if h != self.peak.2 {
                        if self.peak.2 != i64::MIN && !self.current.as_deref().is_some_and(|pb| pb.is_scanned(self.peak.2)) {
                            let (lo, hi, ph) = self.peak;
                            self.push_capture(Capture::Peak { at: ph * hop, lo, hi });
                        }
                        self.peak = (m, m, h);
                    } else {
                        self.peak.0 = self.peak.0.min(m);
                        self.peak.1 = self.peak.1.max(m);
                    }
                }

                self.bypass_mix += (bypass_target - self.bypass_mix).clamp(-bypass_step, bypass_step);
                let dry_gain = self.tuner.dry_gain();
                let tone_s = if tone.is_finite() {
                    self.tone_phase = (self.tone_phase + tone / self.sample_rate) % 1.0;
                    0.12 * (std::f32::consts::TAU * self.tone_phase).sin()
                } else {
                    0.0
                };
                for c in 0..channels {
                    let dry = if self.latency == 0 { input[c] } else { self.tuner.delayed(c) } * dry_gain;
                    let y = x[c] * (1.0 - self.bypass_mix) + dry * self.bypass_mix + tone_s;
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
        if self.was_scanning && !scanning {
            self.push_capture(Capture::Stop);
        }
        self.was_scanning = scanning;
        self.shared.scanning.store(scanning, Ordering::Relaxed);

        if self.editor_state.is_open() {
            let s = &self.shared;
            let r = Ordering::Relaxed;
            let to_db = |v: f32| if v > 1e-7 { 20.0 * v.log10() } else { -150.0 };
            s.in_peak.store(s.in_peak.load(r).max(to_db(in_peak)), r);
            s.out_peak.store(s.out_peak.load(r).max(to_db(out_peak)), r);
            if let Some(l) = &self.listener {
                s.received.store(l.received.load(r), r);
            }
            self.repaint_counter += num_samples;
            if self.repaint_counter as f32 > self.sample_rate / 30.0 {
                self.repaint_counter = 0;
                s.repaint.request_repaint();
            }
        }
        ProcessStatus::Normal
    }
}

impl ClapPlugin for BPitch {
    const CLAP_ID: &'static str = "com.breakersaudio.b-pitch";
    const CLAP_DESCRIPTION: Option<&'static str> = Some("Graphical pitch correction for vocals and monophonic sources");
    const CLAP_MANUAL_URL: Option<&'static str> = None;
    const CLAP_SUPPORT_URL: Option<&'static str> = None;
    const CLAP_FEATURES: &'static [ClapFeature] = &[ClapFeature::AudioEffect, ClapFeature::PitchShifter, ClapFeature::Mono, ClapFeature::Stereo];
}

impl Vst3Plugin for BPitch {
    const VST3_CLASS_ID: [u8; 16] = *b"BreakersBPitch01";
    const VST3_SUBCATEGORIES: &'static [Vst3SubCategory] = &[Vst3SubCategory::Fx, Vst3SubCategory::PitchShift];
}

nice_export_clap!(BPitch);
nice_export_vst3!(BPitch);

#[cfg(test)]
mod tests {
    use super::*;
    use craft_tune::notes::midi_to_hz;

    #[test]
    fn the_reference_maps_to_detune() {
        assert!(detune_cents(440.0).abs() < 1e-4);
        assert!((detune_cents(880.0) - 1200.0).abs() < 1e-3);
        assert!((midi_to_hz(69.0, a4_for_detune(detune_cents(442.0))) - 442.0).abs() < 0.01);
    }
}
