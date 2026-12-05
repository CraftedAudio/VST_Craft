//! The choir: one voice sung by 4 to 32 singers, each with a character of their own, placed on
//! a stage.
//!
//! The voice is analyzed once (YIN every 3 ms, the [`PitchTracker`], and one PSOLA
//! [`Analysis`]); every singer is a PSOLA [`Voice`] reading those grains. A singer differs from
//! the voice in:
//! - **pitch**: an offset that is drawn again on every phrase and note (around the singer's own
//!   tendency to sing sharp or flat), glided onto like a real entry, plus a slow drift;
//! - **vibrato**: a vibrato of the singer's own rate and depth, that blooms a moment into each
//!   note (the voice's own vibrato is kept in every singer too);
//! - **timing**: a delay drawn again on every phrase. It only moves while the voice is silent
//!   or unvoiced (moving a delay under a sung note bends its pitch);
//! - **timbre**: formants moved up or down a little (another throat, another person), by the
//!   spectral formant shifter;
//! - **level**: some singers are a little quieter than others.
//!
//! The variations are spread evenly over the singers rather than drawn at random (a
//! low-discrepancy sequence), so a choir of four isn't all sharp by chance, and every choir
//! size holds the smaller one: the first 4 singers of 8 are the choir of 4. The seed picks
//! another choir.
//!
//! Each singer stands somewhere on the stage: `x` across (-1 left .. 1 right) and `depth` from
//! the front (0) to the back (1). Stereo Spread scales the panning; distance (scaled by Depth)
//! makes a singer quieter, later and duller, and sends more of them, relatively, to the room.
//! The room (see [`Room`]) can be turned off for dry placement cues only.

use crate::room::Room;
use craft_dsp::pitch::Yin;
use craft_dsp::pitch_track::PitchTracker;
use craft_dsp::psola::{latency_with, Analysis, FormantShifter, Shift, Voice};

pub const MAX_SINGERS: usize = 32;
pub const SECTIONS: usize = 3;

const HOP_S: f32 = 0.003;
const LOWEST_HZ: f32 = 70.0;
const HIGHEST_HZ: f32 = 1100.0;
/// The lowest formant factor timbre reaches.
const FORMANT_LOW: f32 = 0.85;

/// At 100 %: a singer's pitch offset and drift (cents).
pub const PITCH_MAX_CENTS: f32 = 20.0;
const DRIFT_MAX_CENTS: f32 = 8.0;
/// At 100 %: the deepest vibrato (cents, peak).
pub const VIBRATO_MAX_CENTS: f32 = 40.0;
/// At 100 %: the latest a singer comes in (seconds).
pub const TIMING_MAX_S: f32 = 0.06;
/// At 100 %: the furthest formants move (octaves either way, about 12 %).
pub const TIMBRE_MAX_OCT: f32 = 0.17;
/// At the back of the stage with Depth at 100 %: extra delay, level and treble loss.
const DISTANCE_DELAY_S: f32 = 0.02;
const DISTANCE_LOSS: f32 = 1.8;
const AIR_HZ_FRONT: f32 = 18_000.0;
const AIR_HZ_BACK: f32 = 5_500.0;
/// A gap this long starts a new phrase.
const PHRASE_GAP_S: f32 = 0.1;
/// A pitch move this large (semitones) is a new note.
const NOTE_MOVE: f32 = 0.75;

/// Where a singer stands.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Place {
    /// -1 (left) .. 1 (right).
    pub x: f32,
    /// 0 (the front of the stage) .. 1 (the back).
    pub depth: f32,
    /// Front, middle or back section (0..SECTIONS).
    pub section: u8,
}

