//! Pre-hit sounds: a sample that ends on each hit, rendered ahead of time.
//!
//! A layer's sound is rendered off the audio thread whenever its source or shape changes:
//! silence trimmed from both ends, reversed if asked, cut to the last [`PRE_MAX_MS`], then
//! stretched to its length (WSOLA, so the pitch stays) and moved in pitch by resampling (so the
//! length stays), with its fades baked in. The audio thread only plays the result.
//!
//! The built-in pre-hit sounds are synthesized here. Each builds up into its end (ready to lead
//! into a hit); Reverse turns them into decays.

use crate::library::Sample;
use crate::model::{PreRender, PRE_MAX_MS};
use breakers_dsp::trigger::synth::{self, Drum};
use craft_tune::warp::{Stretcher, Warp};
use std::f32::consts::TAU;

/// Columns of the waveform kept for the editor.
pub const PEAK_COLUMNS: usize = 400;

/// A rendered pre-hit, at the session's sample rate.
pub struct PreSample {
    pub left: Vec<f32>,
    pub right: Option<Vec<f32>>,
    pub rate: f32,
    /// The source's own length after trimming and the 2 s cut (ms).
    pub natural_ms: f32,
    /// (min, max) per column over both channels.
    pub peaks: Vec<(f32, f32)>,
}

impl PreSample {
    pub fn len(&self) -> usize {
        self.left.len()
    }

    #[inline]
    pub fn frame(&self, i: usize) -> (f32, f32) {
        let l = self.left[i];
        (l, self.right.as_ref().map_or(l, |r| r[i]))
    }

    pub fn ms(&self) -> f32 {
        self.len() as f32 * 1000.0 / self.rate
    }
}

// ---------------------------------------------------------------------------------------------
// Built-in pre-hit sounds

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Builtin {
    NoiseSwell,
    ReverseCrash,
    Whoosh,
    ToneRiser,
    ReverseKick,
    ReverseSnare,
    SnareBuild,
    ReverseRoom,
}

