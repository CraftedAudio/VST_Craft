use super::*;
use std::f32::consts::PI;
use crate::grid::{band_at, sample};
use craft_dsp::filter::{BandDesign, Shape as FilterShape};

const SR: f32 = 48_000.0;

fn noise(n: usize) -> Vec<f32> {
    let mut s = 12345u32;
    // Pink (Voss-style sum of one-pole filtered white)
    let mut p = [0.0f32; 3];
    (0..n)
        .map(|_| {
            s = s.wrapping_mul(1664525).wrapping_add(1013904223);
            let w = s as f32 / u32::MAX as f32 * 2.0 - 1.0;
            p[0] = 0.99765 * p[0] + w * 0.0990460;
            p[1] = 0.96300 * p[1] + w * 0.2965164;
            p[2] = 0.57000 * p[2] + w * 1.0526913;
            0.03 * (p[0] + p[1] + p[2] + w * 0.1848)
        })
        .collect()
}

fn with_bell(x: &[f32], freq: f64, gain_db: f64, q: f64) -> Vec<f32> {
    let mut sos = Sos::identity();
    design_band(&BandDesign { shape: FilterShape::Bell, freq, gain_db, q, slope_db: 12.0 }, SR as f64, &mut sos);
    let mut st = [BiquadState::default(); MAX_SECTIONS];
    x.iter().map(|v| sos.process(&mut st, *v as f64) as f32).collect()
}

fn voice(n: usize, f0: f32) -> Vec<f32> {
    (0..n)
        .map(|i| {
            let t = i as f32 / SR;
            (1..=40).map(|h| (2.0 * PI * f0 * h as f32 * t).sin() / h as f32).sum::<f32>() * 0.1
        })
        .collect()
}

/// Runs mono audio through and returns the output and the average cuts over the second half.
fn run(x: &[f32], s: &Settings) -> (Vec<f32>, Bands) {
    let mut e = Smoother::new(SR);
    e.reset(s);
    let f = FrozenCurve::default();
    let mut y = x.to_vec();
    let (mut avg, mut n) = ([0.0; BANDS], 0.0);
    let half = y.len() / 2;
    for (i, block) in y.chunks_mut(173).enumerate() {
        e.process(block, None, None, s, &f);
        if i * 173 > half {
            n += 1.0;
            for (a, c) in avg.iter_mut().zip(e.cuts(0)) {
                *a += c;
            }
        }
    }
    avg.iter_mut().for_each(|a| *a /= n);
    (y, avg)
}

#[test]
fn zero_depth_is_a_pure_delay_in_every_mode() {
    let x = noise(24_000);
    for (linear, low_latency) in [(false, false), (true, false), (false, true)] {
        let s = Settings { depth: 0.0, linear, low_latency, ..Default::default() };
        let d = Smoother::new(SR).latency(&s);
        assert_eq!(d, if low_latency { 0 } else if linear { 3072 } else { 2048 });
        let (y, _) = run(&x, &s);
        let worst = (d..x.len()).map(|i| (y[i] - x[i - d]).abs()).fold(0.0, f32::max);
        assert!(worst < 1e-5, "{worst}");
    }
}

#[test]
fn delta_plus_output_is_the_input() {
    let x = with_bell(&noise(48_000), 3000.0, 15.0, 8.0);
    for linear in [false, true] {
        let s = Settings { depth: 8.0, linear, ..Default::default() };
        let (wet, _) = run(&x, &s);
        let (delta, _) = run(&x, &Settings { delta: true, ..s });
        let d = Smoother::new(SR).latency(&s);
        let worst = (d..x.len()).map(|i| (wet[i] + delta[i] - x[i - d]).abs()).fold(0.0, f32::max);
        assert!(worst < 1e-5, "{worst}");
        assert!(delta[24_000..].iter().any(|v| v.abs() > 0.01));
    }
}

#[test]
fn resonances_are_cut_and_even_noise_is_left_alone() {
    let flat = noise(96_000);
    let bumpy = with_bell(&flat, 3000.0, 15.0, 8.0);
    for hard in [false, true] {
        let s = Settings { tuning: Tuning { hard, ..Default::default() }, ..Default::default() };
        let (_, calm) = run(&flat, &s);
        let (_, busy) = run(&bumpy, &s);
        let mean = calm.iter().sum::<f32>() / BANDS as f32;
        let peak = sample(&busy, band_at(3000.0));
        println!("hard {hard}: noise {mean:.2} dB, resonance {peak:.2} dB, at 600 Hz {:.2}", sample(&busy, band_at(600.0)));
        assert!(mean < 1.0, "{mean}");
        assert!((4.0..14.0).contains(&peak), "{peak}");
        assert!(sample(&busy, band_at(600.0)) < 1.5);
    }
}