impl Default for Place {
    fn default() -> Self {
        Self { x: 0.0, depth: 0.3, section: 0 }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ChoirSettings {
    /// Singers heard (4, 8, 16 or 32; any count up to [`MAX_SINGERS`] works, and 0 runs none).
    pub singers: usize,
    /// Variation amounts, 0..1.
    pub vibrato: f32,
    pub pitch: f32,
    pub timing: f32,
    pub timbre: f32,
    /// 0 (every singer in the center) .. 1 (as placed, across the whole field).
    pub spread: f32,
    /// How much the stage's depth is heard (0 .. 1).
    pub depth: f32,
    pub room_on: bool,
    /// Room level and size, 0..1.
    pub room: f32,
    pub room_size: f32,
    /// High-pass on the choir (Hz); 20 or less is off.
    pub low_cut_hz: f32,
    /// 0 (the voice alone) .. 1 (the choir alone).
    pub mix: f32,
    /// Output gain (linear).
    pub output: f32,
    /// Each section's gain (linear; 0 mutes it).
    pub sections: [f32; SECTIONS],
    /// Which choir: another seed, other singers.
    pub seed: u32,
    /// Two output channels (otherwise everything is in the middle).
    pub stereo: bool,
}

impl Default for ChoirSettings {
    fn default() -> Self {
        Self {
            singers: 8,
            vibrato: 0.35,
            pitch: 0.35,
            timing: 0.3,
            timbre: 0.35,
            spread: 0.7,
            depth: 0.5,
            room_on: true,
            room: 0.25,
            room_size: 0.45,
            low_cut_hz: 20.0,
            mix: 0.5,
            output: 1.0,
            sections: [1.0; SECTIONS],
            seed: 1,
            stereo: true,
        }
    }
}

/// A small, fast generator (xorshift). The doubler uses it too.
#[derive(Clone, Copy)]
pub(crate) struct Rng(u32);

impl Rng {
    pub(crate) fn new(seed: u32) -> Self {
        Self(hash(seed) | 1)
    }

    fn next(&mut self) -> u32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 17;
        self.0 ^= self.0 << 5;
        self.0
    }

    /// 0..1
    pub(crate) fn unit(&mut self) -> f32 {
        (self.next() >> 8) as f32 / (1u32 << 24) as f32
    }

    /// -1..1
    pub(crate) fn signed(&mut self) -> f32 {
        self.unit() * 2.0 - 1.0
    }
}

fn hash(mut x: u32) -> u32 {
    x ^= x >> 16;
    x = x.wrapping_mul(0x7feb_352d);
    x ^= x >> 15;
    x = x.wrapping_mul(0x846c_a68b);
    x ^= x >> 16;
    x
}

/// The `i`th value of the base-`b` van der Corput sequence (0..1): every power-of-`b` prefix
/// is spread evenly.
fn corput(mut i: u32, b: u32) -> f32 {
    let (mut v, mut f) = (0.0f32, 1.0 / b as f32);
    while i > 0 {
        v += (i % b) as f32 * f;
        i /= b;
        f /= b as f32;
    }
    v
}

/// What singer `i` of choir `seed` is like, each -1..1: sharp (> 0) or flat, late (> 0) or
/// early, and a higher (> 0) or deeper voice. For displays.
pub fn describe(seed: u32, i: usize) -> [f32; 3] {
    let c = Character::of(seed, i);
    [c.pitch, c.timing * 2.0 - 1.0, c.timbre]
}

/// What a singer is like (fixed for a seed).
#[derive(Debug, Clone, Copy, PartialEq)]
struct Character {
    /// Tends to sing sharp (> 0) or flat, -1..1.
    pitch: f32,
    /// Comes in late, 0..1.
    timing: f32,
    /// Formants higher (> 0) or lower, -1..1.
    timbre: f32,
    level: f32,
    vib_rate: f32,
    vib_depth: f32,
    /// How long into a note the vibrato starts (s).
    vib_delay: f32,
}

impl Character {
    fn of(seed: u32, i: usize) -> Self {
        let mut r = Rng::new(seed.wrapping_mul(0x9e37_79b9) ^ (i as u32).wrapping_mul(0x85eb_ca6b));
        // Each choir rotates the sequences, so every seed spreads them differently
        let mut rot = Rng::new(seed ^ 0x5bd1_e995);
        let (rp, rt, rb) = (rot.unit(), rot.unit(), rot.unit());
        let jitter = 0.5 / MAX_SINGERS as f32;
        let spread = |c: f32, rotation: f32, r: &mut Rng| ((c + rotation + jitter * r.signed()).rem_euclid(1.0)) * 2.0 - 1.0;
        let pitch = spread(corput(i as u32, 2), rp, &mut r);
        let timing = 0.5 + 0.5 * spread(corput(i as u32, 3), rt, &mut r);
        let timbre = spread(corput(i as u32, 5), rb, &mut r);
        Self { pitch, timing, timbre, level: 0.78 + 0.22 * r.unit(), vib_rate: 4.6 + 1.6 * r.unit(), vib_depth: 0.35 + 0.65 * r.unit(), vib_delay: 0.15 + 0.4 * r.unit() }
    }
}

struct Singer {
    voice: Voice,
    line: Vec<f32>,
    ch: Character,
    /// The pitch offset this note aims at, and where it has glided to (-1..1 of the range).
    offset_goal: f32,
    offset: f32,
    drift: f32,
    drift_goal: f32,
    drift_left_s: f32,
    vib_phase: f32,
    vib_env: f32,
    /// This phrase's lateness (0..1) and the delay (samples) now.
    timing_goal: f32,
    delay: f32,
    /// The delay for the singer's distance (samples): now, and where it's heading.
    distance_delay: f32,
    distance_goal: f32,
    ratio: f32,
    formant: f32,
    /// Smoothed gains: left, right, to the room left and right.
    gain: [f32; 4],
    goal: [f32; 4],
    air: f32,
    air_coef: f32,
    air_goal: f32,
    /// Heard (fading in or out, or in the choir).
    live: bool,
    peak: f32,
}

/// Longest singer delay: lateness, distance and room to interpolate (seconds).
const LINE_S: f32 = TIMING_MAX_S + DISTANCE_DELAY_S + 0.005;

pub struct Choir {
    sr: f32,
    yin: Yin,
    tracker: PitchTracker,
    analysis: Analysis,
    formants: FormantShifter,
    singers: Vec<Singer>,
    room: Room,
    /// The dry input, delayed by the latency (two channels).
    dry: [Vec<f32>; 2],
    dry_pos: usize,
    places: [Place; MAX_SINGERS],
    settings: ChoirSettings,
    rng: Rng,
    seed: u32,
    t: u64,
    hop: usize,
    hop_pos: usize,
    voiced: bool,
    silent_s: f32,
    last_center: f32,
    norm: f32,
    norm_goal: f32,
    hp: [Biquad; 2],
    hp_hz: f32,
    room_level: f32,
    mix: [f32; 2],
    line_pos: usize,
    line_len: usize,
}

#[derive(Clone, Copy, Default)]
struct Biquad {
    b: [f32; 3],
    a: [f32; 2],
    z: [f32; 2],
}

impl Biquad {
    fn highpass(sr: f32, f: f32) -> Self {
        let w = std::f32::consts::TAU * f.min(sr * 0.45) / sr;
        let (sn, cs) = w.sin_cos();
        let al = sn / (2.0 * std::f32::consts::FRAC_1_SQRT_2);
        let a0 = 1.0 + al;
        Self { b: [(1.0 + cs) / 2.0 / a0, -(1.0 + cs) / a0, (1.0 + cs) / 2.0 / a0], a: [-2.0 * cs / a0, (1.0 - al) / a0], z: [0.0; 2] }
    }

