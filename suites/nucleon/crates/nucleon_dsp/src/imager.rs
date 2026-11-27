//! The Stereo Width module: multiband side-channel gain, Stereoize for narrow sources and
//! Recover Sides for narrowed ones.
//!
//! - **Width** (-100..100 per band) scales the band's side signal from nothing (mono) to
//!   double. Amount scales every band's width.
//! - **Stereoize** feeds a decorrelated copy of the mid into the side, so even mono material
//!   gains width while the mono sum stays untouched. Mode I uses a short delay (a Haas-style
//!   spread), Mode II a chain of all-pass diffusers that keeps attacks tighter.
//! - **Recover Sides** takes the side signal that narrowing removes, rotates its phase and adds
//!   it to the mid, so it is heard in the center instead of lost.

use crate::channels::{ChannelMode, Router};
use crate::crossover::{band_buffers, Crossover, CrossoverSettings, MAX_BANDS};
use crate::util::{coef, db_to_gain, MAX_BLOCK};
use craft_dsp::filter::{design_band, BandDesign, BiquadState, Shape, Sos};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum StereoizeMode {
    #[default]
    One,
    Two,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ImagerSettings {
    pub mode: ChannelMode,
    pub crossover: CrossoverSettings,
    /// Width per lane and band, -100..100.
    pub width: [[f32; MAX_BANDS]; 2],
    pub band_on: [[bool; MAX_BANDS]; 2],
    pub lane_on: [bool; 2],
    pub solo_lane: Option<usize>,
    pub band_solo: Option<usize>,
    /// Scales every width, 0..1.
    pub amount: f32,
    pub stereoize: bool,
    /// 0..1
    pub stereoize_amount: f32,
    pub stereoize_mode: StereoizeMode,
    pub recover: bool,
    pub recover_gain: f32,
    pub recover_solo: bool,
    pub prevent_antiphase: bool,
}

impl Default for ImagerSettings {
    fn default() -> Self {
        Self {
            mode: ChannelMode::Stereo,
            crossover: CrossoverSettings::default(),
            width: [[0.0; MAX_BANDS]; 2],
            band_on: [[true; MAX_BANDS]; 2],
            lane_on: [true; 2],
            solo_lane: None,
            band_solo: None,
            amount: 1.0,
            stereoize: false,
            stereoize_amount: 0.3,
            stereoize_mode: StereoizeMode::One,
            recover: false,
            recover_gain: 0.0,
            recover_solo: false,
            prevent_antiphase: false,
        }
    }
}

impl ImagerSettings {
    pub fn any_wider(&self) -> bool {
        self.width.iter().flatten().any(|&w| w > 0.0)
    }

    pub fn any_narrower(&self) -> bool {
        self.width.iter().flatten().any(|&w| w < 0.0)
    }
}

const ALLPASS_MS: [f32; 4] = [1.3, 2.9, 4.7, 7.1];
const HAAS_MS: f32 = 11.0;

/// A Schroeder all-pass diffuser.
struct Diffuser {
    buf: Vec<f32>,
    pos: usize,
    delay: usize,
}

impl Diffuser {
    fn new(delay: usize) -> Self {
        Self { buf: vec![0.0; delay.max(1)], pos: 0, delay: delay.max(1) }
    }

    #[inline]
    fn run(&mut self, x: f32, g: f32) -> f32 {
        let d = self.buf[self.pos];
        let v = x + g * d;
        self.buf[self.pos] = v;
        self.pos = (self.pos + 1) % self.delay;
        d - g * v
    }

    fn reset(&mut self) {
        self.buf.fill(0.0);
    }
}

struct LaneState {
    haas: Vec<f32>,
    haas_pos: usize,
    diffusers: [Diffuser; 4],
    inject_hp: [BiquadState; 2],
    rotate: [BiquadState; 2],
    band_mid_power: [f32; MAX_BANDS],
    band_side_power: [f32; MAX_BANDS],
}

pub struct Imager {
    settings: ImagerSettings,
    router: Router,
    xover: [Crossover; 2],
    bands: [[Vec<f32>; 2]; MAX_BANDS],
    lanes: [LaneState; 2],
    inject_hp: Sos,
    rotate: Sos,
    haas_len: usize,
    c_power: f32,
    /// Smoothed side gains per lane and band.
    gains: [[f32; MAX_BANDS]; 2],
    c_gain: f32,
}

impl Imager {
    pub fn new(sample_rate: f32) -> Self {
        let haas_len = (HAAS_MS * 0.001 * sample_rate) as usize;
        let lane = || LaneState {
            haas: vec![0.0; haas_len + 1],
            haas_pos: 0,
            diffusers: ALLPASS_MS.map(|ms| Diffuser::new((ms * 0.001 * sample_rate) as usize)),
            inject_hp: Default::default(),
            rotate: Default::default(),
            band_mid_power: [0.0; MAX_BANDS],
            band_side_power: [0.0; MAX_BANDS],
        };
        let mut inject_hp = Sos::identity();
        design_band(&BandDesign { shape: Shape::LowCut, freq: 250.0, gain_db: 0.0, q: 1.0, slope_db: 12.0 }, sample_rate as f64, &mut inject_hp);
        let mut rotate = Sos::identity();
        design_band(&BandDesign { shape: Shape::AllPass, freq: 900.0, gain_db: 0.0, q: 0.7, slope_db: 24.0 }, sample_rate as f64, &mut rotate);
        Self {
            settings: ImagerSettings::default(),
            router: Router::new(sample_rate),
            xover: [Crossover::new(sample_rate), Crossover::new(sample_rate)],
            bands: band_buffers(),
            lanes: [lane(), lane()],
            inject_hp,
            rotate,
            haas_len,
            c_power: coef(200.0, sample_rate),
            gains: [[1.0; MAX_BANDS]; 2],
            c_gain: coef(20.0, sample_rate),
        }
    }

    pub fn latency_for(&self, s: &ImagerSettings) -> usize {
        self.xover[0].latency_for(s.crossover.kind)
    }

    pub fn latency(&self) -> usize {
        self.latency_for(&self.settings)
    }

    pub fn crossover(&self) -> &Crossover {
        &self.xover[0]
    }

    pub fn reset(&mut self) {
        self.router.reset();
        self.xover.iter_mut().for_each(Crossover::reset);
        for l in &mut self.lanes {
            l.haas.fill(0.0);
            l.diffusers.iter_mut().for_each(Diffuser::reset);
            l.inject_hp = Default::default();
            l.rotate = Default::default();
        }
    }

    pub fn set(&mut self, s: &ImagerSettings) {
        if s.mode != self.settings.mode {
            self.reset();
        }
        for x in &mut self.xover {
            x.set(&s.crossover);
        }
        self.settings = *s;
    }

    /// The side gain a band's width gives.
    pub fn side_gain(width: f32, amount: f32) -> f32 {
        (1.0 + amount * width / 100.0).clamp(0.0, 2.0)
    }

    pub fn process(&mut self, l: &mut [f32], r: &mut [f32]) {
        let n = l.len().min(MAX_BLOCK);
        let s = self.settings;
        self.router.split(s.mode, &l[..n], &r[..n]);
        let nb = s.crossover.bands.clamp(1, MAX_BANDS);
        let stereoize = s.stereoize && s.any_wider();
        let recover = s.recover && s.any_narrower();
        let inject = s.stereoize_amount.clamp(0.0, 1.0) * 0.7;
        let rec_gain = db_to_gain(s.recover_gain);
        for lane in 0..s.mode.lanes() {
            let [a, b] = self.router.lane(lane);
            self.xover[lane].split(&a[..n], &b[..n], &mut self.bands);
            let st = &mut self.lanes[lane];
            let targets: [f32; MAX_BANDS] = std::array::from_fn(|k| {
                if s.lane_on[lane] && s.band_on[lane][k] {
                    Self::side_gain(s.width[lane][k], s.amount)
                } else {
                    1.0
                }
            });
            for i in 0..n {
                let (mut mid, mut side, mut lost) = (0.0f32, 0.0f32, 0.0f32);
                for band in 0..nb {
                    if s.band_solo.is_some_and(|b| b != band) {
                        continue;
                    }
                    let (x0, x1) = (self.bands[band][0][i], self.bands[band][1][i]);
                    let m = (x0 + x1) * 0.5;
                    let sd = (x0 - x1) * 0.5;
                    let g = &mut self.gains[lane][band];
                    let mut target = targets[band];
                    if s.prevent_antiphase && target > 1.0 {
                        st.band_mid_power[band] += (m * m - st.band_mid_power[band]) * self.c_power;
                        st.band_side_power[band] += (sd * sd - st.band_side_power[band]) * self.c_power;
                        // Keep the side below the mid: the channels never go out of phase
                        let limit = ((st.band_mid_power[band] + 1e-12) / (st.band_side_power[band] + 1e-12)).sqrt();
                        target = target.min(limit.max(1.0));
                    }
                    *g += (target - *g) * self.c_gain;
                    mid += m;
                    side += sd * *g;
                    if *g < 1.0 {
                        lost += sd * (1.0 - *g);
                    }
                }
                if stereoize {
                    let src = self.inject_hp.process(&mut st.inject_hp[..], mid as f64) as f32;
                    let d = match s.stereoize_mode {
                        StereoizeMode::One => {
                            let len = self.haas_len + 1;
                            st.haas[st.haas_pos] = src;
                            st.haas_pos = (st.haas_pos + 1) % len;
                            st.haas[st.haas_pos]
                        }
                        StereoizeMode::Two => {
                            let mut v = src;
                            for d in st.diffusers.iter_mut() {
                                v = d.run(v, 0.6);
                            }
                            v
                        }
                    };
                    side += d * inject;
                }
                if recover {
                    let rot = self.rotate.process(&mut st.rotate[..], lost as f64) as f32 * rec_gain;
                    if s.recover_solo {
                        mid = rot;
                        side = 0.0;
                    } else {
                        mid += rot;
                    }
                }
                a[i] = mid + side;
                b[i] = mid - side;
            }
        }
        self.router.merge(&mut l[..n], &mut r[..n], s.solo_lane);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SR: f32 = 48_000.0;

    fn run(im: &mut Imager, l: &mut [f32], r: &mut [f32]) {
        let mut start = 0;
        while start < l.len() {
            let end = (start + MAX_BLOCK).min(l.len());
            im.process(&mut l[start..end], &mut r[start..end]);
            start = end;
        }
    }

    fn stereo_signal(n: usize) -> (Vec<f32>, Vec<f32>) {
        let l: Vec<f32> = (0..n).map(|i| (i as f32 * 0.03).sin() * 0.5 + (i as f32 * 0.17).sin() * 0.2).collect();
        let r: Vec<f32> = (0..n).map(|i| (i as f32 * 0.03).sin() * 0.5 - (i as f32 * 0.17).sin() * 0.2).collect();
        (l, r)
    }

    #[test]
    fn minus_100_is_mono_and_zero_is_transparent() {
        let mut im = Imager::new(SR);
        let (l0, r0) = stereo_signal(20_000);
        let (mut l, mut r) = (l0.clone(), r0.clone());
        im.set(&ImagerSettings::default());
        run(&mut im, &mut l, &mut r);
        for i in 0..l.len() {
            assert!((l[i] - l0[i]).abs() < 1e-5);
        }
        let mut s = ImagerSettings::default();
        s.width[0][0] = -100.0;
        im.set(&s);
        let (mut l, mut r) = (l0.clone(), r0.clone());
        run(&mut im, &mut l, &mut r);
        for i in 10_000..l.len() {
            assert!((l[i] - r[i]).abs() < 1e-4);
        }
    }

    #[test]
    fn stereoize_widens_mono_but_keeps_the_mono_sum() {
        let mut im = Imager::new(SR);
        let mut s = ImagerSettings { stereoize: true, stereoize_amount: 1.0, ..Default::default() };
        s.width[0][0] = 50.0;
        for mode in [StereoizeMode::One, StereoizeMode::Two] {
            s.stereoize_mode = mode;
            im.set(&s);
            im.reset();
            let x: Vec<f32> = (0..20_000).map(|i| ((i * 7919) % 1000) as f32 / 1000.0 - 0.5).collect();
            let (mut l, mut r) = (x.clone(), x.clone());
            run(&mut im, &mut l, &mut r);
            let side: f32 = (10_000..20_000).map(|i| (l[i] - r[i]).abs()).sum();
            assert!(side > 100.0, "{mode:?}: {side}");
            for i in 0..20_000 {
                assert!(((l[i] + r[i]) * 0.5 - x[i]).abs() < 1e-4, "{mode:?}");
            }
        }
    }

    #[test]
    fn recover_sides_brings_lost_side_into_the_mid() {
        let mut im = Imager::new(SR);
        let mut s = ImagerSettings { recover: true, ..Default::default() };
        s.width[0][0] = -100.0;
        im.set(&s);
        // Pure side signal: narrowed to nothing, then recovered into the center
        let l: Vec<f32> = (0..20_000).map(|i| (i as f32 * 0.05).sin() * 0.5).collect();
        let r: Vec<f32> = l.iter().map(|v| -v).collect();
        let (mut ol, mut or) = (l.clone(), r.clone());
        run(&mut im, &mut ol, &mut or);
        let level: f32 = ol[10_000..].iter().map(|v| v.abs()).sum::<f32>() / 10_000.0;
        assert!(level > 0.2, "{level}");
        for i in 10_000..20_000 {
            assert!((ol[i] - or[i]).abs() < 1e-4, "mono");
        }
    }
}
