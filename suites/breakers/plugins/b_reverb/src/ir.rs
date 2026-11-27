//! Impulse response synthesis: the FIR reverb is built from the parameters, not sampled.
//!
//! A response is early reflections (one of ten reflection patterns, spaced by Size and
//! filtered by the ER filter) plus a tail of noise shaped by:
//! - the decay envelope: Reverb Time is the time to fall 120 dB, linear in dB, bent by X-Time
//!   and X-Gain into two slopes (which also gives gated and swelling shapes), optionally
//!   reversed
//! - Build Up: the rise to the peak level, its curve set by Size
//! - Density: from smooth noise down to sparse individual echoes
//! - the time filter: frequency-dependent decay (Damping), or a resonant filter sweeping
//!   between F1 and F2 over the response (Envelope) or with an LFO
//! - the reverb EQ
//!
//! Because the response is a finite filter, none of this has the coloration of a feedback
//! reverb, and shapes impossible with feedback (gates, reverses, swells) come for free.

use craft_dsp::filter::{design_band, BandDesign, BiquadState, Shape, Sos, Svf, ThreeBandSplit};

pub const MAX_SECONDS: f32 = 12.0;

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum TimeFilter {
    Damping { lf_cutoff: f32, lf_ratio: f32, hf_cutoff: f32, hf_ratio: f32 },
    Envelope { reso: Reso, attack: f32, decay: f32 },
    Lfo { reso: Reso, rate_hz: f32 },
}

/// The resonant sweep filter shared by the Envelope and LFO modes.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Reso {
    pub f1: f32,
    pub f2: f32,
    pub highpass: bool,
    pub q: f32,
    /// 0..1
    pub mix: f32,
    /// Sweep from F2 to F1 instead.
    pub flip: bool,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct EqBand {
    pub on: bool,
    pub freq: f32,
    pub gain: f32,
    pub q: f32,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct IrSettings {
    pub sample_rate: f32,
    /// Seconds to decay 120 dB.
    pub time: f32,
    pub buildup: f32,
    pub size: f32,
    /// 0..9
    pub er_select: usize,
    /// 0..100 (50 = both at unity)
    pub balance: f32,
    pub reverse: bool,
    /// 0..1 of the reverb time
    pub x_time: f32,
    pub x_gain: f32,
    /// 0..1
    pub density: f32,
    pub er_freq: f32,
    pub er_gain: f32,
    /// Low shelf, low bell, high bell, high shelf.
    pub eq: [EqBand; 4],
    pub time_filter: TimeFilter,
}

impl Default for IrSettings {
    fn default() -> Self {
        Self {
            sample_rate: 48_000.0,
            time: 4.21,
            buildup: 0.025,
            size: 1.0,
            er_select: 4,
            balance: 73.2,
            reverse: false,
            x_time: 0.5,
            x_gain: -60.0,
            density: 1.0,
            er_freq: 2958.0,
            er_gain: -22.5,
            eq: [
                EqBand { on: false, freq: 240.0, gain: 0.0, q: 1.0 },
                EqBand { on: false, freq: 604.0, gain: -1.0, q: 0.7 },
                EqBand { on: false, freq: 2398.0, gain: 0.0, q: 0.7 },
                EqBand { on: true, freq: 2192.0, gain: -30.9, q: 1.0 },
            ],
            time_filter: TimeFilter::Damping { lf_cutoff: 721.0, lf_ratio: 1.2, hf_cutoff: 3699.0, hf_ratio: 0.89 },
        }
    }
}

/// ER and tail gains from the balance control: 50 is unity for both; below, the tail is
/// turned down, above, the early reflections.
pub fn balance_gains(balance: f32) -> (f32, f32) {
    let b = balance.clamp(0.0, 100.0);
    if b <= 50.0 { (1.0, b / 50.0) } else { ((100.0 - b) / 50.0, 1.0) }
}

/// The decay envelope in dB at `t` seconds for a decay time `time` (two linear segments
/// meeting at the X point).
pub fn decay_db(t: f32, time: f32, x_time: f32, x_gain: f32) -> f32 {
    let xt = x_time.clamp(0.0, 1.0) * time;
    if t <= xt {
        if xt <= 0.0 { x_gain } else { x_gain * t / xt }
    } else {
        x_gain + (-120.0 - x_gain) * (t - xt) / (time - xt).max(1e-6)
    }
}

/// The tail amplitude envelope (decay, reverse and build up) at `t` seconds.
pub fn tail_envelope(t: f32, time: f32, s: &IrSettings) -> f32 {
    if t >= time {
        return 0.0;
    }
    let t_decay = if s.reverse { time - t } else { t };
    let mut a = 10f32.powf(decay_db(t_decay, time, s.x_time, s.x_gain) / 20.0);
    if s.buildup > 0.0 && t < s.buildup {
        a *= (t / s.buildup).powf(s.size);
    }
    a
}

/// One early reflection.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Reflection {
    pub time_ms: f32,
    pub gain: f32,
    /// -1 (left) .. 1 (right)
    pub pan: f32,
}

