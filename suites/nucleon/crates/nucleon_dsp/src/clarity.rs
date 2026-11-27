//! The Clarifier module: adaptive spectral contouring toward a smooth noise-like balance.
//!
//! The short-term spectrum is measured in twelfth-octave bands; a straight line in dB per
//! octave (pink noise at a Tilt of 0, white at +3, brown at -3) is fitted through it, and every
//! band is moved part of the way toward that line: masking resonances come down, buried detail
//! comes up. The overall level is left alone (the line passes through the spectrum's own
//! average), Amount scales the moves (at most 6 dB at 100) and the action region limits them to
//! a frequency range. Attack and release set how fast the contour follows the music.

use crate::channels::{ChannelMode, Router};
use crate::spectral::{region_weight, to_display, BandMap, DISPLAY_POINTS};
use crate::stft::{power, Stft};
use crate::util::{block_coef, MAX_BLOCK};

pub const MAX_GAIN_DB: f32 = 6.0;
pub const REGION_MIN: f32 = 300.0;
pub const REGION_MAX: f32 = 20_000.0;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ClaritySettings {
    pub mode: ChannelMode,
    /// 0..1
    pub amount: [f32; 2],
    /// Target slope relative to pink noise, dB/oct.
    pub tilt: [f32; 2],
    pub attack_ms: [f32; 2],
    pub release_ms: [f32; 2],
    pub region: (f32, f32),
    pub lane_on: [bool; 2],
    pub solo_lane: Option<usize>,
}

impl Default for ClaritySettings {
    fn default() -> Self {
        Self {
            mode: ChannelMode::Stereo,
            amount: [0.0; 2],
            tilt: [0.0; 2],
            attack_ms: [30.0; 2],
            release_ms: [300.0; 2],
            region: (REGION_MIN, REGION_MAX),
            lane_on: [true; 2],
            solo_lane: None,
        }
    }
}

struct Lane {
    stft: Stft,
    level: Vec<f32>,
    gain: Vec<f32>,
    bin_gain: Vec<f32>,
}

pub struct Clarity {
    sr: f32,
    settings: ClaritySettings,
    router: Router,
    lanes: [Lane; 2],
    map: BandMap,
    power: Vec<f32>,
    bands: Vec<f32>,
    weights: Vec<f32>,
    /// The current gain curve (dB) of each lane on the display points.
    pub curve: [[f32; DISPLAY_POINTS]; 2],
}

impl Clarity {
    pub fn new(sample_rate: f32) -> Self {
        let n = Stft::size_for(2048, sample_rate);
        let bins = n / 2 + 1;
        let map = BandMap::new(bins, sample_rate / n as f32, 20.0, 20_000.0, 12.0);
        let nb = map.len();
        let lane = || Lane { stft: Stft::new(n, 2), level: vec![-100.0; nb], gain: vec![0.0; nb], bin_gain: vec![1.0; bins] };
        Self {
            sr: sample_rate,
            settings: ClaritySettings::default(),
            router: Router::new(sample_rate),
            lanes: [lane(), lane()],
            power: vec![0.0; bins],
            bands: vec![0.0; nb],
            weights: vec![0.0; nb],
            map,
            curve: [[0.0; DISPLAY_POINTS]; 2],
        }
    }

    pub fn latency(&self) -> usize {
        self.lanes[0].stft.latency()
    }

    pub fn reset(&mut self) {
        self.router.reset();
        for l in &mut self.lanes {
            l.stft.reset();
            l.level.fill(-100.0);
            l.gain.fill(0.0);
        }
    }

    pub fn set(&mut self, s: &ClaritySettings) {
        if s.mode != self.settings.mode {
            self.reset();
        }
        self.settings = *s;
        let (lo, hi) = (s.region.0.clamp(REGION_MIN, REGION_MAX), s.region.1.clamp(REGION_MIN, REGION_MAX));
        for (w, &f) in self.weights.iter_mut().zip(&self.map.centers) {
            *w = region_weight(f, lo.min(hi), hi.max(lo));
        }
    }

