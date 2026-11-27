//! The built-in impulse responses, synthesized: decaying noise split into four bands, each
//! with its own decay time, plus early reflections, and special shapes (springs, plates,
//! gates, reverses, metal resonances, grain clouds).
//!
//! [`shape`] applies the Decay, Size and Gated controls to any response, built in or loaded.

use super::util::{Rng, Svf};
use std::f32::consts::TAU;

pub const CATEGORIES: [&str; 6] = ["Hall", "Epic", "Special", "Mechanical", "Room", "Non-Linear"];

#[derive(Clone, Copy, PartialEq)]
enum Extra {
    None,
    Spring(f32),
    Metal(f32),
    Gate,
    Reverse,
    Plateau,
    Slap,
    Shimmer,
    Grains,
    Under,
    Echoes,
}

struct Spec {
    cat: usize,
    name: &'static str,
    /// Decay (RT60, seconds) in four bands: low, low-mid, high-mid, high.
    rt: [f32; 4],
    len: f32,
    predelay_ms: f32,
    /// Build-up time (ms) of the dense tail.
    build_ms: f32,
    early: usize,
    early_ms: f32,
    extra: Extra,
}

#[allow(clippy::too_many_arguments)]
const fn s(cat: usize, name: &'static str, rt: [f32; 4], len: f32, predelay_ms: f32, build_ms: f32, early: usize, early_ms: f32, extra: Extra) -> Spec {
    Spec { cat, name, rt, len, predelay_ms, build_ms, early, early_ms, extra }
}

const SPECS: &[Spec] = &[
    s(0, "Small Hall", [1.6, 1.4, 1.1, 0.7], 2.2, 8.0, 25.0, 8, 30.0, Extra::None),
    s(0, "Concert Hall", [2.6, 2.3, 1.8, 1.1], 3.5, 18.0, 45.0, 12, 60.0, Extra::None),
    s(0, "Large Hall", [3.6, 3.2, 2.5, 1.5], 4.8, 25.0, 60.0, 14, 80.0, Extra::None),
    s(0, "Bright Hall", [2.2, 2.2, 2.0, 1.7], 3.2, 15.0, 40.0, 10, 55.0, Extra::None),
    s(0, "Dark Hall", [3.0, 2.4, 1.3, 0.5], 4.0, 20.0, 50.0, 10, 60.0, Extra::None),
    s(0, "Vocal Hall", [2.0, 2.0, 1.6, 1.0], 2.8, 35.0, 35.0, 8, 45.0, Extra::None),
    s(1, "Cathedral", [6.5, 5.8, 4.2, 2.4], 8.0, 40.0, 90.0, 16, 140.0, Extra::None),
    s(1, "Canyon", [5.0, 4.5, 3.0, 1.6], 7.0, 60.0, 120.0, 0, 0.0, Extra::Echoes),
    s(1, "Infinite Space", [9.0, 8.5, 7.5, 5.5], 10.0, 30.0, 300.0, 0, 0.0, Extra::None),
    s(1, "Arena", [4.2, 3.8, 2.8, 1.6], 5.5, 50.0, 80.0, 14, 120.0, Extra::None),
    s(1, "Cave", [4.5, 3.2, 1.8, 0.8], 6.0, 20.0, 40.0, 20, 90.0, Extra::None),
    s(1, "Glacier", [5.5, 5.5, 5.2, 4.5], 7.5, 25.0, 150.0, 6, 70.0, Extra::Shimmer),
    s(2, "Reverse Swell", [2.0, 2.0, 1.8, 1.4], 2.5, 0.0, 0.0, 0, 0.0, Extra::Reverse),
    s(2, "Shimmer Haze", [4.0, 4.0, 3.6, 3.0], 6.0, 20.0, 200.0, 0, 0.0, Extra::Shimmer),
    s(2, "Metal Tunnel", [2.5, 2.3, 2.0, 1.4], 3.5, 10.0, 20.0, 6, 40.0, Extra::Metal(0.0071)),
    s(2, "Grain Cloud", [3.0, 3.0, 2.6, 2.0], 4.0, 0.0, 0.0, 0, 0.0, Extra::Grains),
    s(2, "Underwater", [3.0, 2.0, 0.6, 0.2], 4.0, 15.0, 80.0, 0, 0.0, Extra::Under),
    s(2, "Swarm", [2.5, 2.5, 2.2, 1.8], 3.5, 10.0, 60.0, 0, 0.0, Extra::Grains),
    s(3, "Plate Bright", [2.0, 2.2, 2.2, 1.9], 3.0, 0.0, 3.0, 0, 0.0, Extra::None),
    s(3, "Plate Dark", [2.4, 2.2, 1.5, 0.8], 3.2, 0.0, 3.0, 0, 0.0, Extra::None),
    s(3, "Spring Short", [1.4, 1.4, 1.2, 0.8], 2.0, 0.0, 2.0, 0, 0.0, Extra::Spring(0.031)),
    s(3, "Spring Long", [2.6, 2.6, 2.2, 1.4], 3.5, 0.0, 2.0, 0, 0.0, Extra::Spring(0.043)),
    s(3, "Tin Can", [0.6, 0.6, 0.5, 0.4], 1.0, 0.0, 1.0, 0, 0.0, Extra::Metal(0.0023)),
    s(3, "Pipe", [1.5, 1.4, 1.1, 0.7], 2.0, 3.0, 5.0, 0, 0.0, Extra::Metal(0.0048)),
    s(3, "Steel Sheet", [3.0, 3.0, 2.8, 2.2], 4.0, 0.0, 4.0, 0, 0.0, Extra::Metal(0.0013)),
    s(4, "Booth", [0.25, 0.22, 0.18, 0.12], 0.5, 1.0, 3.0, 6, 6.0, Extra::None),
    s(4, "Small Room", [0.5, 0.45, 0.38, 0.25], 0.8, 2.0, 6.0, 8, 12.0, Extra::None),
    s(4, "Studio Room", [0.7, 0.6, 0.5, 0.35], 1.1, 3.0, 8.0, 10, 18.0, Extra::None),
    s(4, "Wood Room", [0.9, 0.8, 0.55, 0.3], 1.3, 3.0, 10.0, 10, 20.0, Extra::None),
    s(4, "Tile Bathroom", [1.2, 1.2, 1.3, 1.1], 1.8, 1.0, 5.0, 12, 10.0, Extra::None),
    s(4, "Living Room", [0.6, 0.5, 0.35, 0.2], 1.0, 2.0, 8.0, 8, 15.0, Extra::None),
    s(4, "Drum Room", [1.0, 0.9, 0.7, 0.45], 1.5, 4.0, 10.0, 12, 25.0, Extra::None),
    s(5, "Gated 200", [3.0, 3.0, 2.5, 2.0], 0.2, 0.0, 2.0, 0, 0.0, Extra::Gate),
    s(5, "Gated 400", [3.0, 3.0, 2.5, 2.0], 0.4, 0.0, 2.0, 0, 0.0, Extra::Gate),
    s(5, "Reverse 300", [2.0, 2.0, 2.0, 1.6], 0.3, 0.0, 0.0, 0, 0.0, Extra::Reverse),
    s(5, "Reverse 600", [2.0, 2.0, 2.0, 1.6], 0.6, 0.0, 0.0, 0, 0.0, Extra::Reverse),
    s(5, "Plateau", [4.0, 4.0, 3.5, 3.0], 1.2, 0.0, 5.0, 0, 0.0, Extra::Plateau),
    s(5, "Slapback Burst", [0.8, 0.8, 0.6, 0.4], 0.8, 0.0, 2.0, 0, 0.0, Extra::Slap),
];

