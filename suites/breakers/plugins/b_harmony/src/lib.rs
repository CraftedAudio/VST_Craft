//! B-Harmony by Breakers Audio: an eight-voice vocal harmonizer. Harmonies come from the graph
//! (fixed intervals or notes), from MIDI, or from notes generated from the singing, all
//! corrected to the key and scale.

mod editor;
pub mod engine;
mod factory;
pub mod modulation;
pub mod music;
mod notes;
mod params;

use atomic_float::AtomicF32;
use engine::{Engine, Globals, VoiceSettings, DEST_COUNT, MAX_VOICES};
use modulation::{LfoSettings, ModSettings, Slot};
use music::{sync_ms, NoteRule, Scale};
use nice_plug::midi::Key;
use nice_plug::prelude::*;
use nice_plug_egui::{EguiEditorState, RepaintNotifier};
use notes::AdsrShape;
use params::{level_gain, BHarmonyParams, LfoParams, Rule, VoiceParams, CENTS_OFF, CUSTOM_SCALE, DESTS, DRAW_POINTS, LFOS, STEPS};
use std::sync::atomic::{AtomicI32, AtomicU64, Ordering};
use std::sync::Arc;

/// The product line this plugin belongs to (its badge is printed on the faceplate).
pub const SERIES: breakers_kit::Series = breakers_kit::series::CORE;

const BLOCK: usize = 64;

/// State shared between the audio thread and the editor.
pub struct Shared {
    /// Detected pitch (MIDI), NaN when none.
    pub detected: AtomicF32,
    /// Incoming and triggered notes as 128-bit sets (low and high halves).
    pub input_notes: [AtomicU64; 2],
    pub triggered: [AtomicU64; 2],
    /// Note harmonies for the graph.
    pub note_voices: [NoteVoice; MAX_VOICES],
    /// A note held on the editor's keyboard (-1 = none).
    pub mouse_note: AtomicI32,
    pub output_peak: [AtomicF32; 2],
    pub host_bpm: AtomicF32,
    pub sample_rate: AtomicF32,
    /// Modulated controls, normalized (NaN when not modulated): harmonies 1-8, then Notes.
    pub modulation: [[AtomicF32; DEST_COUNT]; MAX_VOICES + 1],
    /// Modulator values (M1-M4, A1, A2, AM, PT) and the LFOs' cycle positions.
    pub mod_values: [AtomicF32; 8],
    pub lfo_pos: [AtomicF32; LFOS],
    pub repaint: RepaintNotifier,
}

/// A sounding note harmony, for the editor.
pub struct NoteVoice {
    /// MIDI note, -1 when silent.
    pub note: AtomicI32,
    /// Envelope level.
    pub level: AtomicF32,
    /// Modulated pan (-1..1) and level (dB).
    pub pan: AtomicF32,
    pub level_db: AtomicF32,
}

impl Shared {
    pub fn notes(bits: &[AtomicU64; 2]) -> u128 {
        bits[0].load(Ordering::Relaxed) as u128 | (bits[1].load(Ordering::Relaxed) as u128) << 64
    }
}

/// The current key and scale, if Key & Scale is on.
pub fn scale(p: &BHarmonyParams) -> Option<Scale> {
    if !p.key_on.value() {
        return None;
    }
    let key = p.key.value().clamp(0, 11) as usize;
    let s = p.scale.value();
    Some(if s >= CUSTOM_SCALE {
        let mut rules = [NoteRule::Legal; 12];
        for (r, param) in rules.iter_mut().zip(&p.rules) {
            *r = match param.rule.value() {
                Rule::Legal => NoteRule::Legal,
                Rule::Up => NoteRule::Up,
                Rule::Down => NoteRule::Down,
            };
        }
        Scale::custom(key, rules)
    } else {
        Scale::preset(key, s.max(0) as usize)
    })
}

fn voice_settings(v: &VoiceParams, bpm: f32) -> VoiceSettings {
    let delay_ms = if v.delay_sync.value() { sync_ms(v.delay_note.value(), bpm) } else { v.delay.value() };
    VoiceSettings {
        active: v.active.value(),
        on: v.on.value(),
        solo: v.solo.value(),
        pitch: v.pitch.value() as f32,
        fine: v.fine.value(),
        correct: v.correct.value(),
        flatten: v.flatten.value(),
        flat_note: v.flat_note.value(),
        formant: v.formant.smoothed.next_step(BLOCK as u32),
        delay_ms,
        feedback: v.feedback.value() / 100.0,
        filter: v.filter.value(),
        cutoff: v.cutoff.smoothed.next_step(BLOCK as u32),
        pan: v.pan.smoothed.next_step(BLOCK as u32) / 100.0,
        level_db: v.level.smoothed.next_step(BLOCK as u32),
        mods: std::array::from_fn(|d| {
            std::array::from_fn(|k| {
                let (src, amt) = v.mods[k].get(DESTS[d]);
                Slot { source: src.value(), depth: amt.value() / 100.0 }
            })
        }),
    }
}