impl Builtin {
    pub const ALL: [Builtin; 8] = [
        Builtin::NoiseSwell,
        Builtin::ReverseCrash,
        Builtin::Whoosh,
        Builtin::ToneRiser,
        Builtin::ReverseKick,
        Builtin::ReverseSnare,
        Builtin::SnareBuild,
        Builtin::ReverseRoom,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Builtin::NoiseSwell => "Noise Swell",
            Builtin::ReverseCrash => "Reverse Crash",
            Builtin::Whoosh => "Whoosh",
            Builtin::ToneRiser => "Tone Riser",
            Builtin::ReverseKick => "Reverse Kick",
            Builtin::ReverseSnare => "Reverse Snare",
            Builtin::SnareBuild => "Snare Build",
            Builtin::ReverseRoom => "Reverse Room",
        }
    }

    /// A stable id for saving (never change one).
    pub fn id(self) -> &'static str {
        match self {
            Builtin::NoiseSwell => "pre-noise-swell",
            Builtin::ReverseCrash => "pre-reverse-crash",
            Builtin::Whoosh => "pre-whoosh",
            Builtin::ToneRiser => "pre-tone-riser",
            Builtin::ReverseKick => "pre-reverse-kick",
            Builtin::ReverseSnare => "pre-reverse-snare",
            Builtin::SnareBuild => "pre-snare-build",
            Builtin::ReverseRoom => "pre-reverse-room",
        }
    }

    pub fn from_id(id: &str) -> Option<Builtin> {
        Builtin::ALL.into_iter().find(|b| b.id() == id)
    }

    /// Renders the sound (stereo) at `sr`.
    pub fn render(self, sr: f32) -> Sample {
        let mut rng = Rng(0x2545_F491_4F6C_DD1D ^ (self.id().len() as u64 * 0x9E37));
        let n = |s: f32| (s * sr) as usize;
        let (left, right) = match self {
            Builtin::NoiseSwell => {
                // Noise opening up from dark to bright as it rises
                let len = n(0.45);
                let mut f = [Svf::default(), Svf::default()];
                stereo(len, |i, ch| {
                    let t = i as f32 / len as f32;
                    let cut = 300.0 * (40.0f32).powf(t);
                    f[ch].lp(rng.noise(), cut, 0.7, sr) * t.powf(2.2)
                })
            }
            Builtin::ReverseCrash => {
                // A crash (metallic partials and bright noise, decaying) played backwards
                let len = n(1.3);
                let freqs = [3_270.0, 4_190.0, 5_310.0, 6_870.0, 7_420.0, 9_130.0];
                let mut hp = [Svf::default(), Svf::default()];
                let (l, r) = stereo(len, |i, ch| {
                    let t = i as f32 / sr;
                    let metal: f32 = freqs.iter().enumerate().map(|(k, f)| (TAU * f * (1.0 + 0.003 * ch as f32 * k as f32) * t).sin().signum()).sum::<f32>() / 6.0;
                    let x = 0.45 * metal + rng.noise();
                    hp[ch].hp(x, 3_000.0, 0.7, sr) * (-t / 0.38).exp() * (1.0 - (-t / 0.002).exp())
                });
                (rev(l), rev(r))
            }
            Builtin::Whoosh => {
                // A resonant band of noise sweeping up, with a sideways drift
                let len = n(0.6);
                let mut f = [Svf::default(), Svf::default()];
                stereo(len, |i, ch| {
                    let t = i as f32 / len as f32;
                    let cut = 180.0 * (25.0f32).powf(t * t);
                    let pan = if ch == 0 { 1.0 - 0.4 * t } else { 0.6 + 0.4 * t };
                    f[ch].bp(rng.noise(), cut, 4.0, sr) * 1.6 * t.powf(1.5) * pan
                })
            }
            Builtin::ToneRiser => {
                // A bright tone gliding up an octave and a half, getting louder
                let len = n(0.4);
                let mut phase = 0.0f32;
                let mono: Vec<f32> = (0..len)
                    .map(|i| {
                        let t = i as f32 / len as f32;
                        let f = 110.0 * (2.8f32).powf(t);
                        phase = (phase + f / sr).fract();
                        let x = (1..=6).map(|h| (TAU * phase * h as f32).sin() / h as f32).sum::<f32>();
                        0.5 * x * t.powf(1.8)
                    })
                    .collect();
                (mono.clone(), mono)
            }
            Builtin::ReverseKick => {
                let k = synth::render(Drum::KickRound, 1.0, 0, sr);
                let k = rev(k);
                (k.clone(), k)
            }
            Builtin::ReverseSnare => {
                // A snare with a long, airy tail, backwards
                let s = synth::render(Drum::SnareFat, 1.0, 0, sr);
                let len = n(0.7).max(s.len());
                let mut f = [Svf::default(), Svf::default()];
                let (l, r) = stereo(len, |i, ch| {
                    let t = i as f32 / sr;
                    let tail = f[ch].lp(rng.noise(), 6_000.0 * (-t / 0.4).exp() + 1_500.0, 0.7, sr) * 0.35 * (-t / 0.18).exp() * (1.0 - (-t / 0.01).exp());
                    s.get(i).copied().unwrap_or(0.0) + tail
                });
                (rev(l), rev(r))
            }
            Builtin::SnareBuild => {
                // Snare hits coming faster and louder, into the hit
                let len = n(0.9);
                let mut l = vec![0.0f32; len];
                let mut at = 0.0f32;
                let mut gap = 0.13f32;
                let mut k = 0u32;
                while at < 0.9 - 0.02 {
                    let level = 0.15 + 0.75 * (at / 0.9).powf(1.5);
                    let hit = synth::render(Drum::SnareTight, level, k % synth::ROUND_ROBINS as u32, sr);
                    let start = n(at);
                    for (j, v) in hit.iter().enumerate().take(n(0.12)) {
                        if let Some(o) = l.get_mut(start + j) {
                            *o += v * (level * 0.9 + 0.1);
                        }
                    }
                    at += gap;
                    gap = (gap * 0.82).max(0.022);
                    k += 1;
                }
                (l.clone(), l)
            }
            Builtin::ReverseRoom => {
                // The decay of a dark room, backwards: no hit, just the tail
                let len = n(0.8);
                let mut f = [Svf::default(), Svf::default()];
                let (l, r) = stereo(len, |i, ch| {
                    let t = i as f32 / sr;
                    f[ch].lp(rng.noise(), 4_000.0 * (-t / 0.3).exp() + 400.0, 0.6, sr) * (-t / 0.22).exp() * (1.0 - (-t / 0.004).exp())
                });
                (rev(l), rev(r))
            }
        };
        let mut s = Sample { left, right: Some(right), rate: sr, loudness_db: 0.0 };
        normalize(&mut s, 0.9);
        s
    }
}

