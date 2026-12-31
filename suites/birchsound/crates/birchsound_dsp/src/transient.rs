//! Finding transients per frequency and turning them into cuts or boosts.
//!
//! A band holds a transient while it is louder than it was at any moment of the recent past. The
//! comparison with the loudest recent level, taken a whole window earlier and over neighboring
//! bands too, follows the onset measure of S. Boeck and G. Widmer, "Maximum Filter Vibrato
//! Suppression for Onset Detection" (DAFx-13, 2013): steady noise, the pulses of a voice and
//! gliding notes all stay below their own recent maximum. Working per band rather than on the
//! whole sound follows A. Roebel, "A new approach to transient processing in the phase vocoder"
//! (DAFx-03, 2003).
//!
//! Telling hits from the start of notes uses the observation behind harmonic/percussive
//! separation (D. FitzGerald, "Harmonic/Percussive Separation using Median Filtering", DAFx-10,
//! 2010): hits are smooth across frequency, notes have ridges at their harmonics. The second
//! clue is that hits arrive faster. The limits were set on recordings of singing, see
//! `examples/crisper_lab.rs`.
//!
//! The strength curves, the decay and all numbers are our own.

use crate::curve::FLOOR_DB;
use crate::detect::knee;
use crate::grid::{band_hz, smooth, Bands, BANDS};
use crate::power_db;

pub const MAX_CUT_DB: f32 = 40.0;
pub const MAX_BOOST_DB: f32 = 24.0;

/// Blocks between a frame and the newest one it is compared to: one analysis window.
pub const LAG: usize = 8;
/// How far back the comparison reaches, in seconds, at high and at low frequencies.
const HOLD_S: f32 = 0.025;
const HOLD_LOW_S: f32 = 0.055;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Tuning {
    /// All 0..10.
    pub sensitivity: f32,
    pub sharpness: f32,
    pub decay: f32,
    /// -10 (longer in the lows) to 10 (longer in the highs).
    pub decay_tilt: f32,
    /// 0..1.
    pub ignore_notes: f32,
}

impl Default for Tuning {
    fn default() -> Self {
        Self { sensitivity: 5.0, sharpness: 5.0, decay: 3.0, decay_tilt: -2.0, ignore_notes: 0.0 }
    }
}

/// Width of a cut or boost, in octaves.
pub fn width_octaves(sharpness: f32) -> f32 {
    1.6 * (-0.42 * sharpness).exp2()
}

/// Time for a change to fall to about a third (in dB), in seconds.
pub fn decay_seconds(decay: f32, tilt: f32, hz: f32) -> f32 {
    0.0015 * (0.95 * decay).exp2() * (hz / 1000.0).powf(0.06 * tilt).clamp(0.15, 6.0)
}

/// How far a band has to rise to count, in dB.
pub fn threshold_db(sensitivity: f32) -> f32 {
    18.0 - 1.6 * sensitivity
}

/// Per-band values derived from [`Tuning`], recomputed when it changes.
pub struct Shape {
    key: Option<(Tuning, f32)>,
    width: Bands,
    keep: Bands,
}

impl Default for Shape {
    fn default() -> Self {
        Self { key: None, width: [0.4; BANDS], keep: [0.0; BANDS] }
    }
}

impl Shape {
    pub fn update(&mut self, t: &Tuning, hop_s: f32) {
        if self.key == Some((*t, hop_s)) {
            return;
        }
        self.key = Some((*t, hop_s));
        self.width.fill(width_octaves(t.sharpness));
        for (b, k) in self.keep.iter_mut().enumerate() {
            *k = (-hop_s / decay_seconds(t.decay, t.decay_tilt, band_hz(b))).exp();
        }
    }
}

/// The loudest level of the recent past per band, up to one window ago.
struct Recent {
    /// Block maxima, newest at `at`.
    blocks: Vec<Bands>,
    at: usize,
    part: Bands,
    hops: usize,
    /// How many bands reach back this many blocks.
    reach: Vec<usize>,
    level: Bands,
}

const SILENCE: f32 = -160.0;

