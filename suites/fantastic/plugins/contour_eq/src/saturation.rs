//! Per-band saturation. The band's frequency region is filtered out of the signal, driven into a
//! waveshaper at twice the sample rate, and only the difference the shaper makes (harmonics and
//! peak rounding) is added back. At 0 % nothing changes, and the rest of the spectrum is never
//! touched except by the harmonics the band generates.

use crate::params::SatType;
use craft_dsp::dsp::DcBlocker;
use craft_dsp::filter::{design_band, BandDesign, BiquadState, Shape, Sos, MAX_SECTIONS};
use craft_dsp::halfband_iir::Oversampler2x;
use std::f64::consts::PI;

/// Drive into the shaper at 100 %.
const MAX_DRIVE_DB: f64 = 24.0;
/// Below this amount the effect fades in linearly, so 0 % is exactly clean.
const FADE_IN: f64 = 0.1;
const TUBE_BIAS: f32 = 0.3;
const SHEEN_BIAS: f32 = 0.12;
/// Sheen tilts the signal into the shaper up by this much above `SHEEN_CORNER`, then takes
/// part of it back out of the result, so its harmonics come mostly from the upper mids and highs.
const SHEEN_PRE_DB: f64 = 9.0;
const SHEEN_POST_DB: f64 = -5.0;
const SHEEN_CORNER: f64 = 2500.0;

type States = [BiquadState; MAX_SECTIONS];

/// Rational tanh approximation; saturates at ±1 beyond |x| = 3.
#[inline]
fn soft(x: f32) -> f32 {
    let x = x.clamp(-3.0, 3.0);
    x * (27.0 + x * x) / (27.0 + 9.0 * x * x)
}

/// Slope of `soft` at `x`, used to keep the biased curves at unity gain for small signals.
fn soft_slope(x: f32) -> f32 {
    let h = 1e-3;
    (soft(x + h) - soft(x - h)) / (2.0 * h)
}

/// The transfer curve of each type, unity gain at the origin.
#[inline]
fn curve(t: SatType, u: f32, tube_norm: f32, sheen_norm: f32) -> f32 {
    match t {
        SatType::Tape => soft(u),
        SatType::Tube => (soft(u + TUBE_BIAS) - soft(TUBE_BIAS)) * tube_norm,
        SatType::Transistor => {
            let u2 = u * u;
            u / (1.0 + u2 * u2).sqrt().sqrt()
        }
        SatType::Sheen => (soft(u + SHEEN_BIAS) - soft(SHEEN_BIAS)) * sheen_norm,
    }
}

/// The part of the spectrum a band saturates, or `None` for the whole signal.
fn region(d: &BandDesign) -> Option<BandDesign> {
    let (shape, q, slope_db) = match d.shape {
        Shape::LowShelf => (Shape::HighCut, 0.707, 12.0),
        Shape::HighShelf => (Shape::LowCut, 0.707, 12.0),
        // A cut saturates what it keeps
        Shape::LowCut => (Shape::LowCut, 0.707, 12.0),
        Shape::HighCut => (Shape::HighCut, 0.707, 12.0),
        Shape::TiltShelf | Shape::FlatTilt => return None,
        _ => (Shape::BandPass, d.q.max(0.3), 12.0),
    };
    Some(BandDesign {
        shape,
        freq: d.freq,
        gain_db: 0.0,
        q,
        slope_db,
    })
}

fn one_pole_coef(freq: f64, sample_rate: f64) -> f32 {
    (1.0 - (-2.0 * PI * freq / sample_rate).exp()) as f32
}

#[derive(Default)]
struct Channel {
    region: Sos,
    key: Option<BandDesign>,
    whole: bool,
    states: States,
    os: Oversampler2x,
    dc: DcBlocker,
    pre_lp: f32,
    post_lp: f32,
}