/// Names of the ten reflection patterns.
pub const ER_NAMES: [&str; 10] = ["Tight", "Booth", "Small Room", "Room", "Studio", "Chamber", "Hall", "Large Hall", "Church", "Arena"];

fn hash(i: u32) -> f32 {
    let mut x = i.wrapping_mul(0x9E37_79B9) ^ 0x85EB_CA6B;
    x ^= x >> 15;
    x = x.wrapping_mul(0x2C1B_3C6D);
    x ^= x >> 12;
    (x & 0xFFFF) as f32 / 65535.0
}

/// The early reflections of pattern `select` (0..9), spaced by `size`.
pub fn er_model(select: usize, size: f32) -> Vec<Reflection> {
    // (count, first reflection ms, span ms, curve, late emphasis)
    const MODELS: [(usize, f32, f32, f32, f32); 10] = [
        (6, 1.5, 12.0, 1.0, 0.0),
        (8, 2.0, 20.0, 1.1, 0.0),
        (10, 3.0, 28.0, 1.2, 0.0),
        (12, 4.0, 40.0, 1.25, 0.0),
        (14, 5.0, 55.0, 1.3, 0.1),
        (16, 7.0, 70.0, 1.35, 0.15),
        (18, 10.0, 90.0, 1.4, 0.2),
        (20, 14.0, 120.0, 1.45, 0.25),
        (14, 18.0, 150.0, 1.2, 0.45),
        (8, 25.0, 200.0, 1.0, 0.6),
    ];
    let m = select.min(9);
    let (count, first, span, curve, late) = MODELS[m];
    let spacing = span / count as f32;
    let mut out = Vec::with_capacity(count);
    let mut energy = 0.0;
    for k in 0..count {
        let seed = (m as u32) * 131 + k as u32 * 7;
        let pos = (k as f32 / (count - 1).max(1) as f32).powf(curve);
        let jitter = (hash(seed) - 0.5) * 0.5 * spacing;
        let time_ms = ((first + pos * span + jitter) * size).max(0.5);
        let falloff = (-2.2 * k as f32 / count as f32).exp();
        let gain = (falloff * (1.0 - late) + late * (0.5 + 0.5 * hash(seed + 1))) * (0.7 + 0.3 * hash(seed + 2));
        let side = if k % 2 == 0 { -1.0 } else { 1.0 };
        let pan = side * (0.25 + 0.65 * hash(seed + 3));
        energy += gain * gain;
        out.push(Reflection { time_ms, gain, pan });
    }
    // Same overall level for every pattern
    let norm = (0.5 / energy.max(1e-9)).sqrt();
    for r in &mut out {
        r.gain *= norm;
    }
    out
}

