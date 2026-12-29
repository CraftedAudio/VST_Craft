//! Tests from the spec's checklist: decay accuracy per mode, damping, stability, stereo
//! decorrelation, a bit-exact dry path, sample-rate independence and click-free switching.

use super::*;
use crate::blocks::Rng;

const SR: f32 = 48_000.0;

fn settings(mode: usize) -> Settings {
    Settings {
        mode,
        color: Color::Now,
        predelay_ms: 0.0,
        decay_s: 2.0,
        size: 0.5,
        attack: 0.3,
        early_diffusion: 0.7,
        late_diffusion: 0.7,
        bass_mult: 1.0,
        bass_freq: 500.0,
        high_shelf_db: 0.0,
        high_freq: 16_000.0,
        mod_rate: 0.8,
        mod_depth: 0.4,
        high_cut: 20_000.0,
        low_cut: 10.0,
    }
}

/// The stereo impulse response.
fn impulse_response(s: &Settings, sr: f32, seconds: f32) -> Vec<[f32; 2]> {
    let mut e = Engine::new(sr);
    e.update(s);
    (0..(seconds * sr) as usize)
        .map(|n| {
            let x = if n == 0 { 1.0 } else { 0.0 };
            e.process([x, x], 0.0, 0.25)
        })
        .collect()
}

/// The response to a loud 10 ms noise burst, from the end of the burst. Modes with short
/// converter word lengths need real signal levels: a lone impulse sinks into their
/// quantization floor early, as it would on the hardware.
fn burst_response(s: &Settings, sr: f32, seconds: f32) -> Vec<[f32; 2]> {
    let mut e = Engine::new(sr);
    e.update(s);
    let burst = (0.01 * sr) as usize;
    let mut rng = Rng::new(17);
    let out: Vec<[f32; 2]> = (0..(seconds * sr) as usize + burst)
        .map(|n| {
            let x = if n < burst { 0.7 * rng.bipolar() } else { 0.0 };
            e.process([x, x], 0.0, 0.25)
        })
        .collect();
    out[burst..].to_vec()
}

/// RT60 of a band of the response (sum of both channels), from the Schroeder decay curve
/// between -5 and -25 dB.
fn rt60(ir: &[[f32; 2]], freq: f32, sr: f32) -> f32 {
    let mut f = craft_dsp::filter::Svf::new(freq, 1.2, sr);
    let band: Vec<f64> = ir.iter().map(|v| f.process(v[0] + v[1]).band as f64).collect();
    let mut edc = vec![0.0f64; band.len()];
    let mut acc = 0.0;
    for i in (0..band.len()).rev() {
        acc += band[i] * band[i];
        edc[i] = acc;
    }
    let total = edc[0].max(1e-30);
    let db = |i: usize| 10.0 * (edc[i] / total).max(1e-30).log10();
    let t5 = (0..edc.len()).find(|&i| db(i) < -5.0).unwrap_or(0);
    let t25 = (0..edc.len()).find(|&i| db(i) < -25.0).unwrap_or(edc.len() - 1);
    3.0 * (t25 - t5) as f32 / sr
}

#[test]
fn rt60_matches_decay_in_every_mode() {
    let mut failures = Vec::new();
    for (i, def) in MODES.iter().enumerate() {
        if def.kind == Kind::Nonlinear {
            continue;
        }
        let s = settings(i);
        let ir = burst_response(&s, SR, 4.0);
        let t = rt60(&ir, 1_000.0, SR);
        println!("{:16} RT60 {:.2} s", def.name, t);
        if (t / s.decay_s - 1.0).abs() > 0.1 {
            failures.push(format!("{}: {t:.2} s", def.name));
        }
    }
    assert!(failures.is_empty(), "RT60 off by more than 10 % for a 2 s setting: {failures:?}");
}

