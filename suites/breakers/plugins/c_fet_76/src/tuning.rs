//! Factory preset tuning: each preset's Input is set for a target amount of gain reduction on
//! material like its folder's, at a typical tracking level (peaks around -8 dBFS), and its
//! Output so the result is about as loud as the input.
//!
//! `cargo test -p c_fet_76 --release print_preset_tuning -- --ignored --nocapture`

use crate::factory::FACTORY;
use crate::params::{INPUT_GAIN_DB, OUTPUT_GAIN_DB};
use breakers_dsp::fet::{Fet, FetSettings, Ratio, Revision, OVERSAMPLE};
use craft_gui::presets::Val;
use std::f32::consts::TAU;

const SR: f32 = 48_000.0;
const PEAK_DB: f32 = -8.0;

/// Target gain reduction (95th percentile of 10 ms blocks with signal) for each preset.
const TARGETS: &[(&str, f32)] = &[
    ("Vocal Attitude", 9.0),
    ("Vocal Smooth", 6.0),
    ("Rap Vocal", 10.0),
    ("Early Revision Vocal", 8.0),
    ("Snare Smack", 9.0),
    ("Kick Punch", 7.0),
    ("Room Nuke", 22.0),
    ("Parallel Smash", 24.0),
    ("Overheads Tame", 5.0),
    ("Bass Grip", 7.0),
    ("Bass Limit", 9.0),
    ("Guitar Bite", 7.0),
    ("Acoustic Peak Catch", 5.0),
    ("Piano Control", 4.0),
    ("Brickwall 20", 10.0),
];

struct Rng(u32);
impl Rng {
    fn bip(&mut self) -> f32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 17;
        self.0 ^= self.0 << 5;
        (self.0 >> 8) as f32 / (1u32 << 23) as f32 - 1.0
    }
}

fn normalize(mut v: Vec<f32>) -> Vec<f32> {
    let peak = v.iter().fold(0.0f32, |m, x| m.max(x.abs()));
    let g = 10f32.powf(PEAK_DB / 20.0) / peak;
    v.iter_mut().for_each(|x| *x *= g);
    v
}

/// Sung phrases: a buzzy voice with syllables of varying length and level, and breaths.
fn vocal() -> Vec<f32> {
    let mut rng = Rng(7);
    let mut out = vec![];
    let mut phase = 0.0f32;
    while out.len() < (8.0 * SR) as usize {
        let len = ((0.12 + 0.25 * (rng.bip() * 0.5 + 0.5)) * SR) as usize;
        let level = 10f32.powf((rng.bip() * 7.0) / 20.0);
        let f0 = 170.0 + 70.0 * (rng.bip() * 0.5 + 0.5);
        for i in 0..len {
            let t = i as f32 / SR;
            let env = (t / 0.012).min(1.0) * (1.0 - (i as f32 / len as f32)).powf(0.4);
            phase = (phase + TAU * f0 / SR) % TAU;
            let s: f32 = (1..10).map(|k| (phase * k as f32).sin() / k as f32).sum();
            out.push(level * env * s);
        }
        let gap = ((0.03 + 0.12 * (rng.bip() * 0.5 + 0.5)) * SR) as usize;
        out.extend((0..gap).map(|_| 0.01 * rng.bip()));
    }
    normalize(out)
}

/// A drum loop with varying velocities: kick, snare and hats.
fn drums() -> Vec<f32> {
    let mut rng = Rng(11);
    let n = (8.0 * SR) as usize;
    let mut out = vec![0.0f32; n];
    let step = (SR * 0.125) as usize; // 8th notes at 120 BPM
    for (k, start) in (0..n).step_by(step).enumerate() {
        let vel = 10f32.powf((rng.bip() * 4.0) / 20.0);
        for i in 0..(0.4 * SR) as usize {
            if start + i >= n {
                break;
            }
            let t = i as f32 / SR;
            let mut s = 0.04 * vel * (-t * 60.0).exp() * rng.bip(); // hat
            if k % 4 == 0 {
                s += vel * (-t * 14.0).exp() * (TAU * (50.0 + 60.0 * (-t * 30.0).exp()) * t).sin();
            }
            if k % 4 == 2 {
                s += 0.7 * vel * ((-t * 22.0).exp() * rng.bip() + 0.6 * (-t * 30.0).exp() * (TAU * 190.0 * t).sin());
            }
            out[start + i] += s;
        }
    }
    normalize(out)
}

/// Bass notes: plucked, sustained, varying level.
fn bass() -> Vec<f32> {
    let mut rng = Rng(3);
    let mut out = vec![];
    let notes = [41.2f32, 55.0, 49.0, 61.7, 41.2, 73.4, 55.0, 46.2];
    let mut i = 0;
    while out.len() < (8.0 * SR) as usize {
        let f = notes[i % notes.len()];
        i += 1;
        let level = 10f32.powf((rng.bip() * 5.0) / 20.0);
        let len = (0.5 * SR) as usize;
        for j in 0..len {
            let t = j as f32 / SR;
            let env = (t / 0.004).min(1.0) * (0.35 + 0.65 * (-t * 6.0).exp());
            let s = (TAU * f * t).sin() + 0.4 * (TAU * 2.0 * f * t).sin() + 0.15 * (TAU * 3.0 * f * t).sin();
            out.push(level * env * s);
        }
    }
    normalize(out)
}

