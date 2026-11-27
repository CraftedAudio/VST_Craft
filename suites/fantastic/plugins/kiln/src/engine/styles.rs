//! The distortion styles: tone shaping around each style's nonlinearity, and the nonlinear core
//! itself (which runs oversampled in High Quality mode). These are original designs.

use crate::params::Style;
use craft_dsp::filter::Shape;

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Kind {
    /// Asymmetric soft clipping (even harmonics); `sag` lets loud passages shift the bias.
    Tube { asym: f32, sag: f32 },
    /// Smooth saturation with a softened knee.
    Tape { knee: f32 },
    /// Cascaded gain stages with an interstage high pass, like a guitar preamp.
    Amp { stages: u8, asym: f32 },
    /// Gentle, mostly odd-order saturation that grows with level.
    Transformer { asym: f32 },
    Soft,
    Heavy,
    Smudge,
    Breakdown,
    Foldback,
    Rectify,
    Destroy,
}

/// A linear EQ stage: (shape, frequency, gain dB, q, slope dB/oct).
pub type Eq = (Shape, f64, f64, f64, f64);

#[derive(Debug, Clone, Copy)]
pub struct Model {
    pub kind: Kind,
    /// Gain in dB at 0% drive.
    pub base_db: f32,
    /// Extra gain in dB at 100% drive.
    pub drive_db: f32,
    pub pre: &'static [Eq],
    pub post: &'static [Eq],
}

use Shape::*;

const CAB_AMERICAN: &[Eq] = &[(LowCut, 80.0, 0.0, 1.0, 12.0), (Bell, 600.0, -4.0, 0.8, 12.0), (Bell, 2800.0, 3.0, 1.2, 12.0), (HighCut, 6500.0, 0.0, 1.0, 24.0)];
const CAB_BRITISH: &[Eq] = &[(LowCut, 90.0, 0.0, 1.0, 12.0), (Bell, 900.0, 4.0, 0.9, 12.0), (Bell, 2200.0, 2.0, 1.4, 12.0), (HighCut, 5000.0, 0.0, 1.0, 24.0)];
const CAB_SMOOTH: &[Eq] = &[(LowCut, 80.0, 0.0, 1.0, 12.0), (Bell, 400.0, 2.0, 0.8, 12.0), (HighCut, 4000.0, 0.0, 1.0, 24.0)];
const CAB_CLEAN: &[Eq] = &[(LowCut, 70.0, 0.0, 1.0, 12.0), (Bell, 3000.0, 2.0, 1.0, 12.0), (HighCut, 8000.0, 0.0, 1.0, 12.0)];
const AMP_PRE: &[Eq] = &[(LowCut, 120.0, 0.0, 1.0, 12.0), (Bell, 800.0, 3.0, 0.7, 12.0)];
const TAPE_PRE: &[Eq] = &[(HighShelf, 4000.0, 4.0, 1.0, 6.0)];
const TAPE_POST_CLEAN: &[Eq] = &[(HighShelf, 4000.0, -4.0, 1.0, 6.0), (Bell, 90.0, 1.5, 1.0, 12.0)];
const TAPE_POST_WARM: &[Eq] = &[(HighShelf, 4000.0, -4.0, 1.0, 6.0), (Bell, 80.0, 2.5, 1.0, 12.0), (HighCut, 14_000.0, 0.0, 1.0, 12.0)];
const TAPE_POST_EXTREME: &[Eq] = &[(HighShelf, 4000.0, -4.0, 1.0, 6.0), (Bell, 70.0, 3.0, 1.0, 12.0), (HighCut, 9000.0, 0.0, 1.0, 12.0)];
const RADIO_PRE: &[Eq] = &[(LowCut, 300.0, 0.0, 1.0, 12.0), (HighCut, 4000.0, 0.0, 1.0, 12.0), (Bell, 1500.0, 4.0, 1.0, 12.0)];
const WARM_POST: &[Eq] = &[(LowShelf, 150.0, 1.5, 1.0, 12.0), (HighCut, 15_000.0, 0.0, 1.0, 6.0)];
const XFMR_POST: &[Eq] = &[(LowShelf, 100.0, 1.0, 1.0, 12.0), (HighShelf, 12_000.0, -1.0, 1.0, 12.0)];
const LUSH_POST: &[Eq] = &[(LowShelf, 120.0, 2.0, 1.0, 12.0), (Bell, 3000.0, 1.0, 0.7, 12.0), (HighShelf, 10_000.0, -2.0, 1.0, 12.0)];
const NONE: &[Eq] = &[];

