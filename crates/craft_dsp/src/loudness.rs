//! Momentary loudness (ITU-R BS.1770 K-weighting, 400 ms window).

use crate::filter::{Biquad, BiquadState};

/// K-weighting coefficients for a sample rate (the standard's two stages).
pub fn k_weighting(sample_rate: f64) -> [Biquad; 2] {
    // Stage 1: high shelf
    let (g, f0, q) = (3.999843853973347, 1681.974450955533, 0.7071752369554196);
    let k = (std::f64::consts::PI * f0 / sample_rate).tan();
    let vh = 10f64.powf(g / 20.0);
    let vb = vh.powf(0.4996667741545416);
    let a0 = 1.0 + k / q + k * k;
    let shelf = Biquad {
        b0: (vh + vb * k / q + k * k) / a0,
        b1: 2.0 * (k * k - vh) / a0,
        b2: (vh - vb * k / q + k * k) / a0,
        a1: 2.0 * (k * k - 1.0) / a0,
        a2: (1.0 - k / q + k * k) / a0,
    };
    // Stage 2: RLB high-pass
    let (f0, q) = (38.13547087602444, 0.5003270373238773);
    let k = (std::f64::consts::PI * f0 / sample_rate).tan();
    let a0 = 1.0 + k / q + k * k;
    let hp = Biquad {
        b0: 1.0,
        b1: -2.0,
        b2: 1.0,
        a1: 2.0 * (k * k - 1.0) / a0,
        a2: (1.0 - k / q + k * k) / a0,
    };
    [shelf, hp]
}

const SLOTS: usize = 40; // 40 x 10 ms = 400 ms

/// Momentary loudness of one channel. Allocation-free after construction.
#[derive(Clone)]
pub struct MomentaryLoudness {
    filters: [Biquad; 2],
    states: [BiquadState; 2],
    slot_len: usize,
    slot_fill: usize,
    slot_sum: f64,
    slots: [f64; SLOTS],
    slot_pos: usize,
    window_sum: f64,
}

impl MomentaryLoudness {
    pub fn new(sample_rate: f64) -> Self {
        Self {
            filters: k_weighting(sample_rate),
            states: Default::default(),
            slot_len: ((sample_rate * 0.01) as usize).max(1),
            slot_fill: 0,
            slot_sum: 0.0,
            slots: [0.0; SLOTS],
            slot_pos: 0,
            window_sum: 0.0,
        }
    }

    pub fn reset(&mut self) {
        self.states = Default::default();
        self.slots = [0.0; SLOTS];
        self.window_sum = 0.0;
        self.slot_sum = 0.0;
        self.slot_fill = 0;
    }

    #[inline]
    pub fn push(&mut self, x: f32) {
        let mut y = x as f64;
        for (s, f) in self.states.iter_mut().zip(&self.filters) {
            y = s.process(f, y);
        }
        self.slot_sum += y * y;
        self.slot_fill += 1;
        if self.slot_fill == self.slot_len {
            let mean = self.slot_sum / self.slot_len as f64;
            self.window_sum += mean - self.slots[self.slot_pos];
            self.slots[self.slot_pos] = mean;
            self.slot_pos = (self.slot_pos + 1) % SLOTS;
            self.slot_sum = 0.0;
            self.slot_fill = 0;
        }
    }

    /// Mean square over the last 400 ms (K-weighted).
    pub fn mean_square(&self) -> f64 {
        (self.window_sum / SLOTS as f64).max(0.0)
    }
}

/// Converts a (sum of channel) mean square into LUFS.
pub fn lufs(mean_square: f64) -> f32 {
    (-0.691 + 10.0 * (mean_square + 1e-20).log10()) as f32
}

fn mean_square_for(lufs: f64) -> f64 {
    10f64.powf((lufs + 0.691) / 10.0)
}

const HIST_MIN: f64 = -70.0;
const HIST_STEP: f64 = 0.1;
const HIST_BINS: usize = 900; // -70 .. +20 LUFS
const SHORT_BLOCKS: usize = 30; // 30 x 100 ms = 3 s

