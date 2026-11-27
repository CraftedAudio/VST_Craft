//! The Equalizer module: eight bands per channel set.
//!
//! **Analog** mode runs minimum-phase IIR filters (bilinear designs of analog prototypes).
//! **Digital** mode builds one long FIR from the combined response: zero phase (linear phase
//! overall) by default, with each band's own minimum-phase response blended in by its Phase
//! control. Digital mode evaluates the analog prototypes on an oversampled grid, so curves keep
//! their shape all the way to Nyquist, and it adds the Surgical shapes, which are defined
//! directly by their magnitude.

use crate::channels::{ChannelMode, Router};
use crate::fir::{FirDesigner, PartitionedFir};
use crate::stft::Stft;
use crate::util::{soft_clip, MAX_BLOCK};
use craft_dsp::filter::shelf::{prewarp, push_high_shelf};
use craft_dsp::filter::{design_band, elliptic, BandDesign, BiquadState, Shape, Sos, MAX_SECTIONS};
use num_complex::Complex64;
use realfft::num_complex::Complex32;
use std::f64::consts::PI;

pub const EQ_BANDS: usize = 8;
pub const MAX_GAIN: f32 = 15.0;
pub const MIN_GAIN: f32 = -30.0;
/// Analog-mode parameter changes glide over this time.
const GLIDE_MS: f32 = 25.0;
/// Sub-block for analog coefficient updates.
const SUB: usize = 32;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum EqShape {
    #[default]
    Bell,
    ProportionalQ,
    BandShelf,
    LowShelf,
    LowShelfGentle,
    LowShelfVintage,
    LowShelfResonant,
    HighShelf,
    HighShelfGentle,
    HighShelfVintage,
    HighShelfResonant,
    LowCut,
    LowCutResonant,
    LowCutBrickwall,
    HighCut,
    HighCutResonant,
    HighCutBrickwall,
    SurgicalBell,
    SurgicalLowShelf,
    SurgicalHighShelf,
    SurgicalLowCut,
    SurgicalHighCut,
}

impl EqShape {
    pub fn has_gain(self) -> bool {
        !self.is_cut()
    }

    pub fn is_cut(self) -> bool {
        use EqShape::*;
        matches!(self, LowCut | LowCutResonant | LowCutBrickwall | HighCut | HighCutResonant | HighCutBrickwall | SurgicalLowCut | SurgicalHighCut)
    }

    /// Whether the Q control does anything (the flat cuts use Slope instead).
    pub fn has_q(self) -> bool {
        use EqShape::*;
        !matches!(self, LowShelfGentle | HighShelfGentle | LowCutBrickwall | HighCutBrickwall | LowCut | HighCut)
    }

    pub fn has_slope(self) -> bool {
        matches!(self, EqShape::LowCut | EqShape::HighCut)
    }

    pub fn is_surgical(self) -> bool {
        use EqShape::*;
        matches!(self, SurgicalBell | SurgicalLowShelf | SurgicalHighShelf | SurgicalLowCut | SurgicalHighCut)
    }

    /// What a Surgical shape becomes in Analog mode.
    pub fn analog(self) -> Self {
        use EqShape::*;
        match self {
            SurgicalBell => Bell,
            SurgicalLowShelf => LowShelf,
            SurgicalHighShelf => HighShelf,
            SurgicalLowCut => LowCutBrickwall,
            SurgicalHighCut => HighCutBrickwall,
            s => s,
        }
    }

    pub fn is_low(self) -> bool {
        use EqShape::*;
        matches!(self, LowShelf | LowShelfGentle | LowShelfVintage | LowShelfResonant | LowCut | LowCutResonant | LowCutBrickwall | SurgicalLowShelf | SurgicalLowCut)
    }