pub fn model(style: Style) -> Model {
    use Kind::*;
    let m = |kind, base_db, drive_db, pre, post| Model {
        kind,
        base_db,
        drive_db,
        pre,
        post,
    };
    match style {
        Style::SubtleTube => m(Tube { asym: 0.08, sag: 0.0 }, -12.0, 18.0, NONE, NONE),
        Style::CleanTube => m(Tube { asym: 0.15, sag: 0.0 }, -6.0, 30.0, NONE, NONE),
        Style::WarmTube => m(Tube { asym: 0.25, sag: 0.1 }, -3.0, 32.0, NONE, WARM_POST),
        Style::RadioTube => m(Tube { asym: 0.3, sag: 0.1 }, 0.0, 30.0, RADIO_PRE, NONE),
        Style::JuicyTube => m(Tube { asym: 0.4, sag: 0.3 }, 3.0, 36.0, NONE, WARM_POST),
        Style::BrokenTube => m(Tube { asym: 0.7, sag: 0.8 }, 6.0, 36.0, NONE, NONE),
        Style::SubtleTape => m(Tape { knee: 3.0 }, -12.0, 18.0, TAPE_PRE, TAPE_POST_CLEAN),
        Style::CleanTape => m(Tape { knee: 2.5 }, -6.0, 28.0, TAPE_PRE, TAPE_POST_CLEAN),
        Style::WarmTape => m(Tape { knee: 2.0 }, -3.0, 32.0, TAPE_PRE, TAPE_POST_WARM),
        Style::ExtremeTape => m(Tape { knee: 1.5 }, 3.0, 36.0, TAPE_PRE, TAPE_POST_EXTREME),
        Style::CleanAmp => m(Amp { stages: 1, asym: 0.15 }, 0.0, 24.0, AMP_PRE, CAB_CLEAN),
        Style::AmericanAmp => m(Amp { stages: 2, asym: 0.15 }, 6.0, 30.0, AMP_PRE, CAB_AMERICAN),
        Style::BritishAmp => m(Amp { stages: 2, asym: 0.3 }, 6.0, 30.0, AMP_PRE, CAB_BRITISH),
        Style::CrunchyAmp => m(Amp { stages: 2, asym: 0.4 }, 12.0, 30.0, AMP_PRE, CAB_BRITISH),
        Style::SmoothLead => m(Amp { stages: 3, asym: 0.2 }, 12.0, 30.0, AMP_PRE, CAB_SMOOTH),
        Style::ScreamingLead => m(Amp { stages: 3, asym: 0.35 }, 18.0, 30.0, AMP_PRE, CAB_AMERICAN),
        Style::SubtleTransformer => m(Transformer { asym: 0.05 }, -12.0, 18.0, NONE, XFMR_POST),
        Style::WarmTransformer => m(Transformer { asym: 0.15 }, -6.0, 26.0, NONE, XFMR_POST),
        Style::LushTransformer => m(Transformer { asym: 0.25 }, -3.0, 30.0, NONE, LUSH_POST),
        Style::GentleSaturation => m(Soft, -6.0, 30.0, NONE, NONE),
        Style::HeavySaturation => m(Heavy, 0.0, 36.0, NONE, NONE),
        Style::Smudge => m(Smudge, 0.0, 18.0, NONE, NONE),
        Style::Breakdown => m(Breakdown, 3.0, 24.0, NONE, NONE),
        Style::Foldback => m(Foldback, 0.0, 30.0, NONE, NONE),
        Style::Rectify => m(Rectify, 0.0, 18.0, NONE, NONE),
        Style::Destroy => m(Destroy, 0.0, 18.0, NONE, NONE),
    }
}

/// tanh via a 7th order Pade approximation (error below 1e-4), much cheaper than the
/// library function in the oversampled inner loop.
#[inline]
pub fn tanh(x: f32) -> f32 {
    if x.abs() > 4.97 {
        return x.signum();
    }
    let x2 = x * x;
    x * (135_135.0 + x2 * (17_325.0 + x2 * (378.0 + x2))) / (135_135.0 + x2 * (62_370.0 + x2 * (3150.0 + x2 * 28.0)))
}

