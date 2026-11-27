//! Source separation for a finished stereo mix: vocals, bass, drums and everything else,
//! estimated from signal cues alone.
//!
//! Every STFT frame, each bin is scored by:
//!
//! - **harmonic vs. percussive**: a median over time (what sustains) against a median over
//!   frequency (what is broadband and brief), the classic median-filtering separation;
//! - **position**: how much of the bin sits in the center of the stereo image;
//! - **register**: where bass, voice and drums live in the spectrum.
//!
//! Drums take the percussive share; bass takes the harmonic share low down; vocals take the
//! harmonic, centered share of the voice range; the rest is "other". On top of that, per frame:
//!
//! - **hits**: a click across the high band starts a short ring, a kick (the low band jumping
//!   with it) a longer one. While it rings, what rises above the bins' level from before the hit
//!   is the drum, so a kick's sustained thump and a snare's ring stay with the drums;
//! - **bass pitch**: the strongest series with its fundamental below 200 Hz. Its harmonics (up
//!   to about 700 Hz) go with the bass rather than a fixed low band;
//! - **voice pitch**: the strongest centered series in the voice range, in what the bass leaves.
//!   The voice keeps its partials; centered tonal sound between them is mostly something else.
//!   Higher up only real spectral peaks count as voice (sustained noise passes the
//!   harmonic test too), and centered sibilance goes with the voice while one sounds.
//!
//! In the low register partials are only a few bins apart and fill the frequency median, so
//! there a bin counts as percussive only where it also jumps above its level over time.
//!
//! The four masks always add up to one, so with every stem untouched the mix passes unchanged.
//! They are sharpened toward the leading source and smoothed over time against "musical noise".
//! The time median looks a few frames ahead, which adds to the latency.
//!
//! [`Separator`] applies the masks for three uses: rebalancing one source in the mix, an EQ per
//! source, and splitting one source from the rest (so a processing chain can work on it alone).

use crate::spectral::{to_display, BandMap, DISPLAY_POINTS};
use crate::stft::{power, Stft};
use crate::util::{db_to_gain, MAX_BLOCK};
use craft_dsp::filter::{design_band, BandDesign, Shape, Sos};
use realfft::num_complex::Complex32;
use std::f64::consts::PI;

pub const STEMS: usize = 4;
/// Frames of look-ahead for the time median (the median spans twice this plus one).
const AHEAD: usize = 4;
const SPAN: usize = AHEAD * 2 + 1;
/// Half-width of the frequency median, bins (at 48 kHz).
const FREQ_HALF: usize = 8;
pub const EQ_NODES: usize = 4;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Stem {
    #[default]
    Vocals,
    Bass,
    Drums,
    Other,
}

impl Stem {
    pub const ALL: [Stem; 4] = [Stem::Vocals, Stem::Bass, Stem::Drums, Stem::Other];

    pub fn index(self) -> usize {
        self as usize
    }
}

/// A rising ramp, in octaves: 0 at `a` Hz, 1 at `b` Hz.
fn ramp(f: f32, a: f32, b: f32) -> f32 {
    ((f.max(1.0) / a).log2() / (b / a).log2()).clamp(0.0, 1.0)
}

/// `v` at `f` Hz: the larger of the two nearest bins, so a partial between bins still counts.
fn at(v: &[f32], bin_hz: f32, f: f32) -> f32 {
    let i = (f / bin_hz) as usize;
    if i + 1 >= v.len() {
        0.0
    } else {
        v[i].max(v[i + 1])
    }
}

const MAX_HARMONICS: usize = 16;

/// The strongest harmonic series in `v` with a fundamental between `lo` and `hi` Hz, counting
/// harmonics up to `top` Hz: its fundamental and how clearly it stands out of the spectrum
/// around it (0 to 1). With `need_fundamental`, a series whose fundamental is missing is skipped
/// (a bass always sounds its fundamental; a series found an octave below a voice does not).
fn find_series(v: &[f32], bin_hz: f32, lo: f32, hi: f32, top: f32, need_fundamental: bool) -> (f32, f32) {
    let a = ((lo / bin_hz) as usize).max(1);
    let b = ((top / bin_hz) as usize).min(v.len() - 1);
    if a >= b {
        return (0.0, 0.0);
    }
    let mean = v[a..=b].iter().sum::<f32>() / (b - a + 1) as f32;
    if mean <= 1e-9 {
        return (0.0, 0.0);
    }
    let score = |f0: f32| {
        let (mut sum, mut wsum, mut peak) = (0.0f32, 0.0f32, 0.0f32);
        // A bass's series fades sooner than a voice's
        for h in 1..=if need_fundamental { 10 } else { MAX_HARMONICS } {
            let f = f0 * h as f32;
            if f > top {
                break;
            }
            let w = 1.0 / (h as f32).sqrt();
            let x = at(v, bin_hz, f);
            sum += w * x;
            wsum += w;
            peak = peak.max(x);
        }
        // At least two harmonics in range
        if wsum < 1.6 || (need_fundamental && at(v, bin_hz, f0) < 0.25 * peak) {
            return 0.0;
        }
        sum / wsum / mean
    };
    let mut best = (0.0f32, 0.0f32);
    if need_fundamental {
        // Low fundamentals are only a bin or two apart: try each spectral peak in range, placed
        // between bins by a parabola, then fine-tuned so its harmonics line up
        let (pa, pb) = (((lo / bin_hz) as usize).max(1), ((hi / bin_hz).ceil() as usize + 1).min(v.len() - 2));
        for k in pa..=pb {
            if !(v[k] > v[k - 1] && v[k] >= v[k + 1] && v[k] > mean) {
                continue;
            }
            let (y0, y1, y2) = ((v[k - 1] + 1e-12).ln(), (v[k] + 1e-12).ln(), (v[k + 1] + 1e-12).ln());
            let den = y0 - 2.0 * y1 + y2;
            let delta = if den.abs() > 1e-9 { (0.5 * (y0 - y2) / den).clamp(-0.5, 0.5) } else { 0.0 };
            let fp = (k as f32 + delta) * bin_hz;
            if fp < lo * 0.9 || fp > hi {
                continue;
            }
            let mut local = (0.0f32, 0.0f32);
            for j in -8..=8 {
                let f0 = fp * (j as f32 / 192.0).exp2();
                let r = score(f0);
                if r > local.1 {
                    local = (f0, r);
                }
            }
            if local.1 > best.1 * 1.15 {
                best = local;
            }
        }
    } else {
        let steps = (48.0 * (hi / lo).log2()) as usize;
        for s in 0..=steps {
            let f0 = lo * (s as f32 / 48.0).exp2();
            let ratio = score(f0);
            // Searching upward, a higher fundamental must clearly win (its octave below shares
            // every one of its harmonics)
            if ratio > best.1 * 1.15 {
                best = (f0, ratio);
            }
        }
    }
    (best.0, ((best.1 - 1.8) / 2.5).clamp(0.0, 1.0))
}

