//! The harmony engine.
//!
//! The input is analyzed once (pitch detection and pitch marks); every harmony is a pitch
//! shifted copy of it ([`craft_dsp::psola`]) followed by its own delay with feedback, filter,
//! level and pan. Fixed harmonies come from the graph; note harmonies come from MIDI notes and
//! generated notes through the chord map. Up to eight play at once.
//!
//! The detector's readings go through a [`PitchTracker`], looked up at the moment being output
//! (the shifters' look-ahead covers the detector's delay). Harmonies aimed at a note (in key,
//! from notes, flattened) choose it from the tracked center of the voice, with hysteresis, and
//! move that center onto it: the singer's vibrato and inflections come along, the detector's
//! jitter doesn't. Flattened harmonies and Hard correction ask for the note's period outright.

use crate::modulation::{spread_value, ModSettings, Modulators, Slots, VoiceMods, MOD_TICK, PITCH_SPAN};
use crate::music::{map_note_into, Scale};
use crate::notes::{Adsr, AdsrShape, NoteGenerator};
use crate::params::{level_gain, Correction, FilterType, ModSource, SpreadMode, SpreadTrigger, VoiceParams};
use craft_dsp::filter::Svf;
use craft_dsp::pitch::Yin;
use craft_dsp::pitch_track::{PitchTracker, Track};
use craft_dsp::psola::{latency_for, Analysis, Shift, Voice as Shifter};
use nice_plug::prelude::Param;

pub const MAX_VOICES: usize = 8;
/// Time between pitch readings (seconds).
const HOP_S: f32 = 0.003;
/// A note in key changes only when the voice is this much closer to the next one (semitones)
/// for [`NOTE_WAIT_S`], so a voice between two notes, or with wide vibrato, doesn't flip
/// between them.
const NOTE_HOLD: f32 = 0.3;
const NOTE_WAIT_S: f32 = 0.04;
/// Modulatable controls, in the order of [`crate::params::DESTS`].
pub const DEST_COUNT: usize = 7;
const MAX_DELAY_S: f32 = 2.0;
const D_PITCH: usize = 0;
const D_FORMANT: usize = 1;
const D_DELAY: usize = 2;
const D_FEEDBACK: usize = 3;
const D_CUTOFF: usize = 4;
const D_PAN: usize = 5;
const D_LEVEL: usize = 6;

/// One harmony's settings for a block.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct VoiceSettings {
    pub active: bool,
    pub on: bool,
    pub solo: bool,
    /// Semitones (pitch offset).
    pub pitch: f32,
    /// Cents.
    pub fine: f32,
    pub correct: bool,
    pub flatten: bool,
    pub flat_note: i32,
    /// Semitones.
    pub formant: f32,
    pub delay_ms: f32,
    /// 0..1
    pub feedback: f32,
    pub filter: FilterType,
    pub cutoff: f32,
    /// -1..1
    pub pan: f32,
    /// Level in dB (`LEVEL_OFF` is silence).
    pub level_db: f32,
    /// Modulation slots of each control (pitch, formant, delay, feedback, cutoff, pan, level).
    pub mods: [Slots; DEST_COUNT],
}

impl Default for VoiceSettings {
    fn default() -> Self {
        Self {
            active: false,
            on: true,
            solo: false,
            pitch: 0.0,
            fine: 0.0,
            correct: true,
            flatten: false,
            flat_note: 60,
            formant: 0.0,
            delay_ms: 1.0,
            feedback: 0.0,
            filter: FilterType::LowPass,
            cutoff: 20_000.0,
            pan: 0.0,
            level_db: 0.0,
            mods: Default::default(),
        }
    }
}

impl VoiceSettings {
    pub fn gain(&self) -> f32 {
        level_gain(self.level_db)
    }

    fn modulated(&self, d: usize) -> bool {
        self.mods[d].iter().any(|s| s.source != ModSource::None && s.depth != 0.0)
    }
}

/// Settings shared by the whole plugin.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Globals {
    pub scale: Option<Scale>,
    pub chord_map: usize,
    pub generate: bool,
    /// MIDI note; detections below it are ignored.
    pub min_note: i32,
    pub tolerance_cents: Option<f32>,
    pub tolerance_s: f32,
    pub glide_s: f32,
    /// 0..1
    pub correct_formant: f32,
    pub global_pitch: f32,
    pub global_formant: f32,
    /// 0..2
    pub spread: f32,
    pub correction: Correction,
    pub source: f32,
    pub harmony: f32,
    pub output: f32,
    /// ADSR 1 (the note harmonies' level).
    pub adsr: AdsrShape,
}

impl Default for Globals {
    fn default() -> Self {
        Self {
            scale: None,
            chord_map: 0,
            generate: false,
            min_note: 31,
            tolerance_cents: Some(50.0),
            tolerance_s: 0.1,
            glide_s: 0.02,
            correct_formant: 1.0,
            global_pitch: 0.0,
            global_formant: 0.0,
            spread: 1.0,
            correction: Correction::Off,
            source: 1.0,
            harmony: 1.0,
            output: 1.0,
            adsr: AdsrShape::default(),
        }
    }
}

fn hz_to_midi(f: f32) -> f32 {
    69.0 + 12.0 * (f / 440.0).log2()
}

fn midi_to_period(m: f32, sr: f32) -> f32 {
    sr / (440.0 * 2f32.powf((m - 69.0) / 12.0))
}

