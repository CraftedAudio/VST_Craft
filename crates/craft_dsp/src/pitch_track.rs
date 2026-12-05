//! Pitch tracking on top of the detector ([`crate::pitch::Yin`]): turns its raw readings into a
//! steady pitch line for pitch shifters and correctors.
//!
//! - **Stray readings**: a jump of more than three semitones only counts once later readings
//!   agree with it for [`JUMP_S`] (an octave for [`OCTAVE_S`], the detector's usual mistake);
//!   until then the reading is ignored. Otherwise each reading is the median of the last three.
//! - **Voicing**: a voice starts once a pitch has held for [`ONSET_S`], and only stops after
//!   [`RELEASE_S`] without one, so soft or breathy notes don't flicker in and out.
//! - **Two smoothed lines**: `pitch` drops the reading-to-reading jitter and keeps vibrato and
//!   slides (an adaptive low-pass that opens up when the pitch moves fast); `center` is the
//!   note being sung, steady through vibrato and drift but quick to follow a new note.
//!   Correctors aim `center` at the target note and let `pitch - center` (the singer's
//!   expression) through.
//! - **Timing**: every reading describes a moment some way back in the detector's window (the
//!   caller passes it, see [`crate::pitch::Yin::age`]). The tracker keeps a short history, so a shifter with look-ahead can ask for the
//!   pitch of the moment it's outputting ([`PitchTracker::at`]), interpolated between readings.
//!   The smoothing itself runs late (the median by a reading, the low-pass by its time
//!   constant), so each smoothed value is filed under the moment it describes, that much
//!   earlier: with enough look-ahead, the pitch looked up for a moment is the voice's pitch then,
//!   not the pitch of 10 to 20 ms before (which shifted every note change by that much). Without
//!   the look-ahead the newest value is the best there is.

/// How long a new voice has to hold its pitch before it counts (seconds).
pub const ONSET_S: f32 = 0.008;
/// Unvoiced time before the voice counts as stopped (seconds).
pub const RELEASE_S: f32 = 0.04;
/// Noise this long stops a pitch shifter (see [`PitchTracker::shifter_pitch`]).
pub const SHIFT_RELEASE_S: f32 = 0.005;
/// A reading-less frame below this clarity is noise (see [`PitchTracker::push_detection`]).
const NOISE_CLARITY: f32 = 0.35;
/// How long a jump has to persist before it's followed (seconds).
pub const JUMP_S: f32 = 0.012;
/// The same for a jump of about an octave.
pub const OCTAVE_S: f32 = 0.03;
/// Unvoiced this long (seconds) and back this far from the old pitch (semitones), a voice
/// starts again at its new pitch rather than sliding over from the old one.
pub const RESUME_S: f32 = 0.005;
const RESUME_SEMIS: f32 = 0.5;
/// Jumps larger than this (semitones) wait for confirmation.
const JUMP_SEMIS: f32 = 3.0;
/// `pitch` smoothing: cutoff when still and how much it opens per semitone/second (Hz).
const MIN_CUTOFF_HZ: f32 = 9.0;
const SPEED_HZ: f32 = 0.25;
const SPEED_CUTOFF_HZ: f32 = 25.0;
/// `center`: time constant within a note, and while it chases a new one (seconds).
const CENTER_SLOW_S: f32 = 0.2;
const CENTER_FAST_S: f32 = 0.02;
/// `center` chases at once when the pitch is this far from it (semitones), or after
/// [`CENTER_WAIT_S`] when it stays more than `CENTER_NEAR` away, until it's within
/// `CENTER_DONE`. Vibrato swings back before that.
const CENTER_FAR: f32 = 0.9;
const CENTER_NEAR: f32 = 0.55;
const CENTER_WAIT_S: f32 = 0.08;
const CENTER_DONE: f32 = 0.08;
const HISTORY: usize = 128;

/// The tracked pitch at one moment (MIDI notes, fractional).
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Track {
    pub voiced: bool,
    /// The pitch without detector jitter (vibrato and slides kept). Meaningless when unvoiced.
    pub pitch: f32,
    /// The note being sung, steady through vibrato. Meaningless when unvoiced.
    pub center: f32,
}

impl Track {
    pub fn pitch(&self) -> Option<f32> {
        self.voiced.then_some(self.pitch)
    }

    pub fn center(&self) -> Option<f32> {
        self.voiced.then_some(self.center)
    }
}