/// Length of the response in samples.
pub fn ir_len(s: &IrSettings) -> usize {
    let longest = match s.time_filter {
        TimeFilter::Damping { lf_ratio, hf_ratio, .. } => s.time * lf_ratio.max(hf_ratio).max(1.0),
        _ => s.time,
    };
    let er_end = 0.25 * s.size * 2.0;
    ((longest.max(er_end).min(MAX_SECONDS)) * s.sample_rate).ceil() as usize + 1
}

struct Noise(u32);

impl Noise {
    fn uniform(&mut self) -> f32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 17;
        self.0 ^= self.0 << 5;
        self.0 as f32 / u32::MAX as f32
    }
}

fn eq_sos(band: &EqBand, shape: Shape, sample_rate: f32) -> Sos {
    let mut sos = Sos::default();
    design_band(&BandDesign { shape, freq: band.freq as f64, gain_db: band.gain as f64, q: band.q as f64, slope_db: 12.0 }, sample_rate as f64, &mut sos);
    sos
}

fn apply_sos(sos: &Sos, x: &mut [f32]) {
    let mut states = vec![BiquadState::default(); sos.len()];
    for v in x {
        *v = sos.process(&mut states, *v as f64) as f32;
    }
}

/// Builds the response for one channel (0 = left, 1 = right; they differ only in their random
/// patterns and reflection panning, which decorrelates them).
pub fn generate_channel(s: &IrSettings, channel: usize) -> Vec<f32> {
    let sr = s.sample_rate;
    let n = ir_len(s);
    let mut noise = Noise(0x2545_F491 ^ (channel as u32 + 1).wrapping_mul(0x9E37_79B9));

    // Excitation: smooth noise, or sparse pulses at low density
    let dense = s.density >= 0.999;
    let pulses_per_s = 40.0 * (sr * 0.25 / 40.0).powf(s.density.clamp(0.0, 1.0));
    let p = (pulses_per_s / sr).min(1.0);
    let pulse_amp = (1.0 / p).sqrt();
    let excite: Vec<f32> = (0..n)
        .map(|_| {
            if dense {
                (noise.uniform() + noise.uniform() + noise.uniform() - 1.5) * 2.0
            } else if noise.uniform() < p {
                if noise.uniform() < 0.5 { pulse_amp } else { -pulse_amp }
            } else {
                0.0
            }
        })
        .collect();

    // Tail: envelope(s) and time filter
    let t_of = |i: usize| i as f32 / sr;
    let mut tail = vec![0.0f32; n];
    match s.time_filter {
        TimeFilter::Damping { lf_cutoff, lf_ratio, hf_cutoff, hf_ratio } => {
            let lo = lf_cutoff.clamp(20.0, sr * 0.2);
            let hi = hf_cutoff.max(lo * 1.5).min(sr * 0.45);
            let mut split = ThreeBandSplit::new(lo as f64, hi as f64, sr as f64);
            let times = [s.time * lf_ratio, s.time, s.time * hf_ratio];
            for (i, (y, &x)) in tail.iter_mut().zip(&excite).enumerate() {
                let bands = split.split(x);
                let t = t_of(i);
                *y = (0..3).map(|b| bands[b] * tail_envelope(t, times[b].min(MAX_SECONDS), s)).sum();
            }
        }
        TimeFilter::Envelope { .. } | TimeFilter::Lfo { .. } => {
            for (i, (y, &x)) in tail.iter_mut().zip(&excite).enumerate() {
                *y = x * tail_envelope(t_of(i), s.time, s);
            }
        }
    }

    // Level: the same energy for any settings of the envelope (more for longer reverbs, as in
    // real rooms), before the filters, so EQ cuts are heard as cuts
    let energy: f64 = tail.iter().map(|&v| (v as f64) * (v as f64)).sum();
    let target = 0.3 * (s.time.max(0.1) as f64 / 2.0).powf(0.4);
    let scale = if energy > 0.0 { (target / energy).sqrt() as f32 } else { 0.0 };
    tail.iter_mut().for_each(|v| *v *= scale);

    // Resonant sweep
    let sweep = match s.time_filter {
        TimeFilter::Envelope { reso, attack, decay } => Some((reso, Some((attack, decay)), 0.0)),
        TimeFilter::Lfo { reso, rate_hz } => Some((reso, None, rate_hz)),
        TimeFilter::Damping { .. } => None,
    };
    if let Some((reso, envelope, rate)) = sweep {
        let (from, to) = if reso.flip { (reso.f2, reso.f1) } else { (reso.f1, reso.f2) };
        let ratio = to / from;
        let mut svf = Svf::default();
        for (i, v) in tail.iter_mut().enumerate() {
            let t = t_of(i);
            // Position 0 = start frequency, 1 = stop frequency
            let pos = match envelope {
                Some((attack, decay)) => {
                    let a = attack * s.time;
                    let d = decay * s.time;
                    if t < a {
                        t / a
                    } else if t < a + d {
                        1.0 - (t - a) / d
                    } else {
                        0.0
                    }
                }
                None => 0.5 - 0.5 * (std::f32::consts::TAU * rate * t).cos(),
            };
            if i % 16 == 0 {
                svf.set(from * ratio.powf(pos.clamp(0.0, 1.0)), reso.q, sr);
            }
            let o = svf.process(*v);
            let filtered = if reso.highpass { o.high } else { o.low };
            *v = *v * (1.0 - reso.mix) + filtered * reso.mix;
        }
    }

    // Reverb EQ on the tail
    let shapes = [Shape::LowShelf, Shape::Bell, Shape::Bell, Shape::HighShelf];
    for (band, shape) in s.eq.iter().zip(shapes) {
        if band.on && (band.gain.abs() > 0.01) {
            let q = if shape == Shape::Bell { band.q } else { 1.0 };
            apply_sos(&eq_sos(&EqBand { q, ..*band }, shape, sr), &mut tail);
        }
    }

    // Early reflections, filtered by the ER filter
    let (er_gain, tail_gain) = balance_gains(s.balance);
    let mut er = vec![0.0f32; n];
    let side = if channel == 0 { -1.0 } else { 1.0 };
    for r in er_model(s.er_select, s.size) {
        let g = r.gain * (1.0 + 0.6 * side * r.pan);
        let t = (r.time_ms + 0.35 * side * r.pan) * 0.001 * sr;
        let i = t.floor() as usize;
        let f = t - t.floor();
        if i + 1 < n {
            er[i] += g * (1.0 - f);
            er[i + 1] += g * f;
        }
    }
    if s.er_gain.abs() > 0.01 {
        let band = EqBand { on: true, freq: s.er_freq, gain: s.er_gain, q: 1.0 };
        apply_sos(&eq_sos(&band, Shape::HighShelf, sr), &mut er);
    }

    let mut ir: Vec<f32> = tail.iter().zip(&er).map(|(t, e)| t * tail_gain + e * er_gain).collect();
    // Short fade at the very end so a truncated tail never clicks
    let fade = ((0.005 * sr) as usize).min(n / 4).max(1);
    for k in 0..fade {
        let idx = n - 1 - k;
        ir[idx] *= k as f32 / fade as f32;
    }
    ir
}

