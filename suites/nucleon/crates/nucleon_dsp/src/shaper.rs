//! The Resonance Tamer module: high-resolution, signal-dependent attenuation of frequencies
//! that poke out of their surroundings.
//!
//! Every frame, each 1/24-octave band is compared with a smooth reference (the spectrum
//! averaged over an octave around it, tilted by Tone). Whatever rises above the reference by
//! more than the mode's margin is turned down by a share of the excess; Amount scales the
//! reduction and Attack/Release smooth it in time. Nothing is ever boosted.

use crate::channels::{ChannelMode, Router};
use crate::spectral::{region_weight, to_display, BandMap, DISPLAY_POINTS};
use crate::stft::{power, Stft};
use crate::util::{block_coef, MAX_BLOCK};

pub const MAX_REDUCTION_DB: f32 = 18.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Intensity {
    Low,
    #[default]
    Medium,
    High,
}

impl Intensity {
    /// (margin dB, share of the excess removed)
    fn shape(self) -> (f32, f32) {
        match self {
            Intensity::Low => (6.0, 0.4),
            Intensity::Medium => (4.0, 0.6),
            Intensity::High => (2.0, 0.85),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ShaperSettings {
    pub mode: ChannelMode,
    pub intensity: [Intensity; 2],
    /// 0..1
    pub amount: [f32; 2],
    /// -100..100 (positive keeps more highs).
    pub tone: [f32; 2],
    pub attack_ms: [f32; 2],
    pub release_ms: [f32; 2],
    pub region: (f32, f32),
    pub region_solo: bool,
    pub lane_on: [bool; 2],
    pub solo_lane: Option<usize>,
}

impl Default for ShaperSettings {
    fn default() -> Self {
        Self {
            mode: ChannelMode::Stereo,
            intensity: [Intensity::Medium; 2],
            amount: [0.5; 2],
            tone: [0.0; 2],
            attack_ms: [10.0; 2],
            release_ms: [120.0; 2],
            region: (20.0, 20_000.0),
            region_solo: false,
            lane_on: [true; 2],
            solo_lane: None,
        }
    }
}

struct Lane {
    stft: Stft,
    reduction: Vec<f32>,
    bin_gain: Vec<f32>,
}

pub struct ResonanceTamer {
    sr: f32,
    settings: ShaperSettings,
    router: Router,
    lanes: [Lane; 2],
    map: BandMap,
    power: Vec<f32>,
    bands: Vec<f32>,
    level: Vec<f32>,
    reference: Vec<f32>,
    weights: Vec<f32>,
    /// Current reduction (dB, <= 0) of each lane on the display points.
    pub curve: [[f32; DISPLAY_POINTS]; 2],
    /// Energy-weighted average reduction of the last frame per lane, dB.
    pub total: [f32; 2],
}

impl ResonanceTamer {
    pub fn new(sample_rate: f32) -> Self {
        let n = Stft::size_for(2048, sample_rate);
        let bins = n / 2 + 1;
        let map = BandMap::new(bins, sample_rate / n as f32, 20.0, 20_000.0, 24.0);
        let nb = map.len();
        let lane = || Lane { stft: Stft::new(n, 2), reduction: vec![0.0; nb], bin_gain: vec![1.0; bins] };
        Self {
            sr: sample_rate,
            settings: ShaperSettings::default(),
            router: Router::new(sample_rate),
            lanes: [lane(), lane()],
            power: vec![0.0; bins],
            bands: vec![0.0; nb],
            level: vec![0.0; nb],
            reference: vec![0.0; nb],
            weights: vec![1.0; nb],
            map,
            curve: [[0.0; DISPLAY_POINTS]; 2],
            total: [0.0; 2],
        }
    }

    pub fn latency(&self) -> usize {
        self.lanes[0].stft.latency()
    }

    pub fn reset(&mut self) {
        self.router.reset();
        for l in &mut self.lanes {
            l.stft.reset();
            l.reduction.fill(0.0);
        }
    }

    pub fn set(&mut self, s: &ShaperSettings) {
        if s.mode != self.settings.mode {
            self.reset();
        }
        self.settings = *s;
        let (lo, hi) = (s.region.0.min(s.region.1), s.region.0.max(s.region.1));
        for (w, &f) in self.weights.iter_mut().zip(&self.map.centers) {
            *w = region_weight(f, lo, hi);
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
            let (margin, share) = s.intensity[lane].shape();
            let tone = s.tone[lane].clamp(-100.0, 100.0) / 100.0 * 3.0;
            let hop = self.lanes[lane].stft.hop();
            let ca = block_coef(s.attack_ms[lane].max(0.5), sr, hop);
            let cr = block_coef(s.release_ms[lane].max(1.0), sr, hop);
            let solo = s.region_solo;
            let map = &self.map;
            let weights = &self.weights;
            let (power_buf, bands, level, reference) = (&mut self.power, &mut self.bands, &mut self.level, &mut self.reference);
            let curve = &mut self.curve[lane];
            let total = &mut self.total[lane];
            let Lane { stft, reduction, bin_gain } = &mut self.lanes[lane];
            let [a, b] = self.router.lane(lane);
            let mut io: [&mut [f32]; 2] = [&mut a[..n], &mut b[..n]];
            stft.process(&mut io[..chans], |spec| {
                for (k, p) in power_buf.iter_mut().enumerate() {
                    *p = spec.iter().map(|c| power(c[k])).sum();
                }
                map.bands_from_bins(power_buf, bands);
                for (lv, &p) in level.iter_mut().zip(bands.iter()) {
                    *lv = 10.0 * (p + 1e-20).log10();
                }
                map.smooth(level, reference, 1.0);
                let (mut e_sum, mut gr_sum) = (0.0f32, 0.0f32);
                for (i, &f) in map.centers.iter().enumerate() {
                    let refl = reference[i] + tone * (f / 1000.0).log2();
                    let excess = level[i] - refl - margin;
                    let want = if level[i] > -100.0 { -(excess * share).clamp(0.0, MAX_REDUCTION_DB) * amount * weights[i] } else { 0.0 };
                    let c = if want < reduction[i] { ca } else { cr };
                    reduction[i] += (want - reduction[i]) * c;
                    let e = bands[i];
                    e_sum += e;
                    gr_sum += e * reduction[i];
                }
                *total = if e_sum > 1e-20 { gr_sum / e_sum } else { 0.0 };
                to_display(map, reduction, curve);
                map.bins_from_bands(reduction, bin_gain);
                for g in bin_gain.iter_mut() {
                    *g = 10f32.powf(*g / 20.0);
                }
                if solo {
                    // Audition the action region of the input
                    map.bins_from_bands(weights, bin_gain);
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
    fn tames_a_resonance_but_leaves_a_smooth_spectrum() {
        let sr = 48_000.0;
        let mut t = ResonanceTamer::new(sr);
        t.set(&ShaperSettings { amount: [1.0; 2], ..Default::default() });
        let total = 48_000 * 2;
        let mut rng = crate::util::Rng::new(5);
        let x: Vec<f32> = (0..total).map(|i| 0.1 * rng.bipolar() + 0.3 * (2.0 * std::f32::consts::PI * 3000.0 * i as f32 / sr).sin()).collect();
        let (mut l, mut r) = (x.clone(), x.clone());
        for k in 0..total / MAX_BLOCK {
            let rg = k * MAX_BLOCK..(k + 1) * MAX_BLOCK;
            t.process(&mut l[rg.clone()], &mut r[rg]);
        }
        let curve = t.curve[0];
        let idx_3k = (0..DISPLAY_POINTS).min_by(|&a, &b| (crate::spectral::display_freq(a) - 3000.0).abs().total_cmp(&(crate::spectral::display_freq(b) - 3000.0).abs())).unwrap();
        let idx_500 = (0..DISPLAY_POINTS).min_by(|&a, &b| (crate::spectral::display_freq(a) - 500.0).abs().total_cmp(&(crate::spectral::display_freq(b) - 500.0).abs())).unwrap();
        assert!(curve[idx_3k] < -3.0, "3 kHz {}", curve[idx_3k]);
        assert!(curve[idx_500] > -1.0, "500 Hz {}", curve[idx_500]);
    }
}