pub struct BandSaturator {
    ch: [Channel; 2],
    tube_norm: f32,
    sheen_norm: f32,
    sample_rate: f64,
    /// Energy of the band signal and of what saturation added, since the last `take_level()`.
    band_energy: f64,
    added_energy: f64,
}

impl Default for BandSaturator {
    fn default() -> Self {
        Self {
            ch: Default::default(),
            tube_norm: 1.0 / soft_slope(TUBE_BIAS),
            sheen_norm: 1.0 / soft_slope(SHEEN_BIAS),
            sample_rate: 48_000.0,
            band_energy: 0.0,
            added_energy: 0.0,
        }
    }
}

impl BandSaturator {
    pub fn reset(&mut self) {
        for c in &mut self.ch {
            c.states.iter_mut().for_each(BiquadState::reset);
            c.os.reset();
            c.dc = DcBlocker::new(0.9995);
            c.pre_lp = 0.0;
            c.post_lp = 0.0;
        }
        self.band_energy = 0.0;
        self.added_energy = 0.0;
    }

    /// Sets the region channel `ch` saturates from the design of the band on that channel.
    pub fn configure(&mut self, ch: usize, design: &BandDesign, sample_rate: f64) {
        self.sample_rate = sample_rate;
        let c = &mut self.ch[ch];
        let key = region(design);
        let changed_shape = c.key.map(|k| (k.shape, k.slope_db)) != key.map(|k| (k.shape, k.slope_db));
        if key != c.key {
            match &key {
                Some(r) => design_band(r, sample_rate, &mut c.region),
                None => c.region.clear(),
            }
            if changed_shape {
                c.states.iter_mut().for_each(BiquadState::reset);
            }
            c.whole = key.is_none();
            c.key = key;
        }
    }

    /// Saturates channel `ch` of the block in place. `amount` is 0..=1.
    pub fn process(&mut self, ch: usize, t: SatType, amount: f64, samples: &mut [f32]) {
        if amount <= 0.0 {
            return;
        }
        let drive = 10f64.powf(amount * MAX_DRIVE_DB / 20.0) as f32;
        let inv_drive = 1.0 / drive;
        let fade = (amount / FADE_IN).min(1.0) as f32;
        let (tube_norm, sheen_norm) = (self.tube_norm, self.sheen_norm);
        let sheen = t == SatType::Sheen;
        let a = one_pole_coef(SHEEN_CORNER, self.sample_rate);
        let pre_gain = (10f64.powf(SHEEN_PRE_DB / 20.0) - 1.0) as f32;
        let post_gain = 10f64.powf(SHEEN_POST_DB / 20.0) as f32;

        let c = &mut self.ch[ch];
        let (mut band_e, mut added_e) = (0.0f64, 0.0f64);
        for x in samples.iter_mut() {
            let b = if c.whole {
                *x
            } else {
                c.region.process(&mut c.states, *x as f64) as f32
            };
            let mut u = b;
            if sheen {
                c.pre_lp += a * (u - c.pre_lp);
                u += pre_gain * (u - c.pre_lp);
            }
            let hi = c.os.up(u * drive);
            let residual = [
                (curve(t, hi[0], tube_norm, sheen_norm) - hi[0]) * inv_drive,
                (curve(t, hi[1], tube_norm, sheen_norm) - hi[1]) * inv_drive,
            ];
            let mut r = c.os.down(residual);
            if sheen {
                c.post_lp += a * (r - c.post_lp);
                r = c.post_lp + (r - c.post_lp) * post_gain;
            }
            let r = c.dc.process(r) * fade;
            *x += r;
            band_e += (b as f64) * (b as f64);
            added_e += (r as f64) * (r as f64);
        }
        self.band_energy += band_e;
        self.added_energy += added_e;
    }

