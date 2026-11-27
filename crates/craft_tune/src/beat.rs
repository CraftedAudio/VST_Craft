//! The tempo of a mix, from 60 to 240 BPM.
//!
//! Short frames (about 93 ms, a new one every 11.6 ms) give an onset envelope: how much the
//! log spectrum rose since the previous frame, summed over the band. Its local average is taken
//! off, so only the onsets remain. The envelope's autocorrelation then shows the beat: each
//! candidate tempo is scored by the autocorrelation at one to eight beats (a steady beat
//! repeats at all of them, while a tempo 3:2 off the real one lines up with only some), with a
//! gentle preference for tempos near 120 BPM. Half and double tempos repeat as well or better
//! (bars repeat more exactly than beats), so of a tempo's octave family that repeats clearly,
//! the one nearest the middle of 80 to 160 BPM is taken. Listen mode steadies what it shows
//! with [`TempoLock`].

use realfft::{RealFftPlanner, RealToComplex};
use std::sync::Arc;

const FRAME: usize = 1024;
/// A tempo is scored by how strongly the onsets repeat after each of this many beats.
const BEATS_SCORED: usize = 8;
const HOP: usize = 128;
/// The tempo range reported (BPM).
pub const MIN_BPM: f32 = 60.0;
pub const MAX_BPM: f32 = 240.0;
/// At most this much envelope is kept (seconds); older onsets are dropped.
const MAX_ENVELOPE_S: f32 = 600.0;
/// Frames quieter than this (RMS) count as silence.
const SILENCE_RMS: f32 = 3e-4;
/// The onset envelope sums the rise in these bands (Hz) equally.
const BAND_EDGES: [f32; 7] = [0.0, 150.0, 300.0, 600.0, 1200.0, 2400.0, 4800.0];

pub struct TempoAnalyzer {
    rate: f32,
    fft: Arc<dyn RealToComplex<f32>>,
    window: Vec<f32>,
    ring: Vec<f32>,
    write: usize,
    filled: usize,
    since_hop: usize,
    frame: Vec<f32>,
    spectrum: Vec<realfft::num_complex::Complex<f32>>,
    scratch: Vec<realfft::num_complex::Complex<f32>>,
    previous: Vec<f32>,
    /// The onset envelope, one value per hop.
    envelope: Vec<f32>,
    heard_s: f32,
    lock: TempoLock,
}

