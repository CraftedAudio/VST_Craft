//! The delay's filters: up to six per bank, in the feedback path.
//!
//! Low pass, high pass and band pass come in ten analog-like styles that saturate and can
//! self-oscillate (plus Clean). Bell, shelf and notch filters are always clean EQ shapes. All
//! of them are state variable filters (topology-preserving transform), so they can be swept by
//! modulation every block without zipper noise or instability. The saturating styles clip the
//! filter's internal state, which bounds the resonance: turned all the way up, a filter rings
//! at a steady level instead of blowing up.

use num_complex::Complex32 as C;
use std::f32::consts::PI;

pub const MAX_FILTERS: usize = 6;
pub const MIN_FREQ: f32 = 20.0;
pub const MAX_FREQ: f32 = 20_000.0;
pub const MIN_Q: f32 = 0.1;
pub const MAX_Q: f32 = 18.0;
/// Filter pan moves the left and right (or mid and side) cutoffs this many octaves apart.
pub const PAN_OCTAVES: f32 = 2.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FilterType {
    LowPass,
    HighPass,
    BandPass,
    Bell,
    LowShelf,
    HighShelf,
    Notch,
}

impl FilterType {
    pub fn is_creative(self) -> bool {
        matches!(self, FilterType::LowPass | FilterType::HighPass | FilterType::BandPass)
    }

