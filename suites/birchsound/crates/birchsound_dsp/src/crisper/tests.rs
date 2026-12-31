use super::*;
use crate::grid::{band_at, sample};
use std::f32::consts::PI;

const SR: f32 = 48_000.0;
const LENGTHS: [Length; 3] = [Length::Short, Length::Medium, Length::Long];

fn white(n: usize, seed: u32) -> Vec<f32> {
    let mut s = seed;
    (0..n)
        .map(|_| {
            s ^= s << 13;
            s ^= s >> 17;
            s ^= s << 5;
            s as f32 / u32::MAX as f32 * 2.0 - 1.0
        })
        .collect()
}

fn voice(n: usize, f0: f32) -> Vec<f32> {
    (0..n)
        .map(|i| {
            let t = i as f32 / SR;
            (1..=40).map(|h| (2.0 * PI * f0 * h as f32 * t).sin() / (h as f32).powf(1.7)).sum::<f32>() * 0.1
        })
        .collect()
}

/// Adds a 3 ms burst of noise every quarter of a second, starting at 0.5 s.
fn add_clicks(x: &mut [f32], level: f32) -> Vec<usize> {
    let noise = white(144, 77);
    let at: Vec<usize> = (24_000..x.len() - 6000).step_by(12_000).collect();
    for &a in &at {
        for (i, v) in noise.iter().enumerate() {
            x[a + i] += v * level * (-(i as f32) / 40.0).exp();
        }
    }
    at
}

fn run(x: &[f32], s: &Settings) -> Vec<f32> {
    let mut e = Crisper::new(SR);
    e.reset(s);
    let mut y = x.to_vec();
    for block in y.chunks_mut(173) {
        e.process(block, None, s);
    }
    y.drain(..e.latency(s));
    y
}

/// The largest change anywhere after the first half second, and its average.
fn most_change(x: &[f32], s: &Settings) -> (f32, f32) {
    let mut e = Crisper::new(SR);
    e.reset(s);
    let (mut most, mut sum, mut n) = (0.0f32, 0.0, 0.0);
    for (i, block) in x.to_vec().chunks_mut(64).enumerate() {
        e.process(block, None, s);
        let g = e.take_gains(0);
        if i * 64 > 24_000 {
            most = g.iter().fold(most, |m, v| m.max(v.abs()));
            sum += g.iter().map(|v| v.abs()).sum::<f32>() / BANDS as f32;
            n += 1.0;
        }
    }
    (most, sum / n)
}

fn energy_db(x: &[f32]) -> f32 {
    10.0 * (x.iter().map(|v| v * v).sum::<f32>() + 1e-12).log10()
}

#[test]
fn zero_depth_is_a_pure_delay_in_every_mode() {
    let mut x = white(20_000, 5);
    x.iter_mut().for_each(|v| *v *= 0.2);
    for length in LENGTHS {
        for (linear, low_latency) in [(false, false), (true, false), (false, true)] {
            let s = Settings { depth: 0.0, length, linear, low_latency, ..Default::default() };
            let y = run(&x, &s);
            let worst = y.iter().zip(&x).map(|(a, b)| (a - b).abs()).fold(0.0, f32::max);
            assert!(worst < 1e-5, "{worst}");
            assert_eq!(Crisper::new(SR).latency(&s) == 0, low_latency);
        }
    }
}

#[test]
fn input_plus_delta_is_the_output() {
    let mut x = voice(48_000, 180.0);
    add_clicks(&mut x, 0.5);
    for linear in [false, true] {
        let s = Settings { boost: true, linear, ..Default::default() };
        let (wet, delta) = (run(&x, &s), run(&x, &Settings { delta: true, ..s }));
        let worst = wet.iter().zip(&delta).zip(&x).map(|((w, d), x)| (x + d - w).abs()).fold(0.0, f32::max);
        assert!(worst < 1e-5, "{worst}");
        assert!(delta.iter().any(|v| v.abs() > 0.01));
    }
}

