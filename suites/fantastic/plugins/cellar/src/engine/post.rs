//! The Post EQ on the reverb signal, with automatic gain compensation.

use crate::params::{Placement, PostShape, NUM_POST_BANDS};
use craft_dsp::filter::{design_band, shelf, BandDesign, BiquadState, Sos, MAX_SECTIONS};

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PostBand {
    pub shape: PostShape,
    pub freq: f32,
    pub gain: f32,
    pub q: f32,
    pub slope: f64,
    pub placement: Placement,
}

/// The band's filter design.
pub fn design(b: &PostBand, sample_rate: f64, out: &mut Sos) {
    design_band(
        &BandDesign {
            shape: b.shape.shape(),
            freq: b.freq as f64,
            gain_db: b.gain as f64,
            q: b.q as f64,
            slope_db: if b.shape.is_cut() { b.slope } else { 12.0 },
        },
        sample_rate,
        out,
    );
}

/// Gain (dB) that compensates the average level change of a set of bands, so tweaking the EQ
/// doesn't change how loud the reverb is.
pub fn compensation_db(bands: &[Option<PostBand>; NUM_POST_BANDS], sample_rate: f64) -> f32 {
    let mut designs = [(Sos::identity(), 0.0f64); NUM_POST_BANDS];
    for (d, b) in designs.iter_mut().zip(bands) {
        if let Some(b) = b {
            design(b, sample_rate, &mut d.0);
            d.1 = if b.placement == Placement::Stereo { 1.0 } else { 0.5 };
        }
    }
    let mut total = 0.0;
    let n = 32;
    for k in 0..n {
        let f = 100.0 * 100f64.powf(k as f64 / (n - 1) as f64);
        for (sos, w) in &designs {
            if *w > 0.0 {
                total += w * 20.0 * sos.magnitude(f, sample_rate).max(1e-6).log10();
            }
        }
    }
    (-total / n as f64).clamp(-24.0, 24.0) as f32
}

pub struct PostEq {
    sample_rate: f64,
    bands: [Option<PostBand>; NUM_POST_BANDS],
    sos: [Sos; NUM_POST_BANDS],
    state: [[[BiquadState; MAX_SECTIONS]; 2]; NUM_POST_BANDS],
    tilt_db: f32,
    tilt: Sos,
    tilt_state: [[BiquadState; MAX_SECTIONS]; 2],
    gain: f64,
}

impl PostEq {
    pub fn new(sample_rate: f64) -> Self {
        Self {
            sample_rate,
            bands: [None; NUM_POST_BANDS],
            sos: [Sos::identity(); NUM_POST_BANDS],
            state: [[[BiquadState::default(); MAX_SECTIONS]; 2]; NUM_POST_BANDS],
            tilt_db: f32::NAN,
            tilt: Sos::identity(),
            tilt_state: [[BiquadState::default(); MAX_SECTIONS]; 2],
            gain: 1.0,
        }
    }

    pub fn reset(&mut self) {
        self.state = [[[BiquadState::default(); MAX_SECTIONS]; 2]; NUM_POST_BANDS];
        self.tilt_state = [[BiquadState::default(); MAX_SECTIONS]; 2];
    }

    /// Updates the bands (redesigning only when they changed) and the brightness tilt.
    pub fn set(&mut self, bands: &[Option<PostBand>; NUM_POST_BANDS], tilt_db: f32) {
        if *bands != self.bands {
            for (i, b) in bands.iter().enumerate() {
                if *b != self.bands[i] {
                    match b {
                        Some(b) => design(b, self.sample_rate, &mut self.sos[i]),
                        None => self.sos[i].clear(),
                    }
                }
            }
            self.bands = *bands;
            self.gain = 10f64.powf(compensation_db(bands, self.sample_rate) as f64 / 20.0);
        }
        if (tilt_db - self.tilt_db).abs() > 0.01 || self.tilt_db.is_nan() {
            self.tilt_db = tilt_db;
            self.tilt.clear();
            if tilt_db.abs() > 0.01 {
                let k = shelf::prewarp(3000.0, self.sample_rate);
                shelf::push_high_shelf(&mut self.tilt, k, 1, 10f64.powf(tilt_db as f64 / 20.0));
            }
        }
    }

    #[inline]
    pub fn process(&mut self, x: [f32; 2], stereo: bool) -> [f32; 2] {
        let (mut l, mut r) = (x[0] as f64, x[1] as f64);
        for (i, b) in self.bands.iter().enumerate() {
            let Some(b) = b else { continue };
            let sos = &self.sos[i];
            let st = &mut self.state[i];
            match (b.placement, stereo) {
                (Placement::Stereo, _) | (_, false) => {
                    l = sos.process(&mut st[0], l);
                    r = sos.process(&mut st[1], r);
                }
                (Placement::Left, true) => l = sos.process(&mut st[0], l),
                (Placement::Right, true) => r = sos.process(&mut st[1], r),
                (Placement::Mid, true) => {
                    let m = sos.process(&mut st[0], 0.5 * (l + r));
                    let s = 0.5 * (l - r);
                    l = m + s;
                    r = m - s;
                }
                (Placement::Side, true) => {
                    let m = 0.5 * (l + r);
                    let s = sos.process(&mut st[1], 0.5 * (l - r));
                    l = m + s;
                    r = m - s;
                }
            }
        }
        l = self.tilt.process(&mut self.tilt_state[0], l) * self.gain;
        r = self.tilt.process(&mut self.tilt_state[1], r) * self.gain;
        [l as f32, r as f32]
    }
}
