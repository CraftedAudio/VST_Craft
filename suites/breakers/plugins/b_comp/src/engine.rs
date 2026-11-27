//! The compressor: a feed-forward design with a soft knee, a transient-preserving Punch
//! control, automatic makeup gain, analog character, parallel mix and an output limiter.

use crate::params::Analog;
use craft_dsp::dsp::DcBlocker;
use craft_dsp::filter::Svf;

/// Knee width in dB.
const KNEE: f32 = 6.0;
/// The limiter keeps peaks at or under this level.
pub const LIMIT_CEILING: f32 = 0.989; // -0.1 dBFS

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Settings {
    pub threshold: f32,
    pub ratio: f32,
    pub attack_ms: f32,
    pub release_ms: f32,
    /// 0..30
    pub punch: f32,
    pub analog: Analog,
    pub limiter: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self { threshold: -18.0, ratio: 3.0, attack_ms: 7.0, release_ms: 100.0, punch: 1.0, analog: Analog::Off, limiter: false }
    }
}

/// Static gain reduction in dB (positive) for a level `over` dB above the threshold.
pub fn gain_reduction(over: f32, ratio: f32) -> f32 {
    let slope = 1.0 - 1.0 / ratio.max(1.0);
    if over <= -KNEE / 2.0 {
        0.0
    } else if over >= KNEE / 2.0 {
        over * slope
    } else {
        slope * (over + KNEE / 2.0).powi(2) / (2.0 * KNEE)
    }
}

/// Makeup gain in dB: half the reduction a full-scale signal would get, which keeps typical
/// program material at about the same loudness.
pub fn makeup(threshold: f32, ratio: f32) -> f32 {
    gain_reduction(-threshold, ratio) * 0.5
}

/// Analog character per mode: (drive, asymmetry, tone low pass Hz, noise dBFS). The modes
/// lean toward transformer, tube, transistor and driven-hard flavors.
fn analog_profile(mode: Analog) -> Option<(f32, f32, f32, f32)> {
    match mode {
        Analog::Off => None,
        Analog::One => Some((1.2, 0.06, 20_000.0, -112.0)),
        Analog::Two => Some((1.5, 0.12, 18_000.0, -106.0)),
        Analog::Three => Some((2.0, 0.02, 16_000.0, -100.0)),
        Analog::Four => Some((3.0, 0.08, 13_000.0, -94.0)),
    }
}

#[inline]
fn saturate(x: f32, drive: f32, asym: f32) -> f32 {
    let v = x * drive;
    let v2 = v * v;
    let shaped = (v * (27.0 + v2) / (27.0 + 9.0 * v2)).clamp(-1.0, 1.0);
    (shaped + asym * v2.min(1.0)) / drive
}

fn coef(ms: f32, sr: f32) -> f32 {
    1.0 - (-1.0 / (ms.max(0.01) * 0.001 * sr)).exp()
}

/// Meter values for one frame.
#[derive(Debug, Clone, Copy, Default)]
pub struct Frame {
    pub out: [f32; 2],
    /// Compressor gain (no makeup), linear.
    pub comp_gain: f32,
    /// Limiter gain, linear.
    pub limiter_gain: f32,
}

pub struct Engine {
    sr: f32,
    settings: Settings,
    att: f32,
    rel: f32,
    gr: f32,
    fast: f32,
    slow: f32,
    lim_gain: f32,
    lim_rel: f32,
    tone: [Svf; 2],
    dc: [DcBlocker; 2],
    noise: u32,
}

impl Engine {
    pub fn new(sample_rate: f32) -> Self {
        let mut e = Self {
            sr: sample_rate,
            settings: Settings::default(),
            att: 0.0,
            rel: 0.0,
            gr: 0.0,
            fast: -150.0,
            slow: -150.0,
            lim_gain: 1.0,
            lim_rel: coef(80.0, sample_rate),
            tone: [Svf::default(); 2],
            dc: [DcBlocker::new(0.9995), DcBlocker::new(0.9995)],
            noise: 0x2468_ACE1,
        };
        e.set(&Settings::default());
        e
    }

    pub fn reset(&mut self) {
        self.gr = 0.0;
        self.fast = -150.0;
        self.slow = -150.0;
        self.lim_gain = 1.0;
        self.tone.iter_mut().for_each(Svf::reset);
        self.dc.iter_mut().for_each(DcBlocker::reset);
    }

    pub fn set(&mut self, s: &Settings) {
        self.att = coef(s.attack_ms, self.sr);
        self.rel = coef(s.release_ms, self.sr);
        if let Some((_, _, tone, _)) = analog_profile(s.analog) {
            for t in &mut self.tone {
                t.set(tone, 0.6, self.sr);
            }
        }
        self.settings = *s;
    }

    fn next_noise(&mut self) -> f32 {
        self.noise ^= self.noise << 13;
        self.noise ^= self.noise >> 17;
        self.noise ^= self.noise << 5;
        (self.noise as f32 / u32::MAX as f32) * 2.0 - 1.0
    }

