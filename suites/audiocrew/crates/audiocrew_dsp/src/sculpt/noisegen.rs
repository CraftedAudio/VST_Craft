//! The built-in noises, generated rather than recorded: colored noises, organic textures,
//! analogue artifacts, cymbal and percussion beds. Each is a seamless stereo loop.

use super::util::{Rng, Svf};
use std::f32::consts::TAU;

pub const CATEGORIES: [&str; 5] = ["Noise", "Organic", "Analogue", "Cymbal", "Percussion"];

/// (category index, name)
pub const NOISES: &[(usize, &str)] = &[
    (0, "White"),
    (0, "Pink"),
    (0, "Brown"),
    (0, "Blue"),
    (0, "Violet"),
    (0, "Grey"),
    (0, "Velvet"),
    (0, "Dust"),
    (1, "Rain"),
    (1, "Wind"),
    (1, "Ocean"),
    (1, "Stream"),
    (1, "Fire"),
    (1, "Rustle"),
    (1, "Breath"),
    (1, "Steam"),
    (2, "Tape Hiss"),
    (2, "Cassette"),
    (2, "Vinyl Crackle"),
    (2, "Vinyl Dust"),
    (2, "Hum 50 Hz"),
    (2, "Hum 60 Hz"),
    (2, "Radio Static"),
    (2, "Tube Hiss"),
    (2, "Ground Buzz"),
    (3, "Ride Wash"),
    (3, "Crash Wash"),
    (3, "Hat Sizzle"),
    (3, "Shaker Bed"),
    (4, "Snare Body"),
    (4, "Tom Body"),
    (4, "Clap Bed"),
    (4, "Brush Swirl"),
    (4, "Tambourine"),
];

const SECONDS: f32 = 6.0;
const FADE_S: f32 = 0.3;

/// Pink noise (Paul Kellet's refined filter).
#[derive(Default, Clone, Copy)]
struct Pink([f32; 7]);

impl Pink {
    fn next(&mut self, w: f32) -> f32 {
        let b = &mut self.0;
        b[0] = 0.99886 * b[0] + w * 0.0555179;
        b[1] = 0.99332 * b[1] + w * 0.0750759;
        b[2] = 0.96900 * b[2] + w * 0.153852;
        b[3] = 0.86650 * b[3] + w * 0.3104856;
        b[4] = 0.55000 * b[4] + w * 0.5329522;
        b[5] = -0.7616 * b[5] - w * 0.016898;
        let out = b[0] + b[1] + b[2] + b[3] + b[4] + b[5] + b[6] + w * 0.5362;
        b[6] = w * 0.115926;
        out * 0.11
    }
}

/// Per-channel generator state.
struct Gen {
    rng: Rng,
    pink: Pink,
    brown: f32,
    prev: f32,
    f: [Svf; 6],
    env: f32,
    phase: [f32; 8],
    slow: f32,
    target: f32,
}

impl Gen {
    fn new(seed: u32) -> Self {
        Self { rng: Rng::new(seed), pink: Pink::default(), brown: 0.0, prev: 0.0, f: [Svf::default(); 6], env: 0.0, phase: [0.0; 8], slow: 0.0, target: 0.0 }
    }

    fn white(&mut self) -> f32 {
        self.rng.bipolar()
    }

    fn pink(&mut self) -> f32 {
        let w = self.white();
        self.pink.next(w)
    }

    fn brown(&mut self) -> f32 {
        let w = self.white();
        self.brown = (self.brown + 0.02 * w) * 0.998;
        self.brown * 3.0
    }

    /// A slowly wandering value in -1..1 (new target about `rate` times a second).
    fn wander(&mut self, rate: f32, sr: f32) -> f32 {
        if self.rng.unit() < rate / sr {
            self.target = self.rng.bipolar();
        }
        self.slow += (self.target - self.slow) * (rate * 2.0 / sr).min(1.0);
        self.slow
    }

