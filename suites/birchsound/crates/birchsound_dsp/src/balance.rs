//! Evening out the tone: how far each part of the spectrum is from the input's own trend, and what
//! to do about it.
//!
//! The trend is a straight line through the level per octave, fitted to the incoming sound itself
//! by weighted least squares (spectral slope as a description of timbre: G. Peeters et al., "The
//! Timbre Toolbox: Extracting Audio Descriptors from Musical Signals", JASA 130(5), 2011). What
//! lies above the line is turned down, what lies below is raised, so a dark sound stays dark and a
//! bright one bright. The tone controls bend the line. The squash stage is a multiband compressor
//! around a threshold that follows the ear's sensitivity (the A-weighting curve of IEC 61672, at
//! reduced strength). The curves, ballistics and noise guard are our own.

use crate::detect::{knee, Onsets};
use crate::grid::{band_hz, smooth, Bands, BANDS, PER_OCTAVE};
use crate::power_db;

pub const TONES: usize = 4;
/// The most the correction can do either way, in dB.
pub const MAX_DB: f32 = 24.0;
/// Amount values above this squash.
pub const SQUASH_FROM: f32 = 7.0;
pub const LOWEST_HZ: f32 = 20.0;
pub const HIGHEST_HZ: f32 = 20_000.0;

/// One tone control.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Tone {
    pub on: bool,
    /// -10..10 per channel.
    pub level: [f32; 2],
    pub hz: f32,
}

pub const DEFAULT_TONES: [Tone; TONES] = [
    Tone { on: true, level: [0.0; 2], hz: 120.0 },
    Tone { on: true, level: [0.0; 2], hz: 400.0 },
    Tone { on: true, level: [0.0; 2], hz: 2500.0 },
    Tone { on: true, level: [0.0; 2], hz: 9000.0 },
];

/// The part of the spectrum that is processed.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Range {
    pub low: f32,
    pub high: f32,
    /// Process everything but the middle.
    pub exclude: bool,
}

impl Default for Range {
    fn default() -> Self {
        Self { low: LOWEST_HZ, high: HIGHEST_HZ, exclude: false }
    }
}

impl Range {
    /// How much of the processing each band gets, 0..1.
    pub fn weights(&self) -> Bands {
        let (low, high) = (self.low.min(self.high), self.high.max(self.low));
        // 12 dB per octave, up to 24 when the edges are close
        let apart = ((high / low).log2() / 3.0).clamp(0.0, 1.0);
        let slope = 4.0 - 2.0 * apart;
        let (open_low, open_high) = (low <= LOWEST_HZ * 1.02, high >= HIGHEST_HZ * 0.98);
        std::array::from_fn(|b| {
            let hz = band_hz(b);
            if self.exclude {
                let below = if open_low { 0.0 } else { 1.0 / (1.0 + (hz / low).powf(slope)) };
                let above = if open_high { 0.0 } else { 1.0 / (1.0 + (high / hz).powf(slope)) };
                (below + above).min(1.0)
            } else {
                let from = if open_low { 1.0 } else { 1.0 / (1.0 + (low / hz).powf(slope)) };
                let to = if open_high { 1.0 } else { 1.0 / (1.0 + (hz / high).powf(slope)) };
                from * to
            }
        })
    }
}

/// How much of the way to the trend the sound is moved. Finer steps below 3.
pub fn strength(amount: f32) -> f32 {
    let a = amount.clamp(0.0, 10.0);
    if a <= SQUASH_FROM {
        0.75 * (a / SQUASH_FROM).powf(1.5)
    } else {
        0.75 + 0.15 * (a - SQUASH_FROM) / (10.0 - SQUASH_FROM)
    }
}

/// 0..1 over the squash range.
pub fn squash(amount: f32) -> f32 {
    ((amount - SQUASH_FROM) / (10.0 - SQUASH_FROM)).clamp(0.0, 1.0)
}

/// Tone level (-10..10) to dB of offset, finer near the middle.
pub fn tone_db(level: f32) -> f32 {
    18.0 * level.signum() * (level.abs() / 10.0).powf(1.5)
}

