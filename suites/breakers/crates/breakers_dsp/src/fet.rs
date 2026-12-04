//! A FET compressor/limiter in the style of the classic 1960s units.
//!
//! - **Feedback topology**: the side chain listens to the output of the gain cell, not to the
//!   input. Each ratio button sets the side chain's drive (how hard the loop pulls) and the
//!   rectifier's bias (where it starts to conduct). The loop settles where the output sits on
//!   the ratio's line, so a ratio of R needs a drive of R - 1. Lower ratios start softly, with
//!   a wide knee; 20:1 grabs almost at once. The loop also speeds the attack up by its own
//!   gain, so the higher ratios clamp faster, as feedback units do
//! - The threshold rises with the ratio (4:1 starts at -18 dBFS, 20:1 at -12 dBFS), so the
//!   lower ratios can compress *more*
//! - Attack and release are set on 1 (slowest) to 7 (fastest) scales: attack from about 0.8 ms
//!   down to 20 microseconds, release from about 1.1 s to 50 ms
//! - Two-stage, program-dependent release: a fast stage follows the transients, and a slow
//!   stage charges only on sustained reduction, so drum hits recover quickly while held notes
//!   let go smoothly without pumping
//! - All mode (every ratio button pressed) over-compresses: past the threshold the output
//!   actually falls, with extra distortion from the FET's shifted bias
//! - Two revisions: an earlier one with more harmonic color and noise and slightly slower
//!   timing, and the later low-noise one
//!
//! [`Fet::process`] runs at the oversampled rate ([`OVERSAMPLE`] times the host rate): the
//! fastest attack moves the gain within a single cycle of the audio, which would alias at the
//! host rate.

use crate::{coef, db_to_gain, gain_to_db};

/// How many times the host rate the gain cell runs at.
pub const OVERSAMPLE: usize = 4;

/// The most gain reduction the FET can give, in dB.
const MAX_GR_DB: f32 = 40.0;
/// The slow release stage charges toward the fast one with this time constant (ms).
const SLOW_CHARGE_MS: f32 = 300.0;
/// The slow stage lets go this many times slower than the fast stage.
const SLOW_RELEASE_SCALE: f32 = 3.0;
/// All mode: extra reduction per dB the input is over the threshold (over-compression).
const ALL_OVER_SLOPE: f32 = 0.3;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Ratio {
    R4,
    R8,
    R12,
    R20,
    All,
}

