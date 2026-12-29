//! Vocal lab: runs dry vocal recordings through the shared tuner and measures the artifacts.
//!
//! `cargo run --release -p craft_tune --example vocal_lab -- <wav or folder> [out folder]`
//!
//! Each take (summed to mono) is run through the tuner in these modes, all at High Quality:
//! - `identity`: graph mode with no correction (every grain re-laid at its own spacing). The
//!   output should be the input, delayed; anything else is the shifter's own damage.
//! - `graph`: graph mode snapping every note to the nearest semitone at once (what B-Pitch and
//!   VocalPitch Pro do with Speed 0), from an offline pitch track of the take.
//! - `hard`: Auto mode, chromatic, Retune 0 (grains spaced at the exact target period).
//! - `auto`: Auto mode at the default settings.
//!
//! For each 30 ms frame (every 10 ms) where the input is clearly pitched, it compares the
//! output's periodicity (the normalized square difference peak, 1 = perfectly periodic) with
//! the input's. Two pitches at once (doubling, chorus) or a smeared cycle lowers it. Frames are
//! labeled as note transitions when the input's pitch moves more than 0.7 semitones within
//! 40 ms either side. For `identity` it also gives the error against the delayed input.
//!
//! With `LAB_LATENCY=live,low,high` the `identity`, `graph`, `hard` and `auto` modes run at each of
//! those latencies. Every mode also reports on consonants (stretches of 20 ms or more of bright
//! noise, found in the recording itself):
//! - for how long after a sung note ends its noise is still cut into pitched grains;
//! - noise grains shifted in all, and, the opposite mistake, clearly periodic grains left alone;
//! - how far the output there is from the delayed input (dB; only High can line up with it).
//!
//! `hard` also gives the drops without the tuner's own steps from note to note (they look rough
//! but are what was asked for), and counts notes under 60 ms.
//!
//! Every mode also reports on breath (pitched frames whose treble is noise: its level, and whether
//! it starts repeating or pulsing at the pitch) and on the level kept in five treble bands.
//!
//! `LAB_BLEED=synth` (drums, bass and guitar made here) or `LAB_BLEED=<wav>` mixes a band into
//! the take at -18, -12 and -6 dB against the voice and reports how the tracked pitch differs
//! from the clean take's. `LAB_SECONDS` limits the length of each take.
//!
//! Several takes run side by side, one process each, on half the processor's cores.
//!
//! The outputs are written as WAVs for listening, and the worst moments are listed by time.

use craft_tune::correct::CorrectSettings;
use craft_tune::detect::VocalRange;
use craft_tune::tuner::{External, LatencyMode, Tuner, TunerSettings};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

/// The output pitch B-Pitch's render asks for, per hop (MIDI, NaN where none), and the hop size:
/// frames where it jumps (a deliberate step) are left out of the comparison.
static INTENDED: Mutex<Option<(Vec<f32>, i64, i64)>> = Mutex::new(None);

const FRAME_S: f32 = 0.03;
const HOP_S: f32 = 0.01;
const PITCHED: f32 = 0.85;
const DROP: f32 = 0.1;

fn read(path: &Path) -> (Vec<f32>, f32) {
    let mut r = hound::WavReader::open(path).expect("open wav");
    let spec = r.spec();
    let ch = spec.channels as usize;
    let raw: Vec<f32> = match spec.sample_format {
        hound::SampleFormat::Float => r.samples::<f32>().map(|s| s.unwrap()).collect(),
        hound::SampleFormat::Int => {
            let scale = 1.0 / (1u64 << (spec.bits_per_sample - 1)) as f32;
            r.samples::<i32>().map(|s| s.unwrap() as f32 * scale).collect()
        }
    };
    let mono = raw.chunks(ch).map(|c| c.iter().sum::<f32>() / ch as f32).collect();
    (mono, spec.sample_rate as f32)
}

fn write(path: &Path, x: &[f32], sr: f32) {
    let spec = hound::WavSpec { channels: 1, sample_rate: sr as u32, bits_per_sample: 32, sample_format: hound::SampleFormat::Float };
    let mut w = hound::WavWriter::create(path, spec).expect("create wav");
    for &s in x {
        w.write_sample(s).unwrap();
    }
    w.finalize().unwrap();
}

/// Periodicity of one frame: (clarity, period in samples) from the normalized square
/// difference function's highest peak after its first zero crossing, or None if silent.
fn nsdf(x: &[f32], min_lag: usize, max_lag: usize) -> Option<(f32, f32)> {
    let n = x.len();
    let energy: f32 = x.iter().map(|v| v * v).sum();
    if energy / (n as f32) < 1e-7 {
        return None;
    }
    let mut v = vec![0.0f32; max_lag + 2];
    for (tau, slot) in v.iter_mut().enumerate().take(max_lag + 2).skip(1) {
        let (mut r, mut m) = (0.0f32, 0.0f32);
        for i in 0..n - tau {
            r += x[i] * x[i + tau];
            m += x[i] * x[i] + x[i + tau] * x[i + tau];
        }
        *slot = if m > 0.0 { 2.0 * r / m } else { 0.0 };
    }
    // The highest peak after the first dip below zero
    let start = (1..=max_lag).find(|&t| v[t] < 0.0).unwrap_or(min_lag).max(min_lag);
    let mut best = (0usize, f32::MIN);
    for t in start..=max_lag {
        if v[t] > v[t - 1] && v[t] >= v[t + 1] && v[t] > best.1 {
            best = (t, v[t]);
        }
    }
    if best.0 == 0 {
        return Some((0.0, 0.0));
    }
    // Prefer the first peak within 90 % of the best (MPM's rule against octave errors)
    for t in start..=max_lag {
        if v[t] > v[t - 1] && v[t] >= v[t + 1] && v[t] >= 0.9 * best.1 {
            let (a, b, c) = (v[t - 1], v[t], v[t + 1]);
            let den = a - 2.0 * b + c;
            let frac = if den.abs() > 1e-9 { 0.5 * (a - c) / den } else { 0.0 };
            return Some((b, t as f32 + frac));
        }
    }
    Some((best.1, best.0 as f32))
}