/// Where a tone control works: wide bells that overlap, open toward the ends for the outer two.
fn tone_shape(i: usize, hz: f32, center: f32) -> f32 {
    let x = (hz / center).log2();
    if (i == 0 && x < 0.0) || (i == TONES - 1 && x > 0.0) {
        1.0
    } else {
        (-(x / 1.3) * (x / 1.3)).exp()
    }
}

/// What one tone control adds to the target, in dB. Raising one area lowers the others a little,
/// so the balance changes and not the level.
pub fn tone_curve(i: usize, tone: &Tone, channel: usize, range: &Bands) -> Bands {
    let level = if tone.on { tone_db(tone.level[channel]) } else { 0.0 };
    if level == 0.0 {
        return [0.0; BANDS];
    }
    let mut v: Bands = std::array::from_fn(|b| level * tone_shape(i, band_hz(b), tone.hz));
    let total: f32 = range.iter().sum();
    let mean = v.iter().zip(range).map(|(v, w)| v * w).sum::<f32>() / total.max(1.0);
    v.iter_mut().for_each(|v| *v -= mean);
    v
}

/// Response of the ear at moderate levels, in dB relative to 1 kHz (A-weighting).
fn ear_db(hz: f32) -> f32 {
    let f2 = hz * hz;
    let r = 12194f32.powi(2) * f2 * f2 / ((f2 + 20.6 * 20.6) * ((f2 + 107.7 * 107.7) * (f2 + 737.9 * 737.9)).sqrt() * (f2 + 12194f32.powi(2)));
    20.0 * r.log10() + 2.0
}

/// Everything that shapes the correction.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Tuning {
    /// 0..10 each.
    pub attack: f32,
    pub release: f32,
    pub tones: [Tone; TONES],
    pub range: Range,
    /// Resolve more detail.
    pub fine: bool,
}

impl Default for Tuning {
    fn default() -> Self {
        Self { attack: 4.0, release: 4.0, tones: DEFAULT_TONES, range: Range::default(), fine: false }
    }
}

pub fn attack_seconds(v: f32) -> f32 {
    0.004 * (0.75 * v).exp2()
}

pub fn release_seconds(v: f32) -> f32 {
    0.015 * (0.72 * v).exp2()
}

/// Per-band values derived from [`Tuning`], recomputed when it changes.
pub struct Shape {
    key: Option<(Tuning, f32)>,
    /// Octaves of power averaged per band, and of the smoothing after that.
    width: Bands,
    soften: Bands,
    average: Bands,
    attack: Bands,
    release: Bands,
    /// The attack and release of the overall level.
    level: [f32; 2],
    pub range: Bands,
    /// The tone controls together, per channel.
    pub tone: [Bands; 2],
    threshold: Bands,
    knee: Bands,
}

/// Level per band of ordinary music at -18 LUFS: where squashing neither raises nor lowers.
const THRESHOLD_DB: f32 = -41.0;

impl Default for Shape {
    fn default() -> Self {
        let ear: Bands = std::array::from_fn(|b| ear_db(band_hz(b)).clamp(-30.0, 2.0));
        Self {
            key: None,
            width: [1.0; BANDS],
            soften: [0.7; BANDS],
            average: [1.0; BANDS],
            attack: [1.0; BANDS],
            release: [1.0; BANDS],
            level: [1.0; 2],
            range: [1.0; BANDS],
            tone: [[0.0; BANDS]; 2],
            // Where the ear is less sensitive: a higher threshold and a harder knee
            threshold: ear.map(|e| THRESHOLD_DB - 0.35 * e),
            knee: ear.map(|e| (10.0 + 0.35 * e).max(2.0)),
        }
    }
}