/// Asymmetric soft clipper with unity small-signal gain.
#[inline]
fn tube(x: f32, asym: f32) -> f32 {
    let t = tanh(asym);
    (tanh(x + asym) - t) / (1.0 - t * t)
}

#[inline]
fn knee_clip(x: f32, p: f32) -> f32 {
    x / (1.0 + x.abs().powf(p)).powf(1.0 / p)
}

/// A tube whose operating point has shifted by `shift` (sag). The gain stays normalized to the
/// unshifted curve, so sag changes the character, not the loudness.
#[inline]
fn tube_shifted(x: f32, asym: f32, shift: f32) -> f32 {
    let t = tanh(asym);
    let b = tanh(asym + shift);
    (tanh(x + asym + shift) - b) / (1.0 - t * t)
}

/// Triangle wavefolder: unity below 1, folding back above.
#[inline]
fn fold(x: f32) -> f32 {
    let t = (x + 1.0) * 0.25;
    4.0 * (t - (t + 0.5).floor()).abs() - 1.0
}

/// The memoryless part of each style, used for level compensation.
pub fn static_curve(kind: Kind, x: f32, amount: f32) -> f32 {
    match kind {
        Kind::Tube { asym, .. } => tube(x, asym),
        Kind::Tape { knee } => knee_clip(x, knee),
        Kind::Amp { stages, asym } => {
            let mut y = tube(x, asym);
            for _ in 1..stages {
                y = tanh(y * 3.0) * 0.7;
            }
            y
        }
        Kind::Transformer { asym } => tube(x * (1.0 + 0.3 * x.abs()), asym) / 1.3,
        Kind::Soft => x / (1.0 + x.abs()),
        Kind::Heavy => {
            // Cubic soft clip: unity slope at zero, flat at full scale from |x| = 1.5
            let t = (x / 1.5).clamp(-1.0, 1.0);
            1.5 * t - 0.5 * t * t * t
        }
        Kind::Smudge => tanh(x),
        Kind::Breakdown => tanh(3.0 * x),
        Kind::Foldback => fold(x),
        Kind::Rectify => tanh((1.0 - amount) * x + amount * x.abs()),
        Kind::Destroy => x.clamp(-1.0, 1.0),
    }
}

/// Per-channel state of the nonlinear core (at the oversampled rate).
pub struct Core {
    buf: Vec<f32>,
    pos: usize,
    smudge_prev: f32,
    interstage: [f32; 3],
    sag: f32,
    flip: f32,
    lp: f32,
    high: bool,
    hold: u32,
    held: f32,
    /// The rate the cached coefficient below was computed for.
    rate: f32,
    amp_coef: f32,
}

/// Longest smudge delay in seconds.
const SMUDGE_MAX_S: f32 = 0.025;

impl Core {
    pub fn new(max_rate: f32) -> Self {
        Self {
            buf: vec![0.0; (SMUDGE_MAX_S * max_rate) as usize + 8],
            pos: 0,
            smudge_prev: 0.0,
            interstage: [0.0; 3],
            sag: 0.0,
            flip: 1.0,
            lp: 0.0,
            high: false,
            hold: 0,
            held: 0.0,
            rate: 0.0,
            amp_coef: 0.0,
        }
    }

    pub fn reset(&mut self) {
        self.buf.iter_mut().for_each(|v| *v = 0.0);
        self.smudge_prev = 0.0;
        self.interstage = [0.0; 3];
        self.sag = 0.0;
        self.flip = 1.0;
        self.lp = 0.0;
        self.high = false;
        self.hold = 0;
        self.held = 0.0;
    }

