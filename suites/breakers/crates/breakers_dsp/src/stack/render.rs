//! Rendering an aligned take: time warping along the source map, then pitch and formant shifting.
//!
//! - TimeWarp A (the default): waveform-similarity overlap-add. 24 ms Hann grains are laid down
//!   every 12 ms; each is taken from where the source map points, moved by up to 6 ms to the
//!   spot that best continues the previous grain's waveform. Where the map simply delays the
//!   take, every grain continues the last exactly and the take comes out untouched.
//! - TimeWarp B: a phase vocoder (43 ms frames, 75 % overlap) with phase locking around spectral
//!   peaks. Smoother on breathy and raspy voices and very large stretches, where grain-based
//!   warping can stutter. Where the map plays at real-time speed, phases are copied from the
//!   take, which again reproduces it exactly.
//! - Pitch and formant: the shared pitch-synchronous engine (`craft_dsp::psola`), guided by the
//!   take's pitch. Grains two periods long are cut at marks matched cycle to cycle and laid
//!   down at the new spacing; formants are moved by reshaping each grain's spectral envelope.
//!   Unvoiced sounds keep their pitch and timing.

use super::analysis::MIN_F0;
use super::at_frame;
use craft_dsp::psola::{latency_with, Analysis, FormantShifter, Shift, Voice};
use realfft::num_complex::Complex32;
use realfft::RealFftPlanner;
use std::f32::consts::PI;

/// What to render.
pub struct Job<'a> {
    /// The take, from timeline sample 0.
    pub take: &'a [f32],
    pub sample_rate: f32,
    pub hop: usize,
    /// The source map: the take's frame playing at each output frame.
    pub src: &'a [f32],
    /// TimeWarp B (instead of A) at each output frame.
    pub algorithm_b: &'a [bool],
    /// Pitch shift in cents at each output frame (correction plus transpose).
    pub cents: &'a [f32],
    /// Formant shift in semitones at each output frame.
    pub formant: &'a [f32],
    /// The take's pitch at each output frame (Hz, 0 unvoiced).
    pub f0: &'a [f32],
    /// Timeline samples to render.
    pub from: usize,
    pub to: usize,
}

/// Renders `job.from..job.to`. `cancel` is polled now and then; when it returns true the render
/// stops early (the result is then incomplete).
pub fn render(job: &Job, cancel: &dyn Fn() -> bool) -> Vec<f32> {
    let hop = job.hop as f64;
    let map = |t: f64| at_frame(job.src, (t / hop) as f32) as f64 * hop;
    let mut out = wsola(job.take, &map, job.from, job.to, job.sample_rate, cancel);

    // TimeWarp B where chosen, faded in and out over 20 ms
    let n_frames = job.src.len();
    let weight_b: Vec<f32> = (0..n_frames)
        .map(|i| {
            let (a, b) = (i.saturating_sub(2), (i + 3).min(n_frames));
            job.algorithm_b[a.min(job.algorithm_b.len())..b.min(job.algorithm_b.len())].iter().filter(|v| **v).count() as f32 / (b - a).max(1) as f32
        })
        .collect();
    for (s0, s1) in spans(&weight_b, |w| w > 0.0, 10, job.hop, job.from, job.to) {
        if cancel() {
            return out;
        }
        let b = phase_vocoder(job.take, &map, s0, s1, job.sample_rate);
        for t in s0..s1 {
            let w = at_frame(&weight_b, t as f32 / job.hop as f32);
            let o = &mut out[t - job.from];
            *o += (b[t - s0] - *o) * w;
        }
    }

    // Pitch and formant where they move
    let needs = |i: usize| job.cents.get(i).is_some_and(|c| c.abs() > 0.3) || job.formant.get(i).is_some_and(|f| f.abs() > 0.01);
    let flags: Vec<f32> = (0..n_frames).map(|i| needs(i) as u8 as f32).collect();
    for (s0, s1) in spans(&flags, |w| w > 0.0, 10, job.hop, job.from, job.to) {
        if cancel() {
            return out;
        }
        shift_pitch(&mut out, job.from, s0, s1, job);
    }
    out
}