#[cfg(test)]
mod tests {
    use super::*;

    fn band_rms(ir: &[f32], sr: f32, from: f32, to: f32) -> f32 {
        let a = (from * sr) as usize;
        let b = ((to * sr) as usize).min(ir.len());
        (ir[a..b].iter().map(|v| v * v).sum::<f32>() / (b - a) as f32).sqrt()
    }

    fn db(x: f32) -> f32 {
        20.0 * x.max(1e-12).log10()
    }

    #[test]
    fn decay_follows_the_reverb_time() {
        let s = IrSettings { time: 2.0, eq: [EqBand { on: false, freq: 1000.0, gain: 0.0, q: 1.0 }; 4], er_gain: 0.0, balance: 50.0, time_filter: TimeFilter::Damping { lf_cutoff: 200.0, lf_ratio: 1.0, hf_cutoff: 4000.0, hf_ratio: 1.0 }, ..IrSettings::default() };
        let ir = generate_channel(&s, 0);
        assert_eq!(ir.len(), ir_len(&s));
        // -120 dB over 2 s is -6 dB per 100 ms
        let a = db(band_rms(&ir, s.sample_rate, 0.5, 0.6));
        let b = db(band_rms(&ir, s.sample_rate, 1.0, 1.1));
        assert!(((a - b) - 30.0).abs() < 2.0, "{a} {b}");
    }