/// Shifter, glide, delay with feedback and filter for one harmony.
struct Chain {
    shifter: Shifter,
    /// Glided value (two stages): the target pitch (absolute targets) or interval (relative
    /// ones).
    glide: Option<[f32; 2]>,
    /// The note in key being held (see [`NOTE_HOLD`]), and how long another has been closer.
    note: Option<f32>,
    note_wait_s: f32,
    delay: Vec<f32>,
    write: usize,
    /// Current delay in samples (glides so delay modulation doesn't click); negative before
    /// the first sample.
    delay_now: f32,
    delay_coef: f32,
    filter: Svf,
    cutoff: f32,
    /// Smoothed left and right gains.
    gains: [f32; 2],
    /// The delay line has been cleared since the chain last ran.
    cleared: bool,
}

impl Chain {
    fn new(a: &Analysis, sr: f32) -> Self {
        Self {
            shifter: Shifter::new(a),
            glide: None,
            note: None,
            note_wait_s: 0.0,
            delay: vec![0.0; (MAX_DELAY_S * sr) as usize + 2],
            write: 0,
            delay_now: -1.0,
            delay_coef: 1.0 - (-1.0 / (0.005 * sr)).exp(),
            filter: Svf::default(),
            cutoff: -1.0,
            gains: [0.0; 2],
            cleared: true,
        }
    }

    fn reset(&mut self) {
        self.shifter.reset();
        self.glide = None;
        self.note = None;
        self.delay.fill(0.0);
        self.delay_now = -1.0;
        self.filter.reset();
        self.gains = [0.0; 2];
    }

    fn clear_delay(&mut self) {
        self.delay.fill(0.0);
        self.delay_now = -1.0;
        self.filter.reset();
        self.cleared = true;
    }

    fn set_cutoff(&mut self, cutoff: f32, sr: f32) {
        if cutoff != self.cutoff {
            self.cutoff = cutoff;
            self.filter.set(cutoff, 0.8, sr);
        }
    }

    /// Moves the smoothed gains toward `target` and returns them.
    #[inline]
    fn gains_to(&mut self, target: [f32; 2], coef: f32) -> [f32; 2] {
        self.gains[0] += (target[0] - self.gains[0]) * coef;
        self.gains[1] += (target[1] - self.gains[1]) * coef;
        self.gains
    }

    /// Moves the glided value toward `target`. Two stages of half the time each, so the glide
    /// eases in and out instead of starting with a jump in speed.
    fn glide_to(&mut self, target: f32, coef: f32) -> f32 {
        let c = 1.0 - (1.0 - coef) * (1.0 - coef);
        let g = self.glide.get_or_insert([target; 2]);
        g[0] += (target - g[0]) * c;
        g[1] += (g[0] - g[1]) * c;
        g[1]
    }

    /// The note in `scale` (or the nearest semitone) for a pitch, keeping the current note
    /// until the pitch has been [`NOTE_HOLD`] closer to another for [`NOTE_WAIT_S`]. `dt` is
    /// the time since the last call.
    fn hold(&mut self, pitch: f32, scale: Option<&Scale>, dt: f32) -> f32 {
        let nearest = scale.map_or(pitch.round(), |s| s.quantize(pitch));
        if let Some(n) = self.note.filter(|&n| n != nearest && scale.is_none_or(|s| s.is_legal(n as i32))) {
            if (pitch - n).abs() < (pitch - nearest).abs() + NOTE_HOLD {
                self.note_wait_s = 0.0;
                return n;
            }
            self.note_wait_s += dt;
            if self.note_wait_s < NOTE_WAIT_S {
                return n;
            }
        }
        self.note_wait_s = 0.0;
        self.note = Some(nearest);
        nearest
    }

    /// Delay with feedback and the filter.
    fn effects(&mut self, x: f32, v: &VoiceSettings, sr: f32) -> f32 {
        let len = self.delay.len();
        let target = (v.delay_ms * 0.001 * sr).clamp(1.0, (len - 2) as f32);
        if self.delay_now < 0.0 {
            self.delay_now = target;
        }
        // About 5 ms to follow a change: fast enough for chorus-like modulation
        self.delay_now += (target - self.delay_now) * self.delay_coef;
        let d = self.delay_now;
        let di = d as usize;
        let frac = d - di as f32;
        let a = self.delay[(self.write + len - di) % len];
        let b = self.delay[(self.write + len - di - 1) % len];
        let delayed = a + (b - a) * frac;
        self.delay[self.write] = x + delayed * v.feedback.min(0.95);
        self.write = (self.write + 1) % len;
        let o = self.filter.process(delayed);
        match v.filter {
            // Fully open is no filter: a low-pass just under Nyquist rings at every corner in
            // the waveform. Blend toward the unfiltered signal over the top of the range so a
            // modulated cutoff passes through smoothly.
            FilterType::LowPass => {
                let open = ((v.cutoff - 16_000.0) / 4_000.0).clamp(0.0, 1.0);
                o.low + (delayed - o.low) * open
            }
            FilterType::HighPass => o.high,
            FilterType::BandPass => o.band * 1.4,
        }
    }
}

struct NoteSlot {
    note: Option<i32>,
    velocity: f32,
    env: Adsr,
    chain: Chain,
    age: u64,
    mods: VoiceMods,
    /// The modulated settings.
    eff: VoiceSettings,
    /// Seconds the delay keeps ringing after the note has ended.
    tail_s: f32,
}

/// What the editor shows for one note harmony.
#[derive(Debug, Clone, Copy, Default)]
pub struct NoteView {
    pub note: Option<i32>,
    /// Envelope level (ADSR 1 times velocity).
    pub level: f32,
    /// Modulated pan (-1..1) and level (dB, before the envelope).
    pub pan: f32,
    pub level_db: f32,
}