struct Frame {
    clarity: f32,
    period: f32,
}

fn analyze(x: &[f32], sr: f32) -> Vec<Option<Frame>> {
    let len = (FRAME_S * sr) as usize;
    let hop = (HOP_S * sr) as usize;
    let (min_lag, max_lag) = ((sr / 900.0) as usize, (sr / 70.0) as usize);
    let mut out = Vec::new();
    let mut i = 0;
    while i + len < x.len() {
        out.push(nsdf(&x[i..i + len], min_lag, max_lag).map(|(clarity, period)| Frame { clarity, period }));
        i += hop;
    }
    out
}

fn semis(p: f32) -> f32 {
    12.0 * (1.0 / p).log2()
}

struct Report {
    pitched: usize,
    drops: usize,
    drops_trans: usize,
    trans: usize,
    mean_drop: f32,
    mean_drop_trans: f32,
    worst: Vec<(f32, f32, bool)>,
}

fn compare(inp: &[Option<Frame>], out: &[Option<Frame>]) -> Report {
    // Transition frames: the input pitch moves more than 0.7 semitones within 4 frames
    let pitch: Vec<Option<f32>> = inp.iter().map(|f| f.as_ref().filter(|f| f.clarity > PITCHED).map(|f| semis(f.period))).collect();
    let is_trans = |k: usize| {
        let lo = k.saturating_sub(4);
        let hi = (k + 4).min(pitch.len() - 1);
        let vals: Vec<f32> = pitch[lo..=hi].iter().flatten().copied().collect();
        if vals.len() < 2 {
            return false;
        }
        let (mn, mx) = vals.iter().fold((f32::MAX, f32::MIN), |(a, b), &v| (a.min(v), b.max(v)));
        mx - mn > 0.7
    };
    let mut r = Report { pitched: 0, drops: 0, drops_trans: 0, trans: 0, mean_drop: 0.0, mean_drop_trans: 0.0, worst: Vec::new() };
    let (mut sum, mut sum_t) = (0.0, 0.0);
    for k in 0..inp.len().min(out.len()) {
        let (Some(a), Some(b)) = (&inp[k], &out[k]) else { continue };
        if a.clarity < PITCHED {
            continue;
        }
        r.pitched += 1;
        let d = (a.clarity - b.clarity).max(0.0);
        let t = is_trans(k);
        sum += d;
        if t {
            r.trans += 1;
            sum_t += d;
        }
        if d > DROP {
            r.drops += 1;
            if t {
                r.drops_trans += 1;
            }
        }
        r.worst.push((k as f32 * HOP_S, d, t));
    }
    r.mean_drop = sum / r.pitched.max(1) as f32;
    r.mean_drop_trans = sum_t / r.trans.max(1) as f32;
    r.worst.sort_by(|a, b| b.1.total_cmp(&a.1));
    // Keep the worst moments at least 0.3 s apart
    let mut kept: Vec<(f32, f32, bool)> = Vec::new();
    for w in &r.worst {
        if kept.len() >= 8 {
            break;
        }
        if kept.iter().all(|k| (k.0 - w.0).abs() > 0.3) {
            kept.push(*w);
        }
    }
    r.worst = kept;
    r
}

/// Error of the identity output against the delayed input, per pitched frame (dB below the
/// input), summarized.
fn identity_error(x: &[f32], y: &[f32], lat: usize, sr: f32, inp: &[Option<Frame>]) -> (f32, f32) {
    let len = (FRAME_S * sr) as usize;
    let hop = (HOP_S * sr) as usize;
    let mut errs = Vec::new();
    for (k, f) in inp.iter().enumerate() {
        if !f.as_ref().is_some_and(|f| f.clarity > PITCHED) {
            continue;
        }
        let i = k * hop;
        if i + len + lat >= y.len() {
            break;
        }
        let (mut s, mut e) = (0.0f64, 0.0f64);
        for j in i..i + len {
            let d = (y[j + lat] - x[j]) as f64;
            s += (x[j] as f64).powi(2);
            e += d * d;
        }
        if s > 0.0 {
            errs.push((10.0 * (e / s).max(1e-12).log10()) as f32);
        }
    }
    errs.sort_by(|a, b| a.total_cmp(b));
    let median = errs.get(errs.len() / 2).copied().unwrap_or(0.0);
    let p95 = errs.get(errs.len() * 95 / 100).copied().unwrap_or(0.0);
    (median, p95)
}

/// For each pitched frame: the delay (samples, relative to the reported latency) at which the
/// output best matches the input, and the error there (dB). Shows whether the identity output
/// is the input shifted in time (a wandering offset) or really changed.
fn lag_track(x: &[f32], y: &[f32], lat: usize, sr: f32, inp: &[Option<Frame>]) -> Vec<(f32, i32, f32)> {
    let len = (FRAME_S * sr) as usize;
    let hop = (HOP_S * sr) as usize;
    let reach = 600i64;
    let mut out = Vec::new();
    for (k, f) in inp.iter().enumerate() {
        if !f.as_ref().is_some_and(|f| f.clarity > PITCHED) {
            continue;
        }
        let i = k * hop;
        if (i + lat) < reach as usize {
            continue;
        }
        if i + len + lat + reach as usize >= y.len() {
            break;
        }
        let s: f64 = x[i..i + len].iter().map(|v| (*v as f64).powi(2)).sum();
        let mut best = (0i64, f64::MAX);
        for d in -reach..=reach {
            let base = (i + lat) as i64 + d;
            let mut e = 0.0f64;
            for j in 0..len {
                let v = (y[(base + j as i64) as usize] - x[i + j]) as f64;
                e += v * v;
            }
            if e < best.1 {
                best = (d, e);
            }
        }
        out.push((k as f32 * HOP_S, best.0 as i32, (10.0 * (best.1 / s).max(1e-12).log10()) as f32));
    }
    out
}

