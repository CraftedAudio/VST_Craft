//! The key, scale and reference tuning of a whole mix: polyphonic audio, where the vocal-range
//! detector in [`crate::detect`] (one voice's pitch) doesn't apply.
//!
//! The mix is mixed to mono and decimated to about 11 kHz ([`Decimator`]). Long frames (0.74 s)
//! give the frequency resolution to place every spectral peak between 50 Hz and 2 kHz to a few
//! cents. The peaks feed two measurements:
//!
//! - **Tuning**: each peak's offset from the nearest A = 440 Hz semitone, averaged on a circle
//!   (an offset of +49 cents is next to -49), gives the reference pitch.
//! - **Key**: with that reference, the peaks are folded into a 12-note pitch-class profile (each
//!   frame counts equally, so loud passages don't outweigh quiet ones). The profile is
//!   correlated with the 24 major and minor key templates. The templates include the overtones
//!   of their notes, because the profile measures the notes' overtones too.

use craft_dsp::filter::{elliptic, BiquadState, Sos, MAX_SECTIONS};
use realfft::{RealFftPlanner, RealToComplex};
use std::sync::Arc;

/// The rate [`Decimator`] aims for (Hz).
pub const ANALYSIS_RATE: f32 = 11025.0;

/// Mixes down to the analysis rate: an elliptic low-pass, then every `factor`-th sample.
pub struct Decimator {
    factor: usize,
    sos: Sos,
    states: [BiquadState; MAX_SECTIONS],
    phase: usize,
    rate: f32,
}

impl Decimator {
    pub fn new(sample_rate: f32) -> Self {
        let factor = (sample_rate / ANALYSIS_RATE).round().max(1.0) as usize;
        let rate = sample_rate / factor as f32;
        let mut sos = Sos::identity();
        if factor > 1 {
            elliptic::design(8, 0.1, 80.0, 0.42 * rate as f64, false, sample_rate as f64, &mut sos);
        }
        Self { factor, sos, states: [BiquadState::default(); MAX_SECTIONS], phase: 0, rate }
    }

    /// The output rate (Hz).
    pub fn rate(&self) -> f32 {
        self.rate
    }

    pub fn reset(&mut self) {
        self.states = [BiquadState::default(); MAX_SECTIONS];
        self.phase = 0;
    }

    /// Takes one input sample; returns an output sample every `factor` inputs.
    #[inline]
    pub fn push(&mut self, x: f32) -> Option<f32> {
        let y = if self.factor > 1 { self.sos.process(&mut self.states, x as f64) as f32 } else { x };
        self.phase += 1;
        if self.phase >= self.factor {
            self.phase = 0;
            Some(y)
        } else {
            None
        }
    }
}

/// Analysis frame length (samples at the analysis rate) and hop.
const FRAME: usize = 8192;
const HOP: usize = 2048;
/// Peaks are looked for in this band (Hz).
const LOW_HZ: f32 = 50.0;
const HIGH_HZ: f32 = 2000.0;
/// Tuning is measured from peaks below this (Hz), where most peaks are notes' fundamentals or
/// octaves rather than the out-of-tune fifth and seventh overtones.
const TUNING_HIGH_HZ: f32 = 1000.0;
/// At most this many of each frame's strongest peaks are kept.
const MAX_PEAKS: usize = 48;
/// Peaks this far below the frame's strongest are ignored.
const PEAK_RANGE_DB: f32 = 50.0;
/// Frames quieter than this (RMS) count as silence.
const SILENCE_RMS: f32 = 3e-4;

/// One spectral peak.
#[derive(Debug, Clone, Copy)]
struct Peak {
    hz: f32,
    amp: f32,
}

/// The key, scale and tuning found.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SongKey {
    /// Pitch class of the key's root (0 = C).
    pub root: u8,
    pub minor: bool,
    /// Correlation of the profile with the key's template (-1..1); real music lands at
    /// 0.6 to 0.95.
    pub fit: f32,
    /// How far ahead of the next-best key that isn't its relative (0..1, small when unsure).
    pub margin: f32,
    /// How far ahead of its relative major or minor (0 means it's a coin toss between the two).
    pub relative_margin: f32,
    /// The reference: the frequency of A4 (Hz).
    pub a4: f32,
    /// The pitch-class profile heard (C first), scaled so the largest is 1.
    pub chroma: [f32; 12],
}