pub struct PitchTracker {
    hop_s: f32,
    track: Track,
    /// The last three accepted readings (for the median).
    recent: [f32; 3],
    /// A reading that disagrees with the track: its pitch and how long it has persisted.
    candidate: Option<(f32, f32)>,
    unvoiced_s: f32,
    /// Smoothed speed of the pitch (semitones per second), for the adaptive smoothing.
    speed: f32,
    /// The center is chasing a new note; how long the pitch has been away from it.
    chasing: bool,
    away_s: f32,
    /// How long the readings have been noise (see [`PitchTracker::push_detection`]).
    noise_s: f32,
    /// The voice is back after a short unvoiced stretch (see [`RESUME_S`]).
    resuming: bool,
    /// How late the smoothed pitch runs behind the voice (seconds).
    lag_s: f32,
    /// The sample time of the last reading (to turn the lag into samples).
    last_at: Option<u64>,
    /// (sample time described, track) per reading, newest at `head`.
    history: [(u64, Track); HISTORY],
    head: usize,
    count: usize,
}

impl PitchTracker {
    /// `hop_s` is the time between the detector's readings.
    pub fn new(hop_s: f32) -> Self {
        Self {
            hop_s,
            track: Track::default(),
            recent: [0.0; 3],
            candidate: None,
            unvoiced_s: 0.0,
            speed: 0.0,
            chasing: false,
            away_s: 0.0,
            lag_s: 0.0,
            last_at: None,
            resuming: false,
            noise_s: 0.0,
            history: [(0, Track::default()); HISTORY],
            head: 0,
            count: 0,
        }
    }

    pub fn reset(&mut self) {
        *self = Self::new(self.hop_s);
    }

    /// The latest track (describing the time of the last reading).
    pub fn latest(&self) -> Track {
        self.track
    }

    /// The latest pitch for a pitch shifter's voicing: as [`Track::pitch`], but unvoiced as
    /// soon as the readings stop ([`SHIFT_RELEASE_S`]) rather than after [`RELEASE_S`]. The
    /// long release keeps a correction steady through a breathy note; a shifter still counting
    /// a consonant as voiced cuts its noise into pitched grains for 40 ms, which is harsh on
    /// hard consonants. Breathy notes still read (a detector candidate continues them).
    pub fn shifter_pitch(&self) -> Option<f32> {
        self.track.pitch().filter(|_| self.noise_s < SHIFT_RELEASE_S)
    }

    /// As [`PitchTracker::push`], with the detector's clarity (1 = periodic, 0 = noise): a
    /// reading-less stretch that is noise (a consonant) stops a shifter at once (see
    /// [`PitchTracker::shifter_pitch`]); one that is still fairly periodic (the window across
    /// a jump, or a rough voice) doesn't.
    pub fn push_detection(&mut self, reading: Option<f32>, clarity: f32, at: u64) -> Track {
        self.noise_s = if reading.is_none() && clarity < NOISE_CLARITY { self.noise_s + self.hop_s } else { 0.0 };
        self.push(reading, at)
    }

    /// Feeds one reading (MIDI pitch, or None when the detector found none) describing sample
    /// time `at`. Returns the updated track.
    pub fn push(&mut self, reading: Option<f32>, at: u64) -> Track {
        match reading {
            Some(p) => self.voiced_reading(p),
            None => self.unvoiced_reading(),
        }
        // File the track under the moment it describes (see the module notes)
        let hop = self.last_at.map_or(0, |l| at.saturating_sub(l));
        self.last_at = Some(at);
        let lag = (self.lag_s / self.hop_s * hop as f32).round() as u64;
        let at = at.saturating_sub(lag);
        self.head = (self.head + 1) % HISTORY;
        let at = if self.count > 0 { at.max(self.history[(self.head + HISTORY - 1) % HISTORY].0) } else { at };
        self.history[self.head] = (at, self.track);
        self.count = (self.count + 1).min(HISTORY);
        self.track
    }

    fn unvoiced_reading(&mut self) {
        self.candidate = None;
        if self.track.voiced {
            self.unvoiced_s += self.hop_s;
            if self.unvoiced_s >= RELEASE_S {
                self.track.voiced = false;
                self.speed = 0.0;
            }
        }
    }

