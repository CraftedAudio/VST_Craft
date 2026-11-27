//! Gain computers, detectors and the per-style behavior models.

use crate::params::{Style, RATIO_INF};
use craft_dsp::dsp::time_coef;

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Curve {
    /// Classic downward compression.
    Down,
    /// Raises the level below the threshold.
    Up,
    /// Remote-cutoff tube curve: the ratio sets the drive, the tube sets the shape.
    VariMu,
    /// Automatic ratio and knee that grow with the level above the threshold.
    Vocal,
    /// Three bands of combined upward and downward compression.
    Ttm,
}

/// How a style detects, computes and smooths gain changes.
#[derive(Debug, Clone, Copy)]
pub struct StyleModel {
    /// Detect on the compressor output instead of its input.
    pub feedback: bool,
    /// RMS window for detection; 0 means peak detection.
    pub rms_ms: f32,
    /// Extra knee width added to the Knee setting.
    pub knee_add: f32,
    pub curve: Curve,
    pub attack_mult: f32,
    pub release_mult: f32,
    /// How strongly sustained gain reduction slows down the release (0..1).
    pub program_dep: f32,
    /// Opto-cell memory: the release slows the longer and harder it compresses.
    pub opto: bool,
    /// Extra smoothing of the gain signal, for low distortion.
    pub smooth_ms: f32,
    /// Linear-in-dB release for a pumping recovery.
    pub pump: bool,
    /// Built-in coloration (tube-like saturation drive, 0..1).
    pub color: f32,
}

pub fn model(style: Style) -> StyleModel {
    let base = StyleModel {
        feedback: false,
        rms_ms: 0.0,
        knee_add: 0.0,
        curve: Curve::Down,
        attack_mult: 1.0,
        release_mult: 1.0,
        program_dep: 0.5,
        opto: false,
        smooth_ms: 0.0,
        pump: false,
        color: 0.0,
    };
    match style {
        Style::Clean => base,
        Style::Versatile => StyleModel {
            rms_ms: 2.0,
            knee_add: 3.0,
            program_dep: 0.6,
            ..base
        },
        Style::Smooth => StyleModel {
            rms_ms: 15.0,
            knee_add: 9.0,
            attack_mult: 1.5,
            release_mult: 1.5,
            program_dep: 0.8,
            smooth_ms: 3.0,
            ..base
        },
        Style::Punch => StyleModel {
            attack_mult: 1.2,
            program_dep: 0.3,
            color: 0.15,
            ..base
        },
        Style::Upward => StyleModel {
            curve: Curve::Up,
            rms_ms: 5.0,
            program_dep: 0.3,
            ..base
        },
        Style::Ttm => StyleModel {
            curve: Curve::Ttm,
            rms_ms: 3.0,
            program_dep: 0.2,
            ..base
        },
        Style::OpEl => StyleModel {
            feedback: true,
            rms_ms: 5.0,
            knee_add: 12.0,
            opto: true,
            color: 0.25,
            ..base
        },
        Style::VariMu => StyleModel {
            feedback: true,
            rms_ms: 3.0,
            curve: Curve::VariMu,
            program_dep: 0.6,
            color: 0.3,
            ..base
        },
        Style::Classic => StyleModel {
            feedback: true,
            knee_add: 3.0,
            program_dep: 1.0,
            color: 0.1,
            ..base
        },
        Style::Opto => StyleModel {
            rms_ms: 10.0,
            knee_add: 18.0,
            attack_mult: 2.0,
            opto: true,
            program_dep: 0.4,
            ..base
        },
        Style::Vocal => StyleModel {
            rms_ms: 3.0,
            curve: Curve::Vocal,
            program_dep: 0.7,
            ..base
        },
        Style::Mastering => StyleModel {
            rms_ms: 1.0,
            knee_add: 6.0,
            smooth_ms: 5.0,
            ..base
        },
        Style::Bus => StyleModel {
            rms_ms: 10.0,
            knee_add: 6.0,
            release_mult: 1.2,
            program_dep: 0.8,
            ..base
        },
        Style::Pumping => StyleModel {
            pump: true,
            program_dep: 0.0,
            ..base
        },
    }
}

