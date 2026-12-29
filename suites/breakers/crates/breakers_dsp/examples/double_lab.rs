//! Doubler lab: measures what B-Double's pitch shifter does to pitched sounds.
//!
//! `cargo run --release -p breakers_dsp --example double_lab -- [wav or folder] [out folder]`
//!
//! - Synthetic voices (a buzzy source through formants, 80 to 500 Hz) and a chord: the share of
//!   the output's energy that isn't at the shifted partials (dB, lower is cleaner), and the
//!   deepest dip in level.
//! - Recordings (the first 60 s, summed to mono): for each 40 ms frame where the input is clearly
//!   pitched, how much less periodic the voice's output is. "Rough" is the share of those frames
//!   that lose more than 0.1. The outputs are written as WAVs when an out folder is given.

use breakers_dsp::doubler::{Doubler, DoublerMeters, DoublerSettings, Range, VoiceSettings, VOICES};
use std::f32::consts::TAU;
use std::path::{Path, PathBuf};

const FRAME_S: f32 = 0.04;
const HOP_S: f32 = 0.01;
const PITCHED: f32 = 0.85;

/// (label, cents, octave down)
const SHIFTS: [(&str, f32, bool); 6] =
    [("+8", 8.0, false), ("-8", -8.0, false), ("+30", 30.0, false), ("-30", -30.0, false), ("+100", 100.0, false), ("oct", 0.0, true)];

fn shift(x: &[f32], sr: f32, cents: f32, octave: bool, range: Range) -> Vec<f32> {
    let voice = VoiceSettings { on: false, gain_db: 0.0, pan: -45.0, delay_ms: 0.0, detune: cents, octave, ..Default::default() };
    let mut s = DoublerSettings { direct_on: false, range, voices: [voice; VOICES], ..Default::default() };
    s.voices[0].on = true;
    let mut d = Doubler::new(sr);
    d.set(&s);
    d.snap();
    let mut m = DoublerMeters::default();
    let lat = (range.latency_ms() * 0.001 * sr).round() as usize;
    let mut y: Vec<f32> = (0..x.len() + lat).map(|i| d.process([x.get(i).copied().unwrap_or(0.0); 2], 1, true, &mut m)[0]).collect();
    y.drain(..lat);
    y
}

/// Runs `job` for 0..n on half the processor's cores and returns the results in order.
fn parallel<T: Send>(n: usize, job: impl Fn(usize) -> T + Sync) -> Vec<T> {
    let threads = std::thread::available_parallelism().map_or(1, |c| c.get() / 2).clamp(1, n.max(1));
    let next = std::sync::atomic::AtomicUsize::new(0);
    let out = std::sync::Mutex::new((0..n).map(|_| None).collect::<Vec<Option<T>>>());
    std::thread::scope(|s| {
        for _ in 0..threads {
            s.spawn(|| loop {
                let k = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                if k >= n {
                    break;
                }
                let v = job(k);
                out.lock().unwrap()[k] = Some(v);
            });
        }
    });
    out.into_inner().unwrap().into_iter().map(|v| v.unwrap()).collect()
}

/// (frequency, level) of each partial.
fn voice_partials(f0: f32) -> Vec<(f32, f32)> {
    let formant = |f: f32, c: f32, w: f32| 1.0 / (1.0 + ((f - c) / w).powi(2));
    (1..)
        .map(|k| k as f32 * f0)
        .take_while(|f| *f < 7000.0)
        .map(|f| (f, f0 / f * (0.15 + 2.0 * formant(f, 650.0, 90.0) + 1.5 * formant(f, 1200.0, 110.0) + formant(f, 2700.0, 200.0))))
        .collect()
}

fn synth(partials: &[(f32, f32)], sr: f32, len: usize) -> Vec<f32> {
    let level: f32 = partials.iter().map(|p| p.1).sum();
    (0..len).map(|n| partials.iter().enumerate().map(|(k, (f, a))| a / level * ((TAU as f64 * *f as f64 * n as f64 / sr as f64) as f32 + (k * k) as f32).sin()).sum()).collect()
}