/// A stretch of bright noise (samples).
struct Consonant {
    from: usize,
    to: usize,
}

/// Stretches of at least 20 ms where 5 ms frames have most of their energy up high (a mean
/// frequency above 3.3 kHz), within 43 dB of the loudest moment.
fn consonants(x: &[f32], sr: f32) -> Vec<Consonant> {
    let ms = (sr / 1000.0) as usize;
    let sums: Vec<(f32, f32)> = (0..(x.len() - 1) / ms).map(|k| (k * ms..(k + 1) * ms).fold((0.0, 0.0), |(e, d), i| (e + x[i] * x[i], d + (x[i + 1] - x[i]).powi(2)))).collect();
    let loudest = sums.iter().map(|s| s.0).fold(0.0, f32::max);
    let bright: Vec<bool> = sums
        .windows(5)
        .map(|w| {
            let (e, d) = w.iter().fold((1e-12, 0.0), |a, s| (a.0 + s.0, a.1 + s.1));
            e > 5.0 * 5e-5 * loudest && (d / e).sqrt() / std::f32::consts::TAU * sr > 3300.0
        })
        .collect();
    let mut out = Vec::new();
    let mut k = 0;
    while k < bright.len() {
        if !bright[k] {
            k += 1;
            continue;
        }
        let from = k;
        while k < bright.len() && bright[k..(k + 4).min(bright.len())].iter().any(|b| *b) {
            k += 1;
        }
        if k - from >= 20 {
            out.push(Consonant { from: from * ms + 5 * ms / 2, to: k * ms + 5 * ms / 2 });
        }
    }
    out
}

/// How well the cycles either side of `at` match, at a period near `period`.
fn repeats(x: &[f32], at: usize, period: f32) -> f32 {
    let p = period.round() as usize;
    (p - p / 12..=p + p / 12)
        .step_by((p / 60).max(1))
        .map(|q| {
            if at < q || at + q > x.len() {
                return 1.0;
            }
            let (mut ab, mut aa, mut bb) = (0.0f32, 1e-12f32, 1e-12f32);
            for (a, b) in x[at - q..at].iter().zip(&x[at..at + q]) {
                ab += a * b;
                aa += a * a;
                bb += b * b;
            }
            ab / (aa * bb).sqrt()
        })
        .fold(0.0, f32::max)
}

/// What the grains did around consonants (see the top of the file).
fn consonant_report(x: &[f32], y: &[f32], sr: f32, grains: &[craft_dsp::psola::lab::Grain]) -> String {
    let ms = sr / 1000.0;
    let mut g: Vec<_> = grains.iter().filter(|g| g.mark >= 0.0 && (g.mark as usize) < x.len()).collect();
    g.sort_by(|a, b| a.mark.total_cmp(&b.mark));
    let within = |from: f64, to: f64| &g[g.partition_point(|g| g.mark < from)..g.partition_point(|g| g.mark < to)];
    let found = consonants(x, sr);
    let mut after = Vec::new();
    let mut noise = 0;
    let (mut same, mut off) = (0.0f64, 0.0f64);
    let mut worst = (0.0f32, 0.0f32);
    for c in &found {
        let inside = within(c.from as f64, c.to as f64);
        let sung_before = within(c.from as f64 - 40.0 * ms as f64, c.from as f64).iter().any(|g| g.voiced);
        let (mut last, mut going) = (c.from as f32, true);
        for g in inside {
            if !g.voiced {
                going = false;
            } else if repeats(x, g.mark as usize, g.period) < 0.4 {
                noise += 1;
                if going {
                    last = g.mark as f32 + g.period / 2.0;
                }
            }
        }
        if sung_before {
            let t = (last - c.from as f32) / ms;
            after.push(t);
            if t > worst.0 {
                worst = (t, c.from as f32 / sr);
            }
        }
        // Past the first 15 ms, against the input
        for i in c.from + (15.0 * ms) as usize..c.to.min(y.len()) {
            same += (x[i] as f64).powi(2);
            off += (x[i] as f64 - y[i] as f64).powi(2);
        }
    }
    let dropped = g.iter().filter(|g| !g.voiced && x[(g.mark as usize).saturating_sub(200)..(g.mark as usize + 200).min(x.len())].iter().any(|v| v.abs() > 0.02) && repeats(x, g.mark as usize, g.period) > 0.85).count();
    let over = |t: f32| after.iter().filter(|v| **v > t).count();
    format!(
        "           consonants: {} after a note, still shifted >10 ms {}, >20 ms {} (worst {:.0} ms at {:.2} s); noise grains shifted {noise}; periodic grains left alone {dropped} of {}; off the input {:.1} dB",
        after.len(),
        over(10.0),
        over(20.0),
        worst.0,
        worst.1,
        g.len(),
        10.0 * (off / same.max(1e-12)).max(1e-12).log10()
    )
}

