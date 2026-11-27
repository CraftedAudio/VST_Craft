//! Per-band filtering and dynamics.

use crate::params::{effective_q, BandParams, Placement, THRESHOLD_AUTO};
use craft_dsp::dsp::EnvelopeFollower;
use craft_dsp::filter::{design_band, BandDesign, BiquadState, Shape, Sos, MAX_SECTIONS};

/// Coefficients are recomputed at most once per this many samples.
pub const BLOCK: usize = 32;

/// Dynamic range is fully applied once the detector is this far above the threshold.
const DYN_FULL_SCALE_DB: f64 = 18.0;
const DYN_KNEE_DB: f64 = 6.0;

type States = [BiquadState; MAX_SECTIONS];

/// Which channels a band processes, resolved against the current channel layout.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Route {
    Off,
    /// Both channels of the L/R domain (or the only channel in mono).
    Both,
    Ch0,
    Ch1,
    /// Mid or side, processed in the M/S domain.
    Mid,
    Side,
}

impl Route {
    pub fn resolve(placement: Placement, stereo: bool) -> Self {
        match (placement, stereo) {
            (Placement::Stereo, _) => Route::Both,
            (Placement::Mid, false) => Route::Both,
            (_, false) => Route::Off,
            (Placement::Left, true) => Route::Ch0,
            (Placement::Right, true) => Route::Ch1,
            (Placement::Mid, true) => Route::Mid,
            (Placement::Side, true) => Route::Side,
        }
    }

    pub fn is_mid_side(self) -> bool {
        matches!(self, Route::Mid | Route::Side)
    }
}

pub struct BandEngine {
    pub route: Route,
    sos: Sos,
    states: [States; 2],
    last: Option<BandDesign>,

    /// Design ignoring dynamics, used for auto gain.
    pub static_design: Option<BandDesign>,

    det_sos: Sos,
    det_states: [States; 2],
    det_key: Option<(Shape, f64, f64)>,
    env: EnvelopeFollower,
    auto_threshold_db: f64,
    amount: f64,
    pub dyn_offset_db: f64,
    pub detector_db: f64,
}

impl Default for BandEngine {
    fn default() -> Self {
        Self {
            route: Route::Off,
            sos: Sos::identity(),
            states: [[BiquadState::default(); MAX_SECTIONS]; 2],
            last: None,
            static_design: None,
            det_sos: Sos::identity(),
            det_states: [[BiquadState::default(); MAX_SECTIONS]; 2],
            det_key: None,
            env: EnvelopeFollower::default(),
            auto_threshold_db: -30.0,
            amount: 0.0,
            dyn_offset_db: 0.0,
            detector_db: -120.0,
        }
    }
}

/// Smoothed values of one band for the current block.
pub struct BlockValues {
    pub freq: f64,
    pub gain: f64,
    pub q: f64,
}

impl BandEngine {
    pub fn reset(&mut self) {
        for s in self.states.iter_mut().chain(self.det_states.iter_mut()) {
            s.iter_mut().for_each(BiquadState::reset);
        }
        self.env.reset();
        self.amount = 0.0;
        self.dyn_offset_db = 0.0;
    }

    pub fn deactivate(&mut self) {
        if self.route != Route::Off {
            self.reset();
        }
        self.route = Route::Off;
        self.last = None;
        self.static_design = None;
        self.dyn_offset_db = 0.0;
    }