/// The user's dynamics settings.
#[derive(Debug, Clone, Copy)]
pub struct Settings {
    pub threshold: f32,
    pub ratio: f32,
    pub knee: f32,
    pub range: f32,
    pub attack_ms: f32,
    pub release_ms: f32,
    pub hold_ms: f32,
    pub auto_release: bool,
}

fn slope(ratio: f32) -> f32 {
    if ratio >= RATIO_INF - 0.01 {
        -1.0
    } else {
        1.0 / ratio.max(1.0) - 1.0
    }
}

/// Downward soft-knee curve. Returns a gain change in dB (<= 0).
pub fn down(level: f32, threshold: f32, ratio: f32, knee: f32, range: f32) -> f32 {
    let over = level - threshold;
    let s = slope(ratio);
    let g = if knee > 0.0 && over.abs() * 2.0 <= knee {
        s * (over + knee / 2.0).powi(2) / (2.0 * knee)
    } else if over > 0.0 {
        s * over
    } else {
        0.0
    };
    g.max(-range)
}

/// Upward soft-knee curve. Returns a gain change in dB (>= 0).
pub fn up(level: f32, threshold: f32, ratio: f32, knee: f32, range: f32) -> f32 {
    let under = threshold - level;
    let s = -slope(ratio);
    let g = if knee > 0.0 && under.abs() * 2.0 <= knee {
        s * (under + knee / 2.0).powi(2) / (2.0 * knee)
    } else if under > 0.0 {
        s * under
    } else {
        0.0
    };
    // Don't lift the noise floor out of silence
    let fade = ((level + 90.0) / 20.0).clamp(0.0, 1.0);
    g.min(range) * fade
}

/// Remote-cutoff tube curve: soft onset, limited maximum gain reduction.
pub fn vari_mu(level: f32, threshold: f32, ratio: f32, range: f32) -> f32 {
    let drive = if ratio >= RATIO_INF - 0.01 {
        30.0
    } else {
        (ratio - 1.0) / 3.0
    };
    let over = level - threshold + 6.0;
    if over <= 0.0 {
        0.0
    } else {
        -range.min(18.0) * (1.0 - (-over * drive / 18.0).exp())
    }
}

/// Upward stage thresholds below the main threshold for TTM's low, mid and high bands.
pub const TTM_UP_OFFSETS: [f32; 3] = [10.0, 14.0, 18.0];
pub const TTM_CROSSOVERS: (f64, f64) = (90.0, 2500.0);

/// Static gain change for a detector level (no time behavior). For TTM, `band` selects the
/// band's upward threshold.
pub fn static_gain(m: &StyleModel, s: &Settings, level: f32, band: usize) -> f32 {
    let knee = s.knee + m.knee_add;
    match m.curve {
        Curve::Down => down(level, s.threshold, s.ratio, knee, s.range),
        Curve::Up => up(level, s.threshold, s.ratio, knee, s.range),
        Curve::VariMu => vari_mu(level, s.threshold, s.ratio, s.range),
        Curve::Vocal => {
            let over = (level - s.threshold).max(0.0);
            let ratio = (1.5 + over / 6.0).clamp(1.5, 8.0);
            down(level, s.threshold, ratio, 18.0, s.range)
        }
        Curve::Ttm => {
            let d = down(level, s.threshold, s.ratio, knee, s.range);
            let u = up(
                level,
                s.threshold - TTM_UP_OFFSETS[band.min(2)],
                2.5,
                knee,
                s.range.min(15.0),
            );
            d + u
        }
    }
}

/// An educated guess at make-up gain for the current settings (not a level measurement).
pub fn auto_gain_db(m: &StyleModel, s: &Settings) -> f32 {
    let attack_factor = 1.0 / (1.0 + s.attack_ms / 40.0);
    let g = match m.curve {
        Curve::Ttm => 0.0,
        Curve::Up => static_gain(m, s, s.threshold - 20.0, 0),
        _ => static_gain(m, s, -6.0, 0),
    };
    (-g * 0.5 * attack_factor).clamp(-24.0, 24.0)
}