    #[test]
    fn reverse_swells_and_x_gain_makes_gates() {
        let flat = IrSettings { time: 1.0, er_gain: 0.0, balance: 50.0, time_filter: TimeFilter::Damping { lf_cutoff: 300.0, lf_ratio: 1.0, hf_cutoff: 3000.0, hf_ratio: 1.0 }, ..IrSettings::default() };
        let rev = generate_channel(&IrSettings { reverse: true, ..flat }, 0);
        assert!(band_rms(&rev, 48_000.0, 0.85, 0.95) > 10.0 * band_rms(&rev, 48_000.0, 0.1, 0.2));
        // Gate: stays near full level, then drops
        let gate = generate_channel(&IrSettings { x_time: 0.9, x_gain: -3.0, ..flat }, 0);
        let early = db(band_rms(&gate, 48_000.0, 0.2, 0.3));
        let mid = db(band_rms(&gate, 48_000.0, 0.7, 0.8));
        assert!((early - mid).abs() < 4.0, "{early} {mid}");
        assert!(band_rms(&gate, 48_000.0, 0.95, 0.99) < band_rms(&gate, 48_000.0, 0.7, 0.8) * 0.1);
    }

    #[test]
    fn damping_ratios_change_the_decay_per_band() {
        // Highs decaying at half the time: the high band is weaker late in the tail
        let s = IrSettings { time: 2.0, er_gain: 0.0, balance: 50.0, eq: [EqBand { on: false, freq: 1000.0, gain: 0.0, q: 1.0 }; 4], time_filter: TimeFilter::Damping { lf_cutoff: 300.0, lf_ratio: 1.0, hf_cutoff: 3000.0, hf_ratio: 0.5 }, ..IrSettings::default() };
        let ir = generate_channel(&s, 0);
        let mut hp = Svf::new(6000.0, 0.7, 48_000.0);
        let highs: Vec<f32> = ir.iter().map(|&v| hp.highpass(v)).collect();
        let early = db(band_rms(&highs, 48_000.0, 0.1, 0.2));
        let late = db(band_rms(&highs, 48_000.0, 0.6, 0.7));
        // Full-time decay would lose 30 dB here; half time loses 60
        assert!(early - late > 45.0, "{early} {late}");
    }

    #[test]
    fn channels_are_decorrelated_and_er_patterns_differ() {
        let s = IrSettings::default();
        let l = generate_channel(&s, 0);
        let r = generate_channel(&s, 1);
        let dot: f32 = l.iter().zip(&r).map(|(a, b)| a * b).sum();
        let el: f32 = l.iter().map(|a| a * a).sum();
        let er: f32 = r.iter().map(|a| a * a).sum();
        assert!(dot.abs() / (el * er).sqrt() < 0.3);
        assert_ne!(er_model(0, 1.0).len(), er_model(9, 1.0).len());
        let big = er_model(4, 2.0);
        let small = er_model(4, 0.5);
        assert!(big.last().unwrap().time_ms > 3.0 * small.last().unwrap().time_ms);
    }

    #[test]
    fn balance_gains_cross_at_50() {
        assert_eq!(balance_gains(50.0), (1.0, 1.0));
        assert_eq!(balance_gains(0.0), (1.0, 0.0));
        assert_eq!(balance_gains(100.0), (0.0, 1.0));
    }
}
