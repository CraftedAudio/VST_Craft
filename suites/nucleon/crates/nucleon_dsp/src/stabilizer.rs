//! The Tonal Balancer module: an adaptive equalizer that steers the tonal balance toward a
//! target and keeps it there.
//!
//! The spectrum is tracked in sixth-octave bands at the Speed's rate and normalized like the
//! targets (relative to its 100 Hz..10 kHz average). Where it leaves the target's tunnel, a
//! correction pulls it back:
//!
//! - **Shape** mode boosts and cuts; the correction's energy-weighted average is removed, so
//!   the overall level stays put.
//! - **Cut** mode only reduces what rises above the tunnel's upper edge (resonances).
//!
//! Sensitivity narrows the dead zone (at 100 any deviation is corrected), Smoothing widens the
//! correction's shape (at 100 it acts like a few broad filters), Amount scales it (at most 9 dB),
//! and the Low/Mid/High amounts scale it below 100 Hz, between 100 Hz and 5.6 kHz, and above.
//! Tame Transients corrects transient frames from the short-term spectrum right away.

use crate::channels::{ChannelMode, Router};
use crate::spectral::{to_display, BandMap, DISPLAY_POINTS};
use crate::stft::{power, Stft};
use crate::targets::{tonal_at, tunnel_db};
use crate::util::{block_coef, MAX_BLOCK};

