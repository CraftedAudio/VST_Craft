//! Monophonic pitch detection (YIN).
//!
//! The difference function is computed with FFTs (an energy term minus twice the cross
//! correlation), so a 40 ms window costs a couple of FFTs per hop instead of millions of
//! multiplications. The cumulative mean normalized difference picks the first dip below the
//! threshold, refined by parabolic interpolation.

use realfft::num_complex::Complex32;
use realfft::{ComplexToReal, RealFftPlanner, RealToComplex};
use std::sync::Arc;

/// One detection.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Detection {
    /// Fundamental in Hz, or None when the frame isn't periodic (or is silent).
    pub freq: Option<f32>,
    /// Periodicity: 1 = perfectly periodic, 0 = noise.
    pub clarity: f32,
    /// RMS level of the frame in dBFS.
    pub level_db: f32,
    /// When `freq` is None but the frame is still fairly periodic (a voice sliding fast, or a
    /// rough one), the fundamental it most likely has. Only trustworthy as a continuation of a
    /// pitch already being followed.
    pub candidate: Option<f32>,
}

/// A first dip under this is clean (see `Yin::octave_down`).
const OCTAVE_CLEAN: f32 = 0.06;
/// A dip at twice the lag this much deeper wins (see `Yin::octave_down`).
const OCTAVE_DEEPER: f32 = 0.5;
/// A frame this periodic (the normalized difference's dip under this) gives a `candidate`.
const CANDIDATE_DIP: f32 = 0.45;
/// How much cleaner a reading must be, per period's distance from the followed one, to be
/// believed (see `Yin::follow`): an octave down must dip twice as deep.
const FOLLOW_PULL: f32 = 1.0;

pub struct Yin {
    /// The lag of the pitch being followed (see `follow`).
    near: Option<f32>,
    sr: f32,
    window: usize,
    hop: usize,
    min_freq: f32,
    max_freq: f32,
    threshold: f32,
    silence_db: f32,
    ring: Vec<f32>,
    pos: usize,
    since_hop: usize,
    frame: Vec<f32>,
    head: Vec<f32>,
    spec_x: Vec<Complex32>,
    spec_h: Vec<Complex32>,
    corr: Vec<f32>,
    energy: Vec<f32>,
    diff: Vec<f32>,
    fft: Arc<dyn RealToComplex<f32>>,
    ifft: Arc<dyn ComplexToReal<f32>>,
    scratch_f: Vec<Complex32>,
    scratch_i: Vec<Complex32>,
    last: Detection,
}

impl Yin {
    /// `min_freq` sets the window: two periods of the lowest note fit in it.
    pub fn new(sample_rate: f32, min_freq: f32, max_freq: f32) -> Self {
        Self::with_hop(sample_rate, min_freq, max_freq, None)
    }

    /// A detector reporting every `hop` samples (default: an eighth of the window). Shorter
    /// hops follow a moving voice more closely, at the cost of more FFTs.
    pub fn with_hop(sample_rate: f32, min_freq: f32, max_freq: f32, hop: Option<usize>) -> Self {
        let max_period = (sample_rate / min_freq).ceil() as usize;
        Self::sized(sample_rate, min_freq, max_freq, hop, (2 * max_period + 2).next_power_of_two().max(512))
    }

    fn sized(sample_rate: f32, min_freq: f32, max_freq: f32, hop: Option<usize>, window: usize) -> Self {
        let hop = hop.unwrap_or(window / 8).clamp(16, window);
        let n = 2 * window;
        let mut planner = RealFftPlanner::<f32>::new();
        let fft = planner.plan_fft_forward(n);
        let ifft = planner.plan_fft_inverse(n);
        let scratch_f = fft.make_scratch_vec();
        let scratch_i = ifft.make_scratch_vec();
        Self {
            near: None,
            sr: sample_rate,
            window,
            hop,
            min_freq,
            max_freq,
            threshold: 0.15,
            silence_db: -60.0,
            ring: vec![0.0; window],
            pos: 0,
            since_hop: 0,
            frame: vec![0.0; n],
            head: vec![0.0; n],
            spec_x: vec![Complex32::default(); n / 2 + 1],
            spec_h: vec![Complex32::default(); n / 2 + 1],
            corr: vec![0.0; n],
            energy: vec![0.0; window + 1],
            diff: vec![0.0; window / 2 + 1],
            fft,
            ifft,
            scratch_f,
            scratch_i,
            last: Detection { freq: None, clarity: 0.0, level_db: -150.0, candidate: None },
        }
    }