/// Sample ranges (within `from..to`) where `on` holds for the per-frame curve, joined across
/// gaps under 20 frames and widened by `margin` frames.
fn spans(curve: &[f32], on: impl Fn(f32) -> bool, margin: usize, hop: usize, from: usize, to: usize) -> Vec<(usize, usize)> {
    let mut frames: Vec<(usize, usize)> = Vec::new();
    let mut i = 0;
    while i < curve.len() {
        if !on(curve[i]) {
            i += 1;
            continue;
        }
        let start = i;
        while i < curve.len() && on(curve[i]) {
            i += 1;
        }
        match frames.last_mut() {
            Some(last) if start <= last.1 + 20 => last.1 = i,
            _ => frames.push((start, i)),
        }
    }
    frames
        .into_iter()
        .filter_map(|(a, b)| {
            let s0 = (a.saturating_sub(margin) * hop).max(from);
            let s1 = ((b + margin) * hop).min(to);
            (s1 > s0).then_some((s0, s1))
        })
        .collect()
}

/// A take with silence padding either side, so grains can reach past its ends.
struct Padded {
    x: Vec<f32>,
    pad: i64,
}

impl Padded {
    fn new(take: &[f32], pad: usize) -> Self {
        let mut x = vec![0.0; take.len() + 2 * pad];
        x[pad..pad + take.len()].copy_from_slice(take);
        Self { x, pad: pad as i64 }
    }

    /// Clamps a segment start so `len` samples from it stay inside the padded buffer.
    fn clamp(&self, start: i64, len: usize) -> i64 {
        start.clamp(-self.pad, self.x.len() as i64 - self.pad - len as i64 - 1)
    }

    fn slice(&self, start: i64, len: usize) -> &[f32] {
        let s = (self.clamp(start, len) + self.pad) as usize;
        &self.x[s..s + len]
    }
}

fn hann(n: usize) -> Vec<f32> {
    (0..n).map(|i| 0.5 - 0.5 * (2.0 * PI * i as f32 / n as f32).cos()).collect()
}

/// TimeWarp A: waveform-similarity overlap-add along `map` (output sample to take sample).
fn wsola(take: &[f32], map: &dyn Fn(f64) -> f64, from: usize, to: usize, sample_rate: f32, cancel: &dyn Fn() -> bool) -> Vec<f32> {
    let n = (((sample_rate * 0.024) as usize) / 8 * 8).max(64);
    let hs = n / 2;
    let tol = (n / 4) as i64;
    let window = hann(n);
    let x = Padded::new(take, 4 * n);
    // A 4:1 decimated copy for the coarse search
    let dec: Vec<f32> = x.x.chunks(4).map(|c| c.iter().sum::<f32>() * 0.25).collect();
    let mut dec_energy = vec![0.0f64; dec.len() + 1];
    for (i, v) in dec.iter().enumerate() {
        dec_energy[i + 1] = dec_energy[i] + (*v as f64) * (*v as f64);
    }

    let len = to.saturating_sub(from);
    let base = from as i64 - hs as i64;
    let mut buf = vec![0.0f32; len + 2 * n];
    let mut prev: Option<i64> = None;
    let mut m = 0usize;
    loop {
        let out_start = base + (m * hs) as i64;
        if out_start >= to as i64 {
            break;
        }
        if m % 512 == 0 && cancel() {
            break;
        }
        let want = (map((out_start + hs as i64) as f64) - hs as f64).round() as i64;
        let start = match prev {
            None => want,
            Some(p) => {
                let q = p + hs as i64;
                if q == want { q } else { best_match(&x, &dec, &dec_energy, want, q, hs, tol) }
            }
        };
        let grain = x.slice(start, n);
        let at = (out_start - base) as usize;
        for ((o, g), w) in buf[at..at + n].iter_mut().zip(grain).zip(&window) {
            *o += g * w;
        }
        prev = Some(x.clamp(start, n));
        m += 1;
    }
    buf[hs..hs + len].to_vec()
}