impl TempoAnalyzer {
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
            previous: vec![0.0; FRAME / 2 + 1],
            spectrum,
            scratch,
            envelope: Vec::new(),
            heard_s: 0.0,
            lock: TempoLock::default(),
        }
    }

    pub fn reset(&mut self) {
        self.ring.iter_mut().for_each(|x| *x = 0.0);
        self.previous.iter_mut().for_each(|x| *x = 0.0);
        self.write = 0;
        self.filled = 0;
        self.since_hop = 0;
        self.envelope.clear();
        self.heard_s = 0.0;
        self.lock.reset();
    }

    /// Envelope values per second.
    fn frame_rate(&self) -> f32 {
        self.rate / HOP as f32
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
            if self.since_hop >= HOP && self.filled == FRAME {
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
        let silent = (energy / FRAME as f32).sqrt() < SILENCE_RMS;
        let mut flux = 0.0f32;
        if self.fft.process_with_scratch(&mut self.frame, &mut self.spectrum, &mut self.scratch).is_ok() {
            let scale = 2.0 / FRAME as f32;
            let bin_hz = self.rate / FRAME as f32;
            // The rise in each band, averaged over its bins: a kick's narrow low band counts as
            // much as the hats' broad noise
            let mut band = 0;
            let (mut sum, mut bins) = (0.0f32, 0usize);
            for (k, (prev, c)) in self.previous.iter_mut().zip(&self.spectrum).enumerate() {
                let hz = k as f32 * bin_hz;
                while band + 1 < BAND_EDGES.len() && hz >= BAND_EDGES[band + 1] {
                    if bins > 0 {
                        flux += sum / bins as f32;
                    }
                    band += 1;
                    sum = 0.0;
                    bins = 0;
                }
                let level = (1.0 + 1000.0 * c.norm() * scale).ln();
                sum += (level - *prev).max(0.0);
                bins += 1;
                *prev = level;
            }
            if bins > 0 {
                flux += sum / bins as f32;
            }
        }
        if !silent {
            self.heard_s += HOP as f32 / self.rate;
        }
        self.envelope.push(if silent { 0.0 } else { flux });
        let max_len = (MAX_ENVELOPE_S * self.frame_rate()) as usize;
        if self.envelope.len() > max_len + max_len / 4 {
            self.envelope.drain(..self.envelope.len() - max_len);
        }
    }

    /// The tempo heard (BPM), or None until there's enough rhythm to go on.
    pub fn result(&self) -> Option<f32> {
        estimate(&self.envelope, self.frame_rate())
    }

    /// The tempo to show while listening, worked out again from all that's been heard: it holds
    /// through weak passages and changes only when a different tempo is clearly stronger for a
    /// couple of seconds (call it about twice a second).
    pub fn update(&mut self) -> Option<f32> {
        let fr = self.frame_rate();
        let Some((onsets, ac)) = onset_autocorrelation(&self.envelope, fr) else {
            return self.lock.update(None, 0.0);
        };
        let e = best_tempo(&onsets, &ac, fr);
        let now = (e.strength >= min_strength(self.envelope.len() as f32 / fr)).then_some(e);
        let shown_strength = self.lock.shown().map_or(0.0, |b| strength(&ac, fr, b));
        self.lock.update(now, shown_strength)
    }
}

/// The autocorrelation of an envelope's onsets, as a fraction of lag 0 (lags in envelope
/// values, up to four beats of the slowest tempo), or None if there are no onsets.
fn onset_autocorrelation(envelope: &[f32], fr: f32) -> Option<(Vec<f32>, Vec<f32>)> {
    let n = envelope.len();
    if (n as f32) < 4.0 * fr {
        return None;
    }
    // Take off the local average (about half a second), keeping only the onsets
    let half = (0.25 * fr) as usize;
    let mut prefix = vec![0.0f64; n + 1];
    for (i, &v) in envelope.iter().enumerate() {
        prefix[i + 1] = prefix[i] + v as f64;
    }
    let mut onsets: Vec<f32> = (0..n)
        .map(|i| {
            let (a, b) = (i.saturating_sub(half), (i + half + 1).min(n));
            let mean = (prefix[b] - prefix[a]) / (b - a) as f64;
            (envelope[i] as f64 - mean).max(0.0) as f32
        })
        .collect();
    // Around zero, so lags that don't line onsets up correlate negatively
    let mean = onsets.iter().sum::<f32>() / n as f32;
    onsets.iter_mut().for_each(|v| *v -= mean);
    let max_lag = ((BEATS_SCORED as f32 * 60.0 / MIN_BPM * fr) as usize + 2).min(n - 1);
    let mut ac = vec![0.0f32; max_lag + 1];
    for (lag, a) in ac.iter_mut().enumerate() {
        let mut s = 0.0f64;
        for i in lag..n {
            s += onsets[i] as f64 * onsets[i - lag] as f64;
        }
        *a = (s / (n - lag) as f64) as f32;
    }
    // Nothing rhythmic: silence or steady sound
    if ac[0] <= 1e-9 {
        return None;
    }
    let zero = ac[0];
    ac.iter_mut().for_each(|a| *a /= zero);
    Some((onsets, ac))
}

/// The autocorrelation of `onsets` at one integer lag.
fn ac_direct(onsets: &[f32], lag: usize) -> f32 {
    if lag >= onsets.len() {
        return 0.0;
    }
    let s: f64 = (lag..onsets.len()).map(|i| onsets[i] as f64 * onsets[i - lag] as f64).sum();
    (s / (onsets.len() - lag) as f64) as f32
}

