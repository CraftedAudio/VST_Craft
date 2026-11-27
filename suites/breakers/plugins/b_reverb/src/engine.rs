//! The real-time part of the reverb: everything around the convolvers.
//!
//! Signal flow:
//! input → drive → pre-delay → de-esser (DeEss mode) → AM → (+ diffused input echoes) →
//! convolvers → (+ discrete input echoes) → output echoes → FM mix → duck/compress →
//! digital → analog → wet

use crate::params::{DynamicsMode, EchoType};
use crate::worker::IrPair;
use craft_dsp::convolution::{Convolver, ConvolverIr, Layout};
use craft_dsp::filter::Svf;
use std::f32::consts::TAU;

/// Pre-delay plus the longest input echo.
const INPUT_SECONDS: f32 = 8.0;
const OUTPUT_ECHO_SECONDS: f32 = 2.5;
const CHORUS_SAMPLES: usize = 4096;

/// Input echo taps: (time in quarter notes, gain, pan).
pub fn echo_taps(kind: EchoType) -> &'static [(f32, f32, f32)] {
    match kind {
        EchoType::Slap16 => &[(0.25, 1.0, 0.0)],
        EchoType::Two8 => &[(0.5, 1.0, -0.6), (1.0, 0.7, 0.6)],
        EchoType::Three8 => &[(0.5, 1.0, -0.7), (1.0, 0.75, 0.7), (1.5, 0.55, -0.4)],
        EchoType::Four16 => &[(0.25, 1.0, -0.5), (0.5, 0.8, 0.5), (0.75, 0.62, -0.5), (1.0, 0.48, 0.5)],
        EchoType::FourDotted => &[(0.75, 1.0, -0.6), (1.5, 0.75, 0.6), (2.25, 0.56, -0.6), (3.0, 0.42, 0.6)],
        EchoType::Six8 => &[(0.5, 1.0, -0.7), (1.0, 0.85, 0.7), (1.5, 0.72, -0.7), (2.0, 0.61, 0.7), (2.5, 0.52, -0.7), (3.0, 0.44, 0.7)],
        EchoType::SixTriplet => &[(1.0 / 3.0, 1.0, -0.6), (2.0 / 3.0, 0.85, 0.6), (1.0, 0.72, -0.6), (4.0 / 3.0, 0.61, 0.6), (5.0 / 3.0, 0.52, -0.6), (2.0, 0.44, 0.6)],
    }
}

