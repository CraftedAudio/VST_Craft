//! The Low Contrast module: spectral and temporal contrast in the low end.
//!
//! Sixteen bands cover the action region (20..300 Hz at most). Each band's level (measured
//! with a band-pass) is compared with the loudest band right now (spectral contrast) and with
//! its own recent past (temporal contrast). Positive Contrast pushes quiet, "out of focus"
//! content down and lets attacks through: a tighter, punchier low end. Negative Contrast evens
//! the differences out, blurring the low end the way saturation or slow compression would.
//! Gain is make-up for the region.
//!
//! The band gains are applied by sixteen overlapping peaking filters whose gains are
//! normalized for their overlap, so equal gains make an even region boost that stays inside
//! the region. With no change the filters are exactly transparent.

use crate::channels::{ChannelMode, Router};
use crate::util::{coef, gain_to_db, MAX_BLOCK};
use craft_dsp::filter::{design_band, Biquad, BandDesign, BiquadState, Shape, Sos};

pub const BANDS: usize = 16;
pub const REGION_MIN: f32 = 20.0;
pub const REGION_MAX: f32 = 300.0;
const SUB: usize = 16;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum FocusMode {
    #[default]
    Punchy,
    Smooth,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LowFocusSettings {
    pub mode: ChannelMode,
    pub focus: [FocusMode; 2],
    /// -100..100
    pub contrast: [f32; 2],
    pub gain: [f32; 2],
    pub region: (f32, f32),
    pub region_solo: bool,
    pub lane_on: [bool; 2],
    pub solo_lane: Option<usize>,
}

impl Default for LowFocusSettings {
    fn default() -> Self {
        Self {
            mode: ChannelMode::Stereo,
            focus: [FocusMode::Punchy; 2],
            contrast: [0.0; 2],
            gain: [0.0; 2],
            region: (REGION_MIN, REGION_MAX),
            region_solo: false,
            lane_on: [true; 2],
            solo_lane: None,
        }
    }
}

/// A peaking filter whose gain can be changed cheaply (fixed frequency and Q).
#[derive(Clone, Copy, Default)]
struct Peak {
    cos: f64,
    alpha: f64,
    coefs: Biquad,
    gain_db: f32,
}

impl Peak {
    fn new(freq: f64, q: f64, sr: f64) -> Self {
        let w = 2.0 * std::f64::consts::PI * freq / sr;
        Self { cos: w.cos(), alpha: w.sin() / (2.0 * q), coefs: Biquad::IDENTITY, gain_db: 0.0 }
    }

    fn set_gain(&mut self, db: f32) {
        if (db - self.gain_db).abs() < 1e-4 {
            return;
        }
        self.gain_db = db;
        if db.abs() < 1e-4 {
            self.coefs = Biquad::IDENTITY;
            return;
        }
        let a = 10f64.powf(db as f64 / 40.0);
        let a0 = 1.0 + self.alpha / a;
        self.coefs = Biquad {
            b0: (1.0 + self.alpha * a) / a0,
            b1: -2.0 * self.cos / a0,
            b2: (1.0 - self.alpha * a) / a0,
            a1: -2.0 * self.cos / a0,
            a2: (1.0 - self.alpha / a) / a0,
        };
    }

    /// Magnitude in dB at `w` radians/sample.
    fn response_db(&self, w: f64) -> f64 {
        let z = num_complex::Complex64::from_polar(1.0, -w);
        20.0 * self.coefs.response(z).norm().log10()
    }
}

#[derive(Clone, Copy, Default)]
struct BandState {
    detect: [[BiquadState; 4]; 2],
    solo: [[BiquadState; 4]; 2],
    eq: [BiquadState; 2],
    fast: f32,
    slow: f32,
    gain_db: f32,
}

pub struct LowFocus {
    sr: f32,
    settings: LowFocusSettings,
    router: Router,
    centers: [f32; BANDS],
    detectors: [Sos; BANDS],
    peaks: [[Peak; BANDS]; 2],
    /// Gain scale that makes equal band gains an even boost.
    overlap: f32,
    designed: Option<(u32, u32)>,
    state: [[BandState; BANDS]; 2],
    /// Gain per band (dB) for the difference display: (center, gain) per lane.
    pub curve: [[(f32, f32); BANDS]; 2],
}

impl LowFocus {
    pub fn new(sample_rate: f32) -> Self {
        let mut s = Self {
            sr: sample_rate,
            settings: LowFocusSettings::default(),
            router: Router::new(sample_rate),
            centers: [0.0; BANDS],
            detectors: [Sos::identity(); BANDS],
            peaks: [[Peak::default(); BANDS]; 2],
            overlap: 1.0,
            designed: None,
            state: [[BandState::default(); BANDS]; 2],
            curve: [[(0.0, 0.0); BANDS]; 2],
        };
        s.design(REGION_MIN, REGION_MAX);
        s
    }

    fn design(&mut self, lo: f32, hi: f32) {
        let sr = self.sr as f64;
        let span = (hi / lo).log2().max(0.5);
        let spacing = span / BANDS as f32;
        let q = craft_dsp::eqfit::q_for_bandwidth((spacing * 2.0) as f64).clamp(0.5, 12.0);
        for b in 0..BANDS {
            let f = lo * 2f32.powf(spacing * (b as f32 + 0.5));
            self.centers[b] = f;
            let mut sos = Sos::identity();
            design_band(&BandDesign { shape: Shape::BandPass, freq: f as f64, gain_db: 0.0, q: q.max(1.0), slope_db: 12.0 }, sr, &mut sos);
            self.detectors[b] = sos;
            for lane in 0..2 {
                self.peaks[lane][b] = Peak::new(f as f64, q, sr);
            }
        }
        // How much equal gains add up to in the middle of the region (in dB per dB of gain)
        let mut probe = self.peaks[0];
        probe.iter_mut().for_each(|p| p.set_gain(1.0));
        let mut sum = 0.0;
        let n = 16;
        for k in 0..n {
            let f = lo * 2f32.powf(span * (0.25 + 0.5 * k as f32 / (n - 1) as f32));
            let w = 2.0 * std::f64::consts::PI * f as f64 / sr;
            sum += probe.iter().map(|p| p.response_db(w)).sum::<f64>();
        }
        self.overlap = (n as f64 / sum.max(0.1)) as f32;
        self.state.iter_mut().flatten().for_each(|s| s.gain_db = 0.0);
    }

    pub fn latency(&self) -> usize {
        0
    }

    pub fn reset(&mut self) {
        self.router.reset();
        self.state = [[BandState::default(); BANDS]; 2];
        for lane in &mut self.peaks {
            lane.iter_mut().for_each(|p| p.set_gain(0.0));
        }
    }

    pub fn set(&mut self, s: &LowFocusSettings) {
        if s.mode != self.settings.mode {
            self.reset();
        }
        let lo = s.region.0.clamp(REGION_MIN, REGION_MAX);
        let hi = s.region.1.clamp(REGION_MIN, REGION_MAX).max(lo * 1.5);
        let key = (lo.to_bits(), hi.to_bits());
        if self.designed != Some(key) {
            self.design(lo, hi);
            self.designed = Some(key);
        }
        self.settings = *s;
    }

    pub fn centers(&self) -> &[f32; BANDS] {
        &self.centers
    }

    pub fn process(&mut self, l: &mut [f32], r: &mut [f32]) {
        let n = l.len().min(MAX_BLOCK);
        let s = self.settings;
        let sr = self.sr;
        self.router.split(s.mode, &l[..n], &r[..n]);
        let chans = s.mode.lane_channels();
        for lane in 0..s.mode.lanes() {
            let contrast = if s.lane_on[lane] { s.contrast[lane].clamp(-100.0, 100.0) / 100.0 } else { 0.0 };
            let makeup = if s.lane_on[lane] { s.gain[lane] } else { 0.0 };
            let (fa, fr, sa, sr_) = match s.focus[lane] {
                FocusMode::Punchy => (coef(3.0, sr), coef(40.0, sr), coef(50.0, sr), coef(150.0, sr)),
                FocusMode::Smooth => (coef(20.0, sr), coef(200.0, sr), coef(300.0, sr), coef(600.0, sr)),
            };
            let c_gain = crate::util::block_coef(5.0, sr, SUB);
            let [a, b] = self.router.lane(lane);
            let states = &mut self.state[lane];
            let peaks = &mut self.peaks[lane];
            let mut start = 0;
            while start < n {
                let m = SUB.min(n - start);
                // Detection over the sub-block
                let mut loudest = 0.0f32;
                for k in 0..BANDS {
                    let st = &mut states[k];
                    for i in start..start + m {
                        let mut lvl = (self.detectors[k].process(&mut st.detect[0], a[i] as f64) as f32).abs();
                        if chans == 2 {
                            lvl = lvl.max((self.detectors[k].process(&mut st.detect[1], b[i] as f64) as f32).abs());
                        }
                        let cf = if lvl > st.fast { fa } else { fr };
                        st.fast += (lvl - st.fast) * cf;
                        let cs = if st.fast > st.slow { sa } else { sr_ };
                        st.slow += (st.fast - st.slow) * cs;
                    }
                    loudest = loudest.max(st.fast);
                }
                // Gains, then the peaking filters
                for k in 0..BANDS {
                    let st = &mut states[k];
                    let spectral = gain_to_db(st.fast + 1e-7) - gain_to_db(loudest + 1e-7);
                    let temporal = gain_to_db(st.fast + 1e-7) - gain_to_db(st.slow + 1e-7);
                    let gate = ((gain_to_db(st.fast) + 80.0) / 20.0).clamp(0.0, 1.0);
                    let target = (contrast * (0.35 * spectral + 0.5 * temporal) * gate).clamp(-12.0, 6.0) + makeup;
                    st.gain_db += (target - st.gain_db) * c_gain;
                    if st.gain_db.abs() < 1e-3 && target.abs() < 1e-3 {
                        st.gain_db = 0.0;
                    }
                    peaks[k].set_gain(st.gain_db * self.overlap);
                    let c = peaks[k].coefs;
                    // Solo auditions the input inside the region, unprocessed
                    if peaks[k].gain_db == 0.0 || s.region_solo {
                        continue;
                    }
                    for i in start..start + m {
                        a[i] = st.eq[0].process(&c, a[i] as f64) as f32;
                        if chans == 2 {
                            b[i] = st.eq[1].process(&c, b[i] as f64) as f32;
                        }
                    }
                }
                start += m;
            }
            if s.region_solo {
                // Audition the region: the band-passes summed (normalized), replacing the lane
                for i in 0..n {
                    let (mut sa_, mut sb_) = (0.0f32, 0.0f32);
                    for k in 0..BANDS {
                        let st = &mut states[k];
                        sa_ += self.detectors[k].process(&mut st.solo[0], a[i] as f64) as f32;
                        if chans == 2 {
                            sb_ += self.detectors[k].process(&mut st.solo[1], b[i] as f64) as f32;
                        }
                    }
                    // The band-passes overlap about twice over
                    a[i] = sa_ * 0.5;
                    b[i] = sb_ * 0.5;
                }
            }
            for k in 0..BANDS {
                self.curve[lane][k] = (self.centers[k], states[k].gain_db);
            }
        }
        self.router.merge(&mut l[..n], &mut r[..n], s.solo_lane);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn neutral_is_exact_and_makeup_raises_the_region() {
        let sr = 48_000.0;
        let mut f = LowFocus::new(sr);
        f.set(&LowFocusSettings::default());
        let x: Vec<f32> = (0..4800).map(|i| (i as f32 * 0.013).sin() * 0.3).collect();
        let (mut l, mut r) = (x.clone(), x.clone());
        for k in 0..4800 / 240 {
            let rg = k * 240..(k + 1) * 240;
            f.process(&mut l[rg.clone()], &mut r[rg]);
        }
        assert!(l.iter().zip(&x).all(|(a, b)| (a - b).abs() < 1e-6));

        f.set(&LowFocusSettings { gain: [6.0; 2], ..Default::default() });
        let tone = |freq: f32, f: &mut LowFocus| {
            let x: Vec<f32> = (0..48_000).map(|i| 0.3 * (2.0 * std::f32::consts::PI * freq * i as f32 / sr).sin()).collect();
            let (mut l, mut r) = (x.clone(), x.clone());
            for k in 0..48_000 / 240 {
                let rg = k * 240..(k + 1) * 240;
                f.process(&mut l[rg.clone()], &mut r[rg]);
            }
            20.0 * (l[24_000..].iter().fold(0.0f32, |m, v| m.max(v.abs())) / 0.3).log10()
        };
        let low = tone(80.0, &mut f);
        let high = tone(2000.0, &mut f);
        assert!((low - 6.0).abs() < 1.5, "{low}");
        assert!(high.abs() < 0.2, "{high}");
    }
}
