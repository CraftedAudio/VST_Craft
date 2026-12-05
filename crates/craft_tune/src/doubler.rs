//! The doubler: a second take of a voice, made from the voice itself (and in a pair, a third),
//! for double tracking.
//!
//! The voice is analyzed once (YIN every 3 ms, the [`PitchTracker`] and a PSOLA [`Analysis`],
//! set up for the chosen vocal range); each double is a PSOLA [`Voice`] reading those grains. A
//! double differs from the voice the way a second take does:
//! - **pitch**: an offset drawn again on every note and phrase and glided onto, as a singer
//!   finds the note, plus a slow drift;
//! - **timing**: early or late, drawn again at every word (whenever the voice stops being
//!   voiced). The delay only moves quickly while the double is unvoiced; under a sung note it
//!   creeps, so the note doesn't bend;
//! - **vibrato**: the voice's own vibrato (its pitch around the note's center), deepened or
//!   flattened;
//! - **timbre**: formants moved down (a longer vocal tract) or up, by the spectral formant
//!   shifter;
//! - **interval**: unison, or an octave down or up (PSOLA keeps the formants where they are).
//!
//! A made-up double's S and T sounds are a delayed copy of the voice's, which gives it away;
//! the sibilance tamer ducks the doubles while the voice is sibilant. Low and high cut filters
//! tuck the doubles behind the voice.
//!
//! Latency: in High Quality the analysis looks far enough ahead for clean grains at the range's
//! lowest note, plus [`EARLY_MAX_S`] so a double can come in before the voice. Low Latency looks
//! a couple of milliseconds ahead, and the doubles only come in late. Every range and mode is
//! allocated up front; switching fades out, swaps and fades back in.

use crate::choir::Rng;
use crate::detect::VocalRange;
use crate::notes::{hz_to_midi, midi_to_hz};
use craft_dsp::filter::Svf;
use craft_dsp::pitch::Yin;
use craft_dsp::pitch_track::PitchTracker;
use craft_dsp::psola::{latency_with, Analysis, FormantShifter, Shift, Voice};
use std::f32::consts::{FRAC_1_SQRT_2, FRAC_PI_4, SQRT_2};

pub const MAX_DOUBLES: usize = 2;
/// The vocal ranges on offer.
pub const RANGES: [VocalRange; 4] = [VocalRange::Soprano, VocalRange::AltoTenor, VocalRange::BaritoneBass, VocalRange::Instrument];

const HOP_S: f32 = 0.003;
/// At 100 %: a double's pitch offset and drift (cents).
pub const PITCH_MAX_CENTS: f32 = 25.0;
const DRIFT_MAX_CENTS: f32 = 6.0;
/// At 100 %: the earliest and latest a double comes in (seconds).
pub const EARLY_MAX_S: f32 = 0.015;
pub const LATE_MAX_S: f32 = 0.035;
/// At ±100 %: how far the formants move (octaves; about 19 %).
pub const TIMBRE_MAX_OCT: f32 = 0.25;
/// The lowest formant factor timbre reaches (a little below 2^-0.25).
const FORMANT_LOW: f32 = 0.83;
/// At +100 %: the double's vibrato depth relative to the voice's.
pub const VIBRATO_MAX: f32 = 2.5;
/// Pitch further from the note's center than this (semitones) is a slide, not vibrato.
const VIB_REACH: f32 = 1.2;
/// Low Latency look-ahead at 48 kHz (samples).
const LOW_LATENCY_48K: f32 = 112.0;
const SWITCH_FADE_S: f32 = 0.008;
/// A gap this long starts a new phrase.
const PHRASE_GAP_S: f32 = 0.1;
/// A pitch move this large (semitones) is a new note.
const NOTE_MOVE: f32 = 0.75;
/// Sibilance: the band listened to, the most it cuts (dB) and how early the cut comes in.
const SIB_HZ: f32 = 4500.0;
pub const SIB_MAX_CUT_DB: f32 = 30.0;
const SIB_LEAD_S: f32 = 0.002;
/// How fast a double's delay may move (samples per sample) under a sung note, and otherwise.
const CREEP_VOICED: f32 = 0.0025;
const CREEP_UNVOICED: f32 = 0.25;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Interval {
    #[default]
    Unison,
    OctaveDown,
    OctaveUp,
}