#[test]
fn bass_mult_and_high_shelf_change_band_decays() {
    let mut s = settings(modes::index::CONCERT_HALL);
    s.bass_mult = 2.0;
    s.bass_freq = 500.0;
    s.high_shelf_db = -12.0;
    s.high_freq = 4_000.0;
    let ir = impulse_response(&s, SR, 7.0);
    let low = rt60(&ir, 120.0, SR);
    let mid = rt60(&ir, 1_200.0, SR);
    let high = rt60(&ir, 9_000.0, SR);
    println!("low {low:.2} mid {mid:.2} high {high:.2}");
    assert!((low / 4.0 - 1.0).abs() < 0.2, "low band should decay in about 4 s: {low:.2}");
    assert!((mid / 2.0 - 1.0).abs() < 0.15, "mids should decay in about 2 s: {mid:.2}");
    assert!(high < 0.6 * mid, "highs should decay faster: {high:.2} vs {mid:.2}");
}

#[test]
fn stays_stable_at_the_extremes() {
    for (i, def) in MODES.iter().enumerate() {
        for color in [Color::Seventies, Color::Eighties, Color::Now] {
            let mut s = settings(i);
            s.color = color;
            s.size = 1.0;
            s.decay_s = 70.0;
            s.bass_mult = 4.0;
            s.high_shelf_db = 0.0;
            s.early_diffusion = 1.0;
            s.late_diffusion = 1.0;
            s.mod_depth = 1.0;
            s.mod_rate = 10.0;
            let mut e = Engine::new(SR);
            e.update(&s);
            let mut rng = Rng::new(7);
            let mut peak = 0.0f32;
            for n in 0..(3.0 * SR) as usize {
                let x = if n < SR as usize { 0.5 * rng.bipolar() } else { 0.0 };
                let y = e.process([x, x], 0.0, 0.25);
                assert!(y[0].is_finite() && y[1].is_finite(), "{} {color:?}: not finite", def.name);
                peak = peak.max(y[0].abs()).max(y[1].abs());
            }
            assert!(peak < 8.0, "{} {color:?}: peak {peak}", def.name);
        }
    }
}

#[test]
fn mono_input_gives_a_decorrelated_tail() {
    for (i, def) in MODES.iter().enumerate() {
        let mut s = settings(i);
        if def.kind == Kind::Nonlinear {
            s.size = 1.0;
        }
        let ir = impulse_response(&s, SR, 1.0);
        let from = (0.1 * SR) as usize;
        let (mut lr, mut ll, mut rr) = (0.0f64, 0.0f64, 0.0f64);
        for v in &ir[from..] {
            lr += v[0] as f64 * v[1] as f64;
            ll += v[0] as f64 * v[0] as f64;
            rr += v[1] as f64 * v[1] as f64;
        }
        let corr = lr / (ll * rr).sqrt().max(1e-30);
        println!("{:16} correlation {corr:.3}", def.name);
        assert!(corr.abs() < 0.3, "{}: correlation {corr:.3}", def.name);
    }
}

#[test]
fn mix_zero_is_bit_identical_and_full_wet_has_no_dry() {
    let mut rng = Rng::new(3);
    for _ in 0..1000 {
        let dry = rng.bipolar();
        let wet = rng.bipolar();
        assert_eq!(mix(dry, wet, 0.0).to_bits(), dry.to_bits());
        assert_eq!(mix(dry, wet, 1.0).to_bits(), wet.to_bits());
    }
    // Equal power in the middle
    let a = mix(1.0, 0.0, 0.5);
    assert!((a - std::f32::consts::FRAC_1_SQRT_2).abs() < 1e-6);
}

#[test]
fn decay_is_the_same_at_other_sample_rates() {
    for mode in [modes::index::CONCERT_HALL, modes::index::PLATE, 4] {
        let s = settings(mode);
        let a = rt60(&impulse_response(&s, 48_000.0, 4.0), 1_000.0, 48_000.0);
        let b = rt60(&impulse_response(&s, 96_000.0, 4.0), 1_000.0, 96_000.0);
        assert!((a / b - 1.0).abs() < 0.1, "{}: {a:.2} s at 48 kHz, {b:.2} s at 96 kHz", MODES[mode].name);
    }
}