    pub fn window(&self) -> usize {
        self.window
    }

    pub fn hop(&self) -> usize {
        self.hop
    }

    /// How far before the newest sample the last reading describes (samples). The older half of
    /// the window is compared with copies of it a period later, so a reading is centered a
    /// quarter window plus half a period after the window's oldest sample: about three quarters
    /// of a window back, not half (which put every reading 10 ms or so late).
    pub fn age(&self) -> usize {
        let half = self.window / 2;
        let period = self.last.freq.or(self.last.candidate).map_or(0.0, |f| self.sr / f);
        self.window - ((half as f32 + period) / 2.0).round() as usize
    }

    pub fn last(&self) -> Detection {
        self.last
    }

    /// How periodic a frame must be to count as pitched: the dip of the normalized difference
    /// that's accepted (default 0.15). Lower is choosier (fewer false pitches on noise), higher
    /// is more relaxed (breathy or noisy voices still read).
    pub fn set_threshold(&mut self, threshold: f32) {
        self.threshold = threshold.clamp(0.02, 0.6);
    }

    pub fn reset(&mut self) {
        self.near = None;
        self.ring.fill(0.0);
        self.pos = 0;
        self.since_hop = 0;
        self.last = Detection { freq: None, clarity: 0.0, level_db: -150.0, candidate: None };
    }

    /// Feeds one sample; returns a new detection at the end of each hop.
    #[inline]
    pub fn push(&mut self, x: f32) -> Option<Detection> {
        self.ring[self.pos] = x;
        self.pos = (self.pos + 1) % self.window;
        self.since_hop += 1;
        if self.since_hop < self.hop {
            return None;
        }
        self.since_hop = 0;
        self.last = self.analyze();
        Some(self.last)
    }

    fn analyze(&mut self) -> Detection {
        let w = self.window;
        let half = w / 2;
        // Oldest sample first
        let mut sum_sq = 0.0f32;
        for i in 0..w {
            let v = self.ring[(self.pos + i) % w];
            self.frame[i] = v;
            sum_sq += v * v;
        }
        let level_db = 10.0 * (sum_sq / w as f32 + 1e-12).log10();
        if level_db < self.silence_db {
            return Detection { freq: None, clarity: 0.0, level_db, candidate: None };
        }
        // Cross correlation of the first half (the integration window) with the whole frame
        self.frame[w..].fill(0.0);
        self.head[..half].copy_from_slice(&self.frame[..half]);
        self.head[half..].fill(0.0);
        // (the FFT may overwrite its input; the energies below are taken from the ring)
        let _ = self.fft.process_with_scratch(&mut self.frame, &mut self.spec_x, &mut self.scratch_f);
        let _ = self.fft.process_with_scratch(&mut self.head, &mut self.spec_h, &mut self.scratch_f);
        for (x, h) in self.spec_x.iter_mut().zip(&self.spec_h) {
            *x *= h.conj();
        }
        let _ = self.ifft.process_with_scratch(&mut self.spec_x, &mut self.corr, &mut self.scratch_i);
        let scale = 1.0 / (2 * w) as f32;
        // Energies of each lagged window via prefix sums
        self.energy[0] = 0.0;
        for i in 0..w {
            let v = self.ring[(self.pos + i) % w];
            self.energy[i + 1] = self.energy[i] + v * v;
        }
        let e0 = self.energy[half];
        let min_lag = ((self.sr / self.max_freq).floor() as usize).max(2);
        let max_lag = ((self.sr / self.min_freq).ceil() as usize).min(half - 1);
        // Cumulative mean normalized difference
        self.diff[0] = 1.0;
        let mut running = 0.0f32;
        for tau in 1..=max_lag {
            let e_tau = self.energy[tau + half] - self.energy[tau];
            let d = (e0 + e_tau - 2.0 * self.corr[tau] * scale).max(0.0);
            running += d;
            self.diff[tau] = if running > 0.0 { d * tau as f32 / running } else { 1.0 };
        }
        let Some(tau) = self.best_dip(min_lag, max_lag, self.threshold) else {
            let min = (min_lag..=max_lag).map(|t| self.diff[t]).fold(1.0f32, f32::min);
            let candidate = self.best_dip(min_lag, max_lag, CANDIDATE_DIP.max(self.threshold)).map(|t| self.sr / self.refine(t, max_lag));
            return Detection { freq: None, clarity: (1.0 - min).clamp(0.0, 1.0), level_db, candidate };
        };
        let tau = self.octave_down(tau, max_lag);
        Detection { freq: Some(self.sr / self.refine(tau, max_lag)), clarity: (1.0 - self.diff[tau]).clamp(0.0, 1.0), level_db, candidate: None }
    }

