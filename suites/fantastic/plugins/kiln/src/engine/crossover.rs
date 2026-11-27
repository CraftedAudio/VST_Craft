//! Multiband split with up to five crossovers whose bands sum back to a flat response.
//!
//! Each crossover is Linkwitz-Riley (a squared Butterworth) at 12, 24 or 48 dB/oct, or an exact
//! complementary first-order split at 6 dB/oct (`HP = x - LP`). The bands below each crossover
//! pass through that crossover's allpass (`LP + HP`), so all bands stay phase aligned and their
//! sum is an allpass: flat magnitude.

use crate::params::{Slope, MAX_BANDS, MAX_CROSSOVERS};
use craft_dsp::filter::{design_band, BandDesign, BiquadState, Shape, Sos, MAX_SECTIONS};

#[derive(Clone, Copy)]
struct Crossover {
    lp: Sos,
    hp: Sos,
    /// 12 dB/oct Linkwitz-Riley needs an inverted high pass to sum to an allpass.
    invert_hp: bool,
    /// 6 dB/oct: the high pass is the complement of the low pass.
    complementary: bool,
}

impl Default for Crossover {
    fn default() -> Self {
        Self {
            lp: Sos::identity(),
            hp: Sos::identity(),
            invert_hp: false,
            complementary: true,
        }
    }
}

fn squared_butterworth(shape: Shape, freq: f64, order: usize, sample_rate: f64) -> Sos {
    let mut one = Sos::identity();
    design_band(
        &BandDesign {
            shape,
            freq,
            gain_db: 0.0,
            q: 1.0,
            slope_db: 6.0 * order as f64,
        },
        sample_rate,
        &mut one,
    );
    let mut out = Sos::identity();
    for _ in 0..2 {
        one.sections().iter().for_each(|s| out.push(*s));
    }
    out
}

impl Crossover {
    fn design(freq: f64, slope: Slope, sample_rate: f64) -> Self {
        let freq = freq.min(sample_rate * 0.45);
        match slope {
            Slope::S6 => {
                let mut lp = Sos::identity();
                design_band(
                    &BandDesign {
                        shape: Shape::HighCut,
                        freq,
                        gain_db: 0.0,
                        q: 1.0,
                        slope_db: 6.0,
                    },
                    sample_rate,
                    &mut lp,
                );
                Self {
                    lp,
                    hp: Sos::identity(),
                    invert_hp: false,
                    complementary: true,
                }
            }
            _ => {
                let order = match slope {
                    Slope::S12 => 1,
                    Slope::S24 => 2,
                    _ => 4,
                };
                Self {
                    lp: squared_butterworth(Shape::HighCut, freq, order, sample_rate),
                    hp: squared_butterworth(Shape::LowCut, freq, order, sample_rate),
                    invert_hp: order % 2 == 1,
                    complementary: false,
                }
            }
        }
    }
}

type State = [BiquadState; MAX_SECTIONS];

fn empty() -> State {
    [BiquadState::default(); MAX_SECTIONS]
}

/// Splits one channel into `count` bands.
#[derive(Clone)]
pub struct Splitter {
    lp: [State; MAX_CROSSOVERS],
    hp: [State; MAX_CROSSOVERS],
    /// Allpass states: [band][crossover], each with a low and a high pass part.
    ap: [[(State, State); MAX_CROSSOVERS]; MAX_BANDS],
}

impl Default for Splitter {
    fn default() -> Self {
        Self {
            lp: [empty(); MAX_CROSSOVERS],
            hp: [empty(); MAX_CROSSOVERS],
            ap: [[(empty(), empty()); MAX_CROSSOVERS]; MAX_BANDS],
        }
    }
}

/// The crossover designs for the current settings, shared by both channels.
#[derive(Clone, Copy)]
pub struct CrossoverBank {
    crossovers: [Crossover; MAX_CROSSOVERS],
    built: [(f32, Slope); MAX_CROSSOVERS],
    pub count: usize,
    sample_rate: f64,
}

impl CrossoverBank {
    pub fn new(sample_rate: f64) -> Self {
        Self {
            crossovers: [Crossover::default(); MAX_CROSSOVERS],
            built: [(0.0, Slope::S6); MAX_CROSSOVERS],
            count: 1,
            sample_rate,
        }
    }

    /// Sets the band count and crossovers, redesigning only the ones that changed.
    pub fn set(&mut self, count: usize, crossovers: &[(f32, Slope); MAX_CROSSOVERS]) {
        self.count = count.clamp(1, MAX_BANDS);
        for (k, &(freq, slope)) in crossovers.iter().enumerate().take(self.count - 1) {
            if self.built[k] != (freq, slope) {
                self.built[k] = (freq, slope);
                self.crossovers[k] = Crossover::design(freq as f64, slope, self.sample_rate);
            }
        }
    }

    /// Writes the band signals of `x` into `out[..count]`.
    #[inline]
    pub fn split(&self, s: &mut Splitter, x: f64, out: &mut [f64; MAX_BANDS]) {
        let n = self.count;
        let mut rest = x;
        for k in 0..n - 1 {
            let c = &self.crossovers[k];
            let low = c.lp.process(&mut s.lp[k], rest);
            rest = if c.complementary {
                rest - low
            } else {
                let h = c.hp.process(&mut s.hp[k], rest);
                if c.invert_hp {
                    -h
                } else {
                    h
                }
            };
            out[k] = low;
        }
        out[n - 1] = rest;
        // Phase-align the lower bands with the crossovers above them
        for (band, value) in out.iter_mut().enumerate().take(n - 1) {
            for j in band + 1..n - 1 {
                let c = &self.crossovers[j];
                if c.complementary {
                    continue;
                }
                let (lp_state, hp_state) = &mut s.ap[band][j];
                let l = c.lp.process(lp_state, *value);
                let h = c.hp.process(hp_state, *value);
                *value = l + if c.invert_hp { -h } else { h };
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bands_sum_to_a_flat_response() {
        let sr = 48_000.0;
        let freqs = [(150.0, Slope::S6), (700.0, Slope::S12), (2500.0, Slope::S24), (6000.0, Slope::S48), (12_000.0, Slope::S24)];
        for count in 1..=MAX_BANDS {
            let mut bank = CrossoverBank::new(sr);
            bank.set(count, &freqs);
            let mut s = Splitter::default();
            let n = 1 << 14;
            let mut ir = vec![0.0f64; n];
            let mut out = [0.0; MAX_BANDS];
            for (i, v) in ir.iter_mut().enumerate() {
                bank.split(&mut s, if i == 0 { 1.0 } else { 0.0 }, &mut out);
                *v = out[..count].iter().sum();
            }
            for f in [40.0, 150.0, 700.0, 1800.0, 2500.0, 6000.0, 12_000.0, 18_000.0] {
                let w = std::f64::consts::TAU * f / sr;
                let (re, im) = ir.iter().enumerate().fold((0.0, 0.0), |(re, im), (k, &v)| (re + v * (w * k as f64).cos(), im - v * (w * k as f64).sin()));
                let db = 10.0 * (re * re + im * im).log10();
                assert!(db.abs() < 0.05, "{count} bands, {f} Hz: {db:.3} dB");
            }
        }
    }
}