/// The start within `want ± tol` whose first `len` samples best continue the waveform at `q`.
fn best_match(x: &Padded, dec: &[f32], dec_energy: &[f64], want: i64, q: i64, len: usize, tol: i64) -> i64 {
    let target = x.slice(q, len);
    let target_energy: f32 = target.iter().map(|v| v * v).sum();
    if target_energy < 1e-9 * len as f32 {
        return want;
    }
    // Coarse: every fourth sample of the decimated copy
    let dq = ((x.clamp(q, len) + x.pad) / 4) as usize;
    let dl = len / 4;
    let mut best = (want, f32::MIN);
    let lo = want - tol;
    let hi = want + tol;
    let mut c = lo;
    while c <= hi {
        let dc = ((x.clamp(c, len) + x.pad) / 4) as usize;
        if dc + dl < dec.len() && dq + dl < dec.len() {
            let dot: f32 = dec[dc..dc + dl].iter().zip(&dec[dq..dq + dl]).map(|(a, b)| a * b).sum();
            let e = (dec_energy[dc + dl] - dec_energy[dc]) as f32;
            let score = dot / (e + 1e-9).sqrt() - (c - want).abs() as f32 * 1e-7;
            if score > best.1 {
                best = (c, score);
            }
        }
        c += 4;
    }
    // Fine: full rate around the coarse pick
    let mut fine = (best.0, f32::MIN);
    for c in (best.0 - 4).max(lo)..=(best.0 + 4).min(hi) {
        let cand = x.slice(c, len);
        let (mut dot, mut e) = (0.0f32, 0.0f32);
        for (a, b) in cand.iter().zip(target) {
            dot += a * b;
            e += a * a;
        }
        let score = dot / (e + 1e-9).sqrt() - (c - want).abs() as f32 * 1e-7;
        if score > fine.1 {
            fine = (c, score);
        }
    }
    fine.0
}

/// TimeWarp B: a phase-locked phase vocoder along `map`, for output samples `from..to`.
fn phase_vocoder(take: &[f32], map: &dyn Fn(f64) -> f64, from: usize, to: usize, sample_rate: f32) -> Vec<f32> {
    let n = ((sample_rate * 0.043) as usize).next_power_of_two().max(256);
    let hs = n / 4;
    let window = hann(n);
    let x = Padded::new(take, 2 * n);
    let mut planner = RealFftPlanner::<f32>::new();
    let fft = planner.plan_fft_forward(n);
    let ifft = planner.plan_fft_inverse(n);
    let mut frame = fft.make_input_vec();
    let mut spec = fft.make_output_vec();
    let mut spec_prev = fft.make_output_vec();
    let mut scratch = fft.make_scratch_vec();
    let mut iscratch = ifft.make_scratch_vec();
    let mut time = ifft.make_output_vec();
    let bins = n / 2 + 1;
    let mut phase_out = vec![0.0f32; bins];
    let mut phase = vec![0.0f32; bins];
    let mut mag = vec![0.0f32; bins];
    let mut inst = vec![0.0f32; bins];
    let mut out_spec = vec![Complex32::default(); bins];

    let len = to.saturating_sub(from);
    let base = from as i64 - n as i64;
    let mut buf = vec![0.0f32; len + 3 * n];
    let mut last_a: Option<f64> = None;
    let mut m = 0usize;
    let analyze = |start: i64, frame: &mut Vec<f32>, spec: &mut Vec<Complex32>, scratch: &mut Vec<Complex32>| {
        for ((f, s), w) in frame.iter_mut().zip(x.slice(start, n)).zip(&window) {
            *f = s * w;
        }
        let _ = fft.process_with_scratch(frame, spec, scratch);
    };
    loop {
        let center = base + (m * hs) as i64 + n as i64 / 2;
        if center - n as i64 / 2 >= to as i64 + n as i64 {
            break;
        }
        let a = map(center as f64);
        let a_start = a.round() as i64 - n as i64 / 2;
        analyze(a_start, &mut frame, &mut spec, &mut scratch);
        analyze(a_start - hs as i64, &mut frame, &mut spec_prev, &mut scratch);
        for k in 0..bins {
            mag[k] = spec[k].norm();
            phase[k] = spec[k].arg();
            let omega = 2.0 * PI * k as f32 / n as f32;
            let mut d = phase[k] - spec_prev[k].arg() - omega * hs as f32;
            d -= 2.0 * PI * (d / (2.0 * PI)).round();
            inst[k] = omega + d / hs as f32;
        }
        let real_time = last_a.is_some_and(|l| ((a - l) - hs as f64).abs() < 0.5);
        if last_a.is_none() || real_time {
            phase_out.copy_from_slice(&phase);
        } else {
            // Advance the peaks, and keep each bin in its original relation to the nearest peak
            let peaks: Vec<usize> = (0..bins).filter(|&k| (k < 2 || mag[k] >= mag[k - 1] && mag[k] >= mag[k - 2]) && (k + 2 >= bins || mag[k] >= mag[k + 1] && mag[k] >= mag[k + 2]) && mag[k] > 0.0).collect();
            let advanced: Vec<f32> = peaks.iter().map(|&p| phase_out[p] + inst[p] * hs as f32).collect();
            let mut pi = 0;
            for k in 0..bins {
                while pi + 1 < peaks.len() && (peaks[pi + 1] as i64 - k as i64).abs() < (peaks[pi] as i64 - k as i64).abs() {
                    pi += 1;
                }
                phase_out[k] = match peaks.get(pi) {
                    Some(&p) => advanced[pi] + phase[k] - phase[p],
                    None => phase_out[k] + inst[k] * hs as f32,
                };
            }
            for p in phase_out.iter_mut() {
                *p -= 2.0 * PI * (*p / (2.0 * PI)).round();
            }
        }
        last_a = Some(a);
        for k in 0..bins {
            out_spec[k] = Complex32::from_polar(mag[k], phase_out[k]);
        }
        out_spec[0].im = 0.0;
        out_spec[bins - 1].im = 0.0;
        let _ = ifft.process_with_scratch(&mut out_spec, &mut time, &mut iscratch);
        let at = (center - n as i64 / 2 - base) as usize;
        let scale = 1.0 / (n as f32 * 1.5);
        if at + n <= buf.len() {
            for ((o, t), w) in buf[at..at + n].iter_mut().zip(&time).zip(&window) {
                *o += t * w * scale;
            }
        }
        m += 1;
    }
    buf[n..n + len].to_vec()
}