    /// Processes one frame. `mix` is 0..1 and `out_gain` linear; with a mono input both
    /// channels are the same.
    #[inline]
    pub fn process(&mut self, x: [f32; 2], mix: f32, out_gain: f32, channels: usize) -> Frame {
        let s = self.settings;
        let peak = x[0].abs().max(x[channels - 1].abs());
        let level = 20.0 * (peak + 1e-9).log10();

        // Gain computer, smoothed with attack and release
        let target = gain_reduction(level - s.threshold, s.ratio);
        let c = if target > self.gr { self.att } else { self.rel };
        self.gr += (target - self.gr) * c;

        // Punch: while a transient rises faster than the program, let it through
        let fast_c = if level > self.fast { coef(0.1, self.sr) } else { coef(8.0, self.sr) };
        let slow_c = if level > self.slow { coef(25.0, self.sr) } else { coef(60.0, self.sr) };
        self.fast += (level - self.fast) * fast_c;
        self.slow += (level - self.slow) * slow_c;
        let transient = ((self.fast - self.slow) / 9.0).clamp(0.0, 1.0);
        let gr = self.gr * (1.0 - (s.punch / 30.0) * transient);

        let comp_gain = 10f32.powf(-gr / 20.0);
        let wet_gain = 10f32.powf((makeup(s.threshold, s.ratio) - gr) / 20.0);
        let profile = analog_profile(s.analog);
        let noise = profile.map_or(0.0, |(_, _, _, n)| self.next_noise() * 10f32.powf(n / 20.0));
        let mut out = [0.0f32; 2];
        for c in 0..channels {
            let mut wet = x[c] * wet_gain;
            if let Some((drive, asym, _, _)) = profile {
                wet = self.dc[c].process(saturate(self.tone[c].lowpass(wet), drive, asym)) + noise;
            }
            out[c] = (x[c] * (1.0 - mix) + wet * mix) * out_gain;
        }

        // Output limiter: instant attack, smooth release, so no sample passes the ceiling
        if s.limiter {
            let p = out[0].abs().max(out[channels - 1].abs());
            let need = if p > LIMIT_CEILING { LIMIT_CEILING / p } else { 1.0 };
            if need < self.lim_gain {
                self.lim_gain = need;
            } else {
                self.lim_gain += (1.0 - self.lim_gain) * self.lim_rel;
                self.lim_gain = self.lim_gain.min(need);
            }
            for v in out.iter_mut().take(channels) {
                *v *= self.lim_gain;
            }
        } else {
            self.lim_gain = 1.0;
        }
        if channels == 1 {
            out[1] = out[0];
        }
        Frame { out, comp_gain, limiter_gain: self.lim_gain }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SR: f32 = 48_000.0;

    fn settle(e: &mut Engine, amp: f32, n: usize) -> Frame {
        let mut f = Frame::default();
        for i in 0..n {
            let x = amp * (i as f32 * 0.05).sin().signum();
            f = e.process([x, x], 1.0, 1.0, 2);
        }
        f
    }

    #[test]
    fn static_curve_and_makeup() {
        assert_eq!(gain_reduction(-10.0, 4.0), 0.0);
        assert!((gain_reduction(12.0, 4.0) - 9.0).abs() < 1e-5);
        assert!(gain_reduction(0.0, 4.0) > 0.0 && gain_reduction(0.0, 4.0) < 1.0);
        assert!((makeup(-18.0, 3.0) - 6.0).abs() < 1e-4);
    }

    #[test]
    fn compresses_with_the_set_ratio() {
        let mut e = Engine::new(SR);
        e.set(&Settings { threshold: -20.0, ratio: 4.0, punch: 0.0, ..Settings::default() });
        // A square wave at -8 dBFS is 12 dB over: 9 dB of reduction
        let f = settle(&mut e, 10f32.powf(-8.0 / 20.0), 48_000);
        let gr = -20.0 * f.comp_gain.log10();
        assert!((gr - 9.0).abs() < 0.3, "{gr}");
    }

    #[test]
    fn punch_lets_transients_through() {
        let attack_level = |punch: f32| {
            let mut e = Engine::new(SR);
            e.set(&Settings { threshold: -30.0, ratio: 10.0, attack_ms: 0.5, punch, ..Settings::default() });
            settle(&mut e, 0.01, 4800);
            // A sudden loud hit: average gain over its first 5 ms
            let mut sum = 0.0;
            for _ in 0..240 {
                sum += e.process([0.8, 0.8], 1.0, 1.0, 2).comp_gain;
            }
            sum / 240.0
        };
        assert!(attack_level(30.0) > 2.0 * attack_level(0.0));
    }

    #[test]
    fn the_limiter_holds_the_ceiling() {
        let mut e = Engine::new(SR);
        e.set(&Settings { threshold: 0.0, ratio: 1.0, limiter: true, ..Settings::default() });
        let mut peak = 0.0f32;
        for i in 0..48_000 {
            let x = 1.5 * (i as f32 * 0.03).sin();
            let f = e.process([x, x], 1.0, 2.0, 2);
            peak = peak.max(f.out[0].abs());
        }
        assert!(peak <= LIMIT_CEILING + 1e-6, "{peak}");
    }

    #[test]
    fn dry_mix_is_untouched() {
        let mut e = Engine::new(SR);
        e.set(&Settings { threshold: -40.0, ratio: 20.0, analog: Analog::Four, ..Settings::default() });
        let f = e.process([0.5, 0.5], 0.0, 1.0, 2);
        assert_eq!(f.out[0], 0.5);
    }
}
