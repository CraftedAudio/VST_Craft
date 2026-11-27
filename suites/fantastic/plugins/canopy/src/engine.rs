//! The limiter signal path, independent of the plugin API so it can be tested directly.
//!
//! Two stages, as described in the manual: a lookahead "transient" stage that guarantees the
//! ceiling, and a slower "release" stage (Attack/Release) that follows the average dynamics.
//! The transient stage holds the minimum required gain over the lookahead window and then
//! averages it over the same window; with the audio delayed by the lookahead, the applied gain
//! is never above what each peak needs.

use crate::params::{Style, MAX_LOOKAHEAD_MS};
use craft_dsp::dither::{Ditherer, NoiseShaping};
use craft_dsp::dsp::{time_coef, BoxAverage, DcBlocker, DelayLine, EnvelopeFollower, SlidingMin};
use craft_dsp::oversampling::{latency_for_stages, Oversampler, MAX_FACTOR, MAX_STAGES};
use craft_dsp::truepeak::{self, TruePeakDetector};

/// How long the true peak stage looks ahead, in ms.
const TRUE_PEAK_LOOKAHEAD_MS: f32 = 1.5;

/// The character of each style.
#[derive(Debug, Clone, Copy)]
pub struct StyleModel {
    /// Recovery time of the transient stage.
    pub fast_release_ms: f32,
    /// How much of the release stage's reduction is applied (0..1).
    pub release_depth: f32,
    pub attack_mult: f32,
    pub release_mult: f32,
    /// Soft clipping below the ceiling before limiting (0..1).
    pub clip: f32,
    /// Transient enhancement before limiting (0..1).
    pub enhance: f32,
    /// Minimum lookahead this style uses, in ms.
    pub min_lookahead_ms: f32,
}

pub fn model(style: Style) -> StyleModel {
    let base = StyleModel {
        fast_release_ms: 20.0,
        release_depth: 0.9,
        attack_mult: 1.0,
        release_mult: 1.0,
        clip: 0.0,
        enhance: 0.0,
        min_lookahead_ms: 0.0,
    };
    match style {
        Style::Transparent => StyleModel { fast_release_ms: 30.0, ..base },
        Style::Punchy => StyleModel {
            fast_release_ms: 10.0,
            release_depth: 1.0,
            attack_mult: 0.5,
            release_mult: 0.6,
            ..base
        },
        Style::Dynamic => StyleModel {
            release_depth: 0.8,
            enhance: 0.35,
            ..base
        },
        Style::Allround => StyleModel {
            fast_release_ms: 15.0,
            clip: 0.1,
            ..base
        },
        Style::Aggressive => StyleModel {
            fast_release_ms: 5.0,
            release_depth: 0.6,
            clip: 0.6,
            ..base
        },
        Style::Modern => StyleModel {
            fast_release_ms: 25.0,
            release_depth: 0.95,
            release_mult: 1.2,
            ..base
        },
        Style::Bus => StyleModel {
            fast_release_ms: 40.0,
            release_depth: 1.0,
            attack_mult: 0.3,
            release_mult: 0.4,
            clip: 0.2,
            ..base
        },
        Style::Safe => StyleModel {
            fast_release_ms: 50.0,
            release_depth: 1.0,
            release_mult: 1.5,
            min_lookahead_ms: 1.0,
            ..base
        },
    }
}

/// Settings that change at most once per processing block.
#[derive(Debug, Clone, Copy)]
pub struct BlockSettings {
    pub model: StyleModel,
    /// Linear ceiling (Output Level).
    pub ceiling: f32,
    pub lookahead_ms: f32,
    pub attack_ms: f32,
    pub release_ms: f32,
    /// Channel link for the transient and release stages, 0..1.
    pub link_transient: f32,
    pub link_release: f32,
    pub true_peak: bool,
    pub dc_filter: bool,
    pub sidechain: bool,
    pub unity_gain: bool,
    pub audition: bool,
    pub dither: Option<(u32, NoiseShaping)>,
}

/// What the meters need from one frame.
#[derive(Debug, Clone, Copy, Default)]
pub struct FrameMeters {
    /// Input after the gain stage.
    pub input: [f32; 2],
    /// Limited output before unity gain, audition and dither (what the meters show).
    pub output: [f32; 2],
    /// Gain change in dB (<= 0).
    pub gain_db: f32,
}