    /// The pitch being followed (Hz), or None between notes. While there is one, a reading must
    /// be cleaner the further it lies from it: what sounds behind a voice (a band on a stage
    /// microphone) or a strong harmonic then can't take over a held note, while a clearly sung
    /// new note is still read at once. Without calls to this, every pitch is equal.
    pub fn follow(&mut self, freq: Option<f32>) {
        self.near = freq.filter(|f| *f > 0.0).map(|f| self.sr / f);
    }

    /// The first dip under `below`, or under less of it away from the followed pitch.
    fn best_dip(&self, min_lag: usize, max_lag: usize, below: f32) -> Option<usize> {
        match self.near {
            Some(p) => self.first_dip(min_lag, max_lag, |tau| below / (1.0 + FOLLOW_PULL * ((tau as f32 - p) / p).abs().min(1.0))),
            None => self.first_dip(min_lag, max_lag, |_| below),
        }
    }

    /// The first dip of the normalized difference under `below`, at its local minimum.
    fn first_dip(&self, min_lag: usize, max_lag: usize, below: impl Fn(usize) -> f32) -> Option<usize> {
        let mut tau = min_lag;
        while tau <= max_lag {
            if self.diff[tau] < below(tau) {
                while tau < max_lag && self.diff[tau + 1] < self.diff[tau] {
                    tau += 1;
                }
                return Some(tau);
            }
            tau += 1;
        }
        None
    }

    /// The first dip can be half the period: a pressed voice's strong second harmonic dips
    /// under the threshold first, though the whole period dips far deeper. Then the reading is
    /// an octave high, and long enough for the tracker to follow (the shifter cut every cycle
    /// in two, harsh on hard-sung notes). A dip that wasn't clean, with one at twice the lag
    /// under `OCTAVE_DEEPER` of it, gives way to that one. A truly high note dips cleanly.
    fn octave_down(&self, tau: usize, max_lag: usize) -> usize {
        let d = self.diff[tau];
        if d < OCTAVE_CLEAN {
            return tau;
        }
        let lo = tau * 2 - tau / 16;
        let hi = (tau * 2 + tau / 16).min(max_lag);
        if lo >= hi {
            return tau;
        }
        let (k, dk) = (lo..=hi).map(|k| (k, self.diff[k])).fold((tau, f32::MAX), |b, c| if c.1 < b.1 { c } else { b });
        if dk < OCTAVE_DEEPER * d { k } else { tau }
    }