#[test]
fn switching_mode_and_color_does_not_click() {
    let mut s = settings(modes::index::CONCERT_HALL);
    let mut e = Engine::new(SR);
    e.update(&s);
    let tone = |n: usize| 0.3 * (std::f32::consts::TAU * 220.0 * n as f32 / SR).sin();
    let mut prev = [0.0f32; 2];
    let mut before = 0.0f32;
    let mut after = 0.0f32;
    let total = (2.0 * SR) as usize;
    for n in 0..total {
        if n % 32 == 0 {
            if n == total / 2 {
                s.mode = modes::index::PLATE;
                s.color = Color::Seventies;
            }
            e.update(&s);
        }
        let y = e.process([tone(n), tone(n)], 0.0, 0.25);
        let jump = (y[0] - prev[0]).abs().max((y[1] - prev[1]).abs());
        if n > total / 4 && n < total / 2 {
            before = before.max(jump);
        } else if n >= total / 2 && n < total / 2 + (0.3 * SR) as usize {
            after = after.max(jump);
        }
        prev = y;
    }
    assert!(after < 2.5 * before.max(1e-3), "a jump of {after} after the switch (steady state {before})");
}

#[test]
fn envelope_preview_has_the_right_shape() {
    let s = settings(modes::index::CONCERT_HALL);
    assert!(envelope_db(&s, 0.5) > envelope_db(&s, 1.5));
    assert!((envelope_db(&s, 1.0) - envelope_db(&s, 2.0) - 30.0).abs() < 1.0);
    let mut n = settings(modes::index::NONLINEAR);
    n.size = 0.5;
    let len = size_scale(&MODES[modes::index::NONLINEAR], 0.5);
    assert!(envelope_db(&n, len * 1.01) <= -90.0);
    n.attack = 1.0;
    assert!(envelope_db(&n, len * 0.9) > envelope_db(&n, len * 0.2), "reverse should rise");
}

/// Wet level against the input for steady noise at the default settings.
fn wet_level_db(mode: usize, seconds: f32) -> f64 {
    let mut s = settings(mode);
    s.high_shelf_db = -6.0;
    s.high_freq = 4_000.0;
    let mut e = Engine::new(SR);
    e.update(&s);
    let mut rng = Rng::new(11);
    let (mut xin, mut yout) = (0.0f64, 0.0f64);
    for n in 0..(seconds * SR) as usize {
        let x = 0.25 * rng.bipolar();
        let y = e.process([x, x], 0.0, 0.25);
        if n > SR as usize {
            xin += (x * x) as f64;
            yout += ((y[0] * y[0] + y[1] * y[1]) * 0.5) as f64;
        }
    }
    10.0 * (yout / xin).log10()
}

#[test]
fn every_mode_reaches_the_wet_level() {
    for (i, def) in MODES.iter().enumerate() {
        let db = wet_level_db(i, 2.5);
        assert!((db - WET_LEVEL_DB as f64).abs() < 1.0, "{}: wet {db:+.1} dB", def.name);
    }
}

/// Per mode, for calibrating `ModeDef::gain`.
#[test]
#[ignore]
fn print_wet_levels() {
    for (i, def) in MODES.iter().enumerate() {
        println!("{:16} wet {:+.1} dB", def.name, wet_level_db(i, 4.0));
    }
}

#[test]
fn ducking_reports_its_reduction() {
    let mut e = Engine::new(SR);
    e.update(&settings(0));
    let mut rng = Rng::new(3);
    for _ in 0..(0.3 * SR) as usize {
        e.process([0.5 * rng.bipolar(); 2], 0.0, 0.25);
    }
    assert_eq!(e.duck_reduction_db(), 0.0);
    // A steady loud input at 100 % ducks by most of the 30 dB range
    let mut max = 0.0f32;
    for _ in 0..(0.3 * SR) as usize {
        e.process([0.5 * rng.bipolar(); 2], 1.0, 0.25);
        max = max.max(e.duck_reduction_db());
    }
    assert!(max > 20.0 && max <= 30.0, "reduction {max}");
    // Silence: it recovers over the release
    for _ in 0..(2.0 * SR) as usize {
        e.process([0.0; 2], 1.0, 0.25);
    }
    assert!(e.duck_reduction_db() < 1.0, "still {} dB", e.duck_reduction_db());
}

/// Processing time per second of stereo audio, per mode (run with --release).
#[test]
#[ignore]
fn print_cpu() {
    for (i, def) in MODES.iter().enumerate() {
        let s = settings(i);
        let mut e = Engine::new(SR);
        e.update(&s);
        let mut rng = Rng::new(5);
        let start = std::time::Instant::now();
        let mut acc = 0.0f32;
        for n in 0..(10.0 * SR) as usize {
            if n % 32 == 0 {
                e.update(&s);
            }
            let x = 0.25 * rng.bipolar();
            let y = e.process([x, x], 0.0, 0.25);
            acc += y[0];
        }
        let secs = start.elapsed().as_secs_f64();
        println!("{:16} {:.2} % of one core ({acc:.1})", def.name, secs / 10.0 * 100.0);
    }
}

