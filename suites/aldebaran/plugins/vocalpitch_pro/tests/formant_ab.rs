//! Renders a vocal through the tuner's formant shift with both methods, for listening:
//!
//! ```text
//! $env:FP_AB_IN = "vocal.wav"; $env:FP_AB_OUT = "folder"; $env:FP_AB_START = "30"
//! cargo test -p vocalpitch_pro --release --test formant_ab -- --ignored --nocapture
//! ```

use aldebaran_dsp::correct::CorrectSettings;
use aldebaran_dsp::tuner::{LatencyMode, Tuner, TunerSettings};

/// Level (dBFS), the largest sample-to-sample step, and envelope flutter: how much the
/// smoothed spectrum (200 Hz to 6 kHz) changes from one 10 ms frame to the next on loud
/// frames, in dB. A phasey, metallic shifter makes the envelope flutter more than the voice
/// does.
fn measure(x: &[f32]) -> (f32, f32, f32) {
    let rms = (x.iter().map(|v| v * v).sum::<f32>() / x.len().max(1) as f32).sqrt();
    let step = x.windows(2).map(|w| (w[1] - w[0]).abs()).fold(0.0, f32::max);
    let n = 2048;
    let hop = 480;
    let fft = realfft::RealFftPlanner::<f32>::new().plan_fft_forward(n);
    let mut buf = vec![0.0; n];
    let mut spec = fft.make_output_vec();
    let (lo, hi) = (200 * n / 48_000, 6000 * n / 48_000);
    let mut frames: Vec<(f32, Vec<f32>)> = Vec::new();
    let mut s = 0;
    while s + n <= x.len() {
        for i in 0..n {
            let w = 0.5 - 0.5 * (std::f32::consts::TAU * i as f32 / n as f32).cos();
            buf[i] = x[s + i] * w;
        }
        fft.process(&mut buf, &mut spec).unwrap();
        let db: Vec<f32> = spec.iter().map(|c| 10.0 * (c.norm_sqr() + 1e-18).log10()).collect();
        // Smoothed over 7 bins (about 160 Hz)
        let env: Vec<f32> = (lo..hi).map(|k| (k - 3..=k + 3).map(|j| db[j]).sum::<f32>() / 7.0).collect();
        let energy = 10.0 * (spec[lo..hi].iter().map(|c| c.norm_sqr()).sum::<f32>() / (hi - lo) as f32 + 1e-18).log10();
        frames.push((energy, env));
        s += hop;
    }
    let top = frames.iter().map(|f| f.0).fold(f32::MIN, f32::max);
    let (mut sum, mut count) = (0.0, 0);
    for w in frames.windows(2) {
        if w[0].0 > top - 30.0 && w[1].0 > top - 30.0 {
            sum += w[0].1.iter().zip(&w[1].1).map(|(a, b)| (a - b).abs()).sum::<f32>() / w[0].1.len() as f32;
            count += 1;
        }
    }
    (20.0 * rms.max(1e-9).log10(), step, sum / count.max(1) as f32)
}

/// How periodic the loud parts are: the mean best normalized autocorrelation (lags 2 to 12
/// ms, 40 ms frames), above 2 kHz (where breath lives). A shifter that turns breath into
/// buzz raises it above the dry voice's.
fn periodicity(x: &[f32]) -> f32 {
    // High-pass at about 2 kHz (two one-poles)
    let a = (-std::f32::consts::TAU * 2000.0 / 48_000.0).exp();
    let (mut l1, mut l2) = (0.0, 0.0);
    let hp: Vec<f32> = x
        .iter()
        .map(|&v| {
            l1 = l1 * a + v * (1.0 - a);
            l2 = l2 * a + l1 * (1.0 - a);
            v - l2
        })
        .collect();
    let n = 1920;
    let (lag_lo, lag_hi) = (96, 576);
    let frames: Vec<usize> = (0..hp.len().saturating_sub(n + lag_hi)).step_by(960).collect();
    let energy: Vec<f32> = frames.iter().map(|&s| hp[s..s + n].iter().map(|v| v * v).sum::<f32>()).collect();
    let top = energy.iter().cloned().fold(0.0, f32::max);
    let (mut sum, mut count) = (0.0, 0);
    for (&s, &e) in frames.iter().zip(&energy) {
        if e < top * 1e-3 {
            continue;
        }
        let mut best = 0.0f32;
        for lag in lag_lo..lag_hi {
            let (mut d, mut eb) = (0.0, 0.0);
            for i in 0..n {
                d += hp[s + i] * hp[s + i + lag];
                eb += hp[s + i + lag] * hp[s + i + lag];
            }
            best = best.max(d / (e * eb).sqrt().max(1e-12));
        }
        sum += best;
        count += 1;
    }
    sum / count.max(1) as f32
}