/// Output echo times (ms at 100 % size) and gains.
const OUTPUT_ECHOES: [(f32, f32); 4] = [(43.0, 1.0), (71.0, 0.8), (113.0, 0.62), (167.0, 0.46)];

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Echoes {
    pub kind: EchoType,
    pub seconds_per_beat: f32,
    /// Linear gains (0 = off).
    pub discrete: f32,
    pub diffused: f32,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct OutputEchoes {
    /// 0..10
    pub amount: f32,
    /// 0..1
    pub size: f32,
    /// 0..10
    pub tone: f32,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Dynamics {
    pub mode: DynamicsMode,
    /// dBFS
    pub threshold: f32,
    pub recovery_s: f32,
    /// Maximum de-essing reduction in dB (positive).
    pub range: f32,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Modulation {
    /// 0..1
    pub am_depth: f32,
    /// 0..1
    pub am_rate: f32,
    /// 0..1
    pub fm_mix: f32,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Live {
    pub predelay_s: f32,
    /// 0..1
    pub drive: f32,
    pub echoes: Option<Echoes>,
    pub output_echoes: Option<OutputEchoes>,
    pub dynamics: Option<Dynamics>,
    pub modulation: Option<Modulation>,
    pub analog: bool,
    pub digital_bits: Option<u32>,
}

impl Default for Live {
    fn default() -> Self {
        Self { predelay_s: 0.024, drive: 0.0, echoes: None, output_echoes: None, dynamics: None, modulation: None, analog: false, digital_bits: None }
    }
}

struct Ring {
    buf: Vec<f32>,
    mask: usize,
}

impl Ring {
    fn new(len: usize) -> Self {
        let len = len.next_power_of_two();
        Self { buf: vec![0.0; len], mask: len - 1 }
    }

    #[inline]
    fn at(&self, write: usize, delay: usize) -> f32 {
        self.buf[write.wrapping_sub(delay) & self.mask]
    }

    #[inline]
    fn lerp(&self, write: usize, delay: f32) -> f32 {
        let d = delay.max(1.0);
        let i = d.floor();
        let f = d - i;
        let a = self.at(write, i as usize);
        let b = self.at(write, i as usize + 1);
        a + (b - a) * f
    }
}

#[inline]
fn soft_clip(x: f32) -> f32 {
    let x2 = x * x;
    (x * (27.0 + x2) / (27.0 + 9.0 * x2)).clamp(-1.0, 1.0)
}

pub struct Engine {
    sr: f32,
    stereo: bool,
    convolvers: [Convolver; 2],
    input: [Ring; 2],
    wet_ring: [Ring; 2],
    chorus: [Ring; 2],
    write: usize,
    predelay: f32,
    live: Live,
    deess_split: [Svf; 2],
    deess_env: f32,
    dyn_env: f32,
    tone: [Svf; 2],
    analog_lp: [Svf; 2],
    am_phase: [f32; 2],
    fm_phase: f32,
    noise: u32,
    /// Samples of test burst left.
    test_left: usize,
}

impl Engine {
    pub fn new(sample_rate: f32, stereo: bool, layout: &Layout) -> Self {
        let sr = sample_rate;
        let mut e = Self {
            sr,
            stereo,
            convolvers: [Convolver::new(layout.clone()), Convolver::new(layout.clone())],
            input: [Ring::new((INPUT_SECONDS * sr) as usize), Ring::new((INPUT_SECONDS * sr) as usize)],
            wet_ring: [Ring::new((OUTPUT_ECHO_SECONDS * sr) as usize), Ring::new((OUTPUT_ECHO_SECONDS * sr) as usize)],
            chorus: [Ring::new(CHORUS_SAMPLES), Ring::new(CHORUS_SAMPLES)],
            write: 0,
            predelay: 0.024 * sr,
            live: Live::default(),
            deess_split: [Svf::new(5500.0, 0.7, sr); 2],
            deess_env: 0.0,
            dyn_env: 0.0,
            tone: [Svf::default(); 2],
            analog_lp: [Svf::new(17_000.0, 0.6, sr); 2],
            am_phase: [0.0, 0.37],
            fm_phase: 0.0,
            noise: 0x9E37_79B9,
            test_left: 0,
        };
        e.set(&Live::default());
        e
    }

    pub fn reset(&mut self) {
        for c in &mut self.convolvers {
            c.reset();
        }
        for r in self.input.iter_mut().chain(self.wet_ring.iter_mut()).chain(self.chorus.iter_mut()) {
            r.buf.fill(0.0);
        }
        self.deess_split.iter_mut().for_each(Svf::reset);
        self.tone.iter_mut().for_each(Svf::reset);
        self.analog_lp.iter_mut().for_each(Svf::reset);
        self.deess_env = 0.0;
        self.dyn_env = 0.0;
        self.predelay = self.live.predelay_s * self.sr;
    }

    pub fn set(&mut self, live: &Live) {
        if let Some(oe) = live.output_echoes {
            let f = 1000.0 * 20f32.powf(oe.tone / 10.0);
            for t in &mut self.tone {
                t.set(f.min(self.sr * 0.45), 0.6, self.sr);
            }
        }
        self.live = *live;
    }

    /// Installs a new pair of responses, returning any that should be freed off the thread.
    pub fn install(&mut self, pair: IrPair, mut dispose: impl FnMut(Box<ConvolverIr>)) {
        let (l, r) = pair;
        if let Some(old) = self.convolvers[0].set_ir(l) {
            dispose(old);
        }
        if let Some(old) = self.convolvers[1].set_ir(r) {
            dispose(old);
        }
    }

    /// Responses finished fading out.
    pub fn collect_garbage(&mut self, mut dispose: impl FnMut(Box<ConvolverIr>)) {
        for c in &mut self.convolvers {
            if let Some(old) = c.take_garbage() {
                dispose(old);
            }
        }
    }

    /// Plays a short burst into the reverb (the Test button).
    pub fn test_burst(&mut self) {
        self.test_left = (0.012 * self.sr) as usize;
    }

    fn next_noise(&mut self) -> f32 {
        self.noise ^= self.noise << 13;
        self.noise ^= self.noise >> 17;
        self.noise ^= self.noise << 5;
        (self.noise as f32 / u32::MAX as f32) * 2.0 - 1.0
    }

    /// Processes one frame and returns the wet signal.
    #[inline]
    pub fn process(&mut self, dry: [f32; 2]) -> [f32; 2] {
        let live = self.live;
        let sr = self.sr;
        let channels = if self.stereo { 2 } else { 1 };

        // Drive into a clipper
        let mut x = dry;
        if live.drive > 0.0 {
            let g = 10f32.powf(live.drive * 24.0 / 20.0);
            for v in &mut x {
                *v = soft_clip(*v * g) / g.sqrt();
            }
        }
        if self.test_left > 0 {
            let env = self.test_left as f32 / (0.012 * sr);
            let n = 0.5 * self.next_noise() * env;
            x = [x[0] + n, x[1] + n];
            self.test_left -= 1;
        }
        let w = self.write;
        for c in 0..2 {
            self.input[c].buf[w] = x[c];
        }

        // Pre-delay (glides when changed)
        let target = (live.predelay_s * sr).max(0.0);
        self.predelay += ((target - self.predelay) * 0.002).clamp(-1.0, 1.0);
        let mut rev_in = [0.0f32; 2];
        for (c, v) in rev_in.iter_mut().enumerate() {
            *v = if self.predelay < 0.5 { x[c] } else { self.input[c].lerp(w, self.predelay) };
        }

        // De-esser on the reverb input
        if let Some(d) = live.dynamics.filter(|d| d.mode == DynamicsMode::DeEss) {
            let mut highs = [0.0f32; 2];
            let mut level = 0.0f32;
            for c in 0..2 {
                highs[c] = self.deess_split[c].highpass(rev_in[c]);
                level = level.max(highs[c].abs());
            }
            let coef = if level > self.deess_env { 1.0 - (-1.0 / (0.001 * sr)).exp() } else { 1.0 - (-1.0 / (0.08 * sr)).exp() };
            self.deess_env += (level - self.deess_env) * coef;
            let over = 20.0 * (self.deess_env + 1e-9).log10() - d.threshold;
            let reduction = (over * 0.75).clamp(0.0, d.range);
            let g = 10f32.powf(-reduction / 20.0);
            for c in 0..2 {
                rev_in[c] -= highs[c] * (1.0 - g);
            }
        }

        // Amplitude modulation: two incommensurate sines per channel, a little chaotic
        let modulation = live.modulation;
        if let Some(m) = modulation {
            let f = 0.1 * 200f32.powf(m.am_rate);
            for c in 0..2 {
                self.am_phase[c] = (self.am_phase[c] + f / sr).fract();
                let p = self.am_phase[c] * TAU;
                let lfo = 0.6 * p.sin() + 0.4 * (p * 1.618 + c as f32 * 1.3).sin();
                rev_in[c] *= 1.0 - m.am_depth * 0.4 * (1.0 + lfo);
            }
        }

        // Input echoes
        let mut discrete = [0.0f32; 2];
        if let Some(e) = live.echoes {
            for &(beats, gain, pan) in echo_taps(e.kind) {
                let d = (beats * e.seconds_per_beat * sr) as usize;
                let pan_g = [1.0 - pan.max(0.0), 1.0 + pan.min(0.0)];
                for c in 0..2 {
                    if e.discrete > 0.0 {
                        discrete[c] += self.input[c].at(w, d) * gain * e.discrete * pan_g[c];
                    }
                    if e.diffused > 0.0 {
                        let dd = d + self.predelay as usize;
                        rev_in[c] += self.input[c].at(w, dd) * gain * e.diffused * pan_g[c];
                    }
                }
            }
        }

        // Convolution
        let mut wet = [0.0f32; 2];
        if self.stereo {
            wet[0] = self.convolvers[0].process(0.75 * rev_in[0] + 0.25 * rev_in[1]);
            wet[1] = self.convolvers[1].process(0.75 * rev_in[1] + 0.25 * rev_in[0]);
        } else {
            wet[0] = self.convolvers[0].process(0.5 * (rev_in[0] + rev_in[1]));
        }

        // Output echoes: delayed replicas of the reverb, crossing sides
        for c in 0..channels {
            let m = self.wet_ring[c].mask;
            self.wet_ring[c].buf[w & m] = wet[c];
        }
        if let Some(oe) = live.output_echoes {
            let g = 0.6 * oe.amount / 10.0;
            let scale = 0.25 + 1.75 * oe.size;
            let mut add = [0.0f32; 2];
            for (k, &(ms, tap_g)) in OUTPUT_ECHOES.iter().enumerate() {
                let d = (ms * scale * 0.001 * sr) as usize;
                for (c, a) in add.iter_mut().enumerate().take(channels) {
                    let src = if self.stereo && k % 2 == 1 { 1 - c } else { c };
                    *a += self.wet_ring[src].at(w, d) * tap_g;
                }
            }
            for c in 0..channels {
                wet[c] += self.tone[c].lowpass(add[c]) * g;
            }
        }
        for c in 0..channels {
            wet[c] += discrete[c];
        }

        // FM mix: a pitch-modulated copy at the output
        if let Some(m) = modulation {
            self.fm_phase = (self.fm_phase + 0.7 / sr).fract();
            for c in 0..channels {
                self.chorus[c].buf[w & self.chorus[c].mask] = wet[c];
                let ph = self.fm_phase * TAU + c as f32 * std::f32::consts::FRAC_PI_2;
                let d = (0.007 + 0.0012 * ph.sin()) * sr;
                let moved = self.chorus[c].lerp(w & self.chorus[c].mask, d);
                wet[c] = wet[c] * (1.0 - m.fm_mix) + moved * m.fm_mix;
            }
        }

        // Ducking (keyed from the dry input) or compression (keyed from the wet signal)
        if let Some(d) = live.dynamics.filter(|d| d.mode != DynamicsMode::DeEss) {
            let key = match d.mode {
                DynamicsMode::Duck => dry[0].abs().max(dry[1].abs()),
                _ => wet[0].abs().max(wet[channels - 1].abs()),
            };
            let coef = if key > self.dyn_env { 1.0 - (-1.0 / (0.005 * sr)).exp() } else { 1.0 - (-1.0 / (d.recovery_s * sr)).exp() };
            self.dyn_env += (key - self.dyn_env) * coef;
            let over = (20.0 * (self.dyn_env + 1e-9).log10() - d.threshold).max(0.0);
            let ratio = if d.mode == DynamicsMode::Duck { 4.0 } else { 3.0 };
            let reduction = (over * (1.0 - 1.0 / ratio)).min(40.0);
            let g = 10f32.powf(-reduction / 20.0);
            for v in wet.iter_mut().take(channels) {
                *v *= g;
            }
        }

        if let Some(bits) = live.digital_bits {
            let q = (1u32 << (bits - 1)) as f32;
            for v in wet.iter_mut().take(channels) {
                *v = (*v * q).round() / q;
            }
        }
        if live.analog {
            let n = self.next_noise() * 1.0e-5;
            for c in 0..channels {
                let v = self.analog_lp[c].lowpass(wet[c]);
                wet[c] = soft_clip(v * 1.25) / 1.25 + n;
            }
        }

        self.write = w.wrapping_add(1) & self.input[0].mask;
        if !self.stereo {
            wet[1] = wet[0];
        }
        wet
    }

    pub fn is_swapping(&self) -> bool {
        self.convolvers.iter().any(Convolver::is_swapping)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ir::{generate_channel, IrSettings};

    fn engine(time: f32) -> Engine {
        let layout = Layout::new((12.0 * 48_000.0) as usize);
        let mut e = Engine::new(48_000.0, true, &layout);
        let s = IrSettings { time, ..IrSettings::default() };
        let pair = (Box::new(ConvolverIr::new(&generate_channel(&s, 0), &layout)), Box::new(ConvolverIr::new(&generate_channel(&s, 1), &layout)));
        e.install(pair, drop);
        e
    }

    fn rms(x: &[f32]) -> f32 {
        (x.iter().map(|v| v * v).sum::<f32>() / x.len() as f32).sqrt()
    }

    #[test]
    fn the_reverb_is_clearly_audible() {
        // Pink-ish noise at -20 dBFS RMS: the wet signal should be within a few dB of it
        let mut e = engine(2.0);
        let mut lp = Svf::new(2000.0, 0.7, 48_000.0);
        let mut noise = 1u32;
        let mut input = Vec::new();
        let mut out = Vec::new();
        for _ in 0..48_000 * 3 {
            noise ^= noise << 13;
            noise ^= noise >> 17;
            noise ^= noise << 5;
            let white = (noise as f32 / u32::MAX as f32) * 2.0 - 1.0;
            let x = lp.lowpass(white) * 0.3;
            input.push(x);
            out.push(e.process([x, x])[0]);
        }
        let ratio_db = 20.0 * (rms(&out[48_000..]) / rms(&input[48_000..])).log10();
        assert!(ratio_db > -12.0 && ratio_db < 3.0, "wet/dry {ratio_db} dB");
    }

    /// `cargo test -p b_reverb --release cpu -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn cpu() {
        for time in [4.21, 12.0] {
            let mut e = engine(time);
            e.set(&Live { modulation: Some(Modulation { am_depth: 0.2, am_rate: 0.2, fm_mix: 1.0 }), ..Live::default() });
            let seconds = 10;
            let start = std::time::Instant::now();
            let mut acc = 0.0;
            for i in 0..48_000 * seconds {
                let x = (i as f32 * 0.01).sin() * 0.1;
                acc += e.process([x, x])[0];
            }
            let used = start.elapsed().as_secs_f32() / seconds as f32;
            println!("{time} s response: {:.1} % of one core ({acc})", used * 100.0);
        }
    }

    #[test]
    fn predelay_delays_the_onset() {
        let mut e = engine(1.0);
        e.set(&Live { predelay_s: 0.1, ..Live::default() });
        e.reset();
        let out: Vec<f32> = (0..9600).map(|i| e.process(if i == 0 { [1.0, 1.0] } else { [0.0, 0.0] })[0]).collect();
        assert!(out[..4700].iter().all(|v| v.abs() < 1e-6));
        assert!(out[4800..].iter().any(|v| v.abs() > 1e-4));
    }

    #[test]
    fn ducking_lowers_the_reverb_while_the_input_plays() {
        let run = |dynamics: Option<Dynamics>| {
            let mut e = engine(2.0);
            e.set(&Live { dynamics, ..Live::default() });
            let mut out = Vec::new();
            for i in 0..48_000 {
                let x = 0.5 * (i as f32 * 0.05).sin();
                out.push(e.process([x, x])[0]);
            }
            rms(&out[24_000..])
        };
        let plain = run(None);
        let ducked = run(Some(Dynamics { mode: DynamicsMode::Duck, threshold: -30.0, recovery_s: 0.3, range: 18.0 }));
        assert!(ducked < plain * 0.3, "{plain} {ducked}");
    }
}