/// Momentary, short-term and integrated loudness plus loudness range (EBU R128 / BS.1770-4),
/// measured over all channels together. Allocates only on construction, so it can run on the
/// audio thread.
#[derive(Clone)]
pub struct LoudnessAnalyzer {
    filters: [Biquad; 2],
    states: [[BiquadState; 2]; 2],
    block_len: usize,
    fill: usize,
    block_sum: f64,
    blocks: [f64; SHORT_BLOCKS],
    block_pos: usize,
    blocks_seen: usize,
    integrated_hist: Vec<u32>,
    range_hist: Vec<u32>,
    pub momentary: f32,
    pub short_term: f32,
    pub max_momentary: f32,
    pub max_short_term: f32,
    pub integrated: f32,
    pub range: f32,
}

impl LoudnessAnalyzer {
    pub fn new(sample_rate: f64) -> Self {
        Self {
            filters: k_weighting(sample_rate),
            states: Default::default(),
            block_len: ((sample_rate * 0.1) as usize).max(1),
            fill: 0,
            block_sum: 0.0,
            blocks: [0.0; SHORT_BLOCKS],
            block_pos: 0,
            blocks_seen: 0,
            integrated_hist: vec![0; HIST_BINS],
            range_hist: vec![0; HIST_BINS],
            momentary: -150.0,
            short_term: -150.0,
            max_momentary: -150.0,
            max_short_term: -150.0,
            integrated: -150.0,
            range: 0.0,
        }
    }

    /// Clears all measurements.
    pub fn reset(&mut self) {
        self.states = Default::default();
        self.fill = 0;
        self.block_sum = 0.0;
        self.blocks = [0.0; SHORT_BLOCKS];
        self.blocks_seen = 0;
        self.integrated_hist.iter_mut().for_each(|c| *c = 0);
        self.range_hist.iter_mut().for_each(|c| *c = 0);
        self.momentary = -150.0;
        self.short_term = -150.0;
        self.max_momentary = -150.0;
        self.max_short_term = -150.0;
        self.integrated = -150.0;
        self.range = 0.0;
    }

    /// Feeds one frame. Returns `true` when a new 100 ms block completed (values updated).
    #[inline]
    pub fn push(&mut self, frame: &[f32]) -> bool {
        for (c, &x) in frame.iter().enumerate().take(2) {
            let mut y = x as f64;
            for (s, f) in self.states[c].iter_mut().zip(&self.filters) {
                y = s.process(f, y);
            }
            self.block_sum += y * y;
        }
        self.fill += 1;
        if self.fill < self.block_len {
            return false;
        }
        let ms = self.block_sum / self.block_len as f64;
        self.fill = 0;
        self.block_sum = 0.0;
        self.blocks[self.block_pos] = ms;
        self.block_pos = (self.block_pos + 1) % SHORT_BLOCKS;
        self.blocks_seen += 1;
        self.update();
        true
    }

    fn mean_of_last(&self, n: usize) -> f64 {
        let n = n.min(self.blocks_seen).max(1);
        (0..n)
            .map(|i| self.blocks[(self.block_pos + SHORT_BLOCKS - 1 - i) % SHORT_BLOCKS])
            .sum::<f64>()
            / n as f64
    }

    fn bin(lufs: f32) -> Option<usize> {
        let b = ((lufs as f64 - HIST_MIN) / HIST_STEP).floor();
        (b >= 0.0).then(|| (b as usize).min(HIST_BINS - 1))
    }

    fn bin_lufs(i: usize) -> f64 {
        HIST_MIN + (i as f64 + 0.5) * HIST_STEP
    }

    fn update(&mut self) {
        // Momentary: 400 ms window (gating blocks overlap by 75 %)
        self.momentary = lufs(self.mean_of_last(4));
        self.max_momentary = self.max_momentary.max(self.momentary);
        if self.blocks_seen >= 4 {
            if let Some(b) = Self::bin(self.momentary) {
                self.integrated_hist[b] += 1;
            }
        }
        // Short term: 3 s window
        self.short_term = lufs(self.mean_of_last(SHORT_BLOCKS));
        self.max_short_term = self.max_short_term.max(self.short_term);
        if self.blocks_seen >= SHORT_BLOCKS {
            if let Some(b) = Self::bin(self.short_term) {
                self.range_hist[b] += 1;
            }
        }
        self.integrated = Self::gated_mean(&self.integrated_hist, 10.0);
        self.range = Self::loudness_range(&self.range_hist);
    }