/// Sharpens a tempo: finds the autocorrelation peak near each of the first beats (up to 16,
/// or half the envelope), and fits the beat length through all of them, so the error of any
/// one peak is divided by the number of beats.
fn refine(onsets: &[f32], fr: f32, bpm: f32) -> f32 {
    let beat = 60.0 / bpm * fr;
    let (mut num, mut den) = (0.0f64, 0.0f64);
    for k in 1..=16 {
        let center = beat * k as f32;
        if center + 4.0 >= onsets.len() as f32 / 2.0 {
            break;
        }
        // The peak within a tenth of a beat of where it should be
        let reach = (0.1 * beat).max(2.0) as i32;
        let c = center.round() as i32;
        let values: Vec<(i32, f32)> = (c - reach - 1..=c + reach + 1).filter(|&l| l > 0).map(|l| (l, ac_direct(onsets, l as usize))).collect();
        let Some(best) = (1..values.len() - 1).max_by(|&a, &b| values[a].1.total_cmp(&values[b].1)) else { continue };
        let (y0, y1, y2) = (values[best - 1].1, values[best].1, values[best + 1].1);
        let d = y0 - 2.0 * y1 + y2;
        let delta = if d < 0.0 { (0.5 * (y0 - y2) / d).clamp(-0.5, 0.5) } else { 0.0 };
        let lag = values[best].0 as f32 + delta;
        num += k as f64 * lag as f64;
        den += (k * k) as f64;
    }
    if den <= 0.0 {
        return bpm;
    }
    let fitted = 60.0 * fr / (num / den) as f32;
    // Keep to the tempo found if the fit wandered off (a weak or irregular beat)
    if (fitted / bpm - 1.0).abs() < 0.02 {
        fitted
    } else {
        bpm
    }
}

/// The autocorrelation at a fractional lag.
fn ac_at(ac: &[f32], lag: f32) -> f32 {
    let i = lag.floor() as usize;
    if i + 1 >= ac.len() {
        return 0.0;
    }
    let f = lag - i as f32;
    ac[i] * (1.0 - f) + ac[i + 1] * f
}

/// How strongly the onsets repeat at a tempo: the mean autocorrelation at one to four beats.
fn strength(ac: &[f32], fr: f32, bpm: f32) -> f32 {
    let beat = 60.0 / bpm * fr;
    (1..=BEATS_SCORED).map(|k| ac_at(ac, beat * k as f32)).sum::<f32>() / BEATS_SCORED as f32
}

/// A tempo's score: its strength, gently preferring tempos near 120 BPM.
fn score(ac: &[f32], fr: f32, bpm: f32) -> f32 {
    let octaves = (bpm / 120.0).log2();
    strength(ac, fr, bpm) * (-0.5 * (octaves / 1.2).powi(2)).exp()
}

/// Half, double and quarter tempos all repeat with the beat, and the slower ones usually
/// repeat more strongly still (bars repeat more exactly than beats), so the strength alone
/// can't tell them apart. Of those that repeat clearly (this much of the strongest one's
/// strength), the one nearest the middle of 80 to 160 BPM is taken.
const OCTAVE_SHARE: f32 = 0.45;
const OCTAVE_CENTER: f32 = 113.0;

/// Takes `bpm` to the member of its octave family (quarter to four times) the tempo is most
/// likely felt at.
fn choose_octave(ac: &[f32], fr: f32, bpm: f32) -> f32 {
    let family: Vec<(f32, f32)> = [0.25f32, 0.5, 1.0, 2.0, 4.0]
        .iter()
        .map(|m| bpm * m)
        .filter(|b| (MIN_BPM - 0.5..=MAX_BPM + 0.5).contains(b))
        .map(|b| (b, strength(ac, fr, b)))
        .collect();
    let strongest = family.iter().map(|f| f.1).fold(f32::MIN, f32::max);
    family
        .iter()
        .filter(|f| f.1 >= OCTAVE_SHARE * strongest)
        .min_by(|a, b| (a.0 / OCTAVE_CENTER).log2().abs().total_cmp(&(b.0 / OCTAVE_CENTER).log2().abs()))
        .map_or(bpm, |f| f.0)
}