#[test]
fn steady_sounds_are_left_alone() {
    let n = 96_000;
    let mut noise = white(n, 9);
    noise.iter_mut().for_each(|v| *v *= 0.1);
    let vibrato: Vec<f32> = {
        let mut phase = 0.0;
        (0..n)
            .map(|i| {
                phase += 220.0 * (1.0 + 0.03 * (2.0 * PI * 5.5 * i as f32 / SR).sin()) / SR;
                (1..=30).map(|h| (2.0 * PI * phase * h as f32).sin() / h as f32).sum::<f32>() * 0.1
            })
            .collect()
    };
    for length in LENGTHS {
        for (name, x) in [("noise", &noise), ("low voice", &voice(n, 90.0)), ("voice", &voice(n, 220.0)), ("vibrato", &vibrato), ("bass", &voice(n, 41.0))] {
            let s = Settings { length, ..Default::default() };
            let (most, mean) = most_change(x, &s);
            let sharp = most_change(x, &Settings { tuning: Tuning { sensitivity: 8.0, sharpness: 9.0, ..s.tuning }, ..s });
            println!("{length:?} {name}: most {most:.1} dB, mean {mean:.3}; sensitive and sharp: {:.1}, {:.3}", sharp.0, sharp.1);
            assert!(mean < 0.05, "{mean}");
        }
    }
}

#[test]
fn clicks_in_a_voice_are_removed() {
    let clean = voice(96_000, 200.0);
    let mut x = clean.clone();
    let at = add_clicks(&mut x, 0.25);
    for length in LENGTHS {
        for (linear, low_latency) in [(false, false), (true, false), (false, true)] {
            let s = Settings { depth: 8.0, length, linear, low_latency, tuning: Tuning { sensitivity: 7.0, sharpness: 6.0, decay: 2.0, ..Default::default() }, ..Default::default() };
            let (y, c) = (run(&x, &s), run(&clean, &s));
            let (mut before, mut left, mut harm) = (0.0, 0.0, 0.0);
            for &a in &at {
                let r = a..a + 144;
                before += energy_db(&x[r.clone()].iter().zip(&clean[r.clone()]).map(|(a, b)| a - b).collect::<Vec<_>>());
                left += energy_db(&y[r.clone()].iter().zip(&c[r]).map(|(a, b)| a - b).collect::<Vec<_>>());
                let away = a + 2400..a + 9600;
                harm += energy_db(&y[away.clone()].iter().zip(&clean[away]).map(|(a, b)| a - b).collect::<Vec<_>>());
            }
            let k = at.len() as f32;
            println!("{length:?} linear {linear} low {low_latency}: click {:.1} -> {:.1} dB, error away from clicks {:.1} dB", before / k, left / k, harm / k);
            // Long linear filters smear, as the guide says
            if !low_latency && !(linear && length == Length::Long) {
                assert!(left < before - 3.0 * k);
            }
            assert!(harm / k < -30.0);
        }
    }
}

/// A drum-like hit: noise and a tone at 180 Hz that die away.
fn hits(n: usize, level: f32) -> (Vec<f32>, Vec<usize>) {
    let noise = white(n, 3);
    let at: Vec<usize> = (4800..n - 12_000).step_by(14_400).collect();
    let mut x: Vec<f32> = noise.iter().map(|v| v * 0.0003).collect();
    for &a in &at {
        for i in 0..12_000 {
            let t = i as f32 / SR;
            x[a + i] += level * (noise[i] * 0.4 * (-t / 0.03).exp() + 0.6 * (2.0 * PI * 180.0 * t).sin() * (-t / 0.09).exp());
        }
    }
    (x, at)
}

#[test]
fn hits_are_raised_and_their_tails_stay() {
    let (x, at) = hits(96_000, 0.2);
    for length in LENGTHS {
        for low_latency in [false, true] {
            let s = Settings { boost: true, length, low_latency, ..Default::default() };
            let y = run(&x, &s);
            let change = |from: usize, to: usize| at.iter().skip(1).map(|&a| energy_db(&y[a + from..a + to]) - energy_db(&x[a + from..a + to])).sum::<f32>() / (at.len() - 1) as f32;
            println!("{length:?} low {low_latency}: first 5 ms {:+.1} dB, 10-20 ms {:+.1}, 40-60 ms {:+.1}, 150 ms on {:+.1}", change(0, 240), change(480, 960), change(1920, 2880), change(7200, 9600));
            if !low_latency {
                assert!(change(0, 240) > 4.0);
            }
            assert!(change(7200, 9600).abs() < 0.3);
        }
    }
}