/// Per-block smoothing coefficients.
#[derive(Debug, Clone, Copy)]
pub struct Coefs {
    pub attack: f32,
    pub release: f32,
    pub slow_charge: f32,
    pub slow_release: f32,
    pub rms: f32,
    pub smooth: f32,
    pub memory: f32,
    pub auto_avg: f32,
    pub pump_step: f32,
    pub hold_samples: u32,
}

impl Coefs {
    pub fn new(m: &StyleModel, s: &Settings, sample_rate: f32) -> Self {
        let sr = sample_rate as f64;
        let c = |ms: f32| time_coef(ms as f64 / 1000.0, sr) as f32;
        let release_ms = s.release_ms * m.release_mult;
        Self {
            attack: c(s.attack_ms * m.attack_mult),
            release: c(release_ms),
            slow_charge: c(400.0),
            slow_release: c(release_ms * 5.0),
            rms: if m.rms_ms > 0.0 { c(m.rms_ms) } else { 1.0 },
            smooth: if m.smooth_ms > 0.0 { c(m.smooth_ms) } else { 1.0 },
            memory: c(1000.0),
            auto_avg: c(2000.0),
            pump_step: 30.0 / (release_ms / 1000.0 * sample_rate).max(1.0),
            hold_samples: (s.hold_ms / 1000.0 * sample_rate) as u32,
        }
    }
}

/// One detection channel: level detection plus gain smoothing.
#[derive(Debug, Clone, Copy)]
pub struct Detector {
    mean_square: f32,
    pub gain: f32,
    slow: f32,
    smoothed: f32,
    hold: u32,
    memory: f32,
    /// Long-term level for Auto Threshold.
    pub average_db: f32,
    pub level_db: f32,
}

impl Default for Detector {
    fn default() -> Self {
        Self {
            mean_square: 0.0,
            gain: 0.0,
            slow: 0.0,
            smoothed: 0.0,
            hold: 0,
            memory: 0.0,
            average_db: -18.0,
            level_db: -150.0,
        }
    }
}

impl Detector {
    pub fn reset(&mut self) {
        *self = Self::default();
    }

    /// Converts a rectified sample into a detector level in dB.
    #[inline]
    pub fn level(&mut self, x: f32, m: &StyleModel, c: &Coefs) -> f32 {
        let db = if m.rms_ms > 0.0 {
            self.mean_square += (x * x - self.mean_square) * c.rms;
            // +3 dB so a sine reads its peak level, like the peak detector
            10.0 * (self.mean_square + 1e-20).log10() + 3.01
        } else {
            20.0 * (x.abs() + 1e-10).log10()
        };
        if db > -70.0 {
            self.average_db += (db - self.average_db) * c.auto_avg;
        }
        self.level_db = db;
        db
    }

