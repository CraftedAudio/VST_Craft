//! The Microdynamics module: one control per band that expands or compresses the short-term
//! dynamics (the attacks against what follows them).
//!
//! A fast and a slow envelope follow each band; their difference is how far the signal is
//! jumping above its recent level right now. Positive Impact adds a share of that difference as
//! gain (attacks get sharper, the sound opens up), negative Impact subtracts it (attacks soften,
//! the sound gets denser). The Envelope time sets how long the slow envelope takes to catch up,
//! that is, how long a "microdynamic event" lasts. Auto gain removes the average gain change,
//! so the band's overall level stays where it was.

use crate::channels::{ChannelMode, Router};
use crate::crossover::{band_buffers, Crossover, CrossoverSettings, MAX_BANDS};
use crate::util::{coef, db_to_gain, gain_to_db, MAX_BLOCK};

pub const MAX_GAIN_DB: f32 = 12.0;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ImpactBand {
    pub on: bool,
    /// -100..100
    pub impact: f32,
    pub envelope_ms: f32,
}

impl Default for ImpactBand {
    fn default() -> Self {
        Self { on: true, impact: 0.0, envelope_ms: 80.0 }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ImpactSettings {
    pub mode: ChannelMode,
    pub crossover: CrossoverSettings,
    pub lanes: [[ImpactBand; MAX_BANDS]; 2],
    pub lane_on: [bool; 2],
    pub solo_lane: Option<usize>,
    pub band_solo: Option<usize>,
    /// Scales every band, 0..1.
    pub amount: f32,
    pub auto_gain: bool,
    /// Detect on the mid and apply the same gain to both channels.
    pub stereo_link: bool,
}

impl Default for ImpactSettings {
    fn default() -> Self {
        Self {
            mode: ChannelMode::Stereo,
            crossover: CrossoverSettings::default(),
            lanes: [[ImpactBand::default(); MAX_BANDS]; 2],
            lane_on: [true; 2],
            solo_lane: None,
            band_solo: None,
            amount: 1.0,
            auto_gain: true,
            stereo_link: false,
        }
    }
}

#[derive(Clone, Copy, Default)]
struct Follower {
    fast: f32,
    slow: f32,
    mean_gain: f32,
}

pub struct Impact {
    sr: f32,
    settings: ImpactSettings,
    router: Router,
    xover: [Crossover; 2],
    bands: [[Vec<f32>; 2]; MAX_BANDS],
    state: [[[Follower; 2]; MAX_BANDS]; 2],
    c_fast_attack: f32,
    c_mean: f32,
    /// Average gain change per lane and band over the last block, for the traces.
    pub gains: [[f32; MAX_BANDS]; 2],
}

impl Impact {
    pub fn new(sample_rate: f32) -> Self {
        Self {
            sr: sample_rate,
            settings: ImpactSettings::default(),
            router: Router::new(sample_rate),
            xover: [Crossover::new(sample_rate), Crossover::new(sample_rate)],
            bands: band_buffers(),
            state: [[[Follower::default(); 2]; MAX_BANDS]; 2],
            c_fast_attack: coef(0.4, sample_rate),
            c_mean: coef(1200.0, sample_rate),
            gains: [[0.0; MAX_BANDS]; 2],
        }
    }

    pub fn latency_for(&self, s: &ImpactSettings) -> usize {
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
        self.state = [[[Follower::default(); 2]; MAX_BANDS]; 2];
    }

    pub fn set(&mut self, s: &ImpactSettings) {
        if s.mode != self.settings.mode {
            self.reset();
        }
        for x in &mut self.xover {
            x.set(&s.crossover);
        }
        self.settings = *s;
    }

    pub fn process(&mut self, l: &mut [f32], r: &mut [f32]) {
        let n = l.len().min(MAX_BLOCK);
        let s = self.settings;
        let sr = self.sr;
        self.router.split(s.mode, &l[..n], &r[..n]);
        let chans = s.mode.lane_channels();
        let nb = s.crossover.bands.clamp(1, MAX_BANDS);
        let linked = s.stereo_link || chans == 1;
        for lane in 0..s.mode.lanes() {
            let [a, b] = self.router.lane(lane);
            self.xover[lane].split(&a[..n], &b[..n], &mut self.bands);
            a[..n].fill(0.0);
            b[..n].fill(0.0);
            for band in 0..nb {
                let p = s.lanes[lane][band];
                let active = s.lane_on[lane] && p.on && p.impact.abs() > 0.01;
                let k = 0.6 * p.impact / 100.0 * s.amount;
                let env = p.envelope_ms.clamp(5.0, 1000.0);
                let c_slow_attack = coef(env, sr);
                let c_slow_release = coef(env * 1.5, sr);
                let c_fast_release = coef((env * 0.25).max(2.0), sr);
                let mut gain_sum = 0.0f32;
                for i in 0..n {
                    let x0 = self.bands[band][0][i];
                    let x1 = if chans == 2 { self.bands[band][1][i] } else { x0 };
                    let mut gains = [1.0f32; 2];
                    if active {
                        let dets = if linked { 1 } else { 2 };
                        for c in 0..dets {
                            let level = if linked { ((x0 + x1) * 0.5).abs() } else if c == 0 { x0.abs() } else { x1.abs() };
                            let f = &mut self.state[lane][band][c];
                            let cf = if level > f.fast { self.c_fast_attack } else { c_fast_release };
                            f.fast += (level - f.fast) * cf;
                            let cs = if f.fast > f.slow { c_slow_attack } else { c_slow_release };
                            f.slow += (f.fast - f.slow) * cs;
                            let jump = gain_to_db(f.fast + 1e-6) - gain_to_db(f.slow + 1e-6);
                            // Ignore the noise floor
                            let gate = ((gain_to_db(f.fast) + 70.0) / 20.0).clamp(0.0, 1.0);
                            let mut g = (k * jump * gate).clamp(-MAX_GAIN_DB, MAX_GAIN_DB);
                            f.mean_gain += (g - f.mean_gain) * self.c_mean;
                            if s.auto_gain {
                                g -= f.mean_gain;
                            }
                            gains[c] = db_to_gain(g);
                            if c == 0 {
                                gain_sum += g;
                            }
                        }
                        if linked {
                            gains[1] = gains[0];
                        }
                    }
                    if s.band_solo.is_some_and(|b| b != band) {
                        continue;
                    }
                    a[i] += x0 * gains[0];
                    if chans == 2 {
                        b[i] += x1 * gains[1];
                    }
                }
                self.gains[lane][band] = gain_sum / n.max(1) as f32;
            }
        }
        self.router.merge(&mut l[..n], &mut r[..n], s.solo_lane);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SR: f32 = 48_000.0;

    /// Peak-to-sustain ratio (dB) of a train of decaying hits after processing.
    fn punch(impact: f32) -> f32 {
        let mut im = Impact::new(SR);
        let mut s = ImpactSettings { auto_gain: false, ..Default::default() };
        s.lanes[0][0].impact = impact;
        im.set(&s);
        let total = 48_000 * 2;
        let x: Vec<f32> = (0..total)
            .map(|i| {
                let t = (i % 12_000) as f32 / SR;
                let env = 0.3 + 0.7 * (-t * 30.0).exp();
                0.4 * env * (i as f32 * 0.05).sin()
            })
            .collect();
        let (mut l, mut r) = (x.clone(), x.clone());
        let mut start = 0;
        while start < total {
            let end = (start + MAX_BLOCK).min(total);
            im.process(&mut l[start..end], &mut r[start..end]);
            start = end;
        }
        let hit = &l[84_000..84_000 + 1200];
        let tail = &l[84_000 + 8000..84_000 + 11_000];
        let pk = |v: &[f32]| v.iter().fold(0.0f32, |m, x| m.max(x.abs()));
        20.0 * (pk(hit) / pk(tail)).log10()
    }

    #[test]
    fn positive_expands_negative_compresses() {
        let neutral = punch(0.0);
        let up = punch(80.0);
        let down = punch(-80.0);
        assert!(up > neutral + 2.0, "{up} vs {neutral}");
        assert!(down < neutral - 2.0, "{down} vs {neutral}");
    }
}