    /// Processes one oversampled sample. `x` already includes the drive gain; `amount` is the
    /// drive knob (0..1); `rate` the processing rate and `factor` the oversampling factor.
    #[inline]
    pub fn process(&mut self, kind: Kind, x: f32, amount: f32, rate: f32, factor: u32) -> f32 {
        match kind {
            Kind::Tube { asym, sag } => {
                // Loud passages shift the operating point, like a sagging supply
                self.sag += (x.abs() - self.sag) * (30.0 / rate);
                tube_shifted(x, asym, sag * self.sag.min(2.0) * 0.3)
            }
            Kind::Amp { stages, asym } => {
                // A one-pole high pass between the stages keeps the low end tight
                if rate != self.rate {
                    self.rate = rate;
                    self.amp_coef = 1.0 - (-std::f32::consts::TAU * 150.0 / rate).exp();
                }
                let coef = self.amp_coef;
                let mut y = tube(x, asym);
                for s in 1..stages as usize {
                    self.interstage[s] += (y - self.interstage[s]) * coef;
                    y = tanh((y - self.interstage[s]) * 3.0) * 0.7;
                }
                y
            }
            Kind::Smudge => {
                // The signal modulates its own delay time: smearing, stretching pitch wobbles
                let len = self.buf.len();
                self.buf[self.pos] = x;
                let max = (SMUDGE_MAX_S * rate).min(len as f32 - 4.0);
                let d = 1.0 + amount * max * (0.5 + 0.5 * tanh(3.0 * self.smudge_prev));
                let read = self.pos as f32 + len as f32 - d;
                let i = read.floor();
                let t = read - i;
                let a = self.buf[i as usize % len];
                let b = self.buf[(i as usize + 1) % len];
                self.pos = (self.pos + 1) % len;
                let y = tanh(a + (b - a) * t);
                self.smudge_prev = y;
                0.5 * (y + tanh(x))
            }
            Kind::Breakdown => {
                // A sub-octave from a flip-flop on the zero crossings, then hard clipping
                self.lp += (x - self.lp) * (std::f32::consts::TAU * 400.0 / rate);
                // Toggles once per input cycle (with hysteresis): a square wave an octave down
                if !self.high && self.lp > 0.02 {
                    self.high = true;
                } else if self.high && self.lp < -0.02 {
                    self.high = false;
                    self.flip = -self.flip;
                }
                self.held += (x.abs() - self.held) * (20.0 / rate);
                let sub = self.flip * self.held;
                tanh(3.0 * (x + amount * 1.5 * sub))
            }
            Kind::Destroy => {
                // Sample rate reduction (relative to the base rate) and bit crushing
                let period = 1 + (amount * amount * 30.0) as u32 * factor;
                if self.hold == 0 {
                    let bits = 16.0 - 13.0 * amount;
                    let steps = 2f32.powf(bits - 1.0);
                    self.held = (x * steps).round() / steps;
                    self.hold = period;
                }
                self.hold -= 1;
                self.held.clamp(-1.0, 1.0)
            }
            _ => static_curve(kind, x, amount),
        }
    }
}

/// Level compensation for a style at a drive: the output-to-input ratio for a -12 dBFS sine
/// through the style's static curve, inverted, so drive doesn't change the loudness much.
pub fn compensation(m: &Model, drive_gain: f32, amount: f32) -> f32 {
    let n = 48;
    let amp = 0.25;
    let (mut e_in, mut e_out) = (0.0f32, 0.0f32);
    for k in 0..n {
        let x = amp * (std::f32::consts::TAU * k as f32 / n as f32).sin();
        let y = static_curve(m.kind, x * drive_gain, amount);
        e_in += x * x;
        e_out += y * y;
    }
    let ratio = (e_out / e_in.max(1e-12)).sqrt();
    (1.0 / ratio.max(1e-3)).clamp(0.05, 8.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn curves_are_bounded_and_near_unity_for_small_signals() {
        for style in Style::all() {
            let m = model(style);
            for k in -100..=100 {
                let x = k as f32 * 0.5;
                let y = static_curve(m.kind, x, 0.5);
                assert!(y.is_finite() && y.abs() <= 3.0, "{style:?}: f({x}) = {y}");
            }
            if !matches!(m.kind, Kind::Rectify | Kind::Breakdown | Kind::Destroy | Kind::Amp { .. }) {
                let g = static_curve(m.kind, 0.001, 0.0) / 0.001;
                assert!((g - 1.0).abs() < 0.35, "{style:?}: small signal gain {g}");
            }
        }
        assert_eq!(fold(0.5), 0.5);
        assert!((fold(1.5) - 0.5).abs() < 1e-6);
    }
}