fn globals(p: &BHarmonyParams, bpm: f32) -> Globals {
    let cents = p.tol_cents.value();
    Globals {
        scale: scale(p),
        chord_map: p.chord_map.value().max(0) as usize,
        generate: p.generate.value(),
        min_note: p.min_note.value(),
        tolerance_cents: (cents < CENTS_OFF - 0.5).then_some(cents),
        tolerance_s: 0.001 * if p.tol_sync.value() { sync_ms(p.tol_note.value(), bpm) } else { p.tol_time.value() },
        glide_s: 0.001 * if p.glide_sync.value() { sync_ms(p.glide_note.value(), bpm) } else { p.glide.value() },
        correct_formant: p.correct_formant.value() / 100.0,
        global_pitch: p.global_pitch.value(),
        global_formant: p.global_formant.value(),
        spread: p.spread.value() / 100.0,
        correction: p.correction.value(),
        source: level_gain(p.source.smoothed.next_step(BLOCK as u32)),
        harmony: level_gain(p.harmony.smoothed.next_step(BLOCK as u32)),
        output: level_gain(p.output.smoothed.next_step(BLOCK as u32)),
        adsr: AdsrShape {
            attack: p.a1_attack.value(),
            decay: p.a1_decay.value(),
            sustain: p.a1_sustain.value(),
            release: p.a1_release.value(),
            curves: [p.a1_attack_curve.value(), p.a1_decay_curve.value(), p.a1_release_curve.value()],
        },
    }
}

pub(crate) fn lfo_settings(l: &LfoParams, drawn: &[f32; DRAW_POINTS], bpm: f32) -> LfoSettings {
    let period_s = if l.sync.value() { 0.001 * sync_ms(l.note.value(), bpm) } else { 1.0 / l.rate.value().max(0.01) };
    LfoSettings {
        kind: l.kind.value(),
        shape: l.shape.value(),
        trigger: l.trigger.value(),
        mode: l.mode.value(),
        steps: l.steps.value().clamp(2, STEPS as i32) as usize,
        seq: std::array::from_fn(|i| l.seq[i].step.value() as f32),
        drawn: *drawn,
        period_s,
        period_beats: (period_s * bpm / 60.0) as f64,
        phase: l.phase.value() / 360.0,
        warp: l.warp.value(),
        smooth_s: 0.001 * l.smooth.value(),
        level: l.level.value(),
    }
}

fn mod_settings(p: &BHarmonyParams, drawn: &[[f32; DRAW_POINTS]; LFOS], bpm: f32) -> ModSettings {
    ModSettings {
        lfo: std::array::from_fn(|i| lfo_settings(p.lfo(i), &drawn[i], bpm)),
        a2: AdsrShape {
            attack: p.a2_attack.value(),
            decay: p.a2_decay.value(),
            sustain: p.a2_sustain.value(),
            release: p.a2_release.value(),
            curves: [p.a2_attack_curve.value(), p.a2_decay_curve.value(), p.a2_release_curve.value()],
        },
        am_attack_s: 0.001 * p.am_attack.value(),
        am_release_s: 0.001 * p.am_release.value(),
        am_level: p.am_level.value(),
        pt_smooth_s: 0.001 * p.pt_smooth.value(),
        pt_offset: p.pt_offset.value(),
        pt_level: p.pt_level.value(),
        sp_mode: p.sp_mode.value(),
        sp_trigger: p.sp_trigger.value(),
        sp_spread: p.sp_spread.value() / 100.0,
        sp_level: p.sp_level.value(),
    }
}

pub struct BHarmony {
    params: Arc<BHarmonyParams>,
    shared: Arc<Shared>,
    editor_state: Arc<EguiEditorState>,
    engine: Engine,
    min_note: i32,
    sample_rate: f32,
    bypass_mix: f32,
    bypass_delay: [Vec<f32>; 2],
    bypass_pos: usize,
    repaint_counter: usize,
    /// Debug builds only: replace the input with a sung melody when `FP_TEST_SIGNAL` is set.
    test_signal: bool,
    test_n: (u64, f64),
    /// The drawn LFO shapes, copied from the parameters when they're free.
    drawn: [[f32; DRAW_POINTS]; LFOS],
}