/// The strength a tempo needs to be reported, after `seconds` of envelope: noise correlates
/// less and less as more is heard, so a weaker beat can be trusted later on.
pub fn min_strength(seconds: f32) -> f32 {
    0.08 + 0.4 / seconds.max(1.0)
}

/// A tempo found, and how strongly the onsets repeat with it (about 0.1 for a faint beat, up
/// to 0.7 for a steady drum loop).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Estimate {
    pub bpm: f32,
    pub strength: f32,
}

/// The likeliest tempo of an onset envelope sampled at `fr` values per second, however weak.
fn best_tempo(onsets: &[f32], ac: &[f32], fr: f32) -> Estimate {
    // A coarse search, then a fine one around the best
    let mut best = (MIN_BPM, f32::MIN);
    let mut bpm = MIN_BPM;
    while bpm <= MAX_BPM {
        let s = score(ac, fr, bpm);
        if s > best.1 {
            best = (bpm, s);
        }
        bpm += 0.25;
    }
    let mut fine = best;
    let mut b = best.0 - 0.3;
    while b <= best.0 + 0.3 {
        let s = score(ac, fr, b);
        if s > fine.1 {
            fine = (b, s);
        }
        b += 0.01;
    }
    let felt = choose_octave(ac, fr, fine.0);
    let bpm = refine(onsets, fr, felt).clamp(MIN_BPM, MAX_BPM);
    Estimate { bpm, strength: strength(ac, fr, bpm) }
}

/// The tempo of an onset envelope sampled at `fr` values per second, if the onsets repeat
/// with it clearly enough (see [`min_strength`]).
pub fn estimate(envelope: &[f32], fr: f32) -> Option<f32> {
    let (onsets, ac) = onset_autocorrelation(envelope, fr)?;
    let e = best_tempo(&onsets, &ac, fr);
    (e.strength >= min_strength(envelope.len() as f32 / fr)).then_some(e.bpm)
}

/// Two tempos are the same if they're within this fraction of each other.
const SAME_TEMPO: f32 = 0.015;
/// A different tempo replaces the one shown only once it has been the better one this many
/// updates running...
const SWITCH_AFTER: u32 = 4;
/// ...by this much strength.
const SWITCH_MARGIN: f32 = 1.1;

fn same_tempo(a: f32, b: f32) -> bool {
    (a / b - 1.0).abs() < SAME_TEMPO
}

/// Steadies the tempo shown while listening: once found, it stays through weak passages, and a
/// different one takes over only after being clearly stronger for a few updates in a row.
#[derive(Clone, Debug, Default)]
pub struct TempoLock {
    shown: Option<f32>,
    challenger: Option<(f32, u32)>,
}

impl TempoLock {
    pub fn reset(&mut self) {
        *self = Self::default();
    }

    pub fn shown(&self) -> Option<f32> {
        self.shown
    }

