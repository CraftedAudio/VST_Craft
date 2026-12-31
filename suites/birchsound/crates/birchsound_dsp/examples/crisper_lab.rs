//! Scores Crisper's detector on real recordings:
//! `cargo run --release -p birchsound_dsp --example crisper_lab -- [--write <folder>] <wav files>`
//!
//! Sudden rises are found and, with hindsight, sorted into clicks (gone 25 ms later), notes
//! (still there, and periodic) and noises (still there, not periodic, such as consonants). The
//! table shows how much Crisper changes each kind. `--write` saves the output and the change
//! alone, for listening.

use birchsound_dsp::crisper::{Crisper, Length, Settings};
use birchsound_dsp::grid::{band_at, smooth, BandMap, Bands, BANDS};
use birchsound_dsp::transient::Tuning;
use realfft::RealFftPlanner;
use std::path::{Path, PathBuf};

fn read(p: &Path) -> (Vec<f32>, f32) {
    let mut r = hound::WavReader::open(p).expect("open wav");
    let s = r.spec();
    let ch = s.channels as usize;
    let raw: Vec<f32> = match s.sample_format {
        hound::SampleFormat::Float => r.samples::<f32>().map(|v| v.unwrap()).collect(),
        hound::SampleFormat::Int => {
            let k = 1.0 / (1u64 << (s.bits_per_sample - 1)) as f32;
            r.samples::<i32>().map(|v| v.unwrap() as f32 * k).collect()
        }
    };
    let mono = raw.chunks(ch).map(|c| c.iter().sum::<f32>() / ch as f32);
    (mono.take(s.sample_rate as usize * 60).collect(), s.sample_rate as f32)
}

fn write(p: &Path, x: &[f32], sr: f32) {
    let spec = hound::WavSpec { channels: 1, sample_rate: sr as u32, bits_per_sample: 32, sample_format: hound::SampleFormat::Float };
    let mut w = hound::WavWriter::create(p, spec).expect("create wav");
    x.iter().for_each(|s| w.write_sample(*s).unwrap());
    w.finalize().unwrap();
}

/// How periodic a stretch of sound is (0..1).
fn periodic(x: &[f32], sr: f32) -> f32 {
    let n = x.len();
    let lags = (sr / 800.0) as usize..((sr / 80.0) as usize).min(n / 2);
    lags.step_by(2)
        .map(|t| {
            let (r, m) = (0..n - t).fold((0.0, 1e-9), |(r, m), i| (r + x[i] * x[i + t], m + x[i] * x[i] + x[i + t] * x[i + t]));
            2.0 * r / m
        })
        .fold(0.0, f32::max)
}

/// Sudden rises: the sample where each starts, and its kind.
fn events(x: &[f32], sr: f32) -> Vec<(usize, usize)> {
    let (size, hop) = (512, 64);
    let fft = RealFftPlanner::<f32>::new().plan_fft_forward(size);
    let map = BandMap::new(size, sr);
    let window: Vec<f32> = (0..size).map(|i| 0.5 - 0.5 * (std::f32::consts::TAU * (i as f32 + 0.5) / size as f32).cos()).collect();
    let mut spec = fft.make_output_vec();
    let level: Vec<Bands> = x
        .windows(size)
        .step_by(hop)
        .map(|frame| {
            let mut t: Vec<f32> = frame.iter().zip(&window).map(|(a, b)| a * b).collect();
            fft.process(&mut t, &mut spec).unwrap();
            let mut p = [0.0; BANDS];
            map.apply(&spec, (4.0 / size as f32).powi(2), &mut p);
            smooth(&mut p, &[1.0 / 12.0; BANDS]);
            p.map(|p| (10.0 * (p + 1e-16).log10()).max(-90.0))
        })
        .collect();
    let hold = (0.025 * sr / hop as f32) as usize;
    let (from, to) = (band_at(200.0) as usize, band_at(16_000.0) as usize);
    let mut found = Vec::new();
    let mut quiet = 0;
    for i in hold + 20..level.len().saturating_sub(hold + 40) {
        quiet += 1;
        let past: Bands = std::array::from_fn(|b| (i - 7 - hold..i - 7).map(|k| level[k][b]).fold(-200.0, f32::max));
        let active: Vec<usize> = (from..to).filter(|&b| level[i][b] - past[b] > 10.0).collect();
        if active.len() < 24 || quiet < hold {
            continue;
        }
        quiet = 0;
        let mean = |v: &Bands| active.iter().map(|&b| v[b]).sum::<f32>() / active.len() as f32;
        let peak = (i..i + 11).map(|k| mean(&level[k])).fold(-200.0, f32::max);
        let later = i + ((0.025 * sr) as usize + size / 2) / hop;
        let after = (later..later + 5).map(|k| mean(&level[k])).sum::<f32>() / 5.0;
        let stays = (after - mean(&past)) / (peak - mean(&past)) > 0.35;
        let at = i * hop + size / 2;
        let next = at + size / 2..at + size / 2 + (0.03 * sr) as usize;
        let kind = if !stays { 0 } else if periodic(&x[next], sr) > 0.85 { 1 } else { 2 };
        found.push((at, kind));
    }
    found
}