    /// Sparse random clicks with a short decay.
    fn clicks(&mut self, per_second: f32, decay_s: f32, sr: f32) -> f32 {
        if self.rng.unit() < per_second / sr {
            self.env = self.rng.bipolar().signum() * (0.3 + 0.7 * self.rng.unit());
        }
        let v = self.env;
        self.env *= (-1.0 / (decay_s * sr)).exp();
        v * self.white().abs().sqrt()
    }

    /// Inharmonic square partials (a metal plate).
    fn metal(&mut self, freqs: &[f32], sr: f32) -> f32 {
        let mut s = 0.0;
        for (k, &f) in freqs.iter().enumerate().take(8) {
            self.phase[k] = (self.phase[k] + f / sr).fract();
            s += if self.phase[k] < 0.5 { 1.0 } else { -1.0 };
        }
        s / freqs.len() as f32
    }
}

fn bp(f: &mut Svf, x: f32, hz: f32, q: f32, sr: f32) -> f32 {
    f.set(hz, q, sr);
    f.process(x).bp
}

fn sample(name: &str, g: &mut Gen, t: f32, ch: usize, sr: f32) -> Option<f32> {
    let side = if ch == 0 { 1.0 } else { -1.0 };
    Some(match name {
        "White" => g.white() * 0.5,
        "Pink" => g.pink() * 1.2,
        "Brown" => g.brown(),
        "Blue" => {
            let w = g.pink();
            let v = w - g.prev;
            g.prev = w;
            v * 2.5
        }
        "Violet" => {
            let w = g.white();
            let v = w - g.prev;
            g.prev = w;
            v * 0.3
        }
        "Grey" => {
            let p = g.pink();
            let b = g.brown();
            let w = g.white();
            let hi = w - g.prev;
            g.prev = w;
            0.7 * p + 0.35 * b + 0.2 * hi
        }
        "Velvet" => {
            if g.rng.unit() < 2200.0 / sr {
                g.rng.bipolar().signum() * 0.8
            } else {
                0.0
            }
        }
        "Dust" => g.clicks(40.0, 0.0006, sr),
        "Rain" => {
            let drops = g.clicks(500.0, 0.0015, sr);
            let hz = 2500.0 + 3000.0 * (0.5 + 0.5 * g.wander(30.0, sr));
            let d = bp(&mut g.f[0], drops, hz, 3.0, sr) * 2.0;
            let bed = g.pink();
            g.f[1].set(700.0, 0.7, sr);
            d + 0.25 * g.f[1].process(bed).lp
        }
        "Wind" => {
            let n = g.pink();
            let w = g.wander(0.4, sr);
            let hz = 400.0 * 2f32.powf(1.8 * w + 0.6 * side * 0.2);
            let gust = 0.55 + 0.45 * w;
            bp(&mut g.f[0], n, hz, 1.6, sr) * 2.2 * gust
        }
        "Ocean" => {
            let n = g.pink();
            let period = 7.0 + side * 0.7;
            let swell = 0.5 - 0.5 * (TAU * t / period).cos();
            let swell = swell * swell;
            g.f[0].set(300.0 + 2500.0 * swell, 0.7, sr);
            g.f[0].process(n).lp * (0.25 + 0.9 * swell) * 1.6
        }
        "Stream" => {
            let n = g.white();
            let mut s = 0.0;
            for k in 0..3 {
                let hz = 800.0 * (k + 1) as f32 * (1.0 + 0.35 * g.rng.bipolar());
                s += bp(&mut g.f[k], n, hz, 8.0, sr);
            }
            s * 0.9
        }
        "Fire" => {
            let rumble = g.brown() * 0.5;
            let crackle = g.clicks(14.0, 0.002, sr) * 1.2;
            g.f[0].set(3000.0, 0.7, sr);
            let w = g.white();
            let hiss = g.f[0].highpass(w) * 0.05;
            rumble + crackle + hiss
        }
        "Rustle" => {
            let w = g.white();
            let amp = (0.5 + 0.5 * g.wander(6.0, sr)).powi(3);
            g.f[0].set(3500.0, 0.6, sr);
            g.f[0].process(w).hp * amp * 1.4
        }
        "Breath" => {
            let n = g.pink();
            let breath = (0.5 - 0.5 * (TAU * t / 3.0).cos()).powf(1.5);
            bp(&mut g.f[0], n, 1400.0, 0.8, sr) * breath * 2.4
        }
        "Steam" => {
            let w = g.white();
            g.f[0].set(5000.0, 0.6, sr);
            g.f[0].process(w).hp * (0.8 + 0.2 * g.wander(15.0, sr)) * 0.6
        }
        "Tape Hiss" => {
            let w = g.white();
            g.f[0].set(2500.0, 0.6, sr);
            let o = g.f[0].process(w);
            (0.3 * o.lp + o.hp) * 0.35
        }
        "Cassette" => {
            let w = g.white();
            g.f[0].set(9000.0, 0.6, sr);
            let hum = (TAU * 60.0 * t).sin() * 0.01;
            g.f[0].process(w).lp * 0.4 * (1.0 + 0.1 * (TAU * 0.8 * t).sin()) + hum
        }
        "Vinyl Crackle" => {
            let c = g.clicks(30.0, 0.0008, sr) * 0.9;
            let surface = g.pink();
            g.f[0].set(800.0, 0.5, sr);
            let s = g.f[0].process(surface).bp * 0.15;
            c + s
        }
        "Vinyl Dust" => {
            let c = g.clicks(6.0, 0.0012, sr) * 0.5;
            let surface = g.pink();
            g.f[0].set(1500.0, 0.5, sr);
            c + g.f[0].process(surface).bp * 0.12
        }
        "Hum 50 Hz" | "Hum 60 Hz" => {
            let f0 = if name == "Hum 50 Hz" { 50.0 } else { 60.0 };
            let mut s = 0.0;
            for (k, a) in [1.0, 0.5, 0.35, 0.2, 0.1, 0.06].iter().enumerate() {
                s += a * (TAU * f0 * (k + 1) as f32 * t + k as f32).sin();
            }
            s * 0.25 + g.white() * 0.002
        }
        "Radio Static" => {
            let w = g.white();
            let flutter = (0.5 + 0.5 * g.wander(40.0, sr)).powi(2);
            let band = bp(&mut g.f[0], w, 1200.0, 0.5, sr);
            let whistle = (TAU * (1800.0 + 600.0 * (TAU * 0.13 * t).sin()) * t).sin() * 0.04;
            band * flutter * 1.6 + whistle
        }
        "Tube Hiss" => {
            let p = g.pink();
            g.f[0].set(7000.0, 0.6, sr);
            g.f[0].process(p).lp * 0.8
        }
        "Ground Buzz" => {
            let s = (TAU * 60.0 * t).sin();
            (s * 6.0).clamp(-1.0, 1.0) * 0.12 + g.white() * 0.004
        }
        "Ride Wash" | "Crash Wash" | "Hat Sizzle" => {
            let base = [205.3, 304.4, 369.6, 522.7, 540.0, 800.0];
            let scale = match name {
                "Ride Wash" => 1.0,
                "Crash Wash" => 1.37,
                _ => 2.1,
            } * if ch == 0 { 1.0 } else { 1.013 };
            let freqs: [f32; 6] = std::array::from_fn(|k| base[k] * scale);
            let m = g.metal(&freqs, sr);
            let noise = g.white() * if name == "Crash Wash" { 0.5 } else { 0.15 };
            let hp = if name == "Hat Sizzle" { 8000.0 } else { 5000.0 };
            g.f[0].set(hp, 0.7, sr);
            let body = bp(&mut g.f[1], m + noise, 9000.0, 0.7, sr);
            (g.f[0].process(m + noise).hp * 0.4 + body * 0.6) * (0.85 + 0.15 * g.wander(3.0, sr))
        }
        "Shaker Bed" => {
            let w = g.white();
            g.f[0].set(4500.0, 0.7, sr);
            let pulse = 0.55 + 0.45 * (TAU * 8.0 * t).sin().abs();
            g.f[0].process(w).hp * pulse * 0.6
        }
        "Snare Body" => {
            let w = g.white();
            let wires = bp(&mut g.f[0], w, 3500.0, 0.6, sr);
            let shell = bp(&mut g.f[1], w, 220.0, 6.0, sr);
            wires * 0.6 + shell * 1.5
        }
        "Tom Body" => {
            let w = g.white();
            bp(&mut g.f[0], w, 110.0 + 4.0 * side, 10.0, sr) * 4.0 + bp(&mut g.f[1], w, 900.0, 1.0, sr) * 0.15
        }
        "Clap Bed" => {
            let w = g.white();
            let flutter = 0.4 + 0.6 * (TAU * 30.0 * t).sin().abs();
            bp(&mut g.f[0], w, 1200.0, 1.2, sr) * flutter * 1.8
        }
        "Brush Swirl" => {
            let p = g.pink();
            let sweep = 0.5 + 0.5 * (TAU * t / 1.5 + side).sin();
            g.f[0].set(1500.0 + 4000.0 * sweep, 0.6, sr);
            g.f[0].process(p).hp * (0.3 + 0.7 * sweep) * 1.5
        }
        "Tambourine" => {
            let freqs = [5120.0, 6230.0, 7340.0, 8810.0, 9620.0];
            let m = g.metal(&freqs, sr);
            let shimmer = 0.5 + 0.5 * (TAU * 12.0 * t).sin().abs();
            g.f[0].set(5000.0, 0.7, sr);
            g.f[0].process(m + 0.3 * g.rng.bipolar()).hp * shimmer * 0.5
        }
        _ => return None,
    })
}