/// What happened to breath: frames where the voice is pitched but its treble (above 5 kHz) is
/// noise. A shifter that lays the same noise down cycle after cycle makes it repeat and pulse at
/// the pitch (a buzz); grains that don't line up make it quieter.
fn breath_report(x: &[f32], y: &[f32], sr: f32, inp: &[Option<Frame>], out: &[Option<Frame>]) -> String {
    let treble = |v: &[f32]| {
        let mut f = [craft_dsp::filter::Svf::default(), craft_dsp::filter::Svf::default()];
        for (f, q) in f.iter_mut().zip([0.541, 1.307]) {
            f.set(5000.0, q, sr);
        }
        v.iter().map(|s| f.iter_mut().fold(*s, |s, f| f.highpass(s))).collect::<Vec<f32>>()
    };
    let (hx, hy) = (treble(x), treble(y));
    let (len, hop) = ((FRAME_S * sr) as usize, (HOP_S * sr) as usize);
    // Level, how well it repeats a cycle later, and how much it pulses at the pitch
    let measure = |h: &[f32], i: usize, period: f32| {
        let p = period.round() as usize;
        let e: f32 = h[i..i + len].iter().map(|v| v * v).sum::<f32>() + 1e-12;
        // (in 10 ms pieces, each at its own best lag: high harmonics of a moving pitch don't
        // line up over a whole frame, and would pass for noise)
        let piece = (0.01 * sr) as usize;
        let rep = (0..3)
            .map(|k| {
                let a = i + k * piece;
                (p - p / 25 - 1..=p + p / 25 + 1)
                    .map(|q| {
                        let (mut ab, mut aa, mut bb) = (0.0f32, 1e-12f32, 1e-12f32);
                        for j in a..(a + piece).min(h.len() - q) {
                            ab += h[j] * h[j + q];
                            aa += h[j] * h[j];
                            bb += h[j + q] * h[j + q];
                        }
                        ab / (aa * bb).sqrt()
                    })
                    .fold(0.0, f32::max)
            })
            .sum::<f32>()
            / 3.0;
        // (over a whole number of cycles)
        let n = (len as f32 / period).floor() * period;
        let (mut c, mut d, mut ew) = (0.0f32, 0.0f32, 1e-12f32);
        for (j, v) in h[i..i + n as usize].iter().enumerate() {
            let a = std::f32::consts::TAU * j as f32 / period;
            c += v * v * a.cos();
            d += v * v * a.sin();
            ew += v * v;
        }
        (10.0 * (e / len as f32).log10(), rep, 2.0 * (c * c + d * d).sqrt() / ew)
    };
    let mut n = 0;
    let mut sum = [0.0f32; 5];
    let (mut buzz, mut pitched) = (0, 0);
    for k in 0..inp.len().min(out.len()) {
        let (Some(a), Some(b)) = (&inp[k], &out[k]) else { continue };
        if a.clarity < PITCHED || b.clarity < PITCHED || k * hop + len >= hx.len().min(hy.len()) {
            continue;
        }
        pitched += 1;
        let (lx, rx, mx) = measure(&hx, k * hop, a.period);
        if lx < -65.0 || rx > 0.35 {
            continue;
        }
        let (ly, ry, my) = measure(&hy, k * hop, b.period);
        n += 1;
        for (s, v) in sum.iter_mut().zip([ly - lx, rx, ry, mx, my]) {
            *s += v;
        }
        buzz += (ry > 0.5) as usize;
    }
    let m = sum.map(|v| v / n.max(1) as f32);
    format!("  breath: {n} of {pitched} frames; level {:+.2} dB; repeats {:.3} -> {:.3}; pulses {:.3} -> {:.3}; buzzing {buzz} ({:.1} %)", m[0], m[1], m[2], m[3], m[4], 100.0 * buzz as f32 / n.max(1) as f32)
}

/// The output's level against the input's in treble bands, over the pitched frames (dB).
fn treble_report(x: &[f32], y: &[f32], sr: f32, inp: &[Option<Frame>]) -> String {
    let (len, hop) = ((FRAME_S * sr) as usize, (HOP_S * sr) as usize);
    let bands: Vec<String> = [(2000.0, 4000.0), (4000.0, 8000.0), (8000.0, 12000.0), (12000.0, 16000.0), (16000.0, 20000.0)]
        .iter()
        .map(|&(lo, hi)| {
            let level = |v: &[f32]| {
                let mut f = [craft_dsp::filter::Svf::default(); 4];
                for (k, q) in [0.541, 1.307].into_iter().enumerate() {
                    f[k].set(lo, q, sr);
                    f[k + 2].set(hi, q, sr);
                }
                let h: Vec<f32> = v.iter().map(|s| { let a = f[0].highpass(*s); let a = f[1].highpass(a); let a = f[2].lowpass(a); f[3].lowpass(a) }).collect();
                inp.iter().enumerate().filter(|(k, f)| f.as_ref().is_some_and(|f| f.clarity > PITCHED) && k * hop + len < x.len().min(y.len())).map(|(k, _)| h[k * hop..k * hop + len].iter().map(|v| (v * v) as f64).sum::<f64>()).sum::<f64>()
            };
            format!("{:.0}-{:.0}k {:+.2}", lo / 1000.0, hi / 1000.0, 10.0 * (level(y) / level(x).max(1e-12)).log10())
        })
        .collect();
    format!("  treble: {}", bands.join("  "))
}

/// A band for `n` samples: kick, snare and hats at 110 BPM, an eighth-note bass and strummed
/// guitar chords.
fn synth_band(n: usize, sr: f32) -> Vec<f32> {
    let beat = 60.0 / 110.0;
    let chords = [[110.0f32, 164.8, 220.0, 277.2], [146.8, 220.0, 293.7, 370.0], [98.0, 146.8, 196.0, 246.9], [82.4, 123.5, 164.8, 207.7]];
    let mut seed = 7u32;
    (0..n)
        .map(|i| {
            let t = i as f32 / sr;
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            let white = seed as f32 / u32::MAX as f32 * 2.0 - 1.0;
            let chord = chords[(t / (4.0 * beat)) as usize % 4];
            let (b, e) = (t % (2.0 * beat), t % (0.5 * beat));
            let tone = |f: f32, t: f32, d: f32, h: usize| (1..=h).map(|k| (std::f32::consts::TAU * f * k as f32 * t).sin() * (-t * d * k as f32).exp() / k as f32).sum::<f32>();
            let kick = (std::f32::consts::TAU * (50.0 * b + 4.0 * (1.0 - (-b * 30.0).exp()))).sin() * (-b * 9.0).exp();
            let s = (t + beat) % (2.0 * beat);
            let snare = (0.8 * white + 0.4 * (std::f32::consts::TAU * 190.0 * s).sin()) * (-s * 18.0).exp();
            let hat = 0.3 * white * (-e * 60.0).exp();
            let strum: f32 = chord.iter().enumerate().map(|(k, f)| { let u = t % beat - 0.012 * k as f32; if u > 0.0 { tone(*f, u, 1.5, 6) } else { 0.0 } }).sum();
            0.8 * kick + 0.6 * snare + hat + 0.5 * tone(chord[0] * 0.5, e, 3.0, 5) + 0.25 * strum
        })
        .collect()
}