/// Strummed or played chords: plucked partials, varying level.
fn plucks() -> Vec<f32> {
    let mut rng = Rng(5);
    let mut out = vec![];
    let chords = [[196.0f32, 246.9, 293.7], [220.0, 261.6, 329.6], [174.6, 220.0, 261.6], [196.0, 261.6, 329.6]];
    let mut i = 0;
    while out.len() < (8.0 * SR) as usize {
        let c = chords[i % chords.len()];
        i += 1;
        let level = 10f32.powf((rng.bip() * 6.0) / 20.0);
        let len = (0.25 * SR) as usize;
        for j in 0..len {
            let t = j as f32 / SR;
            let env = (t / 0.002).min(1.0) * (-t * 7.0).exp();
            let s: f32 = c.iter().map(|f| (1..6).map(|k| (TAU * f * k as f32 * t).sin() / (k * k) as f32).sum::<f32>()).sum();
            out.push(level * env * s);
        }
    }
    normalize(out)
}

struct Run {
    gr_p95: f32,
    gr_avg: f32,
    /// RMS of the input and of the gain cell's output, in dB.
    rms_in: f32,
    rms_out: f32,
}

fn run(signal: &[f32], settings: &FetSettings, input_db: f32) -> Run {
    let mut fet = Fet::new(SR * OVERSAMPLE as f32);
    fet.set(settings);
    let g = 10f32.powf((input_db + INPUT_GAIN_DB) / 20.0);
    let block = (0.01 * SR) as usize;
    let (mut grs, mut sum_in, mut sum_out) = (vec![], 0.0f64, 0.0f64);
    let (mut block_gr, mut block_peak) = (0.0f32, 0.0f32);
    for (i, &x) in signal.iter().enumerate() {
        let d = x * g;
        let mut y = 0.0;
        for _ in 0..OVERSAMPLE {
            let (o, gr) = fet.process([d, d]);
            y = o[0];
            block_gr = block_gr.max(gr);
        }
        sum_in += (x * x) as f64;
        sum_out += (y * y) as f64;
        block_peak = block_peak.max(x.abs());
        if i % block == block - 1 {
            if block_peak > 10f32.powf(-40.0 / 20.0) {
                grs.push(block_gr);
            }
            block_gr = 0.0;
            block_peak = 0.0;
        }
    }
    grs.sort_by(|a, b| a.partial_cmp(b).unwrap());
    let n = signal.len() as f64;
    Run {
        gr_p95: grs[(grs.len() as f32 * 0.95) as usize],
        gr_avg: grs.iter().sum::<f32>() / grs.len() as f32,
        rms_in: (10.0 * (sum_in / n).log10()) as f32,
        rms_out: (10.0 * (sum_out / n).log10()) as f32,
    }
}

fn settings_of(values: &[(&str, Val)]) -> (FetSettings, f32, f32) {
    let mut s = FetSettings::default();
    let (mut input, mut output) = (-30.0, -18.0);
    s.attack = 3.0;
    s.release = 4.0;
    for (id, v) in values {
        match (*id, v) {
            ("input", Val::F(x)) => input = *x,
            ("output", Val::F(x)) => output = *x,
            ("attack", Val::F(x)) => s.attack = *x,
            ("release", Val::F(x)) => s.release = *x,
            ("ratio", Val::E(r)) => {
                s.ratio = match *r {
                    "4:1" => Ratio::R4,
                    "8:1" => Ratio::R8,
                    "12:1" => Ratio::R12,
                    "20:1" => Ratio::R20,
                    _ => Ratio::All,
                }
            }
            ("revision", Val::E(r)) => s.revision = if *r == "Bluey" { Revision::Early } else { Revision::LowNoise },
            _ => {}
        }
    }
    (s, input, output)
}

#[test]
#[ignore]
fn print_preset_tuning() {
    let (voc, drm, bas, plk) = (vocal(), drums(), bass(), plucks());
    for p in FACTORY {
        let signal = match p.folder {
            "Vocals" => &voc,
            "Drums" | "Special" => &drm,
            "Bass" => &bas,
            _ => &plk,
        };
        let (s, input, output) = settings_of(p.values);
        let now = run(signal, &s, input);
        let now_level = now.rms_out + output + OUTPUT_GAIN_DB - now.rms_in;
        let target = TARGETS.iter().find(|t| t.0 == p.name).map(|t| t.1).unwrap_or(8.0);
        // Input for the target reduction (bisection; reduction rises with Input)
        let (mut lo, mut hi) = (-60.0f32, 0.0f32);
        for _ in 0..30 {
            let mid = 0.5 * (lo + hi);
            if run(signal, &s, mid).gr_p95 < target {
                lo = mid;
            } else {
                hi = mid;
            }
        }
        let new_in = (0.5 * (lo + hi) * 2.0).round() / 2.0;
        let new = run(signal, &s, new_in);
        // Output for the same loudness as the input
        let new_out = ((now.rms_in - new.rms_out - OUTPUT_GAIN_DB) * 2.0).round() / 2.0;
        println!(
            "{:22} {:?}  now in {input:6.1} out {output:6.1}: GR p95 {:5.1} avg {:5.1}, level {:+5.1} dB  ->  in {new_in:6.1} out {new_out:6.1}: GR p95 {:5.1} avg {:5.1}",
            p.name, s.ratio, now.gr_p95, now.gr_avg, now_level, new.gr_p95, new.gr_avg
        );
    }
}