    pub fn process(&mut self, l: &mut [f32], r: &mut [f32]) {
        let n = l.len().min(MAX_BLOCK);
        let s = self.settings;
        let sr = self.sr;
        self.router.split(s.mode, &l[..n], &r[..n]);
        let chans = s.mode.lane_channels();
        for lane in 0..s.mode.lanes() {
            let amount = if s.lane_on[lane] { s.amount[lane].clamp(0.0, 1.0) } else { 0.0 };
            let tilt = s.tilt[lane];
            let hop = self.lanes[lane].stft.hop();
            let ca = block_coef(s.attack_ms[lane].max(1.0), sr, hop);
            let cr = block_coef(s.release_ms[lane].max(1.0), sr, hop);
            let map = &self.map;
            let weights = &self.weights;
            let power_buf = &mut self.power;
            let bands = &mut self.bands;
            let curve = &mut self.curve[lane];
            let Lane { stft, level, gain, bin_gain } = &mut self.lanes[lane];
            let [a, b] = self.router.lane(lane);
            let mut io: [&mut [f32]; 2] = [&mut a[..n], &mut b[..n]];
            stft.process(&mut io[..chans], |spec| {
                // Linked power of the lane's channels
                for (k, p) in power_buf.iter_mut().enumerate() {
                    *p = spec.iter().map(|c| power(c[k])).sum();
                }
                map.bands_from_bins(power_buf, bands);
                // Short-term level per band (in dB, on a pink-normalized axis)
                for (i, lv) in level.iter_mut().enumerate() {
                    let db = 10.0 * (bands[i] + 1e-20).log10();
                    let c = if db > *lv { ca } else { cr };
                    *lv += (db - *lv) * c;
                }
                // Fit the target line through the region: level = offset + slope * octaves
                let slope = tilt - 3.0;
                let (mut sum_w, mut sum_off) = (0.0f32, 0.0f32);
                for (i, &f) in map.centers.iter().enumerate() {
                    let w = weights[i];
                    if w > 0.0 && level[i] > -90.0 {
                        sum_w += w;
                        sum_off += w * (level[i] - slope * (f / 1000.0).log2());
                    }
                }
                let offset = if sum_w > 0.0 { sum_off / sum_w } else { 0.0 };
                for (i, &f) in map.centers.iter().enumerate() {
                    let target = offset + slope * (f / 1000.0).log2();
                    // Move halfway toward the line, limited, inside the region only
                    let want = if level[i] > -90.0 { (0.5 * (target - level[i])).clamp(-MAX_GAIN_DB, MAX_GAIN_DB) } else { 0.0 };
                    gain[i] = want * amount * weights[i];
                }
                to_display(map, gain, curve);
                // Gains onto the bins (linear)
                map.bins_from_bands(gain, bin_gain);
                for g in bin_gain.iter_mut() {
                    *g = 10f32.powf(*g / 20.0);
                }
                for ch in spec.iter_mut() {
                    for (c, g) in ch.iter_mut().zip(bin_gain.iter()) {
                        *c *= *g;
                    }
                }
            });
        }
        self.router.merge(&mut l[..n], &mut r[..n], s.solo_lane);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn evens_out_a_resonance() {
        let sr = 48_000.0;
        let mut c = Clarity::new(sr);
        c.set(&ClaritySettings { amount: [1.0; 2], ..Default::default() });
        // Pinkish noise with a strong 2 kHz resonance
        let total = 48_000 * 3;
        let mut rng = crate::util::Rng::new(9);
        let mut lp = 0.0f32;
        let x: Vec<f32> = (0..total)
            .map(|i| {
                lp += (rng.bipolar() - lp) * 0.1;
                0.2 * lp + 0.2 * (2.0 * std::f32::consts::PI * 2000.0 * i as f32 / sr).sin()
            })
            .collect();
        let (mut l, mut r) = (x.clone(), x.clone());
        for k in 0..total / MAX_BLOCK {
            let rg = k * MAX_BLOCK..(k + 1) * MAX_BLOCK;
            c.process(&mut l[rg.clone()], &mut r[rg]);
        }
        let at_2k = c.curve[0][crate::spectral::DISPLAY_POINTS * 2 / 3 - 7..crate::spectral::DISPLAY_POINTS * 2 / 3 + 7].iter().fold(0.0f32, |m, v| m.min(*v));
        assert!(at_2k < -2.0, "2 kHz cut {at_2k}");
    }
}
