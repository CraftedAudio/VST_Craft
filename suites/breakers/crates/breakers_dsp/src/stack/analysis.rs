//! Take analysis: one frame every 5 ms with the level, the pitch, a mel spectrum and whether the
//! voice is active. Frame `k` is centered on sample `k * hop`.

use super::hop_for;
use craft_dsp::pitch::Yin;
use realfft::num_complex::Complex32;
use realfft::RealFftPlanner;

/// Mel bands from [`MEL_LOW`] to [`MEL_HIGH`].
pub const MEL_BANDS: usize = 24;
const MEL_LOW: f32 = 80.0;
const MEL_HIGH: f32 = 8000.0;
/// The log power of an empty band.
const FLOOR_LOG: f32 = -10.0;
/// Frames quieter than this are treated as silence without further analysis.
const SILENCE_DB: f32 = -80.0;

/// The pitch range searched (Hz).
pub const MIN_F0: f32 = 70.0;
pub const MAX_F0: f32 = 1000.0;

#[derive(Debug, Clone, Default)]
pub struct Features {
    pub sample_rate: f32,
    pub hop: usize,
    /// RMS level over 10 ms, dBFS.
    pub level_db: Vec<f32>,
    /// Fundamental frequency in Hz, 0 when unvoiced.
    pub f0: Vec<f32>,
    /// log10 power in each mel band.
    pub mel: Vec<[f32; MEL_BANDS]>,
    /// Voice (or any wanted sound) present.
    pub active: Vec<bool>,
    /// The take's noise floor (the level of its quietest frames), dBFS.
    pub floor_db: f32,
}

impl Features {
    pub fn frames(&self) -> usize {
        self.level_db.len()
    }

    /// Analyzes a take. `audio[0]` is at frame 0.
    pub fn analyze(audio: &[f32], sample_rate: f32) -> Self {
        let hop = hop_for(sample_rate);
        let frames = audio.len().div_ceil(hop) + 1;
        let sample = |i: i64| if i >= 0 && (i as usize) < audio.len() { audio[i as usize] } else { 0.0 };

        // Level over 10 ms (two hops) centered on the frame
        let mut level_db = Vec::with_capacity(frames);
        for k in 0..frames {
            let c = (k * hop) as i64;
            let n = 2 * hop as i64;
            let sum: f32 = (c - hop as i64..c + hop as i64).map(|i| sample(i) * sample(i)).sum();
            level_db.push(10.0 * (sum / n as f32 + 1e-12).log10());
        }

        // Mel spectrum: a Hann window of about 21 ms
        let n_fft = ((sample_rate * 0.0213) as usize).next_power_of_two().max(256);
        let mut planner = RealFftPlanner::<f32>::new();
        let fft = planner.plan_fft_forward(n_fft);
        let mut input = fft.make_input_vec();
        let mut spectrum = fft.make_output_vec();
        let mut scratch = fft.make_scratch_vec();
        let window: Vec<f32> = (0..n_fft).map(|i| 0.5 - 0.5 * (std::f32::consts::TAU * i as f32 / n_fft as f32).cos()).collect();
        let filters = mel_filters(n_fft, sample_rate);
        let mut mel = Vec::with_capacity(frames);
        for (k, level) in level_db.iter().enumerate() {
            if *level < SILENCE_DB {
                mel.push([FLOOR_LOG; MEL_BANDS]);
                continue;
            }
            let start = (k * hop) as i64 - n_fft as i64 / 2;
            for (i, v) in input.iter_mut().enumerate() {
                *v = sample(start + i as i64) * window[i];
            }
            let _ = fft.process_with_scratch(&mut input, &mut spectrum, &mut scratch);
            mel.push(apply_filters(&filters, &spectrum));
        }

        // Pitch: YIN detections, each centered half a window before the sample that completed it
        let mut yin = Yin::new(sample_rate, MIN_F0, MAX_F0);
        let half = yin.window() / 2;
        let mut detections: Vec<(usize, f32)> = Vec::with_capacity(audio.len() / yin.hop() + 1);
        for (i, &x) in audio.iter().chain(std::iter::repeat_n(&0.0, half)).enumerate() {
            if let Some(d) = yin.push(x) {
                let center = (i + 1).saturating_sub(half);
                detections.push((center, d.freq.unwrap_or(0.0)));
            }
        }
        let mut f0 = vec![0.0; frames];
        let mut d = 0;
        for (k, value) in f0.iter_mut().enumerate() {
            let t = k * hop;
            while d + 1 < detections.len() && detections[d + 1].0 <= t {
                d += 1;
            }
            // The nearer of the detections either side
            let pick = match (detections.get(d), detections.get(d + 1)) {
                (Some(a), Some(b)) => if t.abs_diff(a.0) <= t.abs_diff(b.0) { a.1 } else { b.1 },
                (Some(a), None) => a.1,
                _ => 0.0,
            };
            if level_db[k] > SILENCE_DB {
                *value = pick;
            }
        }

        let mut features = Self { sample_rate, hop, level_db, f0, mel, active: Vec::new(), floor_db: -120.0 };
        features.find_activity();
        features
    }