    #[inline]
    fn process(&mut self, x: f32) -> f32 {
        let y = self.b[0] * x + self.z[0];
        self.z[0] = self.b[1] * x - self.a[0] * y + self.z[1];
        self.z[1] = self.b[2] * x - self.a[1] * y;
        y
    }
}

impl Choir {
    pub fn new(sr: f32) -> Self {
        let hop = (HOP_S * sr).round().max(1.0) as usize;
        let max_period = sr / LOWEST_HZ * 1.05;
        let analysis = Analysis::with_latency(sr, max_period, latency_with(max_period, FORMANT_LOW), FORMANT_LOW);
        let latency = analysis.latency();
        let line_len = ((LINE_S * sr) as usize + 4).next_power_of_two();
        let settings = ChoirSettings::default();
        let singers = (0..MAX_SINGERS)
            .map(|i| Singer {
                voice: Voice::new(&analysis),
                line: vec![0.0; line_len],
                ch: Character::of(settings.seed, i),
                offset_goal: 0.0,
                offset: 0.0,
                drift: 0.0,
                drift_goal: 0.0,
                drift_left_s: 0.0,
                vib_phase: 0.0,
                vib_env: 0.0,
                timing_goal: 0.0,
                delay: 0.0,
                distance_delay: 0.0,
                distance_goal: 0.0,
                ratio: 1.0,
                formant: 1.0,
                gain: [0.0; 4],
                goal: [0.0; 4],
                air: 0.0,
                air_coef: 1.0,
                air_goal: 1.0,
                live: false,
                peak: 0.0,
            })
            .collect();
        let mut c = Self {
            sr,
            yin: Yin::with_hop(sr, LOWEST_HZ * 0.95, HIGHEST_HZ, Some(hop)),
            tracker: PitchTracker::new(hop as f32 / sr),
            formants: FormantShifter::new(sr, max_period),
            analysis,
            singers,
            room: Room::new(sr),
            dry: [vec![0.0; latency.max(1)], vec![0.0; latency.max(1)]],
            dry_pos: 0,
            places: default_places(),
            settings,
            rng: Rng::new(settings.seed),
            seed: settings.seed,
            t: 0,
            hop,
            hop_pos: 0,
            voiced: false,
            silent_s: 1.0,
            last_center: 0.0,
            norm: 1.0,
            norm_goal: 1.0,
            hp: [Biquad::default(); 2],
            hp_hz: 0.0,
            room_level: 0.0,
            mix: [1.0, 0.0],
            line_pos: 0,
            line_len,
        };
        c.reseed(settings.seed);
        c.reset();
        c
    }

    /// The delay from input to output (samples): the analysis's look-ahead. The voice comes out
    /// delayed by the same, so it stays aligned with the choir.
    pub fn latency(&self) -> usize {
        self.analysis.latency()
    }