pub struct Engine {
    sr: f32,
    yin: Yin,
    analysis: Analysis,
    tracker: PitchTracker,
    /// The tracked pitch of the moment being output, at the last reading.
    detected: Option<f32>,
    generator: NoteGenerator,
    fixed: Vec<Chain>,
    slots: Vec<NoteSlot>,
    source: Chain,
    dry: [Vec<f32>; 2],
    dry_pos: usize,
    held: [u8; 128],
    mouse: Option<(i32, u8)>,
    clock: u64,
    globals: Globals,
    fixed_settings: [VoiceSettings; MAX_VOICES],
    fixed_eff: [VoiceSettings; MAX_VOICES],
    note_settings: VoiceSettings,
    triggered: [bool; 128],
    mods: Modulators,
    /// Spreader values of the fixed harmonies.
    fixed_sp: [f32; MAX_VOICES],
    notes_playing: bool,
    /// Samples until the next modulation update.
    tick_pos: usize,
    /// Host position in beats while the transport runs, and the tempo.
    beats: Option<f64>,
    bpm: f32,
    /// Parameter ranges for applying modulation in normalized units.
    ranges: Box<VoiceParams>,
    /// Modulated controls, normalized (NaN when not modulated): the eight harmonies, then
    /// the Notes panel.
    view: [[f32; DEST_COUNT]; MAX_VOICES + 1],
    gain_coef: f32,
}

impl Engine {
    /// `min_note` sets the lowest detectable pitch, which sets the latency.
    pub fn new(sample_rate: f32, min_note: i32) -> Self {
        let min_freq = 440.0 * 2f32.powf((min_note as f32 - 69.0) / 12.0);
        let analysis = Analysis::new(sample_rate, sample_rate / min_freq);
        let latency = analysis.latency();
        let fixed = (0..MAX_VOICES).map(|_| Chain::new(&analysis, sample_rate)).collect();
        let slots = (0..MAX_VOICES)
            .map(|i| NoteSlot {
                note: None,
                velocity: 1.0,
                env: Adsr::default(),
                chain: Chain::new(&analysis, sample_rate),
                age: 0,
                mods: VoiceMods::new(i as u32 + 1),
                eff: VoiceSettings::default(),
                tail_s: 0.0,
            })
            .collect();
        let source = Chain::new(&analysis, sample_rate);
        let mut mods = Modulators::new();
        let fixed_sp = std::array::from_fn(|i| spread_value(SpreadMode::Outward, i, &mut mods.rng));
        let yin = Yin::with_hop(sample_rate, min_freq * 0.95, 1500.0, Some((HOP_S * sample_rate).round() as usize));
        let tracker = PitchTracker::new(yin.hop() as f32 / sample_rate);
        Self {
            sr: sample_rate,
            yin,
            analysis,
            tracker,
            detected: None,
            generator: NoteGenerator::default(),
            fixed,
            slots,
            source,
            dry: [vec![0.0; latency + 1], vec![0.0; latency + 1]],
            dry_pos: 0,
            held: [0; 128],
            mouse: None,
            clock: 0,
            globals: Globals::default(),
            fixed_settings: [VoiceSettings::default(); MAX_VOICES],
            fixed_eff: [VoiceSettings::default(); MAX_VOICES],
            note_settings: VoiceSettings::default(),
            triggered: [false; 128],
            mods,
            fixed_sp,
            notes_playing: false,
            tick_pos: 0,
            beats: None,
            bpm: 120.0,
            ranges: Box::default(),
            view: [[f32::NAN; DEST_COUNT]; MAX_VOICES + 1],
            gain_coef: 1.0 - (-1.0 / (0.003 * sample_rate)).exp(),
        }
    }

    pub fn latency(&self) -> usize {
        self.analysis.latency()
    }

    /// Latency for a minimum note without building an engine.
    pub fn latency_for_note(sample_rate: f32, min_note: i32) -> usize {
        let min_freq = 440.0 * 2f32.powf((min_note as f32 - 69.0) / 12.0);
        latency_for(sample_rate / min_freq)
    }

    pub fn reset(&mut self) {
        self.yin.reset();
        self.analysis.reset();
        self.tracker.reset();
        self.detected = None;
        self.generator.reset();
        self.fixed.iter_mut().for_each(Chain::reset);
        for s in &mut self.slots {
            s.chain.reset();
            s.note = None;
            s.env = Adsr::default();
        }
        self.source.reset();
        self.dry.iter_mut().for_each(|d| d.fill(0.0));
        self.held = [0; 128];
        self.mods.reset();
        self.notes_playing = false;
        self.tick_pos = 0;
    }

    pub fn note_on(&mut self, note: u8, velocity: f32) {
        self.held[note.min(127) as usize] = (velocity * 127.0).clamp(1.0, 127.0) as u8;
    }

    pub fn note_off(&mut self, note: u8) {
        self.held[note.min(127) as usize] = 0;
    }

    pub fn set_mouse_note(&mut self, note: Option<i32>) {
        self.mouse = note.map(|n| (n, 100));
    }

    /// Pitch wheel, -1..1.
    pub fn pitch_wheel(&mut self, value: f32) {
        self.mods.pitch_wheel = value.clamp(-1.0, 1.0);
    }

    /// Mod wheel, 0..1.
    pub fn mod_wheel(&mut self, value: f32) {
        self.mods.mod_wheel = value.clamp(0.0, 1.0);
    }

    /// Channel or polyphonic aftertouch, 0..1.
    pub fn aftertouch(&mut self, value: f32) {
        self.mods.aftertouch = value.clamp(0.0, 1.0);
    }

    /// The modulator settings for the next block.
    pub fn set_mods(&mut self, settings: &ModSettings) {
        self.mods.settings = *settings;
    }

    /// The host position (beats, when the transport runs) and tempo at the next block.
    pub fn set_transport(&mut self, beats: Option<f64>, bpm: f32) {
        self.beats = beats;
        self.bpm = bpm.max(1.0);
    }

    /// The detected pitch (MIDI), if any.
    pub fn detected(&self) -> Option<f32> {
        self.detected
    }