    /// Marks the frames where the voice is active: well above the take's noise floor, with short
    /// gaps filled and short blips dropped.
    fn find_activity(&mut self) {
        self.floor_db = percentile(&self.level_db, 0.08, -120.0);
        let threshold = (self.floor_db + 12.0).max(-60.0);
        let mut active: Vec<bool> = self.level_db.iter().map(|l| *l > threshold).collect();
        fill_gaps(&mut active, 12);
        drop_blips(&mut active, 4);
        self.active = active;
    }

    /// Whether the take is noisy enough to need noise reduction before matching (DeNoise Auto).
    pub fn noisy(&self) -> bool {
        let loud = percentile(&self.level_db, 0.9, -120.0);
        self.floor_db > -55.0 || loud - self.floor_db < 35.0
    }

    /// A copy with the steady noise taken out of the mel spectrum (and the activity found again
    /// from what is left). Used on a reference before matching; it never touches audio.
    pub fn denoised(&self) -> Self {
        let mut out = self.clone();
        let quiet = self.floor_db + 3.0;
        let mut noise = [0.0f32; MEL_BANDS];
        let mut count = 0;
        for (m, l) in self.mel.iter().zip(&self.level_db) {
            if *l <= quiet && *l > SILENCE_DB {
                for (n, v) in noise.iter_mut().zip(m) {
                    *n += 10f32.powf(*v);
                }
                count += 1;
            }
        }
        if count == 0 {
            return out;
        }
        noise.iter_mut().for_each(|n| *n /= count as f32);
        for (k, m) in out.mel.iter_mut().enumerate() {
            let mut before = 0.0;
            let mut after = 0.0;
            for (v, n) in m.iter_mut().zip(&noise) {
                let p = 10f32.powf(*v);
                let clean = (p - 2.0 * n).max(0.03 * p);
                before += p;
                after += clean;
                *v = clean.max(1e-10).log10();
            }
            // The level follows the cleaned spectrum, so the activity ignores the noise
            if before > 0.0 {
                let ratio = (after / before).max(1e-6);
                out.level_db[k] = self.level_db[k] + 10.0 * ratio.log10();
            }
        }
        out.find_activity();
        out
    }

    /// Treats frames `from..to` as silence (an ignored stretch of a reference).
    pub fn silence(&mut self, from: usize, to: usize) {
        let to = to.min(self.frames());
        for k in from.min(to)..to {
            self.level_db[k] = -120.0;
            self.f0[k] = 0.0;
            self.mel[k] = [FLOOR_LOG; MEL_BANDS];
            self.active[k] = false;
        }
    }
}

/// The value at fraction `q` of the sorted levels (digital silence counts as -120 dB).
fn percentile(values: &[f32], q: f32, empty: f32) -> f32 {
    let mut v: Vec<f32> = values.iter().map(|l| l.max(-120.0)).collect();
    if v.is_empty() {
        return empty;
    }
    v.sort_by(|a, b| a.total_cmp(b));
    v[((v.len() - 1) as f32 * q) as usize]
}

/// Fills inactive runs shorter than `max` frames that have activity on both sides.
pub fn fill_gaps(active: &mut [bool], max: usize) {
    let mut i = 0;
    while i < active.len() {
        if active[i] {
            i += 1;
            continue;
        }
        let start = i;
        while i < active.len() && !active[i] {
            i += 1;
        }
        if start > 0 && i < active.len() && i - start < max {
            active[start..i].fill(true);
        }
    }
}

/// Clears active runs shorter than `min` frames.
pub fn drop_blips(active: &mut [bool], min: usize) {
    let mut i = 0;
    while i < active.len() {
        if !active[i] {
            i += 1;
            continue;
        }
        let start = i;
        while i < active.len() && active[i] {
            i += 1;
        }
        if i - start < min {
            active[start..i].fill(false);
        }
    }
}

fn hz_to_mel(f: f32) -> f32 {
    2595.0 * (1.0 + f / 700.0).log10()
}

fn mel_to_hz(m: f32) -> f32 {
    700.0 * (10f32.powf(m / 2595.0) - 1.0)
}