    /// How much saturation added relative to the band signal since the last call, in dB
    /// (about -60 when barely touched, toward 0 when heavily driven).
    pub fn take_level(&mut self) -> f32 {
        let level = if self.band_energy > 1e-12 {
            (10.0 * (self.added_energy / self.band_energy + 1e-12).log10()) as f32
        } else {
            -120.0
        };
        self.band_energy = 0.0;
        self.added_energy = 0.0;
        level
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FS: f64 = 48_000.0;

    fn sine(freq: f64, amp: f32, n: usize) -> Vec<f32> {
        (0..n).map(|i| amp * (2.0 * PI * freq * i as f64 / FS).sin() as f32).collect()
    }

    fn amplitude(x: &[f32], freq: f64) -> f64 {
        let (mut re, mut im) = (0.0, 0.0);
        for (n, &v) in x.iter().enumerate() {
            let ph = 2.0 * PI * freq * n as f64 / FS;
            re += v as f64 * ph.cos();
            im += v as f64 * ph.sin();
        }
        2.0 * (re * re + im * im).sqrt() / x.len() as f64
    }

    fn bell(freq: f64) -> BandDesign {
        BandDesign {
            shape: Shape::Bell,
            freq,
            gain_db: 0.0,
            q: 1.0,
            slope_db: 12.0,
        }
    }

    #[test]
    fn zero_amount_is_bit_exact() {
        let mut s = BandSaturator::default();
        s.configure(0, &bell(1000.0), FS);
        let input = sine(1000.0, 0.8, 4800);
        let mut x = input.clone();
        s.process(0, SatType::Tube, 0.0, &mut x);
        assert_eq!(x, input);
    }

    #[test]
    fn every_type_adds_harmonics_in_band() {
        for t in SatType::ALL {
            let mut s = BandSaturator::default();
            s.configure(0, &bell(500.0), FS);
            let mut x = sine(500.0, 0.15, 48_000);
            s.process(0, t, 0.8, &mut x);
            let x = &x[8000..];
            let fund = amplitude(x, 500.0);
            let h2 = amplitude(x, 1000.0);
            let h3 = amplitude(x, 1500.0);
            let thd = 20.0 * ((h2 * h2 + h3 * h3).sqrt() / fund).log10();
            assert!(thd > -40.0, "{t:?}: harmonics at {thd:.1} dB");
            assert!(fund > 0.075, "{t:?}: fundamental collapsed to {fund}");
        }
    }

    #[test]
    fn tube_is_even_and_tape_is_odd() {
        let run = |t| {
            let mut s = BandSaturator::default();
            s.configure(0, &bell(500.0), FS);
            let mut x = sine(500.0, 0.5, 48_000);
            s.process(0, t, 0.6, &mut x);
            let x = &x[8000..];
            (amplitude(x, 1000.0), amplitude(x, 1500.0))
        };
        let (tape2, tape3) = run(SatType::Tape);
        assert!(tape2 < tape3 * 0.05, "tape h2 {tape2} h3 {tape3}");
        let (tube2, _) = run(SatType::Tube);
        assert!(tube2 > tape2 * 20.0, "tube h2 {tube2}");
    }

    #[test]
    fn leaves_other_regions_alone() {
        // A bell at 5 kHz must not change a 100 Hz tone
        let mut s = BandSaturator::default();
        s.configure(0, &bell(5000.0), FS);
        let input = sine(100.0, 0.8, 48_000);
        let mut x = input.clone();
        s.process(0, SatType::Transistor, 1.0, &mut x);
        let diff = x[8000..]
            .iter()
            .zip(&input[8000..])
            .map(|(a, b)| (a - b).abs())
            .fold(0.0f32, f32::max);
        assert!(diff < 0.002, "changed by {diff}");
    }

    #[test]
    fn level_reports_how_hard_it_works() {
        let level = |amount| {
            let mut s = BandSaturator::default();
            s.configure(0, &bell(1000.0), FS);
            let mut x = sine(1000.0, 0.5, 24_000);
            s.process(0, SatType::Tape, amount, &mut x);
            s.take_level()
        };
        let (soft, hard) = (level(0.2), level(1.0));
        assert!(hard > soft + 10.0, "soft {soft} hard {hard}");
    }
}