/// The lowest formant factor (an octave down), which sets the look-ahead.
const FORMANT_LOW: f32 = 0.5;

/// Shifts the pitch and formants of `out` over `s0..s1` with the shared pitch-synchronous
/// engine, guided by the take's known pitch. Rendering off-line gives it full look-ahead: the
/// guide is exact from the first sample of each note, and the input after the span is heard
/// before the span's end is built.
fn shift_pitch(out: &mut [f32], out_from: usize, s0: usize, s1: usize, job: &Job) {
    let sr = job.sample_rate;
    let hop = job.hop;
    let len = s1 - s0;
    let max_period = sr / MIN_F0;
    let mut a = Analysis::with_latency(sr, max_period, latency_with(max_period, FORMANT_LOW), FORMANT_LOW);
    let mut voice = Voice::new(&a);
    let mut formants = FormantShifter::new(sr, max_period);
    let latency = a.latency();
    // The audio before the span, so the marks have settled when it begins
    let lead = latency.min(s0 - out_from);
    let start = s0 - lead;
    let input = |t: usize| out.get(t - out_from).copied().unwrap_or(0.0);
    let mut shifted = vec![0.0f32; len];
    let mut frame = usize::MAX;
    for n in 0..lead + len + latency {
        // The guide for the frame nearest the sample about to arrive
        let t = start + n;
        let k = (t + hop / 2) / hop;
        if k != frame {
            frame = k;
            let f = job.f0.get(k).copied().unwrap_or(0.0);
            a.set_period_at((f > 0.0).then(|| sr / f), a.time());
        }
        a.push(input(t));
        // The output describes the input `latency` samples back
        let Some(u) = (n + start).checked_sub(latency) else { continue };
        let fr = u as f32 / hop as f32;
        let ratio = 2f32.powf(at_frame(job.cents, fr) / 1200.0);
        let formant = 2f32.powf(at_frame(job.formant, fr) / 12.0);
        let y = voice.process_shift_with(&a, Shift::Ratio(ratio), formant, &mut formants);
        if (s0..s1).contains(&u) {
            shifted[u - s0] = y;
        }
    }

    // Crossfade in and out
    let fade = ((sr * 0.01) as usize).min(len / 2).max(1);
    for (i, v) in shifted.iter().enumerate() {
        let w = (i.min(len - 1 - i) as f32 / fade as f32).min(1.0);
        let o = &mut out[s0 - out_from + i];
        *o = *o * (1.0 - w) + v * w;
    }
}

#[cfg(test)]
mod tests {
    use super::super::analysis::tests::{phrase, SR};
    use super::super::analysis::Features;
    use super::*;
    use craft_dsp::pitch::Yin;

    fn job<'a>(take: &'a [f32], src: &'a [f32], b: &'a [bool], cents: &'a [f32], formant: &'a [f32], f0: &'a [f32]) -> Job<'a> {
        Job { take, sample_rate: SR, hop: 240, src, algorithm_b: b, cents, formant, f0, from: 0, to: take.len() }
    }

    fn rms(x: &[f32]) -> f32 {
        (x.iter().map(|v| v * v).sum::<f32>() / x.len() as f32).sqrt()
    }

