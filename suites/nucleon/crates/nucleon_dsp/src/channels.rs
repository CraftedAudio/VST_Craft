//! Channel processing modes: how a module's two parameter sets map onto the signal.
//!
//! - **Stereo**: one set processes both channels.
//! - **Mid/Side**: set A processes the mid, set B the side.
//! - **Left/Right**: set A the left channel, set B the right.
//! - **Transient/Sustain**: the signal is split into a transient and a sustain part (by a
//!   smooth, stereo-linked gain mask, so the two parts always add back up to exactly the input);
//!   set A processes the transients, set B the sustain, both in stereo.
//!
//! [`Router`] splits a block into lanes, the module processes each lane with its own settings,
//! and the router merges them back.

use crate::util::{coef, MAX_BLOCK};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ChannelMode {
    #[default]
    Stereo,
    MidSide,
    LeftRight,
    TransientSustain,
}

impl ChannelMode {
    pub fn lanes(self) -> usize {
        if self == ChannelMode::Stereo {
            1
        } else {
            2
        }
    }

    /// Channels per lane.
    pub fn lane_channels(self) -> usize {
        match self {
            ChannelMode::Stereo | ChannelMode::TransientSustain => 2,
            _ => 1,
        }
    }

    pub fn lane_names(self) -> [&'static str; 2] {
        match self {
            ChannelMode::Stereo => ["Stereo", ""],
            ChannelMode::MidSide => ["Mid", "Side"],
            ChannelMode::LeftRight => ["Left", "Right"],
            ChannelMode::TransientSustain => ["Transient", "Sustain"],
        }
    }
}

/// Splits a stereo signal into transients and sustain with a gain mask derived from fast and
/// slow envelopes of the (linked) level.
#[derive(Debug, Clone)]
pub struct TransientSplitter {
    fast: f32,
    slow: f32,
    mask: f32,
    c_fast_a: f32,
    c_fast_r: f32,
    c_slow_a: f32,
    c_slow_r: f32,
    c_mask_a: f32,
    c_mask_r: f32,
}

impl TransientSplitter {
    pub fn new(sample_rate: f32) -> Self {
        Self {
            fast: 0.0,
            slow: 0.0,
            mask: 0.0,
            c_fast_a: coef(0.3, sample_rate),
            c_fast_r: coef(20.0, sample_rate),
            c_slow_a: coef(25.0, sample_rate),
            c_slow_r: coef(200.0, sample_rate),
            c_mask_a: coef(0.5, sample_rate),
            c_mask_r: coef(40.0, sample_rate),
        }
    }

    pub fn reset(&mut self) {
        self.fast = 0.0;
        self.slow = 0.0;
        self.mask = 0.0;
    }

    /// The transient share (0..1) for the next frame.
    #[inline]
    pub fn next(&mut self, l: f32, r: f32) -> f32 {
        let x = l.abs().max(r.abs());
        let cf = if x > self.fast { self.c_fast_a } else { self.c_fast_r };
        self.fast += (x - self.fast) * cf;
        let cs = if x > self.slow { self.c_slow_a } else { self.c_slow_r };
        self.slow += (x - self.slow) * cs;
        // How far the fast envelope rises above the slow one. Steady tones ripple up to about
        // 2 dB (the slow detector averages), so the mask starts above that; 7 dB is all transient
        let ratio = self.fast / (self.slow + 1e-6);
        let target = ((ratio - 1.3) / 0.9).clamp(0.0, 1.0);
        let cm = if target > self.mask { self.c_mask_a } else { self.c_mask_r };
        self.mask += (target - self.mask) * cm;
        self.mask
    }
}

/// Lane buffers and the split/merge for one module.
pub struct Router {
    mode: ChannelMode,
    ts: TransientSplitter,
    lanes: [[Vec<f32>; 2]; 2],
    len: usize,
}

impl Router {
    pub fn new(sample_rate: f32) -> Self {
        Self {
            mode: ChannelMode::Stereo,
            ts: TransientSplitter::new(sample_rate),
            lanes: std::array::from_fn(|_| [vec![0.0; MAX_BLOCK], vec![0.0; MAX_BLOCK]]),
            len: 0,
        }
    }

    pub fn reset(&mut self) {
        self.ts.reset();
    }

    pub fn mode(&self) -> ChannelMode {
        self.mode
    }