/// Counts the tuner's notes under 60 ms: a blip to a note on the way to another (or back to the
/// same one), which hard tuning makes audible.
fn short_notes(notes: &[Option<i32>], hop_s: f32) {
    let (mut all, mut back, mut passing) = (0, 0, 0);
    let mut runs: Vec<(Option<i32>, usize, usize)> = Vec::new();
    for (i, n) in notes.iter().enumerate() {
        match runs.last_mut() {
            Some(r) if r.0 == *n => r.2 += 1,
            _ => runs.push((*n, i, 1)),
        }
    }
    let mut at = Vec::new();
    for w in runs.windows(3) {
        let (Some(a), Some(b), Some(c)) = (w[0].0, w[1].0, w[2].0) else { continue };
        if (w[1].2 as f32 * hop_s) < 0.06 {
            if a == c {
                back += 1
            } else {
                passing += 1
            }
            at.push(format!("{:.2}:{a}>{b}>{c}/{:.0}", w[1].1 as f32 * hop_s, w[1].2 as f32 * hop_s * 1000.0));
        }
    }
    all += runs.iter().filter(|r| r.0.is_some()).count();
    println!("  short notes: {} of {all} (there and back {back}, passing {passing})", back + passing);
    if std::env::var("LAB_DIP_TIMES").is_ok() {
        println!("SHORT {}", at.join(" "));
        let long: Vec<String> = runs.iter().filter(|r| r.0.is_some() && r.2 as f32 * hop_s >= 0.08).map(|r| format!("{:.3}:{}:{:.0}", r.1 as f32 * hop_s, r.0.unwrap(), r.2 as f32 * hop_s * 1000.0)).collect();
        println!("LONG {}", long.join(" "));
    }
}

/// The pitch the tuner follows, per hop.
fn tracked(x: &[f32], sr: f32) -> Vec<Option<f32>> {
    let mut t = Tuner::new(sr, 1);
    t.set(&settings(None, LatencyMode::Live));
    let (mut out, mut last) = (Vec::new(), 0);
    for v in x {
        t.process(&mut [*v]);
        if t.hops() != last {
            last = t.hops();
            out.push(t.meters().detected);
        }
    }
    out
}

/// Tracking with a band mixed in, against the clean take (only where there is some voice).
fn bleed_report(x: &[f32], sr: f32, source: &str) {
    let band = if source == "synth" { synth_band(x.len(), sr) } else { read(Path::new(source)).0 };
    let rms = |v: &[f32]| {
        let loud: Vec<f32> = v.chunks(2048).map(|c| c.iter().map(|s| s * s).sum::<f32>() / c.len() as f32).filter(|e| *e > 1e-5).collect();
        (loud.iter().sum::<f32>() / loud.len().max(1) as f32).sqrt()
    };
    let gain = rms(x) / rms(&band).max(1e-9);
    let clean = tracked(x, sr);
    let alone = tracked(&band.iter().map(|v| v * gain * 0.25).collect::<Vec<_>>(), sr);
    println!("  band alone (-12 dB): tuned {:>4.1} % of the time", 100.0 * alone.iter().flatten().count() as f32 / alone.len().max(1) as f32);
    for db in [-18.0f32, -12.0, -6.0] {
        let g = gain * 10f32.powf(db / 20.0);
        let mix: Vec<f32> = x.iter().enumerate().map(|(i, v)| v + g * band[i % band.len()]).collect();
        let (mut sung, mut lost, mut wrong, mut rests, mut false_voice) = (0, 0, 0, 0, 0);
        for (a, b) in clean.iter().zip(tracked(&mix, sr)) {
            match (a, b) {
                (Some(_), None) => { sung += 1; lost += 1 }
                (Some(a), Some(b)) => { sung += 1; wrong += ((a - b).abs() > 0.5) as usize }
                (None, b) => { rests += 1; false_voice += b.is_some() as usize }
            }
        }
        let pc = |a: usize, b: usize| 100.0 * a as f32 / b.max(1) as f32;
        println!("  bleed {db:>3} dB   sung: lost {:>4.1} %, wrong pitch {:>4.1} %   rests: tuned anyway {:>4.1} %", pc(lost, sung), pc(wrong, sung), pc(false_voice, rests));
    }
}

fn settings(retune: Option<f32>, latency: LatencyMode) -> TunerSettings {
    let mut s = TunerSettings { range: VocalRange::AltoTenor, latency, ..Default::default() };
    if let Some(r) = retune {
        s.correct = CorrectSettings { retune_s: r, preserve_vibrato: false, ..Default::default() };
    }
    s
}

/// The input's pitch (MIDI) at every sample, from the frame analysis (None where unpitched).
fn pitch_curve(inp: &[Option<Frame>], n: usize, sr: f32) -> Vec<Option<f32>> {
    let hop = (HOP_S * sr) as usize;
    let half = (FRAME_S * sr) as usize / 2;
    (0..n)
        .map(|i| {
            let k = i.saturating_sub(half) / hop;
            inp.get(k)?.as_ref().filter(|f| f.clarity > PITCHED).map(|f| 69.0 + 12.0 * (sr / f.period / 440.0).log2())
        })
        .collect()
}

