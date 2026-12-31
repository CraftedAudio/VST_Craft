use super::*;
use crate::balance::{Range, DEFAULT_TONES};
use crate::grid::{band_at, band_hz, sample};
use std::f32::consts::PI;

const SR: f32 = 48_000.0;

fn noise(n: usize) -> Vec<f32> {
    let mut s = 12345u32;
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

fn filtered(x: &[f32], shape: FilterShape, freq: f64, gain_db: f64, q: f64) -> Vec<f32> {
    let mut sos = Sos::identity();
    design_band(&BandDesign { shape, freq, gain_db, q, slope_db: 12.0 }, SR as f64, &mut sos);
    let mut st = [BiquadState::default(); MAX_SECTIONS];
    x.iter().map(|v| sos.process(&mut st, *v as f64) as f32).collect()
}

fn bump(x: &[f32], freq: f64, gain_db: f64) -> Vec<f32> {
    filtered(x, FilterShape::Bell, freq, gain_db, 1.0)
}

/// Runs mono audio through; returns the output, the average correction over the second half and
/// the engine.
fn run(x: &[f32], s: &Settings) -> (Vec<f32>, Bands, Fuller) {
    let mut e = Fuller::new(SR);
    e.reset(s);
    let f = FrozenCurve::default();
    let mut y = x.to_vec();
    let (mut avg, mut n) = ([0.0; BANDS], 0.0);
    let half = y.len() / 2;
    for (i, block) in y.chunks_mut(173).enumerate() {
        e.process(block, None, None, s, &f);
        if i * 173 > half {
            n += 1.0;
            for (a, c) in avg.iter_mut().zip(e.gains(0)) {
                *a += c;
            }
        }
    }
    avg.iter_mut().for_each(|a| *a /= n);
    (y, avg, e)
}

fn at(v: &Bands, hz: f32) -> f32 {
    sample(v, band_at(hz))
}

fn loudness(x: &[f32]) -> f32 {
    let f = k_weighting(SR as f64);
    let mut m = KMeter::default();
    let mut sum = 0.0;
    for v in x {
        m.push(&f, [*v, *v], 1.0);
        sum += m.power;
    }
    lufs(sum / x.len() as f64)
}

#[test]
fn zero_amount_is_a_pure_delay_in_every_mode() {
    let x = noise(24_000);
    for mode in [Mode::Normal, Mode::High, Mode::LowLatency] {
        let s = Settings { amount: 0.0, mode, ..Default::default() };
        let d = Fuller::new(SR).latency(&s);
        assert_eq!(d, if mode == Mode::LowLatency { 0 } else { 2048 });
        let (y, _, _) = run(&x, &s);
        let worst = (d..x.len()).map(|i| (y[i] - x[i - d]).abs()).fold(0.0, f32::max);
        assert!(worst < 1e-5, "{worst}");
    }
}

#[test]
fn delta_plus_input_is_the_output() {
    let x = bump(&noise(48_000), 800.0, 10.0);
    let s = Settings { amount: 7.0, ..Default::default() };
    let (wet, _, _) = run(&x, &s);
    let (delta, _, _) = run(&x, &Settings { delta: true, ..s });
    let worst = (2048..x.len()).map(|i| (x[i - 2048] + delta[i] - wet[i]).abs()).fold(0.0, f32::max);
    assert!(worst < 1e-5, "{worst}");
}

#[test]
fn bumps_and_dips_are_evened_out_and_even_noise_is_left_alone() {
    let flat = noise(192_000);
    for mode in [Mode::Normal, Mode::High, Mode::LowLatency] {
        let s = Settings { amount: 7.0, mode, ..Default::default() };
        let (_, calm, _) = run(&flat, &s);
        let (_, up, _) = run(&bump(&flat, 800.0, 10.0), &s);
        let (_, down, _) = run(&bump(&flat, 800.0, -10.0), &s);
        let mean = calm.iter().map(|v| v.abs()).sum::<f32>() / BANDS as f32;
        println!("{mode:?}: even {mean:.2} dB, bump {:.2}, dip {:.2}, bump at 8k {:.2}", at(&up, 800.0), at(&down, 800.0), at(&up, 8000.0));
        assert!(mean < 1.0, "{mean}");
        assert!((-8.0..-4.0).contains(&at(&up, 800.0)));
        assert!((3.5..8.0).contains(&at(&down, 800.0)));
    }
}

#[test]
fn the_tilt_of_the_sound_is_kept() {
    // 4 dB per octave darker than pink over the whole range
    let mut x = noise(192_000);
    for f in [60.0, 240.0, 960.0, 3840.0, 15_360.0] {
        x = filtered(&x, FilterShape::HighShelf, f, -8.0, 0.4);
    }
    let (_, g, _) = run(&x, &Settings { amount: 7.0, ..Default::default() });
    let tilt = at(&g, 4000.0) - at(&g, 200.0);
    println!("correction from 200 Hz to 4 kHz: {tilt:.2} dB");
    assert!(tilt.abs() < 3.0, "{tilt}");
}

#[test]
fn level_only_matters_when_squashing() {
    let x = bump(&noise(144_000), 800.0, 8.0);
    let quiet: Vec<f32> = x.iter().map(|v| v * 0.2).collect();
    let far = |a: &Bands, b: &Bands| a.iter().zip(b).map(|(a, b)| (a - b).abs()).fold(0.0, f32::max);
    let s = Settings { amount: 7.0, ..Default::default() };
    assert!(far(&run(&x, &s).1, &run(&quiet, &s).1) < 0.1);
    let s = Settings { amount: 10.0, calibration_db: 5.0, ..s };
    let ((loud, _, e), (soft, _, _)) = (run(&x, &s), run(&quiet, &s));
    let (from, to) = (loudness(&x[48_000..]) - loudness(&quiet[48_000..]), loudness(&loud[48_000..]) - loudness(&soft[48_000..]));
    println!("14 dB of level difference becomes {to:.1} dB, squash meter {:.1}", e.squashed(0));
    assert!(from > 13.9 && (3.0..9.0).contains(&to), "{to}");
}

#[test]
fn calibrated_input_is_neither_raised_nor_lowered_much() {
    for gain in [0.1, 1.0, 3.0] {
        let x: Vec<f32> = noise(240_000).iter().map(|v| v * gain).collect();
        let s = Settings { amount: 10.0, ..Default::default() };
        let cal = run(&x, &s).2.suggested_calibration().unwrap();
        let (y, _, e) = run(&x, &Settings { calibration_db: cal, ..s });
        let change = loudness(&y[96_000..]) - loudness(&x[96_000..]);
        println!("gain {gain}: cal {cal:.1} dB, change {change:.2} dB, set trim {:.2}", e.suggested_trim().unwrap());
        assert!(change.abs() < 2.5, "{change}");
        assert!((e.suggested_trim().unwrap() + change).abs() < 0.7);
    }
}

#[test]
fn tone_controls_push_their_area_and_give_way_elsewhere() {
    let x = noise(144_000);
    let mut s = Settings { amount: 7.0, ..Default::default() };
    s.tuning.tones[3].level = [6.0; 2];
    let (_, g, _) = run(&x, &s);
    println!("highs up: 10k {:.2}, 100 Hz {:.2}", at(&g, 10_000.0), at(&g, 100.0));
    assert!(at(&g, 10_000.0) > 3.0 && at(&g, 100.0) < -0.5);
    s.tuning.tones[3].on = false;
    assert!(at(&run(&x, &s).1, 10_000.0) < 1.0);
}

#[test]
fn range_and_limits_hold() {
    let x = bump(&bump(&noise(144_000), 200.0, 12.0), 5000.0, -12.0);
    let s = Settings { amount: 8.0, max_boost: Some(2.0), max_cut: Some(3.0), ..Default::default() };
    let (_, g, _) = run(&x, &s);
    assert!(g.iter().all(|v| (-3.001..2.001).contains(v)));
    assert!(at(&g, 200.0) < -2.0 && at(&g, 5000.0) > 1.0);
    let mut s = Settings { amount: 7.0, ..Default::default() };
    s.tuning.range = Range { low: 1500.0, high: 20_000.0, exclude: false };
    let (_, g, _) = run(&x, &s);
    assert!(at(&g, 100.0).abs() < 0.3, "{}", at(&g, 100.0));
    s.tuning.range = Range { low: 300.0, high: 1500.0, exclude: true };
    let w = s.tuning.range.weights();
    assert!(at(&w, 670.0) < 0.4 && at(&w, 60.0) > 0.9 && at(&w, 10_000.0) > 0.9);
}

#[test]
fn noise_guard_leaves_hiss_down() {
    // A dark tone complex over quiet hiss, then the hiss alone
    let hiss = noise(240_000);
    let x: Vec<f32> = (0..240_000)
        .map(|i| {
            let t = i as f32 / SR;
            let tone: f32 = (1..=12).map(|h| (2.0 * PI * 150.0 * h as f32 * t).sin() / h as f32).sum();
            hiss[i] * 0.04 + if i < 120_000 { 0.1 * tone } else { 0.0 }
        })
        .collect();
    let end = |guard: f32| {
        let (y, _, _) = run(&x, &Settings { amount: 9.0, noise_guard: guard, ..Default::default() });
        loudness(&y[200_000..]) - loudness(&x[200_000..])
    };
    let (open, guarded) = (end(0.0), end(1.0));
    println!("hiss in the pause: {open:.1} dB without, {guarded:.1} dB with the guard");
    assert!(guarded < 1.0 && open > guarded + 2.0);
}

#[test]
fn auto_gain_keeps_the_loudness() {
    let x = bump(&noise(240_000), 2500.0, 12.0);
    let s = Settings { amount: 7.0, auto_gain: true, ..Default::default() };
    let change = |s: &Settings| loudness(&run(&x, s).0[96_000..]) - loudness(&x[96_000..]);
    let (with, without) = (change(&s), change(&Settings { auto_gain: false, ..s }));
    println!("{without:.2} dB without, {with:.2} dB with");
    assert!(with.abs() < 0.3 && without.abs() > 1.0);
}

#[test]
fn hits_pass_with_transient_protection() {
    let base = noise(96_000);
    let x: Vec<f32> = base.iter().enumerate().map(|(i, v)| v * if i % 24_000 < 2400 { 3.0 } else { 0.05 }).collect();
    let x = bump(&x, 3000.0, 12.0);
    let hit = |amount: f32| {
        let (y, _, _) = run(&x, &Settings { amount: 7.0, protect_transients: amount, ..Default::default() });
        let from = 72_000 + 2048;
        10.0 * (y[from..from + 960].iter().map(|v| v * v).sum::<f32>() / x[72_000..72_960].iter().map(|v| v * v).sum::<f32>()).log10()
    };
    println!("hit {:.2} dB, protected {:.2} dB", hit(0.0), hit(1.0));
    assert!(hit(1.0).abs() < 0.5 * hit(0.0).abs());
}

#[test]
fn learned_curves_hold_and_scale() {
    let x = bump(&noise(144_000), 800.0, 10.0);
    let mut e = Fuller::new(SR);
    let f = FrozenCurve::default();
    let s = Settings { amount: 5.0, ..Default::default() };
    let feed = |e: &mut Fuller, s: &Settings, x: &[f32]| {
        let mut y = x.to_vec();
        y.chunks_mut(256).for_each(|b| e.process(b, None, None, s, &f));
    };
    feed(&mut e, &Settings { learn: true, ..s }, &x);
    feed(&mut e, &s, &x[..4096]);
    assert!(f.ready.load(Ordering::Relaxed));
    let held = f.cuts[0][band_at(800.0) as usize].load(Ordering::Relaxed);
    assert!(held < -2.0, "{held}");
    feed(&mut e, &Settings { freeze: true, amount: 7.0, ..s }, &noise(48_000));
    let want = held * strength(7.0) / strength(5.0);
    assert!((e.gains(0)[band_at(800.0) as usize] - want).abs() < 0.05);
}

#[test]
fn mixed_phase_filters_match_the_curve_and_barely_ring_ahead() {
    let mut gain = [0.0; BANDS];
    for (b, g) in gain.iter_mut().enumerate() {
        let x = |hz: f32| (band_hz(b) / hz).log2();
        *g = 6.0 * (-(x(6000.0) / 1.2).powi(2)).exp() - 7.0 * (-(x(500.0) / 0.3).powi(2)).exp();
    }
    let mut detail = gain;
    smooth(&mut detail, &[2.0; BANDS]);
    detail.iter_mut().zip(&gain).for_each(|(d, g)| *d = g - *d);
    let mut h = vec![0.0; 2048];
    Designer::new(2048, SR).design_mixed(&gain, &detail, 512, &mut h);
    for hz in [60.0, 200.0, 500.0, 1500.0, 6000.0, 15_000.0] {
        let w = 2.0 * PI * hz / SR;
        let (re, im) = h.iter().enumerate().fold((0.0, 0.0), |(re, im), (n, x)| (re + x * (w * n as f32).cos(), im - x * (w * n as f32).sin()));
        let db = 10.0f32 * (re * re + im * im).log10();
        assert!((db - at(&gain, hz)).abs() < 0.6, "{hz}: {db} vs {}", at(&gain, hz));
    }
    let energy = |r: std::ops::Range<usize>| h[r].iter().map(|x| x * x).sum::<f32>();
    let ahead = 10.0 * (energy(0..512 - 96) / energy(0..2048)).log10();
    println!("more than 2 ms ahead: {ahead:.1} dB");
    assert!(ahead < -30.0, "{ahead}");
}

#[test]
fn output_filters_and_every_extreme_stay_finite() {
    for sr in [44_100.0, 96_000.0, 192_000.0] {
        let mut e = Fuller::new(sr);
        let f = FrozenCurve::default();
        let x = noise(60_000);
        for (mode, exclude) in [(Mode::Normal, false), (Mode::High, true), (Mode::LowLatency, false)] {
            let mut tones = DEFAULT_TONES;
            tones.iter_mut().for_each(|t| t.level = [10.0, -10.0]);
            let tuning = Tuning { attack: 0.0, release: 0.0, tones, range: Range { low: 100.0, high: 9000.0, exclude }, fine: false };
            let s = Settings { amount: 10.0, tuning, mode, link: 0.0, mid_side: exclude, calibration_db: 24.0, noise_guard: 0.0, auto_gain: true, low_cut: Some(80.0), high_cut: Some(12_000.0), listen: exclude.then_some(1), ..Default::default() };
            let (mut l, mut r) = (x.clone(), bump(&x, 500.0, 12.0));
            for (l, r) in l.chunks_mut(100).zip(r.chunks_mut(100)) {
                e.process(l, Some(r), None, &s, &f);
            }
            let peak = l.iter().chain(&r).fold(0.0f32, |m, v| m.max(v.abs()));
            assert!(peak.is_finite() && peak < 6.0, "{sr} {mode:?}: {peak}");
            // Silence comes out as silence
            let (mut l, mut r) = (vec![0.0; 48_000], vec![0.0; 48_000]);
            e.process(&mut l, Some(&mut r), None, &s, &f);
            assert!(l[40_000..].iter().all(|v| v.abs() < 1e-4));
        }
    }
}

/// `cargo test -p birchsound_dsp --release fuller -- --ignored --nocapture`
#[test]
#[ignore]
fn cpu() {
    for sr in [48_000.0, 96_000.0, 192_000.0] {
        for (name, mode, link) in [("normal", Mode::Normal, 1.0), ("normal split", Mode::Normal, 0.0), ("high split", Mode::High, 0.0), ("low latency", Mode::LowLatency, 1.0)] {
            let mut e = Fuller::new(sr);
            let f = FrozenCurve::default();
            let s = Settings { amount: 8.0, mode, link, ..Default::default() };
            let x = noise(sr as usize * 4);
            let (mut l, mut r) = (x.clone(), x.iter().rev().copied().collect::<Vec<_>>());
            let t = std::time::Instant::now();
            for (l, r) in l.chunks_mut(256).zip(r.chunks_mut(256)) {
                e.process(l, Some(r), None, &s, &f);
            }
            println!("{sr} {name}: {:.1} % of one core", t.elapsed().as_secs_f64() / 4.0 * 100.0);
        }
    }
}