/// Generates a built-in noise as a seamless stereo loop, or None for an unknown name.
pub fn generate(name: &str, sr: f32) -> Option<[Vec<f32>; 2]> {
    let n = (SECONDS * sr) as usize;
    let fade = (FADE_S * sr) as usize;
    let mut out: [Vec<f32>; 2] = [Vec::with_capacity(n + fade), Vec::with_capacity(n + fade)];
    for (ch, o) in out.iter_mut().enumerate() {
        let seed = 0x5eed_0000 ^ super::compile::hash_str(name) as u32 ^ (ch as u32 * 0x9e37_79b9);
        let mut g = Gen::new(seed);
        // Let the filters settle first
        for i in 0..(0.2 * sr) as usize {
            sample(name, &mut g, i as f32 / sr, ch, sr)?;
        }
        for i in 0..n + fade {
            o.push(sample(name, &mut g, i as f32 / sr, ch, sr)?);
        }
    }
    // Loop: the end fades into the start
    for o in &mut out {
        for i in 0..fade {
            let w = i as f32 / fade as f32;
            let (a, b) = ((0.5 * std::f32::consts::PI * w).sin(), (0.5 * std::f32::consts::PI * w).cos());
            o[i] = o[i] * a + o[n + i] * b;
        }
        o.truncate(n);
    }
    // Level: peaks near -3 dBFS, quiet beds kept quieter
    let peak = out.iter().flat_map(|o| o.iter()).fold(0.0f32, |m, v| m.max(v.abs()));
    if peak > 1e-6 {
        let rms = (out.iter().flat_map(|o| o.iter()).map(|v| v * v).sum::<f32>() / (2 * n) as f32).sqrt();
        let g = (0.7 / peak).min(0.25 / rms.max(1e-6));
        for v in out.iter_mut().flat_map(|o| o.iter_mut()) {
            *v *= g;
        }
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_noise_generates() {
        for &(_, name) in NOISES {
            let [l, r] = generate(name, 22050.0).unwrap_or_else(|| panic!("{name}"));
            assert_eq!(l.len(), r.len());
            let peak = l.iter().chain(&r).fold(0.0f32, |m, v| m.max(v.abs()));
            assert!(peak > 0.01 && peak <= 0.71 && peak.is_finite(), "{name}: {peak}");
        }
        assert!(generate("Nope", 22050.0).is_none());
    }
}
