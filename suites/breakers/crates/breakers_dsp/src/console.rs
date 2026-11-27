//! A large-format console channel strip of the late 1970s (E series): filters, the four-band
//! "black knob" EQ and the channel dynamics (compressor/limiter and expander/gate).
//!
//! Routing follows the console:
//! - dynamics before the EQ (default) or after it (Ch Out)
//! - Split moves the filters ahead of the dynamics
//! - Dyn S-C moves the filters and EQ into the dynamics side chain (de-essing and other
//!   frequency-conscious dynamics); with Split, the filters stay in the audio path and only the
//!   EQ feeds the side chain

use crate::analog::Color;
use crate::coef;
use craft_dsp::filter::{design_band, BandDesign, BiquadState, Shape, Sos};

pub const HPF_MIN: f32 = 16.0;
pub const HPF_MAX: f32 = 350.0;
pub const LPF_MIN: f32 = 3000.0;
pub const LPF_MAX: f32 = 22_000.0;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct EqSettings {
    /// None = out.
    pub hpf: Option<f32>,
    pub lpf: Option<f32>,
    pub hf: (f32, f32, bool),
    /// (gain, freq, q)
    pub hmf: (f32, f32, f32),
    pub lmf: (f32, f32, f32),
    /// (gain, freq, bell)
    pub lf: (f32, f32, bool),
}

impl Default for EqSettings {
    fn default() -> Self {
        Self { hpf: None, lpf: None, hf: (0.0, 8000.0, false), hmf: (0.0, 2500.0, 1.0), lmf: (0.0, 600.0, 1.0), lf: (0.0, 100.0, false) }
    }
}

/// Usable gain of the mid bands: ±18 dB at Q 3.5, ±15 dB at Q 0.1.
pub fn mid_gain(gain: f32, q: f32) -> f32 {
    let max = 15.0 + 3.0 * ((q - 0.1) / 3.4).clamp(0.0, 1.0);
    gain.clamp(-18.0, 18.0) * max / 18.0
}

/// Shelves reach ±16.5 dB, bells ±18 dB.
fn shelf_or_bell(gain: f32, bell: bool) -> f32 {
    if bell { gain.clamp(-18.0, 18.0) } else { gain.clamp(-16.5, 16.5) }
}

/// The Q of the HF and LF bells follows the frequency (not user adjustable).
fn bell_q(freq: f32, high: bool) -> f32 {
    if high { 0.6 + 0.3 * (freq / 16_000.0) } else { 0.6 + 0.3 * (1.0 - freq / 450.0) }
}

fn push(shape: Shape, freq: f32, gain: f32, q: f32, slope: f32, sr: f32, out: &mut Sos) {
    let mut s = Sos::default();
    design_band(&BandDesign { shape, freq: freq as f64, gain_db: gain as f64, q: q as f64, slope_db: slope as f64 }, sr as f64, &mut s);
    for b in s.sections() {
        out.push(*b);
    }
}