/// (category index, name) of every built-in response.
pub fn list() -> impl Iterator<Item = (usize, &'static str)> {
    SPECS.iter().map(|s| (s.cat, s.name))
}

/// Generates a built-in response (stereo), or None for an unknown name.
pub fn generate(name: &str, sr: f32) -> Option<[Vec<f32>; 2]> {
    let spec = SPECS.iter().find(|s| s.name == name)?;
    let n = ((spec.len * sr) as usize).max(16);
    let mut out = [vec![0.0f32; n], vec![0.0f32; n]];
    let pre = (spec.predelay_ms * 0.001 * sr) as usize;
    for (ch, o) in out.iter_mut().enumerate() {
        let mut rng = Rng::new(0xd1ce_0000 ^ super::compile::hash_str(name) as u32 ^ ((ch as u32 + 1) * 0x2545_f491));
        let mut split = [Svf::new(250.0, 0.6, sr), Svf::new(1200.0, 0.6, sr), Svf::new(5000.0, 0.6, sr)];
        let decay: [f32; 4] = std::array::from_fn(|b| (-6.9 / (spec.rt[b].max(0.02) * sr)).exp());
        let mut env = [1.0f32; 4];
        let build = (spec.build_ms * 0.001 * sr).max(1.0);
        for i in pre..n {
            let w = rng.bipolar();
            // Four bands of the noise, each fading at its own rate
            let a = split[0].process(w);
            let low = a.lp;
            let rest = a.hp + a.bp;
            let b = split[1].process(rest);
            let lowmid = b.lp + b.bp * 0.5;
            let c = split[2].process(b.hp + b.bp * 0.5);
            let (highmid, high) = (c.lp + c.bp, c.hp);
            let mut v = 0.0;
            for (k, x) in [low, lowmid, highmid, high].into_iter().enumerate() {
                v += x * env[k];
                env[k] *= decay[k];
            }
            let t = (i - pre) as f32;
            let onset = (t / build).min(1.0);
            o[i] = v * onset * onset;
        }
        // Early reflections
        for k in 0..spec.early {
            let at = pre + ((k as f32 + rng.unit()) / spec.early as f32 * spec.early_ms * 0.001 * sr) as usize;
            if at < n {
                o[at] += rng.bipolar().signum() * (0.9 - 0.6 * k as f32 / spec.early as f32) * 0.6;
            }
        }
        apply_extra(spec, o, sr, &mut rng, ch);
    }
    normalize(&mut out);
    Some(out)
}