    /// Takes the latest estimate (None if there was none) and the strength the tempo shown has
    /// now; returns the tempo to show.
    pub fn update(&mut self, now: Option<Estimate>, shown_strength: f32) -> Option<f32> {
        let Some(e) = now else {
            self.challenger = None;
            return self.shown;
        };
        match self.shown {
            None => self.shown = Some(e.bpm),
            Some(s) if same_tempo(s, e.bpm) => {
                // The same tempo, measured a little more exactly
                self.shown = Some(e.bpm);
                self.challenger = None;
            }
            Some(_) => {
                if e.strength < SWITCH_MARGIN * shown_strength {
                    self.challenger = None;
                } else {
                    let count = match self.challenger {
                        Some((c, n)) if same_tempo(c, e.bpm) => n + 1,
                        _ => 1,
                    };
                    self.challenger = Some((e.bpm, count));
                    if count >= SWITCH_AFTER {
                        self.shown = Some(e.bpm);
                        self.challenger = None;
                    }
                }
            }
        }
        self.shown
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::songkey::ANALYSIS_RATE;
    use std::f32::consts::TAU;

    /// A drum pattern: kick on 1 and 3, snare on 2 and 4, closed hats on eighths.
    fn drums(bpm: f32, seconds: f32, rate: f32) -> Vec<f32> {
        let n = (seconds * rate) as usize;
        let mut out = vec![0.0f32; n];
        let beat = 60.0 / bpm;
        let mut seed = 12345u32;
        let mut noise = move || {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (seed >> 8) as f32 / (1u32 << 24) as f32 * 2.0 - 1.0
        };
        let mut eighth = 0usize;
        loop {
            let t0 = eighth as f32 * beat / 2.0;
            let start = (t0 * rate) as usize;
            if start >= n {
                break;
            }
            let on_beat = eighth.is_multiple_of(2);
            let beat_no = eighth / 2 % 4;
            for i in 0..((0.25 * rate) as usize).min(n - start) {
                let t = i as f32 / rate;
                let mut v = 0.15 * noise() * (-t * 60.0).exp();
                if on_beat && (beat_no == 0 || beat_no == 2) {
                    v += 0.8 * (TAU * (50.0 + 80.0 * (-t * 30.0).exp()) * t).sin() * (-t * 12.0).exp();
                }
                if on_beat && (beat_no == 1 || beat_no == 3) {
                    v += 0.5 * noise() * (-t * 18.0).exp() + 0.3 * (TAU * 190.0 * t).sin() * (-t * 20.0).exp();
                }
                out[start + i] += v;
            }
            eighth += 1;
        }
        out
    }

    fn tempo_of(audio: &[f32]) -> Option<f32> {
        let mut t = TempoAnalyzer::new(ANALYSIS_RATE);
        t.push(audio);
        t.result()
    }

    #[test]
    fn steady_drum_patterns_give_their_tempo() {
        for bpm in [90.0, 104.0, 120.0, 128.0, 140.0] {
            let found = tempo_of(&drums(bpm, 20.0, ANALYSIS_RATE)).expect("a tempo");
            assert!((found - bpm).abs() < 0.25, "{bpm} BPM: found {found}");
        }
        // Slow and fast songs may read as double or half time (the editor's x2 and /2 are there
        // for that), but the tempo is still exact
        for bpm in [72.0, 165.0, 180.0] {
            let found = tempo_of(&drums(bpm, 20.0, ANALYSIS_RATE)).expect("a tempo");
            assert!([0.5, 1.0, 2.0].iter().any(|m| (found - bpm * m).abs() < 0.3 * m), "{bpm} BPM: found {found}");
        }
    }

    #[test]
    fn tempos_up_to_150_are_not_taken_for_half_time() {
        // A crash on every bar's downbeat makes the bar repeat more strongly than the beat,
        // which once had 121 BPM read as 60.5
        for bpm in [121.0f32, 132.0, 140.0, 150.0] {
            let rate = ANALYSIS_RATE;
            let mut audio = drums(bpm, 20.0, rate);
            let bar = 4.0 * 60.0 / bpm;
            let mut seed = 777u32;
            let mut t0 = 0.0;
            while ((t0 * rate) as usize) < audio.len() {
                let start = (t0 * rate) as usize;
                for i in 0..((0.6 * rate) as usize).min(audio.len() - start) {
                    seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                    let n = (seed >> 8) as f32 / (1u32 << 24) as f32 * 2.0 - 1.0;
                    audio[start + i] += 0.6 * n * (-(i as f32 / rate) * 5.0).exp();
                }
                t0 += bar;
            }
            let found = tempo_of(&audio).expect("a tempo");
            assert!((found - bpm).abs() < 0.3, "{bpm} BPM: found {found}");
        }
    }

    #[test]
    fn the_tempo_shown_holds_through_silence() {
        let mut t = TempoAnalyzer::new(ANALYSIS_RATE);
        let beat = drums(128.0, 12.0, ANALYSIS_RATE);
        let mut shown = None;
        for chunk in beat.chunks((0.5 * ANALYSIS_RATE) as usize) {
            t.push(chunk);
            shown = t.update();
        }
        assert!(shown.is_some_and(|b| (b - 128.0).abs() < 0.3), "{shown:?}");
        let quiet = vec![0.0f32; (0.5 * ANALYSIS_RATE) as usize];
        for _ in 0..30 {
            t.push(&quiet);
            assert_eq!(t.update().map(|b| b.round()), Some(128.0));
        }
    }

    #[test]
    fn a_different_tempo_takes_over_only_when_clearly_stronger_for_a_while() {
        let mut lock = TempoLock::default();
        let e = |bpm, strength| Some(Estimate { bpm, strength });
        assert_eq!(lock.update(e(120.0, 0.3), 0.3), Some(120.0));
        // Nothing found for a moment, or the same tempo measured again: no change
        assert_eq!(lock.update(None, 0.0), Some(120.0));
        assert_eq!(lock.update(e(120.4, 0.3), 0.3), Some(120.4));
        // A rival that's only as strong never takes over
        for _ in 0..10 {
            assert_eq!(lock.update(e(80.0, 0.31), 0.3), Some(120.4));
        }
        // A clearly stronger one does, after a few updates in a row
        for _ in 0..SWITCH_AFTER - 1 {
            assert_eq!(lock.update(e(80.0, 0.4), 0.3), Some(120.4));
        }
        assert_eq!(lock.update(e(80.0, 0.4), 0.3), Some(80.0));
    }

    #[test]
    fn fractional_tempos_are_measured_to_a_fraction() {
        let found = tempo_of(&drums(97.5, 25.0, ANALYSIS_RATE)).expect("a tempo");
        assert!((found - 97.5).abs() < 0.3, "found {found}");
    }

    #[test]
    fn silence_and_steady_tones_give_no_tempo() {
        assert_eq!(tempo_of(&vec![0.0; (20.0 * ANALYSIS_RATE) as usize]), None);
        let tone: Vec<f32> = (0..(20.0 * ANALYSIS_RATE) as usize).map(|i| 0.3 * (TAU * 220.0 * i as f32 / ANALYSIS_RATE).sin()).collect();
        assert_eq!(tempo_of(&tone), None);
    }

    /// Tempo research on real audio dumped by keysense's `dump_for_tempo_research`: replays
    /// each file as Listen mode does (a result every half second from 8 s to 30 s), from the
    /// start and from a minute in, writing `report.txt` in `KS_DUMP_DIR`.
    #[test]
    #[ignore]
    fn research_on_dumped_audio() {
        use std::fmt::Write;
        let dir = std::path::PathBuf::from(std::env::var("KS_DUMP_DIR").unwrap());
        let mut names: Vec<_> = std::fs::read_dir(&dir).unwrap().filter_map(|e| e.ok()).map(|e| e.path()).filter(|p| p.extension().is_some_and(|e| e == "f32")).collect();
        names.sort();
        let mut report = String::new();
        for path in names {
            let bytes = std::fs::read(&path).unwrap();
            let values: Vec<f32> = bytes.as_chunks::<4>().0.iter().map(|c| f32::from_le_bytes(*c)).collect();
            let (rate, audio) = (values[0], &values[1..]);
            let _ = writeln!(report, "== {} ({:.0} s)", path.file_name().unwrap().to_string_lossy(), audio.len() as f32 / rate);
            for start_s in [0.0f32, 60.0] {
                let start = (start_s * rate) as usize;
                if start + (30.0 * rate) as usize > audio.len() {
                    continue;
                }
                let mut t = TempoAnalyzer::new(rate);
                let step = (0.5 * rate) as usize;
                let mut line = format!("  from {start_s:>3} s:");
                let mut at = start;
                while at < start + (30.0 * rate) as usize {
                    t.push(&audio[at..at + step]);
                    at += step;
                    if t.heard_s() >= 6.0 {
                        match t.update() {
                            Some(b) => {
                                let _ = write!(line, " {b:.1}");
                            }
                            None => line.push_str(" --"),
                        }
                    }
                }
                let _ = writeln!(report, "{line}");
            }
            let mut whole = TempoAnalyzer::new(rate);
            whole.push(audio);
            let base = whole.result();
            let _ = writeln!(report, "  whole: {base:?}");
            // The strength of the tempos related to the one found, over 30 s windows
            for start_s in [0.0f32, 30.0, 60.0, 90.0] {
                let start = (start_s * rate) as usize;
                if start + (30.0 * rate) as usize > audio.len() {
                    continue;
                }
                let mut t = TempoAnalyzer::new(rate);
                t.push(&audio[start..start + (30.0 * rate) as usize]);
                let fr = t.frame_rate();
                if let (Some(b), Some((_, ac))) = (t.result(), onset_autocorrelation(&t.envelope, fr)) {
                    let mut line = format!("  {start_s:>3}+30 s: {b:.1}");
                    for m in [0.5f32, 2.0 / 3.0, 1.0, 1.5, 2.0] {
                        let _ = write!(line, "  x{m:.2}={:.1}: s {:.3}", b * m, strength(&ac, fr, b * m));
                    }
                    let _ = writeln!(report, "{line}");
                }
            }
            // Sped up by known factors (resampled from a minute in): the tempo should scale
            if let Some(base) = base.filter(|_| audio.len() as f32 > 100.0 * rate) {
                let mut line = String::from("  sped up:");
                for f in [1.05f32, 1.1, 1.2, 1.25, 1.3, 1.4] {
                    let src = &audio[(60.0 * rate) as usize..];
                    let n = ((30.0 * rate) as usize).min(((src.len() - 2) as f32 / f) as usize);
                    let fast: Vec<f32> = (0..n).map(|i| {
                        let p = i as f32 * f;
                        let j = p as usize;
                        src[j] + (src[j + 1] - src[j]) * (p - j as f32)
                    }).collect();
                    let mut t = TempoAnalyzer::new(rate);
                    t.push(&fast);
                    match t.result() {
                        Some(b) => {
                            let _ = write!(line, " x{f}: {b:.1} (want {:.1})", base * f);
                        }
                        None => {
                            let _ = write!(line, " x{f}: --");
                        }
                    }
                }
                let _ = writeln!(report, "{line}");
            }
        }
        std::fs::write(dir.join("report.txt"), report).unwrap();
    }

    #[test]
    fn too_little_audio_gives_no_tempo_yet() {
        assert_eq!(tempo_of(&drums(120.0, 2.0, ANALYSIS_RATE)), None);
    }

    #[test]
    fn a_full_mix_gives_both_its_key_and_its_tempo() {
        // Drums at 112 BPM over a ii - V - I - vi progression in B-flat major, a chord a bar
        let bpm = 112.0;
        let bar = 4.0 * 60.0 / bpm;
        let r = 58;
        let chords: [&[i32]; 4] = [&[r + 2, r + 5, r + 9], &[r + 7, r + 11, r + 14], &[r, r + 4, r + 7], &[r + 9, r + 12, r + 16]];
        let music = crate::songkey::tests::progression(&chords, bar, 3, 441.0, ANALYSIS_RATE);
        let beat = drums(bpm, music.len() as f32 / ANALYSIS_RATE, ANALYSIS_RATE);
        let mix: Vec<f32> = music.iter().zip(&beat).map(|(m, d)| m + 0.6 * d).collect();

        let found = tempo_of(&mix).expect("a tempo");
        assert!((found - bpm).abs() < 0.3, "found {found}");
        let mut k = crate::songkey::KeyAnalyzer::new(ANALYSIS_RATE);
        k.push(&mix);
        let key = k.result().expect("a key");
        assert_eq!((key.root, key.minor), (10, false), "{key:?}");
        assert!((key.a4 - 441.0).abs() < 1.0, "A4 {}", key.a4);
    }
}