impl Interval {
    pub fn ratio(self) -> f32 {
        match self {
            Interval::Unison => 1.0,
            Interval::OctaveDown => 0.5,
            Interval::OctaveUp => 2.0,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DoublerSettings {
    pub range: VocalRange,
    pub low_latency: bool,
    /// Doubles heard: 1, or 2 (a pair, panned as mirror images). 0 runs none (bypass).
    pub doubles: usize,
    /// Variation amounts, 0..1.
    pub pitch: f32,
    pub timing: f32,
    /// -1 (shorter vocal tract, higher formants) .. 1 (longer, lower).
    pub timbre: f32,
    /// -1 (no vibrato) .. 0 (the voice's own) .. 1 ([`VIBRATO_MAX`] times as deep).
    pub vibrato: f32,
    pub intervals: [Interval; MAX_DOUBLES],
    /// Sibilance tamer amount, 0..1.
    pub sibilance: f32,
    /// Filters on the doubles (Hz): 20 or less, and 20 kHz or more, are off.
    pub low_cut_hz: f32,
    pub high_cut_hz: f32,
    /// Linear gains.
    pub original_level: f32,
    pub double_levels: [f32; MAX_DOUBLES],
    /// -1 (left) .. 1 (right). In a pair the second double is at `-double_pan`.
    pub original_pan: f32,
    pub double_pan: f32,
    /// Two output channels (otherwise the pans are off).
    pub stereo: bool,
}

impl Default for DoublerSettings {
    fn default() -> Self {
        Self {
            range: VocalRange::AltoTenor,
            low_latency: false,
            doubles: 1,
            pitch: 0.3,
            timing: 0.3,
            timbre: 0.0,
            vibrato: 0.0,
            intervals: [Interval::Unison; MAX_DOUBLES],
            sibilance: 0.5,
            low_cut_hz: 20.0,
            high_cut_hz: 20_000.0,
            original_level: 1.0,
            double_levels: [FRAC_1_SQRT_2; MAX_DOUBLES],
            original_pan: 0.0,
            double_pan: 0.0,
            stereo: true,
        }
    }
}

/// What the display shows, once per hop.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Frame {
    /// The voice's pitch (MIDI), when it sings.
    pub pitch: Option<f32>,
    /// Each double's pitch against the voice (cents), the interval left out.
    pub cents: [f32; MAX_DOUBLES],
    /// Each double's timing against the voice (ms; positive is late).
    pub timing_ms: [f32; MAX_DOUBLES],
    /// The sibilance tamer's cut now (dB, 0 or negative).
    pub duck_db: f32,
    pub live: [bool; MAX_DOUBLES],
}

/// One range and latency mode: its detector, analysis and a voice per double.
struct Slot {
    yin: Yin,
    analysis: Analysis,
    voices: [Voice; MAX_DOUBLES],
    /// Extra delay on everything, so a double can be early (samples).
    headroom: usize,
}

impl Slot {
    fn new(sr: f32, range: VocalRange, low: bool, hop: usize) -> Self {
        let (lo, hi) = range.hz();
        let max_period = max_period(range, sr);
        let latency = if low { (LOW_LATENCY_48K * sr / 48_000.0).round() as usize } else { latency_with(max_period, FORMANT_LOW) };
        let analysis = Analysis::with_latency(sr, max_period, latency, FORMANT_LOW);
        let voices = std::array::from_fn(|_| Voice::new(&analysis));
        let headroom = if low { 0 } else { (EARLY_MAX_S * sr).round() as usize };
        Self { yin: Yin::with_hop(sr, lo * 0.95, hi * 1.05, Some(hop)), analysis, voices, headroom }
    }

    fn latency(&self) -> usize {
        self.analysis.latency() + self.headroom
    }

    fn reset(&mut self) {
        self.yin.reset();
        self.analysis.reset();
        for v in &mut self.voices {
            v.reset();
        }
    }
}

fn max_period(range: VocalRange, sr: f32) -> f32 {
    sr / range.hz().0 * 1.05
}

fn slot_index(range: VocalRange, low: bool) -> usize {
    let r = RANGES.iter().position(|&x| x == range).unwrap_or(match range {
        VocalRange::BassInstrument => 2,
        _ => 1,
    });
    r * 2 + low as usize
}

/// Equal-power pan with the center at unity: (left, right) gains.
fn pan(p: f32) -> [f32; 2] {
    let a = (p.clamp(-1.0, 1.0) + 1.0) * FRAC_PI_4;
    [SQRT_2 * a.cos(), SQRT_2 * a.sin()]
}

/// One double.
struct Take {
    /// Tends sharp (> 0) or flat, and late (> 0) or early, -1..1.
    pitch_bias: f32,
    timing_bias: f32,
    offset_goal: f32,
    offset: f32,
    drift: f32,
    drift_goal: f32,
    drift_left_s: f32,
    /// This word's timing (-1 early .. 1 late), and the delay (samples) it aims at and is at.
    timing_draw: f32,
    delay_goal: f32,
    delay: f32,
    line: Vec<f32>,
    /// Whether the voice sang at each sample of `line`.
    voiced_line: Vec<bool>,
    ratio: f32,
    formant: f32,
    /// The variation now (cents), for the display.
    cents: f32,
    gain: [f32; 2],
    goal: [f32; 2],
    hp: Svf,
    lp: Svf,
    live: bool,
}

impl Take {
    fn new(line_len: usize, pitch_bias: f32, timing_bias: f32) -> Self {
        Self {
            pitch_bias,
            timing_bias,
            offset_goal: pitch_bias,
            offset: pitch_bias,
            drift: 0.0,
            drift_goal: 0.0,
            drift_left_s: 0.0,
            timing_draw: timing_bias,
            delay_goal: 0.0,
            delay: 0.0,
            line: vec![0.0; line_len],
            voiced_line: vec![false; line_len],
            ratio: 1.0,
            formant: 1.0,
            cents: 0.0,
            gain: [0.0; 2],
            goal: [0.0; 2],
            hp: Svf::default(),
            lp: Svf::default(),
            live: false,
        }
    }
}

pub struct Doubler {
    sr: f32,
    slots: Vec<Slot>,
    active: usize,
    wanted: usize,
    switch_gain: f32,
    tracker: PitchTracker,
    formants: FormantShifter,
    takes: [Take; MAX_DOUBLES],
    /// The voice, delayed by the latency (two channels).
    dry: [Vec<f32>; 2],
    dry_pos: usize,
    dry_mask: usize,
    /// Sibilance: the band filter, its and the whole voice's power, the gain ring (the gain
    /// for each input sample, read when that sample is output) and the smoothed gain.
    sib_hp: Svf,
    sib_hf: f32,
    sib_all: f32,
    sib_gain: f32,
    sib_ring: Vec<f32>,
    sib_mask: usize,
    duck: f32,
    settings: DoublerSettings,
    rng: Rng,
    t: u64,
    hop: usize,
    hop_pos: usize,
    hops: u64,
    voiced: bool,
    silent_s: f32,
    last_center: f32,
    /// The voice's smoothed gains: mid to left, mid to right, side; and the goals.
    orig: [f32; 3],
    orig_goal: [f32; 3],
    line_pos: usize,
    line_mask: usize,
    filters: (f32, f32),
    frame: Frame,
}

impl Doubler {
    pub fn new(sr: f32) -> Self {
        let hop = (HOP_S * sr).round().max(1.0) as usize;
        let slots: Vec<Slot> = RANGES.iter().flat_map(|&r| [Slot::new(sr, r, false, hop), Slot::new(sr, r, true, hop)]).collect();
        let longest = slots.iter().map(|s| s.latency()).max().unwrap_or(1);
        let dry_len = (longest + 2).next_power_of_two();
        let line_len = (((EARLY_MAX_S + LATE_MAX_S) * sr) as usize + (EARLY_MAX_S * sr) as usize + 8).next_power_of_two();
        let longest_period = RANGES.iter().map(|&r| max_period(r, sr)).fold(0.0, f32::max);
        let settings = DoublerSettings::default();
        let active = slot_index(settings.range, settings.low_latency);
        let mut d = Self {
            sr,
            slots,
            active,
            wanted: active,
            switch_gain: 1.0,
            tracker: PitchTracker::new(hop as f32 / sr),
            formants: FormantShifter::new(sr, longest_period),
            // The first double tends sharp and a little late, the second flat and early
            takes: [Take::new(line_len, 0.4, 0.35), Take::new(line_len, -0.4, -0.2)],
            dry: [vec![0.0; dry_len], vec![0.0; dry_len]],
            dry_pos: 0,
            dry_mask: dry_len - 1,
            sib_hp: Svf::new(SIB_HZ, FRAC_1_SQRT_2, sr),
            sib_hf: 0.0,
            sib_all: 0.0,
            sib_gain: 1.0,
            sib_ring: vec![1.0; dry_len],
            sib_mask: dry_len - 1,
            duck: 1.0,
            settings,
            rng: Rng::new(0x7a3d_e5c1),
            t: 0,
            hop,
            hop_pos: 0,
            hops: 0,
            voiced: false,
            silent_s: 1.0,
            last_center: 0.0,
            orig: [1.0, 1.0, 1.0],
            orig_goal: [1.0, 1.0, 1.0],
            line_pos: 0,
            line_mask: line_len - 1,
            filters: (0.0, 0.0),
            frame: Frame::default(),
        };
        d.set(&settings);
        d.reset();
        d
    }

    /// The delay from input to output now (samples). The voice comes out delayed by the same,
    /// so it stays aligned with the doubles. It changes once a range or mode switch has faded
    /// through.
    pub fn latency(&self) -> usize {
        self.slots[self.active].latency()
    }

    /// The latency a set of settings will have (samples).
    pub fn latency_for(&self, s: &DoublerSettings) -> usize {
        self.slots[slot_index(s.range, s.low_latency)].latency()
    }

    pub fn reset(&mut self) {
        self.active = self.wanted;
        self.switch_gain = 1.0;
        for s in &mut self.slots {
            s.reset();
        }
        for d in &mut self.dry {
            d.fill(0.0);
        }
        self.sib_ring.fill(1.0);
        self.sib_hp.reset();
        self.sib_hf = 0.0;
        self.sib_all = 0.0;
        self.sib_gain = 1.0;
        self.duck = 1.0;
        self.rng = Rng::new(0x7a3d_e5c1);
        self.restart();
        self.orig = self.orig_goal;
        for tk in &mut self.takes {
            tk.gain = tk.goal;
            tk.delay = tk.delay_goal;
        }
    }

    /// Clears the analysis-side state (on reset and after a switch).
    fn restart(&mut self) {
        self.tracker.reset();
        self.t = 0;
        self.hop_pos = 0;
        self.voiced = false;
        self.silent_s = 1.0;
        let n = self.settings.doubles;
        for (i, tk) in self.takes.iter_mut().enumerate() {
            tk.line.fill(0.0);
            tk.voiced_line.fill(false);
            tk.offset_goal = tk.pitch_bias;
            tk.offset = tk.pitch_bias;
            tk.drift = 0.0;
            tk.drift_goal = 0.0;
            tk.drift_left_s = 0.3 + 0.2 * i as f32;
            tk.timing_draw = tk.timing_bias;
            tk.hp.reset();
            tk.lp.reset();
            tk.live = i < n;
            tk.gain = [0.0; 2];
        }
        self.update_targets();
        for tk in &mut self.takes {
            tk.delay = tk.delay_goal;
        }
    }

    pub fn set(&mut self, s: &DoublerSettings) {
        self.settings = *s;
        self.settings.doubles = s.doubles.min(MAX_DOUBLES);
        self.wanted = slot_index(s.range, s.low_latency);
        let (lo, hi) = (s.low_cut_hz, s.high_cut_hz);
        if (lo, hi) != self.filters {
            self.filters = (lo, hi);
            for tk in &mut self.takes {
                tk.hp.set(lo.max(20.0), FRAC_1_SQRT_2, self.sr);
                tk.lp.set(hi.min(20_000.0), FRAC_1_SQRT_2, self.sr);
            }
        }
    }

    /// The display's latest frame, and how many hops have been run (a new count, a new frame).
    pub fn frame(&self) -> Frame {
        self.frame
    }

    pub fn hops(&self) -> u64 {
        self.hops
    }

    /// The gains and delays the doubles and the voice are heading for.
    fn update_targets(&mut self) {
        let s = self.settings;
        let headroom = self.slots[self.active].headroom as f32;
        let low = self.slots[self.active].headroom == 0;
        for (i, tk) in self.takes.iter_mut().enumerate() {
            let on = i < s.doubles;
            let level = if on { s.double_levels[i] } else { 0.0 };
            let p = if i == 0 { s.double_pan } else { -s.double_pan };
            tk.goal = if s.stereo { pan(p).map(|g| g * level) } else { [level, 0.0] };
            if on {
                tk.live = true;
            }
            // Early draws only reach before the voice when there's headroom; in Low Latency
            // the whole spread moves later
            let v = tk.timing_draw;
            let secs = s.timing * if v < 0.0 { v * EARLY_MAX_S } else { v * LATE_MAX_S } + if low { s.timing * EARLY_MAX_S } else { 0.0 };
            tk.delay_goal = (headroom + secs * self.sr).max(0.0);
        }
        let l = s.original_level;
        self.orig_goal = if s.stereo {
            let [gl, gr] = pan(s.original_pan);
            [gl * l, gr * l, (1.0 - s.original_pan.abs()) * l]
        } else {
            [l, l, l]
        };
    }

    /// One hop: phrases, words and notes, and each double's pitch and timbre.
    fn hop_step(&mut self) {
        let dt = self.hop as f32 / self.sr;
        let s = self.settings;
        let lat = self.slots[self.active].analysis.latency();
        let track = self.tracker.at(self.t.saturating_sub(lat as u64));
        let voiced = track.voiced;
        let new_phrase = voiced && !self.voiced && self.silent_s >= PHRASE_GAP_S;
        let new_note = voiced && self.voiced && (track.center - self.last_center).abs() > NOTE_MOVE;
        let word_end = !voiced && self.voiced;
        if voiced {
            self.silent_s = 0.0;
            if new_phrase || new_note || !self.voiced {
                self.last_center = track.center;
            }
        } else {
            self.silent_s += dt;
        }
        self.voiced = voiced;
        let a = |tau: f32| 1.0 - (-dt / tau).exp();
        let (glide, drift_glide) = (a(0.06), a(0.4));
        let vib_k = if s.vibrato >= 0.0 { 1.0 + (VIBRATO_MAX - 1.0) * s.vibrato.min(1.0) } else { 1.0 + s.vibrato.max(-1.0) };
        let dev = if voiced { (track.pitch - track.center).clamp(-VIB_REACH, VIB_REACH) } else { 0.0 };
        for i in 0..MAX_DOUBLES {
            let tk = &mut self.takes[i];
            if !tk.live {
                continue;
            }
            if new_phrase {
                tk.offset_goal = 0.35 * tk.pitch_bias + 0.65 * self.rng.signed();
                // A singer finds the first note from a little above or below
                tk.offset = tk.offset_goal + 0.5 * self.rng.signed();
                tk.drift_left_s = 0.0;
            } else if new_note {
                tk.offset_goal = 0.35 * tk.pitch_bias + 0.65 * self.rng.signed();
            }
            if word_end {
                tk.timing_draw = (0.3 * tk.timing_bias + 0.7 * self.rng.signed()).clamp(-1.0, 1.0);
            }
            tk.offset += (tk.offset_goal - tk.offset) * glide;
            tk.drift_left_s -= dt;
            if tk.drift_left_s <= 0.0 {
                tk.drift_goal = self.rng.signed();
                tk.drift_left_s = 0.5 + self.rng.unit();
            }
            tk.drift += (tk.drift_goal - tk.drift) * drift_glide;
            let cents = s.pitch * (PITCH_MAX_CENTS * tk.offset + DRIFT_MAX_CENTS * tk.drift) + (vib_k - 1.0) * dev * 100.0;
            tk.cents = cents;
            tk.ratio = (cents / 1200.0).exp2() * s.intervals[i].ratio();
            tk.formant = (-s.timbre.clamp(-1.0, 1.0) * TIMBRE_MAX_OCT).exp2();
        }
        self.update_targets();
        self.hops += 1;
        let headroom = self.slots[self.active].headroom as f32;
        self.frame = Frame {
            pitch: track.pitch(),
            cents: std::array::from_fn(|i| self.takes[i].cents),
            timing_ms: std::array::from_fn(|i| (self.takes[i].delay - headroom) / self.sr * 1000.0),
            duck_db: 20.0 * self.duck.max(1e-6).log10(),
            live: std::array::from_fn(|i| i < s.doubles),
        };
    }

    /// Swaps to the wanted range and mode (the output has faded out).
    fn swap(&mut self) {
        self.active = self.wanted;
        self.slots[self.active].reset();
        self.restart();
    }

    /// One sample: `io` holds the input channels (the mono sum is doubled); writes the output
    /// channels back.
    #[inline]
    pub fn process(&mut self, io: &mut [f32; 2], channels: usize) {
        let sr = self.sr;
        let s = self.settings;
        let fade = 1.0 / (SWITCH_FADE_S * sr);
        if self.wanted != self.active {
            self.switch_gain -= fade;
            if self.switch_gain <= 0.0 {
                self.switch_gain = 0.0;
                self.swap();
            }
        } else {
            self.switch_gain = (self.switch_gain + fade).min(1.0);
        }
        let in_r = if channels >= 2 { io[1] } else { io[0] };
        let mono = 0.5 * (io[0] + in_r);
        self.t += 1;

        // Detection and analysis
        let slot = &mut self.slots[self.active];
        if let Some(d) = slot.yin.push(mono) {
            let followed = self.tracker.latest().pitch();
            let raw = d.freq.or(d.candidate).map(|f| hz_to_midi(f, 440.0)).filter(|m| d.freq.is_some() || followed.is_some_and(|p| (m - p).abs() < 4.0));
            // How far back the reading describes (see `Yin::age`)
            let age = slot.yin.age() as u64;
            self.tracker.push_detection(raw, d.clarity, self.t.saturating_sub(age));
            let period = self.tracker.shifter_pitch().map(|m| sr / midi_to_hz(m, 440.0));
            let at = slot.analysis.time().saturating_sub(age);
            slot.analysis.set_period_at(period, at);
        }
        slot.analysis.push(mono);
        let lat = slot.analysis.latency();
        let headroom = slot.headroom;

        // Sibilance, heard ahead of the doubles
        let hf = self.sib_hp.highpass(mono);
        let k_env = 1.0 - (-1.0 / (0.002 * sr)).exp();
        self.sib_hf += (hf * hf - self.sib_hf) * k_env;
        self.sib_all += (mono * mono - self.sib_all) * k_env;
        let ratio = (self.sib_hf / (self.sib_all + 1e-12)).sqrt();
        let degree = if self.sib_all > 1e-7 { ((ratio - 0.35) / 0.3).clamp(0.0, 1.0) } else { 0.0 };
        let target = 10f32.powf(-SIB_MAX_CUT_DB * s.sibilance * degree / 20.0);
        let k = if target < self.sib_gain { 1.0 - (-1.0 / (0.001 * sr)).exp() } else { 1.0 - (-1.0 / (0.04 * sr)).exp() };
        self.sib_gain += (target - self.sib_gain) * k;
        let pos = self.t as usize & self.sib_mask;
        self.sib_ring[pos] = self.sib_gain;
        let back = lat.saturating_sub((SIB_LEAD_S * sr) as usize);
        self.duck = self.sib_ring[(pos + self.sib_ring.len() - back) & self.sib_mask];

        self.hop_pos += 1;
        if self.hop_pos >= self.hop {
            self.hop_pos = 0;
            self.hop_step();
        }

        // The voice, delayed to line up with the doubles
        self.dry_pos = (self.dry_pos + 1) & self.dry_mask;
        self.dry[0][self.dry_pos] = io[0];
        self.dry[1][self.dry_pos] = in_r;
        let total = lat + headroom;
        let rd = (self.dry_pos + self.dry[0].len() - total) & self.dry_mask;
        let (dry_l, dry_r) = (self.dry[0][rd], self.dry[1][rd]);

        // The doubles
        let k_gain = 1.0 - (-1.0 / (0.03 * sr)).exp();
        self.line_pos = (self.line_pos + 1) & self.line_mask;
        let lpos = self.line_pos;
        let len = self.line_mask + 1;
        let (low_on, high_on) = (s.low_cut_hz > 20.5, s.high_cut_hz < 19_999.0);
        let mut out = [0.0f32; 2];
        let slot = &mut self.slots[self.active];
        for i in 0..MAX_DOUBLES {
            let tk = &mut self.takes[i];
            if !tk.live {
                continue;
            }
            let y = slot.voices[i].process_shift_with(&slot.analysis, Shift::Ratio(tk.ratio), tk.formant, &mut self.formants) * self.duck;
            tk.line[lpos] = y;
            tk.voiced_line[lpos] = self.voiced;
            // The delay moves quickly only where the double isn't singing
            let at = (lpos + len - tk.delay as usize) & self.line_mask;
            let creep = if tk.voiced_line[at] { CREEP_VOICED } else { CREEP_UNVOICED };
            tk.delay += (tk.delay_goal - tk.delay).clamp(-creep, creep);
            let d = tk.delay.clamp(1.0, (len - 4) as f32);
            let di = d.floor() as usize;
            let f = d - di as f32;
            let at = |k: usize| tk.line[(lpos + len * 2 - di - k + 1) & self.line_mask];
            // 4-point Hermite between line[di] and line[di + 1]
            let (xm1, x0, x1, x2) = (at(0), at(1), at(2), at(3));
            let c1 = 0.5 * (x1 - xm1);
            let c2 = xm1 - 2.5 * x0 + 2.0 * x1 - 0.5 * x2;
            let c3 = 0.5 * (x2 - xm1) + 1.5 * (x0 - x1);
            let mut x = ((c3 * f + c2) * f + c1) * f + x0;
            if low_on {
                x = tk.hp.highpass(x);
            }
            if high_on {
                x = tk.lp.lowpass(x);
            }
            let mut quiet = true;
            for ((g, &goal), o) in tk.gain.iter_mut().zip(&tk.goal).zip(out.iter_mut()) {
                *g += (goal - *g) * k_gain;
                *o += x * *g;
                quiet &= g.abs() < 1e-5 && goal == 0.0;
            }
            if quiet && i >= s.doubles {
                // Faded out: stop running it
                tk.live = false;
                tk.gain = [0.0; 2];
                tk.line.fill(0.0);
                tk.voiced_line.fill(false);
            }
        }

        for c in 0..3 {
            self.orig[c] += (self.orig_goal[c] - self.orig[c]) * k_gain;
        }
        let g = self.switch_gain;
        if s.stereo {
            let (m, side) = (0.5 * (dry_l + dry_r), 0.5 * (dry_l - dry_r));
            io[0] = (self.orig[0] * m + self.orig[2] * side + out[0]) * g;
            io[1] = (self.orig[1] * m - self.orig[2] * side + out[1]) * g;
        } else {
            io[0] = (self.orig[0] * 0.5 * (dry_l + dry_r) + out[0]) * g;
            io[1] = io[0];
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SR: f32 = 48_000.0;

    /// A sung note at `f` with a vibrato of `cents` (peak) at 5.5 Hz.
    fn sung(f: f32, t: f32, cents: f32) -> f32 {
        use std::f32::consts::TAU;
        let depth = (cents / 1200.0) * std::f32::consts::LN_2;
        let phase = TAU * f * (t - depth / (TAU * 5.5) * (TAU * 5.5 * t).cos());
        (1..10).map(|k| (phase * k as f32).sin() / k as f32).sum::<f32>() * 0.15
    }

    fn run(d: &mut Doubler, seconds: f32, input: impl Fn(f32) -> f32) -> Vec<[f32; 2]> {
        (0..(seconds * SR) as usize)
            .map(|i| {
                let x = input(i as f32 / SR);
                let mut io = [x, x];
                d.process(&mut io, 2);
                io
            })
            .collect()
    }

    fn doubler(s: DoublerSettings) -> Doubler {
        let mut d = Doubler::new(SR);
        d.set(&s);
        d.reset();
        d
    }

    #[test]
    fn latency_follows_range_and_mode() {
        let d = Doubler::new(SR);
        let at = |range, low_latency| d.latency_for(&DoublerSettings { range, low_latency, ..Default::default() });
        let alto = at(VocalRange::AltoTenor, false);
        assert!(alto as f32 / SR > 0.035 && (alto as f32 / SR) < 0.06, "{alto}");
        assert!(at(VocalRange::BaritoneBass, false) > alto);
        assert!(at(VocalRange::Soprano, false) < alto);
        assert_eq!(at(VocalRange::AltoTenor, true), 112);
    }

    #[test]
    fn silence_stays_silent() {
        let mut d = doubler(DoublerSettings::default());
        assert!(run(&mut d, 0.5, |_| 0.0).iter().all(|o| o[0] == 0.0 && o[1] == 0.0));
    }

    #[test]
    fn without_doubles_the_voice_comes_out_delayed_by_the_latency() {
        for low_latency in [false, true] {
            let mut d = doubler(DoublerSettings { doubles: 0, low_latency, ..Default::default() });
            let lat = d.latency();
            let input: Vec<[f32; 2]> = (0..20_000).map(|i| [sung(220.0, i as f32 / SR, 10.0), 0.3 * sung(330.0, i as f32 / SR, 0.0)]).collect();
            let out: Vec<[f32; 2]> = input
                .iter()
                .map(|&x| {
                    let mut io = x;
                    d.process(&mut io, 2);
                    io
                })
                .collect();
            for i in lat..input.len() {
                assert!((out[i][0] - input[i - lat][0]).abs() < 1e-5, "{i}");
                assert!((out[i][1] - input[i - lat][1]).abs() < 1e-5, "{i}");
            }
        }
    }

    #[test]
    fn the_double_sings_about_as_loud_as_the_voice() {
        let mut d = doubler(DoublerSettings { original_level: 0.0, double_levels: [1.0; 2], ..Default::default() });
        let out = run(&mut d, 1.5, |t| sung(220.0, t, 10.0));
        let tail = &out[SR as usize / 2..];
        let rms = (tail.iter().map(|o| o[0] * o[0]).sum::<f32>() / tail.len() as f32).sqrt();
        // The voice's RMS is about 0.13
        assert!(rms > 0.07 && rms < 0.25, "{rms}");
    }

    #[test]
    fn pitch_variation_stays_within_its_range() {
        let mut d = doubler(DoublerSettings { pitch: 1.0, doubles: 2, ..Default::default() });
        let (mut worst, mut moved) = (0.0f32, 0.0f32);
        // Notes with gaps, so offsets are drawn again
        for n in 0..8 {
            let f = [220.0, 247.0, 262.0, 196.0][n % 4];
            let _ = run(&mut d, 0.4, |t| sung(f, t, 0.0));
            let c = d.frame().cents;
            worst = c.iter().fold(worst, |w, c| w.max(c.abs()));
            moved = moved.max((c[0] - c[1]).abs());
            let _ = run(&mut d, 0.15, |_| 0.0);
        }
        assert!(worst <= PITCH_MAX_CENTS + DRIFT_MAX_CENTS + 0.5, "{worst}");
        assert!(moved > 5.0, "the doubles should differ: {moved}");
        let mut d = doubler(DoublerSettings { pitch: 0.0, ..Default::default() });
        let _ = run(&mut d, 0.5, |t| sung(220.0, t, 0.0));
        assert!(d.frame().cents[0].abs() < 1e-3);
    }

    #[test]
    fn vibrato_deepens_or_flattens_the_voices_own() {
        let swing = |vibrato: f32| {
            let mut d = doubler(DoublerSettings { pitch: 0.0, vibrato, ..Default::default() });
            let mut m = 0.0f32;
            for i in 0..(2.0 * SR) as usize {
                let x = sung(220.0, i as f32 / SR, 30.0);
                let mut io = [x, x];
                d.process(&mut io, 2);
                if i > SR as usize / 2 && i % 64 == 0 {
                    m = m.max(d.frame().cents[0].abs());
                }
            }
            m
        };
        assert!(swing(0.0) < 1e-3);
        // Flattened: the double moves against the vibrato by about its depth
        let flat = swing(-1.0);
        assert!(flat > 15.0 && flat < 40.0, "{flat}");
        // Deepened: 1.5 times its depth more
        let deep = swing(1.0);
        assert!(deep > 30.0 && deep < 60.0, "{deep}");
    }

    #[test]
    fn timing_is_early_or_late_within_the_range() {
        for low_latency in [false, true] {
            let mut d = doubler(DoublerSettings { timing: 1.0, doubles: 2, low_latency, ..Default::default() });
            let (mut lo, mut hi) = (f32::MAX, f32::MIN);
            for _ in 0..12 {
                let _ = run(&mut d, 0.3, |t| sung(220.0, t, 0.0));
                let _ = run(&mut d, 0.12, |_| 0.0);
                for ms in d.frame().timing_ms {
                    lo = lo.min(ms);
                    hi = hi.max(ms);
                }
            }
            assert!(hi - lo > 8.0, "timing should vary: {lo}..{hi}");
            if low_latency {
                assert!(lo >= -0.01 && hi <= (EARLY_MAX_S + LATE_MAX_S) * 1000.0 + 0.1, "{lo}..{hi}");
            } else {
                assert!(lo >= -EARLY_MAX_S * 1000.0 - 0.1 && hi <= LATE_MAX_S * 1000.0 + 0.1, "{lo}..{hi}");
            }
        }
    }

    #[test]
    fn pans_place_the_voice_and_the_doubles() {
        // A double hard left, the voice hard right
        let mut d = doubler(DoublerSettings { original_pan: 1.0, double_pan: -1.0, ..Default::default() });
        let out = run(&mut d, 1.0, |t| sung(220.0, t, 0.0));
        let tail = &out[SR as usize / 2..];
        let e = |c: usize| tail.iter().map(|o| o[c] * o[c]).sum::<f32>();
        // Each side holds one of them
        assert!(e(0) > 1.0 && e(1) > 1.0);
        // Without the voice only the left sounds
        let mut d = doubler(DoublerSettings { original_level: 0.0, double_pan: -1.0, ..Default::default() });
        let out = run(&mut d, 1.0, |t| sung(220.0, t, 0.0));
        let r: f32 = out.iter().map(|o| o[1] * o[1]).sum();
        assert!(r < 1e-6, "{r}");
        // A pair: mirrored, so both sides about equal
        let mut d = doubler(DoublerSettings { original_level: 0.0, doubles: 2, double_pan: 0.8, ..Default::default() });
        let out = run(&mut d, 1.5, |t| sung(220.0, t, 0.0));
        let tail = &out[SR as usize / 2..];
        let (l, r) = (tail.iter().map(|o| o[0] * o[0]).sum::<f32>(), tail.iter().map(|o| o[1] * o[1]).sum::<f32>());
        assert!((l / r).log10().abs() < 0.15, "{l} {r}");
    }

    #[test]
    fn octaves_move_the_double_by_an_octave() {
        let mut d = doubler(DoublerSettings { pitch: 0.0, intervals: [Interval::OctaveDown, Interval::OctaveUp], doubles: 2, ..Default::default() });
        let _ = run(&mut d, 0.5, |t| sung(220.0, t, 0.0));
        assert!((d.takes[0].ratio - 0.5).abs() < 1e-4 && (d.takes[1].ratio - 2.0).abs() < 1e-4);
        // And what comes out is an octave down
        for (interval, want) in [(Interval::OctaveDown, 110.0), (Interval::Unison, 220.0)] {
            let mut d = doubler(DoublerSettings { pitch: 0.0, original_level: 0.0, double_levels: [1.0; 2], intervals: [interval; 2], ..Default::default() });
            let out = run(&mut d, 1.5, |t| sung(220.0, t, 0.0));
            let mut yin = Yin::with_hop(SR, 60.0, 600.0, Some(480));
            let found: Vec<f32> = out[SR as usize / 2..].iter().filter_map(|o| yin.push(o[0]).and_then(|d| d.freq)).collect();
            assert!(found.len() > 10);
            let mid = found[found.len() / 2];
            assert!((1200.0 * (mid / want).log2()).abs() < 20.0, "{interval:?}: {mid} Hz");
        }
    }

    #[test]
    fn the_sibilance_tamer_ducks_the_doubles_on_hiss() {
        let hiss = |sibilance: f32| {
            let mut d = doubler(DoublerSettings { sibilance, original_level: 0.0, double_levels: [1.0; 2], ..Default::default() });
            let mut r = Rng::new(3);
            let mut hp = Svf::new(6000.0, 0.7, SR);
            let out: Vec<[f32; 2]> = (0..SR as usize)
                .map(|_| {
                    let x = 0.3 * hp.highpass(r.signed());
                    let mut io = [x, x];
                    d.process(&mut io, 2);
                    io
                })
                .collect();
            out[SR as usize / 2..].iter().map(|o| o[0] * o[0]).sum::<f32>()
        };
        let (off, on) = (hiss(0.0), hiss(1.0));
        assert!(off > 1.0, "{off}");
        assert!(10.0 * (on / off).log10() < -15.0, "{off} {on}");
    }

    #[test]
    fn switching_range_changes_the_latency_and_keeps_going() {
        let mut d = doubler(DoublerSettings::default());
        let before = d.latency();
        let _ = run(&mut d, 0.3, |t| sung(220.0, t, 0.0));
        d.set(&DoublerSettings { range: VocalRange::BaritoneBass, ..Default::default() });
        let out = run(&mut d, 1.0, |t| sung(110.0, t, 0.0));
        assert!(d.latency() > before);
        let e: f32 = out[SR as usize / 2..].iter().map(|o| o[0] * o[0]).sum();
        assert!(e > 1.0, "{e}");
    }

    #[test]
    fn mono_output_has_both_in_the_middle() {
        let mut d = doubler(DoublerSettings { stereo: false, double_pan: -1.0, ..Default::default() });
        let out = run(&mut d, 1.0, |t| sung(220.0, t, 0.0));
        assert!(out.iter().all(|o| o[0] == o[1]));
        let e: f32 = out[SR as usize / 2..].iter().map(|o| o[0] * o[0]).sum();
        assert!(e > 1.0, "{e}");
    }

    /// Run with `cargo test -p craft_tune --release -- --ignored doubler_cpu --nocapture`.
    #[test]
    #[ignore]
    fn doubler_cpu() {
        for (doubles, timbre) in [(1, 0.0), (2, 0.0), (2, 0.5)] {
            let mut d = doubler(DoublerSettings { doubles, timbre, ..Default::default() });
            let start = std::time::Instant::now();
            let _ = run(&mut d, 10.0, |t| sung(180.0 + 40.0 * (t * 0.7).sin(), t, 20.0));
            let s = start.elapsed().as_secs_f32();
            println!("{doubles} doubles, timbre {timbre}: {:.2} % of one core", s / 10.0 * 100.0);
        }
    }
}