/// `secs` seconds of a WAV from `start` (seconds), mixed to mono, and its sample rate.
fn load(path: &std::path::Path, start: f32, secs: f32) -> (Vec<f32>, f32) {
    let mut r = hound::WavReader::open(path).expect("open input");
    let spec = r.spec();
    let sr = spec.sample_rate as f32;
    let ch = spec.channels as usize;
    let skip = (start * sr) as usize * ch;
    let take = if secs == f32::MAX { usize::MAX } else { (secs * sr) as usize * ch };
    let samples: Vec<f32> = match spec.sample_format {
        hound::SampleFormat::Float => r.samples::<f32>().skip(skip).take(take).filter_map(Result::ok).collect(),
        hound::SampleFormat::Int => {
            let scale = 1.0 / (1u64 << (spec.bits_per_sample - 1)) as f32;
            r.samples::<i32>().skip(skip).take(take).filter_map(Result::ok).map(|v| v as f32 * scale).collect()
        }
    };
    (samples.chunks(ch).map(|f| f.iter().sum::<f32>() / f.len() as f32).collect(), sr)
}

/// The `secs`-long passage with the most singing: the start (seconds) and the share of its
/// half-second blocks that are loud (within 20 dB of the loudest) and mostly pitched.
fn most_sung(x: &[f32], sr: f32, secs: f32) -> (f32, f32) {
    let block = (sr * 0.5) as usize;
    let mut yin = craft_dsp::pitch::Yin::new(sr, 80.0, 900.0);
    let mut blocks: Vec<(f32, f32)> = Vec::new();
    for b in x.chunks(block) {
        let (mut voiced, mut seen) = (0, 0);
        for &s in b {
            if let Some(d) = yin.push(s) {
                seen += 1;
                voiced += d.freq.is_some() as usize;
            }
        }
        let rms = (b.iter().map(|v| v * v).sum::<f32>() / b.len() as f32).sqrt();
        blocks.push((20.0 * rms.max(1e-9).log10(), voiced as f32 / seen.max(1) as f32));
    }
    let top = blocks.iter().map(|b| b.0).fold(f32::MIN, f32::max);
    let sung: Vec<f32> = blocks.iter().map(|&(db, v)| if db > top - 20.0 && v > 0.6 { 1.0 } else { 0.0 }).collect();
    let w = ((secs / 0.5) as usize).min(sung.len());
    let mut best = (0, -1.0);
    for i in 0..=sung.len() - w {
        let s: f32 = sung[i..i + w].iter().sum();
        if s > best.1 {
            best = (i, s);
        }
    }
    (best.0 as f32 * 0.5, best.1 / w.max(1) as f32)
}

/// Per 40 ms frame, the best normalized autocorrelation at lags of 1.4 to 12 ms (how periodic
/// the voice is: 1 = perfectly).
fn frame_periodicity(x: &[f32]) -> Vec<Option<f32>> {
    let (n, hop, lo, hi) = (1920, 960, 67, 576);
    (0..x.len().saturating_sub(n + hi))
        .step_by(hop)
        .map(|s| {
            let a = &x[s..s + n];
            let e: f32 = a.iter().map(|v| v * v).sum();
            if e < 1e-6 {
                return None;
            }
            let mut best = 0.0f32;
            for lag in lo..hi {
                let b = &x[s + lag..s + lag + n];
                let (d, eb) = a.iter().zip(b).fold((0.0f32, 0.0f32), |(d, eb), (p, q)| (d + p * q, eb + q * q));
                best = best.max(d / (e * eb).sqrt().max(1e-12));
            }
            Some(best)
        })
        .collect()
}