/// The Seventies converters don't bury the tail in noise: late in the tail of a dull sound,
/// what's above 5 kHz (nearly all converter noise) stays well below the tail.
#[test]
fn seventies_tails_fade_out_cleanly() {
    let mut failed = Vec::new();
    for mode in 0..MODES.len() {
        if MODES[mode].bits > 0 || MODES[mode].kind == Kind::Nonlinear {
            continue;
        }
        let mut s = settings(mode);
        s.color = Color::Seventies;
        let mut e = Engine::new(SR);
        e.update(&s);
        let pair = |f: f32| [craft_dsp::filter::Svf::new(f, 0.541, SR), craft_dsp::filter::Svf::new(f, 1.307, SR)];
        let (mut lp, mut hp) = (pair(1_500.0), pair(5_000.0));
        let mut rng = Rng::new(5);
        let (burst, from, to) = ((0.3 * SR) as usize, (1.4 * SR) as usize, (1.7 * SR) as usize);
        let (mut high, mut all) = (0.0f64, 0.0f64);
        for n in 0..to {
            let x = if n < burst { 0.5 * rng.bipolar() } else { 0.0 };
            let x = lp.iter_mut().fold(x, |v, f| f.lowpass(v));
            let y = e.process([x, x], 0.0, 0.25)[0];
            let h = hp.iter_mut().fold(y, |v, f| f.highpass(v));
            if n >= from {
                high += (h * h) as f64;
                all += (y * y) as f64;
            }
        }
        let db = |v: f64| 10.0 * (v / (to - from) as f64).max(1e-14).log10();
        println!("{:16} tail {:.1} dB, above 5 kHz {:.1} dB below it", MODES[mode].name, db(all), db(all) - db(high));
        if db(all) < -85.0 || db(all) - db(high) < 29.0 {
            failed.push(MODES[mode].name);
        }
    }
    assert!(failed.is_empty(), "{failed:?}");
}

#[test]
#[ignore]
fn print_hf_noise_by_color() {
    // A loud burst of noise band-limited to 3 kHz: nothing legitimate above 10 kHz
    for mode in [0usize, 5, 10] {
        for color in [Color::Seventies, Color::Eighties, Color::Now] {
            let mut s = settings(mode);
            s.color = color;
            let mut e = Engine::new(SR);
            e.update(&s);
            let mut lp = [craft_dsp::filter::Svf::new(3_000.0, 0.541, SR), craft_dsp::filter::Svf::new(3_000.0, 1.307, SR)];
            let mut hp = [craft_dsp::filter::Svf::new(10_000.0, 0.541, SR), craft_dsp::filter::Svf::new(10_000.0, 1.307, SR)];
            let mut rng = Rng::new(5);
            let burst = (0.3 * SR) as usize;
            let (mut hf, mut all) = ([0.0f64; 3], [0.0f64; 3]);
            for n in 0..(3.3 * SR) as usize {
                let mut x = if n < burst { 0.5 * rng.bipolar() } else { 0.0 };
                x = lp[0].lowpass(x); x = lp[1].lowpass(x);
                let y = e.process([x, x], 0.0, 0.25)[0];
                let h0 = hp[0].highpass(y); let h = hp[1].highpass(h0);
                let seg = if n < burst { 0 } else if n < burst + (SR as usize) { 1 } else { 2 };
                hf[seg] += (h * h) as f64;
                all[seg] += (y * y) as f64;
            }
            let db = |v: f64| 10.0 * v.max(1e-30).log10();
            println!(
                "mode {mode:2} {color:?}: HF/total  during {:6.1} dB  tail 0-1 s {:6.1} dB  tail 1-3 s {:6.1} dB   (tail 1-3 s level {:6.1} dB)",
                db(hf[0] / all[0]), db(hf[1] / all[1]), db(hf[2] / all[2]), db(all[2] / (2.0 * SR as f64))
            );
        }
    }
}