impl SongKey {
    /// The relative key: the major or minor that shares this key's notes.
    pub fn relative(&self) -> (u8, bool) {
        relative(self.root, self.minor)
    }

    /// The reference as cents from A = 440 Hz.
    pub fn detune_cents(&self) -> f32 {
        1200.0 * (self.a4 / 440.0).log2()
    }
}

/// The relative major of a minor key, or the relative minor of a major one.
pub fn relative(root: u8, minor: bool) -> (u8, bool) {
    if minor {
        ((root + 3) % 12, false)
    } else {
        ((root + 9) % 12, true)
    }
}

/// Key profiles: how much each scale degree of a major or minor key sounds in music in that
/// key (from a corpus of tonal music; the minor one includes the raised seventh of the
/// harmonic minor).
const MAJOR: [f32; 12] = [0.748, 0.060, 0.488, 0.082, 0.670, 0.460, 0.096, 0.715, 0.104, 0.366, 0.057, 0.400];
const MINOR: [f32; 12] = [0.712, 0.084, 0.474, 0.618, 0.049, 0.460, 0.105, 0.747, 0.404, 0.067, 0.133, 0.330];

/// How much each overtone of a note adds to a template, relative to the one below. Light:
/// heavier spreading blurs neighboring keys (C major against F major) into near ties.
const OVERTONE_DECAY: f32 = 0.25;

/// A profile spread over the overtones of its notes: what a pitch-class profile measured from
/// a spectrum looks like for music in that key.
fn with_overtones(profile: &[f32; 12]) -> [f32; 12] {
    let mut t = [0.0f32; 12];
    for (n, &w) in profile.iter().enumerate() {
        for h in 1..=6 {
            let pc = (n + (12.0 * (h as f32).log2()).round() as usize) % 12;
            t[pc] += w * OVERTONE_DECAY.powi(h - 1);
        }
    }
    t
}

fn correlation(a: &[f32; 12], b: &[f32; 12]) -> f32 {
    let ma = a.iter().sum::<f32>() / 12.0;
    let mb = b.iter().sum::<f32>() / 12.0;
    let (mut ab, mut aa, mut bb) = (0.0, 0.0, 0.0);
    for i in 0..12 {
        let (x, y) = (a[i] - ma, b[i] - mb);
        ab += x * y;
        aa += x * x;
        bb += y * y;
    }
    if aa <= 0.0 || bb <= 0.0 {
        0.0
    } else {
        ab / (aa * bb).sqrt()
    }
}

/// Scores every key for a pitch-class profile: `[major C..B, minor C..B]`.
pub fn key_scores(chroma: &[f32; 12]) -> [f32; 24] {
    let templates = [with_overtones(&MAJOR), with_overtones(&MINOR)];
    let mut out = [0.0; 24];
    for (m, t) in templates.iter().enumerate() {
        for root in 0..12 {
            // The template moved up to `root`
            let rotated: [f32; 12] = std::array::from_fn(|pc| t[(pc + 12 - root) % 12]);
            out[m * 12 + root] = correlation(chroma, &rotated);
        }
    }
    out
}

/// Picks the key for a profile.
pub fn choose_key(chroma: &[f32; 12], a4: f32) -> Option<SongKey> {
    let total: f32 = chroma.iter().sum();
    if total <= 0.0 {
        return None;
    }
    let scores = key_scores(chroma);
    let best = (0..24).max_by(|&a, &b| scores[a].total_cmp(&scores[b]))?;
    let (root, minor) = ((best % 12) as u8, best >= 12);
    let (rel_root, rel_minor) = relative(root, minor);
    let rel = rel_minor as usize * 12 + rel_root as usize;
    let next = (0..24).filter(|&k| k != best && k != rel).map(|k| scores[k]).fold(f32::MIN, f32::max);
    let peak = chroma.iter().cloned().fold(0.0, f32::max);
    Some(SongKey {
        root,
        minor,
        fit: scores[best],
        margin: (scores[best] - next).max(0.0),
        relative_margin: (scores[best] - scores[rel]).max(0.0),
        a4,
        chroma: chroma.map(|c| c / peak),
    })
}

