//! LFO timing (the clock of one band) and lane evaluation (wave, swing, chance, shift,
//! envelope, smoothing).

use super::compile::CLane;
use super::patch::{LfoMode, Timing, Trigger};
use super::util::{coef, Rng};
use super::wave::TABLE;

/// The host's transport at one sample.
#[derive(Debug, Clone, Copy)]
pub struct Frame {
    pub playing: bool,
    /// Position in quarter notes (while playing).
    pub beats: f64,
    /// Position in seconds (while playing).
    pub seconds: f64,
    pub bpm: f64,
    pub beats_per_bar: f64,
    /// Playback started at this sample.
    pub play_started: bool,
}

impl Default for Frame {
    fn default() -> Self {
        Self { playing: false, beats: 0.0, seconds: 0.0, bpm: 120.0, beats_per_bar: 4.0, play_started: false }
    }
}

/// One band's LFO clock.
#[derive(Debug, Clone, Copy)]
pub struct Clock {
    pub phase: f64,
    /// A one-shot is playing (looping off).
    pub running: bool,
    /// Triggered at least once since reset.
    pub triggered: bool,
    /// The played note's frequency (Pitch mode).
    pub note_hz: f64,
    /// The cycle length (seconds) at the last step.
    pub period_s: f64,
}

impl Default for Clock {
    fn default() -> Self {
        Self { phase: 0.0, running: false, triggered: false, note_hz: 261.63, period_s: 2.0 }
    }
}

impl Clock {
    pub fn reset(&mut self) {
        *self = Self { note_hz: self.note_hz, ..Self::default() };
    }

    /// The cycle frequency (Hz) for the timing and tempo.
    pub fn rate(&self, t: &Timing, f: &Frame) -> f64 {
        match t.mode {
            LfoMode::Beats => {
                let beats = t.beats(f.beats_per_bar).max(1e-6);
                f.bpm.max(1.0) / 60.0 / beats
            }
            LfoMode::Hertz => (t.hz as f64).clamp(0.005, 6000.0),
            LfoMode::Pitch => self.note_hz * 2f64.powi(t.transpose as i32),
        }
    }

    /// Restarts the cycle (MIDI or audio trigger).
    pub fn trigger(&mut self) {
        self.phase = 0.0;
        self.running = true;
        self.triggered = true;
    }

    /// Advances one sample and returns the phase (0..1).
    pub fn step(&mut self, t: &Timing, f: &Frame, sr: f64) -> f64 {
        let rate = self.rate(t, f);
        self.period_s = 1.0 / rate.max(1e-6);
        let inc = rate / sr;
        match t.trigger {
            Trigger::Sync => match t.mode {
                LfoMode::Beats if f.playing => {
                    let beats = t.beats(f.beats_per_bar).max(1e-6);
                    self.phase = (f.beats / beats).rem_euclid(1.0);
                }
                LfoMode::Hertz if f.play_started => {
                    self.phase = (f.seconds * rate).rem_euclid(1.0);
                }
                _ => self.phase = (self.phase + inc).rem_euclid(1.0),
            },
            Trigger::Midi | Trigger::Audio => {
                let end = (t.end as f64).clamp(0.0, 1.0);
                if t.looping {
                    self.phase = (self.phase + inc).rem_euclid(1.0);
                } else if self.running {
                    self.phase += inc;
                    if self.phase >= end {
                        self.phase = end;
                        self.running = false;
                    }
                } else {
                    // Idle one-shot: held at the end marker
                    self.phase = end.min(0.999_999);
                }
            }
        }
        self.phase
    }
}

/// Every second grid cell starts later by `swing` (up to three quarters of a cell).
#[inline]
pub fn swing_warp(phase: f32, cells: u32, swing: f32) -> f32 {
    if swing <= 0.0 || cells < 2 {
        return phase;
    }
    let pair = 2.0 / cells as f32;
    let k = (phase / pair).floor();
    let p = (phase - k * pair) / pair;
    let late = (0.75 * swing).min(0.75);
    let split = 0.5 * (1.0 + late);
    let q = if p < split { 0.5 * p / split } else { 0.5 + 0.5 * (p - split) / (1.0 - split) };
    (k + q) * pair
}

#[inline]
pub fn lookup(table: &[f32], phase: f32) -> f32 {
    let n = table.len();
    if n == 0 {
        return 0.0;
    }
    let f = phase.rem_euclid(1.0) * n as f32;
    let i = f as usize % n;
    let j = if i + 1 < n { i + 1 } else { i };
    let t = f - f.floor();
    table[i] + (table[j] - table[i]) * t
}

/// A lane's running state.
#[derive(Debug, Clone, Copy)]
pub struct LaneRt {
    cell: i32,
    pass: bool,
    rng: Rng,
    smoothed: f32,
    started: bool,
    /// The last value (0..1), after everything.
    pub value: f32,
    /// The last wave value before the envelope (for the display).
    pub wave_value: f32,
    /// A palette wave loaded by MIDI or automation, played instead of the lane's own.
    pub palette: Option<u8>,
    /// The lane hash when the palette wave was loaded.
    pub palette_since: u64,
}