fn rev(mut v: Vec<f32>) -> Vec<f32> {
    v.reverse();
    v
}

fn stereo(len: usize, mut f: impl FnMut(usize, usize) -> f32) -> (Vec<f32>, Vec<f32>) {
    let mut l = Vec::with_capacity(len);
    let mut r = Vec::with_capacity(len);
    for i in 0..len {
        l.push(f(i, 0));
        r.push(f(i, 1));
    }
    (l, r)
}

fn normalize(s: &mut Sample, to: f32) {
    let peak = s.left.iter().chain(s.right.iter().flatten()).fold(0.0f32, |m, v| m.max(v.abs()));
    if peak > 0.0 {
        let g = to / peak;
        s.left.iter_mut().chain(s.right.iter_mut().flatten()).for_each(|v| *v *= g);
    }
}

struct Rng(u64);

impl Rng {
    fn noise(&mut self) -> f32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 40) as f32 / (1u64 << 23) as f32 - 1.0
    }
}

/// A state-variable filter whose cutoff can move every sample.
#[derive(Default)]
struct Svf {
    ic1: f32,
    ic2: f32,
}

impl Svf {
    fn run(&mut self, x: f32, cut: f32, q: f32, sr: f32) -> (f32, f32, f32) {
        let g = (std::f32::consts::PI * cut.min(sr * 0.45) / sr).tan();
        let k = 1.0 / q;
        let a1 = 1.0 / (1.0 + g * (g + k));
        let v3 = x - self.ic2;
        let v1 = a1 * self.ic1 + g * a1 * v3;
        let v2 = self.ic2 + g * v1;
        self.ic1 = 2.0 * v1 - self.ic1;
        self.ic2 = 2.0 * v2 - self.ic2;
        (v2, v1, x - k * v1 - v2)
    }

    fn lp(&mut self, x: f32, cut: f32, q: f32, sr: f32) -> f32 {
        self.run(x, cut, q, sr).0
    }

    fn bp(&mut self, x: f32, cut: f32, q: f32, sr: f32) -> f32 {
        self.run(x, cut, q, sr).1
    }

    fn hp(&mut self, x: f32, cut: f32, q: f32, sr: f32) -> f32 {
        self.run(x, cut, q, sr).2
    }
}

// ---------------------------------------------------------------------------------------------
// Rendering

/// The source's start and end once silence (60 dB under its peak) is trimmed.
fn audible_span(s: &Sample) -> (usize, usize) {
    let mag = |i: usize| s.left[i].abs().max(s.right.as_ref().map_or(0.0, |r| r[i].abs()));
    let peak = (0..s.len()).fold(0.0f32, |m, i| m.max(mag(i)));
    if peak <= 0.0 {
        return (0, 0);
    }
    let floor = peak * 0.001;
    let start = (0..s.len()).find(|&i| mag(i) > floor).unwrap_or(0);
    let end = (0..s.len()).rev().find(|&i| mag(i) > floor).map_or(s.len(), |i| i + 1);
    (start, end)
}

fn hermite(x: &[f32], pos: f64) -> f32 {
    let i = pos.floor() as isize;
    let f = (pos - i as f64) as f32;
    let at = |k: isize| x.get((i + k).clamp(0, x.len() as isize - 1) as usize).copied().unwrap_or(0.0);
    let (xm, x0, x1, x2) = (at(-1), at(0), at(1), at(2));
    let c1 = 0.5 * (x1 - xm);
    let c2 = xm - 2.5 * x0 + 2.0 * x1 - 0.5 * x2;
    let c3 = 0.5 * (x2 - xm) + 1.5 * (x0 - x1);
    ((c3 * f + c2) * f + c1) * f + x0
}