impl Ratio {
    /// (ratio, threshold dBFS, knee width in dB at the side chain). The knee is measured at
    /// the output: the loop stretches it at the input by about the ratio, so the higher ratios
    /// get narrower side-chain knees to stay firm.
    pub fn curve(self) -> (f32, f32, f32) {
        match self {
            Ratio::R4 => (4.0, -18.0, 4.0),
            Ratio::R8 => (8.0, -15.5, 2.0),
            Ratio::R12 => (12.0, -13.8, 1.2),
            Ratio::R20 => (20.0, -12.0, 0.6),
            Ratio::All => (20.0, -14.0, 0.4),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Revision {
    /// The earlier revision: more color and noise, a little slower.
    Early,
    /// The later low-noise revision.
    LowNoise,
}

impl Revision {
    /// (timing scale, even harmonic, odd drive, noise dBFS)
    pub fn character(self) -> (f32, f32, f32, f32) {
        match self {
            Revision::Early => (1.15, 0.035, 1.3, -88.0),
            Revision::LowNoise => (1.0, 0.02, 1.1, -96.0),
        }
    }
}

/// Attack time in ms for the 1 (slow) .. 7 (fast) scale.
pub fn attack_ms(setting: f32) -> f32 {
    let t = ((setting - 1.0) / 6.0).clamp(0.0, 1.0);
    0.8 * (0.02f32 / 0.8).powf(t)
}

/// Release time in ms for the 1 (slow) .. 7 (fast) scale.
pub fn release_ms(setting: f32) -> f32 {
    let t = ((setting - 1.0) / 6.0).clamp(0.0, 1.0);
    1100.0 * (50.0f32 / 1100.0).powf(t)
}

/// The rectifier's soft onset: how far `over` dB is past the bias, with a knee of `knee` dB,
/// and the slope of that (0 below the knee, 1 above it).
#[inline]
fn rectify(over: f32, knee: f32) -> (f32, f32) {
    if over <= -0.5 * knee {
        (0.0, 0.0)
    } else if over >= 0.5 * knee || knee <= 0.0 {
        (over, 1.0)
    } else {
        let u = over + 0.5 * knee;
        (u * u / (2.0 * knee), u / knee)
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FetSettings {
    pub ratio: Ratio,
    /// 1..7
    pub attack: f32,
    /// 1..7
    pub release: f32,
    pub revision: Revision,
}

impl Default for FetSettings {
    fn default() -> Self {
        Self { ratio: Ratio::R4, attack: 3.0, release: 4.0, revision: Revision::LowNoise }
    }
}

pub struct Fet {
    /// The rate `process` runs at (the oversampled rate).
    sr: f32,
    settings: FetSettings,
    att: f32,
    rel: f32,
    rel_slow: f32,
    charge: f32,
    /// The fast and slow release stages and All mode's over-compression, in dB.
    fast: f32,
    slow: f32,
    extra: f32,
}

impl Fet {
    /// `sample_rate` is the rate [`Fet::process`] is called at (the oversampled rate).
    pub fn new(sample_rate: f32) -> Self {
        let mut f = Self { sr: sample_rate, settings: FetSettings::default(), att: 0.0, rel: 0.0, rel_slow: 0.0, charge: 0.0, fast: 0.0, slow: 0.0, extra: 0.0 };
        f.set(&FetSettings::default());
        f
    }

    pub fn reset(&mut self) {
        self.fast = 0.0;
        self.slow = 0.0;
        self.extra = 0.0;
    }

    pub fn set(&mut self, s: &FetSettings) {
        let (scale, ..) = s.revision.character();
        let release = release_ms(s.release) * scale;
        self.att = coef(attack_ms(s.attack) * scale, self.sr);
        self.rel = coef(release, self.sr);
        self.rel_slow = coef(release * SLOW_RELEASE_SCALE, self.sr);
        self.charge = coef(SLOW_CHARGE_MS, self.sr);
        self.settings = *s;
    }

    /// The current gain reduction in dB (positive).
    pub fn gain_reduction(&self) -> f32 {
        (self.fast.max(self.slow) + self.extra).min(MAX_GR_DB)
    }

    /// Steady-state gain reduction (dB, positive) for a steady peak level in dBFS at the input:
    /// where the loop settles. For tests and displays.
    pub fn static_curve(&self, level_db: f32) -> f32 {
        let (ratio, threshold, knee) = self.settings.ratio.curve();
        let drive = ratio - 1.0;
        // Solve gr = drive * rectify(level - gr - threshold) by bisection (it's monotonic)
        let (mut lo, mut hi) = (0.0f32, MAX_GR_DB);
        for _ in 0..40 {
            let mid = 0.5 * (lo + hi);
            if drive * rectify(level_db - mid - threshold, knee).0 > mid {
                lo = mid;
            } else {
                hi = mid;
            }
        }
        let extra = if self.settings.ratio == Ratio::All { ALL_OVER_SLOPE * (level_db - threshold).max(0.0) } else { 0.0 };
        (0.5 * (lo + hi) + extra).min(MAX_GR_DB)
    }

    /// One stereo frame at the oversampled rate: applies the gain cell and returns the output
    /// and the gain reduction in dB (positive). The side chain is linked: both channels get the
    /// same reduction.
    #[inline]
    pub fn process(&mut self, x: [f32; 2]) -> ([f32; 2], f32) {
        let (ratio, threshold, knee) = self.settings.ratio.curve();
        let drive = ratio - 1.0;

        // The loop's own reduction; All mode's over-compression comes after the side-chain tap,
        // or the loop would simply let go by as much
        let g = db_to_gain(-self.fast.max(self.slow));
        let y = [x[0] * g, x[1] * g];

        // The side chain hears the output: full-wave rectified, past the bias
        let (excess, slope) = rectify(gain_to_db(y[0].abs().max(y[1].abs())) - threshold, knee);
        let target = drive * excess;
        // The loop: raising the reduction lowers the output the side chain hears. Including
        // that in the step (semi-implicit) keeps the fastest attacks stable at high ratios,
        // and speeds them up by the loop gain as on the hardware
        let k = if target > self.fast { self.att } else { self.rel };
        self.fast += k * (target - self.fast) / (1.0 + k * drive * slope);
        self.fast = self.fast.clamp(0.0, MAX_GR_DB);

        // The slow stage charges only on sustained reduction and lets go more slowly
        let k = if self.fast > self.slow { self.charge } else { self.rel_slow };
        self.slow += k * (self.fast - self.slow);

        // All mode: the shifted bias over-compresses with the input level
        if self.settings.ratio == Ratio::All {
            let over = (gain_to_db(x[0].abs().max(x[1].abs())) - threshold).max(0.0);
            let t = ALL_OVER_SLOPE * over;
            let k = if t > self.extra { self.att } else { self.rel };
            self.extra += k * (t - self.extra);
        } else {
            self.extra += self.rel * (0.0 - self.extra);
        }

        let gr = self.gain_reduction();
        let e = db_to_gain(-self.extra);
        ([y[0] * e, y[1] * e], gr)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SR: f32 = 48_000.0 * OVERSAMPLE as f32;

    /// Steady output peak level (dBFS) for a 1 kHz sine at `level_db` peak, after settling.
    fn steady_out_db(ratio: Ratio, level_db: f32) -> f32 {
        let mut f = Fet::new(SR);
        f.set(&FetSettings { ratio, attack: 4.0, release: 4.0, ..FetSettings::default() });
        let a = db_to_gain(level_db);
        let n = (1.5 * SR) as usize;
        let mut peak = 0.0f32;
        for i in 0..n {
            let x = a * (std::f32::consts::TAU * 1000.0 * i as f32 / SR).sin();
            let (y, _) = f.process([x, x]);
            if i > n - (0.1 * SR) as usize {
                peak = peak.max(y[0].abs());
            }
        }
        gain_to_db(peak)
    }

    #[test]
    fn scales() {
        assert!((attack_ms(1.0) - 0.8).abs() < 1e-4);
        assert!((attack_ms(7.0) - 0.02).abs() < 1e-5);
        assert!((release_ms(1.0) - 1100.0).abs() < 1e-2);
        assert!((release_ms(7.0) - 50.0).abs() < 1e-3);
    }

    #[test]
    fn the_loop_reaches_each_ratio_well_above_threshold() {
        for (ratio, r) in [(Ratio::R4, 4.0), (Ratio::R8, 8.0), (Ratio::R12, 12.0), (Ratio::R20, 20.0)] {
            let a = steady_out_db(ratio, 4.0);
            let b = steady_out_db(ratio, 16.0);
            let measured = 12.0 / (b - a);
            assert!((measured / r - 1.0).abs() < 0.2, "{ratio:?}: measured {measured:.1}:1");
        }
    }

    #[test]
    fn static_curve_matches_the_loop() {
        for ratio in [Ratio::R4, Ratio::R8, Ratio::R12, Ratio::R20] {
            let mut f = Fet::new(SR);
            f.set(&FetSettings { ratio, ..FetSettings::default() });
            for level in [-20.0, -12.0, -4.0, 6.0] {
                let predicted = level - f.static_curve(level);
                let measured = steady_out_db(ratio, level);
                assert!((predicted - measured).abs() < 1.0, "{ratio:?} at {level}: {predicted:.1} vs {measured:.1}");
            }
        }
    }

    #[test]
    fn thresholds_rise_with_the_ratio() {
        let mut f = Fet::new(SR);
        let gr_at = |f: &mut Fet, ratio| {
            f.set(&FetSettings { ratio, ..FetSettings::default() });
            f.static_curve(-10.0)
        };
        // At -10 dBFS, 4:1 (threshold -18) reduces more than 20:1 (threshold -12)
        assert!(gr_at(&mut f, Ratio::R4) > gr_at(&mut f, Ratio::R20));
        // All mode over-compresses: output falls as input rises
        f.set(&FetSettings { ratio: Ratio::All, ..FetSettings::default() });
        let out = |f: &Fet, l: f32| l - f.static_curve(l);
        assert!(out(&f, -2.0) < out(&f, -8.0));
        assert!(steady_out_db(Ratio::All, -2.0) < steady_out_db(Ratio::All, -8.0));
    }

    #[test]
    fn fastest_attack_is_stable_at_every_ratio() {
        for ratio in [Ratio::R4, Ratio::R8, Ratio::R12, Ratio::R20, Ratio::All] {
            let mut f = Fet::new(SR);
            f.set(&FetSettings { ratio, attack: 7.0, release: 7.0, ..FetSettings::default() });
            for i in 0..(0.5 * SR) as usize {
                let x = 4.0 * (std::f32::consts::TAU * 100.0 * i as f32 / SR).sin();
                let (y, gr) = f.process([x, x]);
                assert!(y[0].is_finite() && (0.0..=MAX_GR_DB).contains(&gr));
            }
        }
    }

    #[test]
    fn fast_attack_and_two_stage_release() {
        // Within 1 ms most of the reduction is there
        let mut f = Fet::new(SR);
        f.set(&FetSettings { attack: 7.0, release: 7.0, ..FetSettings::default() });
        let mut gr = 0.0;
        for i in 0..(0.001 * SR) as usize {
            let x = (std::f32::consts::TAU * 1000.0 * i as f32 / SR).sin();
            gr = f.process([x, x]).1;
        }
        assert!(gr > 0.8 * f.static_curve(0.0), "{gr} vs {}", f.static_curve(0.0));

        // A sustained note lets go more slowly than a short hit at the same depth
        let recover = |hold_s: f32| {
            let mut f = Fet::new(SR);
            f.set(&FetSettings { attack: 7.0, release: 5.0, ..FetSettings::default() });
            let mut g0 = 0.0;
            for i in 0..(hold_s * SR) as usize {
                let x = (std::f32::consts::TAU * 1000.0 * i as f32 / SR).sin();
                g0 = f.process([x, x]).1;
            }
            let mut g = 0.0;
            for _ in 0..(0.15 * SR) as usize {
                g = f.process([0.0, 0.0]).1;
            }
            g / g0
        };
        assert!(recover(2.0) > 1.5 * recover(0.02), "sustained {} vs hit {}", recover(2.0), recover(0.02));
    }
}

#[cfg(test)]
mod ratio_probe {
    use super::*;

    /// Hits whose peaks vary over 12 dB: the spread of the output peaks over the spread of the
    /// input peaks is the ratio a listener hears.
    #[test]
    #[ignore]
    fn print_effective_ratio() {
        let sr = 48_000.0 * OVERSAMPLE as f32;
        let hit_len = (0.25 * sr) as usize;
        for drive_db in [0.0f32, 6.0, 12.0, 18.0] {
            let mut line = format!("drive +{drive_db:2}:");
            for ratio in [Ratio::R4, Ratio::R8, Ratio::R12, Ratio::R20, Ratio::All] {
                let mut f = Fet::new(sr);
                f.set(&FetSettings { ratio, attack: 3.0, release: 5.0, ..FetSettings::default() });
                let (mut ins, mut outs, mut grs) = (vec![], vec![], vec![]);
                for h in 0..48 {
                    let level_db = drive_db - 12.0 * ((h * 7) % 13) as f32 / 12.0;
                    let a = 10f32.powf(level_db / 20.0) * 0.5;
                    let (mut pi, mut po) = (0.0f32, 0.0f32);
                    for i in 0..hit_len {
                        let t = i as f32 / sr;
                        let x = a * (-t * 12.0).exp() * (std::f32::consts::TAU * 110.0 * t).sin();
                        let (y, _) = f.process([x, x]);
                        pi = pi.max(x.abs());
                        if t > 0.005 {
                            po = po.max(y[0].abs());
                        }
                    }
                    if h >= 8 {
                        ins.push(20.0 * pi.log10());
                        outs.push(20.0 * po.log10());
                        grs.push(20.0 * (pi / po).log10());
                    }
                }
                let spread = |v: &[f32]| v.iter().cloned().fold(f32::MIN, f32::max) - v.iter().cloned().fold(f32::MAX, f32::min);
                line += &format!("  {ratio:?} {:4.1}:1 (GR {:4.1})", spread(&ins) / spread(&outs).max(0.01), grs.iter().sum::<f32>() / grs.len() as f32);
            }
            println!("{line}");
        }
    }

    /// The static curve of each ratio: output level for input levels.
    #[test]
    #[ignore]
    fn print_static_curves() {
        let mut f = Fet::new(48_000.0 * OVERSAMPLE as f32);
        for level in (-30..=12).step_by(3) {
            let mut line = format!("in {level:4}:");
            for ratio in [Ratio::R4, Ratio::R8, Ratio::R12, Ratio::R20, Ratio::All] {
                f.set(&FetSettings { ratio, ..FetSettings::default() });
                line += &format!("  {ratio:?} out {:6.1}", level as f32 - f.static_curve(level as f32));
            }
            println!("{line}");
        }
    }
}