    /// The lag of a dip, refined by parabolic interpolation.
    fn refine(&self, tau: usize, max_lag: usize) -> f32 {
        if tau > 1 && tau < max_lag {
            let (a, b, c) = (self.diff[tau - 1], self.diff[tau], self.diff[tau + 1]);
            let den = a - 2.0 * b + c;
            if den.abs() > 1e-9 { tau as f32 + 0.5 * (a - c) / den } else { tau as f32 }
        } else {
            tau as f32
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn detect(mut signal: impl FnMut(f32) -> f32, sr: f32) -> Detection {
        let mut y = Yin::new(sr, 50.0, 1500.0);
        let mut last = None;
        for i in 0..(sr as usize / 2) {
            if let Some(d) = y.push(signal(i as f32 / sr)) {
                last = Some(d);
            }
        }
        last.unwrap()
    }

    #[test]
    fn finds_the_fundamental() {
        let sr = 48_000.0;
        for f in [82.4f32, 110.0, 220.0, 440.0, 880.0] {
            // A buzzy voice-like tone: several harmonics
            let d = detect(|t| (1..6).map(|k| (std::f32::consts::TAU * f * k as f32 * t).sin() / k as f32).sum::<f32>() * 0.3, sr);
            let got = d.freq.expect("voiced");
            assert!((got / f - 1.0).abs() < 0.003, "{f}: {got}");
            assert!(d.clarity > 0.8);
        }
    }

    /// Follows `following` while reading a tone at `f` whose third harmonic is `third` strong.
    fn read_following(f: f32, third: f32, following: Option<f32>) -> Option<f32> {
        let sr = 48_000.0;
        let mut y = Yin::new(sr, 50.0, 1500.0);
        y.follow(following);
        for i in 0..(sr as usize / 4) {
            let p = std::f32::consts::TAU * f * i as f32 / sr;
            y.push(0.2 * (0.3 * p.sin() + third * (3.0 * p).sin()));
        }
        y.last().freq
    }

    #[test]
    fn a_followed_note_isnt_taken_over_by_a_less_clean_reading() {
        // A harmonic strong enough to be read as the pitch on its own
        let alone = read_following(150.0, 1.0, None).unwrap();
        assert!((alone / 450.0 - 1.0).abs() < 0.02, "{alone}");
        let held = read_following(150.0, 1.0, Some(150.0)).unwrap();
        assert!((held / 150.0 - 1.0).abs() < 0.01, "{held}");
    }

    #[test]
    fn a_clean_new_note_is_read_whatever_was_followed() {
        for (from, to) in [(110.0f32, 440.0f32), (440.0, 110.0), (220.0, 247.0)] {
            let got = read_following(to, 0.05, Some(from)).expect("voiced");
            assert!((got / to - 1.0).abs() < 0.01, "{from} to {to}: {got}");
        }
    }

    #[test]
    fn noise_and_silence_are_unvoiced() {
        let mut s = 1u32;
        let d = detect(
            move |_| {
                s ^= s << 13;
                s ^= s >> 17;
                s ^= s << 5;
                (s as f32 / u32::MAX as f32 - 0.5) * 0.5
            },
            48_000.0,
        );
        assert!(d.freq.is_none(), "{:?}", d.freq);
        assert!(detect(|_| 0.0, 48_000.0).freq.is_none());
    }

    #[test]
    fn a_fast_slide_gives_a_candidate_where_it_fails_the_threshold() {
        // A rich tone sliding down 4.4 semitones in 60 ms, read mid-slide: too blurred to pass
        // the threshold, but the candidate is near the pitch of the window's middle
        let sr = 48_000.0;
        let mut y = Yin::new(sr, 80.0, 900.0);
        let mut phase = 0.0f64;
        let mut seen = Vec::new();
        for i in 0..(sr as usize) {
            let t = i as f32 / sr;
            let semis = -4.4 * ((t - 0.5) / 0.06).clamp(0.0, 1.0);
            phase += (262.0 * (semis / 12.0).exp2() / sr) as f64;
            let x = (1..20).map(|h| (std::f64::consts::TAU * phase * h as f64).sin() as f32 / (h as f32).sqrt()).sum::<f32>() * 0.1;
            if let Some(d) = y.push(x) {
                if (0.52..0.58).contains(&t) {
                    seen.push(d);
                }
            }
        }
        let failed: Vec<&Detection> = seen.iter().filter(|d| d.freq.is_none()).collect();
        assert!(!failed.is_empty(), "the slide never failed the threshold");
        for d in failed {
            let c = d.candidate.expect("a candidate");
            assert!((190.0..270.0).contains(&c), "{c}");
        }
    }
}