    pub fn is_high(self) -> bool {
        use EqShape::*;
        matches!(self, HighShelf | HighShelfGentle | HighShelfVintage | HighShelfResonant | HighCut | HighCutResonant | HighCutBrickwall | SurgicalHighShelf | SurgicalHighCut)
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct EqBand {
    pub on: bool,
    pub shape: EqShape,
    pub freq: f32,
    pub gain: f32,
    pub q: f32,
    /// dB/oct, for the flat cuts.
    pub slope: f32,
    /// 0 = linear phase, 1 = minimum phase (Digital mode only).
    pub phase: f32,
}

impl Default for EqBand {
    fn default() -> Self {
        Self { on: false, shape: EqShape::Bell, freq: 1000.0, gain: 0.0, q: 0.71, slope: 12.0, phase: 0.0 }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct EqSettings {
    pub mode: ChannelMode,
    pub digital: bool,
    /// Gain scale, 0..2.
    pub amount: f32,
    pub lanes: [[EqBand; EQ_BANDS]; 2],
    pub lane_on: [bool; 2],
    pub solo_lane: Option<usize>,
    /// Audition one region: band-pass at (frequency, Q).
    pub solo: Option<(f32, f32)>,
    /// Saturate instead of clipping when boosts push past full scale.
    pub soft_saturation: bool,
}

impl Default for EqSettings {
    fn default() -> Self {
        Self {
            mode: ChannelMode::Stereo,
            digital: false,
            amount: 1.0,
            lanes: [[EqBand::default(); EQ_BANDS]; 2],
            lane_on: [true; 2],
            solo_lane: None,
            solo: None,
            soft_saturation: false,
        }
    }
}

/// The gain a band really applies after the Amount scaling.
pub fn scaled_gain(b: &EqBand, amount: f32) -> f32 {
    (b.gain * amount).clamp(MIN_GAIN, MAX_GAIN)
}

fn push_design(out: &mut Sos, shape: Shape, freq: f64, gain: f64, q: f64, slope: f64, sr: f64) {
    let mut s = Sos::identity();
    design_band(&BandDesign { shape, freq, gain_db: gain, q, slope_db: slope }, sr, &mut s);
    for b in s.sections() {
        out.push(*b);
    }
}

/// Proportional Q: the bell tightens as the gain grows.
pub fn proportional_q(q: f32, gain: f32) -> f32 {
    q * 2f32.powf(gain.abs() / 12.0)
}

/// Width of a band shelf's plateau in octaves.
fn band_shelf_octaves(q: f32) -> f32 {
    (2.0 / q.max(0.05)).clamp(0.3, 8.0)
}

/// Analog design of one band (a Surgical shape uses its analog stand-in).
pub fn design(b: &EqBand, amount: f32, sr: f64, out: &mut Sos) {
    out.clear();
    if !b.on {
        return;
    }
    let shape = b.shape.analog();
    let g = scaled_gain(b, amount) as f64;
    let f = (b.freq as f64).clamp(10.0, sr * 0.49);
    let q = b.q.clamp(0.05, 40.0) as f64;
    // Shelf Q is relative to Butterworth (0.707 is the plain shelf)
    let shelf_q = (q / std::f64::consts::FRAC_1_SQRT_2).clamp(0.3, 3.0);
    use EqShape::*;
    match shape {
        Bell => push_design(out, Shape::Bell, f, g, q, 12.0, sr),
        ProportionalQ => push_design(out, Shape::Bell, f, g, proportional_q(q as f32, g as f32) as f64, 12.0, sr),
        BandShelf => {
            if g.abs() < 1e-4 {
                return;
            }
            let half = band_shelf_octaves(q as f32) as f64 / 2.0;
            let lo = f / 2f64.powf(half);
            let hi = f * 2f64.powf(half);
            let lin = 10f64.powf(g / 20.0);
            push_high_shelf(out, prewarp(lo, sr), 2, lin);
            if hi < sr * 0.49 {
                push_high_shelf(out, prewarp(hi, sr), 2, 1.0 / lin);
            }
        }
        LowShelf => push_design(out, Shape::LowShelf, f, g, shelf_q, 12.0, sr),
        HighShelf => push_design(out, Shape::HighShelf, f, g, shelf_q, 12.0, sr),
        LowShelfGentle => push_design(out, Shape::LowShelf, f, g, 1.0, 6.0, sr),
        HighShelfGentle => push_design(out, Shape::HighShelf, f, g, 1.0, 6.0, sr),
        LowShelfVintage => {
            push_design(out, Shape::LowShelf, f, g, 1.0, 12.0, sr);
            // The dip just above a boost (or bump above a cut), Q shaping its width
            push_design(out, Shape::Bell, (f * 2.2).min(sr * 0.45), -0.38 * g, 0.6 * q.max(0.3), 12.0, sr);
        }
        HighShelfVintage => {
            push_design(out, Shape::HighShelf, f, g, 1.0, 12.0, sr);
            push_design(out, Shape::Bell, f / 2.2, -0.38 * g, 0.6 * q.max(0.3), 12.0, sr);
        }
        LowShelfResonant => push_design(out, Shape::LowShelf, f, g, 1.0 + 2.0 * q.min(5.0), 12.0, sr),
        HighShelfResonant => push_design(out, Shape::HighShelf, f, g, 1.0 + 2.0 * q.min(5.0), 12.0, sr),
        LowCut => push_design(out, Shape::LowCut, f, 0.0, 1.0, b.slope.clamp(6.0, 48.0) as f64, sr),
        HighCut => {
            if f < sr * 0.48 {
                push_design(out, Shape::HighCut, f, 0.0, 1.0, b.slope.clamp(6.0, 48.0) as f64, sr)
            }
        }
        LowCutResonant => push_design(out, Shape::LowCut, f, 0.0, shelf_q.max(1.0), 12.0, sr),
        HighCutResonant => {
            if f < sr * 0.48 {
                push_design(out, Shape::HighCut, f, 0.0, shelf_q.max(1.0), 12.0, sr)
            }
        }
        LowCutBrickwall => elliptic::design(8, 0.1, 80.0, f, true, sr, out),
        HighCutBrickwall => {
            if f < sr * 0.48 {
                elliptic::design(8, 0.1, 80.0, f, false, sr, out)
            }
        }
        SurgicalBell | SurgicalLowShelf | SurgicalHighShelf | SurgicalLowCut | SurgicalHighCut => {}
    }
}

/// Raised-cosine step from 0 (well below `f0`) to 1 (well above), `width` octaves wide.
fn step(f: f64, f0: f64, width: f64) -> f64 {
    let t = ((f.max(1e-3) / f0).log2() / width.max(0.01)).clamp(-0.5, 0.5);
    0.5 + 0.5 * (PI * t).sin()
}

/// Magnitude (linear) of a Surgical band at `f`.
pub fn surgical_magnitude(b: &EqBand, amount: f32, f: f64) -> f64 {
    let g = scaled_gain(b, amount) as f64;
    let f0 = b.freq as f64;
    let q = b.q.clamp(0.05, 40.0) as f64;
    let db = |d: f64| 10f64.powf(d / 20.0);
    match b.shape {
        EqShape::SurgicalBell => {
            let sigma = 0.6 / q;
            let x = (f.max(1e-3) / f0).log2() / sigma;
            db(g * (-0.5 * x * x).exp())
        }
        EqShape::SurgicalLowShelf => db(g * (1.0 - step(f, f0, 1.0 / q))),
        EqShape::SurgicalHighShelf => db(g * step(f, f0, 1.0 / q)),
        EqShape::SurgicalLowCut => step(f, f0, 0.25 / q).max(1e-6),
        EqShape::SurgicalHighCut => (1.0 - step(f, f0, 0.25 / q)).max(1e-6),
        _ => 1.0,
    }
}

/// Oversampling factor of the design grid for Digital mode (keeps curves unwarped).
const DIGITAL_DESIGN_OVERSAMPLE: f64 = 16.0;

/// The complex response of one band at `f` as Digital mode realizes it: the band's own
/// (minimum-phase) response with its phase scaled by the Phase control.
pub fn digital_response(b: &EqBand, amount: f32, sr: f64, f: f64, sos: &Sos) -> Complex64 {
    if b.shape.is_surgical() {
        return Complex64::new(surgical_magnitude(b, amount, f), 0.0);
    }
    let r = sos.response_at(2.0 * PI * f / (sr * DIGITAL_DESIGN_OVERSAMPLE));
    let mag = r.norm();
    let ph = r.arg() * b.phase.clamp(0.0, 1.0) as f64;
    Complex64::from_polar(mag, ph)
}

/// Response of a whole band set at `f` for display.
pub fn curve_db(bands: &[EqBand], amount: f32, digital: bool, sr: f64, f: f64) -> f32 {
    let mut total = 0.0f64;
    let mut sos = Sos::identity();
    for b in bands.iter().filter(|b| b.on) {
        let m = if digital {
            if b.shape.is_surgical() {
                surgical_magnitude(b, amount, f)
            } else {
                design(b, amount, sr * DIGITAL_DESIGN_OVERSAMPLE, &mut sos);
                sos.magnitude(f, sr * DIGITAL_DESIGN_OVERSAMPLE)
            }
        } else {
            design(b, amount, sr, &mut sos);
            sos.magnitude(f, sr)
        };
        total += 20.0 * m.max(1e-9).log10();
    }
    total as f32
}

/// Smoothed band values in Analog mode.
#[derive(Clone, Copy)]
struct Glide {
    band: EqBand,
    designed: Option<(EqBand, u32)>,
    sos: Sos,
    state: [[BiquadState; MAX_SECTIONS]; 2],
}

impl Default for Glide {
    fn default() -> Self {
        Self { band: EqBand::default(), designed: None, sos: Sos::identity(), state: [[BiquadState::default(); MAX_SECTIONS]; 2] }
    }
}

struct Lane {
    bands: [Glide; EQ_BANDS],
    fir: PartitionedFir,
    /// What the FIR was designed from.
    fir_design: Option<([EqBand; EQ_BANDS], u32)>,
}

pub struct Equalizer {
    sr: f32,
    settings: EqSettings,
    router: Router,
    lanes: [Lane; 2],
    designer: FirDesigner,
    band_spec: Vec<Complex32>,
    min_phase: FirDesigner,
    ir: Vec<f32>,
    fir_len: usize,
    /// Samples until the next FIR redesign is allowed.
    redesign_wait: usize,
    solo: Option<(f32, f32)>,
    solo_sos: Sos,
    solo_state: [[BiquadState; MAX_SECTIONS]; 2],
    glide_coef: f32,
    was_digital: bool,
}

impl Equalizer {
    pub fn new(sample_rate: f32) -> Self {
        let fir_len = Stft::size_for(8192, sample_rate);
        let partition = Stft::size_for(512, sample_rate);
        let lane = || Lane { bands: [Glide::default(); EQ_BANDS], fir: PartitionedFir::new(partition, fir_len, 2), fir_design: None };
        Self {
            sr: sample_rate,
            settings: EqSettings::default(),
            router: Router::new(sample_rate),
            lanes: [lane(), lane()],
            designer: FirDesigner::new(fir_len),
            band_spec: vec![Complex32::default(); fir_len / 2 + 1],
            min_phase: FirDesigner::new(fir_len),
            ir: vec![0.0; fir_len],
            fir_len,
            redesign_wait: 0,
            solo: None,
            solo_sos: Sos::identity(),
            solo_state: [[BiquadState::default(); MAX_SECTIONS]; 2],
            glide_coef: crate::util::block_coef(GLIDE_MS, sample_rate, SUB),
            was_digital: false,
        }
    }

    /// Latency of Digital mode (Analog mode has none).
    pub fn digital_latency(&self) -> usize {
        self.fir_len / 2 + self.lanes[0].fir.partition()
    }

    pub fn latency(&self) -> usize {
        if self.settings.digital {
            self.digital_latency()
        } else {
            0
        }
    }

    pub fn reset(&mut self) {
        self.router.reset();
        for lane in &mut self.lanes {
            for g in &mut lane.bands {
                g.state = [[BiquadState::default(); MAX_SECTIONS]; 2];
                g.designed = None;
            }
            lane.fir.reset();
        }
        self.solo_state = [[BiquadState::default(); MAX_SECTIONS]; 2];
    }

    pub fn set(&mut self, s: &EqSettings) {
        // A switched-off lane is a lane without bands (in Digital mode it keeps the delay)
        let s = &Self::effective_settings(s);
        if s.digital != self.settings.digital || s.mode != self.settings.mode {
            self.reset();
            for lane in &mut self.lanes {
                lane.fir_design = None;
            }
        }
        if s.solo != self.solo {
            self.solo = s.solo;
            if let Some((f, q)) = s.solo {
                let mut sos = Sos::identity();
                design_band(&BandDesign { shape: Shape::BandPass, freq: f as f64, gain_db: 0.0, q: q as f64, slope_db: 24.0 }, self.sr as f64, &mut sos);
                self.solo_sos = sos;
            }
        }
        self.settings = *s;
    }

    fn glide_band(g: &mut Glide, target: &EqBand, c: f32) {
        let b = &mut g.band;
        // Topology changes switch at once; continuous values glide
        if b.shape != target.shape || b.on != target.on || (b.slope - target.slope).abs() > 0.1 {
            *b = *target;
            g.state = [[BiquadState::default(); MAX_SECTIONS]; 2];
            g.designed = None;
            return;
        }
        let log_glide = |a: f32, t: f32| (a.ln() + (t.ln() - a.ln()) * c).exp();
        b.freq = log_glide(b.freq.max(1.0), target.freq.max(1.0));
        b.q = log_glide(b.q.max(0.01), target.q.max(0.01));
        b.gain += (target.gain - b.gain) * c;
        b.phase = target.phase;
        if (b.freq / target.freq - 1.0).abs() < 1e-4 {
            b.freq = target.freq;
        }
        if (b.q / target.q - 1.0).abs() < 1e-4 {
            b.q = target.q;
        }
        if (b.gain - target.gain).abs() < 1e-4 {
            b.gain = target.gain;
        }
    }

    fn process_analog_lane(&mut self, lane: usize, chans: usize, start: usize, n: usize) {
        let amount = self.settings.amount;
        let targets = self.settings.lanes[lane];
        let sr = self.sr as f64;
        let c = self.glide_coef;
        let bufs = self.router.lane(lane);
        let [b0, b1] = bufs;
        let l = &mut self.lanes[lane];
        for (k, g) in l.bands.iter_mut().enumerate() {
            Self::glide_band(g, &targets[k], c);
            let key = (g.band, amount.to_bits());
            if g.designed != Some(key) {
                design(&g.band, amount, sr, &mut g.sos);
                g.designed = Some(key);
            }
            if g.sos.is_empty() {
                continue;
            }
            let [s0, s1] = &mut g.state;
            for x in b0[start..start + n].iter_mut() {
                *x = g.sos.process(s0, *x as f64) as f32;
            }
            if chans == 2 {
                for x in b1[start..start + n].iter_mut() {
                    *x = g.sos.process(s1, *x as f64) as f32;
                }
            }
        }
    }

    /// Designs a lane's FIR. Returns false if the convolver was still busy.
    fn design_lane_fir(&mut self, lane: usize) -> bool {
        let bands = self.settings.lanes[lane];
        let amount = self.settings.amount;
        let sr = self.sr as f64;
        let bins = self.designer.bins();
        let bin_hz = sr / self.fir_len as f64;
        for c in self.designer.spectrum.iter_mut() {
            *c = Complex32::new(1.0, 0.0);
        }
        let mut sos = Sos::identity();
        for b in bands.iter().filter(|b| b.on) {
            if b.shape.is_surgical() {
                // Magnitude, and its minimum phase if the Phase control asks for it
                for k in 0..bins {
                    let m = surgical_magnitude(b, amount, (k as f64 * bin_hz).max(1.0)) as f32;
                    self.band_spec[k] = Complex32::new(m, 0.0);
                }
                if b.phase > 0.001 {
                    self.min_phase.spectrum.copy_from_slice(&self.band_spec);
                    self.min_phase.to_minimum_phase();
                    for k in 0..bins {
                        let r = self.min_phase.spectrum[k];
                        self.band_spec[k] = Complex32::from_polar(self.band_spec[k].re, r.arg() * b.phase);
                    }
                }
                for k in 0..bins {
                    self.designer.spectrum[k] *= self.band_spec[k];
                }
            } else {
                design(b, amount, sr * DIGITAL_DESIGN_OVERSAMPLE, &mut sos);
                if sos.is_empty() {
                    continue;
                }
                for k in 0..bins {
                    let r = digital_response(b, amount, sr, (k as f64 * bin_hz).max(0.5), &sos);
                    self.designer.spectrum[k] *= Complex32::new(r.re as f32, r.im as f32);
                }
            }
        }
        self.designer.to_time(true);
        self.ir.copy_from_slice(&self.designer.time);
        self.lanes[lane].fir.set_ir(&self.ir)
    }

    /// Processes a block (at most [`MAX_BLOCK`] samples) in place.
    pub fn process(&mut self, l: &mut [f32], r: &mut [f32]) {
        let n = l.len().min(MAX_BLOCK);
        let s = self.settings;
        let mode = s.mode;
        self.router.split(mode, &l[..n], &r[..n]);
        let chans = mode.lane_channels();
        if s.digital {
            if self.redesign_wait > n {
                self.redesign_wait -= n;
            } else {
                self.redesign_wait = 0;
            }
            for lane in 0..mode.lanes() {
                let key = (s.lanes[lane], s.amount.to_bits());
                if self.lanes[lane].fir_design != Some(key) && self.redesign_wait == 0 && !self.lanes[lane].fir.is_busy() {
                    if self.design_lane_fir(lane) {
                        self.lanes[lane].fir_design = Some(key);
                        // Limit redesigns while a control is being dragged
                        self.redesign_wait = (self.sr * 0.03) as usize;
                    }
                }
                let [a, b] = self.router.lane(lane);
                if chans == 2 {
                    self.lanes[lane].fir.process(&mut [&mut a[..n], &mut b[..n]]);
                } else {
                    self.lanes[lane].fir.process(&mut [&mut a[..n]]);
                }
            }
        } else {
            for lane in 0..mode.lanes() {
                let mut start = 0;
                while start < n {
                    let m = SUB.min(n - start);
                    self.process_analog_lane(lane, chans, start, m);
                    start += m;
                }
            }
        }
        self.was_digital = s.digital;
        self.router.merge(&mut l[..n], &mut r[..n], s.solo_lane);
        if self.solo.is_some() {
            let [s0, s1] = &mut self.solo_state;
            for i in 0..n {
                l[i] = self.solo_sos.process(s0, l[i] as f64) as f32;
                r[i] = self.solo_sos.process(s1, r[i] as f64) as f32;
            }
        }
        if s.soft_saturation {
            for i in 0..n {
                if l[i].abs() > 0.5 {
                    l[i] = soft_clip(l[i]);
                }
                if r[i].abs() > 0.5 {
                    r[i] = soft_clip(r[i]);
                }
            }
        }
    }

    /// The bands as they're really applied, with a switched-off lane neutralized.
    pub fn effective_settings(s: &EqSettings) -> EqSettings {
        let mut e = *s;
        for lane in 0..2 {
            if !s.lane_on[lane] {
                for b in e.lanes[lane].iter_mut() {
                    b.on = false;
                }
            }
        }
        e
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SR: f32 = 48_000.0;

    fn tone_gain(eq: &mut Equalizer, freq: f32) -> f32 {
        eq.reset();
        let total = 48_000 * 2;
        let lat = eq.latency();
        let input: Vec<f32> = (0..total).map(|i| 0.25 * (2.0 * std::f32::consts::PI * freq * i as f32 / SR).sin()).collect();
        let mut l = input.clone();
        let mut r = input.clone();
        let mut start = 0;
        while start < total {
            let end = (start + MAX_BLOCK).min(total);
            eq.process(&mut l[start..end], &mut r[start..end]);
            start = end;
        }
        let from = total - 24_000;
        let pk_out = l[from..].iter().fold(0.0f32, |m, v| m.max(v.abs()));
        let pk_in = input[from - lat..total - lat].iter().fold(0.0f32, |m, v| m.max(v.abs()));
        20.0 * (pk_out / pk_in).log10()
    }

    fn bell(f: f32, g: f32, q: f32) -> EqBand {
        EqBand { on: true, shape: EqShape::Bell, freq: f, gain: g, q, ..Default::default() }
    }

    #[test]
    fn analog_and_digital_bells_agree() {
        for digital in [false, true] {
            let mut eq = Equalizer::new(SR);
            let mut s = EqSettings { digital, ..Default::default() };
            s.lanes[0][0] = bell(1000.0, 6.0, 1.0);
            s.lanes[0][3] = EqBand { on: true, shape: EqShape::HighShelf, freq: 8000.0, gain: -4.0, q: 0.71, ..Default::default() };
            eq.set(&s);
            let g1k = tone_gain(&mut eq, 1000.0);
            assert!((g1k - 6.0).abs() < 0.2, "digital {digital}: {g1k}");
            let g100 = tone_gain(&mut eq, 100.0);
            assert!(g100.abs() < 0.2, "digital {digital}: {g100}");
            // One octave above the corner a 12 dB/oct shelf has most, not all, of its gain
            let g16k = tone_gain(&mut eq, 16_000.0);
            assert!((g16k + 3.4).abs() < 0.5, "digital {digital}: {g16k}");
        }
    }

    #[test]
    fn amount_scales_gains() {
        let mut eq = Equalizer::new(SR);
        let mut s = EqSettings { amount: 0.5, ..Default::default() };
        s.lanes[0][0] = bell(2000.0, 8.0, 1.0);
        eq.set(&s);
        let g = tone_gain(&mut eq, 2000.0);
        assert!((g - 4.0).abs() < 0.2, "{g}");
    }

    #[test]
    fn mid_side_lanes_are_independent() {
        let mut eq = Equalizer::new(SR);
        let mut s = EqSettings { mode: ChannelMode::MidSide, ..Default::default() };
        s.lanes[1][0] = bell(1000.0, -12.0, 1.0);
        eq.set(&s);
        // A mono tone is all mid: unchanged
        let g = tone_gain(&mut eq, 1000.0);
        assert!(g.abs() < 0.1, "{g}");
    }

    #[test]
    fn surgical_cut_is_steep_in_digital_mode() {
        let mut eq = Equalizer::new(SR);
        let mut s = EqSettings { digital: true, ..Default::default() };
        s.lanes[0][0] = EqBand { on: true, shape: EqShape::SurgicalLowCut, freq: 200.0, q: 1.0, ..Default::default() };
        eq.set(&s);
        assert!(tone_gain(&mut eq, 400.0).abs() < 0.3);
        assert!(tone_gain(&mut eq, 120.0) < -40.0, "{}", tone_gain(&mut eq, 120.0));
    }

    #[test]
    fn brickwall_and_vintage_shapes_design() {
        let sr = 48_000.0;
        let mut sos = Sos::identity();
        design(&EqBand { on: true, shape: EqShape::LowCutBrickwall, freq: 100.0, ..Default::default() }, 1.0, sr, &mut sos);
        assert!(sos.magnitude(60.0, sr) < 0.01);
        assert!((sos.magnitude(400.0, sr) - 1.0).abs() < 0.02);
        design(&EqBand { on: true, shape: EqShape::LowShelfVintage, freq: 60.0, gain: 8.0, q: 1.0, ..Default::default() }, 1.0, sr, &mut sos);
        let low = 20.0 * sos.magnitude(25.0, sr).log10();
        let dip = (100..600).step_by(10).map(|f| 20.0 * sos.magnitude(f as f64, sr).log10()).fold(f64::MAX, f64::min);
        assert!(low > 6.0 && dip < -0.8, "{low} {dip}");
    }
}
