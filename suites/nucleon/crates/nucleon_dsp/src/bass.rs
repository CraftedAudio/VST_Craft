//! The Bass Shaper module: balance, punch, sustain and peak control for the low end.
//!
//! The signal is split at the cutoff with a Linkwitz-Riley crossover (the bands sum to a flat
//! magnitude). The low band then runs through:
//!
//! 1. **Balance**: a gain for everything below the cutoff.
//! 2. **Punch**: extra gain on the low band's attacks (kick drums), leaving the envelope's
//!    body alone.
//! 3. **Sustain Power**: upward compression of low-level bass between the threshold lines;
//!    Character blends clean gain with a saturating curve whose harmonics carry the bass on
//!    small speakers.
//! 4. **Peak Control**: a look-ahead limiter at the threshold (clean), blended with a clipper
//!    (dirty) by Character.
//!
//! The meters report the bass-to-rest balance, the low band's crest factor and the gain the
//! sustain and peak stages apply.

use crate::crossover::{band_buffers, Crossover, CrossoverSettings, CrossoverType, MAX_BANDS};
use crate::util::{coef, db_to_gain, gain_to_db, MAX_BLOCK};
use craft_dsp::dsp::{BoxAverage, DelayLine, SlidingMin};

const LOOKAHEAD_MS: f32 = 2.0;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BassSettings {
    pub cutoff: f32,
    pub balance_on: bool,
    pub balance: f32,
    pub punch_on: bool,
    /// dB of attack emphasis, -6..12.
    pub punch: f32,
    pub sustain_on: bool,
    pub sustain_threshold: f32,
    /// 0 = dirty .. 1 = clean.
    pub sustain_character: f32,
    /// 0..1
    pub sustain_amount: f32,
    pub peak_on: bool,
    pub peak_threshold: f32,
    /// 0 = dirty .. 1 = clean.
    pub peak_character: f32,
    pub delta: bool,
    pub bass_solo: bool,
}

impl Default for BassSettings {
    fn default() -> Self {
        Self {
            cutoff: 120.0,
            balance_on: true,
            balance: 0.0,
            punch_on: true,
            punch: 0.0,
            sustain_on: false,
            sustain_threshold: -24.0,
            sustain_character: 1.0,
            sustain_amount: 0.0,
            peak_on: false,
            peak_threshold: -6.0,
            peak_character: 1.0,
            delta: false,
            bass_solo: false,
        }
    }
}

#[derive(Debug, Clone, Copy, Default)]
pub struct BassMeter {
    /// Low band level minus the rest, dB (long-term).
    pub balance_db: f32,
    /// Peak-to-RMS of the low band, dB.
    pub crest_db: f32,
    pub sustain_gain_db: f32,
    pub peak_reduction_db: f32,
}

pub struct BassShaper {
    settings: BassSettings,
    xover: Crossover,
    bands: [[Vec<f32>; 2]; MAX_BANDS],
    /// The low band (processed), mono, for the oscilloscope.
    pub scope: Vec<f32>,
    // Punch
    fast: f32,
    slow: f32,
    // Sustain
    sus_ms: f32,
    sus_gain: f32,
    // Peak control
    hold: SlidingMin,
    avg: BoxAverage,
    env: f32,
    low_delay: [DelayLine; 2],
    high_delay: [DelayLine; 2],
    dry_delay: [DelayLine; 2],
    lookahead: usize,
    // Meters
    low_power: f32,
    high_power: f32,
    crest_peak: f32,
    crest_power: f32,
    pub meter: BassMeter,
    c: Coefs,
}

struct Coefs {
    fast_a: f32,
    fast_r: f32,
    slow: f32,
    sus_a: f32,
    sus_r: f32,
    gain: f32,
    peak_r: f32,
    meter: f32,
    crest: f32,
}

impl BassShaper {
    pub fn new(sample_rate: f32) -> Self {
        let lookahead = ((LOOKAHEAD_MS * 0.001 * sample_rate).round() as usize).max(1);
        let mut s = Self {
            settings: BassSettings::default(),
            xover: Crossover::new(sample_rate),
            bands: band_buffers(),
            scope: vec![0.0; MAX_BLOCK],
            fast: 0.0,
            slow: 0.0,
            sus_ms: 0.0,
            sus_gain: 0.0,
            hold: SlidingMin::new(lookahead + 2),
            avg: BoxAverage::new(lookahead + 2, 1.0),
            env: 0.0,
            low_delay: [DelayLine::new(lookahead + 1), DelayLine::new(lookahead + 1)],
            high_delay: [DelayLine::new(lookahead + 1), DelayLine::new(lookahead + 1)],
            dry_delay: [DelayLine::new(lookahead + 1), DelayLine::new(lookahead + 1)],
            lookahead,
            low_power: 0.0,
            high_power: 0.0,
            crest_peak: 0.0,
            crest_power: 0.0,
            meter: BassMeter::default(),
            c: Coefs {
                fast_a: coef(0.5, sample_rate),
                fast_r: coef(25.0, sample_rate),
                slow: coef(120.0, sample_rate),
                sus_a: coef(30.0, sample_rate),
                sus_r: coef(200.0, sample_rate),
                gain: coef(15.0, sample_rate),
                peak_r: coef(60.0, sample_rate),
                meter: coef(2000.0, sample_rate),
                crest: coef(400.0, sample_rate),
            },
        };
        s.hold.set_window(lookahead + 1);
        s.avg.set_len(lookahead);
        for d in s.low_delay.iter_mut().chain(s.high_delay.iter_mut()).chain(s.dry_delay.iter_mut()) {
            d.set_delay(lookahead);
        }
        s.set(&BassSettings::default());
        s
    }