impl Recent {
    /// `block_s` is the time per block.
    fn new(block_s: f32) -> Self {
        let hold = |b: usize| {
            let low = (1.0 - (band_hz(b) / 60.0).log2() / 2.5).clamp(0.0, 1.0);
            ((HOLD_S + (HOLD_LOW_S - HOLD_S) * low) / block_s).ceil() as usize
        };
        let most = hold(0);
        Self {
            blocks: vec![[SILENCE; BANDS]; LAG + most],
            at: 0,
            part: [SILENCE; BANDS],
            hops: 0,
            reach: (0..most).map(|k| (0..BANDS).take_while(|&b| hold(b) > k).count()).collect(),
            level: [SILENCE; BANDS],
        }
    }

    fn reset(&mut self) {
        self.blocks.fill([SILENCE; BANDS]);
        self.part = [SILENCE; BANDS];
        self.level = [SILENCE; BANDS];
        self.hops = 0;
    }

    /// The block `k` before the newest complete one.
    fn back(&self, k: usize) -> &Bands {
        &self.blocks[(self.at + self.blocks.len() - k) % self.blocks.len()]
    }

    fn push(&mut self, level: &Bands, hops_per_block: usize) {
        for (p, l) in self.part.iter_mut().zip(level) {
            *p = p.max(*l);
        }
        self.hops += 1;
        if self.hops < hops_per_block {
            return;
        }
        self.hops = 0;
        let n = self.blocks.len();
        self.at = (self.at + 1) % n;
        self.blocks[self.at] = self.part;
        self.part = [SILENCE; BANDS];
        let mut most = [SILENCE; BANDS];
        for (k, &bands) in self.reach.iter().enumerate() {
            let block = &self.blocks[(self.at + 2 * n - (LAG - 1) - k) % n];
            for (m, v) in most[..bands].iter_mut().zip(block) {
                *m = m.max(*v);
            }
        }
        // Over the neighbors, so a gliding note doesn't count as new
        for b in 0..BANDS {
            let near = &most[b.saturating_sub(2)..(b + 3).min(BANDS)];
            self.level[b] = near.iter().fold(SILENCE, |m, v| m.max(*v));
        }
    }
}

pub struct Frame<'a> {
    pub power: &'a Bands,
    /// Boost rather than cut.
    pub boost: bool,
    /// Depth 0..10.
    pub depth: f32,
    /// Depth curve in dB, and its direction (1, or -1 where a node flips it).
    pub curve: &'a Bands,
    pub turn: &'a Bands,
    /// Scales the changes (stereo focus).
    pub amount: f32,
    pub hop_s: f32,
    pub hops_per_block: usize,
}

/// The state of one channel's detection.
pub struct Detector {
    recent: Recent,
    /// The loudest band lately, so that what is far below the program counts as silence.
    program: f32,
    /// How far each band rises above its recent past, averaged over the width; in dB.
    pub rise: Bands,
    /// The resulting change per band in dB: boosts positive, cuts negative.
    pub gain: Bands,
    /// How sure it is that the rise in progress is a hit and not a note (0..1).
    hit: Bands,
    /// Time since the rise began, in seconds.
    since: Bands,
    block_s: f32,
    /// Ripple across frequency, in dB, above which a sound counts as a note.
    ridges: f32,
}

impl Detector {
    /// `block_s` is the time per block; `ridges` is typical for the window length: how uneven the
    /// spectrum is halfway between hits and notes, in dB.
    pub fn new(block_s: f32, ridges: f32) -> Self {
        Self { recent: Recent::new(block_s), program: SILENCE, rise: [0.0; BANDS], gain: [0.0; BANDS], hit: [0.0; BANDS], since: [0.0; BANDS], block_s, ridges }
    }

    pub fn reset(&mut self) {
        self.recent.reset();
        self.program = SILENCE;
        self.rise.fill(0.0);
        self.gain.fill(0.0);
        self.hit.fill(0.0);
        self.since.fill(0.0);
    }