#[inline]
fn soft_clip(x: f32, ceiling: f32, amount: f32) -> f32 {
    if amount <= 0.0 {
        return x;
    }
    let knee = ceiling * (1.0 - amount * 0.5);
    let a = x.abs();
    if a <= knee {
        x
    } else {
        let room = ceiling - knee;
        (knee + room * ((a - knee) / room).tanh()).copysign(x)
    }
}

/// One limiter stage running at a given rate.
struct Stage {
    det_delay: [DelayLine; 2],
    audio_delay: [DelayLine; 2],
    min: [SlidingMin; 2],
    avg: [BoxAverage; 2],
    fast: [f32; 2],
    slow_db: [f32; 2],
    max_lookahead: usize,
    lookahead: usize,
}

impl Stage {
    fn new(max_lookahead: usize) -> Self {
        let cap = max_lookahead + 2;
        Self {
            // This line carries required gains, so its history must start at unity
            det_delay: std::array::from_fn(|_| {
                let mut d = DelayLine::new(cap);
                d.fill(1.0);
                d.set_delay(max_lookahead);
                d
            }),
            audio_delay: std::array::from_fn(|_| {
                let mut d = DelayLine::new(cap);
                d.set_delay(max_lookahead);
                d
            }),
            min: std::array::from_fn(|_| SlidingMin::new(cap)),
            avg: std::array::from_fn(|_| BoxAverage::new(cap, 1.0)),
            fast: [1.0; 2],
            slow_db: [0.0; 2],
            max_lookahead,
            lookahead: 0,
        }
    }

    fn reset(&mut self) {
        self.det_delay.iter_mut().for_each(|d| d.fill(1.0));
        self.audio_delay.iter_mut().for_each(DelayLine::reset);
        self.min.iter_mut().for_each(SlidingMin::reset);
        self.avg.iter_mut().for_each(|a| a.reset(1.0));
        self.fast = [1.0; 2];
        self.slow_db = [0.0; 2];
    }

    fn set_lookahead(&mut self, samples: usize) {
        let l = samples.min(self.max_lookahead);
        if l != self.lookahead {
            self.lookahead = l;
            for c in 0..2 {
                self.det_delay[c].set_delay(self.max_lookahead - l);
                self.min[c].set_window(l + 1);
                self.avg[c].set_len(l + 1);
            }
        }
    }

    /// Computes the transient-stage gain for both channels from the required gains.
    #[inline]
    fn transient(&mut self, required: [f32; 2], link: f32, release_coef: f32) -> [f32; 2] {
        let both = required[0].min(required[1]);
        let mut out = [1.0f32; 2];
        for c in 0..2 {
            let req = required[c] + (both - required[c]) * link;
            let req = self.det_delay[c].process(req);
            let held = self.min[c].push(req);
            let smooth = self.avg[c].push(held);
            // Instant attack keeps the guarantee; recovery can be slower than the average
            self.fast[c] = if smooth < self.fast[c] {
                smooth
            } else {
                self.fast[c] + (smooth - self.fast[c]) * release_coef
            };
            out[c] = self.fast[c];
        }
        out
    }
}

pub struct Engine {
    sample_rate: f32,
    stereo: bool,
    os_stages: usize,
    max_lookahead_base: usize,

    dc: [DcBlocker; 2],
    oversamplers: [Oversampler; 2],
    sc_oversamplers: [Oversampler; 2],
    /// Limiter stage for each oversampling setting's rate.
    stages: Vec<Stage>,
    enhance_fast: [EnvelopeFollower; 2],
    enhance_slow: [EnvelopeFollower; 2],

    tp_detectors: [TruePeakDetector; 2],
    tp_stage: Stage,
    tp_audio_delay: [DelayLine; 2],

    dry_delay: [DelayLine; 2],
    bypass_delay: [DelayLine; 2],
    ditherers: [Ditherer; 2],
}