pub const MAX_GAIN_DB: f32 = 9.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum BalanceMode {
    #[default]
    Shape,
    Cut,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct StabilizerLane {
    pub mode: BalanceMode,
    /// 0..1
    pub amount: f32,
    /// 0..100
    pub speed: f32,
    /// 0..100
    pub smoothing: f32,
    /// 0..100
    pub sensitivity: f32,
    pub tame_transients: bool,
    /// Region scales, 0..1 each.
    pub low: f32,
    pub mid: f32,
    pub high: f32,
}

impl Default for StabilizerLane {
    fn default() -> Self {
        Self { mode: BalanceMode::Shape, amount: 0.5, speed: 50.0, smoothing: 50.0, sensitivity: 50.0, tame_transients: false, low: 1.0, mid: 1.0, high: 1.0 }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct StabilizerSettings {
    pub mode: ChannelMode,
    pub lanes: [StabilizerLane; 2],
    /// Third-octave target (see [`crate::targets`]).
    pub target: [f32; 31],
    pub lane_on: [bool; 2],
    pub solo_lane: Option<usize>,
}

impl Default for StabilizerSettings {
    fn default() -> Self {
        Self { mode: ChannelMode::Stereo, lanes: [StabilizerLane::default(); 2], target: crate::targets::genres()[0].tonal, lane_on: [true; 2], solo_lane: None }
    }
}

struct Lane {
    stft: Stft,
    long: Vec<f32>,
    short: Vec<f32>,
    correction: Vec<f32>,
    applied: Vec<f32>,
    bin_gain: Vec<f32>,
    energy_long: f32,
    started: bool,
}

pub struct Stabilizer {
    sr: f32,
    settings: StabilizerSettings,
    router: Router,
    lanes: [Lane; 2],
    map: BandMap,
    power: Vec<f32>,
    bands: Vec<f32>,
    norm: Vec<f32>,
    raw: Vec<f32>,
    target: Vec<f32>,
    region: Vec<(f32, f32, f32)>,
    /// Correction curve (dB) per lane on the display points.
    pub curve: [[f32; DISPLAY_POINTS]; 2],
    /// The tracked, normalized spectrum per lane (dB, on the display points), for the tunnel
    /// display.
    pub spectrum: [[f32; DISPLAY_POINTS]; 2],
}

fn region_scales(f: f32) -> (f32, f32, f32) {
    // Crossfade over a third of an octave at 100 Hz and 5.6 kHz
    let lo = (1.0 - ((f / 100.0).log2() * 3.0 + 0.5)).clamp(0.0, 1.0);
    let hi = ((f / 5600.0).log2() * 3.0 + 0.5).clamp(0.0, 1.0);
    let mid = (1.0 - lo - hi).max(0.0);
    (lo, mid, hi)
}

impl Stabilizer {
    pub fn new(sample_rate: f32) -> Self {
        let n = Stft::size_for(4096, sample_rate);
        let bins = n / 2 + 1;
        let map = BandMap::new(bins, sample_rate / n as f32, 20.0, 20_000.0, 6.0);
        let nb = map.len();
        let lane = || Lane {
            stft: Stft::new(n, 2),
            long: vec![-100.0; nb],
            short: vec![-100.0; nb],
            correction: vec![0.0; nb],
            applied: vec![0.0; nb],
            bin_gain: vec![1.0; bins],
            energy_long: 0.0,
            started: false,
        };
        let region = map.centers.iter().map(|&f| region_scales(f)).collect();
        let mut s = Self {
            sr: sample_rate,
            settings: StabilizerSettings::default(),
            router: Router::new(sample_rate),
            lanes: [lane(), lane()],
            power: vec![0.0; bins],
            bands: vec![0.0; nb],
            norm: vec![0.0; nb],
            raw: vec![0.0; nb],
            target: vec![0.0; nb],
            region,
            map,
            curve: [[0.0; DISPLAY_POINTS]; 2],
            spectrum: [[0.0; DISPLAY_POINTS]; 2],
        };
        s.set_target();
        s
    }

    fn set_target(&mut self) {
        let t = self.settings.target;
        for (v, &f) in self.target.iter_mut().zip(&self.map.centers) {
            *v = tonal_at(&t, f);
        }
    }

    pub fn latency(&self) -> usize {
        self.lanes[0].stft.latency()
    }

    pub fn reset(&mut self) {
        self.router.reset();
        for l in &mut self.lanes {
            l.stft.reset();
            l.long.fill(-100.0);
            l.short.fill(-100.0);
            l.correction.fill(0.0);
            l.applied.fill(0.0);
            l.started = false;
        }
    }

    pub fn set(&mut self, s: &StabilizerSettings) {
        if s.mode != self.settings.mode {
            self.reset();
        }
        let target_changed = s.target != self.settings.target;
        self.settings = *s;
        if target_changed {
            self.set_target();
        }
    }

    pub fn process(&mut self, l: &mut [f32], r: &mut [f32]) {
        let n = l.len().min(MAX_BLOCK);
        let s = self.settings;
        let sr = self.sr;
        self.router.split(s.mode, &l[..n], &r[..n]);
        let chans = s.mode.lane_channels();
        for lane in 0..s.mode.lanes() {
            let p = s.lanes[lane];
            let amount = if s.lane_on[lane] { p.amount.clamp(0.0, 1.0) } else { 0.0 };
            let hop = self.lanes[lane].stft.hop();
            // Speed: tracking time 4 s (0) .. 80 ms (100)
            let track_ms = 4000.0 * 0.02f32.powf(p.speed.clamp(0.0, 100.0) / 100.0);
            let c_long = block_coef(track_ms, sr, hop);
            let c_short = block_coef(30.0, sr, hop);
            let c_apply = block_coef((track_ms * 0.25).max(20.0), sr, hop);
            let smooth_oct = 1.0 / 6.0 + 2.0 * (p.smoothing.clamp(0.0, 100.0) / 100.0).powi(2);
            let dead = 1.0 - p.sensitivity.clamp(0.0, 100.0) / 100.0;
            let map = &self.map;
            let target = &self.target;
            let region = &self.region;
            let (power_buf, bands, norm, raw) = (&mut self.power, &mut self.bands, &mut self.norm, &mut self.raw);
            let curve = &mut self.curve[lane];
            let spectrum_out = &mut self.spectrum[lane];
            let Lane { stft, long, short, correction, applied, bin_gain, energy_long, started } = &mut self.lanes[lane];
            let [a, b] = self.router.lane(lane);
            let mut io: [&mut [f32]; 2] = [&mut a[..n], &mut b[..n]];
            stft.process(&mut io[..chans], |spec| {
                for (k, pw) in power_buf.iter_mut().enumerate() {
                    *pw = spec.iter().map(|c| power(c[k])).sum();
                }
                map.bands_from_bins(power_buf, bands);
                let frame_energy: f32 = bands.iter().sum();
                let first = !*started && frame_energy > 1e-10;
                for (i, &pw) in bands.iter().enumerate() {
                    let db = 10.0 * (pw + 1e-20).log10();
                    if first {
                        long[i] = db;
                        short[i] = db;
                    }
                    long[i] += (db - long[i]) * c_long;
                    short[i] += (db - short[i]) * c_short;
                }
                if first {
                    *started = true;
                    *energy_long = frame_energy;
                }
                *energy_long += (frame_energy - *energy_long) * c_long;
                // Transient frame: the short-term spectrum is well above the tracked one
                let transient = p.tame_transients && frame_energy > *energy_long * 4.0;
                let src: &[f32] = if transient { short } else { long };
                // Normalize like the targets
                let (mut sum, mut cnt) = (0.0f32, 0);
                for (i, &f) in map.centers.iter().enumerate() {
                    if (100.0..=10_000.0).contains(&f) {
                        sum += src[i];
                        cnt += 1;
                    }
                }
                let mean = sum / cnt.max(1) as f32;
                for (i, &f) in map.centers.iter().enumerate() {
                    let dev = src[i] - mean - target[i];
                    let tunnel = tunnel_db(f) * dead;
                    raw[i] = match p.mode {
                        BalanceMode::Shape => {
                            if dev > tunnel {
                                -(dev - tunnel)
                            } else if dev < -tunnel {
                                -dev - tunnel
                            } else {
                                0.0
                            }
                        }
                        BalanceMode::Cut => -(dev - tunnel.max(tunnel_db(f) * 0.5)).max(0.0),
                    };
                    // Nothing to correct where there is no signal
                    if src[i] < -90.0 {
                        raw[i] = 0.0;
                    }
                }
                map.smooth(raw, norm, smooth_oct);
                for (i, c) in correction.iter_mut().enumerate() {
                    let (lo, mi, hi) = region[i];
                    let scale = lo * p.low + mi * p.mid + hi * p.high;
                    *c = (norm[i] * amount * scale).clamp(-MAX_GAIN_DB * amount.max(0.01), MAX_GAIN_DB * amount.max(0.01));
                }
                if p.mode == BalanceMode::Shape {
                    // Loudness neutral: remove the energy-weighted average correction
                    let (mut e, mut w) = (0.0f32, 0.0f32);
                    for (i, &pw) in bands.iter().enumerate() {
                        e += pw;
                        w += pw * correction[i];
                    }
                    let avg = if e > 1e-20 { w / e } else { 0.0 };
                    correction.iter_mut().for_each(|c| *c -= avg);
                }
                let c_now = if transient { 1.0 } else { c_apply };
                for (ap, &c) in applied.iter_mut().zip(correction.iter()) {
                    *ap += (c - *ap) * c_now;
                }
                to_display(map, applied, curve);
                for (i, v) in norm.iter_mut().enumerate() {
                    *v = long[i] - mean;
                }
                to_display(map, norm, spectrum_out);
                map.bins_from_bands(applied, bin_gain);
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
    fn pulls_a_dull_spectrum_toward_the_target() {
        let sr = 48_000.0;
        let mut st = Stabilizer::new(sr);
        let mut s = StabilizerSettings::default();
        s.lanes[0] = StabilizerLane { amount: 1.0, speed: 80.0, sensitivity: 100.0, ..Default::default() };
        st.set(&s);
        // Very dull noise: strongly low-passed
        let total = 48_000 * 4;
        let mut rng = crate::util::Rng::new(3);
        let (mut a, mut b) = (0.0f32, 0.0f32);
        let x: Vec<f32> = (0..total)
            .map(|_| {
                a += (rng.bipolar() - a) * 0.05;
                b += (a - b) * 0.05;
                b
            })
            .collect();
        let (mut l, mut r) = (x.clone(), x.clone());
        for k in 0..total / MAX_BLOCK {
            let rg = k * MAX_BLOCK..(k + 1) * MAX_BLOCK;
            st.process(&mut l[rg.clone()], &mut r[rg]);
        }
        let idx = |f: f32| (0..DISPLAY_POINTS).min_by(|&p, &q| (crate::spectral::display_freq(p) - f).abs().total_cmp(&(crate::spectral::display_freq(q) - f).abs())).unwrap();
        // Highs get boosted, lows cut, about loudness neutral
        assert!(st.curve[0][idx(8000.0)] > 3.0, "8k {}", st.curve[0][idx(8000.0)]);
        assert!(st.curve[0][idx(150.0)] < 0.0, "150 {}", st.curve[0][idx(150.0)]);
    }
}