fn apply_extra(spec: &Spec, o: &mut [f32], sr: f32, rng: &mut Rng, ch: usize) {
    let n = o.len();
    match spec.extra {
        Extra::None => {}
        Extra::Spring(period) => {
            // Dispersive chirps repeating every round trip of the spring
            let p = (period * sr) as usize;
            let chirp_len = (0.025 * sr) as usize;
            let decay = (-6.9 / (spec.rt[1] * sr)).exp();
            let mut start = 0;
            let mut amp = 0.8;
            while start < n {
                let mut ph = 0.0f32;
                for j in 0..chirp_len.min(n - start) {
                    let f = 4000.0 * (1.0 - j as f32 / chirp_len as f32).powi(2) + 150.0;
                    ph += f / sr;
                    let w = (1.0 - j as f32 / chirp_len as f32).powi(2);
                    o[start + j] += (TAU * ph).sin() * w * amp * 0.5;
                }
                start += p + (rng.unit() * 0.002 * sr) as usize;
                amp *= decay.powi(p as i32);
            }
        }
        Extra::Metal(delay) => {
            // A resonant comb colors the tail
            let d = ((delay * if ch == 0 { 1.0 } else { 1.07 }) * sr).max(2.0) as usize;
            for i in d..n {
                o[i] += 0.82 * o[i - d];
            }
        }
        Extra::Gate => {
            let fade = (0.005 * sr) as usize;
            let level = o.iter().take((0.03 * sr) as usize).fold(0.0f32, |m, v| m.max(v.abs())).max(1e-6);
            // Flat until the end, then cut
            let mut rng2 = *rng;
            for (i, v) in o.iter_mut().enumerate() {
                let w = rng2.bipolar() * level * 0.6;
                *v = 0.5 * *v + w;
                if i + fade > n {
                    *v *= (n - i) as f32 / fade as f32;
                }
            }
        }
        Extra::Reverse => {
            o.reverse();
            let fade = (0.004 * sr) as usize;
            for i in 0..fade.min(n) {
                o[n - 1 - i] *= i as f32 / fade as f32;
            }
        }
        Extra::Plateau => {
            let hold = (0.7 * n as f32) as usize;
            let level = o.iter().take((0.02 * sr) as usize).fold(0.0f32, |m, v| m.max(v.abs())).max(1e-6);
            for (i, v) in o.iter_mut().enumerate() {
                let env = if i < hold { 1.0 } else { 1.0 - (i - hold) as f32 / (n - hold) as f32 };
                *v = rng.bipolar() * level * 0.5 * env;
            }
        }
        Extra::Slap => {
            o.iter_mut().for_each(|v| *v *= 0.3);
            for (k, ms) in [70.0, 140.0, 215.0, 290.0].iter().enumerate() {
                let at = (ms * 0.001 * sr) as usize + ch * 37;
                if at < n {
                    o[at] += 0.9 * 0.6f32.powi(k as i32);
                }
            }
        }
        Extra::Shimmer => {
            // Octave-related partials rising out of the tail
            let decay = (-6.9 / (spec.rt[2] * 1.3 * sr)).exp();
            let mut amp = 0.0f32;
            let freqs = [523.25, 1046.5, 1568.0, 2093.0];
            for (i, v) in o.iter_mut().enumerate() {
                let t = i as f32 / sr;
                amp = if t < 0.5 { amp + 1.0 / (0.5 * sr) } else { amp * decay };
                let mut s = 0.0;
                for (k, f) in freqs.iter().enumerate() {
                    s += (TAU * f * t * (1.0 + 0.002 * ch as f32) + k as f32).sin() * (0.06 / (k + 1) as f32);
                }
                *v += s * amp * (1.0 + 0.3 * rng.bipolar());
            }
        }
        Extra::Grains => {
            let level = 0.5;
            let count = (spec.len * 60.0) as usize;
            for _ in 0..count {
                let at = (rng.unit().powf(1.6) * n as f32) as usize;
                let len = ((0.01 + 0.04 * rng.unit()) * sr) as usize;
                let f = 300.0 + 3000.0 * rng.unit();
                let amp = level * (1.0 - at as f32 / n as f32);
                for j in 0..len.min(n.saturating_sub(at)) {
                    let w = (std::f32::consts::PI * j as f32 / len as f32).sin();
                    o[at + j] += (TAU * f * j as f32 / sr).sin() * w * amp * 0.3;
                }
            }
        }
        Extra::Under => {
            let mut f = Svf::new(400.0, 1.5, sr);
            for (i, v) in o.iter_mut().enumerate() {
                let t = i as f32 / sr;
                f.set(300.0 + 200.0 * (TAU * 0.7 * t).sin(), 2.0, sr);
                *v = f.lowpass(*v) * 1.8;
            }
        }
        Extra::Echoes => {
            let copy = o.to_vec();
            for (k, ms) in [180.0, 410.0, 690.0, 1050.0].iter().enumerate() {
                let d = (ms * 0.001 * sr) as usize + ch * 113;
                let g = 0.7 * 0.6f32.powi(k as i32);
                for i in d..n {
                    o[i] += copy[i - d] * g;
                }
            }
        }
    }
}

