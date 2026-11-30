//! Per-band filtering and dynamics.

use crate::params::{effective_q, ms_blend_designs, ms_weights, BandParams, Placement, THRESHOLD_AUTO};
use crate::saturation::BandSaturator;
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
    /// One copy of the band on mid and another on side (M/S Blend), in the M/S domain.
    Blend,
}

impl Route {
    pub fn resolve(placement: Placement, stereo: bool) -> Self {
        match (placement, stereo) {
            (Placement::Stereo, _) => Route::Both,
            // In mono there is only a mid: the blend's mid copy
            (Placement::Mid | Placement::MsBlend, false) => Route::Both,
            (_, false) => Route::Off,
            (Placement::Left, true) => Route::Ch0,
            (Placement::Right, true) => Route::Ch1,
            (Placement::Mid, true) => Route::Mid,
            (Placement::Side, true) => Route::Side,
            (Placement::MsBlend, true) => Route::Blend,
        }
    }

    pub fn is_mid_side(self) -> bool {
        matches!(self, Route::Mid | Route::Side | Route::Blend)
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

    /// The side copy of an M/S Blend band (the main filter is the mid copy).
    side_sos: Sos,
    side_last: Option<BandDesign>,
    /// Static side design, used for auto gain.
    pub static_side: Option<BandDesign>,
    /// Wet amount per channel: shapes without gain fade in M/S Blend by mixing with the dry.
    mix: [f64; 2],

    sat: BandSaturator,
    /// Saturation amount (0..=1) per channel for this block.
    sat_amount: [f64; 2],
    /// How hard the saturation worked in the last block, in dB (see `BandSaturator::take_level`).
    pub sat_db: f32,
}

impl Default for BandEngine {
    fn default() -> Self {
        Self {
            route: Route::Off,
            sos: Sos::identity(),
            states: [[BiquadState::default(); MAX_SECTIONS]; 2],
            last: None,
            static_design: None,
            side_sos: Sos::identity(),
            side_last: None,
            static_side: None,
            mix: [1.0; 2],
            sat: BandSaturator::default(),
            sat_amount: [0.0; 2],
            sat_db: -120.0,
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
    /// M/S Blend controls: blend (-100..100), side frequency offset (octaves), side gain (dB).
    pub ms_blend: f64,
    pub ms_freq: f64,
    pub ms_gain: f64,
    /// Saturation amount, 0..=100.
    pub sat: f64,
}

#[cfg(test)]
impl BlockValues {
    /// Current (unsmoothed) values, for tests.
    pub fn read(p: &BandParams) -> Self {
        Self {
            freq: p.freq.value() as f64,
            gain: p.gain.value() as f64,
            q: p.q.value() as f64,
            ms_blend: p.ms_blend.value() as f64,
            ms_freq: p.ms_freq.value() as f64,
            ms_gain: p.ms_gain.value() as f64,
            sat: p.sat_amount.value() as f64,
        }
    }
}

impl BandEngine {
    pub fn reset(&mut self) {
        for s in self.states.iter_mut().chain(self.det_states.iter_mut()) {
            s.iter_mut().for_each(BiquadState::reset);
        }
        self.env.reset();
        self.sat.reset();
        self.amount = 0.0;
        self.dyn_offset_db = 0.0;
    }

    pub fn deactivate(&mut self) {
        if self.route != Route::Off {
            self.reset();
        }
        self.route = Route::Off;
        self.last = None;
        self.side_last = None;
        self.static_design = None;
        self.static_side = None;
        self.dyn_offset_db = 0.0;
        self.sat_db = -120.0;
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
        let (mw, sw) = ms_weights(v.ms_blend);
        let [s0, s1] = &mut self.det_states;
        for i in 0..n {
            let x = match route {
                Route::Blend => {
                    let m = self.det_sos.process(s0, (a[i] + b[i]) as f64 * 0.5).abs();
                    let s = self.det_sos.process(s1, (a[i] - b[i]) as f64 * 0.5).abs();
                    (m * mw).max(s * sw)
                }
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
        let gain_q = p.gain_q.value();
        // Raw Q here; `effective_q` is applied once the final gain is known
        let static_base = BandDesign {
            shape,
            freq: v.freq,
            gain_db: v.gain * gain_scale,
            q: v.q,
            slope_db: p.slope.value().db(),
        };
        let base = BandDesign {
            gain_db: ((v.gain + self.dyn_offset_db) * gain_scale).clamp(-60.0, 60.0),
            ..static_base
        };
        let with_q = |d: BandDesign| BandDesign {
            q: effective_q(d.q, d.gain_db, d.shape, gain_q),
            ..d
        };

        let sat = (v.sat / 100.0).clamp(0.0, 1.0);
        let (design, side, static_design, static_side) = if p.placement.value() == Placement::MsBlend {
            let side_gain = v.ms_gain * gain_scale;
            let [m, s] = ms_blend_designs(&base, v.ms_blend, v.ms_freq, side_gain, gain_q);
            let [sm, ss] = ms_blend_designs(&static_base, v.ms_blend, v.ms_freq, side_gain, gain_q);
            let (mw, sw) = ms_weights(v.ms_blend);
            if route == Route::Blend {
                self.mix = [m.1, s.1];
                self.sat_amount = [sat * mw, sat * sw];
                (m.0, Some(s.0), sm.0, Some(ss.0))
            } else {
                self.mix = [m.1; 2];
                self.sat_amount = [sat * mw; 2];
                (m.0, None, sm.0, None)
            }
        } else {
            self.mix = [1.0; 2];
            self.sat_amount = [sat; 2];
            (with_q(base), None, with_q(static_base), None)
        };

        // The second state set belongs to the side filter in Blend, to the second channel otherwise
        match side {
            Some(s) => {
                Self::redesign(&mut self.sos, &mut self.last, &mut self.states[0..1], design, sample_rate);
                Self::redesign(&mut self.side_sos, &mut self.side_last, &mut self.states[1..2], s, sample_rate);
            }
            None => {
                if self.side_last.take().is_some() {
                    self.states[1].iter_mut().for_each(BiquadState::reset);
                }
                Self::redesign(&mut self.sos, &mut self.last, &mut self.states, design, sample_rate);
            }
        }

        if sat > 0.0 {
            self.sat.configure(0, &design, sample_rate);
            self.sat.configure(1, side.as_ref().unwrap_or(&design), sample_rate);
        }

        let changed = self.static_design != Some(static_design) || self.static_side != static_side;
        self.static_design = Some(static_design);
        self.static_side = static_side;
        changed
    }

    fn redesign(
        sos: &mut Sos,
        last: &mut Option<BandDesign>,
        states: &mut [States],
        design: BandDesign,
        sample_rate: f64,
    ) {
        if *last == Some(design) {
            return;
        }
        let topology_changed = last.is_none_or(|l| l.shape != design.shape || l.slope_db != design.slope_db);
        design_band(&design, sample_rate, sos);
        if topology_changed {
            states.iter_mut().for_each(|s| s.iter_mut().for_each(BiquadState::reset));
        }
        *last = Some(design);
    }

    /// Filters in place, mixing `mix` of the filtered signal with the dry one.
    #[inline]
    fn run(sos: &Sos, states: &mut States, samples: &mut [f32], mix: f64) {
        if sos.is_empty() {
            return;
        }
        if mix >= 0.9999 {
            for s in samples.iter_mut() {
                *s = sos.process(states, *s as f64) as f32;
            }
        } else {
            // Keep the filter running at 0 % so fading back in doesn't click
            for s in samples.iter_mut() {
                let x = *s as f64;
                *s = (x + mix * (sos.process(states, x) - x)) as f32;
            }
        }
    }

    /// Filters (and saturates) the block in place. `ch` holds the block of each channel in the
    /// domain this band's route belongs to (L/R or M/S).
    pub fn process(&mut self, p: &BandParams, ch0: &mut [f32], mut ch1: Option<&mut [f32]>) {
        let [s0, s1] = &mut self.states;
        let [m0, m1] = self.mix;
        match self.route {
            Route::Off => return,
            Route::Both => {
                Self::run(&self.sos, s0, ch0, m0);
                if let Some(ch1) = ch1.as_deref_mut() {
                    Self::run(&self.sos, s1, ch1, m0);
                }
            }
            Route::Ch0 | Route::Mid => Self::run(&self.sos, s0, ch0, 1.0),
            Route::Ch1 | Route::Side => {
                if let Some(ch1) = ch1.as_deref_mut() {
                    Self::run(&self.sos, s0, ch1, 1.0);
                }
            }
            Route::Blend => {
                Self::run(&self.sos, s0, ch0, m0);
                if let Some(ch1) = ch1.as_deref_mut() {
                    Self::run(&self.side_sos, s1, ch1, m1);
                }
            }
        }

        // Saturation, on the channels this band works on
        let t = p.sat_type.value();
        let [a0, a1] = self.sat_amount;
        if a0 <= 0.0 && a1 <= 0.0 {
            self.sat_db = -120.0;
            return;
        }
        match self.route {
            Route::Off => {}
            Route::Both | Route::Blend => {
                self.sat.process(0, t, a0, ch0);
                if let Some(ch1) = ch1 {
                    // Both channels of a stereo band share the region of the main filter
                    self.sat.process(1, t, a1, ch1);
                }
            }
            Route::Ch0 | Route::Mid => self.sat.process(0, t, a0, ch0),
            Route::Ch1 | Route::Side => {
                if let Some(ch1) = ch1 {
                    self.sat.process(0, t, a0, ch1);
                }
            }
        }
        self.sat_db = self.sat.take_level();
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
        BlockValues::read(p)
    }

    fn rms(x: &[f32]) -> f64 {
        (x.iter().map(|&s| (s as f64).powi(2)).sum::<f64>() / x.len() as f64).sqrt()
    }

    /// Runs `seconds` of a sine through the band and returns the output RMS of the last 100 ms
    /// relative to the input RMS, per channel, in dB.
    fn run(p: &BandParams, freq: f64, amp: f32, seconds: f64) -> [f64; 2] {
        let n = (seconds * FS) as usize;
        let input: Vec<f32> = (0..n)
            .map(|i| amp * (2.0 * std::f64::consts::PI * freq * i as f64 / FS).sin() as f32)
            .collect();
        let [l, r] = run_channels(p, &input, &input, false);
        let tail = n - (0.1 * FS) as usize;
        let reference = rms(&input[tail..]);
        [
            20.0 * (rms(&l[tail..]) / reference).log10(),
            20.0 * (rms(&r[tail..]) / reference).log10(),
        ]
    }

    /// Runs two channels through the band. With `ms`, the inputs are mid and side and the band
    /// is processed in that domain (as the plugin does for M/S routes).
    fn run_channels(p: &BandParams, a: &[f32], b: &[f32], ms: bool) -> [Vec<f32>; 2] {
        let mut band = BandEngine::default();
        let n = a.len();
        let (mut l, mut r) = (a.to_vec(), b.to_vec());
        // The detector always sees L/R
        let (dl, dr): (Vec<f32>, Vec<f32>) = if ms {
            a.iter().zip(b).map(|(m, s)| (m + s, m - s)).unzip()
        } else {
            (a.to_vec(), b.to_vec())
        };
        let mut start = 0;
        while start < n {
            let end = (start + BLOCK).min(n);
            let v = values(p);
            band.detect(p, &v, [&dl[start..end], &dr[start..end]], true, FS);
            band.update(p, &v, 1.0, true, FS);
            band.process(p, &mut l[start..end], Some(&mut r[start..end]));
            start = end;
        }
        [l, r]
    }

    fn sine(freq: f64, amp: f32, n: usize) -> Vec<f32> {
        (0..n)
            .map(|i| amp * (2.0 * std::f64::consts::PI * freq * i as f64 / FS).sin() as f32)
            .collect()
    }

    fn gain_db(out: &[f32], input: &[f32]) -> f64 {
        let tail = out.len() - (0.1 * FS) as usize;
        20.0 * (rms(&out[tail..]) / rms(&input[tail..])).log10()
    }

    #[test]
    fn ms_blend_balance_fades_each_side() {
        let p = BandParams::default();
        set(&p.used, true);
        set(&p.gain, 6.0);
        set(&p.placement, Placement::MsBlend);
        let x = sine(1000.0, 0.3, 24_000);

        // Center: full gain on both
        let [m, s] = run_channels(&p, &x, &x, true);
        assert!((gain_db(&m, &x) - 6.0).abs() < 0.1 && (gain_db(&s, &x) - 6.0).abs() < 0.1);

        // Halfway to side: side full, mid half the gain
        set(&p.ms_blend, 50.0);
        let [m, s] = run_channels(&p, &x, &x, true);
        assert!((gain_db(&m, &x) - 3.0).abs() < 0.1, "mid {}", gain_db(&m, &x));
        assert!((gain_db(&s, &x) - 6.0).abs() < 0.1, "side {}", gain_db(&s, &x));

        // All the way to mid, with a side gain offset that must not matter
        set(&p.ms_blend, -100.0);
        set(&p.ms_gain, 6.0);
        let [m, s] = run_channels(&p, &x, &x, true);
        assert!((gain_db(&m, &x) - 6.0).abs() < 0.1);
        assert!(gain_db(&s, &x).abs() < 0.05, "side {}", gain_db(&s, &x));
    }

    #[test]
    fn ms_blend_offsets_the_side_frequency_and_gain() {
        let p = BandParams::default();
        set(&p.used, true);
        set(&p.gain, 9.0);
        set(&p.q, 4.0);
        set(&p.placement, Placement::MsBlend);
        set(&p.ms_freq, 1.0);
        set(&p.ms_gain, -3.0);
        // The side copy sits an octave up at 2 kHz with 6 dB
        let x = sine(2000.0, 0.2, 24_000);
        let [m, s] = run_channels(&p, &x, &x, true);
        assert!((gain_db(&s, &x) - 6.0).abs() < 0.15, "side {}", gain_db(&s, &x));
        assert!(gain_db(&m, &x) < 3.0, "mid {}", gain_db(&m, &x));
    }

    #[test]
    fn ms_blend_fades_cuts_by_mixing() {
        let p = BandParams::default();
        set(&p.used, true);
        set(&p.shape, ShapeParam::HighCut);
        set(&p.freq, 1000.0);
        set(&p.placement, Placement::MsBlend);
        set(&p.ms_blend, 100.0);
        let x = sine(8000.0, 0.3, 24_000);
        let [m, s] = run_channels(&p, &x, &x, true);
        assert!(gain_db(&m, &x).abs() < 0.05, "mid untouched, got {}", gain_db(&m, &x));
        assert!(gain_db(&s, &x) < -20.0, "side cut, got {}", gain_db(&s, &x));
    }

    #[test]
    fn saturation_is_off_at_zero_and_adds_harmonics_when_on() {
        let p = BandParams::default();
        set(&p.used, true);
        set(&p.freq, 500.0);
        let x = sine(500.0, 0.5, 24_000);
        let [clean, _] = run_channels(&p, &x, &x, false);
        let diff = clean.iter().zip(&x).map(|(a, b)| (a - b).abs()).fold(0.0f32, f32::max);
        assert!(diff < 1e-4, "a flat band with no saturation changed the signal by {diff}");

        set(&p.sat_amount, 80.0);
        let [driven, _] = run_channels(&p, &x, &x, false);
        let tail = &driven[12_000..];
        let (mut re, mut im) = (0.0, 0.0);
        for (n, &v) in tail.iter().enumerate() {
            let ph = 2.0 * std::f64::consts::PI * 1500.0 * n as f64 / FS;
            re += v as f64 * ph.cos();
            im += v as f64 * ph.sin();
        }
        let h3 = 2.0 * (re * re + im * im).sqrt() / tail.len() as f64;
        assert!(h3 > 0.005, "third harmonic {h3}");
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