#[test]
fn level_makes_no_difference() {
    let (x, _) = hits(72_000, 0.4);
    let quiet: Vec<f32> = x.iter().map(|v| v * 0.1).collect();
    let s = Settings::default();
    let (a, b) = (run(&x, &s), run(&quiet, &s));
    let worst = a.iter().zip(&b).map(|(a, b)| (a * 0.1 - b).abs()).fold(0.0, f32::max);
    assert!(worst < 5e-4, "{worst}");
}

#[test]
fn decay_reaches_into_the_tail() {
    let (x, at) = hits(72_000, 0.2);
    let tail = |decay: f32, decay_tilt: f32| {
        let s = Settings { boost: true, tuning: Tuning { decay, decay_tilt, ..Default::default() }, ..Default::default() };
        let y = run(&x, &s);
        energy_db(&y[at[1] + 2400..at[1] + 4800]) - energy_db(&x[at[1] + 2400..at[1] + 4800])
    };
    let t = [tail(0.0, 0.0), tail(4.0, 0.0), tail(6.0, 0.0), tail(8.0, 0.0)];
    println!("boost 50-100 ms after the hit: {t:.1?}; lows longer {:.1}, highs longer {:.1}", tail(6.0, -10.0), tail(6.0, 10.0));
    assert!(t[0] < 0.2 && t[3] > 3.0 && t[3] > t[2]);
    assert!(tail(6.0, -10.0) > tail(6.0, 10.0) + 1.0);
}

#[test]
fn notes_can_be_ignored_while_hits_still_count() {
    // Notes that take 15 ms to start, and clicks
    let n = 96_000;
    let note: Vec<f32> = (0..n)
        .map(|i| {
            let k = i % 24_000;
            let t = k as f32 / SR;
            let env = (t / 0.015).min(1.0) * (-t / 0.15).exp();
            [523.0, 1046.0, 1569.0, 2092.0, 2615.0, 3138.0].iter().enumerate().map(|(h, f)| (2.0 * PI * f * t).sin() / (h + 1) as f32).sum::<f32>() * 0.15 * env + 0.0005 * ((i * 7919 % 1000) as f32 / 500.0 - 1.0)
        })
        .collect();
    let mut clicks = vec![0.0; n];
    add_clicks(&mut clicks, 0.25);
    for length in LENGTHS {
        let sum = |x: &[f32], ignore_notes| most_change(x, &Settings { length, tuning: Tuning { sensitivity: 6.0, ignore_notes, ..Default::default() }, ..Default::default() }).1;
        let (a, b, c, d) = (sum(&note, 0.0), sum(&note, 1.0), sum(&clicks, 0.0), sum(&clicks, 1.0));
        println!("{length:?}: notes {a:.3} -> {b:.3}, clicks {c:.3} -> {d:.3}");
        // The long window sees the start of a note too late to spare much of it
        let most = if length == Length::Long { 0.85 } else { 0.75 };
        assert!(b < most * a && d > 0.8 * c);
    }
}

#[test]
fn a_flipped_node_works_the_other_way() {
    let (x, at) = hits(48_000, 0.2);
    let mut nodes = [Node::default(); NODES];
    nodes[2] = Node { on: true, freq: 8000.0, q: 1.0, flip: true, ..Default::default() };
    let s = Settings { boost: true, nodes, ..Default::default() };
    let mut e = Crisper::new(SR);
    e.reset(&s);
    let mut y = x[..at[1] + 600].to_vec();
    e.process(&mut y[..at[1] - 600], None, &s);
    e.take_gains(0);
    e.process(&mut y[at[1] - 600..], None, &s);
    let g = e.take_gains(0);
    println!("at 300 Hz {:+.1} dB, at 8 kHz {:+.1} dB", sample(&g, band_at(300.0)), sample(&g, band_at(8000.0)));
    assert!(sample(&g, band_at(300.0)) > 3.0 && sample(&g, band_at(8000.0)) < -3.0);
}