#[test]
fn soft_mode_ignores_level_and_hard_mode_follows_it() {
    let x = with_bell(&noise(96_000), 3000.0, 15.0, 8.0);
    let quiet: Vec<f32> = x.iter().map(|v| v * 0.1).collect();
    let at = |x: &[f32], hard| {
        let s = Settings { depth: 3.0, tuning: Tuning { hard, ..Default::default() }, ..Default::default() };
        sample(&run(x, &s).1, band_at(3000.0))
    };
    assert!((at(&x, false) - at(&quiet, false)).abs() < 0.1);
    assert!(at(&x, true) > at(&quiet, true) + 2.0, "{} {}", at(&x, true), at(&quiet, true));
}

#[test]
fn limits_and_curve_hold() {
    let x = with_bell(&noise(96_000), 3000.0, 15.0, 8.0);
    let base = Settings { depth: 9.0, ..Default::default() };
    let (_, limited) = run(&x, &Settings { max_cut: Some(3.0), ..base });
    assert!(limited.iter().all(|c| *c <= 3.001));
    let mut nodes = [Node::default(); NODES];
    nodes[0] = Node { on: true, shape: FilterShape::HighCut, freq: 1000.0, slope_db: 48.0, ..Default::default() };
    let (_, below) = run(&x, &Settings { nodes, ..base });
    assert!(sample(&below, band_at(3000.0)) < 0.05);
}

#[test]
fn protected_harmonics_keep_a_voice_but_not_a_ringing_harmonic() {
    let v = voice(96_000, 220.0);
    let ring: Vec<f32> = v.iter().enumerate().map(|(i, x)| x + 0.1 * (2.0 * PI * 2200.0 * i as f32 / SR).sin()).collect();
    let s = Settings { depth: 6.0, tuning: Tuning { detail: 9.0, ..Default::default() }, ..Default::default() };
    let safe = Settings { protect_harmonics: 1.0, ..s };
    let harmonics = |c: &Bands| (3..=9).map(|h| sample(c, band_at(220.0 * h as f32))).sum::<f32>() / 7.0;
    let (open, kept) = (harmonics(&run(&v, &s).1), harmonics(&run(&v, &safe).1));
    let caught = sample(&run(&ring, &safe).1, band_at(2200.0));
    println!("harmonics cut {open:.2} dB, protected {kept:.2} dB, ringing one {caught:.2} dB");
    assert!(open > 3.0 && kept < 0.3 * open);
    assert!(caught > 4.0);
}

#[test]
fn protected_transients_keep_more_of_a_hit() {
    // A resonant pluck twice a second: decaying partials with a strong 2 kHz ring
    let x: Vec<f32> = (0..96_000)
        .map(|i| {
            let t = i as f32 / SR;
            let e = (-(t * 2.0).fract() * 0.5 * 12.0).exp();
            0.4 * e * (2.0 * PI * 2000.0 * t).sin() + 0.02 * e * (2.0 * PI * 300.0 * t).sin()
        })
        .collect();
    let s = Settings { depth: 8.0, tuning: Tuning { attack: 0.0, ..Default::default() }, ..Default::default() };
    let hit = |y: &[f32]| y[48_000 + 2048..48_000 + 2048 + 960].iter().map(|v| v * v).sum::<f32>();
    let plain = hit(&run(&x, &s).0);
    let kept = hit(&run(&x, &Settings { protect_transients: 1.0, ..s }).0);
    println!("hit energy {:.1} dB up", 10.0 * (kept / plain).log10());
    assert!(kept > 1.5 * plain);
}

#[test]
fn auto_gain_restores_loudness() {
    let x = with_bell(&noise(480_000), 2500.0, 18.0, 3.0);
    let s = Settings { depth: 9.0, tuning: Tuning { detail: 3.0, ..Default::default() }, ..Default::default() };
    let level = |x: &[f32]| {
        let k = k_weighting(SR as f64);
        let mut st = [BiquadState::default(); 2];
        x.iter().enumerate().map(|(i, v)| { let y = st[0].process(&k[0], *v as f64); let y = st[1].process(&k[1], y); if i > 240_000 { y * y } else { 0.0 } }).sum::<f64>().log10() * 10.0
    };
    let (before, plain, auto) = (level(&x), level(&run(&x, &s).0), level(&run(&x, &Settings { auto_gain: true, ..s }).0));
    println!("{:.2} dB without, {:.2} dB with", plain - before, auto - before);
    assert!(plain < before - 1.0 && (auto - before).abs() < 0.3);
}