/// `v` summed at the harmonics of `f0` below and above `split` Hz (up to `top`).
fn series_split(v: &[f32], bin_hz: f32, f0: f32, split: f32, top: f32) -> (f32, f32) {
    let (mut lo, mut hi) = (0.0, 0.0);
    let mut h = 1;
    while f0 > 0.0 && f0 * h as f32 <= top && h <= 64 {
        let f = f0 * h as f32;
        if f < split {
            lo += at(v, bin_hz, f);
        } else {
            hi += at(v, bin_hz, f);
        }
        h += 1;
    }
    (lo, hi)
}

/// Weights the bins on the harmonics of `f0` (up to `top` Hz): 1 on a harmonic, falling off over
/// two bins (a partial's spread under the window) or 3 %, whichever is wider.
fn comb(out: &mut [f32], f0: f32, conf: f32, bin_hz: f32, top: f32) {
    out.fill(0.0);
    if conf <= 0.0 || f0 <= 0.0 {
        return;
    }
    let mut h = 1;
    while f0 * h as f32 <= top {
        let f = f0 * h as f32;
        let half = (2.0 * bin_hz).max(0.03 * f);
        let a = ((f - half) / bin_hz).ceil().max(0.0) as usize;
        let b = (((f + half) / bin_hz).floor() as usize).min(out.len() - 1);
        for (k, o) in out.iter_mut().enumerate().take(b + 1).skip(a) {
            let d = (k as f32 * bin_hz - f).abs() / half;
            *o = o.max((1.5 * (1.0 - d)).clamp(0.0, 1.0));
        }
        h += 1;
    }
}

/// The mask estimator. Works on the spectra of two channels.
struct MaskEngine {
    bins: usize,
    bin_hz: f32,
    mags: Vec<Vec<f32>>,
    ring: Vec<[Vec<Complex32>; 2]>,
    pos: usize,
    masks: [Vec<f32>; STEMS],
    scratch: Vec<f32>,
    freq_half: usize,
    /// Register weights (per bin).
    bass_wide: Vec<f32>,
    bass_narrow: Vec<f32>,
    bass_reach: Vec<f32>,
    kick_w: Vec<f32>,
    vox_w: Vec<f32>,
    sib_w: Vec<f32>,
    /// How far the plain harmonic/percussive test applies (1) rather than needing a jump (0).
    hpss_w: Vec<f32>,
    /// Where a drum's ringing body (snare, toms) sits.
    body_w: Vec<f32>,
    /// First bin of the band whose rise marks a hit's click.
    hf_from: usize,
    /// Per frame (ring): low-band power and the high band's rise against three hops earlier.
    low_e: [f32; SPAN],
    flux: [f32; SPAN],
    /// Per bin, for the center frame.
    harm: Vec<f32>,
    cent: Vec<f32>,
    peaky: Vec<f32>,
    tonal: Vec<f32>,
    vsrc: Vec<f32>,
    comb_b: Vec<f32>,
    comb_v: Vec<f32>,
    /// The bins' level before a hit: what rises above it while the hit rings is the drum.
    floor: Vec<f32>,
    kick_env: f32,
    kick_decay: f32,
    hit_env: f32,
    hit_decay: f32,
    voice_env: f32,
    voice_decay: f32,
}