    pub fn process(&mut self, f: &Frame, t: &Tuning, shape: &Shape) {
        // A twelfth of an octave tames the ripple of noise a little
        let mut level = *f.power;
        smooth(&mut level, &[1.0 / 12.0; BANDS]);
        level.iter_mut().for_each(|l| *l = power_db(*l));
        let loudest = level.iter().fold(SILENCE, |m, v| m.max(*v));
        self.program = loudest.max(self.program - 12.0 * f.hop_s);
        let floor = (self.program - 72.0).max(-120.0);

        let mut rise = [0.0; BANDS];
        for ((r, l), past) in rise.iter_mut().zip(&level).zip(&self.recent.level) {
            *r = (l.max(floor) - past.max(floor)).clamp(-12.0, 40.0);
        }
        if t.ignore_notes > 0.0 {
            self.spare_notes(&level, floor, &mut rise, t.ignore_notes, f.hop_s);
        }
        self.recent.push(&level, f.hops_per_block);
        smooth(&mut rise, &shape.width);
        self.rise = rise;

        let threshold = threshold_db(t.sensitivity);
        for b in 0..BANDS {
            let curve = f.curve[b];
            let depth = if curve <= FLOOR_DB + 1.0 { 0.0 } else { (f.depth * (curve * (std::f32::consts::LN_10 / 20.0)).exp()).min(20.0) } * f.amount;
            let up = if f.boost { f.turn[b] } else { -f.turn[b] };
            let excess = knee(rise[b] - threshold, 2.0);
            let target = if excess <= 0.0 || depth <= 0.0 { 0.0 } else { change_db(rise[b], excess, depth, up > 0.0) * up.abs() };
            let held = self.gain[b] * shape.keep[b];
            self.gain[b] = if target.abs() >= held.abs() { target } else { held };
            if self.gain[b].abs() < 0.01 {
                self.gain[b] = 0.0;
            }
        }
    }

    /// Lowers the rises that look like the start of a note: slow, or with ridges at harmonics.
    fn spare_notes(&mut self, level: &Bands, floor: f32, rise: &mut Bands, amount: f32, hop_s: f32) {
        let before = self.recent.back(2);
        let mut jump: Bands = std::array::from_fn(|b| level[b].max(floor) - before[b].max(floor));
        let mut whole = rise.map(|r| r.max(0.0));
        let clear = level.map(|l| l.max(floor));
        let mut around = clear;
        smooth(&mut around, &[0.5; BANDS]);
        let mut ripple: Bands = std::array::from_fn(|b| (clear[b] - around[b]).powi(2));
        smooth(&mut jump, &[1.0; BANDS]);
        smooth(&mut whole, &[1.0; BANDS]);
        smooth(&mut ripple, &[2.0; BANDS]);
        for b in 0..BANDS {
            if whole[b] < 3.0 {
                (self.hit[b], self.since[b]) = (0.0, 0.0);
            } else if whole[b] > 6.0 && self.since[b] < 2.5 * self.block_s {
                let fast = ((jump[b] / whole[b] - 0.6) / 0.25).clamp(0.0, 1.0);
                let even = ((1.1 - ripple[b].sqrt() / self.ridges) / 0.25).clamp(0.0, 1.0);
                // The first moments decide, and the verdict stands until the rise is over: later
                // on, a hit isn't rising anymore. Any start out of silence looks fast in dB, so
                // the clock only starts at a clear rise
                self.hit[b] = fast * even;
                if whole[b] > 11.0 {
                    self.since[b] += hop_s;
                }
            }
            if rise[b] > 0.0 {
                rise[b] *= 1.0 - amount * (1.0 - self.hit[b]);
            }
        }
    }

    /// Averages the state of two channels, for when their meaning changes.
    pub fn merge(a: &mut Self, b: &mut Self) {
        for (x, y) in a.gain.iter_mut().zip(&mut b.gain) {
            let m = 0.5 * (*x + *y);
            (*x, *y) = (m, m);
        }
    }
}

/// The change for a rise of `rise` dB that is `excess` dB over the threshold. Cuts take the rise
/// away, all of it at Depth 8; boosts add up to 9 dB at Depth 5, less for small rises.
fn change_db(rise: f32, excess: f32, depth: f32, boost: bool) -> f32 {
    // Fades in over the first few dB, so the threshold isn't a cliff
    let sure = (excess / 5.0).min(1.0);
    if boost {
        (1.8 * depth * (1.0 - (-rise / 9.0).exp()) * sure).min(MAX_BOOST_DB)
    } else {
        // Compressed: a hit out of silence rises by all of its height
        let fair = 24.0 * (rise / 24.0).ln_1p();
        -(fair * 0.125 * depth * sure).min(MAX_CUT_DB)
    }
}