    pub fn reset(&mut self) {
        self.yin.reset();
        self.tracker.reset();
        self.analysis.reset();
        self.room.reset();
        for d in &mut self.dry {
            d.fill(0.0);
        }
        self.rng = Rng::new(self.seed ^ 0xa511_e9b3);
        for (i, s) in self.singers.iter_mut().enumerate() {
            s.voice.reset();
            s.line.fill(0.0);
            s.offset_goal = s.ch.pitch;
            s.offset = s.ch.pitch;
            s.drift = 0.0;
            s.drift_goal = 0.0;
            s.drift_left_s = 0.3 + 0.05 * i as f32;
            s.vib_phase = s.ch.vib_rate.fract();
            s.vib_env = 0.0;
            s.timing_goal = s.ch.timing;
            s.delay = self.settings.timing * TIMING_MAX_S * self.sr * s.ch.timing;
            s.air = 0.0;
            s.peak = 0.0;
            s.live = i < self.settings.singers;
            s.gain = [0.0; 4];
        }
        for h in &mut self.hp {
            h.z = [0.0; 2];
        }
        self.t = 0;
        self.hop_pos = 0;
        self.voiced = false;
        self.silent_s = 1.0;
        self.mix = Self::mix_gains(self.settings.mix).map(|g| g * self.settings.output);
        self.room_level = self.room_goal();
        self.update_targets(true);
        for s in &mut self.singers {
            s.gain = s.goal;
            s.air_coef = s.air_goal;
            s.distance_delay = s.distance_goal;
        }
        self.norm = self.norm_goal;
    }

    fn reseed(&mut self, seed: u32) {
        self.seed = seed;
        for (i, s) in self.singers.iter_mut().enumerate() {
            s.ch = Character::of(seed, i);
            s.offset_goal = s.ch.pitch;
            s.timing_goal = s.ch.timing;
        }
    }

    pub fn set(&mut self, s: &ChoirSettings) {
        if s.seed != self.seed {
            self.reseed(s.seed);
        }
        self.settings = *s;
        // No singers at all (bypassed): they fade out and stop running
        self.settings.singers = s.singers.min(MAX_SINGERS);
        self.room.set_size(s.room_size);
        let hz = s.low_cut_hz;
        if (hz - self.hp_hz).abs() > 0.01 {
            self.hp_hz = hz;
            if hz > 20.0 {
                let z = [self.hp[0].z, self.hp[1].z];
                self.hp = [Biquad::highpass(self.sr, hz); 2];
                self.hp[0].z = z[0];
                self.hp[1].z = z[1];
            }
        }
    }

    pub fn set_places(&mut self, places: &[Place; MAX_SINGERS]) {
        self.places = *places;
    }

    /// Each singer's loudest output since the last call (for the stage's lights), then resets.
    pub fn take_peaks(&mut self) -> [f32; MAX_SINGERS] {
        std::array::from_fn(|i| std::mem::take(&mut self.singers[i].peak))
    }

    /// Each singer's pitch change from the voice now (cents), for tests and displays.
    pub fn singer_cents(&self) -> [f32; MAX_SINGERS] {
        std::array::from_fn(|i| 1200.0 * self.singers[i].ratio.log2())
    }

    fn mix_gains(mix: f32) -> [f32; 2] {
        let a = mix.clamp(0.0, 1.0) * std::f32::consts::FRAC_PI_2;
        [a.cos(), a.sin()]
    }

    fn room_goal(&self) -> f32 {
        if self.settings.room_on {
            self.settings.room.clamp(0.0, 1.0) * 1.2
        } else {
            0.0
        }
    }

    /// The gains, air and normalization each singer is heading for.
    fn update_targets(&mut self, all: bool) {
        let s = self.settings;
        let mut power = 0.0;
        for (i, sg) in self.singers.iter_mut().enumerate() {
            let on = i < s.singers;
            if on {
                power += sg.ch.level * sg.ch.level;
            }
            if !on && !sg.live && !all {
                continue;
            }
            let p = self.places[i];
            let d = (p.depth.clamp(0.0, 1.0) * s.depth.clamp(0.0, 1.0)).clamp(0.0, 1.0);
            let section = s.sections[(p.section as usize).min(SECTIONS - 1)];
            let level = if on { sg.ch.level * section } else { 0.0 };
            let near = 1.0 / (1.0 + DISTANCE_LOSS * d);
            // Further back, the stage looks narrower from the audience
            let x = if s.stereo { (p.x.clamp(-1.0, 1.0) * s.spread.clamp(0.0, 1.0) * (1.0 - 0.3 * d)).clamp(-1.0, 1.0) } else { 0.0 };
            let a = (x + 1.0) * std::f32::consts::FRAC_PI_4;
            let (l, r) = if s.stereo { (a.cos(), a.sin()) } else { (1.0, 0.0) };
            // The room hears every singer at about the same level, so the distant ones are
            // relatively more reverberant
            let room = level * (0.6 + 0.4 * d);
            sg.goal = [level * near * l, level * near * r, room * l, room * r];
            sg.distance_goal = DISTANCE_DELAY_S * self.sr * d;
            let air_hz = AIR_HZ_FRONT * (AIR_HZ_BACK / AIR_HZ_FRONT).powf(d);
            sg.air_goal = 1.0 - (-std::f32::consts::TAU * air_hz.min(self.sr * 0.45) / self.sr).exp();
            if on {
                sg.live = true;
            }
        }
        // With no singers (fading out to bypass) the level stays as it was
        if power > 0.0 {
            self.norm_goal = 1.0 / power.sqrt();
        }
    }