/// Renders a pre-hit from its source sample at the session's rate `sr`.
pub fn render(key: &PreRender, src: &Sample, sr: f32) -> PreSample {
    // Trim, reverse, keep the last 2 s
    let (a, b) = audible_span(src);
    let mut chans: Vec<Vec<f32>> = vec![src.left[a..b].to_vec()];
    if let Some(r) = &src.right {
        chans.push(r[a..b].to_vec());
    }
    if key.reverse {
        chans.iter_mut().for_each(|c| c.reverse());
    }
    let max_src = (PRE_MAX_MS * 0.001 * src.rate) as usize;
    let cut = chans[0].len() > max_src;
    if cut {
        let drop = chans[0].len() - max_src;
        chans.iter_mut().for_each(|c| {
            c.drain(..drop);
        });
    }
    let len = chans[0].len();
    let natural_ms = len as f32 * 1000.0 / src.rate;
    let target_ms = key.length_ms.unwrap_or(natural_ms).clamp(0.0, PRE_MAX_MS);
    let n_out = (target_ms * 0.001 * sr).round() as usize;
    if len < 2 || n_out < 2 {
        return PreSample { left: Vec::new(), right: None, rate: sr, natural_ms, peaks: Vec::new() };
    }

    // Stretch to the length times the pitch ratio (the pitch stays), at the source's rate
    let ratio = 2f64.powf(key.pitch as f64 / 12.0);
    let n_mid = (target_ms as f64 * 0.001 * ratio * src.rate as f64).round() as usize;
    let mid: Vec<Vec<f32>> = if n_mid.abs_diff(len) <= 1 {
        chans
    } else {
        let mut st = Stretcher::new(src.rate);
        let warp = Warp { anchors: vec![(0.0, 0.0), (n_mid as f64, len as f64)] };
        let read = |ch: usize, i: i64| if i < 0 || i as usize >= len { 0.0 } else { chans[ch.min(chans.len() - 1)][i as usize] };
        let channels = chans.len();
        let mut out = vec![Vec::with_capacity(n_mid); channels];
        for t in 0..n_mid as i64 {
            let y = st.render(t, &warp, &read, channels);
            for (ch, o) in out.iter_mut().enumerate() {
                o.push(y[ch]);
            }
        }
        out
    };

    // Resample to the output's length (the pitch moves, the length is the target)
    let step = mid[0].len() as f64 / n_out as f64;
    let mut out: Vec<Vec<f32>> = mid.iter().map(|c| (0..n_out).map(|i| hermite(c, i as f64 * step)).collect()).collect();

    // Fades (a smooth curve), and 1 ms ramps so neither end clicks
    let ramp = ((0.001 * sr) as usize).max(1);
    let fade_in = ((key.fade_in / 100.0 * n_out as f32) as usize).max(if cut { (0.005 * sr) as usize } else { ramp });
    let fade_out = ((key.fade_out / 100.0 * n_out as f32) as usize).max(ramp);
    let shape = |x: f32| (x * std::f32::consts::FRAC_PI_2).sin().powi(2);
    for c in out.iter_mut() {
        for (i, v) in c.iter_mut().take(fade_in).enumerate() {
            *v *= shape(i as f32 / fade_in as f32);
        }
        for (i, v) in c.iter_mut().rev().take(fade_out).enumerate() {
            *v *= shape(i as f32 / fade_out as f32);
        }
    }

    let right = (out.len() > 1).then(|| out.pop().unwrap_or_default());
    let left = out.pop().unwrap_or_default();
    let mut s = PreSample { left, right, rate: sr, natural_ms, peaks: Vec::new() };
    s.peaks = peaks(&s);
    s
}