    /// Power mean of the histogram above the relative gate (`relative` LU below the
    /// absolute-gated mean).
    fn gated_mean(hist: &[u32], relative: f64) -> f32 {
        let mean_above = |gate: f64| {
            let (mut sum, mut count) = (0.0f64, 0u64);
            for (i, &c) in hist.iter().enumerate() {
                let l = Self::bin_lufs(i);
                if c > 0 && l > gate {
                    sum += c as f64 * mean_square_for(l);
                    count += c as u64;
                }
            }
            (count > 0).then(|| lufs(sum / count as f64) as f64)
        };
        match mean_above(-70.0) {
            Some(abs) => mean_above(abs - relative).map_or(-150.0, |v| v as f32),
            None => -150.0,
        }
    }

    /// Loudness range: spread between the 10th and 95th percentile of gated short-term values.
    fn loudness_range(hist: &[u32]) -> f32 {
        let abs = Self::gated_mean(hist, f64::INFINITY) as f64;
        if abs <= -149.0 {
            return 0.0;
        }
        let gate = abs - 20.0;
        let total: u64 = hist
            .iter()
            .enumerate()
            .filter(|(i, _)| Self::bin_lufs(*i) > gate)
            .map(|(_, &c)| c as u64)
            .sum();
        if total < 2 {
            return 0.0;
        }
        let percentile = |p: f64| {
            let target = (p * total as f64).ceil() as u64;
            let mut acc = 0u64;
            for (i, &c) in hist.iter().enumerate() {
                if Self::bin_lufs(i) <= gate {
                    continue;
                }
                acc += c as u64;
                if acc >= target.max(1) {
                    return Self::bin_lufs(i);
                }
            }
            Self::bin_lufs(HIST_BINS - 1)
        };
        (percentile(0.95) - percentile(0.10)) as f32
    }
}

#[cfg(test)]
mod analyzer_tests {
    use super::*;

    fn sine(amp: f32, n: usize, sr: f64) -> impl Iterator<Item = f32> {
        (0..n).map(move |i| amp * (2.0 * std::f64::consts::PI * 1000.0 * i as f64 / sr).sin() as f32)
    }

    #[test]
    fn steady_sine_reads_the_same_on_all_time_scales() {
        let sr = 48_000.0;
        let mut a = LoudnessAnalyzer::new(sr);
        // -20 dBFS stereo sine: each channel -23.01 LUFS, both together +3 dB = -20.0 LUFS
        for x in sine(0.1, 48_000 * 10, sr) {
            a.push(&[x, x]);
        }
        for v in [a.momentary, a.short_term, a.integrated] {
            assert!((v + 20.0).abs() < 0.2, "{v}");
        }
        assert!(a.range < 0.5, "range {}", a.range);
    }

    #[test]
    fn integrated_gates_out_silence_and_range_spans_levels() {
        let sr = 48_000.0;
        let mut a = LoudnessAnalyzer::new(sr);
        for x in sine(0.1, 48_000 * 10, sr) {
            a.push(&[x, x]);
        }
        // Silence must not pull the integrated value down
        for _ in 0..48_000 * 10 {
            a.push(&[0.0, 0.0]);
        }
        assert!((a.integrated + 20.0).abs() < 0.3, "{}", a.integrated);
        // A section 10 dB quieter widens the loudness range (a bit more than 10 LU, because
        // the 3 s windows straddling the level changes count too)
        for x in sine(0.0316, 48_000 * 10, sr) {
            a.push(&[x, x]);
        }
        assert!(a.range > 9.0 && a.range < 13.0, "range {}", a.range);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn full_scale_1k_sine_reads_about_minus_3_lufs() {
        // Per BS.1770, a 0 dBFS 1 kHz sine on one channel reads -3.01 LUFS
        let sr = 48_000.0;
        let mut m = MomentaryLoudness::new(sr);
        for i in 0..48_000 {
            m.push((2.0 * std::f64::consts::PI * 1000.0 * i as f64 / sr).sin() as f32);
        }
        let l = lufs(m.mean_square());
        assert!((l + 3.01).abs() < 0.1, "{l}");
    }
}