impl Shape {
    pub fn update(&mut self, t: &Tuning, hop_s: f32) {
        if self.key == Some((*t, hop_s)) {
            return;
        }
        self.key = Some((*t, hop_s));
        let step = |seconds: f32| 1.0 - (-hop_s / seconds.max(1e-5)).exp();
        let (attack, release) = (attack_seconds(t.attack), release_seconds(t.release));
        self.level = [step(attack), step(release)];
        self.range = t.range.weights();
        for b in 0..BANDS {
            let hz = band_hz(b);
            // The harmonics of a low note are up to an octave apart, so the lows need a wider view
            let low = 1.0 / (1.0 + (hz / 500.0).powi(2));
            self.width[b] = if t.fine { 0.5 + 0.7 * low } else { 0.8 + 1.0 * low };
            self.soften[b] = if t.fine { 0.4 + 0.3 * low } else { 0.6 + 0.4 * low };
            let speed = (1000.0 / hz).powf(0.25);
            self.average[b] = step(0.010 * speed);
            self.attack[b] = step(attack * speed);
            self.release[b] = step(release * speed);
        }
        for (c, sum) in self.tone.iter_mut().enumerate() {
            sum.fill(0.0);
            for (i, tone) in t.tones.iter().enumerate() {
                for (s, v) in sum.iter_mut().zip(tone_curve(i, tone, c, &self.range)) {
                    *s += v;
                }
            }
        }
    }
}

/// Steepest trends that still count as the character of a sound, in dB per octave against pink
/// noise.
const SLOPES: [f32; 2] = [-9.0, 6.0];

/// The line through the levels: its value at the middle of the grid and its slope per octave.
fn trend(level_db: &Bands, range: &Bands) -> (f32, f32) {
    let top = level_db.iter().zip(range).map(|(l, w)| if *w > 0.3 { *l } else { -160.0 }).fold(-160.0, f32::max);
    let (mut n, mut sx, mut sy, mut sxx, mut sxy) = (1e-6f32, 0.0, 0.0, 0.0, 0.0);
    for b in 0..BANDS {
        // Parts with nothing in them don't bend the line
        let w = range[b] * ((level_db[b] - top + 60.0) / 40.0).clamp(0.0, 1.0).powi(2);
        let x = octaves(b);
        let y = level_db[b].max(top - 60.0) - top;
        n += w;
        sx += w * x;
        sy += w * y;
        sxx += w * x * x;
        sxy += w * x * y;
    }
    let (mx, my) = (sx / n, sy / n);
    // The added term keeps the slope calm when the sound covers little of the spectrum
    let slope = ((sxy / n - mx * my) / (sxx / n - mx * mx + 0.4)).clamp(SLOPES[0], SLOPES[1]);
    (top + my - slope * mx, slope)
}

/// Distance of a band from the middle of the grid.
#[inline]
pub fn octaves(b: usize) -> f32 {
    (b as f32 - 0.5 * BANDS as f32) / PER_OCTAVE
}

pub struct Frame<'a> {
    /// Power per 1/24 octave.
    pub power: &'a Bands,
    pub quick: &'a Bands,
    pub channel: usize,
    /// 0..10.
    pub amount: f32,
    /// Gain into the squash stage, in dB.
    pub calibration: f32,
    /// Scales the correction (stereo focus).
    pub focus: f32,
    /// 0..1 each.
    pub noise_guard: f32,
    pub transients: f32,
    pub hop_s: f32,
}

/// The state of one channel.
pub struct Balancer {
    level: Bands,
    /// Followed distance from the trend.
    residual: Bands,
    /// Followed trend: level in the middle, and slope.
    trend: (f32, f32),
    /// The loudest band of the recent past.
    program: f32,
    onsets: Onsets,
    started: bool,
    /// Measured level per band in dB, for display.
    pub level_db: Bands,
    /// The correction in dB, before any limit.
    pub gain: Bands,
    /// Average squash gain change in dB.
    pub squashed: f32,
}

impl Default for Balancer {
    fn default() -> Self {
        Self {
            level: [0.0; BANDS],
            residual: [0.0; BANDS],
            trend: (-160.0, 0.0),
            program: -160.0,
            onsets: Onsets::default(),
            started: false,
            level_db: [-160.0; BANDS],
            gain: [0.0; BANDS],
            squashed: 0.0,
        }
    }
}