    /// Runs the dynamics detector over this block. `src` holds the trigger channels (plugin input
    /// or side chain).
    pub fn detect(
        &mut self,
        p: &BandParams,
        v: &BlockValues,
        src: [&[f32]; 2],
        stereo: bool,
        sample_rate: f64,
    ) {
        let shape = p.shape();
        if !p.is_dynamic() || !p.dyn_enabled.value() {
            self.amount = 0.0;
            self.dyn_offset_db = 0.0;
            return;
        }

        // Band-limit the trigger signal to the region the band works on
        let key = (shape, v.freq, v.q);
        if self.det_key != Some(key) {
            let det_shape = match shape {
                Shape::LowShelf => Some(Shape::HighCut),
                Shape::HighShelf => Some(Shape::LowCut),
                Shape::Bell => Some(Shape::BandPass),
                _ => None,
            };
            match det_shape {
                Some(s) => design_band(
                    &BandDesign {
                        shape: s,
                        freq: v.freq,
                        gain_db: 0.0,
                        q: if s == Shape::BandPass { v.q.max(0.3) } else { 1.0 },
                        slope_db: 12.0,
                    },
                    sample_rate,
                    &mut self.det_sos,
                ),
                None => self.det_sos.clear(),
            }
            if self.det_key.map(|k| k.0) != Some(shape) {
                self.det_states
                    .iter_mut()
                    .for_each(|s| s.iter_mut().for_each(BiquadState::reset));
            }
            self.det_key = Some(key);
        }

        // Program-dependent timing: slower for low frequencies
        let base_attack = (2.0 / v.freq).clamp(0.0015, 0.03);
        let base_release = (base_attack * 10.0).clamp(0.04, 0.4);
        let (attack, release) = if p.dyn_custom.value() {
            let scale = |pct: f32| 2f64.powf((pct as f64 - 50.0) / 50.0 * 3.0);
            (
                base_attack * scale(p.attack.value()),
                base_release * scale(p.release.value()),
            )
        } else {
            (base_attack, base_release)
        };
        self.env.set_times(attack, release, sample_rate);

        let n = src[0].len();
        let [a, b] = src;
        let route = Route::resolve(p.placement.value(), stereo);
        let [s0, s1] = &mut self.det_states;
        for i in 0..n {
            let x = match route {
                Route::Both if stereo => {
                    let l = self.det_sos.process(s0, a[i] as f64).abs();
                    let r = self.det_sos.process(s1, b[i] as f64).abs();
                    l.max(r)
                }
                Route::Ch1 => self.det_sos.process(s0, b[i] as f64),
                Route::Mid => self.det_sos.process(s0, (a[i] + b[i]) as f64 * 0.5),
                Route::Side => self.det_sos.process(s0, (a[i] - b[i]) as f64 * 0.5),
                _ => self.det_sos.process(s0, a[i] as f64),
            };
            self.env.process(x);
        }

        let level = 20.0 * (self.env.value() + 1e-12).log10();
        self.detector_db = level;

        // Auto threshold follows the long-term level of the trigger signal
        if level > -90.0 {
            let coef = 1.0 - (-(n as f64) / (2.0 * sample_rate)).exp();
            self.auto_threshold_db += (level - self.auto_threshold_db) * coef;
        }
        let user_threshold = p.threshold.value();
        let threshold = if !p.dyn_custom.value() || user_threshold >= THRESHOLD_AUTO - 0.05 {
            self.auto_threshold_db + 3.0
        } else {
            user_threshold as f64
        };

        let over = level - threshold;
        let curve = if over <= -DYN_KNEE_DB / 2.0 {
            0.0
        } else if over < DYN_KNEE_DB / 2.0 {
            (over + DYN_KNEE_DB / 2.0).powi(2) / (2.0 * DYN_KNEE_DB)
        } else {
            over
        };
        let target = (curve / DYN_FULL_SCALE_DB).clamp(0.0, 1.0);
        self.amount += (target - self.amount) * 0.5;
        self.dyn_offset_db = p.dyn_range.value() as f64 * self.amount;
    }

    /// Updates the filter coefficients for this block. Returns `true` when the static design
    /// changed (so auto gain needs recomputing).
    pub fn update(
        &mut self,
        p: &BandParams,
        v: &BlockValues,
        gain_scale: f64,
        stereo: bool,
        sample_rate: f64,
    ) -> bool {
        let route = Route::resolve(p.placement.value(), stereo);
        if route != self.route {
            self.reset();
            self.route = route;
        }

        let shape = p.shape();
        let slope_db = p.slope.value().db();
        let static_gain = v.gain * gain_scale;
        let static_design = BandDesign {
            shape,
            freq: v.freq,
            gain_db: static_gain,
            q: effective_q(v.q, static_gain, shape, p.gain_q.value()),
            slope_db,
        };
        let gain = ((v.gain + self.dyn_offset_db) * gain_scale).clamp(-60.0, 60.0);
        let design = BandDesign {
            gain_db: gain,
            q: effective_q(v.q, gain, shape, p.gain_q.value()),
            ..static_design
        };

        if self.last != Some(design) {
            let topology_changed = self
                .last
                .is_none_or(|l| l.shape != design.shape || l.slope_db != design.slope_db);
            design_band(&design, sample_rate, &mut self.sos);
            if topology_changed {
                self.states
                    .iter_mut()
                    .for_each(|s| s.iter_mut().for_each(BiquadState::reset));
            }
            self.last = Some(design);
        }

        let changed = self.static_design != Some(static_design);
        self.static_design = Some(static_design);
        changed
    }

    #[inline]
    fn run(sos: &Sos, states: &mut States, samples: &mut [f32]) {
        if sos.is_empty() {
            return;
        }
        for s in samples.iter_mut() {
            *s = sos.process(states, *s as f64) as f32;
        }
    }