impl Engine {
    pub fn new(sample_rate: f32, stereo: bool) -> Self {
        let max_la = (MAX_LOOKAHEAD_MS / 1000.0 * sample_rate).ceil() as usize;
        let tp_la = (TRUE_PEAK_LOOKAHEAD_MS / 1000.0 * sample_rate).ceil() as usize;
        let total_cap = max_la + latency_for_stages(MAX_STAGES) + tp_la + truepeak::LATENCY + 4;
        let mut fast = EnvelopeFollower::default();
        fast.set_times(0.001, 0.02, sample_rate as f64);
        let mut slow = EnvelopeFollower::default();
        slow.set_times(0.02, 0.2, sample_rate as f64);
        let mut tp_stage = Stage::new(tp_la);
        tp_stage.set_lookahead(tp_la);
        Self {
            sample_rate,
            stereo,
            os_stages: 0,
            max_lookahead_base: max_la,
            dc: Default::default(),
            oversamplers: Default::default(),
            sc_oversamplers: Default::default(),
            stages: (0..=MAX_STAGES).map(|s| Stage::new(max_la << s)).collect(),
            enhance_fast: [fast; 2],
            enhance_slow: [slow; 2],
            tp_detectors: Default::default(),
            tp_stage,
            tp_audio_delay: std::array::from_fn(|_| {
                let mut d = DelayLine::new(tp_la + truepeak::LATENCY + 1);
                d.set_delay(tp_la + truepeak::LATENCY);
                d
            }),
            dry_delay: std::array::from_fn(|_| DelayLine::new(total_cap)),
            bypass_delay: std::array::from_fn(|_| DelayLine::new(total_cap)),
            ditherers: [Ditherer::new(0x1234_5678), Ditherer::new(0x8765_4321)],
        }
    }

    pub fn reset(&mut self) {
        self.dc.iter_mut().for_each(DcBlocker::reset);
        self.oversamplers.iter_mut().for_each(Oversampler::reset);
        self.sc_oversamplers.iter_mut().for_each(Oversampler::reset);
        self.stages.iter_mut().for_each(Stage::reset);
        self.enhance_fast.iter_mut().chain(&mut self.enhance_slow).for_each(EnvelopeFollower::reset);
        self.tp_detectors.iter_mut().for_each(TruePeakDetector::reset);
        self.tp_stage.reset();
        for d in self.tp_audio_delay.iter_mut().chain(&mut self.dry_delay).chain(&mut self.bypass_delay) {
            d.reset();
        }
        self.ditherers.iter_mut().for_each(Ditherer::reset);
    }

    /// Sets the latency-affecting configuration and returns the total latency in samples.
    pub fn configure(&mut self, os_stages: usize, true_peak: bool) -> usize {
        if os_stages != self.os_stages {
            self.os_stages = os_stages.min(MAX_STAGES);
            for o in self.oversamplers.iter_mut().chain(&mut self.sc_oversamplers) {
                o.set_stages(self.os_stages);
            }
            self.stages[self.os_stages].reset();
        }
        let tp = if true_peak {
            self.tp_audio_delay[0].delay()
        } else {
            0
        };
        let total = self.max_lookahead_base + latency_for_stages(self.os_stages) + tp;
        for d in self.dry_delay.iter_mut().chain(&mut self.bypass_delay) {
            d.set_delay(total);
        }
        total
    }