    pub fn has_gain(self) -> bool {
        matches!(self, FilterType::Bell | FilterType::LowShelf | FilterType::HighShelf)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Style {
    Clean,
    Smooth,
    Warm,
    Tube,
    Raw,
    Gentle,
    Ladder,
    Diode,
    Acid,
    Scream,
    Vintage,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Routing {
    Serial,
    Parallel,
    PerChannel,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FilterSettings {
    pub on: bool,
    pub ty: FilterType,
    pub style: Style,
    pub freq: f32,
    pub gain_db: f32,
    pub q: f32,
    /// dB/oct: 6, 12, 18, 24, 36 or 48 (band pass: 6, 12 or 24).
    pub slope: u8,
    /// -1..1
    pub pan: f32,
}

impl Default for FilterSettings {
    fn default() -> Self {
        Self { on: false, ty: FilterType::LowPass, style: Style::Smooth, freq: 1000.0, gain_db: 0.0, q: std::f32::consts::FRAC_1_SQRT_2, slope: 12, pan: 0.0 }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Sat {
    None,
    Tanh,
    Asym,
    Tube,
    Hard,
    Soft,
}

#[derive(Debug, Clone, Copy)]
struct StyleDef {
    drive: f32,
    input: Sat,
    state: Sat,
    /// Clip level of the state.
    level: f32,
    /// Smallest damping (Gentle never rings much).
    k_min: f32,
    /// Resonance multiplier.
    res: f32,
    ladder: bool,
}

impl Default for StyleDef {
    fn default() -> Self {
        style_def(Style::Clean)
    }
}

fn style_def(s: Style) -> StyleDef {
    let d = |drive, input, state, level, k_min, res, ladder| StyleDef { drive, input, state, level, k_min, res, ladder };
    match s {
        Style::Clean => d(1.0, Sat::None, Sat::None, 1.0, 0.0, 1.0, false),
        Style::Smooth => d(1.0, Sat::None, Sat::Tanh, 1.4, 0.0, 1.0, false),
        Style::Warm => d(1.6, Sat::Asym, Sat::Tanh, 1.1, 0.0, 0.9, false),
        Style::Tube => d(2.2, Sat::Tube, Sat::Tube, 1.0, 0.0, 1.0, false),
        Style::Raw => d(2.5, Sat::Hard, Sat::Hard, 0.9, 0.0, 1.1, false),
        Style::Gentle => d(0.8, Sat::Soft, Sat::Soft, 1.6, 0.45, 0.8, false),
        Style::Ladder => d(1.2, Sat::Tanh, Sat::Tanh, 1.0, 0.0, 1.0, true),
        Style::Diode => d(1.5, Sat::Asym, Sat::Asym, 1.0, 0.0, 0.9, true),
        Style::Acid => d(2.0, Sat::Tanh, Sat::Hard, 1.0, 0.0, 1.35, true),
        Style::Scream => d(3.0, Sat::Hard, Sat::Hard, 0.6, 0.0, 1.4, false),
        Style::Vintage => d(1.3, Sat::Tanh, Sat::Soft, 1.2, 0.0, 0.95, false),
    }
}

#[inline]
fn tanh(x: f32) -> f32 {
    let x = x.clamp(-3.0, 3.0);
    x * (27.0 + x * x) / (27.0 + 9.0 * x * x)
}

#[inline]
fn sat(kind: Sat, x: f32, level: f32) -> f32 {
    match kind {
        Sat::None => x,
        Sat::Tanh => level * tanh(x / level),
        Sat::Asym => {
            let y = x / level;
            level * tanh(y + 0.18 * y * y)
        }
        Sat::Tube => {
            let y = x / level;
            level * if y >= 0.0 { tanh(y) } else { tanh(0.7 * y) / 0.7 }
        }
        Sat::Hard => x.clamp(-level, level),
        Sat::Soft => {
            let y = x / level;
            level * y / (1.0 + y.abs())
        }
    }
}

/// Butterworth section Qs for 2, 3 (one first-order section plus one second-order), 4, 6 and 8
/// poles.
fn stage_qs(poles: usize) -> &'static [f32] {
    match poles {
        2 => &[std::f32::consts::FRAC_1_SQRT_2],
        3 => &[1.0],
        4 => &[0.541, 1.307],
        6 => &[0.518, 0.707, 1.932],
        8 => &[0.510, 0.601, 0.900, 2.563],
        _ => &[],
    }
}

fn poles(slope: u8) -> usize {
    match slope {
        0..=6 => 1,
        7..=12 => 2,
        13..=18 => 3,
        19..=24 => 4,
        25..=36 => 6,
        _ => 8,
    }
}

/// One channel's coefficients for one filter (computed per block).
#[derive(Debug, Clone, Copy, Default)]
pub struct Coefs {
    kind: u8,
    g: f32,
    /// Second-order stages: damping per stage.
    k: [f32; 4],
    n2: usize,
    /// A first-order stage in front.
    first: bool,
    g1: f32,
    // EQ mix (bell, shelves, notch)
    m0: f32,
    m1: f32,
    m2: f32,
    ladder_k: f32,
    ladder_stages: usize,
    comp: f32,
    def: StyleDef,
}

const K_LP: u8 = 0;
const K_HP: u8 = 1;
const K_BP: u8 = 2;
const K_EQ: u8 = 3;

impl Coefs {
    pub fn new(f: &FilterSettings, freq: f32, sample_rate: f32) -> Self {
        let freq = freq.clamp(MIN_FREQ, (sample_rate * 0.47).min(MAX_FREQ * 1.2));
        let w = (PI * freq / sample_rate).tan();
        let mut c = Coefs { g: w, comp: 1.0, ..Default::default() };
        let q = f.q.clamp(MIN_Q, MAX_Q);
        let def = style_def(if f.ty.is_creative() { f.style } else { Style::Clean });
        c.def = def;
        match f.ty {
            FilterType::LowPass | FilterType::HighPass => {
                c.kind = if f.ty == FilterType::LowPass { K_LP } else { K_HP };
                let n = poles(f.slope);
                if def.ladder && f.ty == FilterType::LowPass {
                    // Ladder: one-pole stages around a resonance loop
                    c.ladder_stages = n.min(4);
                    let res = ((q / std::f32::consts::FRAC_1_SQRT_2).ln() / (MAX_Q / std::f32::consts::FRAC_1_SQRT_2).ln()).clamp(0.0, 1.0);
                    c.ladder_k = res * 4.15 * def.res;
                    c.comp = 1.0 + 0.5 * c.ladder_k;
                    // Steeper than 24 dB: Butterworth sections after the ladder
                    if n > 4 {
                        let extra = stage_qs(n - 4);
                        for (k, &sq) in extra.iter().enumerate() {
                            c.k[k] = 1.0 / sq;
                        }
                        c.n2 = extra.len();
                    }
                    c.g1 = w / (1.0 + w);
                    return c;
                }
                c.first = n % 2 == 1;
                c.g1 = w / (1.0 + w);
                let qs = stage_qs(if n == 1 { 0 } else { n });
                let scale = q / std::f32::consts::FRAC_1_SQRT_2 * def.res;
                for (k, &sq) in qs.iter().enumerate() {
                    // Resonance on the last (sharpest) section
                    let sq = if k + 1 == qs.len() { sq * scale.max(0.2) } else { sq };
                    c.k[k] = (1.0 / sq).max(def.k_min);
                }
                c.n2 = qs.len();
            }
            FilterType::BandPass => {
                c.kind = K_BP;
                let n = match f.slope {
                    0..=6 => 1,
                    7..=12 => 2,
                    _ => 4,
                };
                for k in 0..n {
                    let sq = if k == 0 { q * def.res } else { q.max(0.5) };
                    c.k[k] = (1.0 / sq).max(def.k_min);
                }
                c.n2 = n;
            }
            FilterType::Bell | FilterType::LowShelf | FilterType::HighShelf | FilterType::Notch => {
                c.kind = K_EQ;
                c.n2 = 1;
                let a = 10f32.powf(f.gain_db / 40.0);
                let k = 1.0 / q;
                match f.ty {
                    FilterType::Bell => {
                        c.k[0] = k / a;
                        (c.m0, c.m1, c.m2) = (1.0, k * (a * a - 1.0) / a, 0.0);
                    }
                    FilterType::LowShelf => {
                        c.g = w / a.sqrt();
                        c.k[0] = k;
                        (c.m0, c.m1, c.m2) = (1.0, k * (a - 1.0), a * a - 1.0);
                    }
                    FilterType::HighShelf => {
                        c.g = w * a.sqrt();
                        c.k[0] = k;
                        (c.m0, c.m1, c.m2) = (a * a, k * (1.0 - a) * a, 1.0 - a * a);
                    }
                    _ => {
                        c.k[0] = k;
                        (c.m0, c.m1, c.m2) = (1.0, -k, 0.0);
                    }
                }
            }
        }
        c
    }

    /// The small-signal response at `hz` (exact for the linear filter).
    pub fn response(&self, hz: f32, sample_rate: f32) -> C {
        let t = (PI * hz.min(sample_rate * 0.499) / sample_rate).tan();
        let one = C::new(1.0, 0.0);
        let section = |g: f32, k: f32| {
            let s = C::new(0.0, t / g);
            let d = s * s + s * k + one;
            (one / d, s / d, s * s / d)
        };
        match self.kind {
            K_EQ => {
                let (lp, bp, _) = section(self.g, self.k[0]);
                one * self.m0 + bp * self.m1 + lp * self.m2
            }
            K_BP => {
                let mut h = one;
                for k in &self.k[..self.n2] {
                    let (_, bp, _) = section(self.g, *k);
                    h *= bp * *k;
                }
                h
            }
            _ => {
                let mut h = one;
                let s = C::new(0.0, t / self.g);
                if self.ladder_stages > 0 {
                    let g1 = one / (s + one);
                    let gn = (0..self.ladder_stages).fold(one, |acc, _| acc * g1);
                    let g4 = g1 * g1 * g1 * g1;
                    h *= gn * self.comp / (one + g4 * self.ladder_k);
                } else if self.first {
                    h *= if self.kind == K_LP { one / (s + one) } else { s / (s + one) };
                }
                for k in &self.k[..self.n2] {
                    let (lp, _, hp) = section(self.g, *k);
                    h *= if self.kind == K_HP { hp } else { lp };
                }
                h
            }
        }
    }
}

#[derive(Debug, Clone, Copy, Default)]
struct State {
    s: [[f32; 2]; 4],
    one: f32,
    ladder: [f32; 4],
    y4: f32,
}

#[inline]
fn svf_step(st: &mut [f32; 2], x: f32, g: f32, k: f32, state_sat: Sat, level: f32) -> (f32, f32, f32) {
    let a1 = 1.0 / (1.0 + g * (g + k));
    let a2 = g * a1;
    let a3 = g * a2;
    let (ic1, ic2) = (st[0], st[1]);
    let v3 = x - ic2;
    let v1 = a1 * ic1 + a2 * v3;
    let v2 = ic2 + a2 * ic1 + a3 * v3;
    st[0] = sat(state_sat, 2.0 * v1 - ic1, level);
    st[1] = 2.0 * v2 - ic2;
    (v2, v1, x - k * v1 - v2)
}

#[inline]
fn one_pole(s: &mut f32, x: f32, g1: f32) -> f32 {
    let v = (x - *s) * g1;
    let y = v + *s;
    *s = y + v;
    y
}

impl State {
    #[inline]
    fn process(&mut self, c: &Coefs, x: f32) -> f32 {
        let def = c.def;
        match c.kind {
            K_EQ => {
                let (lp, bp, _) = svf_step(&mut self.s[0], x, c.g, c.k[0], Sat::None, 1.0);
                c.m0 * x + c.m1 * bp + c.m2 * lp
            }
            K_BP => {
                let drive = def.drive;
                let mut y = sat(def.input, x * drive, def.level) / drive;
                for (k, st) in self.s.iter_mut().enumerate().take(c.n2) {
                    let (_, bp, _) = svf_step(st, y, c.g, c.k[k], def.state, def.level);
                    y = bp * c.k[k];
                }
                y
            }
            _ => {
                let drive = def.drive;
                let mut y;
                if c.ladder_stages > 0 {
                    // The resonance loop runs on the last output (one sample late)
                    let u = sat(def.input, (x * c.comp - c.ladder_k * self.y4) * drive, def.level) / drive;
                    y = u;
                    let mut outs = [0.0f32; 4];
                    for (k, s) in self.ladder.iter_mut().enumerate() {
                        y = one_pole(s, y, c.g1);
                        if def.state != Sat::None {
                            y = sat(def.state, y * 1.1, def.level) / 1.1;
                        }
                        outs[k] = y;
                    }
                    self.y4 = outs[3];
                    // Fewer stages: read the output earlier in the chain (the loop stays 4-pole)
                    y = outs[c.ladder_stages.clamp(1, 4) - 1];
                    for k in 0..c.n2 {
                        y = svf_step(&mut self.s[k], y, c.g, c.k[k], Sat::None, 1.0).0;
                    }
                    return y;
                }
                y = sat(def.input, x * drive, def.level) / drive;
                if c.first {
                    let lp = one_pole(&mut self.one, y, c.g1);
                    y = if c.kind == K_LP { lp } else { y - lp };
                }
                for k in 0..c.n2 {
                    let (lp, _, hp) = svf_step(&mut self.s[k], y, c.g, c.k[k], def.state, def.level);
                    y = if c.kind == K_LP { lp } else { hp };
                }
                y
            }
        }
    }
}

/// A bank of filters for two channels.
pub struct FilterBank {
    pub settings: [FilterSettings; MAX_FILTERS],
    pub routing: Routing,
    coefs: [[Coefs; 2]; MAX_FILTERS],
    states: [[State; 2]; MAX_FILTERS],
    sample_rate: f32,
    // Auto-mute of self-oscillation
    pub auto_mute: bool,
    quiet: f32,
    mute: f32,
}

impl FilterBank {
    pub fn new(sample_rate: f32) -> Self {
        Self {
            settings: [FilterSettings::default(); MAX_FILTERS],
            routing: Routing::Serial,
            coefs: [[Coefs::default(); 2]; MAX_FILTERS],
            states: [[State::default(); 2]; MAX_FILTERS],
            sample_rate,
            auto_mute: true,
            quiet: 0.0,
            mute: 1.0,
        }
    }

    pub fn reset(&mut self) {
        self.states = [[State::default(); 2]; MAX_FILTERS];
        self.quiet = 0.0;
        self.mute = 1.0;
    }

    /// The cutoff of each channel after panning.
    pub fn channel_freqs(f: &FilterSettings) -> [f32; 2] {
        let spread = 2f32.powf(f.pan.clamp(-1.0, 1.0) * PAN_OCTAVES * 0.5);
        [f.freq / spread, f.freq * spread]
    }

    /// Recomputes the coefficients (once per block).
    pub fn update(&mut self, settings: &[FilterSettings; MAX_FILTERS], routing: Routing) {
        for (i, f) in settings.iter().enumerate() {
            let old = self.settings[i];
            if f.on && (old.ty != f.ty || (old.style.is_ladder() != f.style.is_ladder()) || !old.on) {
                self.states[i] = [State::default(); 2];
            }
            if f.on {
                let fr = Self::channel_freqs(f);
                for (coefs, freq) in self.coefs[i].iter_mut().zip(fr) {
                    *coefs = Coefs::new(f, freq, self.sample_rate);
                }
            }
        }
        self.settings = *settings;
        self.routing = routing;
    }

    pub fn is_active(&self) -> bool {
        self.settings.iter().any(|f| f.on)
    }

    #[inline]
    fn run(&mut self, i: usize, ch: usize, x: f32) -> f32 {
        let y = self.states[i][ch].process(&self.coefs[i][ch], x);
        // Guard against anything pathological
        if y.is_finite() {
            y
        } else {
            self.states[i][ch] = State::default();
            0.0
        }
    }

    #[inline]
    pub fn process(&mut self, x: [f32; 2]) -> [f32; 2] {
        if !self.is_active() {
            return x;
        }
        let mut out = x;
        match self.routing {
            Routing::Serial => {
                for i in 0..MAX_FILTERS {
                    if self.settings[i].on {
                        for (ch, v) in out.iter_mut().enumerate() {
                            *v = self.run(i, ch, *v);
                        }
                    }
                }
            }
            Routing::Parallel => {
                out = [0.0; 2];
                for i in 0..MAX_FILTERS {
                    if self.settings[i].on {
                        for (ch, v) in out.iter_mut().enumerate() {
                            *v += self.run(i, ch, x[ch]);
                        }
                    }
                }
            }
            Routing::PerChannel => {
                for i in 0..MAX_FILTERS {
                    if self.settings[i].on {
                        let ch = i % 2;
                        out[ch] = self.run(i, ch, out[ch]);
                    }
                }
            }
        }
        if self.auto_mute {
            // Silence going in for 200 ms: fade out whatever keeps ringing, then reset
            let level = x[0].abs().max(x[1].abs());
            if level < 1e-5 {
                self.quiet += 1.0 / self.sample_rate;
            } else {
                self.quiet = 0.0;
            }
            let target = if self.quiet > 0.2 { 0.0 } else { 1.0 };
            let step = if target > self.mute { 1.0 / (0.005 * self.sample_rate) } else { 1.0 / (0.05 * self.sample_rate) };
            self.mute += (target - self.mute).clamp(-step, step);
            if self.mute <= 0.0 && self.quiet > 0.3 {
                self.states = [[State::default(); 2]; MAX_FILTERS];
            }
            out[0] *= self.mute;
            out[1] *= self.mute;
        } else {
            self.mute = 1.0;
        }
        out
    }

    /// The combined small-signal response of each channel at `hz` for `settings`.
    pub fn response(settings: &[FilterSettings; MAX_FILTERS], routing: Routing, hz: f32, sample_rate: f32) -> [f32; 2] {
        let one = C::new(1.0, 0.0);
        let mut h = [one; 2];
        let active: Vec<(usize, &FilterSettings)> = settings.iter().enumerate().filter(|(_, f)| f.on).collect();
        if active.is_empty() {
            return [1.0, 1.0];
        }
        if routing == Routing::Parallel {
            h = [C::new(0.0, 0.0); 2];
        }
        for (i, f) in active {
            let fr = Self::channel_freqs(f);
            for ch in 0..2 {
                if routing == Routing::PerChannel && i % 2 != ch {
                    continue;
                }
                let r = Coefs::new(f, fr[ch], sample_rate).response(hz, sample_rate);
                if routing == Routing::Parallel {
                    h[ch] += r;
                } else {
                    h[ch] *= r;
                }
            }
        }
        [h[0].norm(), h[1].norm()]
    }

    /// The response of one filter (both channels averaged), for its own curve.
    pub fn single_response(f: &FilterSettings, hz: f32, sample_rate: f32) -> f32 {
        let fr = Self::channel_freqs(f);
        let a = Coefs::new(f, fr[0], sample_rate).response(hz, sample_rate).norm();
        let b = Coefs::new(f, fr[1], sample_rate).response(hz, sample_rate).norm();
        0.5 * (a + b)
    }
}

impl Style {
    pub fn is_ladder(self) -> bool {
        style_def(self).ladder
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SR: f32 = 48_000.0;

    fn gain(f: FilterSettings, hz: f32) -> f32 {
        let mut b = FilterBank::new(SR);
        b.auto_mute = false;
        let mut s = [FilterSettings::default(); MAX_FILTERS];
        s[0] = f;
        b.update(&s, Routing::Serial);
        let mut peak = 0.0f32;
        let amp = 0.05;
        for n in 0..(SR as usize) {
            let x = amp * (2.0 * PI * hz * n as f32 / SR).sin();
            let y = b.process([x, x])[0];
            if n > SR as usize / 2 {
                peak = peak.max(y.abs());
            }
        }
        peak / amp
    }

    fn db(x: f32) -> f32 {
        20.0 * x.log10()
    }

    #[test]
    fn processing_matches_the_displayed_response() {
        let cases = [
            FilterSettings { on: true, ty: FilterType::LowPass, style: Style::Clean, freq: 1000.0, slope: 24, ..Default::default() },
            FilterSettings { on: true, ty: FilterType::HighPass, style: Style::Smooth, freq: 500.0, slope: 18, ..Default::default() },
            FilterSettings { on: true, ty: FilterType::BandPass, style: Style::Clean, freq: 2000.0, q: 2.0, slope: 12, ..Default::default() },
            FilterSettings { on: true, ty: FilterType::Bell, freq: 1500.0, gain_db: 9.0, q: 1.5, ..Default::default() },
            FilterSettings { on: true, ty: FilterType::LowShelf, freq: 300.0, gain_db: -6.0, ..Default::default() },
            FilterSettings { on: true, ty: FilterType::HighShelf, freq: 4000.0, gain_db: 6.0, ..Default::default() },
            FilterSettings { on: true, ty: FilterType::LowPass, style: Style::Ladder, freq: 1200.0, slope: 24, ..Default::default() },
        ];
        for f in cases {
            for hz in [200.0, 1000.0, 3000.0] {
                let measured = db(gain(f, hz));
                let mut s = [FilterSettings::default(); MAX_FILTERS];
                s[0] = f;
                let shown = db(FilterBank::response(&s, Routing::Serial, hz, SR)[0]);
                let tol = if f.style.is_ladder() { 1.5 } else { 0.4 };
                assert!((measured - shown).abs() < tol || shown < -40.0, "{:?} at {hz}: measured {measured:.2} shown {shown:.2}", f.ty);
            }
        }
    }

    #[test]
    fn resonance_rings_but_stays_bounded() {
        for style in [Style::Smooth, Style::Raw, Style::Tube, Style::Ladder, Style::Acid, Style::Scream] {
            let mut b = FilterBank::new(SR);
            b.auto_mute = false;
            let mut s = [FilterSettings::default(); MAX_FILTERS];
            s[0] = FilterSettings { on: true, ty: FilterType::LowPass, style, freq: 800.0, q: MAX_Q, slope: 24, ..Default::default() };
            b.update(&s, Routing::Serial);
            let mut peak = 0.0f32;
            for n in 0..48_000 {
                let x = if n < 64 { 0.8 } else { 0.0 };
                let y = b.process([x, x])[0];
                assert!(y.is_finite());
                peak = peak.max(y.abs());
            }
            assert!(peak < 8.0, "{style:?} peaked at {peak}");
        }
    }

    #[test]
    fn auto_mute_silences_self_oscillation() {
        let mut b = FilterBank::new(SR);
        let mut s = [FilterSettings::default(); MAX_FILTERS];
        s[0] = FilterSettings { on: true, ty: FilterType::LowPass, style: Style::Raw, freq: 600.0, q: MAX_Q, slope: 12, ..Default::default() };
        b.update(&s, Routing::Serial);
        for n in 0..48_000 {
            let x = if n < 200 { 0.5 } else { 0.0 };
            b.process([x, x]);
        }
        let tail: f32 = (0..4800).map(|_| b.process([0.0, 0.0])[0].abs()).fold(0.0, f32::max);
        assert!(tail < 1e-6, "{tail}");
    }

    #[test]
    fn per_channel_routing_splits_odd_and_even() {
        let mut s = [FilterSettings::default(); MAX_FILTERS];
        s[0] = FilterSettings { on: true, ty: FilterType::LowPass, style: Style::Clean, freq: 200.0, slope: 24, ..Default::default() };
        s[1] = FilterSettings { on: true, ty: FilterType::HighPass, style: Style::Clean, freq: 5000.0, slope: 24, ..Default::default() };
        let low = FilterBank::response(&s, Routing::PerChannel, 100.0, SR);
        let high = FilterBank::response(&s, Routing::PerChannel, 12_000.0, SR);
        assert!(db(low[0]).abs() < 0.5 && db(high[0]) < -60.0, "left is low passed");
        assert!(db(high[1]).abs() < 0.5 && db(low[1]) < -60.0, "right is high passed");
    }
}