    /// Moves the smoothed gain towards `target` (dB) and returns the gain to apply.
    #[inline]
    pub fn step(&mut self, target: f32, m: &StyleModel, s: &Settings, c: &Coefs) -> f32 {
        let attacking = target.abs() > self.gain.abs() + 1e-6;
        if attacking {
            self.gain += (target - self.gain) * c.attack;
            self.hold = c.hold_samples;
        } else if self.hold > 0 {
            self.hold -= 1;
        } else {
            let mut rel = c.release;
            if s.auto_release {
                rel /= (0.4 + self.gain.abs() / 8.0).clamp(0.4, 2.5);
            }
            if m.opto {
                rel /= 1.0 + 3.0 * self.memory;
            }
            if m.pump {
                let d = target - self.gain;
                self.gain += d.clamp(-c.pump_step, c.pump_step);
            } else {
                self.gain += (target - self.gain) * rel;
            }
        }

        if m.opto {
            self.memory += ((self.gain.abs() / 12.0).min(2.0) - self.memory) * c.memory;
        }

        // The slow stage only charges during sustained gain change and releases slowly
        if self.gain.abs() > self.slow.abs() {
            self.slow += (self.gain - self.slow) * c.slow_charge;
        } else {
            self.slow += (self.gain - self.slow) * c.slow_release;
        }
        let slow = self.slow * m.program_dep;
        let out = if slow.abs() > self.gain.abs() {
            slow
        } else {
            self.gain
        };

        self.smoothed += (out - self.smoothed) * c.smooth;
        self.smoothed
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn settings() -> Settings {
        Settings {
            threshold: -20.0,
            ratio: 4.0,
            knee: 0.0,
            range: 60.0,
            attack_ms: 1.0,
            release_ms: 100.0,
            hold_ms: 0.0,
            auto_release: false,
        }
    }

    #[test]
    fn downward_curve_follows_the_ratio() {
        assert_eq!(down(-30.0, -20.0, 4.0, 0.0, 60.0), 0.0);
        assert!((down(-10.0, -20.0, 4.0, 0.0, 60.0) + 7.5).abs() < 1e-4);
        // Infinite ratio limits to the threshold, range caps the reduction
        assert!((down(0.0, -20.0, RATIO_INF, 0.0, 60.0) + 20.0).abs() < 1e-4);
        assert!((down(0.0, -20.0, RATIO_INF, 0.0, 6.0) + 6.0).abs() < 1e-4);
        // A soft knee starts compressing below the threshold and is continuous
        assert!(down(-23.0, -20.0, 4.0, 12.0, 60.0) < 0.0);
        let a = down(-14.0001, -20.0, 4.0, 12.0, 60.0);
        let b = down(-13.9999, -20.0, 4.0, 12.0, 60.0);
        assert!((a - b).abs() < 1e-3);
    }

    #[test]
    fn upward_curve_lifts_quiet_signals_within_range() {
        assert_eq!(up(-10.0, -20.0, 4.0, 0.0, 12.0), 0.0);
        assert!((up(-30.0, -20.0, 4.0, 0.0, 12.0) - 7.5).abs() < 1e-4);
        assert!((up(-60.0, -20.0, 4.0, 0.0, 12.0) - 12.0).abs() < 1e-4);
        assert_eq!(up(-120.0, -20.0, 4.0, 0.0, 12.0), 0.0, "silence stays silent");
    }

    #[test]
    fn vari_mu_has_a_ceiling() {
        let g = vari_mu(10.0, -30.0, RATIO_INF, 60.0);
        assert!(g < -15.0 && g >= -18.0, "{g}");
        assert_eq!(vari_mu(-40.0, -30.0, 4.0, 60.0), 0.0);
    }

    #[test]
    fn detector_attacks_and_releases_on_time() {
        let m = model(Style::Clean);
        let s = settings();
        let sr = 48_000.0;
        let c = Coefs::new(&m, &s, sr);
        let mut d = Detector::default();
        // After ~5 attack time constants the gain is essentially at the target
        let mut g = 0.0;
        for _ in 0..(sr * 0.005) as usize {
            g = d.step(-10.0, &m, &s, &c);
        }
        assert!((g + 10.0).abs() < 0.2, "attack {g}");
        // One release time constant later, roughly 63% recovered
        for _ in 0..(sr * 0.1) as usize {
            g = d.step(0.0, &m, &s, &c);
        }
        assert!(g > -5.5 && g < -2.0, "release {g}");
    }

    #[test]
    fn program_dependency_slows_recovery_after_sustained_compression() {
        let m = model(Style::Classic);
        let s = settings();
        let sr = 48_000.0;
        let c = Coefs::new(&m, &s, sr);
        let recover = |hold_s: f32| {
            let mut d = Detector::default();
            for _ in 0..(sr * hold_s) as usize {
                d.step(-10.0, &m, &s, &c);
            }
            let mut g = 0.0;
            for _ in 0..(sr * 0.2) as usize {
                g = d.step(0.0, &m, &s, &c);
            }
            g
        };
        let after_transient = recover(0.01);
        let after_sustain = recover(2.0);
        assert!(after_sustain < after_transient - 1.0, "{after_sustain} vs {after_transient}");
    }
}