/// Gathers peaks from a stream of mono audio at the analysis rate and works out the key,
/// scale and tuning of what it heard.
pub struct KeyAnalyzer {
    rate: f32,
    fft: Arc<dyn RealToComplex<f32>>,
    window: Vec<f32>,
    /// The last FRAME samples (a ring) and where the next one goes.
    ring: Vec<f32>,
    write: usize,
    filled: usize,
    since_hop: usize,
    frame: Vec<f32>,
    spectrum: Vec<realfft::num_complex::Complex<f32>>,
    scratch: Vec<realfft::num_complex::Complex<f32>>,
    db: Vec<f32>,
    found: Vec<Peak>,
    /// Every frame's peaks, and where each frame's start.
    peaks: Vec<Peak>,
    frames: Vec<u32>,
    /// The tuning circle: sum of weighted unit vectors and of their weights.
    tune_re: f64,
    tune_im: f64,
    tune_w: f64,
    /// Seconds of non-silent audio analyzed.
    heard_s: f32,
}

impl KeyAnalyzer {
    pub fn new(rate: f32) -> Self {
        let fft = RealFftPlanner::<f32>::new().plan_fft_forward(FRAME);
        let spectrum = fft.make_output_vec();
        let scratch = fft.make_scratch_vec();
        let window = (0..FRAME).map(|i| 0.5 - 0.5 * (std::f32::consts::TAU * i as f32 / FRAME as f32).cos()).collect();
        Self {
            rate,
            fft,
            window,
            ring: vec![0.0; FRAME],
            write: 0,
            filled: 0,
            since_hop: 0,
            frame: vec![0.0; FRAME],
            db: vec![0.0; FRAME / 2 + 1],
            spectrum,
            scratch,
            found: Vec::with_capacity(512),
            peaks: Vec::new(),
            frames: Vec::new(),
            tune_re: 0.0,
            tune_im: 0.0,
            tune_w: 0.0,
            heard_s: 0.0,
        }
    }

    pub fn reset(&mut self) {
        self.ring.iter_mut().for_each(|x| *x = 0.0);
        self.write = 0;
        self.filled = 0;
        self.since_hop = 0;
        self.peaks.clear();
        self.frames.clear();
        self.tune_re = 0.0;
        self.tune_im = 0.0;
        self.tune_w = 0.0;
        self.heard_s = 0.0;
    }

    /// Seconds of non-silent audio analyzed so far.
    pub fn heard_s(&self) -> f32 {
        self.heard_s
    }

    pub fn push(&mut self, samples: &[f32]) {
        for &x in samples {
            self.ring[self.write] = x;
            self.write = (self.write + 1) % FRAME;
            self.filled = (self.filled + 1).min(FRAME);
            self.since_hop += 1;
            // The first frame starts once half a frame is in (the rest is the zeros before)
            if self.since_hop >= HOP && self.filled >= FRAME / 2 {
                self.since_hop = 0;
                self.analyze_frame();
            }
        }
    }

    fn analyze_frame(&mut self) {
        let mut energy = 0.0f32;
        for i in 0..FRAME {
            let x = self.ring[(self.write + i) % FRAME];
            energy += x * x;
            self.frame[i] = x * self.window[i];
        }
        let rms = (energy / self.filled.max(1) as f32).sqrt();
        if rms < SILENCE_RMS {
            return;
        }
        if self.fft.process_with_scratch(&mut self.frame, &mut self.spectrum, &mut self.scratch).is_err() {
            return;
        }
        let bin_hz = self.rate / FRAME as f32;
        for (d, c) in self.db.iter_mut().zip(&self.spectrum) {
            *d = 10.0 * (c.norm_sqr() + 1e-20).log10();
        }
        let lo = ((LOW_HZ / bin_hz) as usize).max(3);
        let hi = ((HIGH_HZ / bin_hz) as usize).min(self.db.len() - 3);
        let top = self.db[lo..hi].iter().cloned().fold(f32::MIN, f32::max);
        let floor = top - PEAK_RANGE_DB;
        self.found.clear();
        for k in lo..hi {
            let d = &self.db;
            let v = d[k];
            if v > floor && v > d[k - 1] && v >= d[k + 1] && v > d[k - 2] && v >= d[k + 2] {
                // Parabolic interpolation on the dB spectrum
                let (a, b, c) = (d[k - 1], v, d[k + 1]);
                let den = a - 2.0 * b + c;
                let delta = if den.abs() > 1e-9 { (0.5 * (a - c) / den).clamp(-0.5, 0.5) } else { 0.0 };
                let peak_db = b - 0.25 * (a - c) * delta;
                self.found.push(Peak { hz: (k as f32 + delta) * bin_hz, amp: 10f32.powf(peak_db / 20.0) });
            }
        }
        if self.found.is_empty() {
            return;
        }
        if self.found.len() > MAX_PEAKS {
            self.found.select_nth_unstable_by(MAX_PEAKS - 1, |a, b| b.amp.total_cmp(&a.amp));
            self.found.truncate(MAX_PEAKS);
        }
        for p in &self.found {
            if p.hz < TUNING_HIGH_HZ {
                let cents = 1200.0 * (p.hz as f64 / 440.0).log2();
                let angle = std::f64::consts::TAU * cents / 100.0;
                let w = p.amp as f64;
                self.tune_re += w * angle.cos();
                self.tune_im += w * angle.sin();
                self.tune_w += w;
            }
        }
        self.frames.push(self.peaks.len() as u32);
        self.peaks.extend_from_slice(&self.found);
        self.heard_s += HOP as f32 / self.rate;
    }