/// B-Pitch's path: a scan pass (the tuner as sung, its detected pitch stored per hop at the
/// moment output), the scan cut into notes with the default settings, the correction rendered,
/// then a playback pass driven by it.
fn run_bpitch(x: &[f32], sr: f32) -> (Vec<f32>, usize) {
    use craft_tune::graph::Track;
    use craft_tune::segment::{self, NoteParams, SegParams};
    let s = settings(Some(0.0), LatencyMode::High);
    let lat = Tuner::latency_for(&s, sr);
    let hop = (craft_tune::tuner::HOP_S * sr).round() as i64;
    let hop_s = hop as f32 / sr;
    let mut t = Tuner::new(sr, 1);
    t.set(&s);
    let mut track = Track::default();
    let mut last = 0;
    for i in 0..x.len() + lat {
        t.set_external(Some(External::default()));
        let mut v = [x.get(i).copied().unwrap_or(0.0)];
        t.process(&mut v);
        if t.hops() != last {
            last = t.hops();
            if let Some(at) = (i as i64).checked_sub(lat as i64).filter(|a| *a >= 0) {
                track.write(at.div_euclid(hop), t.meters().detected, 0.0, 0.0);
            }
        }
    }
    // How far the scanned pitch trails the voice: compare it, shifted by k hops, with each
    // voiced grain's own measured cycle (the truth at that moment)
    if std::env::var("LAB_TRACK_LAG").is_ok() {
        let grains = craft_dsp::psola::lab::take();
        let midi = |per: f64| 69.0 + 12.0 * (sr as f64 / per / 440.0).log2();
        for k in (0i64..=24).step_by(2) {
            let (mut e, mut n, mut e_moving, mut n_moving) = (0.0f64, 0, 0.0f64, 0);
            for w in grains.windows(3) {
                let g = &w[1];
                if !g.voiced || !(w[0].voiced && w[2].voiced) {
                    continue;
                }
                // Grain time in input time is its mark; the track is indexed by output time,
                // which in identity is the same moment
                let h = (g.mark as i64).div_euclid(hop) + k;
                let Some(tp) = track.pitch_at(h) else { continue };
                let truth = midi(g.period as f64);
                let speed = (midi(w[2].period as f64) - midi(w[0].period as f64)).abs() / ((w[2].mark - w[0].mark) / sr as f64);
                let d = (tp as f64 - truth).abs();
                if d > 1.5 {
                    continue;
                }
                e += d;
                n += 1;
                if speed > 15.0 {
                    e_moving += d;
                    n_moving += 1;
                }
            }
            println!("    track shifted {k:+} hops: mean |error| {:.3} st, while moving > 15 st/s {:.3} st ({n_moving} grains)", e / n.max(1) as f64, e_moving / n_moving.max(1) as f64);
        }
    }
    let vib = segment::detect_vibrato(&track, hop_s);
    let mut id = 0;
    let grid = craft_tune::grid::Grid::default();
    let env = |k: &str, d: f32| std::env::var(k).ok().and_then(|v| v.parse().ok()).unwrap_or(d);
    let params = NoteParams { speed_ms: env("LAB_SPEED_MS", 15.0), transition_ms: env("LAB_TRANS_MS", 120.0), ..NoteParams::default() };
    let mut notes = segment::segment(&track, &vib, track.start, track.end(), &grid, &SegParams::default(), &params, hop_s, &mut id);
    segment::tidy(&mut notes);
    let render = segment::render(&track, &notes, &[], hop_s);
    *INTENDED.lock().unwrap() = Some((render.output.clone(), render.start, hop));
    let mut t = Tuner::new(sr, 1);
    t.set(&s);
    let mut y = Vec::with_capacity(x.len() + lat);
    for i in 0..x.len() + lat {
        let ext = match (i as i64).checked_sub(lat as i64) {
            Some(at) => {
                let (change, formant) = render.at(at as f64 / hop as f64);
                External { change, formant }
            }
            None => External::default(),
        };
        t.set_external(Some(ext));
        let mut v = [x.get(i).copied().unwrap_or(0.0)];
        t.process(&mut v);
        y.push(v[0]);
    }
    (y, lat)
}