    /// One hop: phrases, notes, and every singer's pitch, timbre and timing.
    fn hop_step(&mut self) {
        let dt = self.hop as f32 / self.sr;
        let s = self.settings;
        let track = self.tracker.at(self.t.saturating_sub(self.latency() as u64));
        let voiced = track.voiced;
        let new_phrase = voiced && !self.voiced && self.silent_s >= PHRASE_GAP_S;
        let new_note = voiced && self.voiced && (track.center - self.last_center).abs() > NOTE_MOVE;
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
        let (glide, drift_glide) = (a(0.07), a(0.45));
        for i in 0..MAX_SINGERS {
            let sg = &mut self.singers[i];
            if !sg.live {
                continue;
            }
            if new_phrase {
                sg.offset_goal = 0.6 * sg.ch.pitch + 0.4 * self.rng.signed();
                sg.timing_goal = (0.55 * sg.ch.timing + 0.45 * self.rng.unit()).clamp(0.0, 1.0);
                sg.vib_env = 0.0;
                sg.drift_left_s = 0.0;
            } else if new_note {
                sg.offset_goal = 0.7 * sg.ch.pitch + 0.3 * self.rng.signed();
            }
            if new_phrase || new_note {
                // The vibrato restarts on every note, a moment in
                sg.vib_env = -sg.ch.vib_delay / 0.35;
            }
            sg.offset += (sg.offset_goal - sg.offset) * glide;
            sg.drift_left_s -= dt;
            if sg.drift_left_s <= 0.0 {
                sg.drift_goal = self.rng.signed();
                sg.drift_left_s = 0.5 + self.rng.unit();
            }
            sg.drift += (sg.drift_goal - sg.drift) * drift_glide;
            // Vibrato: a ramp from below zero (the onset delay) up to full depth
            if voiced {
                sg.vib_env = (sg.vib_env + dt / 0.35).min(1.0);
            } else {
                sg.vib_env = (sg.vib_env - dt / 0.15).max(-sg.ch.vib_delay / 0.35);
            }
            sg.vib_phase = (sg.vib_phase + sg.ch.vib_rate * dt).fract();
            let vib = (std::f32::consts::TAU * sg.vib_phase).sin() * sg.vib_env.max(0.0) * sg.ch.vib_depth * VIBRATO_MAX_CENTS * s.vibrato;
            let cents = s.pitch * (PITCH_MAX_CENTS * sg.offset + DRIFT_MAX_CENTS * sg.drift) + vib;
            sg.ratio = (cents / 1200.0).exp2();
            sg.formant = (s.timbre * TIMBRE_MAX_OCT * sg.ch.timbre).exp2();
        }
        self.update_targets(false);
        let rg = self.room_goal();
        self.room_level += (rg - self.room_level) * a(0.05);
        let mg = Self::mix_gains(s.mix).map(|g| g * s.output);
        for k in 0..2 {
            self.mix[k] += (mg[k] - self.mix[k]) * a(0.02);
        }
    }