/// Harmonics-to-noise ratios of WAVs (`FP_HNR_FILES`, separated by `;`, the dry one first) on
/// the frames where the dry voice is clearly pitched: the median and the worst tenth (dB).
/// Shifters that jitter or roughen the cycles lower them.
#[test]
#[ignore]
fn harmonics_to_noise() {
    let Ok(list) = std::env::var("FP_HNR_FILES") else {
        eprintln!("set FP_HNR_FILES");
        return;
    };
    let files: Vec<&str> = list.split(';').filter(|s| !s.is_empty()).collect();
    let all: Vec<Vec<Option<f32>>> = files.iter().map(|f| frame_periodicity(&load(std::path::Path::new(f), 0.0, f32::MAX).0)).collect();
    let voiced: Vec<usize> = all[0].iter().enumerate().filter(|(_, r)| r.is_some_and(|r| r > 0.8)).map(|(i, _)| i).collect();
    for (f, r) in files.iter().zip(&all) {
        let mut db: Vec<f32> = voiced.iter().filter_map(|&i| r.get(i).copied().flatten()).map(|r| r.clamp(0.0, 0.99999)).map(|r| 10.0 * (r / (1.0 - r)).log10()).collect();
        db.sort_by(f32::total_cmp);
        let p = std::path::Path::new(f);
        let name = format!("{}/{}", p.parent().and_then(|d| d.file_name()).unwrap_or_default().to_string_lossy(), p.file_name().unwrap_or_default().to_string_lossy());
        eprintln!("{name:52} median {:5.1} dB  worst tenth {:5.1} dB  ({} frames)", db[db.len() / 2], db[db.len() / 10], db.len());
    }
}

/// Spectrograms (0 to 6 kHz, 70 dB range) of the longest steadily pitched stretch of the first
/// of `FP_HNR_FILES`, for each file, stacked into `FP_SPEC_OUT` (a PGM image).
#[test]
#[ignore]
fn spectrograms() {
    let (Ok(list), Ok(out)) = (std::env::var("FP_HNR_FILES"), std::env::var("FP_SPEC_OUT")) else {
        return;
    };
    let files: Vec<&str> = list.split(';').filter(|s| !s.is_empty()).collect();
    let xs: Vec<Vec<f32>> = files.iter().map(|f| load(std::path::Path::new(f), 0.0, f32::MAX).0).collect();
    // The longest run of clearly pitched frames in the dry file
    let per = frame_periodicity(&xs[0]);
    let (mut best, mut run_start, mut run) = ((0usize, 0usize), 0usize, 0usize);
    for (i, r) in per.iter().enumerate() {
        if r.is_some_and(|r| r > 0.9) {
            if run == 0 {
                run_start = i;
            }
            run += 1;
            if run > best.1 {
                best = (run_start, run);
            }
        } else {
            run = 0;
        }
    }
    let start = best.0 * 960;
    let len = (best.1 * 960).clamp(48_000, 96_000);
    eprintln!("steady stretch at {:.2} s, {:.2} s long", start as f32 / 48_000.0, best.1 as f32 * 0.02);
    let n = 4096;
    let hop = 192;
    let fft = realfft::RealFftPlanner::<f32>::new().plan_fft_forward(n);
    let bins = 6000 * n / 48_000;
    let cols = (len.saturating_sub(n)) / hop;
    let mut img = vec![0u8; cols * bins * files.len()];
    for (fi, x) in xs.iter().enumerate() {
        let mut col_db = Vec::new();
        for c in 0..cols {
            let s = start + c * hop;
            let mut buf: Vec<f32> = (0..n).map(|i| x.get(s + i).copied().unwrap_or(0.0) * (0.5 - 0.5 * (std::f32::consts::TAU * i as f32 / n as f32).cos())).collect();
            let mut spec = fft.make_output_vec();
            fft.process(&mut buf, &mut spec).unwrap();
            col_db.push(spec[..bins].iter().map(|v| 10.0 * (v.norm_sqr() + 1e-20).log10()).collect::<Vec<f32>>());
        }
        // Harmonic purity by band: each frame's f0 by a comb search, then the power on its
        // harmonics (within 1.5 bins) against the power between them
        let hz = 48_000.0 / n as f32;
        let bands = [(80.0, 1000.0), (1000.0, 2500.0), (2500.0, 4000.0), (4000.0, 6000.0)];
        let mut sums = [(0.0f64, 0.0f64); 4];
        for col in &col_db {
            let p: Vec<f32> = col.iter().map(|db| 10f32.powf(db / 10.0)).collect();
            let comb = |f0: f32| (1..(1000.0 / f0) as usize).map(|h| p[((h as f32 * f0) / hz).round() as usize]).sum::<f32>();
            let mut f0 = 80.0f32;
            let mut best = 0.0;
            let mut f = 80.0;
            while f < 500.0 {
                let c = comb(f) / (1000.0 / f).floor();
                if c > best {
                    best = c;
                    f0 = f;
                }
                f += 0.25;
            }
            for (bi, &(lo, hi)) in bands.iter().enumerate() {
                for (k, &v) in p.iter().enumerate() {
                    let fk = k as f32 * hz;
                    if fk < lo || fk >= hi {
                        continue;
                    }
                    let h = (fk / f0).round();
                    if h >= 1.0 && (fk - h * f0).abs() <= 1.5 * hz {
                        sums[bi].0 += v as f64;
                    } else {
                        sums[bi].1 += v as f64;
                    }
                }
            }
        }
        let p = std::path::Path::new(files[fi]);
        eprintln!(
            "{:44} purity by band (dB): {}",
            p.file_name().unwrap_or_default().to_string_lossy(),
            bands.iter().zip(&sums).map(|(b, s)| format!("{:.0}-{:.0} Hz {:5.1}", b.0, b.1, 10.0 * (s.0 / s.1.max(1e-30)).log10())).collect::<Vec<_>>().join("  ")
        );
        let top = col_db.iter().flatten().cloned().fold(f32::MIN, f32::max);
        for (c, col) in col_db.iter().enumerate() {
            for (b, &db) in col.iter().enumerate() {
                let v = ((db - (top - 70.0)) / 70.0).clamp(0.0, 1.0);
                let row = fi * bins + (bins - 1 - b);
                img[row * cols + c] = (v * 255.0) as u8;
            }
        }
    }
    let mut f = std::fs::File::create(&out).unwrap();
    use std::io::Write;
    write!(f, "P5\n{cols} {}\n255\n", bins * files.len()).unwrap();
    f.write_all(&img).unwrap();
}