fn run(x: &[f32], sr: f32, mode: &str, latency: LatencyMode, inp: &[Option<Frame>]) -> (Vec<f32>, usize) {
    if mode == "bpitch" {
        return run_bpitch(x, sr);
    }
    let s = match mode {
        "hard" => settings(Some(0.0), latency),
        "auto" => settings(None, latency),
        // Moved well away from the note, as a harmony or a transposition is
        "up4" => TunerSettings { transpose: 4.0, ..settings(Some(0.0), latency) },
        "down4" => TunerSettings { transpose: -4.0, ..settings(Some(0.0), latency) },
        _ => settings(Some(0.0), latency),
    };
    let mut t = Tuner::new(sr, 1);
    t.set(&s);
    let lat = Tuner::latency_for(&s, sr); // latency() still reports the old slot until the switch fade ends
    let curve = if mode == "graph" { pitch_curve(inp, x.len(), sr) } else { Vec::new() };
    let mut y = Vec::with_capacity(x.len() + lat);
    let (mut asked, mut notes, mut hops) = (Vec::new(), Vec::new(), 0);
    for i in 0..x.len() + lat {
        match mode {
            "identity" => t.set_external(Some(External { change: 0.0, formant: 0.0 })),
            "graph" => {
                // The correction for the moment being output (the latency back)
                let at = i.checked_sub(lat);
                let change = at.and_then(|a| curve.get(a).copied().flatten()).map(|m| m.round() - m).unwrap_or(0.0);
                t.set_external(Some(External { change, formant: 0.0 }));
            }
            _ => {}
        }
        let mut s = [x.get(i).copied().unwrap_or(0.0)];
        t.process(&mut s);
        y.push(s[0]);
        if mode == "hard" && t.hops() != hops {
            hops = t.hops();
            if i >= lat {
                asked.push(t.meters().output.unwrap_or(f32::NAN));
                notes.push(t.meters().target);
            }
        }
    }
    if mode == "hard" {
        short_notes(&notes, craft_tune::tuner::HOP_S);
        *INTENDED.lock().unwrap() = Some((asked, 0, (craft_tune::tuner::HOP_S * sr).round() as i64));
    }
    (y, lat)
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let src = PathBuf::from(args.first().map(String::as_str).unwrap_or("test-audio/vocals"));
    let out_dir = PathBuf::from(args.get(1).map(String::as_str).unwrap_or("test-audio/out"));
    let modes: Vec<String> = std::env::var("LAB_MODES").map(|m| m.split(',').map(String::from).collect()).unwrap_or_else(|_| ["identity", "graph", "hard", "auto"].map(String::from).to_vec());
    let max_s: f32 = std::env::var("LAB_SECONDS").ok().and_then(|v| v.parse().ok()).unwrap_or(f32::MAX);
    std::fs::create_dir_all(&out_dir).unwrap();
    let files: Vec<PathBuf> = if src.is_dir() {
        let mut v: Vec<PathBuf> = std::fs::read_dir(&src).unwrap().filter_map(|e| e.ok().map(|e| e.path())).filter(|p| p.extension().is_some_and(|e| e.eq_ignore_ascii_case("wav"))).collect();
        v.sort();
        v
    } else {
        vec![src]
    };
    let tag = std::env::var("LAB_TAG").unwrap_or_default();
    if std::env::var("LAB_ONSET").is_ok() {
        // A tone burst after silence: where does it start in the identity output?
        let sr = 44_100.0;
        for f0 in [110.0f32, 220.0, 440.0] {
            let x: Vec<f32> = (0..(2.0 * sr) as usize)
                .map(|i| {
                    let t = i as f32 / sr - 1.0;
                    if t < 0.0 { 0.0 } else { (1..8).map(|k| (std::f32::consts::TAU * f0 * k as f32 * t).sin() / k as f32).sum::<f32>() * 0.2 }
                })
                .collect();
            let (y, lat) = run(&x, sr, "identity", LatencyMode::High, &[]);
            let first = |v: &[f32]| v.iter().position(|s| s.abs() > 0.02).unwrap();
            // Steady-state lag: best match over a late stretch
            let i = (1.5 * sr) as usize;
            let mut best = (0usize, f32::MAX);
            for d in 0..3000 {
                let e: f32 = (0..2000).map(|j| (y[i + j + d] - x[i + j]).powi(2)).sum();
                if e < best.1 {
                    best = (d, e);
                }
            }
            println!("{f0} Hz: reported latency {lat}, onset delay {}, steady best lag {} (period {:.0})", first(&y) as i64 - first(&x) as i64, best.0, sr / f0);
        }
        return;
    }
    // Several takes: one process each (the grain trace is shared within a process)
    let index = std::env::var("LAB_INDEX").ok().and_then(|v| v.parse::<usize>().ok());
    if files.len() > 1 {
        let at_once = std::thread::available_parallelism().map_or(1, |c| c.get() / 2).max(1);
        for (start, group) in files.chunks(at_once).enumerate() {
            let jobs: Vec<_> = group
                .iter()
                .enumerate()
                .map(|(k, f)| {
                    let mut c = std::process::Command::new(std::env::current_exe().unwrap());
                    c.arg(f).arg(&out_dir).env("LAB_INDEX", (start * at_once + k).to_string());
                    c.stdout(std::process::Stdio::piped()).spawn().expect("start a take")
                })
                .collect();
            for j in jobs {
                let out = j.wait_with_output().unwrap();
                print!("{}", String::from_utf8_lossy(&out.stdout));
                assert!(out.status.success(), "a take failed");
            }
        }
        return;
    }
    let latencies: Vec<String> = std::env::var("LAB_LATENCY").unwrap_or_else(|_| "high".into()).split(',').map(String::from).collect();
    let runs: Vec<(&String, &String)> = modes.iter().flat_map(|m| latencies.iter().filter(move |l| m != "bpitch" || *l == "high").map(move |l| (m, l))).collect();
    for (n, f) in files.iter().enumerate() {
        let n = index.unwrap_or(n);
        let (mut x, sr) = read(f);
        x.truncate((max_s * sr) as usize);
        let inp = analyze(&x, sr);
        println!("== [{}] {} ({:.1} s)", n + 1, f.file_name().unwrap().to_string_lossy(), x.len() as f32 / sr);
        if let Ok(source) = std::env::var("LAB_BLEED") {
            bleed_report(&x, sr, &source);
        }
        for (mode, latency) in runs.iter().copied() {
            let (tag, latency) = match latency.as_str() {
                "live" => (format!("_live{tag}"), LatencyMode::Live),
                "low" => (format!("_low{tag}"), LatencyMode::Low),
                "high" => (tag.clone(), LatencyMode::High),
                l => panic!("LAB_LATENCY: {l}?"),
            };
            if latencies.len() > 1 {
                println!("  {latency:?}:");
            }
            craft_dsp::psola::lab::start();
            let (y, lat) = run(&x, sr, mode, latency, &inp);
            let grains = craft_dsp::psola::lab::take();
            // LAB_GRAINS="file:mode:from:to" lists the grains laid down then (seconds)
            if let Ok(d) = std::env::var("LAB_GRAINS") {
                let p: Vec<&str> = d.split(':').collect();
                if p[0] == (n + 1).to_string() && p[1] == mode {
                    let (from, to): (f64, f64) = (p[2].parse().unwrap(), p[3].parse().unwrap());
                    let midi = |per: f64| 69.0 + 12.0 * (sr as f64 / per / 440.0).log2();
                    println!("    out s     mark s   offset  mark per (midi)   spacing (midi)   guide (midi)  voiced");
                    for g in grains.iter().filter(|g| g.at / sr as f64 >= from && g.at / (sr as f64) < to) {
                        println!(
                            "    {:.4}  {:.4}  {:6.1}  {:6.1} ({:5.2})   {:6.1} ({:5.2})   {:6.1} ({:5.2})  {}",
                            g.at / sr as f64,
                            g.mark / sr as f64,
                            g.at - g.mark,
                            g.period,
                            midi(g.period as f64),
                            g.spacing,
                            midi(g.spacing),
                            g.guide,
                            midi(g.guide as f64),
                            g.voiced
                        );
                    }
                }
            }
            let aligned = &y[lat..];
            let out = analyze(aligned, sr);
            let mut r = compare(&inp, &out);
            if mode == "bpitch" || mode == "hard" {
                // Leave out frames where the intended output itself jumps (a deliberate step)
                if let Some((curve, start, hop)) = INTENDED.lock().unwrap().take() {
                    let frame = (FRAME_S * sr) as i64;
                    let step = |k: usize| {
                        let a = (k as f32 * HOP_S * sr) as i64;
                        let vals: Vec<f32> = (a..a + frame).step_by(hop as usize).filter_map(|t| curve.get((t / hop - start).max(0) as usize).copied()).filter(|v| v.is_finite()).collect();
                        let (mn, mx) = vals.iter().fold((f32::MAX, f32::MIN), |(a, b), &v| (a.min(v), b.max(v)));
                        vals.len() > 1 && mx - mn > 0.5
                    };
                    let kept: Vec<Option<Frame>> = out.iter().enumerate().map(|(k, f)| if step(k) { None } else { f.as_ref().map(|f| Frame { clarity: f.clarity, period: f.period }) }).collect();
                    let skipped = out.len() - kept.iter().filter(|f| f.is_some()).count();
                    let r2 = compare(&inp, &kept);
                    println!("  {mode:<8} without deliberate steps ({skipped} frames out): drops {} ({:.1} %), at transitions {} of {} ({:.1} %)", r2.drops, 100.0 * r2.drops as f32 / r2.pitched.max(1) as f32, r2.drops_trans, r2.trans, 100.0 * r2.drops_trans as f32 / r2.trans.max(1) as f32);
                    r.worst = r2.worst;
                    if std::env::var("LAB_DIP_TIMES").is_ok() {
                        let at: Vec<String> = (0..inp.len().min(kept.len())).filter(|&k| matches!((&inp[k], &kept[k]), (Some(a), Some(b)) if a.clarity >= PITCHED && a.clarity - b.clarity > DROP)).map(|k| format!("{:.2}", k as f32 * HOP_S)).collect();
                        println!("DIPS {}", at.join(" "));
                    }
                }
            }
            print!(
                "  {mode:<8} pitched {:>5}  drops>{DROP} {:>4} ({:>4.1} %)  transitions: {:>4} drops of {:>4} ({:>4.1} %)  mean drop {:.3} / at transitions {:.3}",
                r.pitched,
                r.drops,
                100.0 * r.drops as f32 / r.pitched.max(1) as f32,
                r.drops_trans,
                r.trans,
                100.0 * r.drops_trans as f32 / r.trans.max(1) as f32,
                r.mean_drop,
                r.mean_drop_trans
            );
            if mode == "hard" {
                // Hard tuning holds each note exactly on a semitone: how far the clean frames are
                let mut errs: Vec<f32> = out.iter().zip(&inp).filter_map(|(o, i)| {
                    let (o, i) = (o.as_ref()?, i.as_ref()?);
                    (o.clarity > 0.9 && i.clarity > PITCHED).then(|| {
                        let m = 69.0 + 12.0 * (sr / o.period / 440.0).log2();
                        100.0 * (m - m.round()).abs()
                    })
                }).collect();
                errs.sort_by(|a, b| a.total_cmp(b));
                if !errs.is_empty() {
                    let mean = errs.iter().sum::<f32>() / errs.len() as f32;
                    print!("  off-note mean {mean:.2} c, 95th {:.1} c, 99th {:.1} c", errs[errs.len() * 95 / 100], errs[errs.len() * 99 / 100]);
                }
            }
            if mode == "identity" {
                let (med, p95) = identity_error(&x, &y, lat, sr, &inp);
                print!("  error median {med:.1} dB, 95th pct {p95:.1} dB");
                if std::env::var("LAB_LAGS").is_ok() {
                    let lags = lag_track(&x, &y, lat, sr, &inp);
                    let mut errs: Vec<f32> = lags.iter().map(|l| l.2).collect();
                    errs.sort_by(|a, b| a.total_cmp(b));
                    let mut ls: Vec<i32> = lags.iter().map(|l| l.1).collect();
                    ls.sort();
                    println!();
                    print!(
                        "           best-lag error median {:.1} dB, 95th {:.1} dB; lag min {} median {} max {}",
                        errs[errs.len() / 2],
                        errs[errs.len() * 95 / 100],
                        ls[0],
                        ls[ls.len() / 2],
                        ls[ls.len() - 1]
                    );
                    if let Ok(path) = std::env::var("LAB_LAGS") {
                        let text: String = lags.iter().map(|(t, d, e)| format!("{t:.2}\t{d}\t{e:.1}\n")).collect();
                        std::fs::write(format!("{path}_{}.tsv", n + 1), text).unwrap();
                    }
                }
            }
            println!();
            println!("{}", consonant_report(&x, aligned, sr, &grains));
            println!("{}", breath_report(&x, aligned, sr, &inp, &out));
            println!("{}", treble_report(&x, aligned, sr, &inp));
            // LAB_DETAIL="file:mode:from:to" prints frame by frame (seconds)
            if let Ok(d) = std::env::var("LAB_DETAIL") {
                let p: Vec<&str> = d.split(':').collect();
                if p[0] == (n + 1).to_string() && p[1] == mode {
                    let (from, to): (f32, f32) = (p[2].parse().unwrap(), p[3].parse().unwrap());
                    for k in (from / HOP_S) as usize..((to / HOP_S) as usize).min(inp.len()).min(out.len()) {
                        let show = |f: &Option<Frame>| f.as_ref().map(|f| format!("{:6.2} {:4.2}", 69.0 + 12.0 * (sr / f.period.max(1.0) / 440.0).log2(), f.clarity)).unwrap_or("   -      ".into());
                        println!("    {:.2}  in {}   out {}", k as f32 * HOP_S, show(&inp[k]), show(&out[k]));
                    }
                }
            }
            let worst: Vec<String> = r.worst.iter().map(|(t, d, tr)| format!("{t:.2}s{} {d:.2}", if *tr { "*" } else { "" })).collect();
            println!("           worst: {}", worst.join(", "));
            write(&out_dir.join(format!("{}_{mode}{tag}.wav", n + 1)), aligned, sr);
        }
    }
}