    /// The reference pitch heard: A4 in Hz (440 when nothing was heard).
    pub fn a4(&self) -> f32 {
        if self.tune_w <= 0.0 {
            return 440.0;
        }
        let cents = self.tune_im.atan2(self.tune_re) / std::f64::consts::TAU * 100.0;
        (440.0 * (cents / 1200.0).exp2()) as f32
    }

    /// How consistent the tuning measurement is (0..1).
    pub fn tuning_consistency(&self) -> f32 {
        if self.tune_w <= 0.0 {
            0.0
        } else {
            ((self.tune_re * self.tune_re + self.tune_im * self.tune_im).sqrt() / self.tune_w) as f32
        }
    }

    /// The pitch-class profile of everything heard, at reference `a4`.
    pub fn chroma(&self, a4: f32) -> [f32; 12] {
        let mut total = [0.0f32; 12];
        for (f, &start) in self.frames.iter().enumerate() {
            let end = self.frames.get(f + 1).map_or(self.peaks.len(), |&e| e as usize);
            let mut c = [0.0f32; 12];
            for p in &self.peaks[start as usize..end] {
                let midi = 69.0 + 12.0 * (p.hz / a4).log2();
                let note = midi.round();
                let off = midi - note;
                // Peaks between two notes say little about either
                let w = p.amp.sqrt() * (std::f32::consts::PI * off).cos().powi(2);
                c[(note as i32).rem_euclid(12) as usize] += w;
            }
            let sum: f32 = c.iter().sum();
            if sum > 0.0 {
                for (t, v) in total.iter_mut().zip(c) {
                    *t += v / sum;
                }
            }
        }
        total
    }