/// Scales a stereo response to a standard energy, so responses sound about equally loud.
pub fn normalize(ir: &mut [Vec<f32>; 2]) {
    let e: f32 = ir.iter().flat_map(|c| c.iter()).map(|v| v * v).sum::<f32>() / 2.0;
    if e > 1e-12 {
        let g = (0.3 / e).sqrt();
        for v in ir.iter_mut().flat_map(|c| c.iter_mut()) {
            *v *= g;
        }
    }
}

/// Applies Size (resampling, 0.5..2), Decay (0.05..1 of the length) and Gated, then
/// normalizes and trims to `max_len`.
pub fn shape(ir: &[Vec<f32>; 2], decay: f32, size: f32, gated: bool, sr: f32, max_len: usize) -> [Vec<f32>; 2] {
    let size = size.clamp(0.25, 4.0);
    let src_len = ir[0].len().min(ir[1].len());
    let mut out: [Vec<f32>; 2] = std::array::from_fn(|c| {
        let n = ((src_len as f32 * size) as usize).clamp(1, max_len);
        (0..n)
            .map(|i| {
                let p = i as f32 / size;
                let k = p as usize;
                let f = p - k as f32;
                let a = ir[c].get(k).copied().unwrap_or(0.0);
                let b = ir[c].get(k + 1).copied().unwrap_or(0.0);
                a + (b - a) * f
            })
            .collect()
    });
    let decay = decay.clamp(0.02, 1.0);
    if decay < 0.999 || gated {
        let len = out[0].len();
        let new_len = ((len as f32 * decay) as usize).max(16).min(len);
        let fade = ((0.005 * sr) as usize).max(1).min(new_len);
        for o in &mut out {
            if gated {
                // Plays as recorded, then stops
                for i in new_len - fade..new_len {
                    o[i] *= (new_len - i) as f32 / fade as f32;
                }
            } else {
                // A faster fade, reaching -60 dB by the new length
                let k = 6.9 * (1.0 / new_len as f32 - 1.0 / len as f32);
                for (i, v) in o.iter_mut().enumerate().take(new_len) {
                    *v *= (-k * i as f32).exp();
                }
                for i in new_len - fade..new_len {
                    o[i] *= (new_len - i) as f32 / fade as f32;
                }
            }
            o.truncate(new_len);
        }
    }
    normalize(&mut out);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_response_generates() {
        let sr = 22050.0;
        for (_, name) in list() {
            let ir = generate(name, sr).unwrap_or_else(|| panic!("{name}"));
            assert!(ir[0].iter().chain(&ir[1]).all(|v| v.is_finite()), "{name}");
            let e: f32 = ir[0].iter().map(|v| v * v).sum();
            assert!(e > 0.05, "{name}: {e}");
        }
    }

    #[test]
    fn decay_shortens_and_size_stretches() {
        let sr = 22050.0;
        let ir = generate("Concert Hall", sr).unwrap();
        let short = shape(&ir, 0.25, 1.0, false, sr, usize::MAX);
        assert!(short[0].len() < ir[0].len() / 3);
        let big = shape(&ir, 1.0, 1.5, false, sr, usize::MAX);
        assert!(big[0].len() > ir[0].len() * 14 / 10);
    }
}