/// Fades from 0 to 1 over 12 dB above `from`.
#[inline]
fn above(level: f32, from: f32) -> f32 {
    ((level - from) / 12.0).clamp(0.0, 1.0)
}

impl Balancer {
    pub fn process(&mut self, f: &Frame, s: &Shape) {
        for ((l, p), a) in self.level.iter_mut().zip(f.power).zip(&s.average) {
            *l += (p - *l) * a;
        }
        for (l, p) in self.level_db.iter_mut().zip(&self.level) {
            *l = power_db(*p);
        }
        // Averaging power: the gaps between harmonics count for little
        let mut broad = self.level;
        smooth(&mut broad, &s.width);
        let mut level = broad.map(power_db);
        smooth(&mut level, &s.soften);

        let loudest = level.iter().fold(-160.0f32, |m, v| m.max(*v));
        let rise = 1.0 - (-f.hop_s / 0.03).exp();
        self.program = if loudest > self.program { self.program + (loudest - self.program) * rise } else { (self.program - 3.0 * f.hop_s).max(loudest) };
        // In a pause everything holds still instead of adapting to the noise
        let floor = (self.program - (80.0 - 50.0 * f.noise_guard)).max(-96.0);
        let guard_from = if f.noise_guard > 0.0 { floor } else { -96.0 };
        let present = above(loudest, guard_from.max(-90.0));

        let (mid, slope) = trend(&level, &s.range);
        if !self.started && present > 0.0 {
            self.started = true;
            self.trend = (mid, slope);
        }
        let a = s.level[if mid > self.trend.0 { 0 } else { 1 }];
        self.trend.0 += (mid - self.trend.0) * a;
        self.trend.1 += (slope - self.trend.1) * a * present;

        self.onsets.track(f.quick, f.hop_s);
        let (strength, q) = (strength(f.amount), squash(f.amount));
        let (mut sum, mut weight) = (0.0, 1e-6);
        let mut wanted = [0.0; BANDS];
        for b in 0..BANDS {
            let now = (level[b] - mid - slope * octaves(b)).clamp(-40.0, 40.0);
            let r = &mut self.residual[b];
            *r += (now - *r) * if now > *r { s.attack[b] } else { s.release[b] } * present;

            // Far below the trend there is no dip to fill but no sound at all
            let filled = ((*r + 28.0) / 18.0).clamp(0.0, 1.0);
            let even = -15.0 * (*r / 15.0).tanh();
            let gain = &mut wanted[b];
            *gain = strength * (s.tone[f.channel][b] + even * filled);
            if q > 0.0 {
                let line = self.trend.0 + self.trend.1 * octaves(b);
                let x = line + *r + *gain + f.calibration - s.threshold[b];
                let down = -0.75 * q * knee(x, s.knee[b]);
                let under = knee(-x, s.knee[b]);
                // Raising stops where the sound does
                let up = 0.6 * q * filled * under.min(18.0) * ((50.0 - under) / 25.0).clamp(0.0, 1.0);
                *gain += down + up;
                sum += s.range[b] * (up - down);
                weight += s.range[b];
            }
        }
        // No edges where the sound itself has one
        smooth(&mut wanted, &s.soften);
        for b in 0..BANDS {
            let mut gain = wanted[b];
            gain *= above(level[b], -96.0);
            if gain > 0.0 {
                gain *= above(level[b], guard_from);
            }
            let relax = if f.transients > 0.0 { 1.0 - f.transients * self.onsets.at(b) } else { 1.0 };
            self.gain[b] = (gain * s.range[b] * f.focus * relax).clamp(-MAX_DB, MAX_DB);
        }
        self.squashed = sum / weight * f.focus;
    }

    pub fn trend(&self) -> (f32, f32) {
        self.trend
    }

    /// Averages the state of two channels, for when their meaning changes.
    pub fn merge(a: &mut Self, b: &mut Self) {
        for (x, y) in a.residual.iter_mut().chain(&mut a.level).zip(b.residual.iter_mut().chain(&mut b.level)) {
            let m = 0.5 * (*x + *y);
            (*x, *y) = (m, m);
        }
    }
}