impl MaskEngine {
    fn new(bins: usize, bin_hz: f32) -> Self {
        let per_bin = |w: &dyn Fn(f32) -> f32| (0..bins).map(|k| w(k as f32 * bin_hz)).collect::<Vec<f32>>();
        let sub = |f: f32| (f / 25.0).min(1.0);
        let freq_half = ((FREQ_HALF as f32) * (23.4 / bin_hz).clamp(0.5, 2.0)).round() as usize;
        // A hop is a quarter of the transform
        let hop_s = 1.0 / (4.0 * bin_hz);
        Self {
            bins,
            bin_hz,
            mags: vec![vec![0.0; bins]; SPAN],
            ring: (0..SPAN).map(|_| [vec![Complex32::default(); bins], vec![Complex32::default(); bins]]).collect(),
            pos: 0,
            masks: std::array::from_fn(|i| vec![if i == Stem::Other as usize { 1.0 } else { 0.0 }; bins]),
            scratch: vec![0.0; SPAN.max(2 * freq_half + 1)],
            freq_half: freq_half.max(2),
            // Without a bass pitch: everything tonal below 140 Hz, fading out by 300 Hz
            bass_wide: per_bin(&|f| (1.0 - ramp(f, 140.0, 300.0)) * sub(f)),
            // With one, the fixed share narrows and the bass's harmonics take the rest
            bass_narrow: per_bin(&|f| (1.0 - ramp(f, 100.0, 200.0)) * sub(f)),
            bass_reach: per_bin(&|f| (1.0 - ramp(f, 250.0, 700.0)) * sub(f)),
            kick_w: per_bin(&|f| (1.0 - ramp(f, 120.0, 250.0)) * (f / 30.0).min(1.0)),
            vox_w: per_bin(&|f| ramp(f, 120.0, 240.0) * (1.0 - ramp(f, 6000.0, 12_000.0))),
            sib_w: per_bin(&|f| ramp(f, 3500.0, 5000.0) * (1.0 - ramp(f, 10_000.0, 14_000.0))),
            hpss_w: per_bin(&|f| ramp(f, 400.0, 1500.0)),
            body_w: per_bin(&|f| (1.0 - ramp(f, 700.0, 1400.0)) * (f / 60.0).min(1.0)),
            hf_from: (1500.0 / bin_hz) as usize,
            low_e: [0.0; SPAN],
            flux: [0.0; SPAN],
            harm: vec![0.0; bins],
            cent: vec![0.0; bins],
            peaky: vec![0.0; bins],
            tonal: vec![0.0; bins],
            vsrc: vec![0.0; bins],
            comb_b: vec![0.0; bins],
            comb_v: vec![0.0; bins],
            floor: vec![0.0; bins],
            kick_env: 0.0,
            kick_decay: (-hop_s / 0.18).exp(),
            hit_env: 0.0,
            hit_decay: (-hop_s / 0.08).exp(),
            voice_env: 0.0,
            voice_decay: (-hop_s / 0.3).exp(),
        }
    }

    fn reset(&mut self) {
        self.mags.iter_mut().for_each(|m| m.fill(0.0));
        for f in &mut self.ring {
            f[0].fill(Complex32::default());
            f[1].fill(Complex32::default());
        }
        self.pos = 0;
        for (i, m) in self.masks.iter_mut().enumerate() {
            m.fill(if i == Stem::Other as usize { 1.0 } else { 0.0 });
        }
        self.low_e = [0.0; SPAN];
        self.flux = [0.0; SPAN];
        self.floor.fill(0.0);
        self.kick_env = 0.0;
        self.hit_env = 0.0;
        self.voice_env = 0.0;
    }

    fn median(v: &mut [f32]) -> f32 {
        let mid = v.len() / 2;
        v.select_nth_unstable_by(mid, f32::total_cmp);
        v[mid]
    }

