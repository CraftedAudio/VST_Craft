//! The Harmonics module: up to four bands of saturation in seven characters.
//!
//! Each band drives its own waveshaper; the result is level-compensated (so Amount adds
//! harmonics rather than loudness) and blended with the band's dry signal by Mix. The post
//! filter is a high shelf on the processed part only, to tame added brightness. Optional 4x
//! oversampling keeps the generated harmonics from folding back below Nyquist.

use crate::channels::{ChannelMode, Router};
use crate::crossover::{band_buffers, Crossover, CrossoverSettings, MAX_BANDS};
use crate::util::{coef, db_to_gain, BlockDelay, MAX_BLOCK};
use craft_dsp::dsp::{DcBlocker, DelayLine};
use craft_dsp::filter::{design_band, BandDesign, BiquadState, Shape, Sos};
use craft_dsp::oversampling::{latency_for_stages, Oversampler};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Character {
    /// Odd harmonics with transistor grit.
    #[default]
    Analog,
    /// A slowly decaying row of odd harmonics.
    Retro,
    /// Bright, odd-harmonic saturation with tape's high-frequency emphasis.
    Tape,
    /// Tonal excitation that leans into transients.
    Tube,
    /// Only even harmonics, decaying quickly.
    Warm,
    /// One tube stage: subtle asymmetric overdrive.
    Triode,
    /// Two tube stages: more drive, warmer.
    DualTriode,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ExciterBand {
    pub on: bool,
    pub character: Character,
    /// 0..1
    pub amount: f32,
    /// 0..1
    pub mix: f32,
}

impl Default for ExciterBand {
    fn default() -> Self {
        Self { on: true, character: Character::Analog, amount: 0.0, mix: 1.0 }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ExciterSettings {
    pub mode: ChannelMode,
    pub crossover: CrossoverSettings,
    pub lanes: [[ExciterBand; MAX_BANDS]; 2],
    pub lane_on: [bool; 2],
    pub solo_lane: Option<usize>,
    pub band_solo: Option<usize>,
    pub oversampling: bool,
    /// High shelf on the processed signal: corner and gain (<= 0 dB).
    pub post_freq: f32,
    pub post_gain: f32,
}

impl Default for ExciterSettings {
    fn default() -> Self {
        Self {
            mode: ChannelMode::Stereo,
            crossover: CrossoverSettings::default(),
            lanes: [[ExciterBand::default(); MAX_BANDS]; 2],
            lane_on: [true; 2],
            solo_lane: None,
            band_solo: None,
            oversampling: false,
            post_freq: 8000.0,
            post_gain: 0.0,
        }
    }
}

/// Drive (linear) for an amount in each character.
fn drive(c: Character, amount: f32) -> f32 {
    let max_db = match c {
        Character::Warm => 18.0,
        Character::Triode | Character::DualTriode => 24.0,
        _ => 26.0,
    };
    db_to_gain(amount.clamp(0.0, 1.0) * max_db)
}

/// One channel's waveshaper state (DC blocking of asymmetric curves, tube bias memory).
#[derive(Clone, Copy)]
struct Shaper {
    dc: DcBlocker,
    env: f32,
    pre: [BiquadState; 2],
    post: [BiquadState; 2],
}

impl Default for Shaper {
    fn default() -> Self {
        Self { dc: DcBlocker::new(0.9995), env: 0.0, pre: Default::default(), post: Default::default() }
    }
}

/// Tape emphasis around the shaper, shared by every channel at one rate.
struct Emphasis {
    pre: Sos,
    post: Sos,
}

impl Emphasis {
    fn new(rate: f32) -> Self {
        let mut pre = Sos::identity();
        let mut post = Sos::identity();
        design_band(&BandDesign { shape: Shape::HighShelf, freq: 3000.0, gain_db: 8.0, q: 1.0, slope_db: 6.0 }, rate as f64, &mut pre);
        design_band(&BandDesign { shape: Shape::HighShelf, freq: 3000.0, gain_db: -8.0, q: 1.0, slope_db: 6.0 }, rate as f64, &mut post);
        Self { pre, post }
    }
}

#[inline]
fn triode(x: f32) -> f32 {
    // Grid conduction clips the positive side harder than the cutoff side
    if x >= 0.0 {
        (x * 1.2).tanh() / 1.2
    } else {
        let y = -x * 0.7;
        -(y / (1.0 + y)) / 0.7
    }
}

impl Shaper {
    #[inline]
    fn run(&mut self, c: Character, d: f32, x: f32, env_coef: (f32, f32), emph: &Emphasis) -> f32 {
        let v = x * d;
        let y = match c {
            Character::Analog => {
                // Hard-kneed transistor curve
                v / (1.0 + v.abs().powf(2.5)).powf(0.4)
            }
            Character::Retro => std::f32::consts::FRAC_2_PI * (v * std::f32::consts::FRAC_PI_2).atan(),
            Character::Tape => {
                let e = emph.pre.process(&mut self.pre, v as f64) as f32;
                let e2 = e * e;
                let s = (e * (27.0 + e2) / (27.0 + 9.0 * e2)).clamp(-1.0, 1.0);
                emph.post.process(&mut self.post, s as f64) as f32
            }
            Character::Tube => {
                // A bias that follows the envelope: transients swing harder into the curve
                let a = x.abs();
                let c_env = if a > self.env { env_coef.0 } else { env_coef.1 };
                self.env += (a - self.env) * c_env;
                let bias = 0.25 + 0.35 * (self.env * d).min(1.0);
                let t = bias.tanh();
                // Normalized to unit slope at rest
                self.dc.process(((v + bias).tanh() - t) / (1.0 - t * t))
            }
            Character::Warm => {
                // x + k x^2: the second harmonic only
                let k = 0.5 * (d - 1.0) / d;
                return self.dc.process((x + k * x * x).clamp(-1.5, 1.5));
            }
            Character::Triode => self.dc.process(triode(v)),
            Character::DualTriode => {
                let first = triode(v);
                self.dc.process(-triode(-first * 2.2) / 2.2)
            }
        };
        // Every curve has unit slope at rest, so dividing by the drive restores small signals
        y / d
    }
}

/// Matches the processed band's level to the dry band's, so Amount adds harmonics rather than
/// loudness.
#[derive(Clone, Copy, Default)]
struct LevelMatch {
    dry: f32,
    wet: f32,
}

impl LevelMatch {
    #[inline]
    fn gain(&mut self, x: f32, y: f32, c: f32) -> f32 {
        self.dry += (x * x - self.dry) * c;
        self.wet += (y * y - self.wet) * c;
        ((self.dry + 1e-12) / (self.wet + 1e-12)).sqrt().clamp(0.5, 4.0)
    }
}

pub struct Exciter {
    sr: f32,
    settings: ExciterSettings,
    router: Router,
    xover: [Crossover; 2],
    bands: [[Vec<f32>; 2]; MAX_BANDS],
    wet: [Vec<f32>; 2],
    dry: [Vec<f32>; 2],
    shapers: [[[Shaper; 2]; MAX_BANDS]; 2],
    os: [[[Oversampler; 2]; MAX_BANDS]; 2],
    os_on: bool,
    dry_delay: [BlockDelay; 2],
    emph: Emphasis,
    emph_os: Emphasis,
    post: Sos,
    post_key: (u32, u32),
    post_state: [[[BiquadState; 2]; 2]; 2],
    env_coef: (f32, f32),
    env_coef_os: (f32, f32),
    level: [[[LevelMatch; 2]; MAX_BANDS]; 2],
    match_delay: [[[DelayLine; 2]; MAX_BANDS]; 2],
    c_match: f32,
    /// The harmonics added in the last block (processed minus dry, all lanes), for display.
    pub harmonics: [Vec<f32>; 2],
}

const OS_STAGES: usize = 2;

impl Exciter {
    pub fn new(sample_rate: f32) -> Self {
        let lat = latency_for_stages(OS_STAGES);
        Self {
            sr: sample_rate,
            settings: ExciterSettings::default(),
            router: Router::new(sample_rate),
            xover: [Crossover::new(sample_rate), Crossover::new(sample_rate)],
            bands: band_buffers(),
            wet: [vec![0.0; MAX_BLOCK], vec![0.0; MAX_BLOCK]],
            dry: [vec![0.0; MAX_BLOCK], vec![0.0; MAX_BLOCK]],
            shapers: [[[Shaper::default(); 2]; MAX_BANDS]; 2],
            os: std::array::from_fn(|_| std::array::from_fn(|_| {
                let mut a = Oversampler::default();
                let mut b = Oversampler::default();
                a.set_stages(OS_STAGES);
                b.set_stages(OS_STAGES);
                [a, b]
            })),
            os_on: false,
            dry_delay: [BlockDelay::new(lat + 1), BlockDelay::new(lat + 1)],
            emph: Emphasis::new(sample_rate),
            emph_os: Emphasis::new(sample_rate * 4.0),
            post: Sos::identity(),
            post_key: (0, 0),
            post_state: Default::default(),
            env_coef: (coef(2.0, sample_rate), coef(60.0, sample_rate)),
            env_coef_os: (coef(2.0, sample_rate * 4.0), coef(60.0, sample_rate * 4.0)),
            level: [[[LevelMatch::default(); 2]; MAX_BANDS]; 2],
            match_delay: std::array::from_fn(|_| std::array::from_fn(|_| [DelayLine::new(lat + 1), DelayLine::new(lat + 1)])),
            c_match: coef(80.0, sample_rate),
            harmonics: [vec![0.0; MAX_BLOCK], vec![0.0; MAX_BLOCK]],
        }
    }

    pub fn latency_for(&self, s: &ExciterSettings) -> usize {
        self.xover[0].latency_for(s.crossover.kind) + if s.oversampling { latency_for_stages(OS_STAGES) } else { 0 }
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
        self.shapers = [[[Shaper::default(); 2]; MAX_BANDS]; 2];
        self.os.iter_mut().flatten().flatten().for_each(Oversampler::reset);
        self.dry_delay.iter_mut().for_each(BlockDelay::reset);
        self.match_delay.iter_mut().flatten().flatten().for_each(DelayLine::reset);
        self.level = [[[LevelMatch::default(); 2]; MAX_BANDS]; 2];
        self.post_state = Default::default();
    }

    pub fn set(&mut self, s: &ExciterSettings) {
        if s.mode != self.settings.mode || s.oversampling != self.os_on {
            self.reset();
        }
        self.os_on = s.oversampling;
        let lat = if s.oversampling { latency_for_stages(OS_STAGES) } else { 0 };
        self.dry_delay.iter_mut().for_each(|d| d.set_delay(lat));
        self.match_delay.iter_mut().flatten().flatten().for_each(|d| d.set_delay(lat));
        for x in &mut self.xover {
            x.set(&s.crossover);
        }
        let key = (s.post_freq.to_bits(), s.post_gain.to_bits());
        if key != self.post_key {
            self.post = Sos::identity();
            if s.post_gain < -0.01 {
                design_band(&BandDesign { shape: Shape::HighShelf, freq: s.post_freq.clamp(1000.0, self.sr * 0.45) as f64, gain_db: s.post_gain.max(-24.0) as f64, q: 1.0, slope_db: 12.0 }, self.sr as f64, &mut self.post);
            }
            self.post_key = key;
        }
        self.settings = *s;
    }

    pub fn process(&mut self, l: &mut [f32], r: &mut [f32]) {
        let n = l.len().min(MAX_BLOCK);
        let s = self.settings;
        self.router.split(s.mode, &l[..n], &r[..n]);
        let chans = s.mode.lane_channels();
        let nb = s.crossover.bands.clamp(1, MAX_BANDS);
        self.harmonics.iter_mut().for_each(|h| h[..n].fill(0.0));
        for lane in 0..s.mode.lanes() {
            let [a, b] = self.router.lane(lane);
            self.xover[lane].split(&a[..n], &b[..n], &mut self.bands);
            self.wet.iter_mut().for_each(|w| w[..n].fill(0.0));
            self.dry.iter_mut().for_each(|w| w[..n].fill(0.0));
            for band in 0..nb {
                if s.band_solo.is_some_and(|b| b != band) {
                    continue;
                }
                let p = s.lanes[lane][band];
                let active = s.lane_on[lane] && p.on && p.amount > 0.0 && p.mix > 0.0;
                let d = drive(p.character, p.amount);
                for c in 0..chans {
                    if !active {
                        // The dry path carries the band (it is delayed like the oversampling)
                        for i in 0..n {
                            self.dry[c][i] += self.bands[band][c][i];
                        }
                        continue;
                    }
                    let shaper = &mut self.shapers[lane][band][c];
                    let os = &mut self.os[lane][band][c];
                    let level = &mut self.level[lane][band][c];
                    let os_delay = &mut self.match_delay[lane][band][c];
                    for i in 0..n {
                        let x = self.bands[band][c][i];
                        let y = if self.os_on {
                            let hi = os.upsample(x);
                            for v in hi.iter_mut() {
                                *v = shaper.run(p.character, d, *v, self.env_coef_os, &self.emph_os);
                            }
                            os.downsample()
                        } else {
                            shaper.run(p.character, d, x, self.env_coef, &self.emph)
                        };
                        // Compare against the dry band at the same delay
                        let xd = os_delay.process(x);
                        let g = level.gain(xd, y, self.c_match);
                        self.wet[c][i] += y * g * p.mix;
                        self.dry[c][i] += x * (1.0 - p.mix);
                    }
                }
            }
            // Dry part (aligned with the oversampling delay) plus the post-filtered wet part
            let delay = &mut self.dry_delay[lane];
            {
                let (d0, d1) = self.dry.split_at_mut(1);
                delay.process_block(&mut d0[0][..n], &mut d1[0][..n]);
            }
            for c in 0..chans {
                let st = &mut self.post_state[lane][c];
                for i in 0..n {
                    let w = if self.post.is_empty() { self.wet[c][i] } else { self.post.process(st, self.wet[c][i] as f64) as f32 };
                    let y = self.dry[c][i] + w;
                    let out = if c == 0 { &mut a[i] } else { &mut b[i] };
                    self.harmonics[c.min(1)][i] += y - *out;
                    *out = y;
                }
            }
        }
        self.router.merge(&mut l[..n], &mut r[..n], s.solo_lane);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SR: f32 = 48_000.0;

    /// Level of the fundamental and of the harmonics (everything else) for a 1 kHz tone.
    fn analyze(e: &mut Exciter, amp: f32) -> (f32, f32) {
        e.reset();
        let total = 48_000;
        let lat = e.latency();
        let f = 1000.0;
        let input: Vec<f32> = (0..total).map(|i| amp * (2.0 * std::f32::consts::PI * f * i as f32 / SR).sin()).collect();
        let (mut l, mut r) = (input.clone(), input.clone());
        let mut start = 0;
        while start < total {
            let end = (start + MAX_BLOCK).min(total);
            e.process(&mut l[start..end], &mut r[start..end]);
            start = end;
        }
        // Project onto the fundamental (48 whole cycles), the rest is distortion
        let seg = &l[total - 4800..];
        let (mut c, mut s) = (0.0f64, 0.0f64);
        for (i, v) in seg.iter().enumerate() {
            let ph = 2.0 * std::f64::consts::PI * f as f64 * (total - 4800 + i - lat) as f64 / SR as f64;
            c += *v as f64 * ph.cos();
            s += *v as f64 * ph.sin();
        }
        let fund = 2.0 * (c * c + s * s).sqrt() / seg.len() as f64;
        let power: f64 = seg.iter().map(|v| (*v as f64).powi(2)).sum::<f64>() / seg.len() as f64;
        let rest = (power - fund * fund / 2.0).max(0.0).sqrt();
        (fund as f32 / amp, rest as f32 / amp)
    }

    #[test]
    fn neutral_is_transparent_and_amount_adds_harmonics() {
        for os in [false, true] {
            for character in [Character::Analog, Character::Retro, Character::Tape, Character::Tube, Character::Warm, Character::Triode, Character::DualTriode] {
                let mut e = Exciter::new(SR);
                let mut s = ExciterSettings { oversampling: os, ..Default::default() };
                s.lanes[0][0] = ExciterBand { on: true, character, amount: 0.0, mix: 1.0 };
                e.set(&s);
                let (f0, h0) = analyze(&mut e, 0.5);
                assert!((f0 - 1.0).abs() < 0.01 && h0 < 0.01, "{character:?} os {os}: {f0} {h0}");
                s.lanes[0][0].amount = 0.6;
                e.set(&s);
                let (f1, h1) = analyze(&mut e, 0.5);
                assert!(h1 > 0.02, "{character:?} os {os}: harmonics {h1}");
                // Level-compensated: the fundamental stays within a few dB
                assert!(f1 > 0.4 && f1 < 1.6, "{character:?} os {os}: fundamental {f1}");
            }
        }
    }

    #[test]
    fn warm_is_even_only() {
        let mut e = Exciter::new(SR);
        let mut s = ExciterSettings::default();
        s.lanes[0][0] = ExciterBand { on: true, character: Character::Warm, amount: 0.8, mix: 1.0 };
        e.set(&s);
        let total = 9600;
        let f = 1000.0;
        let mut l: Vec<f32> = (0..total).map(|i| 0.5 * (2.0 * std::f32::consts::PI * f * i as f32 / SR).sin()).collect();
        let mut r = l.clone();
        for c in 0..total / MAX_BLOCK {
            let rg = c * MAX_BLOCK..(c + 1) * MAX_BLOCK;
            e.process(&mut l[rg.clone()], &mut r[rg]);
        }
        let mag = |h: f64| {
            let seg = &l[4800..9600];
            let (mut c, mut s) = (0.0f64, 0.0f64);
            for (i, v) in seg.iter().enumerate() {
                let ph = 2.0 * std::f64::consts::PI * f as f64 * h * i as f64 / SR as f64;
                c += *v as f64 * ph.cos();
                s += *v as f64 * ph.sin();
            }
            (c * c + s * s).sqrt()
        };
        assert!(mag(2.0) > 20.0 * mag(3.0), "2nd {} 3rd {}", mag(2.0), mag(3.0));
    }
}