/// Triangular mel filters: (first bin, weights).
fn mel_filters(n_fft: usize, sample_rate: f32) -> Vec<(usize, Vec<f32>)> {
    let high = MEL_HIGH.min(sample_rate * 0.45);
    let (lo, hi) = (hz_to_mel(MEL_LOW), hz_to_mel(high));
    let edges: Vec<f32> = (0..MEL_BANDS + 2).map(|i| mel_to_hz(lo + (hi - lo) * i as f32 / (MEL_BANDS + 1) as f32)).collect();
    let bin_hz = sample_rate / n_fft as f32;
    (0..MEL_BANDS)
        .map(|b| {
            let (f0, f1, f2) = (edges[b], edges[b + 1], edges[b + 2]);
            let first = (f0 / bin_hz).floor() as usize;
            let last = ((f2 / bin_hz).ceil() as usize).min(n_fft / 2);
            let weights = (first..=last)
                .map(|k| {
                    let f = k as f32 * bin_hz;
                    if f <= f0 || f >= f2 {
                        0.0
                    } else if f <= f1 {
                        (f - f0) / (f1 - f0)
                    } else {
                        (f2 - f) / (f2 - f1)
                    }
                })
                .collect();
            (first, weights)
        })
        .collect()
}

fn apply_filters(filters: &[(usize, Vec<f32>)], spectrum: &[Complex32]) -> [f32; MEL_BANDS] {
    let mut out = [FLOOR_LOG; MEL_BANDS];
    for (o, (first, weights)) in out.iter_mut().zip(filters) {
        let p: f32 = weights.iter().enumerate().map(|(i, w)| w * spectrum.get(first + i).map_or(0.0, |c| c.norm_sqr())).sum();
        *o = (p + 1e-10).log10();
    }
    out
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use std::f32::consts::TAU;

    pub const SR: f32 = 48_000.0;

    /// A sung phrase: notes with gaps, a buzzy voice with two formants, starting `delay` seconds
    /// in, each note `stretch` times as long as in the original, `cents` off pitch.
    pub fn phrase(delay: f32, stretch: f32, cents: f32, len: f32) -> Vec<f32> {
        let notes = [(0.10, 0.40, 196.0), (0.55, 0.30, 220.0), (0.95, 0.50, 246.9), (1.55, 0.25, 220.0), (1.90, 0.60, 196.0)];
        let n = (len * SR) as usize;
        let mut out = vec![0.0; n];
        let detune = 2f32.powf(cents / 1200.0);
        for (start, dur, f) in notes {
            let s = delay + start * stretch;
            let d = dur * stretch;
            let (a, b) = ((s * SR) as usize, (((s + d) * SR) as usize).min(n));
            // Harmonics shaped by two formants (700 and 1150 Hz)
            let f = f * detune;
            let gains: Vec<f32> = (1..=24)
                .map(|k| {
                    let h = k as f32 * f;
                    (0.3 / k as f32 + 1.0 / (1.0 + ((h - 700.0) / 150.0).powi(2)) + 0.6 / (1.0 + ((h - 1150.0) / 200.0).powi(2))) * (h < 10_000.0) as u8 as f32
                })
                .collect();
            let mut phase = 0.0f32;
            for (i, o) in out[a..b].iter_mut().enumerate() {
                let t = i as f32 / SR;
                let env = (t / 0.02).min(1.0) * ((d - t) / 0.03).clamp(0.0, 1.0);
                phase = (phase + f / SR) % 1.0;
                let voice: f32 = gains.iter().enumerate().map(|(k, g)| g * (TAU * (k + 1) as f32 * phase).sin()).sum();
                *o = 0.15 * env * voice;
            }
        }
        out
    }

    #[test]
    fn finds_pitch_and_activity() {
        let x = phrase(0.0, 1.0, 0.0, 3.0);
        let f = Features::analyze(&x, SR);
        assert_eq!(f.hop, 240);
        // 0.2 s in: the first note (196 Hz)
        let k = (0.25 * FRAME_RATE) as usize;
        assert!(f.active[k]);
        assert!((f.f0[k] / 196.0 - 1.0).abs() < 0.01, "{}", f.f0[k]);
        // A 100 ms gap between notes (shorter ones are bridged), and the silence at the end
        assert!(!f.active[(0.90 * FRAME_RATE) as usize]);
        assert!(f.active[(0.52 * FRAME_RATE) as usize]);
        assert!(!f.active[(2.8 * FRAME_RATE) as usize]);
        assert!(f.f0[(2.8 * FRAME_RATE) as usize] == 0.0);
    }

    #[test]
    fn denoise_finds_the_voice_under_noise() {
        let mut x = phrase(0.0, 1.0, 0.0, 3.0);
        let mut s = 7u32;
        for v in x.iter_mut() {
            s ^= s << 13;
            s ^= s >> 17;
            s ^= s << 5;
            *v += (s as f32 / u32::MAX as f32 - 0.5) * 0.02;
        }
        let f = Features::analyze(&x, SR);
        assert!(f.noisy());
        let d = f.denoised();
        assert!(d.active[(0.25 * FRAME_RATE) as usize]);
        assert!(!d.active[(2.8 * FRAME_RATE) as usize]);
        assert!(!Features::analyze(&phrase(0.0, 1.0, 0.0, 3.0), SR).noisy());
    }

    use super::super::FRAME_RATE;
}