    /// One sample: `input` holds the channels (the mono sum feeds the choir); writes the output
    /// channels back.
    #[inline]
    pub fn process(&mut self, io: &mut [f32; 2], channels: usize) {
        let sr = self.sr;
        let s = self.settings;
        self.t += 1;
        let mono = if channels >= 2 { 0.5 * (io[0] + io[1]) } else { io[0] };
        if let Some(d) = self.yin.push(mono) {
            let followed = self.tracker.latest().pitch();
            let raw = d.freq.or(d.candidate).map(|f| crate::notes::hz_to_midi(f, 440.0)).filter(|m| d.freq.is_some() || followed.is_some_and(|p| (m - p).abs() < 4.0));
            // How far back the reading describes (see `Yin::age`)
            let age = self.yin.age() as u64;
            self.tracker.push_detection(raw, d.clarity, self.t.saturating_sub(age));
            let period = self.tracker.shifter_pitch().map(|m| sr / crate::notes::midi_to_hz(m, 440.0));
            let at = self.analysis.time().saturating_sub(age);
            self.analysis.set_period_at(period, at);
        }
        self.analysis.push(mono);
        self.hop_pos += 1;
        if self.hop_pos >= self.hop {
            self.hop_pos = 0;
            self.hop_step();
        }

        // The voice, delayed to line up with the choir
        let n = self.dry[0].len();
        let dry_l = self.dry[0][self.dry_pos];
        let dry_r = self.dry[1][self.dry_pos];
        self.dry[0][self.dry_pos] = io[0];
        self.dry[1][self.dry_pos] = if channels >= 2 { io[1] } else { io[0] };
        self.dry_pos = (self.dry_pos + 1) % n;

        // The singers
        let k_gain = 1.0 - (-1.0 / (0.03 * sr)).exp();
        let mask = self.line_len - 1;
        self.line_pos = (self.line_pos + 1) & mask;
        let pos = self.line_pos;
        let timing = s.timing * TIMING_MAX_S * sr;
        // While the voice sings, lateness creeps (a quick move would bend the pitch)
        let creep = if self.voiced { 0.002 } else { 0.05 };
        let mut out = [0.0f32; 4];
        for i in 0..MAX_SINGERS {
            let sg = &mut self.singers[i];
            if !sg.live {
                continue;
            }
            let y = sg.voice.process_shift_with(&self.analysis, Shift::Ratio(sg.ratio), sg.formant, &mut self.formants);
            sg.line[pos] = y;
            let goal = timing * sg.timing_goal;
            sg.delay += (goal - sg.delay).clamp(-creep, creep);
            // Moving a singer back or forward bends their pitch a little, as walking would
            sg.distance_delay += (sg.distance_goal - sg.distance_delay).clamp(-0.01, 0.01);
            let d = (sg.delay + sg.distance_delay).clamp(0.0, (self.line_len - 3) as f32);
            let di = d.floor() as usize;
            let f = d - di as f32;
            let a0 = sg.line[(pos + self.line_len - di) & mask];
            let a1 = sg.line[(pos + self.line_len - di - 1) & mask];
            let x = a0 + (a1 - a0) * f;
            sg.air_coef += (sg.air_goal - sg.air_coef) * k_gain;
            sg.air += (x - sg.air) * sg.air_coef;
            let v = sg.air;
            let mut quiet = true;
            for k in 0..4 {
                sg.gain[k] += (sg.goal[k] - sg.gain[k]) * k_gain;
                out[k] += v * sg.gain[k];
                quiet &= sg.gain[k].abs() < 1e-5 && sg.goal[k] == 0.0;
            }
            sg.peak = sg.peak.max((v * (sg.gain[0] + sg.gain[1])).abs());
            if quiet && i >= s.singers {
                // Faded out: stop running it
                sg.live = false;
                sg.gain = [0.0; 4];
                sg.line.fill(0.0);
                sg.air = 0.0;
            }
        }
        self.norm += (self.norm_goal - self.norm) * k_gain;
        let mut choir = [out[0] * self.norm, out[1] * self.norm];
        if self.room_level > 1e-4 || s.room_on {
            let r = self.room.process(out[2] * self.norm, out[3] * self.norm);
            choir[0] += r[0] * self.room_level;
            choir[1] += r[1] * self.room_level;
        }
        if self.hp_hz > 20.0 {
            choir[0] = self.hp[0].process(choir[0]);
            choir[1] = self.hp[1].process(choir[1]);
        }
        let (dg, wg) = (self.mix[0], self.mix[1]);
        if s.stereo {
            io[0] = dry_l * dg + choir[0] * wg;
            io[1] = dry_r * dg + choir[1] * wg;
        } else {
            // Mono: every singer is in the middle (all on the left gain); the room folds down
            let dry = if channels >= 2 { 0.5 * (dry_l + dry_r) } else { dry_l };
            io[0] = dry * dg + choir[0] * wg;
            io[1] = io[0];
        }
    }
}

/// A choir of 32 in two curved rows, the front 16 ahead.
pub fn default_places() -> [Place; MAX_SINGERS] {
    std::array::from_fn(|i| {
        let row = i % 2;
        let k = i / 2;
        let x = -0.9 + 1.8 * corput(k as u32, 2);
        Place { x, depth: if row == 0 { 0.15 } else { 0.7 }, section: if row == 0 { 0 } else { 2 } }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const SR: f32 = 48_000.0;

    /// A sung note at `f` with a light vibrato (7 cents at 5.5 Hz).
    fn sung(f: f32, t: f32) -> f32 {
        use std::f32::consts::TAU;
        let depth = 0.004;
        let phase = TAU * f * (t - depth / (TAU * 5.5) * (TAU * 5.5 * t).cos());
        (1..10).map(|k| (phase * k as f32).sin() / k as f32).sum::<f32>() * 0.15
    }

    fn run(c: &mut Choir, seconds: f32, input: impl Fn(f32) -> f32, channels: usize) -> Vec<[f32; 2]> {
        (0..(seconds * SR) as usize)
            .map(|i| {
                let x = input(i as f32 / SR);
                let mut io = [x, x];
                c.process(&mut io, channels);
                io
            })
            .collect()
    }

    #[test]
    fn a_sung_note_is_voiced() {
        let mut c = Choir::new(SR);
        c.reset();
        let mut voiced = 0;
        for i in 0..SR as usize {
            let x = sung(220.0, i as f32 / SR);
            let mut io = [x, x];
            c.process(&mut io, 2);
            voiced += c.voiced as usize;
        }
        assert!(voiced > SR as usize / 2, "{voiced}");
    }

    #[test]
    fn silence_stays_silent() {
        let mut c = Choir::new(SR);
        let out = run(&mut c, 1.0, |_| 0.0, 2);
        assert!(out.iter().all(|o| o[0] == 0.0 && o[1] == 0.0));
    }

    #[test]
    fn with_no_choir_the_voice_comes_out_delayed_by_the_latency() {
        let mut c = Choir::new(SR);
        c.set(&ChoirSettings { mix: 0.0, ..Default::default() });
        c.reset();
        let lat = c.latency();
        let input: Vec<f32> = (0..20_000).map(|i| sung(220.0, i as f32 / SR)).collect();
        let out: Vec<f32> = input
            .iter()
            .map(|&x| {
                let mut io = [x, x];
                c.process(&mut io, 2);
                io[0]
            })
            .collect();
        for i in lat..input.len() {
            assert!((out[i] - input[i - lat]).abs() < 1e-6, "{i}");
        }
    }

    #[test]
    fn the_choir_sings_and_spreads_across_the_stereo_field() {
        let mut c = Choir::new(SR);
        c.set(&ChoirSettings { mix: 1.0, room_on: false, spread: 1.0, singers: 16, ..Default::default() });
        c.reset();
        let out = run(&mut c, 2.0, |t| sung(220.0, t), 2);
        let tail = &out[SR as usize..];
        let (mut ll, mut rr, mut lr) = (0.0f64, 0.0f64, 0.0f64);
        for o in tail {
            ll += (o[0] * o[0]) as f64;
            rr += (o[1] * o[1]) as f64;
            lr += (o[0] * o[1]) as f64;
        }
        let rms = ((ll + rr) / (2.0 * tail.len() as f64)).sqrt();
        // About as loud as the voice (0.15 * the harmonics' RMS ~ 0.13)
        assert!(rms > 0.04 && rms < 0.4, "{rms}");
        let corr = lr / (ll * rr).sqrt();
        assert!(corr < 0.9, "left and right should differ: {corr}");
        // No spread: both sides the same
        let mut c = Choir::new(SR);
        c.set(&ChoirSettings { mix: 1.0, room_on: false, spread: 0.0, singers: 16, ..Default::default() });
        c.reset();
        let out = run(&mut c, 1.0, |t| sung(220.0, t), 2);
        assert!(out.iter().all(|o| (o[0] - o[1]).abs() < 1e-5));
    }

    #[test]
    fn pitch_variation_spreads_the_singers_within_the_range() {
        let mut c = Choir::new(SR);
        c.set(&ChoirSettings { pitch: 1.0, vibrato: 0.0, singers: 32, ..Default::default() });
        c.reset();
        let mut worst = 0.0f32;
        let mut spread = 0.0f32;
        let mut n = 0;
        for chunk in 0..40 {
            let _ = run(&mut c, 0.05, |t| sung(220.0, t + chunk as f32 * 0.05), 2);
            let cents = c.singer_cents();
            let mean = cents.iter().sum::<f32>() / 32.0;
            let sd = (cents.iter().map(|c| (c - mean).powi(2)).sum::<f32>() / 32.0).sqrt();
            worst = cents.iter().fold(worst, |w, c| w.max(c.abs()));
            spread += sd;
            n += 1;
        }
        let sd = spread / n as f32;
        assert!(sd > 6.0, "singers should differ: sd {sd}");
        assert!(worst <= PITCH_MAX_CENTS + DRIFT_MAX_CENTS + 0.5, "{worst}");
        // None at all
        let mut c = Choir::new(SR);
        c.set(&ChoirSettings { pitch: 0.0, vibrato: 0.0, ..Default::default() });
        c.reset();
        let _ = run(&mut c, 0.5, |t| sung(220.0, t), 2);
        assert!(c.singer_cents().iter().all(|c| c.abs() < 1e-3));
    }

    #[test]
    fn vibrato_blooms_into_a_held_note() {
        let mut c = Choir::new(SR);
        c.set(&ChoirSettings { pitch: 0.0, vibrato: 1.0, singers: 8, ..Default::default() });
        c.reset();
        // Early in the note: no vibrato yet; later: up to each singer's depth
        let (mut early, mut late) = (0.0f32, 0.0f32);
        for i in 0..(2.5 * SR) as usize {
            let t = i as f32 / SR;
            let x = sung(220.0, t);
            let mut io = [x, x];
            c.process(&mut io, 2);
            if i % 96 == 0 {
                let m = c.singer_cents()[..8].iter().fold(0.0f32, |m, c| m.max(c.abs()));
                if t < 0.2 {
                    early = early.max(m);
                } else if t > 1.5 {
                    late = late.max(m);
                }
            }
        }
        assert!(early < 1.0, "{early}");
        assert!(late > 15.0 && late <= VIBRATO_MAX_CENTS + 0.1, "{late}");
    }

    #[test]
    fn the_variations_are_spread_evenly_and_nest_by_choir_size() {
        let chars: Vec<Character> = (0..MAX_SINGERS).map(|i| Character::of(7, i)).collect();
        for n in [4, 8, 16, 32] {
            let sharp = chars[..n].iter().filter(|c| c.pitch > 0.0).count();
            assert!((sharp as i32 - n as i32 / 2).abs() <= 1, "{n}: {sharp} sharp");
        }
        // Another seed, other singers
        assert_ne!(Character::of(7, 0), Character::of(8, 0));
        assert_eq!(Character::of(7, 3), Character::of(7, 3));
    }

    #[test]
    fn singers_beyond_the_choir_size_are_silent() {
        let mut c = Choir::new(SR);
        c.set(&ChoirSettings { mix: 1.0, singers: 4, ..Default::default() });
        c.reset();
        let _ = run(&mut c, 1.0, |t| sung(220.0, t), 2);
        let peaks = c.take_peaks();
        assert!(peaks[..4].iter().all(|&p| p > 0.01), "{peaks:?}");
        assert!(peaks[4..].iter().all(|&p| p == 0.0), "{peaks:?}");
    }

    #[test]
    fn the_room_rings_on_only_when_it_is_on() {
        let tail = |room_on: bool| {
            let mut c = Choir::new(SR);
            c.set(&ChoirSettings { mix: 1.0, room_on, room: 1.0, room_size: 1.0, ..Default::default() });
            c.reset();
            let _ = run(&mut c, 1.0, |t| sung(220.0, t), 2);
            // After the voice stops and the singers' delays have passed
            let out = run(&mut c, 0.6, |_| 0.0, 2);
            out[(0.25 * SR) as usize..].iter().map(|o| o[0] * o[0] + o[1] * o[1]).sum::<f32>()
        };
        let (dry, wet) = (tail(false), tail(true));
        assert!(dry < 1e-6, "{dry}");
        assert!(wet > 1e-3, "{wet}");
    }

    #[test]
    fn mono_output_has_everything_in_the_middle() {
        let mut c = Choir::new(SR);
        c.set(&ChoirSettings { mix: 1.0, stereo: false, ..Default::default() });
        c.reset();
        let out = run(&mut c, 1.0, |t| sung(220.0, t), 1);
        let e: f32 = out[SR as usize / 2..].iter().map(|o| o[0] * o[0]).sum();
        assert!(e > 1.0, "{e}");
    }

    #[test]
    fn the_same_seed_sings_the_same_choir() {
        let render = |seed: u32| {
            let mut c = Choir::new(SR);
            c.set(&ChoirSettings { seed, ..Default::default() });
            c.reset();
            run(&mut c, 0.5, |t| sung(196.0, t), 2)
        };
        assert_eq!(render(3), render(3));
        assert_ne!(render(3), render(4));
    }

    /// Run with `cargo test -p craft_tune --release -- --ignored choir_cpu --nocapture`.
    #[test]
    #[ignore]
    fn choir_cpu() {
        for (singers, timbre) in [(8, 0.0), (32, 0.0), (32, 0.35), (32, 1.0)] {
            let mut c = Choir::new(SR);
            c.set(&ChoirSettings { singers, timbre, ..Default::default() });
            c.reset();
            let start = std::time::Instant::now();
            let _ = run(&mut c, 10.0, |t| sung(180.0 + 40.0 * (t * 0.7).sin(), t), 2);
            let s = start.elapsed().as_secs_f32();
            println!("{singers} singers, timbre {timbre}: {:.1} % of one core", s / 10.0 * 100.0);
        }
    }
}