impl Default for BHarmony {
    fn default() -> Self {
        let params = Arc::new(BHarmonyParams::default());
        craft_gui::presets::load_default_at_startup(params.as_ref(), factory::PLUGIN, factory::NOT_IN_PRESETS);
        let min_note = params.min_note.value();
        Self {
            shared: Arc::new(Shared {
                detected: AtomicF32::new(f32::NAN),
                input_notes: [AtomicU64::new(0), AtomicU64::new(0)],
                triggered: [AtomicU64::new(0), AtomicU64::new(0)],
                note_voices: std::array::from_fn(|_| NoteVoice { note: AtomicI32::new(-1), level: AtomicF32::new(0.0), pan: AtomicF32::new(0.0), level_db: AtomicF32::new(0.0) }),
                mouse_note: AtomicI32::new(-1),
                output_peak: [AtomicF32::new(0.0), AtomicF32::new(0.0)],
                host_bpm: AtomicF32::new(0.0),
                sample_rate: AtomicF32::new(48_000.0),
                modulation: std::array::from_fn(|_| std::array::from_fn(|_| AtomicF32::new(f32::NAN))),
                mod_values: std::array::from_fn(|_| AtomicF32::new(0.0)),
                lfo_pos: std::array::from_fn(|_| AtomicF32::new(0.0)),
                repaint: RepaintNotifier::new(),
            }),
            editor_state: editor::default_state(),
            engine: Engine::new(48_000.0, min_note),
            min_note,
            params,
            sample_rate: 48_000.0,
            bypass_mix: 0.0,
            bypass_delay: [Vec::new(), Vec::new()],
            bypass_pos: 0,
            repaint_counter: 0,
            test_signal: cfg!(debug_assertions) && std::env::var_os("FP_TEST_SIGNAL").is_some(),
            test_n: (0, 0.0),
            drawn: [[0.0; DRAW_POINTS]; LFOS],
        }
    }
}

/// A sung melody: a buzzy tone stepping through a C major phrase with vibrato.
fn test_sample((n, phase): &mut (u64, f64), sample_rate: f32) -> f32 {
    let t = (*n as f64 / sample_rate as f64) as f32;
    *n += 1;
    const MELODY: [f32; 8] = [60.0, 62.0, 64.0, 65.0, 67.0, 65.0, 64.0, 62.0];
    let note = MELODY[((t / 0.6) as usize) % MELODY.len()];
    let f = 440.0 * 2f32.powf((note - 57.0 - 12.0) / 12.0) * (1.0 + 0.004 * (t * 5.5 * std::f32::consts::TAU).sin());
    *phase = (*phase + (f / sample_rate) as f64).fract();
    let phase = *phase as f32;
    let env = ((t % 0.6) / 0.03).min(1.0) * ((0.6 - t % 0.6) / 0.05).min(1.0);
    0.18 * env * (1..10).map(|k| (std::f32::consts::TAU * phase * k as f32).sin() / k as f32).sum::<f32>()
}

impl Plugin for BHarmony {
    const NAME: &'static str = "B-Harmony";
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

    const MIDI_INPUT: MidiConfig = MidiConfig::MidiCCs;