    /// Filters the block in place. `ch` holds the block of each channel in the domain this
    /// band's route belongs to (L/R or M/S).
    pub fn process(&mut self, ch0: &mut [f32], ch1: Option<&mut [f32]>) {
        let [s0, s1] = &mut self.states;
        match self.route {
            Route::Off => {}
            Route::Both => {
                Self::run(&self.sos, s0, ch0);
                if let Some(ch1) = ch1 {
                    Self::run(&self.sos, s1, ch1);
                }
            }
            Route::Ch0 | Route::Mid => Self::run(&self.sos, s0, ch0),
            Route::Ch1 | Route::Side => {
                if let Some(ch1) = ch1 {
                    Self::run(&self.sos, s0, ch1);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::params::ShapeParam;
    use nice_plug::prelude::*;

    const FS: f64 = 48_000.0;

    fn set<P: Param>(p: &P, plain: P::Plain) {
        // SAFETY: Test-only direct parameter access; nothing else touches these params
        unsafe {
            let ptr = p.as_ptr();
            ptr._internal_set_normalized_value(p.preview_normalized(plain));
            ptr._internal_update_smoother(FS as f32, true);
        }
    }

    fn values(p: &BandParams) -> BlockValues {
        BlockValues {
            freq: p.freq.value() as f64,
            gain: p.gain.value() as f64,
            q: p.q.value() as f64,
        }
    }

    fn rms(x: &[f32]) -> f64 {
        (x.iter().map(|&s| (s as f64).powi(2)).sum::<f64>() / x.len() as f64).sqrt()
    }

    /// Runs `seconds` of a sine through the band and returns the output RMS of the last 100 ms
    /// relative to the input RMS, per channel, in dB.
    fn run(p: &BandParams, freq: f64, amp: f32, seconds: f64) -> [f64; 2] {
        let mut band = BandEngine::default();
        let n = (seconds * FS) as usize;
        let input: Vec<f32> = (0..n)
            .map(|i| amp * (2.0 * std::f64::consts::PI * freq * i as f64 / FS).sin() as f32)
            .collect();
        let mut l = input.clone();
        let mut r = input.clone();
        let mut start = 0;
        while start < n {
            let end = (start + BLOCK).min(n);
            let v = values(p);
            band.detect(p, &v, [&input[start..end], &input[start..end]], true, FS);
            band.update(p, &v, 1.0, true, FS);
            band.process(&mut l[start..end], Some(&mut r[start..end]));
            start = end;
        }
        let tail = n - (0.1 * FS) as usize;
        let reference = rms(&input[tail..]);
        [
            20.0 * (rms(&l[tail..]) / reference).log10(),
            20.0 * (rms(&r[tail..]) / reference).log10(),
        ]
    }

    #[test]
    fn static_bell_applies_gain() {
        let p = BandParams::default();
        set(&p.used, true);
        set(&p.gain, 6.0);
        let [l, r] = run(&p, 1000.0, 0.5, 0.5);
        assert!((l - 6.0).abs() < 0.1, "{l}");
        assert!((r - 6.0).abs() < 0.1, "{r}");
    }

    #[test]
    fn left_placement_only_touches_left() {
        let p = BandParams::default();
        set(&p.used, true);
        set(&p.gain, -9.0);
        set(&p.placement, Placement::Left);
        let [l, r] = run(&p, 1000.0, 0.5, 0.5);
        assert!((l + 9.0).abs() < 0.1, "{l}");
        assert!(r.abs() < 0.01, "{r}");
    }

    #[test]
    fn dynamic_band_compresses_loud_signals_only() {
        let p = BandParams::default();
        set(&p.used, true);
        set(&p.shape, ShapeParam::Bell);
        set(&p.dyn_range, -12.0);
        set(&p.dyn_custom, true);
        set(&p.threshold, -30.0);

        let [loud, _] = run(&p, 1000.0, 1.0, 1.0);
        assert!(loud < -6.0, "loud signal should be cut, got {loud}");
        assert!(loud >= -12.1, "cut is limited by the range, got {loud}");

        let [quiet, _] = run(&p, 1000.0, 0.001, 1.0);
        assert!(quiet.abs() < 0.1, "quiet signal should pass, got {quiet}");
    }

    #[test]
    fn solo_of_low_cut_passes_the_removed_lows() {
        let p = BandParams::default();
        set(&p.shape, ShapeParam::LowCut);
        assert_eq!(solo_design(&p, 100.0, 1.0).shape, Shape::HighCut);
    }
}

/// The filter used to audition a band in solo mode: it passes the region the band affects (or,
/// for cut filters, the part that is being removed).
pub fn solo_design(p: &BandParams, freq: f64, q: f64) -> BandDesign {
    let (shape, slope) = match p.shape() {
        Shape::LowCut => (Shape::HighCut, p.slope.value().db()),
        Shape::HighCut => (Shape::LowCut, p.slope.value().db()),
        Shape::LowShelf => (Shape::HighCut, 12.0),
        Shape::HighShelf => (Shape::LowCut, 12.0),
        _ => (Shape::BandPass, 12.0),
    };
    BandDesign {
        shape,
        freq,
        gain_db: 0.0,
        q: if shape == Shape::BandPass { q.max(0.2) } else { 1.0 },
        slope_db: slope,
    }
}