/// Energy away from the shifted partials (dB against the whole), averaged over 0.34 s windows,
/// and the deepest level dip (dB, 20 ms frames against the median).
fn off_partials(y: &[f32], sr: f32, partials: &[(f32, f32)], ratio: f32) -> (f32, f32) {
    // The last 0.1 s runs into the end of the input
    let y = &y[..y.len() - 4800];
    let n = 16_384;
    let fft = realfft::RealFftPlanner::<f32>::new().plan_fft_forward(n);
    let mut spec = fft.make_output_vec();
    let bin = sr / n as f32;
    let mut near = vec![false; spec.len()];
    for (f, _) in partials {
        let c = f * ratio / bin;
        for b in (c - 5.0).floor().max(0.0) as usize..=((c + 5.0).ceil() as usize).min(near.len() - 1) {
            near[b] = true;
        }
    }
    let (mut off, mut all) = (0.0f64, 0.0f64);
    for w in y[9600..].windows(n).step_by(n / 4) {
        let mut buf: Vec<f32> = w.iter().enumerate().map(|(i, v)| v * (0.5 - 0.5 * (TAU * i as f32 / n as f32).cos())).collect();
        fft.process(&mut buf, &mut spec).unwrap();
        for (b, c) in spec.iter().enumerate() {
            let e = c.norm_sqr() as f64;
            all += e;
            if !near[b] {
                off += e;
            }
        }
    }
    let mut rms: Vec<f32> = y[9600..].chunks_exact(960).map(|c| (c.iter().map(|v| v * v).sum::<f32>() / 960.0).sqrt()).collect();
    rms.sort_by(f32::total_cmp);
    ((10.0 * (off / all).log10()) as f32, 20.0 * (rms[0] / rms[rms.len() / 2]).log10())
}

/// The normalized square difference function's highest value past its first dip below zero.
fn clarity(x: &[f32], min_lag: usize, max_lag: usize) -> Option<f32> {
    let n = x.len();
    if x.iter().map(|v| v * v).sum::<f32>() / (n as f32) < 1e-6 {
        return None;
    }
    let v: Vec<f32> = (0..=max_lag)
        .map(|tau| {
            let (mut r, mut m) = (0.0f32, 1e-12f32);
            for i in 0..n - tau {
                r += x[i] * x[i + tau];
                m += x[i] * x[i] + x[i + tau] * x[i + tau];
            }
            2.0 * r / m
        })
        .collect();
    let start = v.iter().position(|c| *c < 0.0).unwrap_or(min_lag).max(min_lag);
    Some(v[start.min(max_lag)..].iter().fold(0.0f32, |a, b| a.max(*b)))
}

fn frames(x: &[f32], sr: f32) -> Vec<Option<f32>> {
    let (len, hop) = ((FRAME_S * sr) as usize, (HOP_S * sr) as usize);
    // Down to 45 Hz: an octave under the lowest sung notes
    x.windows(len).step_by(hop).map(|w| clarity(w, (sr / 900.0) as usize, (sr / 45.0) as usize)).collect()
}

fn read(path: &Path) -> (Vec<f32>, f32) {
    let mut r = hound::WavReader::open(path).expect("open wav");
    let spec = r.spec();
    let (ch, sr) = (spec.channels as usize, spec.sample_rate as f32);
    let take = 60 * spec.sample_rate as usize * ch;
    let raw: Vec<f32> = match spec.sample_format {
        hound::SampleFormat::Float => r.samples::<f32>().map(|s| s.unwrap()).collect(),
        hound::SampleFormat::Int => {
            let scale = 1.0 / (1u64 << (spec.bits_per_sample - 1)) as f32;
            r.samples::<i32>().map(|s| s.unwrap() as f32 * scale).collect()
        }
    };
    // From the first sound on
    let start = raw.iter().position(|v| v.abs() > 0.02).unwrap_or(0) / ch * ch;
    (raw[start..(start + take).min(raw.len())].chunks(ch).map(|c| c.iter().sum::<f32>() / ch as f32).collect(), sr)
}

fn write(path: &Path, x: &[f32], sr: f32) {
    let spec = hound::WavSpec { channels: 1, sample_rate: sr as u32, bits_per_sample: 32, sample_format: hound::SampleFormat::Float };
    let mut w = hound::WavWriter::create(path, spec).expect("create wav");
    x.iter().for_each(|&s| w.write_sample(s).unwrap());
    w.finalize().unwrap();
}