    pub fn latency(&self) -> usize {
        self.lookahead
    }

    pub fn reset(&mut self) {
        self.xover.reset();
        self.fast = 0.0;
        self.slow = 0.0;
        self.sus_ms = 0.0;
        self.sus_gain = 0.0;
        self.hold.reset();
        self.avg.reset(1.0);
        self.env = 0.0;
        for d in self.low_delay.iter_mut().chain(self.high_delay.iter_mut()).chain(self.dry_delay.iter_mut()) {
            d.reset();
        }
    }

    pub fn set(&mut self, s: &BassSettings) {
        self.xover.set(&CrossoverSettings { kind: CrossoverType::Analog, bands: 2, freqs: [s.cutoff.clamp(30.0, 400.0), 20_000.0, 20_000.0], q: 1.0 });
        self.settings = *s;
    }

    pub fn process(&mut self, l: &mut [f32], r: &mut [f32]) {
        let n = l.len().min(MAX_BLOCK);
        let s = self.settings;
        let c = &self.c;
        self.xover.split(&l[..n], &r[..n], &mut self.bands);
        let balance = if s.balance_on { db_to_gain(s.balance) } else { 1.0 };
        let punch = if s.punch_on { s.punch } else { 0.0 };
        let sus_thr = db_to_gain(s.sustain_threshold);
        let peak_thr = db_to_gain(s.peak_threshold);
        let mut sus_max = 0.0f32;
        let mut peak_max = 0.0f32;
        for i in 0..n {
            let mut low = [self.bands[0][0][i] * balance, self.bands[0][1][i] * balance];
            let high = [self.bands[1][0][i], self.bands[1][1][i]];
            let mono = (low[0] + low[1]) * 0.5;
            let a = mono.abs();

            // Punch: attacks above the low band's own recent level
            let k = if a > self.fast { c.fast_a } else { c.fast_r };
            self.fast += (a - self.fast) * k;
            self.slow += (self.fast - self.slow) * c.slow;
            if punch.abs() > 0.01 {
                let jump = (gain_to_db(self.fast + 1e-6) - gain_to_db(self.slow + 1e-6)).clamp(0.0, 12.0);
                let g = db_to_gain(punch * (jump / 6.0).min(1.0));
                low = [low[0] * g, low[1] * g];
            }

            // Sustain Power: lift the low band toward the threshold when it sits below it
            if s.sustain_on && s.sustain_amount > 0.0 {
                let p = mono * mono;
                let k = if p > self.sus_ms { c.sus_a } else { c.sus_r };
                self.sus_ms += (p - self.sus_ms) * k;
                let level = 10.0 * (self.sus_ms + 1e-12).log10() + 3.0;
                let under = (s.sustain_threshold - level).max(0.0);
                // Up to 12 dB, never out of silence
                let fade = ((level + 70.0) / 20.0).clamp(0.0, 1.0);
                let target = (under * 0.75).min(12.0) * s.sustain_amount * fade;
                self.sus_gain += (target - self.sus_gain) * c.gain;
                sus_max = sus_max.max(self.sus_gain);
                let g = db_to_gain(self.sus_gain);
                let clean = s.sustain_character.clamp(0.0, 1.0);
                for v in low.iter_mut() {
                    let lifted = *v * g;
                    // Dirty: the lift goes into a curve that rounds off at the threshold
                    let dirty = sus_thr * 1.4 * (lifted / (sus_thr * 1.4)).tanh();
                    *v = lifted * clean + dirty * (1.0 - clean);
                }
            }

            // Peak Control: clean look-ahead limiting blended with clipping
            let (out_low, reduction) = if s.peak_on {
                let pk = low[0].abs().max(low[1].abs());
                let need = if pk > peak_thr { gain_to_db(pk / peak_thr) } else { 0.0 };
                if need >= self.env {
                    self.env = need;
                } else {
                    self.env += (need - self.env) * c.peak_r;
                }
                let g = self.avg.push(self.hold.push(db_to_gain(-self.env)));
                let delayed = [self.low_delay[0].process(low[0]), self.low_delay[1].process(low[1])];
                let clean = s.peak_character.clamp(0.0, 1.0);
                let mut o = [0.0f32; 2];
                for ch in 0..2 {
                    let limited = delayed[ch] * g;
                    let clipped = soft_clip_at(delayed[ch], peak_thr);
                    o[ch] = limited * clean + clipped * (1.0 - clean);
                }
                (o, -gain_to_db(g))
            } else {
                ([self.low_delay[0].process(low[0]), self.low_delay[1].process(low[1])], 0.0)
            };
            peak_max = peak_max.max(reduction);
            let high_d = [self.high_delay[0].process(high[0]), self.high_delay[1].process(high[1])];
            let dry = [self.dry_delay[0].process(l[i]), self.dry_delay[1].process(r[i])];

            // Meters
            let lm = (out_low[0] + out_low[1]) * 0.5;
            let hm = (high_d[0] + high_d[1]) * 0.5;
            self.low_power += (lm * lm - self.low_power) * c.meter;
            self.high_power += (hm * hm - self.high_power) * c.meter;
            self.crest_peak = lm.abs().max(self.crest_peak - self.crest_peak * c.crest);
            self.crest_power += (lm * lm - self.crest_power) * c.crest;
            self.scope[i] = lm;

            if s.bass_solo {
                l[i] = out_low[0];
                r[i] = out_low[1];
            } else {
                let mut y = [out_low[0] + high_d[0], out_low[1] + high_d[1]];
                if s.delta {
                    y = [y[0] - dry[0], y[1] - dry[1]];
                }
                l[i] = y[0];
                r[i] = y[1];
            }
        }
        self.meter = BassMeter {
            balance_db: 10.0 * ((self.low_power + 1e-12) / (self.high_power + 1e-12)).log10(),
            crest_db: gain_to_db(self.crest_peak) - 10.0 * (self.crest_power + 1e-12).log10(),
            sustain_gain_db: sus_max,
            peak_reduction_db: peak_max,
        };
    }
}