    /// Takes the newest frame (`spec[0..2]`), replaces it with the frame `AHEAD` hops older and
    /// updates the masks for that frame.
    fn step(&mut self, spec: &mut [Vec<Complex32>]) {
        let bins = self.bins;
        let bin_hz = self.bin_hz;
        let pos = self.pos;
        for k in 0..bins {
            self.mags[pos][k] = ((power(spec[0][k]) + power(spec[1][k])) * 0.5).sqrt();
        }
        self.ring[pos][0].copy_from_slice(&spec[0]);
        self.ring[pos][1].copy_from_slice(&spec[1]);
        let rel = |from: usize, n: isize| (from as isize + n).rem_euclid(SPAN as isize) as usize;

        // Cues of the newest frame: low-band power, and how much the high band rose against three
        // hops earlier, relative to the whole frame (a kick's click; a bass note has none)
        {
            let (new, old) = (&self.mags[pos], &self.mags[rel(pos, -3)]);
            self.low_e[pos] = new.iter().zip(&self.kick_w).map(|(m, w)| w * m * m).sum();
            let rise: f32 = new[self.hf_from..].iter().zip(&old[self.hf_from..]).map(|(n, o)| (n - o).max(0.0)).sum();
            let total: f32 = new.iter().sum();
            self.flux[pos] = rise / (total + 1e-9);
        }
        let center = rel(pos, -(AHEAD as isize));
        let oldest = rel(pos, 1);
        self.pos = (pos + 1) % SPAN;

        // Pass 1: harmonic share (median over time against median over frequency) and centering
        let fh = self.freq_half;
        for k in 0..bins {
            for (j, s) in self.scratch[..SPAN].iter_mut().enumerate() {
                *s = self.mags[j][k];
            }
            let h = Self::median(&mut self.scratch[..SPAN]);
            let a = k.saturating_sub(fh);
            let b = (k + fh).min(bins - 1);
            let len = b - a + 1;
            self.scratch[..len].copy_from_slice(&self.mags[center][a..=b]);
            let p = Self::median(&mut self.scratch[..len]);
            let (h2, p2) = (h * h, p * p);
            // Low down, partials are only a few bins apart and fill the frequency median: there a
            // bin is percussive only where it also jumps above its level over time
            let m = self.mags[center][k];
            let jump = (2.0 * (m - h) / (m + 1e-12)).clamp(0.0, 1.0);
            let g = self.hpss_w[k];
            let harmonic = 1.0 - p2 / (h2 + p2 + 1e-20) * (g + (1.0 - g) * jump);
            // Higher up, sustained noise passes the test as "tonal": only a peak above its
            // neighbours is a partial
            self.peaky[k] = 1.0 - g + g * ((m / (p + 1e-12) - 1.2) / 1.8).clamp(0.0, 1.0);

            let (l, r) = (self.ring[center][0][k], self.ring[center][1][k]);
            let mid = power(l + r);
            let side = power(l - r);
            self.harm[k] = harmonic;
            self.cent[k] = mid / (mid + side + 1e-20);
            self.tonal[k] = self.mags[center][k] * harmonic;
        }

        // Hits: a click across the high band. While a hit rings, tonal sound that rises above the
        // bins' level from before it is the drum's body (a snare's or tom's ring); a kick (the
        // low band jumps with the click) rings longer, down where it sustains like a bass.
        let low_s = ((((self.low_e[center] + 1e-6) / (self.low_e[rel(center, -3)] + 1e-6)).log2() - 1.5) / 2.5).clamp(0.0, 1.0);
        let click = |x: f32| ((x - 0.1) / 0.3).clamp(0.0, 1.0);
        let broad = click(self.flux[rel(center, -1)].max(self.flux[center]).max(self.flux[rel(center, 1)]));
        self.kick_env = (self.kick_env * self.kick_decay).max(low_s * broad.sqrt());
        self.hit_env = (self.hit_env * self.hit_decay).max(broad);
        let ringing = self.kick_env.max(self.hit_env) >= 0.05;
        // While a hit rings the level from before is held (it may still fall); it catches up again
        // as the ring dies away, so a hit on every beat doesn't freeze it
        let rate = 0.5 * (1.0 - self.kick_env.max(self.hit_env) / 0.25).clamp(0.0, 1.0);
        for k in 0..bins {
            let f = &mut self.floor[k];
            *f = (*f + (self.mags[oldest][k] - *f) * rate).min(if ringing { self.mags[center][k] } else { f32::MAX });
        }

        // Bass pitch: a series with its fundamental below 200 Hz whose energy stays low (a low
        // voice carries far above 1.2 kHz)
        let (fb, mut cb) = find_series(&self.tonal, bin_hz, 30.0, 200.0, 1200.0, true);
        if cb > 0.0 {
            let (lo, hi) = series_split(&self.tonal, bin_hz, fb, 1200.0, 4000.0);
            cb *= 1.0 - ((hi / (lo + 1e-9) - 0.15) / 0.3).clamp(0.0, 1.0);
        }
        comb(&mut self.comb_b, fb, cb, bin_hz, 700.0);
        // Voice pitch: the strongest centered series in the voice range, in what the bass's
        // harmonics leave
        let (mut before, mut after) = (1e-9f32, 0.0f32);
        for k in 0..bins {
            let left = 1.0 - cb * self.comb_b[k] * self.bass_reach[k];
            let v = self.tonal[k] * self.cent[k] * self.cent[k] * self.vox_w[k];
            self.vsrc[k] = v * left;
            before += v;
            after += v * left;
        }
        let (fv, mut cv) = find_series(&self.vsrc, bin_hz, 90.0, 900.0, 5000.0, false);
        // Mostly bass harmonics: no voice of its own
        cv *= ((after / before - 0.4) / 0.3).clamp(0.0, 1.0);
        if cb > 0.0 && cv > 0.0 {
            // A "voice" a few whole octaves or fifths above the bass, with nothing up high, is
            // the bass's own upper harmonics
            let n = fv / fb;
            if (n - n.round()).abs() < 0.03 * n && (1.0..=4.0).contains(&n.round()) {
                let (lo, hi) = series_split(&self.vsrc, bin_hz, fv, 1200.0, 5000.0);
                cv *= ((hi / (lo + 1e-9) - 0.1) / 0.3).clamp(0.0, 1.0);
            }
        }
        self.voice_env = (self.voice_env * self.voice_decay).max(cv);
        comb(&mut self.comb_v, fv, cv, bin_hz, 5000.0);
        // Sibilance passes for vocals only while a voice sounds and no hit is landing
        let sib_gate = self.voice_env * (1.0 - click(self.flux[center])) * 0.5;

        // Pass 2: the shares
        let smooth = 0.55;
        for k in 0..bins {
            let harmonic = self.harm[k];
            let percussive = 1.0 - harmonic;
            let cent2 = self.cent[k] * self.cent[k];
            let peaky = self.peaky[k].max(cv * self.comb_v[k]);
            let kick = if ringing {
                let m = self.mags[center][k];
                // The body below 1.4 kHz, and the noisy tail anywhere
                let ring = (self.kick_env * self.kick_w[k]).max(self.hit_env * self.body_w[k].max(1.0 - peaky));
                // A voice's partials are its own (a vowel right after a consonant's click)
                ring * ((m - self.floor[k]).max(0.0) / (m + 1e-12)) * (1.0 - cv * self.comb_v[k])
            } else {
                0.0
            };
            let tonal = harmonic * (1.0 - kick);
            let combed = self.comb_b[k] * self.bass_reach[k] * (1.0 - cv * self.comb_v[k]);
            let bass_w = (1.0 - cb) * self.bass_wide[k] + cb * self.bass_narrow[k].max(combed);
            let bass = tonal * bass_w;
            // With a voice pitch, the voice keeps its partials; tonal sound between them is
            // mostly something else in the center
            let fit = 1.0 - cv + cv * (0.3 + 0.7 * self.comb_v[k]);
            let vox = tonal * (1.0 - bass_w) * self.vox_w[k] * cent2 * 0.9 * fit * peaky;
            let sib = percussive * self.sib_w[k] * cent2 * sib_gate;
            let drums = percussive - sib + harmonic * kick;
            let other = (1.0 - drums - bass - vox - sib).max(0.0);
            // Sharpen toward the leading source (less bleed between stems)
            let sharp = |x: f32| x * x.sqrt();
            let raw = [sharp(vox + sib), sharp(bass), sharp(drums), sharp(other)];
            let total: f32 = raw.iter().sum::<f32>().max(1e-9);
            for s in 0..STEMS {
                let m = &mut self.masks[s][k];
                *m += (raw[s] / total - *m) * smooth;
            }
        }
        spec[0].copy_from_slice(&self.ring[center][0]);
        spec[1].copy_from_slice(&self.ring[center][1]);
    }
}