    /// Processes one frame. `gain` is the linear input gain.
    pub fn process(
        &mut self,
        input: [f32; 2],
        sidechain: Option<[f32; 2]>,
        gain: f32,
        b: &BlockSettings,
    ) -> ([f32; 2], FrameMeters) {
        let factor = 1usize << self.os_stages;
        let rate = self.sample_rate * factor as f32;
        let m = &b.model;
        let channels = if self.stereo { 2 } else { 1 };

        // Input stage
        let mut x = if self.stereo {
            [input[0] * gain, input[1] * gain]
        } else {
            [input[0] * gain; 2]
        };
        if b.dc_filter {
            for c in 0..2 {
                x[c] = self.dc[c].process(x[c]);
            }
        }
        if m.enhance > 0.0 {
            for c in 0..2 {
                let fast = self.enhance_fast[c].process(x[c] as f64);
                let slow = self.enhance_slow[c].process(x[c] as f64);
                let boost = ((fast / (slow + 1e-9)) as f32).powf(m.enhance).clamp(1.0, 2.0);
                x[c] *= boost;
            }
        }
        let det_input = match sidechain {
            Some(sc) if b.sidechain => [sc[0] * gain, sc[1] * gain],
            _ => x,
        };

        // Limiter at the (over)sampled rate
        let lookahead_ms = b.lookahead_ms.max(m.min_lookahead_ms).min(MAX_LOOKAHEAD_MS);
        let stage = &mut self.stages[self.os_stages];
        stage.set_lookahead((lookahead_ms / 1000.0 * rate).round() as usize);
        let fast_coef = time_coef(m.fast_release_ms as f64 / 1000.0, rate as f64) as f32;
        let att_coef = time_coef((b.attack_ms * m.attack_mult) as f64 / 1000.0, rate as f64) as f32;
        let rel_coef = time_coef((b.release_ms * m.release_mult) as f64 / 1000.0, rate as f64) as f32;

        let mut hi = [[0.0f32; MAX_FACTOR]; 2];
        let mut det = [[0.0f32; MAX_FACTOR]; 2];
        for c in 0..2 {
            let up = self.oversamplers[c].upsample(x[c]);
            hi[c][..factor].copy_from_slice(up);
            if b.sidechain && sidechain.is_some() {
                let up = self.sc_oversamplers[c].upsample(det_input[c]);
                det[c][..factor].copy_from_slice(up);
            } else {
                det[c][..factor].copy_from_slice(&hi[c][..factor]);
            }
        }

        let mut min_gain = 1.0f32;
        for j in 0..factor {
            let mut required = [1.0f32; 2];
            for c in 0..2 {
                let a = soft_clip(det[c][j], b.ceiling, m.clip).abs();
                required[c] = if a > b.ceiling { b.ceiling / a } else { 1.0 };
                hi[c][j] = soft_clip(hi[c][j], b.ceiling, m.clip);
            }
            let fast = stage.transient(required, b.link_transient, fast_coef);

            // Release stage, in dB, with its own channel link
            let mut slow = [0.0f32; 2];
            for c in 0..2 {
                let fast_db = 20.0 * fast[c].max(1e-6).log10();
                let s = &mut stage.slow_db[c];
                let coef = if fast_db < *s { att_coef } else { rel_coef };
                *s += (fast_db - *s) * coef;
                slow[c] = *s;
            }
            let slow_both = slow[0].min(slow[1]);
            for c in 0..2 {
                let fast_db = 20.0 * fast[c].max(1e-6).log10();
                let slow_db = (slow[c] + (slow_both - slow[c]) * b.link_release) * m.release_depth;
                let g = 10f32.powf(fast_db.min(slow_db) / 20.0);
                let y = stage.audio_delay[c].process(hi[c][j]) * g;
                hi[c][j] = y.clamp(-b.ceiling, b.ceiling);
                min_gain = min_gain.min(g);
            }
        }

        let mut y = [0.0f32; 2];
        for c in 0..2 {
            let up = self.oversamplers[c].upsample_buffer();
            up[..factor].copy_from_slice(&hi[c][..factor]);
            y[c] = self.oversamplers[c].downsample();
        }

        // True peak stage: catches inter-sample peaks left by fast limiting
        if b.true_peak {
            let mut required = [1.0f32; 2];
            for c in 0..2 {
                let tp = self.tp_detectors[c].process(y[c]);
                required[c] = if tp > b.ceiling { b.ceiling / tp } else { 1.0 };
            }
            let coef = time_coef(0.02, self.sample_rate as f64) as f32;
            let g = self.tp_stage.transient(required, 1.0, coef);
            for c in 0..2 {
                y[c] = self.tp_audio_delay[c].process(y[c]) * g[c];
                min_gain = min_gain.min(g[c]);
            }
        }
        for v in &mut y {
            *v = v.clamp(-b.ceiling, b.ceiling);
        }
        if !self.stereo {
            y[1] = y[0];
        }

        let meters = FrameMeters {
            input: x,
            output: y,
            gain_db: 20.0 * min_gain.max(1e-6).log10(),
        };

        let dry = [self.dry_delay[0].process(x[0]), self.dry_delay[1].process(x[1])];
        let mut out = if b.audition {
            [dry[0] - y[0], dry[1] - y[1]]
        } else if b.unity_gain {
            [y[0] / gain, y[1] / gain]
        } else {
            y
        };
        if let Some((bits, shaping)) = b.dither {
            for c in 0..channels {
                out[c] = self.ditherers[c].process(out[c], bits, shaping);
            }
            if !self.stereo {
                out[1] = out[0];
            }
        }
        (out, meters)
    }