    fn voiced_reading(&mut self, p: f32) {
        // Back after a few unvoiced readings (a consonant, a quick breath) on another pitch:
        // the voice has moved on while it couldn't be heard, so it starts again at the new
        // pitch (once it holds) instead of the smoothing sliding over from the old one
        if self.unvoiced_s >= RESUME_S {
            self.resuming = true;
        }
        self.unvoiced_s = 0.0;
        if self.resuming && self.track.voiced {
            if (p - self.track.pitch).abs() > RESUME_SEMIS {
                if self.persisted(p, ONSET_S) {
                    self.start_at(p);
                    self.resuming = false;
                }
                return;
            }
            self.resuming = false;
        }
        if !self.track.voiced {
            // A new voice: wait until the pitch has held
            if self.persisted(p, ONSET_S) {
                self.start_at(p);
            }
            return;
        }
        // Compared with the last accepted reading, so a fast slide (each reading close to the
        // one before) isn't mistaken for a jump
        let jump = p - self.recent[2];
        if jump.abs() > JUMP_SEMIS {
            let wait = if (jump.abs() - 12.0).abs() < 1.0 { OCTAVE_S } else { JUMP_S };
            if self.persisted(p, wait) {
                self.start_at(p);
            }
            return;
        }
        self.candidate = None;
        self.recent = [self.recent[1], self.recent[2], p];
        let [a, b, c] = self.recent;
        let median = a.max(b).min(a.min(b).max(c));
        self.smooth(median);
    }

    /// Whether a disagreeing reading has persisted for `wait` (readings within a semitone of
    /// each other count as the same).
    fn persisted(&mut self, p: f32, wait: f32) -> bool {
        let held = match self.candidate {
            Some((q, held)) if (p - q).abs() < 1.0 => held + self.hop_s,
            _ => 0.0,
        };
        if held + 0.5 * self.hop_s >= wait {
            self.candidate = None;
            true
        } else {
            self.candidate = Some((p, held));
            false
        }
    }

    fn start_at(&mut self, p: f32) {
        self.resuming = false;
        self.track = Track { voiced: true, pitch: p, center: p };
        self.lag_s = 0.0;
        self.recent = [p; 3];
        self.speed = 0.0;
        self.chasing = false;
        self.away_s = 0.0;
    }

    fn smooth(&mut self, x: f32) {
        let dt = self.hop_s;
        let alpha = |cutoff: f32| {
            let tau = 1.0 / (std::f32::consts::TAU * cutoff);
            dt / (dt + tau)
        };
        let t = &mut self.track;
        let speed = (x - t.pitch) / dt;
        self.speed += (speed.abs() - self.speed) * alpha(SPEED_CUTOFF_HZ);
        let cutoff = MIN_CUTOFF_HZ + SPEED_HZ * self.speed;
        t.pitch += (x - t.pitch) * alpha(cutoff);
        // A one-pole low-pass follows a slide its time constant late; the median, one reading
        self.lag_s = 1.0 / (std::f32::consts::TAU * cutoff) + dt;
        let d = (t.pitch - t.center).abs();
        if d > CENTER_FAR {
            self.chasing = true;
        } else if d > CENTER_NEAR {
            self.away_s += dt;
            self.chasing |= self.away_s >= CENTER_WAIT_S;
        } else {
            self.away_s = 0.0;
        }
        if self.chasing && d < CENTER_DONE {
            self.chasing = false;
            self.away_s = 0.0;
        }
        let tau = if self.chasing { CENTER_FAST_S } else { CENTER_SLOW_S };
        t.center += (t.pitch - t.center) * (1.0 - (-dt / tau).exp());
    }