    /// Notes coming in (held MIDI, mouse and generated), as a 128-bit set.
    pub fn input_notes(&self) -> u128 {
        let mut bits = 0u128;
        for (n, v) in self.held.iter().enumerate() {
            if *v > 0 {
                bits |= 1 << n;
            }
        }
        if let Some((n, _)) = self.mouse {
            bits |= 1 << n.clamp(0, 127);
        }
        if let Some(n) = self.generator.note().filter(|_| self.globals.generate) {
            bits |= 1 << n.clamp(0, 127);
        }
        bits
    }

    pub fn triggered_notes(&self) -> u128 {
        self.triggered.iter().enumerate().filter(|(_, t)| **t).fold(0u128, |b, (n, _)| b | 1 << n)
    }

    pub fn note_views(&self) -> [NoteView; MAX_VOICES] {
        let mut out = [NoteView::default(); MAX_VOICES];
        for (o, s) in out.iter_mut().zip(&self.slots) {
            if !s.env.is_idle() {
                *o = NoteView { note: s.note, level: s.env.level() * s.velocity, pan: s.eff.pan, level_db: s.eff.level_db };
            }
        }
        out
    }

    /// Modulated controls, normalized (NaN when not modulated): harmonies 1-8, then Notes.
    pub fn modulation_view(&self) -> &[[f32; DEST_COUNT]; MAX_VOICES + 1] {
        &self.view
    }

    /// The modulators' current values (M1-M4, A1, A2, AM, PT) and the LFOs' cycle positions.
    pub fn modulator_values(&self) -> ([f32; 8], [f32; 4]) {
        let m = &self.mods;
        (
            [m.lfo_out[0], m.lfo_out[1], m.lfo_out[2], m.lfo_out[3], m.a1_out, m.a2_out, m.am_out, m.pt_out],
            [m.lfo[0].u, m.lfo[1].u, m.lfo[2].u, m.lfo[3].u],
        )
    }

    /// Applies the settings for the next block and updates the note harmonies.
    pub fn set(&mut self, globals: &Globals, fixed: &[VoiceSettings; MAX_VOICES], notes: &VoiceSettings) {
        self.globals = *globals;
        self.fixed_settings = *fixed;
        self.note_settings = *notes;
        self.source.set_cutoff(20_000.0, self.sr);
        self.allocate_notes();
        // Update the modulation at the start of the block
        self.tick_pos = 0;
    }