fn peaks(s: &PreSample) -> Vec<(f32, f32)> {
    let n = s.len();
    (0..PEAK_COLUMNS)
        .map(|c| {
            let (a, b) = (c * n / PEAK_COLUMNS, ((c + 1) * n / PEAK_COLUMNS).max(c * n / PEAK_COLUMNS + 1).min(n));
            (a..b).fold((0.0f32, 0.0f32), |(lo, hi), i| {
                let (l, r) = s.frame(i);
                (lo.min(l).min(r), hi.max(l).max(r))
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Source;

    fn key(reverse: bool, length_ms: Option<f32>, pitch: f32) -> PreRender {
        PreRender { source: Source::Empty, reverse, length_ms, pitch, fade_in: 0.0, fade_out: 0.0 }
    }

    /// A decaying 200 Hz tone (a "hit"), 300 ms at 48 kHz.
    fn hit() -> Sample {
        let sr = 48_000.0;
        let left: Vec<f32> = (0..(0.3 * sr) as usize).map(|i| (TAU * 200.0 * i as f32 / sr).sin() * (-(i as f32) / sr / 0.05).exp()).collect();
        Sample { left, right: None, rate: sr, loudness_db: 0.0 }
    }

    fn zero_crossing_hz(x: &[f32], sr: f32) -> f32 {
        let z = x.windows(2).filter(|w| w[0] <= 0.0 && w[1] > 0.0).count();
        z as f32 / (x.len() as f32 / sr)
    }

    #[test]
    fn as_is_keeps_the_sample_and_reverse_ends_loud() {
        let s = hit();
        let r = render(&key(false, None, 0.0), &s, 48_000.0);
        // Trimmed at -60 dB: a 50 ms decay reaches it at about 345 ms, so the whole 300 ms stays
        assert!((r.ms() - 300.0).abs() < 1.0, "{}", r.ms());
        let rev = render(&key(true, None, 0.0), &s, 48_000.0);
        let n = rev.len();
        let tail = rev.left[n - 300..n - 60].iter().fold(0.0f32, |m, v| m.max(v.abs()));
        let head = rev.left[..2400].iter().fold(0.0f32, |m, v| m.max(v.abs()));
        assert!(tail > 0.8 && head < 0.01, "{tail} {head}");
    }

    #[test]
    fn stretch_changes_length_not_pitch() {
        let s = hit();
        let long = render(&key(false, Some(600.0), 0.0), &s, 48_000.0);
        assert_eq!(long.len(), 28_800);
        let hz = zero_crossing_hz(&long.left[..9_600], 48_000.0);
        assert!((hz - 200.0).abs() < 12.0, "{hz}");
    }

    #[test]
    fn pitch_changes_pitch_not_length() {
        let s = hit();
        let up = render(&key(false, None, 12.0), &s, 48_000.0);
        assert!((up.ms() - 300.0).abs() < 1.0, "{}", up.ms());
        let hz = zero_crossing_hz(&up.left[..4_800], 48_000.0);
        assert!((hz - 400.0).abs() < 25.0, "{hz}");
    }

    #[test]
    fn long_sources_keep_their_last_two_seconds() {
        let sr = 48_000.0;
        let left: Vec<f32> = (0..(3.0 * sr) as usize).map(|i| 0.5 * (TAU * 100.0 * i as f32 / sr).sin()).collect();
        let s = Sample { left, right: None, rate: sr, loudness_db: 0.0 };
        let r = render(&key(false, None, 0.0), &s, sr);
        assert!((r.ms() - PRE_MAX_MS).abs() < 1.0);
        assert!((r.natural_ms - PRE_MAX_MS).abs() < 1.0);
    }

    #[test]
    fn builtins_render_and_build_up() {
        for b in Builtin::ALL {
            assert_eq!(Builtin::from_id(b.id()), Some(b));
            let s = b.render(48_000.0);
            assert!(s.len() > 4_800, "{}", b.name());
            assert!(s.left.iter().all(|v| v.is_finite()), "{}", b.name());
            // Louder in the last quarter than in the first
            let q = s.len() / 4;
            let rms = |x: &[f32]| (x.iter().map(|v| v * v).sum::<f32>() / x.len() as f32).sqrt();
            assert!(rms(&s.left[3 * q..]) > 2.0 * rms(&s.left[..q]), "{}", b.name());
        }
    }
}