fn main() {
    let args: Vec<PathBuf> = std::env::args_os().skip(1).map(PathBuf::from).collect();
    let sr = 48_000.0;
    let mut sources: Vec<(String, Vec<(f32, f32)>)> =
        [82.0, 98.0, 110.0, 131.0, 147.0, 165.0, 175.0, 185.0, 220.0, 294.0, 392.0, 494.0].iter().map(|f| (format!("voice {f:.0}"), voice_partials(*f))).collect();
    let chord = [110.0, 164.8, 220.0, 277.2, 329.6].iter().flat_map(|f| (1..=8).map(move |k| (f * k as f32, 1.0 / k as f32))).collect();
    sources.push(("A chord".into(), chord));
    for range in [Range::Hz80, Range::Hz20] {
        println!("\n{range:?}: energy off the partials / deepest dip (dB)");
        print!("{:>10}", "");
        SHIFTS.iter().for_each(|s| print!("{:>15}", s.0));
        println!();
        let cells = parallel(sources.len() * SHIFTS.len(), |k| {
            let ((_, partials), (_, cents, octave)) = (&sources[k / SHIFTS.len()], SHIFTS[k % SHIFTS.len()]);
            let x = synth(partials, sr, 48_000 * 8);
            let ratio = (cents / 1200.0).exp2() * if octave { 0.5 } else { 1.0 };
            off_partials(&shift(&x, sr, cents, octave, range), sr, partials, ratio)
        });
        for (source, row) in sources.iter().zip(cells.chunks(SHIFTS.len())) {
            print!("{:>10}", source.0);
            row.iter().for_each(|(off, dip)| print!("{:>15}", format!("{off:.1} / {dip:.1}")));
            println!();
        }
    }

    let Some(input) = args.first() else { return };
    let mut files: Vec<PathBuf> = if input.is_dir() { std::fs::read_dir(input).unwrap().map(|e| e.unwrap().path()).filter(|p| p.extension().is_some_and(|e| e == "wav")).collect() } else { vec![input.clone()] };
    files.sort();
    if let Some(out) = args.get(1) {
        std::fs::create_dir_all(out).unwrap();
    }
    let takes = parallel(files.len(), |k| {
        let (x, sr) = read(&files[k]);
        let a = frames(&x, sr);
        (x, sr, a)
    });
    for range in [Range::Hz80, Range::Hz20] {
        println!("\n{range:?}: rough frames % / mean loss of periodicity x1000");
        let cells = parallel(takes.len() * SHIFTS.len(), |k| {
            let ((x, sr, a), (label, cents, octave)) = (&takes[k / SHIFTS.len()], SHIFTS[k % SHIFTS.len()]);
            let y = shift(x, *sr, cents, octave, range);
            let b = frames(&y, *sr);
            let (mut n, mut rough, mut sum) = (0, 0, 0.0);
            // The voice's delay wanders by up to 30 ms, so a frame is compared with the least
            // periodic moment of the input around it, and only where all of that is pitched
            for i in 3..a.len().min(b.len()).saturating_sub(3) {
                let around = a[i - 3..=i + 3].iter().fold(1.0f32, |m, c| m.min(c.unwrap_or(0.0)));
                if around > PITCHED {
                    let d = (around - b[i].unwrap_or(0.0)).max(0.0);
                    n += 1;
                    sum += d;
                    rough += (d > 0.1) as usize;
                }
            }
            if let Some(out) = args.get(1) {
                write(&out.join(format!("take{}_{range:?}_{label}.wav", k / SHIFTS.len() + 1)), &y, *sr);
            }
            (100.0 * rough as f32 / n.max(1) as f32, 1000.0 * sum / n.max(1) as f32)
        });
        for (k, row) in cells.chunks(SHIFTS.len()).enumerate() {
            print!("{:>10}", format!("take {}", k + 1));
            row.iter().for_each(|(rough, mean)| print!("{:>15}", format!("{rough:.2} / {mean:.1}")));
            println!();
        }
    }
}