#[test]
fn split_channels_are_independent_and_linked_ones_move_together() {
    let (hit, _) = hits(48_000, 0.3);
    let noise = white(48_000, 21);
    for (link, mid_side) in [(0.0, false), (1.0, false), (0.0, true)] {
        let s = Settings { link, mid_side, ..Default::default() };
        let mut e = Crisper::new(SR);
        let (mut l, mut r) = (hit.clone(), noise.iter().map(|v| v * 0.05).collect::<Vec<_>>());
        if mid_side {
            r = hit.clone();
        }
        let mut most = [0.0f32; 2];
        for (i, (a, b)) in l.chunks_mut(64).zip(r.chunks_mut(64)).enumerate() {
            e.process(a, Some(b), &s);
            // The noise starting is an onset, too
            if i * 64 < 14_400 {
                e.take_gains(0);
                e.take_gains(1);
                continue;
            }
            for (c, m) in most.iter_mut().enumerate() {
                *m = e.take_gains(c).iter().fold(*m, |m, v| m.max(v.abs()));
            }
        }
        println!("link {link} m/s {mid_side}: {most:.1?}");
        assert!(most[0] > 6.0);
        if link == 1.0 {
            assert_eq!(most[0], most[1]);
        } else {
            assert!(most[1] < 0.5 * most[0]);
        }
    }
}

#[test]
fn clip_safe_holds_boosted_hits() {
    let (x, _) = hits(48_000, 1.2);
    let s = Settings { boost: true, depth: 8.0, clip_safe: true, ..Default::default() };
    let most = |s: &Settings| run(&x, s).iter().fold(0.0f32, |m, v| m.max(v.abs()));
    println!("peak {:.2} without, {:.2} with", most(&Settings { clip_safe: false, ..s }), most(&s));
    assert!(most(&s) <= crate::clip::CEILING + 1e-6);
}

#[test]
fn settings_can_change_while_running() {
    let (x, _) = hits(96_000, 0.3);
    let mut e = Crisper::new(SR);
    let mut nodes = [Node::default(); NODES];
    nodes[1] = Node { on: true, freq: 300.0, depth: -8.0, ..Default::default() };
    for (i, block) in x.chunks(501).enumerate() {
        let s = Settings {
            boost: i % 7 > 3,
            length: LENGTHS[i / 5 % 3],
            quality: [Quality::Normal, Quality::High, Quality::Ultra][i / 3 % 3],
            linear: i / 11 % 2 == 1,
            low_latency: i / 17 % 2 == 1,
            mid_side: i % 5 == 0,
            link: (i % 3) as f32 / 2.0,
            auto_gain: i % 2 == 0,
            listen: (i % 13 == 0).then_some(1),
            clip_safe: i % 4 == 0,
            nodes,
            ..Default::default()
        };
        let (mut l, mut r) = (block.to_vec(), block.to_vec());
        e.process(&mut l, Some(&mut r), &s);
        assert!(l.iter().chain(&r).all(|v| v.is_finite() && v.abs() < 8.0));
    }
}

#[test]
#[ignore = "measures CPU; run alone with --release --nocapture"]
fn cpu() {
    for sr in [48_000.0, 96_000.0, 192_000.0] {
        let (x, _) = hits((sr * 4.0) as usize, 0.3);
        for (length, quality, linear) in [
            (Length::Short, Quality::Normal, false),
            (Length::Medium, Quality::Normal, false),
            (Length::Long, Quality::Normal, false),
            (Length::Medium, Quality::High, false),
            (Length::Medium, Quality::Ultra, false),
            (Length::Medium, Quality::Normal, true),
            (Length::Short, Quality::Ultra, false),
        ] {
            let mut s = Settings { length, quality, linear, link: 0.5, clip_safe: true, auto_gain: true, ..Default::default() };
            s.tuning.decay = 8.0;
            let mut e = Crisper::new(sr);
            let (mut l, mut r) = (x.clone(), x.clone());
            let t = std::time::Instant::now();
            for (a, b) in l.chunks_mut(256).zip(r.chunks_mut(256)) {
                e.process(a, Some(b), &s);
            }
            println!("{sr} {length:?} {quality:?} linear {linear}: {:.1} % of one core", t.elapsed().as_secs_f32() / 4.0 * 100.0);
        }
    }
}