    #[test]
    fn a_delay_comes_out_untouched() {
        let take = phrase(0.2, 1.0, 0.0, 3.0);
        let frames = take.len() / 240 + 2;
        // The take plays 37 frames (185 ms) late... rendered 37 frames early
        let src: Vec<f32> = (0..frames).map(|i| i as f32 + 37.0).collect();
        let zeros = vec![0.0; frames];
        for b in [false, true] {
            let bs = vec![b; frames];
            let out = render(&job(&take, &src, &bs, &zeros, &zeros, &zeros), &|| false);
            let shift = 37 * 240;
            let err: f32 = (48_000..120_000).map(|i| (out[i] - take[i + shift]).abs()).fold(0.0, f32::max);
            assert!(err < 2e-3, "B {b}: {err}");
        }
    }

    #[test]
    fn stretching_keeps_the_pitch() {
        // Play the take at 80 % speed: same pitch, longer notes
        let take = phrase(0.1, 1.0, 0.0, 3.0);
        let frames = take.len() / 240 + 2;
        let src: Vec<f32> = (0..frames).map(|i| 0.8 * i as f32).collect();
        let zeros = vec![0.0; frames];
        for b in [false, true] {
            let bs = vec![b; frames];
            let out = render(&job(&take, &src, &bs, &zeros, &zeros, &zeros), &|| false);
            // The first note (196 Hz, 0.1 to 0.5 s) now runs 0.125 to 0.625 s
            let mut yin = Yin::new(SR, 70.0, 1000.0);
            let mut f = 0.0;
            for &v in &out[(0.2 * SR) as usize..(0.55 * SR) as usize] {
                if let Some(d) = yin.push(v) {
                    f = d.freq.unwrap_or(0.0);
                }
            }
            assert!((f / 196.0 - 1.0).abs() < 0.01, "B {b}: {f}");
            let level = rms(&out[(0.2 * SR) as usize..(0.55 * SR) as usize]) / rms(&take[(0.15 * SR) as usize..(0.45 * SR) as usize]);
            assert!((0.7..1.4).contains(&level), "B {b}: level {level}");
        }
    }

    #[test]
    fn shifts_pitch_and_keeps_the_level() {
        let take = phrase(0.1, 1.0, 0.0, 3.0);
        let feats = Features::analyze(&take, SR);
        let frames = feats.frames();
        let src: Vec<f32> = (0..frames).map(|i| i as f32).collect();
        let bs = vec![false; frames];
        let zeros = vec![0.0; frames];
        for cents in [-500.0, -100.0, 100.0, 700.0] {
            let shift = vec![cents; frames];
            let out = render(&job(&take, &src, &bs, &shift, &zeros, &feats.f0), &|| false);
            let mut yin = Yin::new(SR, 70.0, 1000.0);
            let mut f = 0.0;
            for &v in &out[(0.15 * SR) as usize..(0.45 * SR) as usize] {
                if let Some(d) = yin.push(v) {
                    f = d.freq.unwrap_or(0.0);
                }
            }
            let want = 196.0 * 2f32.powf(cents / 1200.0);
            assert!((f / want - 1.0).abs() < 0.012, "{cents}: {f} vs {want}");
            let level = rms(&out[(0.15 * SR) as usize..(0.45 * SR) as usize]) / rms(&take[(0.15 * SR) as usize..(0.45 * SR) as usize]);
            assert!((0.6..1.6).contains(&level), "{cents}: level {level}");
        }
    }

    #[test]
    fn formant_shift_keeps_the_pitch() {
        let take = phrase(0.1, 1.0, 0.0, 3.0);
        let feats = Features::analyze(&take, SR);
        let frames = feats.frames();
        let src: Vec<f32> = (0..frames).map(|i| i as f32).collect();
        let bs = vec![false; frames];
        let zeros = vec![0.0; frames];
        let up = vec![4.0; frames];
        let out = render(&job(&take, &src, &bs, &zeros, &up, &feats.f0), &|| false);
        let mut yin = Yin::new(SR, 70.0, 1000.0);
        let mut f = 0.0;
        for &v in &out[(0.15 * SR) as usize..(0.45 * SR) as usize] {
            if let Some(d) = yin.push(v) {
                f = d.freq.unwrap_or(0.0);
            }
        }
        assert!((f / 196.0 - 1.0).abs() < 0.012, "{f}");
    }
}