    /// The raw input delayed by the plugin latency, for latency-compensated bypass.
    #[inline]
    pub fn bypass_signal(&mut self, input: [f32; 2]) -> [f32; 2] {
        [self.bypass_delay[0].process(input[0]), self.bypass_delay[1].process(input[1])]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SR: f32 = 48_000.0;

    fn settings(style: Style) -> BlockSettings {
        BlockSettings {
            model: model(style),
            ceiling: 10f32.powf(-1.0 / 20.0),
            lookahead_ms: 1.0,
            attack_ms: 30.0,
            release_ms: 300.0,
            link_transient: 0.75,
            link_release: 1.0,
            true_peak: false,
            dc_filter: false,
            sidechain: false,
            unity_gain: false,
            audition: false,
            dither: None,
        }
    }

    /// Loud, peaky test signal: noise bursts plus a low sine.
    fn signal(n: usize) -> Vec<[f32; 2]> {
        let mut s = 0x2468_ace1u32;
        (0..n)
            .map(|i| {
                s ^= s << 13;
                s ^= s >> 17;
                s ^= s << 5;
                let noise = (s as f32 / u32::MAX as f32 - 0.5) * 2.0;
                let burst = if (i / 4000) % 2 == 0 { 1.0 } else { 0.3 };
                let tone = (i as f32 * 0.01).sin() * 0.5;
                let v = noise * burst + tone;
                [v, v * 0.8]
            })
            .collect()
    }

    #[test]
    fn output_never_exceeds_the_ceiling() {
        for style in Style::ALL {
            for (la, os) in [(0.0, 0), (1.0, 0), (5.0, 2)] {
                let mut e = Engine::new(SR, true);
                e.configure(os, false);
                let mut b = settings(style);
                b.lookahead_ms = la;
                let gain = 10f32.powf(12.0 / 20.0);
                let mut peak = 0.0f32;
                for frame in signal(20_000) {
                    let (out, _) = e.process(frame, None, gain, &b);
                    peak = peak.max(out[0].abs()).max(out[1].abs());
                }
                assert!(peak <= b.ceiling + 1e-5, "{style:?} la {la} os {os}: peak {peak} > {}", b.ceiling);
                // With oversampling the interpolated waveform is held at the ceiling, so noise-like
                // sample peaks end up a little lower
                assert!(peak > b.ceiling * 0.8, "{style:?}: should be limiting near the ceiling ({peak})");
            }
        }
    }

    #[test]
    fn true_peak_limiting_controls_inter_sample_peaks() {
        let mut e = Engine::new(SR, true);
        e.configure(0, true);
        let mut b = settings(Style::Aggressive);
        b.true_peak = true;
        b.lookahead_ms = 0.0;
        let gain = 10f32.powf(15.0 / 20.0);
        let mut meter = [TruePeakDetector::default(), TruePeakDetector::default()];
        let mut tp = 0.0f32;
        for frame in signal(40_000) {
            let (out, _) = e.process(frame, None, gain, &b);
            for c in 0..2 {
                tp = tp.max(meter[c].process(out[c]));
            }
        }
        let over_db = 20.0 * (tp / b.ceiling).log10();
        assert!(over_db < 0.3, "true peak overshoot {over_db} dB");
    }

    #[test]
    fn quiet_audio_passes_unchanged_after_the_latency() {
        let mut e = Engine::new(SR, true);
        let latency = e.configure(2, true);
        let mut b = settings(Style::Modern);
        b.true_peak = true;
        let mut out = Vec::new();
        for i in 0..latency + 200 {
            let x = if i == 0 { 0.2 } else { 0.0 };
            out.push(e.process([x, x], None, 1.0, &b).0[0]);
        }
        let peak = out.iter().enumerate().max_by(|a, b| a.1.abs().total_cmp(&b.1.abs())).unwrap();
        assert_eq!(peak.0, latency, "impulse should arrive exactly at the reported latency");
        assert!((peak.1 - 0.2).abs() < 0.02);
    }

    #[test]
    fn unity_gain_and_audition() {
        let gain = 10f32.powf(6.0 / 20.0);
        let mut b = settings(Style::Transparent);
        b.unity_gain = true;
        let mut e = Engine::new(SR, true);
        e.configure(0, false);
        // A quiet sine is not limited, so unity gain gives back the original level
        let mut peak = 0.0f32;
        for i in 0..20_000 {
            let x = 0.1 * (i as f32 * 0.05).sin();
            let (out, _) = e.process([x, x], None, gain, &b);
            if i > 1000 {
                peak = peak.max(out[0].abs());
            }
        }
        assert!((peak - 0.1).abs() < 0.005, "{peak}");

        // Audition of an unlimited signal is silence
        b.unity_gain = false;
        b.audition = true;
        let mut e = Engine::new(SR, true);
        e.configure(0, false);
        let mut residue = 0.0f32;
        for i in 0..20_000 {
            let x = 0.1 * (i as f32 * 0.05).sin();
            let (out, _) = e.process([x, x], None, 1.0, &b);
            if i > 1000 {
                residue = residue.max(out[0].abs());
            }
        }
        assert!(residue < 1e-4, "{residue}");
    }
}