/// Renders `FP_AB_IN` (from 0 s) tuned to chromatic notes, natural (20 ms) and hard (0 ms), into
/// `FP_AB_OUT`, named with `FP_AB_TAG`.
#[test]
#[ignore]
fn render_tuning() {
    let (Ok(input), Ok(out)) = (std::env::var("FP_AB_IN"), std::env::var("FP_AB_OUT")) else {
        eprintln!("set FP_AB_IN and FP_AB_OUT");
        return;
    };
    let tag = std::env::var("FP_AB_TAG").unwrap_or_default();
    let (mono, sr) = load(std::path::Path::new(&input), 0.0, f32::MAX);
    use aldebaran_dsp::notes::{Override, Scale, Targets};
    let chromatic = Targets::from_scale(0, Scale::Chromatic, |_| Override::Scale);
    for (name, retune) in [("tuned_20ms", 0.02), ("tuned_hard", 0.0)] {
        let mut t = Tuner::new(sr, 1);
        let lat = t.set(&TunerSettings { latency: LatencyMode::High, correct: CorrectSettings { retune_s: retune, ..CorrectSettings::default() }, ..TunerSettings::default() });
        t.set_targets(&chromatic);
        t.reset();
        let y: Vec<f32> = mono
            .iter()
            .chain(std::iter::repeat_n(&0.0, lat))
            .map(|&x| {
                let mut b = [x];
                t.process(&mut b);
                b[0]
            })
            .collect();
        let spec = hound::WavSpec { channels: 1, sample_rate: sr as u32, bits_per_sample: 32, sample_format: hound::SampleFormat::Float };
        let mut w = hound::WavWriter::create(std::path::Path::new(&out).join(format!("{name}{tag}.wav")), spec).unwrap();
        for &s in &y[lat..] {
            w.write_sample(s).unwrap();
        }
        w.finalize().unwrap();
    }
}