    /// The key, scale and tuning of everything heard, or None before anything tonal.
    pub fn result(&self) -> Option<SongKey> {
        if self.frames.is_empty() {
            return None;
        }
        let a4 = self.a4();
        choose_key(&self.chroma(a4), a4)
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use std::f32::consts::TAU;

    /// A chord progression, synthesized: each chord (MIDI notes) for `beat_s`, every note a
    /// tone of decaying overtones, with a bass note an octave below the first.
    pub(crate) fn progression(chords: &[&[i32]], beat_s: f32, repeats: usize, a4: f32, rate: f32) -> Vec<f32> {
        let per = (beat_s * rate) as usize;
        let mut out = vec![0.0f32; per * chords.len() * repeats];
        for r in 0..repeats {
            for (c, chord) in chords.iter().enumerate() {
                let start = (r * chords.len() + c) * per;
                let mut notes: Vec<i32> = chord.to_vec();
                notes.push(chord[0] - 12);
                for &n in &notes {
                    let f = a4 * ((n as f32 - 69.0) / 12.0).exp2();
                    for i in 0..per {
                        let t = i as f32 / rate;
                        let env = (t * 200.0).min(1.0) * (-t * 1.5).exp();
                        let v: f32 = (1..=8).map(|h| (TAU * f * h as f32 * t).sin() * 0.7f32.powi(h - 1)).filter(|v| v.is_finite()).sum();
                        if f * 8.0 < rate / 2.0 {
                            out[start + i] += 0.05 * env * v;
                        }
                    }
                }
            }
        }
        out
    }

    fn analyze(audio: &[f32], rate: f32) -> SongKey {
        let mut a = KeyAnalyzer::new(rate);
        a.push(audio);
        a.result().expect("a key")
    }

    const R: f32 = ANALYSIS_RATE;

    #[test]
    fn a_major_progression_is_found_with_its_root() {
        // I - IV - V - I in D major: D F#A, G B D, A C# E, D F# A
        let d = progression(&[&[62, 66, 69], &[67, 71, 74], &[69, 73, 76], &[62, 66, 69]], 1.0, 3, 440.0, R);
        let k = analyze(&d, R);
        assert_eq!((k.root, k.minor), (2, false), "{k:?}");
    }

    #[test]
    fn a_minor_progression_with_its_raised_seventh_is_minor() {
        // i - iv - V - i in E minor: E G B, A C E, B D# F#, E G B
        let e = progression(&[&[64, 67, 71], &[69, 72, 76], &[71, 75, 78], &[64, 67, 71]], 1.0, 3, 440.0, R);
        let k = analyze(&e, R);
        assert_eq!((k.root, k.minor), (4, true), "{k:?}");
    }

    #[test]
    fn a_pop_progression_starting_on_its_relative_minor_is_not_read_as_the_subdominant() {
        // Am - F - C - G (vi - IV - I - V in C): C major, or at worst its relative A minor,
        // never F major (whose overtones fill in C and A too)
        let song = progression(&[&[57, 60, 64], &[53, 57, 60], &[48, 52, 55], &[55, 59, 62]], 1.5, 3, 440.0, R);
        let k = analyze(&song, R);
        assert!(matches!((k.root, k.minor), (0, false) | (9, true)), "{k:?}");
        // And the profile measured from a mix of it (with drums) in the plugin
        let chroma = [1.0f32, 0.03, 0.30, 0.03, 0.62, 0.46, 0.08, 0.90, 0.06, 1.0, 0.04, 0.40];
        let k = choose_key(&chroma, 440.0).unwrap();
        assert_eq!((k.root, k.minor), (0, false), "{k:?}");
        assert!(k.margin > 0.05, "{k:?}");
    }

    #[test]
    fn every_major_and_minor_key_is_found() {
        for root in 0..12 {
            let r = 57 + root;
            let major = progression(&[&[r, r + 4, r + 7], &[r + 5, r + 9, r + 12], &[r + 7, r + 11, r + 14], &[r, r + 4, r + 7]], 0.8, 2, 440.0, R);
            let k = analyze(&major, R);
            assert_eq!((k.root as i32, k.minor), ((r % 12), false), "major on {root}: {k:?}");
            let minor = progression(&[&[r, r + 3, r + 7], &[r + 5, r + 8, r + 12], &[r + 7, r + 11, r + 14], &[r, r + 3, r + 7]], 0.8, 2, 440.0, R);
            let k = analyze(&minor, R);
            assert_eq!((k.root as i32, k.minor), ((r % 12), true), "minor on {root}: {k:?}");
        }
    }

    #[test]
    fn the_reference_tuning_is_measured() {
        for a4 in [432.0, 438.0, 440.0, 442.0, 446.0] {
            let c = progression(&[&[60, 64, 67], &[65, 69, 72], &[67, 71, 74], &[60, 64, 67]], 1.0, 2, a4, R);
            let k = analyze(&c, R);
            assert!((k.a4 - a4).abs() < 0.6, "A4 {a4}: measured {}", k.a4);
            assert_eq!((k.root, k.minor), (0, false), "at A4 {a4}: {k:?}");
        }
    }

    #[test]
    fn silence_gives_no_key() {
        let mut a = KeyAnalyzer::new(R);
        a.push(&vec![0.0; 50_000]);
        assert!(a.result().is_none());
        assert_eq!(a.heard_s(), 0.0);
    }

    #[test]
    fn the_decimator_keeps_the_band_and_removes_aliases() {
        let sr = 48_000.0;
        let tone = |f: f32| -> f32 {
            let mut d = Decimator::new(sr);
            let out: Vec<f32> = (0..48_000).filter_map(|i| d.push((TAU * f * i as f32 / sr).sin())).collect();
            let tail = &out[out.len() / 2..];
            (tail.iter().map(|x| x * x).sum::<f32>() / tail.len() as f32).sqrt() * 2f32.sqrt()
        };
        assert_eq!(Decimator::new(sr).rate(), 12_000.0);
        assert!((tone(1000.0) - 1.0).abs() < 0.03, "1 kHz passes");
        // 9 kHz would fold to 3 kHz
        assert!(tone(9000.0) < 1e-3, "9 kHz is removed: {}", tone(9000.0));
    }
}