/// Designs the filters and the EQ bands as two filter chains.
pub fn design(s: &EqSettings, sr: f32, filters: &mut Sos, eq: &mut Sos) {
    filters.clear();
    eq.clear();
    if let Some(f) = s.hpf {
        push(Shape::LowCut, f, 0.0, 1.0, 18.0, sr, filters);
    }
    if let Some(f) = s.lpf {
        push(Shape::HighCut, f.min(sr * 0.45), 0.0, 1.0, 12.0, sr, filters);
    }
    let (g, f, bell) = s.lf;
    if g.abs() > 0.01 {
        let gain = shelf_or_bell(g, bell);
        if bell { push(Shape::Bell, f, gain, bell_q(f, false), 12.0, sr, eq) } else { push(Shape::LowShelf, f, gain, 1.0, 12.0, sr, eq) }
    }
    for (g, f, q) in [s.lmf, s.hmf] {
        if g.abs() > 0.01 {
            push(Shape::Bell, f.min(sr * 0.45), mid_gain(g, q), q, 12.0, sr, eq);
        }
    }
    let (g, f, bell) = s.hf;
    if g.abs() > 0.01 {
        let gain = shelf_or_bell(g, bell);
        let f = f.min(sr * 0.42);
        if bell { push(Shape::Bell, f, gain, bell_q(f, true), 12.0, sr, eq) } else { push(Shape::HighShelf, f, gain, 1.0, 12.0, sr, eq) }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DynSettings {
    /// 1.. (f32::INFINITY = limiter)
    pub ratio: f32,
    /// +10 .. -20 dB (relative to 0 dBu = -18 dBFS)
    pub comp_threshold: f32,
    pub comp_release_s: f32,
    pub comp_fast: bool,
    /// -30 .. +10 dB
    pub exp_threshold: f32,
    /// 0 .. 40 dB
    pub exp_range: f32,
    pub exp_release_s: f32,
    pub exp_fast: bool,
    pub gate: bool,
}

impl Default for DynSettings {
    fn default() -> Self {
        Self { ratio: 1.0, comp_threshold: 10.0, comp_release_s: 0.1, comp_fast: false, exp_threshold: -30.0, exp_range: 0.0, exp_release_s: 0.1, exp_fast: false, gate: false }
    }
}

/// dBu to dBFS (the console is aligned so that -18 dBFS = 0 dBu).
const DBU_TO_DBFS: f32 = -18.0;
const COMP_KNEE: f32 = 6.0;
/// The expander/gate closes this far below where it opens.
const HYSTERESIS: f32 = 4.0;

/// Static compressor reduction (dB, positive) `over` dB past the threshold.
pub fn comp_curve(over: f32, ratio: f32) -> f32 {
    let slope = if ratio.is_infinite() { 1.0 } else { 1.0 - 1.0 / ratio.max(1.0) };
    if over <= -COMP_KNEE / 2.0 {
        0.0
    } else if over >= COMP_KNEE / 2.0 {
        over * slope
    } else {
        slope * (over + COMP_KNEE / 2.0).powi(2) / (2.0 * COMP_KNEE)
    }
}

/// Automatic makeup gain from ratio and threshold, keeping the level steady.
pub fn makeup(threshold_dbu: f32, ratio: f32) -> f32 {
    // The reduction a 0 dBu signal gets, half of it made up (more for very low thresholds)
    comp_curve(-threshold_dbu, ratio) * 0.6
}

/// The channel dynamics: one gain element shared by the compressor and the expander/gate.
pub struct Dynamics {
    sr: f32,
    pub settings: DynSettings,
    comp_env: f32,
    comp_gr: f32,
    crest_fast: f32,
    crest_slow: f32,
    exp_env: f32,
    exp_gr: f32,
    open: bool,
}

impl Dynamics {
    pub fn new(sample_rate: f32) -> Self {
        Self { sr: sample_rate, settings: DynSettings::default(), comp_env: 0.0, comp_gr: 0.0, crest_fast: 0.0, crest_slow: 0.0, exp_env: 0.0, exp_gr: 0.0, open: true }
    }

    pub fn reset(&mut self) {
        self.comp_env = 0.0;
        self.comp_gr = 0.0;
        self.crest_fast = 0.0;
        self.crest_slow = 0.0;
        self.exp_env = 0.0;
        self.exp_gr = 0.0;
        self.open = true;
    }

    /// Feeds the side chain peak (linear) and returns (compressor reduction, expander
    /// reduction, total gain in dB including makeup).
    #[inline]
    pub fn process(&mut self, peak: f32) -> (f32, f32, f32) {
        let s = self.settings;
        let sr = self.sr;

        // Compressor: program-dependent attack unless Fast. Sharp transients (a high crest
        // factor) get a quicker attack, sustained material a slower one
        let c = if peak > self.comp_env { coef(0.05, sr) } else { coef(10.0, sr) };
        self.comp_env += (peak - self.comp_env) * c;
        self.crest_fast += (peak - self.crest_fast) * coef(if peak > self.crest_fast { 0.5 } else { 20.0 }, sr);
        self.crest_slow += (peak - self.crest_slow) * coef(if peak > self.crest_slow { 30.0 } else { 300.0 }, sr);
        let crest = (self.crest_fast / (self.crest_slow + 1e-9)).clamp(1.0, 4.0);
        let attack_ms = if s.comp_fast { 1.0 } else { 30.0 / crest.powf(1.5) + 2.0 };
        let target = comp_curve(20.0 * (self.comp_env + 1e-9).log10() - DBU_TO_DBFS - s.comp_threshold, s.ratio);
        let c = if target > self.comp_gr { coef(attack_ms, sr) } else { coef(s.comp_release_s * 1000.0, sr) };
        self.comp_gr += (target - self.comp_gr) * c;

        // Expander/gate with hysteresis
        let c = if peak > self.exp_env { coef(0.1, sr) } else { coef(5.0, sr) };
        self.exp_env += (peak - self.exp_env) * c;
        let exp_level = 20.0 * (self.exp_env + 1e-9).log10() - DBU_TO_DBFS;
        let target = if s.exp_range <= 0.01 {
            0.0
        } else if s.gate {
            // Opens at the threshold, closes a few dB below it
            if self.open && exp_level < s.exp_threshold - HYSTERESIS {
                self.open = false;
            } else if !self.open && exp_level > s.exp_threshold {
                self.open = true;
            }
            if self.open { 0.0 } else { s.exp_range }
        } else {
            // 1:2 downward expansion below the threshold, down to the range
            ((s.exp_threshold - exp_level).max(0.0)).min(s.exp_range)
        };
        let attack = if s.exp_fast { 0.1 } else { 2.0 };
        let c = if target < self.exp_gr { coef(attack, sr) } else { coef(s.exp_release_s * 1000.0, sr) };
        self.exp_gr += (target - self.exp_gr) * c;

        let gain = makeup(s.comp_threshold, s.ratio) - self.comp_gr - self.exp_gr;
        (self.comp_gr, self.exp_gr, gain)
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Routing {
    pub split: bool,
    pub dyn_bypass: bool,
    /// Dynamics after the EQ.
    pub ch_out: bool,
    pub eq_bypass: bool,
    /// Filters and EQ into the dynamics side chain.
    pub dyn_sc: bool,
}

impl Default for Routing {
    fn default() -> Self {
        Self { split: false, dyn_bypass: false, ch_out: false, eq_bypass: false, dyn_sc: false }
    }
}

/// What the meters see for one frame.
#[derive(Debug, Clone, Copy, Default)]
pub struct StripFrame {
    pub out: [f32; 2],
    pub comp_gr: f32,
    pub exp_gr: f32,
}

/// The whole channel strip (up to two channels, one shared side chain).
pub struct ChannelStrip {
    sr: f32,
    eq_settings: EqSettings,
    filters: Sos,
    eq: Sos,
    filter_state: [[BiquadState; 6]; 2],
    eq_state: [[BiquadState; 6]; 2],
    sc_filter_state: [[BiquadState; 6]; 2],
    sc_eq_state: [[BiquadState; 6]; 2],
    pub dynamics: Dynamics,
    pub routing: Routing,
    pub analog: bool,
    color: [Color; 2],
    noise: u32,
}

impl ChannelStrip {
    pub fn new(sample_rate: f32) -> Self {
        let mut s = Self {
            sr: sample_rate,
            eq_settings: EqSettings::default(),
            filters: Sos::default(),
            eq: Sos::default(),
            filter_state: Default::default(),
            eq_state: Default::default(),
            sc_filter_state: Default::default(),
            sc_eq_state: Default::default(),
            dynamics: Dynamics::new(sample_rate),
            routing: Routing::default(),
            analog: true,
            color: Default::default(),
            noise: 0x4000_E0E0,
        };
        design(&s.eq_settings, sample_rate, &mut s.filters, &mut s.eq);
        s
    }

    pub fn reset(&mut self) {
        for st in [&mut self.filter_state, &mut self.eq_state, &mut self.sc_filter_state, &mut self.sc_eq_state] {
            st.iter_mut().flatten().for_each(BiquadState::reset);
        }
        self.dynamics.reset();
        self.color.iter_mut().for_each(Color::reset);
    }

    pub fn set_eq(&mut self, s: &EqSettings) {
        if *s != self.eq_settings {
            design(s, self.sr, &mut self.filters, &mut self.eq);
            self.eq_settings = *s;
        }
    }

    /// Response (dB) of filters plus EQ at `freq`.
    pub fn response_db(&self, freq: f32) -> f32 {
        let m = self.filters.magnitude(freq as f64, self.sr as f64) * self.eq.magnitude(freq as f64, self.sr as f64);
        20.0 * (m as f32).max(1e-6).log10()
    }

    #[inline]
    pub fn process(&mut self, x: [f32; 2], channels: usize) -> StripFrame {
        let r = self.routing;
        let eq_on = !r.eq_bypass;
        let mut a = x;
        // Split: filters ahead of everything
        if r.split && eq_on {
            for c in 0..channels {
                a[c] = self.filters.process(&mut self.filter_state[c], a[c] as f64) as f32;
            }
        }
        let eq_in_audio = eq_on && !r.dyn_sc;
        let run_eq = |strip: &mut Self, v: &mut [f32; 2]| {
            for c in 0..channels {
                let mut y = v[c] as f64;
                if !r.split {
                    y = strip.filters.process(&mut strip.filter_state[c], y);
                }
                v[c] = strip.eq.process(&mut strip.eq_state[c], y) as f32;
            }
        };
        if eq_in_audio && r.ch_out {
            run_eq(self, &mut a);
        }
        let mut comp_gr = 0.0;
        let mut exp_gr = 0.0;
        if !r.dyn_bypass {
            // Side chain: the dynamics input, or its filtered/EQ'd copy with Dyn S-C
            let mut sc = a;
            if eq_on && r.dyn_sc {
                for c in 0..channels {
                    let mut y = sc[c] as f64;
                    if !r.split {
                        y = self.filters.process(&mut self.sc_filter_state[c], y);
                    }
                    sc[c] = self.eq.process(&mut self.sc_eq_state[c], y) as f32;
                }
            }
            let peak = sc[0].abs().max(sc[channels - 1].abs());
            let (cg, eg, gain) = self.dynamics.process(peak);
            comp_gr = cg;
            exp_gr = eg;
            let g = crate::db_to_gain(gain);
            for v in a.iter_mut().take(channels) {
                *v *= g;
            }
        }
        if eq_in_audio && !r.ch_out {
            run_eq(self, &mut a);
        }
        if self.analog {
            self.noise ^= self.noise << 13;
            self.noise ^= self.noise >> 17;
            self.noise ^= self.noise << 5;
            let n = ((self.noise as f32 / u32::MAX as f32) * 2.0 - 1.0) * 2.0e-5;
            for c in 0..channels {
                a[c] = self.color[c].process(a[c], 0.01, 0.9) + n;
            }
        }
        if channels == 1 {
            a[1] = a[0];
        }
        StripFrame { out: a, comp_gr, exp_gr }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SR: f32 = 48_000.0;

    fn strip_response(eq: EqSettings, f: f32) -> f32 {
        let mut s = ChannelStrip::new(SR);
        s.set_eq(&eq);
        s.response_db(f)
    }

    #[test]
    fn eq_bands_and_ranges() {
        let flat = EqSettings::default();
        assert!(strip_response(flat, 1000.0).abs() < 0.01);
        // Shelves are limited to 16.5 dB, bells reach 18
        let shelf = EqSettings { lf: (18.0, 100.0, false), ..flat };
        assert!((strip_response(shelf, 20.0) - 16.5).abs() < 0.6);
        let bell = EqSettings { hf: (18.0, 8000.0, true), ..flat };
        assert!((strip_response(bell, 8000.0) - 18.0).abs() < 0.3);
        // Mid gain depends on Q
        assert!((mid_gain(18.0, 3.5) - 18.0).abs() < 1e-4);
        assert!((mid_gain(18.0, 0.1) - 15.0).abs() < 1e-4);
    }

    #[test]
    fn filters_and_their_slopes() {
        let hp = EqSettings { hpf: Some(100.0), ..EqSettings::default() };
        // 18 dB/oct: an octave below the corner is roughly 18 dB further down than the corner
        let at = strip_response(hp, 100.0);
        let below = strip_response(hp, 50.0);
        assert!((at + 3.0).abs() < 0.5, "{at}");
        assert!((at - below - 15.0).abs() < 4.0, "{at} {below}");
        let lp = EqSettings { lpf: Some(5000.0), ..EqSettings::default() };
        assert!((strip_response(lp, 5000.0) + 3.0).abs() < 0.5);
    }

    #[test]
    fn compressor_makes_up_gain_and_gate_has_hysteresis() {
        let mut d = Dynamics::new(SR);
        d.settings = DynSettings { ratio: 4.0, comp_threshold: -10.0, comp_fast: true, ..DynSettings::default() };
        // 0 dBu (-18 dBFS) sine: 10 dB over a 4:1 threshold
        let mut last = (0.0, 0.0, 0.0);
        for i in 0..48_000 {
            let x = 0.1259 * (i as f32 * 0.05).sin();
            last = d.process(x.abs());
        }
        assert!(last.0 > 5.0 && last.0 < 8.5, "{last:?}");
        assert!(last.2 > -last.0, "makeup applied");

        let mut g = Dynamics::new(SR);
        g.settings = DynSettings { exp_threshold: -20.0, exp_range: 40.0, gate: true, exp_fast: true, ..DynSettings::default() };
        let level = |db: f32| 10f32.powf((db - 18.0) / 20.0);
        let run = |g: &mut Dynamics, db: f32| {
            let mut r = 0.0;
            for _ in 0..24_000 {
                r = g.process(level(db)).1;
            }
            r
        };
        assert!(run(&mut g, -30.0) > 35.0, "closed below");
        assert!(run(&mut g, -22.0) > 35.0, "stays closed inside the hysteresis");
        assert!(run(&mut g, -15.0) < 1.0, "opens above");
        assert!(run(&mut g, -22.0) < 1.0, "stays open inside the hysteresis");
    }

    #[test]
    fn dyn_sc_keeps_the_eq_out_of_the_audio() {
        let mut s = ChannelStrip::new(SR);
        s.analog = false;
        s.set_eq(&EqSettings { hf: (12.0, 5000.0, false), ..EqSettings::default() });
        s.routing = Routing { dyn_sc: true, dyn_bypass: false, ..Routing::default() };
        // Dynamics at unity (ratio 1): the audio passes unchanged
        let mut err = 0.0f32;
        for i in 0..4800 {
            let x = 0.1 * (i as f32 * 1.3).sin();
            err = err.max((s.process([x, x], 1).out[0] - x).abs());
        }
        assert!(err < 1e-4, "{err}");
    }
}