/// One EQ node of a source.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct StemNode {
    pub on: bool,
    /// 0 bell, 1 low shelf, 2 high shelf, 3 low cut, 4 high cut.
    pub shape: u8,
    pub freq: f32,
    pub gain: f32,
    pub q: f32,
}

impl Default for StemNode {
    fn default() -> Self {
        Self { on: false, shape: 0, freq: 1000.0, gain: 0.0, q: 0.71 }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct StemSettings {
    pub on: bool,
    pub solo: bool,
    pub gain: f32,
    pub nodes: [StemNode; EQ_NODES],
}

impl Default for StemSettings {
    fn default() -> Self {
        Self { on: true, solo: false, gain: 0.0, nodes: [StemNode::default(); EQ_NODES] }
    }
}

/// The magnitude response of a source's EQ (with its gain) at `f`.
pub fn stem_response(s: &StemSettings, sr: f64, f: f64, sos: &mut Sos) -> f64 {
    let mut m = db_to_gain(s.gain) as f64;
    let rate = sr * 16.0;
    for n in s.nodes.iter().filter(|n| n.on) {
        let shape = match n.shape {
            1 => Shape::LowShelf,
            2 => Shape::HighShelf,
            3 => Shape::LowCut,
            4 => Shape::HighCut,
            _ => Shape::Bell,
        };
        design_band(&BandDesign { shape, freq: n.freq as f64, gain_db: n.gain as f64, q: n.q.max(0.05) as f64, slope_db: 12.0 }, rate, sos);
        m *= sos.response_at(2.0 * PI * f / rate).norm();
    }
    m
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum SeparatorMode {
    /// Change the level of one source in the mix.
    Rebalance { focus: Stem, gain: f32 },
    /// Level and EQ per source.
    SourceEq([StemSettings; STEMS]),
    /// Split one source from the rest: [`Separator::process_split`].
    Split(Stem),
}

/// Everything the per-frame processing touches (kept apart from the STFT so both can be
/// borrowed at once).
struct Inner {
    engine: MaskEngine,
    responses: [Vec<f32>; STEMS],
    map: BandMap,
    pw: [Vec<f32>; 2],
    bands: Vec<f32>,
    n: usize,
    focus_spectrum: [f32; DISPLAY_POINTS],
    residual_spectrum: [f32; DISPLAY_POINTS],
}

impl Inner {
    fn display(&mut self, spec: &[Vec<Complex32>], mask: Option<usize>) {
        for k in 0..spec[0].len() {
            let p = power(spec[0][k]) + power(spec[1][k]);
            let m = mask.map_or(1.0, |s| self.engine.masks[s][k]);
            self.pw[0][k] = p * m * m;
            self.pw[1][k] = p * (1.0 - m) * (1.0 - m);
        }
        let n2 = (self.n as f32 * 0.5).powi(2);
        for which in 0..2 {
            self.map.bands_from_bins(&self.pw[which], &mut self.bands);
            for b in self.bands.iter_mut() {
                *b = 10.0 * (*b / n2 + 1e-20).log10();
            }
            let out = if which == 0 { &mut self.focus_spectrum } else { &mut self.residual_spectrum };
            to_display(&self.map, &self.bands, out);
        }
    }

    fn frame(&mut self, mode: &SeparatorMode, spec: &mut [Vec<Complex32>]) {
        match *mode {
            SeparatorMode::Rebalance { focus, gain } => {
                self.engine.step(spec);
                let g = db_to_gain(gain) - 1.0;
                let m = &self.engine.masks[focus.index()];
                for ch in spec.iter_mut().take(2) {
                    for (c, mk) in ch.iter_mut().zip(m) {
                        *c *= 1.0 + g * mk;
                    }
                }
                self.display(spec, Some(focus.index()));
            }
            SeparatorMode::SourceEq(stems) => {
                self.engine.step(spec);
                let any_solo = stems.iter().any(|s| s.solo);
                let bins = spec[0].len();
                for k in 0..bins {
                    let mut g = 0.0f32;
                    for (s, st) in stems.iter().enumerate() {
                        if any_solo && !st.solo {
                            continue;
                        }
                        let resp = if st.on { self.responses[s][k] } else { 1.0 };
                        g += self.engine.masks[s][k] * resp;
                    }
                    spec[0][k] *= g;
                    spec[1][k] *= g;
                }
                self.display(spec, None);
            }
            SeparatorMode::Split(stem) => {
                // The rest channels carry a copy of the input: only the first pair drives the masks
                self.engine.step(&mut spec[..2]);
                let m = &self.engine.masks[stem.index()];
                let (a, b) = spec.split_at_mut(2);
                for c in 0..2 {
                    for k in 0..a[c].len() {
                        let v = a[c][k];
                        a[c][k] = v * m[k];
                        b[c][k] = v * (1.0 - m[k]);
                    }
                }
            }
        }
    }
}

pub struct Separator {
    sr: f32,
    stft: Stft,
    inner: Inner,
    mode: SeparatorMode,
    designed: Option<[StemSettings; STEMS]>,
}

impl Separator {
    pub fn new(sample_rate: f32) -> Self {
        let n = Stft::size_for(2048, sample_rate);
        let bins = n / 2 + 1;
        let bin_hz = sample_rate / n as f32;
        let map = BandMap::new(bins, bin_hz, 20.0, 20_000.0, 12.0);
        let nb = map.len();
        Self {
            sr: sample_rate,
            stft: Stft::new(n, 4),
            inner: Inner {
                engine: MaskEngine::new(bins, bin_hz),
                responses: std::array::from_fn(|_| vec![1.0; bins]),
                map,
                pw: [vec![0.0; bins], vec![0.0; bins]],
                bands: vec![0.0; nb],
                n,
                focus_spectrum: [-120.0; DISPLAY_POINTS],
                residual_spectrum: [-120.0; DISPLAY_POINTS],
            },
            mode: SeparatorMode::Rebalance { focus: Stem::Vocals, gain: 0.0 },
            designed: None,
        }
    }

    pub fn latency(&self) -> usize {
        self.stft.latency() + AHEAD * self.stft.hop()
    }

    pub fn reset(&mut self) {
        self.stft.reset();
        self.inner.engine.reset();
    }

    /// Display spectra (dB): the focused source and the rest (Rebalance) or the whole output.
    pub fn focus_spectrum(&self) -> &[f32; DISPLAY_POINTS] {
        &self.inner.focus_spectrum
    }

    pub fn residual_spectrum(&self) -> &[f32; DISPLAY_POINTS] {
        &self.inner.residual_spectrum
    }

    /// Designing a Source EQ response allocates nothing but takes a while: call it when the
    /// settings change.
    pub fn set(&mut self, mode: &SeparatorMode) {
        if let SeparatorMode::SourceEq(stems) = mode {
            if self.designed != Some(*stems) {
                let bin_hz = self.sr as f64 / self.stft.n() as f64;
                let mut sos = Sos::identity();
                for (s, resp) in stems.iter().zip(self.inner.responses.iter_mut()) {
                    for (k, v) in resp.iter_mut().enumerate() {
                        *v = stem_response(s, self.sr as f64, (k as f64 * bin_hz).max(1.0), &mut sos) as f32;
                    }
                }
                self.designed = Some(*stems);
            }
        }
        self.mode = *mode;
    }

    /// Rebalance or Source EQ, in place.
    pub fn process(&mut self, l: &mut [f32], r: &mut [f32]) {
        let n = l.len().min(MAX_BLOCK);
        let mode = self.mode;
        let inner = &mut self.inner;
        let mut io: [&mut [f32]; 2] = [&mut l[..n], &mut r[..n]];
        self.stft.process(&mut io, |spec| inner.frame(&mode, spec));
    }

    /// Splits the block: `l`/`r` become the chosen source, `rest_l`/`rest_r` everything else
    /// (both delayed by [`Separator::latency`]).
    pub fn process_split(&mut self, l: &mut [f32], r: &mut [f32], rest_l: &mut [f32], rest_r: &mut [f32]) {
        let n = l.len().min(MAX_BLOCK);
        rest_l[..n].copy_from_slice(&l[..n]);
        rest_r[..n].copy_from_slice(&r[..n]);
        let mode = self.mode;
        let inner = &mut self.inner;
        let mut io: [&mut [f32]; 4] = [&mut l[..n], &mut r[..n], &mut rest_l[..n], &mut rest_r[..n]];
        self.stft.process(&mut io, |spec| inner.frame(&mode, spec));
    }
}
#[cfg(test)]
mod tests {
    use super::*;

    fn run(sep: &mut Separator, l: &mut [f32], r: &mut [f32]) {
        for k in 0..l.len() / MAX_BLOCK {
            let rg = k * MAX_BLOCK..(k + 1) * MAX_BLOCK;
            sep.process(&mut l[rg.clone()], &mut r[rg]);
        }
    }

    fn mix(i: usize, sr: f32) -> (f32, f32, f32, f32) {
        let t = i as f32 / sr;
        // Bass: steady 55 Hz; vocal: centered steady 440 Hz with harmonics; drums: clicks
        let bass = 0.3 * (std::f32::consts::TAU * 55.0 * t).sin();
        let vox = 0.2 * ((std::f32::consts::TAU * 440.0 * t).sin() + 0.5 * (std::f32::consts::TAU * 880.0 * t).sin());
        let click = if i % 12_000 < 30 { 0.8 * (1.0 - (i % 12_000) as f32 / 30.0) } else { 0.0 };
        (bass, vox, click, 0.0)
    }

    #[test]
    fn untouched_stems_pass_the_mix() {
        let sr = 48_000.0;
        let mut sep = Separator::new(sr);
        sep.set(&SeparatorMode::SourceEq([StemSettings::default(); 4]));
        let total = 48_000;
        let x: Vec<f32> = (0..total).map(|i| { let (b, v, d, _) = mix(i, sr); b + v + d }).collect();
        let (mut l, mut r) = (x.clone(), x.clone());
        run(&mut sep, &mut l, &mut r);
        let lat = sep.latency();
        let err = (lat + 2000..total - 256).map(|i| (l[i] - x[i - lat]).abs()).fold(0.0f32, f32::max);
        assert!(err < 1e-3, "{err}");
    }

    #[test]
    fn rebalance_moves_the_right_source() {
        let sr = 48_000.0;
        let level = |stem: Stem, probe: f32| {
            let mut sep = Separator::new(sr);
            sep.set(&SeparatorMode::Rebalance { focus: stem, gain: -12.0 });
            let total = 48_000 * 2;
            let x: Vec<f32> = (0..total).map(|i| { let (b, v, d, _) = mix(i, sr); b + v + d }).collect();
            let (mut l, mut r) = (x.clone(), x.clone());
            run(&mut sep, &mut l, &mut r);
            // Correlate with the probe frequency
            let seg = &l[48_000..96_000 - 256];
            let (mut c, mut s) = (0.0f64, 0.0f64);
            for (j, v) in seg.iter().enumerate() {
                let ph = std::f64::consts::TAU * probe as f64 * j as f64 / sr as f64;
                c += *v as f64 * ph.cos();
                s += *v as f64 * ph.sin();
            }
            2.0 * (c * c + s * s).sqrt() / seg.len() as f64
        };
        // Turning the bass down lowers 55 Hz much more than 440 Hz, and vice versa for vocals
        let bass_55 = level(Stem::Bass, 55.0);
        let bass_440 = level(Stem::Bass, 440.0);
        let vox_55 = level(Stem::Vocals, 55.0);
        let vox_440 = level(Stem::Vocals, 440.0);
        assert!(bass_55 < 0.15 && bass_440 > 0.15, "bass: 55 {bass_55}, 440 {bass_440}");
        assert!(vox_440 < 0.12 && vox_55 > 0.25, "vocals: 55 {vox_55}, 440 {vox_440}");
    }

    const SR: f32 = 48_000.0;
    const TOTAL: usize = 48_000 * 4;
    /// The measured stretch: two seconds after a second of warm-up.
    const FROM: usize = 48_000;
    const LEN: usize = 96_000;

    fn tau(f: f32, i: usize) -> f32 {
        std::f32::consts::TAU * f * i as f32 / SR
    }

    fn noise(i: usize) -> f32 {
        let x = (i as u32).wrapping_mul(2_654_435_761) ^ 0x5bd1_e995;
        let x = x.wrapping_mul(0x2c1b_3c6d) ^ (x >> 15);
        (x >> 8) as f32 / (1u32 << 23) as f32 - 1.0
    }

    /// A kick every half second: a 150 → 55 Hz sweep with a short click on top.
    fn kick(i: usize) -> f32 {
        let t = (i % 24_000) as f32 / SR;
        let phase = std::f32::consts::TAU * (55.0 * t + 95.0 * 0.03 * (1.0 - (-t / 0.03).exp()));
        let click = if t < 0.004 { 0.4 * (-t / 0.001).exp() * noise(i) } else { 0.0 };
        0.8 * (-t / 0.18).exp() * phase.sin() + click
    }

    /// Bass notes every quarter second, eight harmonics of 55 Hz.
    fn bass_notes(i: usize) -> f32 {
        let t = (i % 12_000) as f32 / SR;
        let env = (t / 0.005).min(1.0) * (-t / 0.3).exp();
        env * (1..=8).map(|h| 0.3 / h as f32 * tau(55.0 * h as f32, i).sin()).sum::<f32>()
    }

    /// A centered voice-like tone: ten harmonics of 220 Hz.
    fn voice(i: usize) -> f32 {
        (1..=10).map(|h| 0.2 / h as f32 * tau(220.0 * h as f32, i).sin()).sum()
    }

    /// Rebalances a mono signal; returns the output aligned to the input.
    fn rebalanced(stem: Stem, gain: f32, x: &[f32]) -> Vec<f32> {
        let mut sep = Separator::new(SR);
        sep.set(&SeparatorMode::Rebalance { focus: stem, gain });
        let (mut l, mut r) = (x.to_vec(), x.to_vec());
        run(&mut sep, &mut l, &mut r);
        l[sep.latency()..].to_vec()
    }

    fn tone(x: &[f32], f: f32) -> f64 {
        let seg = &x[FROM..FROM + LEN];
        let (mut c, mut s) = (0.0f64, 0.0f64);
        for (j, v) in seg.iter().enumerate() {
            let ph = std::f64::consts::TAU * f as f64 * (FROM + j) as f64 / SR as f64;
            c += *v as f64 * ph.cos();
            s += *v as f64 * ph.sin();
        }
        2.0 * (c * c + s * s).sqrt() / LEN as f64
    }

    fn rms(x: &[f32]) -> f64 {
        (x[FROM..FROM + LEN].iter().map(|v| (*v as f64).powi(2)).sum::<f64>() / LEN as f64).sqrt()
    }

    #[test]
    fn a_kick_belongs_to_the_drums() {
        let x: Vec<f32> = (0..TOTAL).map(kick).collect();
        let drums = rms(&rebalanced(Stem::Drums, -12.0, &x)) / rms(&x);
        let bass = rms(&rebalanced(Stem::Bass, -12.0, &x)) / rms(&x);
        eprintln!("kick: drums -12 → {drums:.3}, bass -12 → {bass:.3}");
        assert!(drums < 0.6 && bass > 0.65, "drums {drums}, bass {bass}");
    }

    #[test]
    fn the_bass_keeps_its_harmonics_and_its_notes_are_not_kicks() {
        let x: Vec<f32> = (0..TOTAL).map(bass_notes).collect();
        let down = rebalanced(Stem::Bass, -12.0, &x);
        let (h1, h6) = (tone(&down, 55.0) / tone(&x, 55.0), tone(&down, 330.0) / tone(&x, 330.0));
        let drums = rms(&rebalanced(Stem::Drums, -12.0, &x)) / rms(&x);
        eprintln!("bass notes: bass -12 → 55 Hz {h1:.3}, 330 Hz {h6:.3}; drums -12 → {drums:.3}");
        assert!(h1 < 0.4 && h6 < 0.55 && drums > 0.8, "55 {h1}, 330 {h6}, drums {drums}");
    }

    /// `cargo test --release -p nucleon_dsp separation_cost -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn separation_cost() {
        let x: Vec<f32> = (0..TOTAL).map(|i| kick(i) + bass_notes(i) + voice(i) + 0.05 * noise(i)).collect();
        let mut sep = Separator::new(SR);
        sep.set(&SeparatorMode::Rebalance { focus: Stem::Vocals, gain: -6.0 });
        let (mut l, mut r) = (x.clone(), x.clone());
        let t = std::time::Instant::now();
        run(&mut sep, &mut l, &mut r);
        let secs = t.elapsed().as_secs_f64();
        eprintln!("separation: {:.1} ms per second of stereo audio ({:.2} % of one core)", secs * 1000.0 / 4.0, secs / 4.0 * 100.0);
    }

    #[test]
    fn snares_and_hats_stay_drums_even_over_a_voice() {
        let hits = |i: usize| {
            let t = (i % 12_000) as f32 / SR;
            let th = ((i + 6000) % 12_000) as f32 / SR;
            let snare = 0.5 * noise(i) * (-t / 0.05).exp() + 0.4 * tau(180.0, i).sin() * (-t / 0.08).exp();
            let hat = 0.25 * (noise(i + 7) - noise(i + 8)) * (-th / 0.02).exp();
            snare + hat
        };
        let x: Vec<f32> = (0..TOTAL).map(hits).collect();
        let alone = rms(&rebalanced(Stem::Drums, -12.0, &x)) / rms(&x);
        let mixed: Vec<f32> = (0..TOTAL).map(|i| hits(i) + voice(i)).collect();
        let down = rebalanced(Stem::Drums, -12.0, &mixed);
        // What is left of the hits: the output minus the (mostly untouched) voice
        let rest: Vec<f32> = (0..TOTAL - 4096).map(|i| down[i] - voice(i)).collect();
        let over_voice = rms(&rest) / rms(&x);
        eprintln!("snare + hats: drums -12 → {alone:.3}, over a voice {over_voice:.3}");
        assert!(alone < 0.45 && over_voice < 0.6, "alone {alone}, over a voice {over_voice}");
    }

    #[test]
    fn the_voice_takes_its_partials_not_their_neighbours() {
        let x: Vec<f32> = (0..TOTAL).map(|i| voice(i) + 0.1 * tau(1234.0, i).sin()).collect();
        let down = rebalanced(Stem::Vocals, -12.0, &x);
        let (h3, pad) = (tone(&down, 660.0) / tone(&x, 660.0), tone(&down, 1234.0) / tone(&x, 1234.0));
        eprintln!("voice + pad: vocals -12 → 660 Hz {h3:.3}, 1234 Hz pad {pad:.3}");
        assert!(h3 < 0.45 && pad > 0.7, "660 {h3}, pad {pad}");
    }
}