/// Clips smoothly at `limit` (linear): transparent well below it.
#[inline]
fn soft_clip_at(x: f32, limit: f32) -> f32 {
    let t = limit.max(1e-6);
    let v = x / t;
    let a = v.abs();
    let y = if a < 0.6 { v } else { v.signum() * (0.6 + 0.4 * ((a - 0.6) / 0.4).tanh()) };
    y * t
}

#[cfg(test)]
mod tests {
    use super::*;

    const SR: f32 = 48_000.0;

    fn tone(b: &mut BassShaper, freq: f32, amp: f32) -> f32 {
        b.reset();
        let total = 48_000;
        let lat = b.latency();
        let input: Vec<f32> = (0..total).map(|i| amp * (2.0 * std::f32::consts::PI * freq * i as f32 / SR).sin()).collect();
        let (mut l, mut r) = (input.clone(), input.clone());
        for k in 0..total / MAX_BLOCK {
            let rg = k * MAX_BLOCK..(k + 1) * MAX_BLOCK;
            b.process(&mut l[rg.clone()], &mut r[rg]);
        }
        let end = (total / MAX_BLOCK) * MAX_BLOCK;
        let po = l[end - 9600..end].iter().fold(0.0f32, |m, v| m.max(v.abs()));
        let pi = input[end - 9600 - lat..end - lat].iter().fold(0.0f32, |m, v| m.max(v.abs()));
        20.0 * (po / pi).log10()
    }

    #[test]
    fn balance_only_moves_the_lows() {
        let mut b = BassShaper::new(SR);
        b.set(&BassSettings { balance: 6.0, ..Default::default() });
        assert!((tone(&mut b, 40.0, 0.3) - 6.0).abs() < 0.5);
        assert!(tone(&mut b, 2000.0, 0.3).abs() < 0.2);
    }

    #[test]
    fn peak_control_caps_the_bass() {
        let mut b = BassShaper::new(SR);
        b.set(&BassSettings { peak_on: true, peak_threshold: -12.0, ..Default::default() });
        // A 0.8 bass tone is limited to about -12 dBFS
        let g = tone(&mut b, 50.0, 0.8);
        assert!((gain_to_db(0.8) + g + 12.0).abs() < 1.0, "{g}");
    }

    #[test]
    fn sustain_lifts_quiet_bass() {
        let mut b = BassShaper::new(SR);
        b.set(&BassSettings { sustain_on: true, sustain_amount: 1.0, sustain_threshold: -12.0, ..Default::default() });
        assert!(tone(&mut b, 50.0, 0.05) > 4.0);
    }
}