#[test]
fn learned_curve_is_held() {
    let x = with_bell(&noise(96_000), 3000.0, 15.0, 8.0);
    let mut e = Smoother::new(SR);
    let f = FrozenCurve::default();
    let mut s = Settings { learn: true, ..Default::default() };
    e.process(&mut x.clone(), None, None, &s, &f);
    s.learn = false;
    s.freeze = true;
    e.process(&mut noise(48_000), None, None, &s, &f);
    let a = *e.cuts(0);
    assert!(sample(&a, band_at(3000.0)) > 3.0);
    e.process(&mut vec![0.0; 24_000], None, None, &s, &f);
    assert!(a.iter().zip(e.cuts(0)).all(|(a, b)| (a - b).abs() < 0.01));
}

#[test]
fn stereo_modes_are_transparent_when_linked_and_switch_cleanly() {
    let a = with_bell(&noise(96_000), 3000.0, 15.0, 8.0);
    let b: Vec<f32> = a.iter().rev().copied().collect();
    let f = FrozenCurve::default();
    let mut s = Settings { depth: 7.0, ..Default::default() };
    let render = |switch: bool, s: &mut Settings| {
        let mut e = Smoother::new(SR);
        let (mut l, mut r) = (a.clone(), b.clone());
        for (i, (l, r)) in l.chunks_mut(256).zip(r.chunks_mut(256)).enumerate() {
            s.mid_side = switch && i > 200;
            e.process(l, Some(r), None, s, &f);
        }
        l
    };
    let (fixed, switched) = (render(false, &mut s), render(true, &mut s));
    let worst = fixed.iter().zip(&switched).map(|(a, b)| (a - b).abs()).fold(0.0, f32::max);
    assert!(worst < 2e-3, "{worst}");
}

#[test]
fn extreme_settings_and_rates_stay_finite() {
    for sr in [44_100.0, 96_000.0, 192_000.0] {
        let mut e = Smoother::new(sr);
        let f = FrozenCurve::default();
        let x = noise(60_000);
        for (q, linear, low_latency, hard) in [(Quality::Ultra, false, false, true), (Quality::High, true, false, false), (Quality::Normal, false, true, true)] {
            let t = Tuning { hard, detail: 10.0, attack: 0.0, release: 0.0, ..Default::default() };
            let s = Settings { depth: 10.0, quality: q, linear, low_latency, tuning: t, link: 0.0, mid_side: linear, protect_harmonics: 1.0, protect_transients: 0.5, auto_gain: true, ..Default::default() };
            let (mut l, mut r) = (x.clone(), with_bell(&x, 500.0, 12.0, 4.0));
            for (l, r) in l.chunks_mut(100).zip(r.chunks_mut(100)) {
                e.process(l, Some(r), None, &s, &f);
            }
            let peak = l.iter().chain(&r).fold(0.0f32, |m, v| m.max(v.abs()));
            assert!(peak.is_finite() && peak < 4.0, "{sr} {q:?}: {peak}");
        }
    }
}

/// `cargo test -p birchsound_dsp --release -- --ignored --nocapture cpu`
#[test]
#[ignore]
fn cpu() {
    for sr in [48_000.0, 96_000.0, 192_000.0] {
        for (name, quality, linear, low_latency, link) in [
            ("normal", Quality::Normal, false, false, 1.0),
            ("normal unlinked", Quality::Normal, false, false, 0.0),
            ("high", Quality::High, false, false, 1.0),
            ("ultra", Quality::Ultra, false, false, 1.0),
            ("ultra unlinked", Quality::Ultra, false, false, 0.0),
            ("linear", Quality::Normal, true, false, 1.0),
            ("low latency", Quality::Normal, false, true, 1.0),
        ] {
            let mut e = Smoother::new(sr);
            let f = FrozenCurve::default();
            let s = Settings { quality, linear, low_latency, link, ..Default::default() };
            let x = with_bell(&noise(sr as usize * 4), 3000.0, 15.0, 8.0);
            let (mut l, mut r) = (x.clone(), x.iter().rev().copied().collect::<Vec<_>>());
            let t = std::time::Instant::now();
            let mut worst = 0.0f64;
            for (l, r) in l.chunks_mut(256).zip(r.chunks_mut(256)) {
                let b = std::time::Instant::now();
                e.process(l, Some(r), None, &s, &f);
                worst = worst.max(b.elapsed().as_secs_f64());
            }
            println!("{sr} {name}: {:.1} % of one core, worst 256-sample block {:.2} ms", t.elapsed().as_secs_f64() / 4.0 * 100.0, worst * 1000.0);
        }
    }
}