    /// Fills the lanes from a block (at most [`MAX_BLOCK`] samples).
    pub fn split(&mut self, mode: ChannelMode, l: &[f32], r: &[f32]) {
        if mode != self.mode {
            self.mode = mode;
            self.ts.reset();
        }
        let n = l.len().min(MAX_BLOCK);
        self.len = n;
        let [a, b] = &mut self.lanes;
        match mode {
            ChannelMode::Stereo => {
                a[0][..n].copy_from_slice(&l[..n]);
                a[1][..n].copy_from_slice(&r[..n]);
            }
            ChannelMode::LeftRight => {
                a[0][..n].copy_from_slice(&l[..n]);
                b[0][..n].copy_from_slice(&r[..n]);
            }
            ChannelMode::MidSide => {
                for i in 0..n {
                    a[0][i] = (l[i] + r[i]) * 0.5;
                    b[0][i] = (l[i] - r[i]) * 0.5;
                }
            }
            ChannelMode::TransientSustain => {
                for i in 0..n {
                    let m = self.ts.next(l[i], r[i]);
                    a[0][i] = l[i] * m;
                    a[1][i] = r[i] * m;
                    b[0][i] = l[i] - a[0][i];
                    b[1][i] = r[i] - a[1][i];
                }
            }
        }
    }

    pub fn len(&self) -> usize {
        self.len
    }

    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    /// The buffers of a lane (the second one is unused when the lane has one channel).
    pub fn lane(&mut self, lane: usize) -> &mut [Vec<f32>; 2] {
        &mut self.lanes[lane]
    }

    /// Writes the lanes back into the block. `solo` keeps only one lane.
    pub fn merge(&mut self, l: &mut [f32], r: &mut [f32], solo: Option<usize>) {
        let n = self.len;
        let [a, b] = &self.lanes;
        let keep = |lane: usize| solo.is_none_or(|s| s == lane);
        let (ka, kb) = (if keep(0) { 1.0 } else { 0.0 }, if keep(1) { 1.0 } else { 0.0 });
        match self.mode {
            ChannelMode::Stereo => {
                l[..n].copy_from_slice(&a[0][..n]);
                r[..n].copy_from_slice(&a[1][..n]);
            }
            ChannelMode::LeftRight => {
                for i in 0..n {
                    l[i] = a[0][i] * ka;
                    r[i] = b[0][i] * kb;
                }
            }
            ChannelMode::MidSide => {
                for i in 0..n {
                    let (m, s) = (a[0][i] * ka, b[0][i] * kb);
                    l[i] = m + s;
                    r[i] = m - s;
                }
            }
            ChannelMode::TransientSustain => {
                for i in 0..n {
                    l[i] = a[0][i] * ka + b[0][i] * kb;
                    r[i] = a[1][i] * ka + b[1][i] * kb;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_mode_reconstructs() {
        let sr = 48_000.0;
        for mode in [ChannelMode::Stereo, ChannelMode::MidSide, ChannelMode::LeftRight, ChannelMode::TransientSustain] {
            let mut r = Router::new(sr);
            for blk in 0..20 {
                let l: Vec<f32> = (0..MAX_BLOCK).map(|i| (((blk * MAX_BLOCK + i) * 7919) % 1000) as f32 / 500.0 - 1.0).collect();
                let rr: Vec<f32> = l.iter().map(|v| v * 0.3 + 0.1).collect();
                let (mut ol, mut or) = (l.clone(), rr.clone());
                r.split(mode, &l, &rr);
                r.merge(&mut ol, &mut or, None);
                for i in 0..MAX_BLOCK {
                    assert!((ol[i] - l[i]).abs() < 1e-6 && (or[i] - rr[i]).abs() < 1e-6, "{mode:?}");
                }
            }
        }
    }

    #[test]
    fn transients_go_to_lane_a() {
        let sr = 48_000.0;
        let mut ts = TransientSplitter::new(sr);
        // Silence, then a sudden burst: the onset is mostly transient, the held part sustain
        let mut onset = 0.0f32;
        let mut held = 1.0f32;
        for i in 0..48_000 {
            let x = if i < 24_000 { 0.0 } else { 0.5 * (i as f32 * 0.05).sin() };
            let m = ts.next(x, x);
            if (24_010..24_200).contains(&i) {
                onset = onset.max(m);
            }
            if i > 40_000 {
                held = held.min(1.0 - m);
            }
        }
        assert!(onset > 0.8, "{onset}");
        assert!(held > 0.9, "{held}");
    }
}