impl LaneRt {
    pub fn new(seed: u32) -> Self {
        Self { cell: -1, pass: true, rng: Rng::new(seed), smoothed: 0.0, started: false, value: 0.0, wave_value: 0.0, palette: None, palette_since: 0 }
    }

    pub fn reset(&mut self) {
        self.cell = -1;
        self.pass = true;
        self.started = false;
    }

    /// The lane's value for this sample. `table` is the wave to play (the lane's own, or a
    /// palette wave), `shift` the control's offset, `env` the follower's output (0..).
    #[inline]
    #[allow(clippy::too_many_arguments)]
    pub fn eval(&mut self, l: &CLane, table: &[f32], phase: f32, shift: f32, env: f32, period_s: f32, sr: f32) -> f32 {
        let warped = swing_warp(phase, l.cells, l.swing);
        let mut raw = if table.len() == TABLE { lookup(table, warped) } else { l.neutral };
        if l.chance_on {
            let cell = ((warped * l.cells as f32) as i32).clamp(0, l.cells as i32 - 1);
            if cell != self.cell {
                self.cell = cell;
                let c = l.chance[cell as usize] as f32;
                self.pass = c >= 100.0 || self.rng.unit() * 100.0 < c;
            }
            if !self.pass {
                raw = l.neutral;
            }
        }
        let wave = (raw + shift).clamp(0.0, 1.0);
        self.wave_value = wave;
        let mut v = wave;
        if l.env.on {
            let amt = l.env.amount * l.env.depth.max(1) as f32;
            let e = env * amt;
            v = if l.env.duck {
                wave * (1.0 - e).clamp(0.0, 1.0) + l.env.shift
            } else if l.env.multiply {
                wave * e + l.env.shift
            } else {
                wave + e + l.env.shift
            };
            v = v.clamp(0.0, 1.0);
        }
        if l.smooth > 0.0 {
            let tau = l.smooth * l.smooth * period_s * 0.25;
            if !self.started {
                self.smoothed = v;
            }
            self.smoothed += (v - self.smoothed) * coef(tau, sr);
            v = self.smoothed;
        } else {
            self.smoothed = v;
        }
        self.started = true;
        self.value = v;
        v
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sculpt::compile::{render, CLane};
    use crate::sculpt::wave::Wave;

    #[test]
    fn sync_follows_the_song_position() {
        let mut c = Clock::default();
        let t = Timing::default(); // 1 bar
        let f = Frame { playing: true, beats: 6.0, ..Frame::default() };
        assert!((c.step(&t, &f, 48000.0) - 0.5).abs() < 1e-9);
    }

    #[test]
    fn one_shot_stops_at_the_end_marker() {
        let mut c = Clock::default();
        let t = Timing { trigger: Trigger::Midi, looping: false, end: 0.5, mode: LfoMode::Hertz, hz: 10.0, ..Timing::default() };
        let f = Frame::default();
        c.trigger();
        let mut last = 0.0;
        for _ in 0..48000 {
            last = c.step(&t, &f, 48000.0);
        }
        assert!((last - 0.5).abs() < 1e-9);
        assert!(!c.running);
    }

    #[test]
    fn swing_keeps_pairs_and_delays_the_offbeat() {
        assert!((swing_warp(0.0, 16, 1.0)).abs() < 1e-6);
        assert!((swing_warp(0.125, 16, 1.0) - 0.125).abs() < 1e-6);
        // The second cell of the first pair starts later than 1/16
        assert!(swing_warp(1.0 / 16.0, 16, 1.0) < 1.0 / 16.0);
        for i in 0..1000 {
            let p = i as f32 / 1000.0;
            let w = swing_warp(p, 8, 0.6);
            assert!((0.0..=1.0).contains(&w));
        }
    }

    #[test]
    fn chance_zero_plays_the_neutral_value() {
        let mut l = CLane { table: render(&Wave::flat(0.2)), neutral: 1.0, cells: 4, ..CLane::default() };
        l.chance = [0; 64];
        l.chance_on = true;
        let mut rt = LaneRt::new(1);
        let v = rt.eval(&l, &l.table.clone(), 0.1, 0.0, 0.0, 1.0, 48000.0);
        assert!((v - 1.0).abs() < 1e-6);
    }

    #[test]
    fn envelope_adds_and_multiplies() {
        let mut l = CLane { table: render(&Wave::flat(0.5)), ..CLane::default() };
        l.env.on = true;
        l.env.amount = 0.25; // x2 depth = 0.5
        let t = l.table.clone();
        let mut rt = LaneRt::new(1);
        assert!((rt.eval(&l, &t, 0.0, 0.0, 0.4, 1.0, 48000.0) - 0.7).abs() < 1e-5);
        l.env.multiply = true;
        assert!((rt.eval(&l, &t, 0.0, 0.0, 0.4, 1.0, 48000.0) - 0.1).abs() < 1e-5);
    }
}