fn main() {
    let mut args: Vec<PathBuf> = std::env::args_os().skip(1).map(PathBuf::from).collect();
    let folder = (args.first().is_some_and(|a| a == Path::new("--write")) && args.len() > 1).then(|| args.drain(..2).nth(1).unwrap());
    let files: Vec<_> = args.iter().map(|f| (f, read(f))).collect();
    let marks: Vec<_> = files.iter().map(|(_, (x, sr))| events(x, *sr)).collect();
    println!("average of the largest change per rise, in dB, and the share changed by more than 3 dB");
    for length in [Length::Short, Length::Medium, Length::Long] {
        for ignore_notes in [0.0, 1.0] {
            let s = Settings { length, depth: 6.0, tuning: Tuning { ignore_notes, sensitivity: 6.0, ..Default::default() }, ..Default::default() };
            let (mut sum, mut many, mut n) = ([0.0f32; 3], [0.0f32; 3], [0.0f32; 3]);
            for ((f, (x, sr)), marks) in files.iter().zip(&marks) {
                let mut e = Crisper::new(*sr);
                e.reset(&s);
                let mut y = x.clone();
                let most: Vec<f32> = y
                    .chunks_mut(64)
                    .map(|b| {
                        e.process(b, None, &s);
                        // Over the range where most of the ear's attention is
                        e.take_gains(0)[96..220].iter().map(|v| v.abs()).sum::<f32>() / 124.0
                    })
                    .collect();
                let delay = e.latency(&s);
                for (at, kind) in marks {
                    let k = (at + delay) / 64;
                    let v = most[k.saturating_sub(8)..(k + 12).min(most.len())].iter().fold(0.0f32, |m, v| m.max(*v));
                    sum[*kind] += v;
                    many[*kind] += (v > 3.0) as u8 as f32;
                    n[*kind] += 1.0;
                }
                if let Some(folder) = &folder {
                    let name = f.file_stem().unwrap().to_string_lossy().into_owned();
                    let change: Vec<f32> = y[delay..].iter().zip(x).map(|(a, b)| a - b).collect();
                    let tag = format!("{name}_{length:?}{}", if ignore_notes > 0.0 { "_ignore" } else { "" });
                    write(&folder.join(format!("{tag}.wav")), &y[delay..], *sr);
                    write(&folder.join(format!("{tag}_delta.wav")), &change, *sr);
                }
            }
            print!("{length:?}, Ignore Notes {:.0} %:", ignore_notes * 100.0);
            for (k, name) in ["clicks", "notes", "noises"].iter().enumerate() {
                print!("  {name} ({}) {:.1} dB, {:.0} %", n[k], sum[k] / n[k].max(1.0), 100.0 * many[k] / n[k].max(1.0));
            }
            println!();
        }
    }
}