#[test]
#[ignore]
fn render_formant_ab() {
    let (Ok(input), Ok(out)) = (std::env::var("FP_AB_IN"), std::env::var("FP_AB_OUT")) else {
        eprintln!("set FP_AB_IN and FP_AB_OUT");
        return;
    };
    let secs: f32 = std::env::var("FP_AB_SECONDS").ok().and_then(|s| s.parse().ok()).unwrap_or(20.0);
    // FP_AB_IN: a WAV, or a folder (searched for the most sung passage, as with
    // FP_AB_START=auto)
    let start_var = std::env::var("FP_AB_START").unwrap_or_default();
    let in_path = std::path::Path::new(&input);
    let files: Vec<std::path::PathBuf> = if in_path.is_dir() {
        std::fs::read_dir(in_path).unwrap().flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|x| x.eq_ignore_ascii_case("wav"))).collect()
    } else {
        vec![in_path.to_path_buf()]
    };
    let (path, start) = if in_path.is_dir() || start_var == "auto" {
        let mut best = (files[0].clone(), 0.0f32, f32::MIN);
        for f in &files {
            let (x, sr) = load(f, 0.0, f32::MAX);
            let (at, score) = most_sung(&x, sr, secs);
            eprintln!("{}: best {secs} s at {at:.0} s, {:.0}% sung", f.display(), score * 100.0);
            if score > best.2 {
                best = (f.clone(), at, score);
            }
        }
        (best.0, best.1)
    } else {
        (files[0].clone(), start_var.parse().unwrap_or(0.0))
    };
    let (mono, sr) = load(&path, start, secs);
    eprintln!("using {} from {start:.0} s", path.display());
    let rms = (mono.iter().map(|v| v * v).sum::<f32>() / mono.len().max(1) as f32).sqrt();
    eprintln!("{} s at {sr} Hz, RMS {:.1} dBFS", mono.len() as f32 / sr, 20.0 * rms.max(1e-9).log10());
    let write = |name: &str, data: &[f32]| {
        let spec = hound::WavSpec { channels: 1, sample_rate: sr as u32, bits_per_sample: 32, sample_format: hound::SampleFormat::Float };
        let path = std::path::Path::new(&out).join(name);
        let mut w = hound::WavWriter::create(&path, spec).unwrap();
        for &s in data {
            w.write_sample(s).unwrap();
        }
        w.finalize().unwrap();
        let (level, step, flutter) = measure(data);
        eprintln!("{name:42} level {level:6.1} dBFS  max step {step:.4}  envelope flutter {flutter:.2} dB  periodicity above 2k {:.3}", periodicity(data));
    };
    write("00_dry.wav", &mono);
    // Correction left gentle so the formant is what differs
    // The formant (semitones) over time (seconds): steady, or moving as automation or a knob would
    type Shape = fn(f32) -> f32;
    let cases: [(&str, Shape, f32, bool); 7] = [
        ("unity", |_| 0.0, 0.0, true),
        ("formant_up4", |_| 4.0, 0.0, true),
        ("formant_down4", |_| -4.0, 0.0, true),
        ("formant_steps_0_up4_down4", |t| [0.0, 4.0, 0.0, -4.0][(t as usize) % 4], 0.0, true),
        ("formant_sweep_down6_up6", |t| 6.0 * (t * std::f32::consts::TAU / 5.0).sin(), 0.0, true),
        ("transpose_up5_formants_follow", |_| 0.0, 5.0, false),
        ("transpose_down5_formants_kept", |_| 0.0, -5.0, true),
    ];
    for (name, shape, transpose, correction) in cases {
        for (tag, resampled) in [("old", true), ("new", false)] {
            let mut t = Tuner::new(sr, 1);
            t.set_resampled_formants(resampled);
            let settings = |formant: f32| TunerSettings { latency: LatencyMode::High, formant, transpose, formant_correction: correction, correct: CorrectSettings { retune_s: 0.08, ..CorrectSettings::default() }, ..TunerSettings::default() };
            let lat = t.set(&settings(shape(0.0)));
            let clock = std::time::Instant::now();
            let mut y = Vec::with_capacity(mono.len() + lat);
            for (i, &x) in mono.iter().chain(std::iter::repeat_n(&0.0, lat)).enumerate() {
                // Settings arrive once per 256-sample block, as from a host
                if i % 256 == 0 {
                    t.set(&settings(shape(i as f32 / sr)));
                }
                let mut b = [x];
                t.process(&mut b);
                y.push(b[0]);
            }
            eprintln!("{name}_{tag}: {:.1}% of a core", clock.elapsed().as_secs_f32() / secs * 100.0);
            write(&format!("{name}_{tag}.wav"), &y[lat..]);
        }
    }
}