    /// Maps the incoming notes through the chord map and assigns them to note slots.
    fn allocate_notes(&mut self) {
        let g = self.globals;
        let scale = g.scale.as_ref();
        // Incoming notes with velocities
        let mut inputs: [(i32, f32); 16] = [(0, 0.0); 16];
        let mut count = 0;
        for (n, v) in self.held.iter().enumerate() {
            if *v > 0 && count < 16 {
                inputs[count] = (n as i32, *v as f32 / 127.0);
                count += 1;
            }
        }
        if let Some((n, v)) = self.mouse {
            if count < 16 {
                inputs[count] = (n, v as f32 / 127.0);
                count += 1;
            }
        }
        if let Some(n) = self.generator.note().filter(|_| g.generate) {
            if count < 16 {
                inputs[count] = (n, 0.8);
                count += 1;
            }
        }
        // Triggered notes (up to the free voices)
        self.triggered = [false; 128];
        let fixed_active = self.fixed_settings.iter().filter(|v| v.active).count();
        let room = MAX_VOICES - fixed_active;
        let mut wanted: [(i32, f32); MAX_VOICES] = [(0, 0.0); MAX_VOICES];
        let mut n_wanted = 0;
        let mut mapped = [0; 8];
        'outer: for &(note, vel) in &inputs[..count] {
            let k = map_note_into(note, g.chord_map, scale, &mut mapped);
            for &m in &mapped[..k] {
                if !(0..128).contains(&m) || self.triggered[m as usize] {
                    continue;
                }
                if n_wanted >= room {
                    break 'outer;
                }
                self.triggered[m as usize] = true;
                wanted[n_wanted] = (m, vel);
                n_wanted += 1;
            }
        }
        // Release slots whose note is gone
        for s in &mut self.slots {
            if let Some(n) = s.note {
                if !wanted[..n_wanted].iter().any(|w| w.0 == n) && !s.env.is_releasing() && !s.env.is_idle() {
                    s.env.gate_off();
                    s.mods.a2.gate_off();
                }
            }
        }
        // Start new notes in free (or the oldest releasing) slots
        let sp = self.mods.settings;
        let mut started = false;
        for &(note, vel) in &wanted[..n_wanted] {
            let sounding = |s: &NoteSlot| !s.env.is_idle() && !s.env.is_releasing();
            if self.slots.iter().any(|s| s.note == Some(note) && sounding(s)) {
                continue;
            }
            let idx = self
                .slots
                .iter()
                .position(|s| s.env.is_idle())
                .or_else(|| self.slots.iter().enumerate().filter(|(_, s)| s.env.is_releasing()).min_by_key(|(_, s)| s.age).map(|(i, _)| i));
            if let Some(i) = idx {
                let others = self.slots.iter().filter(|s| sounding(s)).count();
                self.clock += 1;
                self.mods.note_started(note, vel, others > 0);
                let value = spread_value(sp.sp_mode, others, &mut self.mods.rng);
                let s = &mut self.slots[i];
                s.note = Some(note);
                s.velocity = 0.3 + 0.7 * vel;
                s.env.gate_on();
                s.chain.glide = None;
                s.age = self.clock;
                s.mods.start(note, vel);
                s.mods.sp = value;
                started = true;
            }
        }
        if started && sp.sp_trigger == SpreadTrigger::Retrigger {
            // Every new note re-spreads all the sounding notes, low to high
            let mut order: [(i32, usize); MAX_VOICES] = [(i32::MAX, 0); MAX_VOICES];
            let mut n = 0;
            for (i, s) in self.slots.iter().enumerate() {
                if let (Some(note), false, false) = (s.note, s.env.is_idle(), s.env.is_releasing()) {
                    order[n] = (note, i);
                    n += 1;
                }
            }
            order[..n].sort_unstable();
            for (k, &(_, i)) in order[..n].iter().enumerate() {
                self.slots[i].mods.sp = spread_value(sp.sp_mode, k, &mut self.mods.rng);
            }
            for (k, v) in self.fixed_sp.iter_mut().enumerate() {
                *v = spread_value(sp.sp_mode, k, &mut self.mods.rng);
            }
        } else if sp.sp_mode != SpreadMode::Random {
            for (k, v) in self.fixed_sp.iter_mut().enumerate() {
                *v = spread_value(sp.sp_mode, k, &mut self.mods.rng);
            }
        }
        let playing = n_wanted > 0;
        if self.notes_playing && !playing {
            self.mods.notes_ended();
        }
        self.notes_playing = playing;
    }

    /// The settings of a harmony with its modulation applied. Writes the modulated controls
    /// (normalized) to `view`.
    fn modulate(mods: &Modulators, r: &VoiceParams, base: &VoiceSettings, voice: Option<(&VoiceMods, f32)>, sp: f32, view: &mut [f32; DEST_COUNT]) -> VoiceSettings {
        let mut e = *base;
        *view = [f32::NAN; DEST_COUNT];
        if base.modulated(D_PITCH) {
            e.pitch = base.pitch + mods.sum(&base.mods[D_PITCH], voice, sp) * PITCH_SPAN;
            view[D_PITCH] = ((e.pitch + 24.0) / 48.0).clamp(0.0, 1.0);
        }
        let mut float = |d: usize, param: &nice_plug::prelude::FloatParam, plain: f32| -> f32 {
            if !base.modulated(d) {
                return plain;
            }
            let n = (param.preview_normalized(plain) + mods.sum(&base.mods[d], voice, sp)).clamp(0.0, 1.0);
            view[d] = n;
            param.preview_plain(n)
        };
        e.formant = float(D_FORMANT, &r.formant, base.formant);
        e.delay_ms = float(D_DELAY, &r.delay, base.delay_ms);
        e.feedback = float(D_FEEDBACK, &r.feedback, base.feedback * 100.0) / 100.0;
        e.cutoff = float(D_CUTOFF, &r.cutoff, base.cutoff);
        e.pan = float(D_PAN, &r.pan, base.pan * 100.0) / 100.0;
        e.level_db = float(D_LEVEL, &r.level, base.level_db);
        e
    }

    /// Advances the modulators and recomputes every harmony's modulated settings.
    fn update_modulation(&mut self) {
        let sr = self.sr;
        let dt = MOD_TICK as f32 / sr;
        let g = self.globals;
        self.mods.tick(dt, sr, &g.adsr, self.detected, self.beats);
        for i in 0..MAX_VOICES {
            let base = self.fixed_settings[i];
            if base.active {
                self.fixed_eff[i] = Self::modulate(&self.mods, &self.ranges, &base, None, self.fixed_sp[i], &mut self.view[i]);
                self.fixed[i].set_cutoff(self.fixed_eff[i].cutoff, sr);
            } else {
                self.view[i] = [f32::NAN; DEST_COUNT];
            }
        }
        let base = self.note_settings;
        let mut shown = false;
        for s in self.slots.iter_mut() {
            if s.env.is_idle() {
                continue;
            }
            self.mods.tick_voice(&mut s.mods, dt, sr, self.beats);
            let mut view = [f32::NAN; DEST_COUNT];
            s.eff = Self::modulate(&self.mods, &self.ranges, &base, Some((&s.mods, s.env.level())), 0.0, &mut view);
            s.chain.set_cutoff(s.eff.cutoff, sr);
            // The Notes panel shows the first sounding note
            if !shown {
                self.view[MAX_VOICES] = view;
                shown = true;
            }
        }
        if !shown {
            self.view[MAX_VOICES] = [f32::NAN; DEST_COUNT];
        }
        if let Some(b) = self.beats.as_mut() {
            *b += dt as f64 * self.bpm as f64 / 60.0;
        }
    }

    /// How long a note harmony's delay keeps ringing after the note: until the echoes are
    /// 80 dB down (capped at 10 s).
    fn tail_time(v: &VoiceSettings) -> f32 {
        let d = v.delay_ms * 0.001;
        let fb = v.feedback.clamp(0.0, 0.95);
        let echoes = if fb > 0.01 { (1e-4f32).ln() / fb.ln() } else { 1.0 };
        (d * (echoes + 1.0) + 0.01).min(10.0)
    }

    fn pan_gains(pan: f32, spread: f32) -> (f32, f32) {
        let p = (pan * spread).clamp(-1.0, 1.0);
        let a = (p + 1.0) * std::f32::consts::FRAC_PI_4;
        (a.cos() * std::f32::consts::SQRT_2, a.sin() * std::f32::consts::SQRT_2)
    }

    /// How a harmony's shifter spaces its grains, and the pitch ratio that comes out (for the
    /// formant correction). `base` is an absolute note (note harmonies, flattened harmonies) or
    /// None for an interval above the voice.
    fn shift(track: &Track, base: Option<f32>, v: &VoiceSettings, g: &Globals, chain: &mut Chain, glide_coef: f32, sr: f32) -> (Shift, f32) {
        if !track.voiced {
            chain.note = None;
            return (Shift::Ratio(1.0), 1.0);
        }
        let offset = g.global_pitch + v.fine / 100.0;
        if base.is_none() && !v.correct {
            // A plain interval glides as an interval: the harmony follows every move of the voice
            let r = 2f32.powf(chain.glide_to(v.pitch + offset, glide_coef) / 12.0);
            return (Shift::Ratio(r), r);
        }
        // An absolute target, chosen from the voice's center
        let wanted = base.unwrap_or(track.center) + v.pitch;
        let note = if v.correct { chain.hold(wanted, g.scale.as_ref(), 1.0 / sr) } else { wanted };
        let target = chain.glide_to(note + offset, glide_coef);
        if v.flatten {
            // Exactly on the note, whatever the voice does
            (Shift::Period(midi_to_period(target, sr)), 2f32.powf((target - track.pitch) / 12.0))
        } else {
            // The voice's center moves to the target; its vibrato and inflections come along
            let r = 2f32.powf((target - track.center) / 12.0);
            (Shift::Ratio(r), r)
        }
    }

    fn formant(ratio: f32, v_formant: f32, g: &Globals) -> f32 {
        ratio.powf(1.0 - g.correct_formant) * 2f32.powf((v_formant + g.global_formant) / 12.0)
    }

    /// Processes one frame.
    #[inline]
    pub fn process(&mut self, x: [f32; 2]) -> [f32; 2] {
        let sr = self.sr;
        let g = self.globals;
        let mono = 0.5 * (x[0] + x[1]);

        // Pitch detection, marks and note generation. A reading describes the middle of the
        // detector's window; the notes, modulators and display follow the moment being output.
        let now = self.analysis.time();
        let output_time = now.saturating_sub(self.analysis.latency() as u64);
        if let Some(d) = self.yin.push(mono) {
            let raw = d.freq.map(hz_to_midi).filter(|m| *m >= g.min_note as f32 - 0.5);
            let at = now.saturating_sub(self.yin.age() as u64);
            self.tracker.push_detection(raw, d.clarity, at);
            self.analysis.set_period_at(self.tracker.shifter_pitch().map(|m| midi_to_period(m, sr)), at);
            self.detected = self.tracker.at(output_time).pitch();
            let hop_s = self.yin.hop() as f32 / sr;
            self.generator.update(self.detected, g.tolerance_cents, g.tolerance_s, hop_s, g.scale.as_ref());
        }
        self.analysis.push(mono);
        self.mods.follow(mono, sr);
        if self.tick_pos == 0 {
            self.update_modulation();
        }
        self.tick_pos = (self.tick_pos + 1) % MOD_TICK;
        let track = self.tracker.at(output_time);
        let glide = 1.0 - (-1.0 / (g.glide_s.max(0.001) * sr)).exp();
        let gain_coef = self.gain_coef;

        // Solo: if anything is soloed, only soloed harmonies play
        let any_solo = self.fixed_settings.iter().any(|v| v.active && v.solo) || self.note_settings.solo;

        let mut harmony = [0.0f32; 2];
        for i in 0..MAX_VOICES {
            let v = self.fixed_eff[i];
            let active = self.fixed_settings[i].active;
            let chain = &mut self.fixed[i];
            if !active {
                // A removed harmony fades out; once silent its delay line is cleared so
                // nothing stale plays when it comes back
                if chain.gains[0].abs().max(chain.gains[1].abs()) < 1e-5 {
                    if !chain.cleared {
                        chain.clear_delay();
                    }
                    continue;
                }
            }
            chain.cleared = false;
            let base = v.flatten.then_some(v.flat_note as f32);
            let (shift, r) = Self::shift(&track, base, &v, &g, chain, glide, sr);
            let y = chain.shifter.process_shift(&self.analysis, shift, Self::formant(r, v.formant, &g));
            let y = chain.effects(y, &v, sr);
            let (l, rg) = Self::pan_gains(v.pan, g.spread);
            let on = if active && v.on && (!any_solo || v.solo) { v.gain() } else { 0.0 };
            let [gl, gr] = chain.gains_to([on * l, on * rg], gain_coef);
            harmony[0] += y * gl;
            harmony[1] += y * gr;
        }
        let audible = self.note_settings.on && (!any_solo || self.note_settings.solo);
        for slot in self.slots.iter_mut() {
            let nv = slot.eff;
            if slot.env.is_idle() {
                // After the note, the delay keeps running until its echoes have died away
                if slot.tail_s <= 0.0 {
                    continue;
                }
                slot.tail_s -= 1.0 / sr;
            } else {
                slot.tail_s = Self::tail_time(&nv);
            }
            let env = slot.env.next(&g.adsr, sr, 1.0);
            // The envelope goes before the delay, so the delay line only ever holds what was
            // heard: echoes ring on after the note, and a reused slot has nothing stale in it
            let y = match slot.note {
                Some(note) if !slot.env.is_idle() || env > 0.0 => {
                    let (shift, r) = Self::shift(&track, Some(note as f32), &nv, &g, &mut slot.chain, glide, sr);
                    slot.chain.shifter.process_shift(&self.analysis, shift, Self::formant(r, nv.formant, &g)) * env
                }
                _ => 0.0,
            };
            let y = slot.chain.effects(y, &nv, sr);
            let (l, rg) = Self::pan_gains(nv.pan, g.spread);
            // Level, pan and velocity (which changes when a releasing slot is taken by a new
            // note) go through the smoother
            let gain = if audible { nv.gain() * slot.velocity } else { 0.0 };
            let [gl, gr] = slot.chain.gains_to([gain * l, gain * rg], gain_coef);
            harmony[0] += y * gl;
            harmony[1] += y * gr;
        }

        // Source: pitch corrected, or the input delayed to line up with the harmonies
        let len = self.dry[0].len();
        let read = (self.dry_pos + 1) % len;
        let dry = [self.dry[0][read], self.dry[1][read]];
        self.dry[0][self.dry_pos] = x[0];
        self.dry[1][self.dry_pos] = x[1];
        self.dry_pos = read;
        // Corrected sources always come from the shifter (at its own pitch while unvoiced), so
        // voicing changes don't switch between two signals
        let source = match g.correction {
            Correction::Off => dry,
            mode => {
                let (shift, r) = if !track.voiced {
                    self.source.note = None;
                    (Shift::Ratio(1.0), 1.0)
                } else {
                    let c = track.center;
                    let target = match mode {
                        Correction::Notes => {
                            // Nearest sounding note, if any
                            let nearest = (0..128).filter(|n| self.triggered[*n]).min_by(|a, b| (*a as f32 - c).abs().total_cmp(&(*b as f32 - c).abs()));
                            nearest.map_or(c, |n| n as f32)
                        }
                        _ => self.source.hold(c, g.scale.as_ref(), 1.0 / sr),
                    };
                    let speed = if mode == Correction::Hard { 0.004 } else { 0.06 };
                    let coef = 1.0 - (-1.0 / (speed * sr)).exp();
                    let t = self.source.glide_to(target, coef);
                    if mode == Correction::Hard {
                        (Shift::Period(midi_to_period(t, sr)), 2f32.powf((t - track.pitch) / 12.0))
                    } else {
                        let r = 2f32.powf((t - c) / 12.0);
                        (Shift::Ratio(r), r)
                    }
                };
                let y = self.source.shifter.process_shift(&self.analysis, shift, r.powf(1.0 - g.correct_formant));
                [y, y]
            }
        };
        [(source[0] * g.source + harmony[0] * g.harmony) * g.output, (source[1] * g.source + harmony[1] * g.harmony) * g.output]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SR: f32 = 48_000.0;

    fn tone(f: f32, t: f32) -> f32 {
        (1..8).map(|k| (std::f32::consts::TAU * f * k as f32 * t).sin() / k as f32).sum::<f32>() * 0.2
    }

    /// Pitch of the harmony output (source muted).
    fn harmony_pitch(e: &mut Engine, f: f32) -> f32 {
        let mut yin = Yin::new(SR, 60.0, 2000.0);
        let mut last = 0.0;
        for i in 0..SR as usize {
            let y = e.process([tone(f, i as f32 / SR); 2]);
            if i > SR as usize / 2 {
                if let Some(d) = yin.push(y[0]) {
                    last = d.freq.unwrap_or(0.0);
                }
            }
        }
        last
    }

    fn engine_with(fixed: VoiceSettings, globals: Globals) -> Engine {
        let mut e = Engine::new(SR, 40);
        let mut voices = [VoiceSettings::default(); MAX_VOICES];
        voices[0] = fixed;
        e.set(&Globals { source: 0.0, ..globals }, &voices, &VoiceSettings::default());
        e
    }

    #[test]
    fn fixed_interval_harmony() {
        // A fifth (7 semitones) above A3 (220 Hz), chromatic
        let mut e = engine_with(VoiceSettings { active: true, pitch: 7.0, correct: false, ..VoiceSettings::default() }, Globals::default());
        let got = harmony_pitch(&mut e, 220.0);
        let want = 220.0 * 2f32.powf(7.0 / 12.0);
        assert!((got / want - 1.0).abs() < 0.01, "{got} vs {want}");
    }

    #[test]
    fn diatonic_third_in_key() {
        // In C major, a third above E (MIDI 64) is G (67): a minor third
        let c_major = Scale::preset(0, 0);
        let mut e = engine_with(VoiceSettings { active: true, pitch: 3.0, correct: true, ..VoiceSettings::default() }, Globals { scale: Some(c_major), ..Globals::default() });
        let got = harmony_pitch(&mut e, 329.63);
        assert!((got / 392.0 - 1.0).abs() < 0.01, "{got}");
    }

    #[test]
    fn a_harmony_in_key_holds_its_note_when_the_voice_sits_between_notes() {
        // The voice hovers a quarter tone above C (MIDI 60.5) with vibrato, drift and jitter, so
        // a third above lands between E and F, both in C major. The harmony keeps one note
        // (with the voice's vibrato on it) instead of flipping between them.
        let c_major = Scale::preset(0, 0);
        let mut e = engine_with(VoiceSettings { active: true, pitch: 4.0, correct: true, ..VoiceSettings::default() }, Globals { scale: Some(c_major), ..Globals::default() });
        let mut phase = 0.0f64;
        let mut rng = 1u32;
        let mut jitter = 0.0f32;
        let mut yin = Yin::with_hop(SR, 60.0, 2000.0, Some(480));
        let mut cents = Vec::new();
        for n in 0..(4.0 * SR) as usize {
            let t = n as f32 / SR;
            if n % 200 == 0 {
                rng ^= rng << 13;
                rng ^= rng >> 17;
                rng ^= rng << 5;
                jitter = (rng as f32 / u32::MAX as f32 - 0.5) * 0.2;
            }
            let semis = 0.5 + 0.4 * (std::f32::consts::TAU * 5.5 * t).sin() + 0.12 * (std::f32::consts::TAU * 0.4 * t).sin() + jitter;
            phase += (261.63 * 2f32.powf(semis / 12.0) / SR) as f64;
            let x = (1..8).map(|k| (std::f32::consts::TAU * (phase * k as f64).fract() as f32).sin() / k as f32).sum::<f32>() * 0.2;
            let y = e.process([x; 2]);
            if let Some(d) = yin.push(y[0]) {
                if n > SR as usize {
                    // Cents above E4
                    cents.extend(d.freq.map(|f| 1200.0 * (f / 329.63).log2()));
                }
            }
        }
        let on_f = cents.iter().filter(|c| **c > 50.0).count();
        let minority = on_f.min(cents.len() - on_f) as f32 / cents.len() as f32;
        let flips = cents.windows(2).filter(|w| (w[0] > 50.0) != (w[1] > 50.0)).count();
        assert!(minority < 0.02 && flips <= 1, "{flips} flips, {:.0} % on the other note", minority * 100.0);
    }

    #[test]
    #[ignore]
    fn cpu_report() {
        // Four harmonies in key and Hard correction, default Min Note
        let mut e = Engine::new(SR, Globals::default().min_note);
        let mut voices = [VoiceSettings::default(); MAX_VOICES];
        for (i, p) in [3.0, 5.0, -4.0, 7.0].into_iter().enumerate() {
            voices[i] = VoiceSettings { active: true, pitch: p, correct: true, ..VoiceSettings::default() };
        }
        e.set(&Globals { scale: Some(Scale::preset(0, 0)), correction: Correction::Hard, ..Globals::default() }, &voices, &VoiceSettings::default());
        let n = 48_000 * 10;
        let t = std::time::Instant::now();
        let mut acc = 0.0;
        for i in 0..n {
            acc += e.process([tone(220.0, i as f32 / SR); 2])[0];
        }
        println!("{:.2}% of a core ({acc})", t.elapsed().as_secs_f64() / 10.0 * 100.0);
    }

    #[test]
    fn midi_note_plays_its_pitch() {
        let mut e = Engine::new(SR, 40);
        let voices = [VoiceSettings::default(); MAX_VOICES];
        e.note_on(64, 1.0); // E (329.6 Hz) from a voice at A3
        e.set(&Globals { source: 0.0, ..Globals::default() }, &voices, &VoiceSettings { active: true, ..VoiceSettings::default() });
        let got = harmony_pitch(&mut e, 220.0);
        assert!((got / 329.63 - 1.0).abs() < 0.01, "{got}");
        assert_eq!(e.triggered_notes(), 1u128 << 64);
    }

    #[test]
    fn generated_notes_trigger_chords() {
        let mut e = Engine::new(SR, 31);
        let voices = [VoiceSettings::default(); MAX_VOICES];
        let g = Globals { scale: Some(Scale::preset(0, 0)), generate: true, chord_map: 13, tolerance_s: 0.05, ..Globals::default() };
        let mut saw_detection = false;
        let mut saw_chord = false;
        // E3 sung for a second (block-wise settings, as in the plugin)
        for block in 0..(SR as usize / 64) {
            e.set(&g, &voices, &VoiceSettings::default());
            for i in 0..64 {
                let t = (block * 64 + i) as f32 / SR;
                e.process([tone(164.81, t); 2]);
            }
            saw_detection |= e.detected().is_some_and(|d| (d - 52.0).abs() < 0.3);
            saw_chord |= e.triggered_notes() == (1u128 << 52) | (1u128 << 55) | (1u128 << 59);
        }
        assert!(saw_detection, "detected {:?}", e.detected());
        assert!(saw_chord, "triggered {:b}", e.triggered_notes());
    }

    #[test]
    fn sequencer_moves_the_pitch_in_semitones() {
        use crate::modulation::{LfoSettings, Slot};
        use crate::params::LfoKind;
        // A sequencer holding +7 on M1, at 100 % on the harmony's pitch: a fifth above
        let mut v = VoiceSettings { active: true, correct: false, ..VoiceSettings::default() };
        v.mods[D_PITCH][0] = Slot { source: ModSource::M1, depth: 1.0 };
        let mut e = engine_with(v, Globals::default());
        let mut seq = [7.0; crate::params::STEPS];
        seq[0] = 7.0;
        let mut ms = ModSettings::default();
        ms.lfo[0] = LfoSettings { kind: LfoKind::Seq, steps: 4, seq, smooth_s: 0.001, ..LfoSettings::default() };
        e.set_mods(&ms);
        let got = harmony_pitch(&mut e, 220.0);
        let want = 220.0 * 2f32.powf(7.0 / 12.0);
        assert!((got / want - 1.0).abs() < 0.01, "{got} vs {want}");
    }

    #[test]
    fn spreader_pans_chord_notes_apart() {
        use crate::modulation::Slot;
        let mut e = Engine::new(SR, 40);
        let voices = [VoiceSettings::default(); MAX_VOICES];
        let mut notes = VoiceSettings { active: true, ..VoiceSettings::default() };
        notes.mods[D_PAN][0] = Slot { source: ModSource::Sp, depth: 1.0 };
        e.note_on(60, 1.0);
        e.note_on(64, 1.0);
        e.note_on(67, 1.0);
        e.set(&Globals::default(), &voices, &notes);
        for i in 0..256 {
            e.process([tone(220.0, i as f32 / SR); 2]);
        }
        let mut pans: Vec<f32> = e.note_views().iter().filter(|v| v.note.is_some()).map(|v| v.pan).collect();
        pans.sort_by(f32::total_cmp);
        // Outward: the first note in the middle, the next ones pushed to either side
        assert_eq!(pans.len(), 3);
        assert!(pans[0] < -0.9 && pans[1].abs() < 0.01 && pans[2] > 0.9, "{pans:?}");
    }

    #[test]
    fn chord_map_fills_voices_left_by_fixed_harmonies() {
        let mut e = Engine::new(SR, 40);
        let mut voices = [VoiceSettings::default(); MAX_VOICES];
        for v in voices.iter_mut().take(6) {
            v.active = true;
        }
        e.note_on(60, 1.0);
        // 1-3-5-8 wants four notes but only two voices are free
        e.set(&Globals { scale: Some(Scale::preset(0, 0)), chord_map: 14, ..Globals::default() }, &voices, &VoiceSettings::default());
        assert_eq!(e.triggered_notes().count_ones(), 2);
    }
}