    type Editor = nice_plug_egui::EguiEditor<editor::BHarmonyEditor>;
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
        self.min_note = self.params.min_note.value();
        self.engine = Engine::new(self.sample_rate, self.min_note);
        let latency = self.engine.latency();
        self.bypass_delay = [vec![0.0; latency + 1], vec![0.0; latency + 1]];
        context.set_latency_samples(latency as u32);
        self.shared.sample_rate.store(self.sample_rate, Ordering::Relaxed);
        true
    }

    fn reset(&mut self) {
        self.engine.reset();
        self.bypass_delay.iter_mut().for_each(|d| d.fill(0.0));
        self.bypass_mix = if self.params.bypass.value() { 1.0 } else { 0.0 };
    }

    fn process(&mut self, buffer: &mut Buffer, _aux: &mut AuxiliaryBuffers, context: &mut impl ProcessContext<Self>) -> ProcessStatus {
        let num_samples = buffer.samples();
        let channels = buffer.channels().min(2);
        if num_samples == 0 || channels == 0 {
            return ProcessStatus::Normal;
        }
        let host_bpm = context.transport().tempo.map(|t| t as f32);
        let bpm = host_bpm.filter(|b| *b > 0.0).unwrap_or(120.0);
        self.shared.host_bpm.store(host_bpm.unwrap_or(0.0), Ordering::Relaxed);
        let transport = context.transport();
        let beats = if transport.playing { transport.pos_beats() } else { None };
        self.engine.set_transport(beats, bpm);
        if let Ok(d) = self.params.drawn.try_read() {
            self.drawn = *d;
        }
        let mouse = self.shared.mouse_note.load(Ordering::Relaxed);
        self.engine.set_mouse_note((mouse >= 0).then_some(mouse));
        let p = self.params.clone();
        let bypass_target = if p.bypass.value() { 1.0 } else { 0.0 };
        let bypass_step = 1.0 / (0.01 * self.sample_rate);
        let mut peak = [0.0f32; 2];
        let mut next_event = context.next_event();
        let io = buffer.as_slice();
        let mut start = 0;
        while start < num_samples {
            let len = BLOCK.min(num_samples - start);
            while let Some(event) = next_event {
                if event.timing() as usize >= start + len {
                    break;
                }
                match event {
                    NoteEvent::NoteOn { key: Key::Number(note), velocity, .. } => self.engine.note_on(note, velocity),
                    NoteEvent::NoteOff { key: Key::Number(note), .. } => self.engine.note_off(note),
                    // A wildcard note off releases everything
                    NoteEvent::NoteOff { key: Key::Wildcard, .. } => (0..128).for_each(|n| self.engine.note_off(n)),
                    NoteEvent::MidiPitchBend { value, .. } => self.engine.pitch_wheel(value * 2.0 - 1.0),
                    NoteEvent::MidiCC { cc: 1, value, .. } => self.engine.mod_wheel(value),
                    NoteEvent::MidiChannelPressure { pressure, .. } | NoteEvent::PolyPressure { pressure, .. } => self.engine.aftertouch(pressure),
                    _ => {}
                }
                next_event = context.next_event();
            }
            let fixed: [VoiceSettings; MAX_VOICES] = std::array::from_fn(|i| voice_settings(&p.voices[i], bpm));
            let notes = voice_settings(&p.notes, bpm);
            self.engine.set_mods(&mod_settings(&p, &self.drawn, bpm));
            self.engine.set(&globals(&p, bpm), &fixed, &notes);
            for i in start..start + len {
                let mut x = [io[0][i], io[channels - 1][i]];
                if self.test_signal {
                    let v = test_sample(&mut self.test_n, self.sample_rate);
                    x = [v, v];
                }
                let y = self.engine.process(x);
                // The bypassed signal is delayed by the latency too
                let blen = self.bypass_delay[0].len();
                let read = (self.bypass_pos + 1) % blen;
                let dry = [self.bypass_delay[0][read], self.bypass_delay[1][read]];
                self.bypass_delay[0][self.bypass_pos] = x[0];
                self.bypass_delay[1][self.bypass_pos] = x[1];
                self.bypass_pos = read;
                self.bypass_mix += (bypass_target - self.bypass_mix).clamp(-bypass_step, bypass_step);
                for c in 0..channels {
                    io[c][i] = y[c] * (1.0 - self.bypass_mix) + dry[c] * self.bypass_mix;
                    peak[c] = peak[c].max(io[c][i].abs());
                }
            }
            start += len;
        }

        if self.editor_state.is_open() {
            let s = &self.shared;
            s.detected.store(self.engine.detected().unwrap_or(f32::NAN), Ordering::Relaxed);
            let store = |bits: &[AtomicU64; 2], v: u128| {
                bits[0].store(v as u64, Ordering::Relaxed);
                bits[1].store((v >> 64) as u64, Ordering::Relaxed);
            };
            store(&s.input_notes, self.engine.input_notes());
            store(&s.triggered, self.engine.triggered_notes());
            for (slot, view) in s.note_voices.iter().zip(self.engine.note_views()) {
                slot.note.store(view.note.unwrap_or(-1), Ordering::Relaxed);
                slot.level.store(view.level, Ordering::Relaxed);
                slot.pan.store(view.pan, Ordering::Relaxed);
                slot.level_db.store(view.level_db, Ordering::Relaxed);
            }
            for (row, values) in s.modulation.iter().zip(self.engine.modulation_view()) {
                for (a, v) in row.iter().zip(values) {
                    a.store(*v, Ordering::Relaxed);
                }
            }
            let (values, pos) = self.engine.modulator_values();
            for (a, v) in s.mod_values.iter().zip(values) {
                a.store(v, Ordering::Relaxed);
            }
            for (a, v) in s.lfo_pos.iter().zip(pos) {
                a.store(v, Ordering::Relaxed);
            }
            for c in 0..2 {
                s.output_peak[c].fetch_max(peak[c.min(channels - 1)], Ordering::Relaxed);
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

impl ClapPlugin for BHarmony {
    const CLAP_ID: &'static str = "com.breakersaudio.b-harmony";
    const CLAP_DESCRIPTION: Option<&'static str> = Some("Eight-voice vocal harmonizer: graph, MIDI and generated harmonies in key, with per-voice effects");
    const CLAP_MANUAL_URL: Option<&'static str> = None;
    const CLAP_SUPPORT_URL: Option<&'static str> = None;
    const CLAP_FEATURES: &'static [ClapFeature] = &[ClapFeature::AudioEffect, ClapFeature::PitchShifter, ClapFeature::Stereo, ClapFeature::Mono];
}

impl Vst3Plugin for BHarmony {
    const VST3_CLASS_ID: [u8; 16] = *b"BreakersBHar3761";
    const VST3_SUBCATEGORIES: &'static [Vst3SubCategory] = &[Vst3SubCategory::Fx, Vst3SubCategory::PitchShift];
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Clicks in a rendering: samples whose second difference jumps far above its RMS in the
    /// surrounding 10 ms (a smooth signal, even a changing one, has no such spikes).
    fn count_clicks(label: &str, out: &[f32]) -> usize {
        let d2: Vec<f32> = (0..out.len()).map(|i| if i < 2 { 0.0 } else { (out[i] - 2.0 * out[i - 1] + out[i - 2]).abs() }).collect();
        let w = 240;
        let mut clicks = 0;
        let mut last = 0;
        let mut energy: f32 = d2[..2 * w].iter().map(|v| v * v).sum();
        for i in w..out.len() - w {
            if i > w {
                energy += d2[i + w - 1] * d2[i + w - 1] - d2[i - w - 1] * d2[i - w - 1];
            }
            let rms = (energy.max(0.0) / (2 * w) as f32).sqrt();
            // A discontinuity is a lone spike, far above the samples just before it
            let before = d2[i - 4..i].iter().fold(0.0f32, |m, v| m.max(*v));
            if d2[i] > 6.0 * rms && d2[i] > 3.0 * before && d2[i] > 1e-3 && i > last + 200 {
                if clicks < 5 {
                    eprintln!("  {label}: click at {:.4}s (d2 {:.5}, local rms {:.5})", i as f32 / 48_000.0, d2[i], rms);
                }
                clicks += 1;
                last = i;
            }
        }
        clicks
    }

    /// A harder input: a voice sliding between 140 and 420 Hz with deep vibrato, breaking
    /// into noise (a breath or consonant) every so often.
    fn hard_sample((n, phase): &mut (u64, f64), sr: f32) -> f32 {
        let t = *n as f32 / sr;
        *n += 1;
        let slide = 0.5 - 0.5 * (t * 0.9 * std::f32::consts::TAU).cos();
        let f = 140.0 * 3f32.powf(slide) * 2f32.powf(0.5 / 12.0 * (t * 6.0 * std::f32::consts::TAU).sin());
        *phase = (*phase + (f / sr) as f64).fract();
        let ph = *phase as f32;
        let tone: f32 = (1..12).map(|k| (std::f32::consts::TAU * ph * k as f32).sin() / k as f32).sum::<f32>() * 0.15;
        // 0.15 s of noise every 0.7 s, crossfaded
        let cyc = t % 0.7;
        let noise_amt = ((cyc - 0.55).min(0.7 - cyc) / 0.02).clamp(0.0, 1.0);
        let noise = ((*n as u32).wrapping_mul(2_654_435_761) >> 8) as f32 / 8_388_608.0 - 1.0;
        (tone * (1.0 - noise_amt) + noise * 0.05 * noise_amt) * (t / 0.02).min(1.0)
    }

    /// Renders the test melody (or the harder input) through a configuration.
    fn render(seconds: f32, globals: Globals, mods: ModSettings, fixed: [VoiceSettings; MAX_VOICES], notes: VoiceSettings) -> Vec<f32> {
        render_with(seconds, globals, mods, fixed, notes, test_sample)
    }

    fn render_with(seconds: f32, globals: Globals, mods: ModSettings, fixed: [VoiceSettings; MAX_VOICES], notes: VoiceSettings, source: fn(&mut (u64, f64), f32) -> f32) -> Vec<f32> {
        let sr = 48_000.0;
        let mut e = Engine::new(sr, 31);
        e.set_mods(&mods);
        let mut n = (0u64, 0.0f64);
        let mut out = Vec::new();
        for _ in 0..(seconds * sr / 64.0) as usize {
            e.set(&globals, &fixed, &notes);
            for _ in 0..64 {
                let x = source(&mut n, sr);
                out.push(e.process([x, x])[0]);
            }
        }
        out
    }

    #[test]
    fn harmonies_are_click_free() {
        use modulation::Slot;
        use params::ModSource;
        let scale = Some(Scale::preset(0, 0));
        let quiet = Globals { source: 0.0, scale, tolerance_s: 0.05, ..Globals::default() };
        let generated = Globals { generate: true, chord_map: 13, ..quiet };
        let none = [VoiceSettings::default(); MAX_VOICES];
        let notes = VoiceSettings { active: true, ..VoiceSettings::default() };
        // M1: a 5 Hz sine for vibrato and tremolo
        let mut vibrato = ModSettings::default();
        vibrato.lfo[0].period_s = 0.2;
        let mut cases: Vec<(&str, Globals, [VoiceSettings; MAX_VOICES], VoiceSettings)> = Vec::new();
        // A fixed third above, following the melody
        let mut third = none;
        third[0] = VoiceSettings { active: true, pitch: 4.0, ..VoiceSettings::default() };
        cases.push(("fixed third", quiet, third, VoiceSettings::default()));
        // The third with a semitone of vibrato and tremolo, panning and delay moving
        let mut moving = third;
        moving[0].mods[0][0] = Slot { source: ModSource::M1, depth: 1.0 / 24.0 };
        moving[0].mods[2][0] = Slot { source: ModSource::M1, depth: 0.05 };
        moving[0].mods[5][0] = Slot { source: ModSource::M1, depth: 0.5 };
        moving[0].mods[6][0] = Slot { source: ModSource::M1, depth: 0.2 };
        cases.push(("moving third", quiet, moving, VoiceSettings::default()));
        // Generated triads: note slots starting, stopping and being reused
        cases.push(("generated triads", generated, none, notes));
        let mut moving_notes = notes;
        moving_notes.mods[0][0] = Slot { source: ModSource::M1, depth: 1.0 / 24.0 };
        moving_notes.mods[6][0] = Slot { source: ModSource::M1, depth: 0.2 };
        moving_notes.mods[5][0] = Slot { source: ModSource::Sp, depth: 1.0 };
        cases.push(("moving triads", generated, none, moving_notes));
        let mut report = Vec::new();
        for (label, g, fixed, notes) in cases {
            let out = render(6.0, g, vibrato, fixed, notes);
            report.push(format!("{label} {}", count_clicks(label, &out)));
            let out = render_with(6.0, g, vibrato, fixed, notes, hard_sample);
            report.push(format!("{label} (sliding voice) {}", count_clicks(label, &out)));
        }
        let text = report.join(", ");
        eprintln!("clicks: {text}");
        assert!(report.iter().all(|r| r.ends_with(" 0")), "clicks: {text}");
    }
    /// The debug test melody is detected at the right pitch and generates chords.
    #[test]
    fn test_melody_generates_chords() {
        let sr = 48_000.0;
        let mut e = Engine::new(sr, 31);
        let voices = [VoiceSettings::default(); MAX_VOICES];
        let g = Globals { scale: Some(Scale::preset(0, 0)), generate: true, chord_map: 13, tolerance_s: 0.05, ..Globals::default() };
        let mut n = (0u64, 0.0f64);
        let mut log = Vec::new();
        for block in 0..(10 * sr as usize / 64) {
            e.set(&g, &voices, &VoiceSettings { active: true, ..VoiceSettings::default() });
            for _ in 0..64 {
                let x = test_sample(&mut n, sr);
                e.process([x, x]);
            }
            if block % 75 == 0 {
                log.push(format!("{:.2}s det {:?} trig {}", block as f32 * 64.0 / sr, e.detected().map(|d| (d * 10.0).round() / 10.0), e.triggered_notes().count_ones()));
            }
        }
        let text = log.join("\n");
        assert!(text.contains("trig 3"), "{text}");
        // The first note of the melody is middle C
        assert!(log[1].contains("det Some(60"), "{text}");
    }
}

nice_export_clap!(BHarmony);
nice_export_vst3!(BHarmony);