    /// The track at sample time `t`, interpolated between readings. Times after the newest
    /// reading get the newest track, times before the history the oldest.
    pub fn at(&self, t: u64) -> Track {
        if self.count == 0 {
            return self.track;
        }
        let entry = |k: usize| self.history[(self.head + HISTORY - k) % HISTORY];
        let (newest_t, newest) = entry(0);
        if t >= newest_t {
            return newest;
        }
        for k in 1..self.count {
            let (t0, a) = entry(k);
            if t0 <= t {
                let (t1, b) = entry(k - 1);
                if !(a.voiced && b.voiced) || t1 <= t0 {
                    return a;
                }
                let f = (t - t0) as f32 / (t1 - t0) as f32;
                return Track { voiced: true, pitch: a.pitch + (b.pitch - a.pitch) * f, center: a.center + (b.center - a.center) * f };
            }
        }
        entry(self.count - 1).1
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const HOP_S: f32 = 0.003;

    fn run(readings: impl IntoIterator<Item = Option<f32>>) -> (PitchTracker, Vec<Track>) {
        let mut t = PitchTracker::new(HOP_S);
        let out = readings.into_iter().enumerate().map(|(i, r)| t.push(r, i as u64 * 144)).collect();
        (t, out)
    }

    /// A small deterministic jitter, +/- `cents`.
    fn jitter(i: usize, cents: f32) -> f32 {
        let x = ((i as u32).wrapping_mul(2_654_435_761) >> 8) as f32 / (1u32 << 24) as f32;
        (x - 0.5) * 2.0 * cents / 100.0
    }

    #[test]
    fn removes_jitter_and_keeps_the_note() {
        let (_, out) = run((0..400).map(|i| Some(60.0 + jitter(i, 15.0))));
        let tail = &out[100..];
        let worst = tail.iter().map(|t| (t.pitch - 60.0).abs()).fold(0.0f32, f32::max);
        assert!(worst < 0.06, "pitch wanders {worst}");
        let worst = tail.iter().map(|t| (t.center - 60.0).abs()).fold(0.0f32, f32::max);
        assert!(worst < 0.03, "center wanders {worst}");
    }

    #[test]
    fn keeps_vibrato_in_pitch_but_not_in_center() {
        // 5.5 Hz vibrato, +/- 50 cents
        let (_, out) = run((0..1000).map(|i| Some(62.0 + 0.5 * (std::f32::consts::TAU * 5.5 * i as f32 * HOP_S).sin())));
        let range = |f: &dyn Fn(&Track) -> f32| {
            let v: Vec<f32> = out[300..].iter().map(f).collect();
            v.iter().cloned().fold(f32::MIN, f32::max) - v.iter().cloned().fold(f32::MAX, f32::min)
        };
        let pitch = range(&|t| t.pitch);
        let center = range(&|t| t.center);
        assert!(pitch > 0.75, "vibrato in pitch {pitch}");
        assert!(center < 0.35, "vibrato in center {center}");
    }

    #[test]
    fn ignores_stray_octave_readings() {
        let mut readings: Vec<Option<f32>> = (0..200).map(|_| Some(57.0)).collect();
        for i in [80, 81, 120, 150, 151, 152] {
            readings[i] = Some(69.0);
        }
        let (_, out) = run(readings);
        assert!(out[40..].iter().all(|t| t.voiced && (t.pitch - 57.0).abs() < 0.05));
    }

    #[test]
    fn follows_a_real_jump_after_confirming_it() {
        let (_, out) = run((0..200).map(|i| Some(if i < 100 { 60.0 } else { 65.0 })));
        assert!((out[99].pitch - 60.0).abs() < 0.01);
        assert!((out[103].pitch - 60.0).abs() < 0.01, "followed too soon");
        assert!((out[110].pitch - 65.0).abs() < 0.01, "{}", out[110].pitch);
        assert!((out[110].center - 65.0).abs() < 0.01);
    }

    #[test]
    fn center_follows_a_new_note_quickly() {
        // A two-semitone step (under the jump threshold): the center gets there within 60 ms
        let (_, out) = run((0..200).map(|i| Some(if i < 100 { 60.0 } else { 62.0 })));
        assert!((out[100 + 20].center - 62.0).abs() < 0.15, "{}", out[120].center);
    }

    #[test]
    fn holds_the_voice_through_short_dropouts() {
        let readings = (0..300).map(|i| if (100..108).contains(&i) { None } else { Some(64.0) });
        let (_, out) = run(readings);
        assert!(out[20..].iter().all(|t| t.voiced));
        let (_, out) = run((0..300).map(|i| if i >= 100 { None } else { Some(64.0) }));
        assert!(!out[120].voiced);
    }

    #[test]
    fn needs_a_held_pitch_to_start() {
        let readings = [Some(60.0), Some(70.0), Some(55.0), Some(64.0), Some(64.1), Some(64.0), Some(64.0)];
        let (_, out) = run(readings);
        assert!(!out[3].voiced);
        assert!(out[6].voiced && (out[6].pitch - 64.0).abs() < 0.2);
    }

    #[test]
    fn looks_up_and_interpolates_by_time() {
        let (t, _) = run((0..100).map(|i| Some(60.0 + i as f32 * 0.01)));
        let a = t.at(50 * 144);
        let b = t.at(50 * 144 + 72);
        let c = t.at(51 * 144);
        assert!(a.pitch < b.pitch && b.pitch < c.pitch);
        assert_eq!(t.at(10_000_000), t.latest());
    }
}
