//! Pitch shifting with formant control (pitch-synchronous overlap-add).
//!
//! The analysis places a mark on every pitch period of the input. The first mark of a voice
//! sits on its cycle's highest peak; each later one is placed where the cycle ending there best
//! matches the cycle before (by normalized cross-correlation, near where it's expected), so
//! the marks sit at the same point of every cycle even when the
//! waveform has several similar peaks, and the distance between marks measures each cycle's
//! own length. Marks and lengths are kept between samples (few voices have a period that is a
//! whole number of samples; rounding the marks made every output cycle's length jitter, a buzz
//! like FM noise between the harmonics). The detector only guides the search, so its delay and jitter don't reach the
//! marks. Marks are placed as the input arrives, before the detector has heard that far, so at
//! a voice's onset or after a leap they are placed again once it has (if no voice has used them
//! yet: with look-ahead): otherwise the first 30 ms or so of every phrase was cut into grains at
//! the pitch before the pause.
//!
//! Each voice then builds its output from two-period, Hann-windowed grains taken at those
//! marks and laid down at a new spacing: closer together raises the pitch, further apart
//! lowers it, while each grain keeps the spectral envelope of the original voice, so formants
//! stay put. The spacing is either the cycle's own length over a ratio ([`Shift::Ratio`]: the
//! voice's expression is kept) or a fixed target period ([`Shift::Period`]: the output sits
//! exactly on a pitch, whatever the input does). Reading the grains faster or slower than
//! real time moves the formants independently. Unvoiced sounds (no pitch) pass through at
//! their own pitch, which keeps consonants natural; whether a grain is voiced is looked up at
//! the time it was sung, so the detector's lag doesn't shift voicing changes when there is
//! look-ahead. The detector hears a consonant tens of milliseconds late, too late for a shifter
//! with little look-ahead, so the analysis also listens for noise itself: sound that is bright
//! and whose latest cycle no longer repeats the one before passes unshifted within a few
//! milliseconds, whatever the detector still says.
//!
//! One [`Analysis`] feeds any number of [`Voice`]s.

/// Formant factors are clamped to this range (it bounds the look-ahead).
pub const FORMANT_MIN: f32 = 0.6;
pub const FORMANT_MAX: f32 = 2.0;
const MARKS: usize = 128;
const VOICING: usize = 128;
/// Each next mark is searched for from this share of a period sooner to this share later
/// than expected, so a sung jump of about six semitones either way (the cycle 30 % shorter or
/// 45 % longer) is followed straight away, before the detector has caught up with it.
const SEARCH_SHORTER: f64 = 0.3;
const SEARCH_LONGER: f64 = 0.45;
/// A measured cycle is trusted over the detector within these ratios of its period (beyond
/// them, the measurement has lost the cycle, or the voice has jumped further than the search).
const TRUST_SHORTER: f64 = 0.68;
const TRUST_LONGER: f64 = 1.5;
/// A grain's rising side may be narrowed to this share of its half-width before the grain is
/// moved later instead.
const MIN_NARROW: f64 = 0.5;
/// Below this correlation the cycles don't match (noise): the mark goes where it's expected.
const MIN_MATCH: f32 = 0.4;
/// A guide this far from the one before (natural log: about a semitone) places the marks since
/// the moment it describes again.
const REMARK_LN: f32 = 0.06;
/// Grains whose marks are this far (share of a period) from a whole number of cycles after the
/// last grain's are moved to continue it (see `Voice::run`).
const MARK_SLIP: f64 = 0.15;
/// Samples compared per candidate in the coarse search (the cycle is subsampled to this).
const MATCH_POINTS: usize = 96;

/// The noise check (see `Analysis::check_noise`): how often it runs, and how much of the newest
/// sound it looks at (seconds).
const NOISE_CHECK_S: f32 = 0.001;
const NOISE_FRAME_S: f32 = 0.005;
/// Bright enough to be a consonant: the mean frequency (Hz) where noise can start, and the lower
/// one where it has certainly ended.
const NOISE_BRIGHT_HZ: f32 = 3000.0;
const NOISE_DULL_HZ: f32 = 2400.0;
/// Noise repeats itself less than this from one cycle to the next (correlation); past the
/// second value it's a voice again.
const NOISE_REPEATS: f32 = 0.5;
const VOICE_REPEATS: f32 = 0.65;
/// Quieter than this (mean square, -60 dBFS) nothing is checked.
const NOISE_FLOOR: f32 = 1e-6;
/// After this many unvoiced grains in a row the voice has stopped, noise or not.
const PAUSE_GRAINS: u32 = 4;

/// Moments something was switched on or off, newest at `head`.
#[derive(Debug, Clone)]
struct Switches {
    at: [(u64, bool); VOICING],
    head: usize,
    count: usize,
}

impl Switches {
    fn new() -> Self {
        Self { at: [(0, false); VOICING], head: 0, count: 0 }
    }

    fn latest(&self) -> bool {
        self.count > 0 && self.at[self.head].1
    }

    /// Times never run backwards: one before the latest counts as the same moment.
    fn push(&mut self, at: u64, on: bool) {
        let at = if self.count > 0 { at.max(self.at[self.head].0) } else { at };
        self.head = (self.head + 1) % VOICING;
        self.at[self.head] = (at, on);
        self.count = (self.count + 1).min(VOICING);
    }

    /// The state at `pos`: off before the first switch; before the oldest one kept, as that
    /// one says.
    fn at(&self, pos: u64) -> bool {
        for k in 0..self.count {
            let (at, on) = self.at[(self.head + VOICING - k) % VOICING];
            if at <= pos {
                return on;
            }
        }
        self.count == VOICING && self.at[(self.head + 1) % VOICING].1
    }
}

/// Points of the kernel that reads between samples, and its table's steps per sample.
const KERNEL: usize = 8;
const KERNEL_STEPS: usize = 256;
/// The kernel's window (Kaiser): flat far up into the treble, images well down.
const KERNEL_BETA: f64 = 4.0;

type Kernel = [[f32; KERNEL]; KERNEL_STEPS + 1];

/// The windowed-sinc kernel at every step between two samples (each adds up to 1).
fn kernel() -> &'static Kernel {
    static TABLE: std::sync::OnceLock<Box<Kernel>> = std::sync::OnceLock::new();
    TABLE.get_or_init(|| {
        let bessel = |x: f64| (1..30).fold((1.0, 1.0), |(sum, term), k| { let t: f64 = term * (x / (2.0 * k as f64)).powi(2); (sum + t, t) }).0;
        let mut table = Box::new([[0.0f32; KERNEL]; KERNEL_STEPS + 1]);
        for (step, row) in table.iter_mut().enumerate() {
            let f = step as f64 / KERNEL_STEPS as f64;
            let w: [f64; KERNEL] = std::array::from_fn(|k| {
                let x = k as f64 - (KERNEL / 2 - 1) as f64 - f;
                let sinc = if x.abs() < 1e-9 { 1.0 } else { (std::f64::consts::PI * x).sin() / (std::f64::consts::PI * x) };
                sinc * bessel(KERNEL_BETA * (1.0 - (x / (KERNEL / 2) as f64).powi(2)).max(0.0).sqrt())
            });
            let sum: f64 = w.iter().sum();
            for (r, w) in row.iter_mut().zip(w) {
                *r = (w / sum) as f32;
            }
        }
        table
    })
}

/// How a voice spaces its grains.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Shift {
    /// The pitch factor (2 = an octave up), applied to each cycle's own length.
    Ratio(f32),
    /// The output pitch period in samples, whatever the input's.
    Period(f32),
}

/// A pitch mark: its position (sample time, with sub-sample precision, so the grains cut there
/// line up exactly however the period divides into samples) and its cycle's length.
#[derive(Debug, Clone, Copy, Default)]
struct Mark {
    pos: f64,
    period: f32,
}

/// The shared input analysis: a delayed copy of the input and its pitch marks.
pub struct Analysis {
    kernel: &'static Kernel,
    buf: Vec<f32>,
    lp: Vec<f32>,
    mask: usize,
    t: u64,
    latency: usize,
    lp_state: f32,
    lp_coef: f32,
    marks: [Mark; MARKS],
    mark_head: usize,
    mark_count: usize,
    next_mark: f64,
    /// The detector's period (the guide for the marks), and whether there has been one.
    period: f32,
    guided: bool,
    /// The last mark and its measured period, while the marks follow the cycles.
    prev: Option<(f64, f64)>,
    /// Marks are being placed again from `next_mark` (see `remark_from`).
    remarking: bool,
    /// Voiced, from the detector.
    voicing: Switches,
    /// Noise, heard here (see `check_noise`): samples to the next check, and checks in a row
    /// that disagreed with the state.
    noise: Switches,
    noise_wait: usize,
    noise_votes: u8,
    sample_rate: f32,
    formant_min: f32,
    max_period: f32,
    /// Unique to this analysis since its last reset (keys the formant shifter's cache).
    id: u64,
}

static ANALYSES: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);

fn fresh_id() -> u64 {
    ANALYSES.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
}

impl Analysis {
    /// `max_period` is the longest pitch period expected (samples); the latency follows from
    /// it (see [`latency_for`]).
    pub fn new(sample_rate: f32, max_period: f32) -> Self {
        Self::with_latency(sample_rate, max_period, latency_for(max_period), FORMANT_MIN)
    }

    /// An analysis with a chosen look-ahead and lowest formant factor. With a latency of 0 the
    /// voices build their output only from grains already heard (a period or two behind,
    /// without look-ahead); a latency of [`latency_with`] for `formant_min` lets them use
    /// grains centered on the present, which tracks pitch changes more cleanly.
    pub fn with_latency(sample_rate: f32, max_period: f32, latency: usize, formant_min: f32) -> Self {
        // Wider grains (lower formant factors) need more room for the voices' output
        let grain_room = (max_period * 6.0 * (FORMANT_MIN / formant_min).max(1.0)) as usize;
        let len = (latency * 2 + grain_room + 16).next_power_of_two();
        Self {
            kernel: kernel(),
            buf: vec![0.0; len],
            lp: vec![0.0; len],
            mask: len - 1,
            t: 0,
            latency,
            lp_state: 0.0,
            lp_coef: 1.0 - (-std::f32::consts::TAU * 1200.0 / sample_rate).exp(),
            marks: [Mark::default(); MARKS],
            mark_head: 0,
            mark_count: 0,
            next_mark: 0.0,
            period: 0.005 * sample_rate,
            guided: false,
            prev: None,
            remarking: false,
            voicing: Switches::new(),
            noise: Switches::new(),
            noise_wait: 0,
            noise_votes: 0,
            sample_rate,
            formant_min,
            max_period,
            id: fresh_id(),
        }
    }

    pub fn latency(&self) -> usize {
        self.latency
    }

    /// The longest pitch period it was made for (samples).
    pub fn max_period(&self) -> f32 {
        self.max_period
    }

    /// Samples pushed so far: the sample time of the next one.
    pub fn time(&self) -> u64 {
        self.t
    }

    pub fn reset(&mut self) {
        self.buf.fill(0.0);
        self.lp.fill(0.0);
        self.t = 0;
        self.lp_state = 0.0;
        self.mark_count = 0;
        self.next_mark = 0.0;
        self.prev = None;
        self.remarking = false;
        self.guided = false;
        self.voicing = Switches::new();
        self.noise = Switches::new();
        self.noise_wait = 0;
        self.noise_votes = 0;
        self.id = fresh_id();
    }

    /// The current pitch period in samples, or None when unvoiced.
    pub fn set_period(&mut self, period: Option<f32>) {
        self.set_period_at(period, self.t);
    }

    /// The pitch period (samples) the detector found around sample time `at` (see
    /// [`Analysis::time`]), or None when unvoiced there. The period guides the marks; the
    /// voicing applies to grains from `at` on.
    pub fn set_period_at(&mut self, period: Option<f32>, at: u64) {
        let was_voiced = self.voicing.latest();
        let (old, was_guided) = (self.period, self.guided);
        if let Some(p) = period {
            self.period = p.max(16.0);
            self.guided = true;
            // The marks since `at` were placed before the detector had heard that far: at a
            // voice's onset (guided by the pitch before the pause, or none) or after a leap
            // they don't sit on the cycles. Placed again with the pitch now known.
            let onset = !was_voiced || !was_guided;
            if onset || (self.period / old).ln().abs() > REMARK_LN {
                self.remark_from(at as f64, onset);
            }
        }
        self.voicing.push(at, period.is_some());
    }

    /// Drops the marks from sample time `from` on and places them again from there (on the next
    /// sample pushed). Only marks no voice has used yet are moved: with too little look-ahead
    /// (Live and Low latency) the voices have already cut grains there, and nothing changes.
    fn remark_from(&mut self, from: f64, onset: bool) {
        let output = self.t as f64 - 1.0 - self.latency as f64;
        // Voices lay each grain down up to a period or so ahead of the output
        let used = output + 2.0 * self.period.max(self.max_period * 0.5) as f64;
        let from = from.max(used);
        if from >= self.t as f64 - 1.0 {
            return;
        }
        while self.mark_count > 0 && self.marks[self.mark_head].pos >= from {
            self.mark_head = (self.mark_head + MARKS - 1) % MARKS;
            self.mark_count -= 1;
        }
        let last = (self.mark_count > 0).then(|| self.marks[self.mark_head]);
        match last {
            // A voice's first mark is found afresh (the one before is in the pause)
            Some(m) if !onset && m.pos + 2.0 * m.period as f64 > from => {
                self.prev = Some((m.pos, m.period as f64));
                self.next_mark = m.pos + m.period as f64;
            }
            _ => {
                self.prev = None;
                self.next_mark = from;
            }
        }
        self.remarking = true;
    }

    /// Whether the voice was voiced at sample time `pos`: the detector followed a pitch then, and
    /// it wasn't noise.
    fn voiced_at(&self, pos: u64) -> bool {
        self.voicing.at(pos) && !self.noise.at(pos)
    }

    /// Listens to the newest few milliseconds for a consonant: bright, and not repeating from one
    /// cycle to the next. Both are needed: a note change also stops repeating for a moment, but
    /// it isn't bright, and a bright vowel or a buzzing "z" still repeats.
    fn check_noise(&mut self) {
        let frame = (NOISE_FRAME_S * self.sample_rate) as usize;
        if !self.guided || self.t < 2 * (self.max_period as u64 + frame as u64) {
            return;
        }
        let at = |k: usize| self.buf[(self.t as usize - 1 - k) & self.mask];
        let (mut e, mut d) = (0.0f32, 0.0f32);
        for k in 0..frame {
            e += at(k) * at(k);
            d += (at(k) - at(k + 1)).powi(2);
        }
        let on = self.noise.latest();
        let hz = (d / e.max(1e-12)).sqrt() / std::f32::consts::TAU * self.sample_rate;
        let noisy = e > NOISE_FLOOR * frame as f32
            && hz > if on { NOISE_DULL_HZ } else { NOISE_BRIGHT_HZ }
            && self.repeats() < if on { VOICE_REPEATS } else { NOISE_REPEATS };
        if noisy == on {
            self.noise_votes = 0;
            return;
        }
        self.noise_votes += 1;
        if self.noise_votes >= 2 {
            self.noise_votes = 0;
            self.noise.push(self.t.saturating_sub(frame as u64), noisy);
        }
    }

    /// How well the newest cycle matches the one before it (the best correlation near the
    /// period being followed).
    fn repeats(&self) -> f32 {
        let p = (self.period.min(self.max_period).round() as usize).max(16);
        let newest = self.t as usize - 1;
        let mut best = 0.0f32;
        for lag in (p - p / 12..=p + p / 12).step_by((p / 60).max(1)) {
            let (mut ab, mut aa, mut bb) = (0.0f32, 1e-12f32, 1e-12f32);
            for k in 0..p {
                let (a, b) = (self.buf[(newest - k) & self.mask], self.buf[(newest - k - lag) & self.mask]);
                ab += a * b;
                aa += a * a;
                bb += b * b;
            }
            best = best.max(ab / (aa * bb).sqrt());
        }
        best
    }

    /// The input as it was `latency` samples ago (aligned with the voices' output).
    pub fn delayed(&self) -> f32 {
        if self.t <= self.latency as u64 {
            return 0.0;
        }
        self.buf[((self.t - 1 - self.latency as u64) as usize) & self.mask]
    }

    /// The input at a fractional sample time. The kernel is long enough to be flat well up into
    /// the treble: a short one dulls the highs by a different amount for every grain, which
    /// takes the air off a voice and roughens it. The last few samples before the newest,
    /// where it doesn't fit yet, are read with a 4-point cubic.
    #[inline]
    fn sample(&self, pos: f64) -> f32 {
        let i = pos.floor();
        let f = (pos - i) as f32;
        let i = i as i64 as usize;
        if i.wrapping_add(KERNEL / 2) < self.t as usize {
            let step = f * KERNEL_STEPS as f32;
            let k = (step as usize).min(KERNEL_STEPS - 1);
            let g = step - k as f32;
            let (a, b) = (&self.kernel[k], &self.kernel[k + 1]);
            let first = i.wrapping_sub(KERNEL / 2 - 1);
            return (0..KERNEL).map(|n| (a[n] + (b[n] - a[n]) * g) * self.buf[first.wrapping_add(n) & self.mask]).sum();
        }
        let xm = self.buf[i.wrapping_sub(1) & self.mask];
        let x0 = self.buf[i & self.mask];
        let x1 = self.buf[i.wrapping_add(1) & self.mask];
        let x2 = self.buf[i.wrapping_add(2) & self.mask];
        let c1 = 0.5 * (x1 - xm);
        let c2 = xm - 2.5 * x0 + 2.0 * x1 - 0.5 * x2;
        let c3 = 0.5 * (x2 - xm) + 1.5 * (x0 - x1);
        ((c3 * f + c2) * f + c1) * f + x0
    }

    pub fn push(&mut self, x: f32) {
        let i = self.t as usize & self.mask;
        self.buf[i] = x;
        self.lp_state += (x - self.lp_state) * self.lp_coef;
        self.lp[i] = self.lp_state;
        self.t += 1;
        self.noise_wait += 1;
        if self.noise_wait as f32 >= NOISE_CHECK_S * self.sample_rate {
            self.noise_wait = 0;
            self.check_noise();
        }
        self.place_marks();
    }

    fn place_marks(&mut self) {
        let newest = self.t as f64 - 1.0;
        let guide = self.period as f64;
        // After a long gap (start up), begin near the present; but marks being placed again
        // (see `remark_from`) start where they were dropped
        let remarking = std::mem::take(&mut self.remarking);
        if self.next_mark < newest - 4.0 * guide && !remarking {
            self.next_mark = newest - 2.0 * guide;
            self.prev = None;
        }
        loop {
            // The cycle to expect: the last one measured, unless the detector says the pitch
            // has moved on (a new note, or the measurement lost the cycle)
            let p = match self.prev {
                Some((_, measured)) if (TRUST_SHORTER..TRUST_LONGER).contains(&(measured / guide)) => measured,
                Some((pos, _)) => {
                    self.next_mark = pos + guide;
                    guide
                }
                None => guide,
            };
            let (shorter, longer) = if self.guided { (p * SEARCH_SHORTER, p * SEARCH_LONGER) } else { (0.0, 0.0) };
            if self.next_mark + longer > newest {
                break;
            }
            let expected = self.next_mark;
            let (pos, period) = match self.prev {
                Some((prev, _)) if self.guided && expected - shorter > prev + 1.0 => self.follow(prev, expected - shorter, expected + longer, expected, p),
                _ if self.guided => (self.peak(expected, p) as f64, p),
                _ => (expected.max(0.0), p),
            };
            self.mark_head = (self.mark_head + 1) % MARKS;
            self.marks[self.mark_head] = Mark { pos, period: period as f32 };
            self.mark_count = (self.mark_count + 1).min(MARKS);
            self.prev = self.guided.then_some((pos, period));
            self.next_mark = pos + period;
        }
    }

    /// The first mark of a voice: the highest peak of the cycle (of the low-passed waveform)
    /// within a period up to a little after `expected`. Every later mark keeps the same place
    /// in its cycle, so a whole period is searched to find the cycle's own peak rather than
    /// whichever smaller one is nearest.
    fn peak(&self, expected: f64, p: f64) -> u64 {
        let lo = (expected - 0.65 * p).max(0.0) as u64;
        let hi = ((expected + 0.35 * p) as u64).max(lo);
        let mut best = (expected.round().max(0.0) as u64, f32::MIN);
        for k in lo..=hi {
            let v = self.lp[k as usize & self.mask];
            if v > best.1 {
                best = (k, v);
            }
        }
        best.0
    }

    /// The next mark after `prev_pos`: where the cycle ending there best matches the cycle
    /// ending at `prev_pos`. Returns the mark and the measured period, both with sub-sample
    /// precision (the period is measured from the previous mark's true position, so the marks
    /// never drift from the cycles and each period is exact).
    fn follow(&self, prev_pos: f64, from: f64, to: f64, expected: f64, p: f64) -> (f64, f64) {
        let len = (p.round() as usize).max(8);
        let step = (len / MATCH_POINTS).max(1);
        // The template is the cycle ending at the nearest whole sample; the match is then
        // offset by the same amount to give the new mark's true position
        let prev = prev_pos.round().max(0.0) as u64;
        let lo = from.ceil().max((prev + 1) as f64) as u64;
        let hi = to.floor() as u64;
        let fallback = (expected, p);
        if prev < len as u64 || hi <= lo {
            return fallback;
        }
        let at = |i: u64| self.lp[i as usize & self.mask];
        let score = |c: u64, step: usize| {
            let (mut dot, mut ea, mut eb) = (0.0f32, 0.0f32, 0.0f32);
            let mut k = 0;
            while k < len {
                let a = at(prev - len as u64 + 1 + k as u64);
                let b = at(c - len as u64 + 1 + k as u64);
                dot += a * b;
                ea += a * a;
                eb += b * b;
                k += step;
            }
            if ea * eb > 1e-18 { dot / (ea * eb).sqrt() } else { 0.0 }
        };
        let mut best = (lo, f32::MIN);
        for c in lo..=hi {
            let s = score(c, step);
            if s > best.1 {
                best = (c, s);
            }
        }
        // Refine around the coarse winner at full resolution, then interpolate the peak
        let mut c = best.0;
        let mut s = score(c, 1);
        for _ in 0..step.max(2) {
            let (left, right) = (if c > lo { score(c - 1, 1) } else { f32::MIN }, if c < hi { score(c + 1, 1) } else { f32::MIN });
            if left > s && left >= right {
                c -= 1;
                s = left;
            } else if right > s {
                c += 1;
                s = right;
            } else {
                break;
            }
        }
        if s < MIN_MATCH {
            return fallback;
        }
        let frac = if c > lo && c < hi {
            let (a, b) = (score(c - 1, 1), score(c + 1, 1));
            let den = a - 2.0 * s + b;
            if den.abs() > 1e-9 { (0.5 * (a - b) / den).clamp(-0.5, 0.5) as f64 } else { 0.0 }
        } else {
            0.0
        };
        let period = (c - prev) as f64 + frac;
        (prev_pos + period, period)
    }

    /// The usable mark nearest to `target` whose grain lies entirely in the past.
    fn nearest_mark(&self, target: f64) -> Option<Mark> {
        let newest = self.t as f64 - 1.0;
        let mut best: Option<(f64, Mark)> = None;
        for k in 0..self.mark_count {
            let m = self.marks[(self.mark_head + MARKS - k) % MARKS];
            if m.pos + m.period as f64 + 2.0 > newest {
                continue;
            }
            let d = (m.pos - target).abs();
            if best.is_none_or(|(bd, _)| d < bd) {
                best = Some((d, m));
            } else if m.pos < target - 4.0 * m.period as f64 {
                break;
            }
        }
        best.map(|(_, m)| m)
    }
}

/// Look-ahead needed for a maximum period: a grain's half-width (at the lowest formant
/// factor) plus a period and a half of mark placement.
pub fn latency_for(max_period: f32) -> usize {
    latency_with(max_period, FORMANT_MIN)
}

/// The look-ahead for a maximum period and a lowest formant factor.
pub fn latency_with(max_period: f32, formant_min: f32) -> usize {
    ((1.0 / formant_min + 1.6) * max_period).ceil() as usize + 4
}

/// Formant factors this close to 1 (about 5 cents) leave the grains as they are.
const FORMANT_EXACT: f64 = 0.003;
/// A spectral grain's tail: the reshaped grain may ring past the two periods it was cut from,
/// so it's kept to 1.5 periods each side, tapered over the last half period.
const SPECTRAL_REACH: f64 = 1.5;
/// The envelope's gain change is limited to these (natural log: 24 dB each way).
const MAX_BOOST_LN: f32 = 2.77;
const MAX_CUT_LN: f32 = 2.77;
/// Formants are moved up to this frequency (Hz); above it the shift fades out by
/// `WARP_FADE_HZ`, so breath and air keep their level instead of being pushed up or pulled
/// down with the vowel (which sounds bright, or dull).
const WARP_FULL_HZ: f64 = 6000.0;
const WARP_FADE_HZ: f64 = 10_000.0;
/// Passes of the true-envelope estimate after the first smoothing.
const ENVELOPE_PASSES: usize = 3;

type Plan = (usize, std::sync::Arc<dyn realfft::RealToComplex<f32>>, std::sync::Arc<dyn realfft::ComplexToReal<f32>>);

/// Spectral formant shifting for any number of [`Voice`]s run one after another on one thread
/// (see [`Voice::process_shift_with`]): each grain's spectral envelope is measured and moved,
/// leaving its harmonics where they are.
///
/// The grain's spectrum gets a smooth envelope from its cepstrum (a "true envelope": it's
/// lifted onto the harmonic peaks over a few passes rather than averaged between them, so
/// the formants keep their height). The grain is then filtered by the envelope moved up or
/// down the frequency axis over the envelope where it was, a zero-phase gain that leaves the
/// harmonics and their phases alone, and the grain keeps its two periods. Moving formants by
/// resampling the grain instead squeezes or stretches the cycle itself, so the grains overlap
/// differently than the voice's own cycles did and the waveform's fine detail moves with the
/// formants.
///
/// The envelopes of the latest few grains are kept, so voices reading the same mark (a pitch
/// raised, several harmony voices, or a choir's singers, whose grains interleave) measure it
/// once.
pub struct FormantShifter {
    plans: Vec<Plan>,
    time: Vec<f32>,
    spec: Vec<num_complex::Complex<f32>>,
    /// The cut grains' own spectra and envelopes, one per cache slot.
    orig: Vec<Vec<num_complex::Complex<f32>>>,
    logmag: Vec<f32>,
    env: Vec<Vec<f32>>,
    work: Vec<f32>,
    cep: Vec<f32>,
    cspec: Vec<num_complex::Complex<f32>>,
    scratch: Vec<num_complex::Complex<f32>>,
    /// The reshaped grain, centered on `grain_mid`.
    grain: Vec<f32>,
    grain_mid: usize,
    /// Per cache slot: (analysis, mark position's bits, FFT size) of the spectrum in `orig` and
    /// envelope in `env`, and when it was last used.
    cached: Vec<(Option<GrainKey>, u64)>,
    uses: u64,
    sample_rate: f64,
}

/// Grains whose envelopes are kept.
const CACHE_SLOTS: usize = 6;

/// A grain: its analysis, its mark position's bits and its FFT size.
type GrainKey = (u64, u64, usize);

impl FormantShifter {
    /// A shifter for grains of analyses whose longest period is up to `max_period`.
    pub fn new(sample_rate: f32, max_period: f32) -> Self {
        // Mark periods can run a quarter past the detector's longest
        let max_n = ((4.0 * max_period as f64 * 1.3).ceil() as usize).next_power_of_two().max(64);
        let mut planner = realfft::RealFftPlanner::<f32>::new();
        let mut plans = Vec::new();
        let mut scratch_len = 0;
        let mut n = 64;
        while n <= max_n {
            let (f, i) = (planner.plan_fft_forward(n), planner.plan_fft_inverse(n));
            scratch_len = scratch_len.max(f.get_scratch_len()).max(i.get_scratch_len());
            plans.push((n, f, i));
            n *= 2;
        }
        let bins = max_n / 2 + 1;
        let reach = (SPECTRAL_REACH * max_period as f64 * 1.3).ceil() as usize + 2;
        Self {
            plans,
            time: vec![0.0; max_n],
            spec: vec![Default::default(); bins],
            orig: vec![vec![Default::default(); bins]; CACHE_SLOTS],
            logmag: vec![0.0; bins],
            env: vec![vec![0.0; bins]; CACHE_SLOTS],
            work: vec![0.0; bins],
            cep: vec![0.0; max_n],
            cspec: vec![Default::default(); bins],
            scratch: vec![Default::default(); scratch_len],
            grain: vec![0.0; 2 * reach + 1],
            grain_mid: reach,
            cached: vec![(None, 0); CACHE_SLOTS],
            uses: 0,
            sample_rate: sample_rate as f64,
        }
    }

    fn plan(&self, n: usize) -> Option<&Plan> {
        self.plans.iter().find(|p| p.0 == n)
    }

    /// Smooths `src` (a log spectrum of `n`/2+1 bins) into `dst`: the cepstrum is kept up to
    /// quefrency `order`, with the last quarter tapered.
    #[allow(clippy::too_many_arguments)]
    fn smooth(plan: &Plan, n: usize, order: usize, src: &[f32], dst: &mut [f32], cep: &mut [f32], cspec: &mut [num_complex::Complex<f32>], scratch: &mut [num_complex::Complex<f32>]) {
        let bins = n / 2 + 1;
        for k in 0..bins {
            cspec[k] = num_complex::Complex::new(src[k], 0.0);
        }
        let _ = plan.2.process_with_scratch(&mut cspec[..bins], &mut cep[..n], scratch);
        let taper_from = order * 3 / 4;
        for q in 0..=n / 2 {
            let w = if q < taper_from {
                1.0
            } else if q < order {
                0.5 + 0.5 * (std::f32::consts::PI * (q - taper_from) as f32 / (order - taper_from).max(1) as f32).cos()
            } else {
                0.0
            };
            cep[q] *= w;
            if q > 0 && q < n / 2 {
                cep[n - q] *= w;
            }
        }
        let _ = plan.1.process_with_scratch(&mut cep[..n], &mut cspec[..bins], scratch);
        let norm = 1.0 / n as f32;
        for k in 0..bins {
            dst[k] = cspec[k].re * norm;
        }
    }

    /// Cuts the two-period grain at mark `m` from `a` and reshapes it by `formant`, leaving it
    /// in `grain` (offsets -reach..=reach around the mark). Returns the reach, or None when the
    /// grain is too long for the transforms.
    fn render(&mut self, a: &Analysis, m: Mark, formant: f64) -> Option<usize> {
        let p = m.period as f64;
        let n = ((4.0 * p).ceil() as usize).next_power_of_two().max(64);
        let reach = (SPECTRAL_REACH * p).floor() as usize;
        if reach > self.grain_mid || self.plan(n).is_none() {
            return None;
        }
        let bins = n / 2 + 1;
        let order = ((0.5 * p) as usize).clamp(4, n / 4);
        let key = (a.id, m.pos.to_bits(), n);
        self.uses += 1;
        let slot = match self.cached.iter().position(|c| c.0 == Some(key)) {
            Some(s) => s,
            None => {
                // Measured into the slot used least recently
                let s = (0..CACHE_SLOTS).min_by_key(|&s| self.cached[s].1).unwrap_or(0);
                let orig = &mut self.orig[s];
                let env = &mut self.env[s];
                // The grain, centered on index 0 so the filter is zero phase
                let h = p.floor() as i64;
                self.time[..n].fill(0.0);
                for r in -h..=h {
                    let w = 0.5 + 0.5 * (std::f64::consts::PI * r as f64 / p).cos();
                    self.time[r.rem_euclid(n as i64) as usize] = w as f32 * a.sample(m.pos + r as f64);
                }
                let plan = self.plans.iter().find(|p| p.0 == n)?.clone();
                let _ = plan.1.process_with_scratch(&mut self.time[..n], &mut orig[..bins], &mut self.scratch);
                let peak = orig[..bins].iter().map(|c| c.norm_sqr()).fold(0.0f32, f32::max).sqrt();
                let floor = (peak * 1e-5).max(1e-12);
                for k in 0..bins {
                    self.logmag[k] = (orig[k].norm() + floor).ln();
                }
                // True envelope: lift the smoothed curve onto the peaks a few times
                Self::smooth(&plan, n, order, &self.logmag, env, &mut self.cep, &mut self.cspec, &mut self.scratch);
                for _ in 0..ENVELOPE_PASSES {
                    for k in 0..bins {
                        self.work[k] = self.logmag[k].max(env[k]);
                    }
                    Self::smooth(&plan, n, order, &self.work, env, &mut self.cep, &mut self.cspec, &mut self.scratch);
                }
                self.cached[s].0 = Some(key);
                s
            }
        };
        self.cached[slot].1 = self.uses;
        let orig = &self.orig[slot];
        let env = &self.env[slot];
        // The envelope moved: at frequency k it has what it had at k / formant (fading back
        // to unmoved above the formant region)
        let last = (bins - 1) as f64;
        let hz_per_bin = self.sample_rate / n as f64;
        let (mut e_orig, mut e_new) = (0.0f64, 0.0f64);
        for k in 0..bins {
            let hz = k as f64 * hz_per_bin;
            let warp = if hz <= WARP_FULL_HZ {
                1.0
            } else if hz >= WARP_FADE_HZ {
                0.0
            } else {
                0.5 + 0.5 * (std::f64::consts::PI * (hz - WARP_FULL_HZ) / (WARP_FADE_HZ - WARP_FULL_HZ)).cos()
            };
            let mut g = 1.0;
            if warp > 0.0 {
                let at = (k as f64 / formant).min(last);
                let i = at.floor() as usize;
                let f = (at - i as f64) as f32;
                let moved = env[i] + (env[(i + 1).min(bins - 1)] - env[i]) * f;
                g = ((moved - env[k]) * warp as f32).clamp(-MAX_CUT_LN, MAX_BOOST_LN).exp();
            }
            self.spec[k] = orig[k] * g;
            let e = orig[k].norm_sqr() as f64;
            e_orig += e;
            e_new += e * (g * g) as f64;
        }
        // The grain keeps its energy: moving the formants recolors the voice without making it
        // louder or quieter (which would pump as they move)
        let level = if e_new > 1e-30 { ((e_orig / e_new).sqrt() as f32).clamp(0.25, 4.0) } else { 1.0 };
        for c in &mut self.spec[..bins] {
            *c *= level;
        }
        self.spec[0].im = 0.0;
        self.spec[bins - 1].im = 0.0;
        let plan = self.plan(n)?.clone();
        let _ = plan.2.process_with_scratch(&mut self.spec[..bins], &mut self.time[..n], &mut self.scratch);
        let norm = 1.0 / n as f32;
        let mid = self.grain_mid;
        for r in -(reach as i64)..=reach as i64 {
            let d = r.unsigned_abs() as f64;
            let taper = if d <= p { 1.0 } else { 0.5 + 0.5 * (std::f64::consts::PI * (d - p) / ((SPECTRAL_REACH - 1.0) * p)).cos() };
            self.grain[(mid as i64 + r) as usize] = self.time[r.rem_euclid(n as i64) as usize] * norm * taper as f32;
        }
        Some(reach)
    }

    /// The reshaped grain at offset `rel` (samples, fractional) from its mark.
    #[inline]
    fn at(&self, rel: f64, reach: usize) -> f32 {
        let x = rel + self.grain_mid as f64;
        let i = x.floor();
        if i < (self.grain_mid - reach) as f64 || i >= (self.grain_mid + reach) as f64 {
            return 0.0;
        }
        let f = (x - i) as f32;
        let i = i as usize;
        // Cubic Hermite (as `Analysis::sample`); the grain is zero beyond its reach
        let (lo, hi) = (self.grain_mid - reach, self.grain_mid + reach);
        let g = |k: usize| if (lo..=hi).contains(&k) { self.grain[k] } else { 0.0 };
        let (xm, x0, x1, x2) = (if i > 0 { g(i - 1) } else { 0.0 }, g(i), g(i + 1), g(i + 2));
        let c1 = 0.5 * (x1 - xm);
        let c2 = xm - 2.5 * x0 + 2.0 * x1 - 0.5 * x2;
        let c3 = 0.5 * (x2 - xm) + 1.5 * (x0 - x1);
        ((c3 * f + c2) * f + c1) * f + x0
    }
}

/// One pitch-shifted voice.
pub struct Voice {
    acc: Vec<f32>,
    mask: usize,
    next: f64,
    started: bool,
    /// The last output position, and the furthest position a grain has been written to.
    last_u: u64,
    written: u64,
    /// The last grain was reshaped (spectral voices).
    reshaping: bool,
    /// The mark the last grain was cut at.
    last_mark: Option<Mark>,
    /// Unvoiced grains laid down in a row.
    unvoiced: u32,
}

impl Voice {
    pub fn new(analysis: &Analysis) -> Self {
        let len = analysis.buf.len();
        Self { acc: vec![0.0; len], mask: len - 1, next: 0.0, started: false, last_u: 0, written: 0, reshaping: false, last_mark: None, unvoiced: 0 }
    }

    pub fn reset(&mut self) {
        self.acc.fill(0.0);
        self.started = false;
        self.last_mark = None;
        self.unvoiced = 0;
    }

    /// The next output sample. `ratio` is the pitch factor (2 = an octave up), `formant` the
    /// formant factor (1 = unchanged).
    #[inline]
    pub fn process(&mut self, a: &Analysis, ratio: f32, formant: f32) -> f32 {
        self.process_shift(a, Shift::Ratio(ratio), formant)
    }

    /// The next output sample, with the grains spaced by `shift` (formants moved by
    /// resampling the grains, light on the CPU).
    #[inline]
    pub fn process_shift(&mut self, a: &Analysis, shift: Shift, formant: f32) -> f32 {
        self.run(a, shift, formant, None)
    }

    /// The next output sample, with formants moved by `fs` reshaping each grain's spectral
    /// envelope: much more natural for voices, for a few FFTs per pitch period while the
    /// formants are moved (none while they aren't).
    #[inline]
    pub fn process_shift_with(&mut self, a: &Analysis, shift: Shift, formant: f32, fs: &mut FormantShifter) -> f32 {
        self.run(a, shift, formant, Some(fs))
    }

    fn run(&mut self, a: &Analysis, shift: Shift, formant: f32, mut fs: Option<&mut FormantShifter>) -> f32 {
        let spectral = fs.is_some();
        if a.t <= a.latency as u64 + 1 {
            return 0.0;
        }
        let u = a.t - 1 - a.latency as u64;
        let uf = u as f64;
        let formant = formant.clamp(a.formant_min, FORMANT_MAX) as f64;
        let spacing = |p: f64| match shift {
            Shift::Ratio(r) => p / (r.clamp(0.25, 4.0) as f64),
            Shift::Period(t) => (t as f64).clamp(p * 0.25, p * 4.0),
        };
        // After a pause (the voice wasn't run), grain tails written ahead of the old position
        // are stale: they would play back when the ring buffer comes round to them
        if self.started && u != self.last_u + 1 {
            let from = self.last_u + 1;
            let to = self.written.min(from + self.mask as u64);
            for j in from..=to {
                self.acc[j as usize & self.mask] = 0.0;
            }
        }
        self.last_u = u;
        if !self.started || self.next < uf - 4.0 * a.period as f64 {
            self.next = uf + 1.0;
            self.started = true;
            self.last_mark = None;
        }
        // Lay down every grain that starts by the next sample. A grain is sized by its own
        // mark's period, so it's scheduled by that (not by the current period, which may be
        // shorter): otherwise a grain could begin in the past and be cut off, a click.
        loop {
            let Some(mut m) = a.nearest_mark(self.next) else {
                if self.next - a.period as f64 / formant > uf + 1.0 {
                    break;
                }
                self.next += a.period as f64;
                continue;
            };
            // Shifted notes leave the output up to half a cycle off the input. In a consonant or a
            // pause there is no cycle to keep to, so the grain is cut from the very moment being
            // output (given the look-ahead): the windows cross-fade from the shifted note to the
            // dry signal and back
            let voiced = a.voiced_at(m.pos as u64);
            self.unvoiced = if voiced { 0 } else { self.unvoiced.saturating_add(1) };
            let mut dry = !voiced && (self.unvoiced > PAUSE_GRAINS || a.noise.at(m.pos as u64));
            dry &= self.next >= 0.0 && self.next + m.period as f64 + 2.0 <= a.t as f64 - 1.0;
            if dry {
                m = Mark { pos: self.next, period: self.last_mark.map_or(m.period, |l| l.period) };
            }
            let p = m.period as f64;
            // Grains follow each other a whole number of cycles apart in the input (the same
            // cycle again, the next, or one skipped), so each continues the one before. Where
            // the marks change their place in the cycle (placed again at an onset or a leap),
            // the grain is moved by the difference so it still continues the waveform rather
            // than overlapping it out of step for a moment (a comb-filtered blip)
            if let Some(l) = self.last_mark.filter(|l| !dry && l.pos != m.pos) {
                let lp = l.period as f64;
                let gap = m.pos - l.pos;
                let off = gap - (gap / lp).round() * lp;
                if off.abs() > MARK_SLIP * lp {
                    self.next += off;
                }
            }
            self.last_mark = Some(m);
            let reshape = spectral && formant.ln().abs() > FORMANT_EXACT;
            // How far ahead the grain is laid down. A reshaped grain reaches further (its
            // filter's tail) once the voice is reshaping; the first one is laid down like a
            // plain grain and its faint head trimmed, so starting to move the formants never
            // moves a grain in time.
            let half = if spectral { if reshape && self.reshaping { SPECTRAL_REACH * p } else { p } } else { p / formant };
            if self.next - half > uf + 1.0 {
                break;
            }
            // A grain whose body would start in the past (a longer cycle has arrived) is
            // narrowed around its place rather than moved later, which would leave a hole; only
            // with too little room left is it moved, by as little as it takes (a spectral
            // grain's tail beyond its two periods is trimmed instead)
            let body = if spectral { p } else { half };
            let room = self.next - (uf + 1.0);
            let narrow = MIN_NARROW * body;
            if room < narrow {
                self.next += narrow - room;
            }
            let body_now = body.min(self.next - (uf + 1.0)).max(1.0);
            let start = (self.next - half).ceil().max(uf + 1.0) as u64;
            let mut end = (self.next + half).floor() as u64;
            let reach = if reshape { fs.as_deref_mut().and_then(|s| s.render(a, m, formant)) } else { None };
            self.reshaping = reach.is_some();
            match (reach, fs.as_deref()) {
                (Some(reach), Some(s)) => {
                    end = (self.next + reach as f64).floor() as u64;
                    // A trimmed head fades in over a quarter period
                    let trimmed = (self.next - reach as f64) < start as f64 - 1.0;
                    let fade = (0.25 * p).max(1.0);
                    for j in start..=end {
                        let mut y = s.at(j as f64 - self.next, reach);
                        let k = (j - start) as f64;
                        if trimmed && k < fade {
                            y *= (0.5 - 0.5 * (std::f64::consts::PI * k / fade).cos()) as f32;
                        }
                        self.acc[j as usize & self.mask] += y;
                    }
                }
                _ => {
                    // Copied (and, without a spectral shifter, resampled) as it was sung; a
                    // spectral voice keeps two periods here so it lines up with its reshaped
                    // grains
                    let (half, formant) = if spectral { (p, 1.0) } else { (half, formant) };
                    // The rising side may be narrowed (see above); the falling side is whole
                    let rise = half.min(body_now);
                    let start = (self.next - rise).ceil().max(uf + 1.0) as u64;
                    let end = (self.next + half).floor() as u64;
                    for j in start..=end {
                        let rel = j as f64 - self.next;
                        let w = 0.5 + 0.5 * (std::f64::consts::PI * rel / if rel < 0.0 { rise } else { half }).cos();
                        let src = m.pos + rel * formant;
                        self.acc[j as usize & self.mask] += (w as f32) * a.sample(src);
                    }
                }
            }
            self.written = self.written.max(end);
            #[cfg(feature = "lab")]
            lab::record(lab::Grain { at: self.next, mark: m.pos, period: m.period, spacing: if voiced { spacing(p) } else { p }, voiced, guide: a.period });
            self.next += if voiced { spacing(p) } else { p };
        }
        let i = u as usize & self.mask;
        let out = self.acc[i];
        self.acc[i] = 0.0;
        out
    }
}

/// Grain trace for the vocal lab harness (feature `lab`; never in plugins).
#[cfg(feature = "lab")]
pub mod lab {
    use std::sync::Mutex;

    /// One grain laid down: output time, its mark (input time) and period, the spacing to the
    /// next grain, whether it counted as voiced, and the detector's guide period then.
    #[derive(Debug, Clone, Copy)]
    pub struct Grain {
        pub at: f64,
        pub mark: f64,
        pub period: f32,
        pub spacing: f64,
        pub voiced: bool,
        pub guide: f32,
    }

    static TRACE: Mutex<Option<Vec<Grain>>> = Mutex::new(None);

    pub fn start() {
        *TRACE.lock().unwrap() = Some(Vec::new());
    }

    pub fn take() -> Vec<Grain> {
        TRACE.lock().unwrap().take().unwrap_or_default()
    }

    pub(super) fn record(g: Grain) {
        if let Some(v) = TRACE.lock().unwrap().as_mut() {
            v.push(g);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pitch::Yin;

    const SR: f32 = 48_000.0;

    fn voice_tone(f: f32, t: f32) -> f32 {
        (1..8).map(|k| (std::f32::consts::TAU * f * k as f32 * t).sin() / k as f32).sum::<f32>() * 0.2
    }

    /// Runs a tone through one voice and measures the output pitch and level.
    fn shift(f: f32, ratio: f32, formant: f32) -> (f32, f32, f32) {
        let mut a = Analysis::new(SR, SR / 70.0);
        let mut v = Voice::new(&a);
        let mut out = Vec::new();
        let mut input = Vec::new();
        for i in 0..SR as usize {
            let x = voice_tone(f, i as f32 / SR);
            a.set_period(Some(SR / f));
            a.push(x);
            input.push(x);
            out.push(v.process(&a, ratio, formant));
        }
        let mut yin = Yin::new(SR, 60.0, 2000.0);
        let mut freq = 0.0;
        for &s in &out[SR as usize / 2..] {
            if let Some(d) = yin.push(s) {
                freq = d.freq.unwrap_or(0.0);
            }
        }
        let rms = |x: &[f32]| (x.iter().map(|v| v * v).sum::<f32>() / x.len() as f32).sqrt();
        (freq, rms(&out[SR as usize / 2..]), rms(&input[SR as usize / 2..]))
    }

    #[test]
    fn reading_between_samples_keeps_the_treble() {
        // A tone read at every offset between samples, against the tone itself there
        for hz in [1000.0f64, 6000.0, 10_000.0, 14_000.0] {
            let w = std::f64::consts::TAU * hz / SR as f64;
            let mut a = Analysis::new(SR, 400.0);
            for i in 0..4000 {
                a.push((w * i as f64).sin() as f32);
            }
            let worst = (0..2000).map(|k| 3000.0 + k as f64 * 0.37).map(|pos| (a.sample(pos) as f64 - (w * pos).sin()).abs()).fold(0.0, f64::max);
            assert!(worst < 0.05, "{hz} Hz: off by {worst}");
        }
    }

    #[test]
    fn shifts_pitch_by_the_ratio() {
        for (f, ratio) in [(220.0, 1.5), (220.0, 2.0), (200.0, 0.75), (150.0, 1.25)] {
            let (got, out, inp) = shift(f, ratio, 1.0);
            assert!((got / (f * ratio) - 1.0).abs() < 0.01, "{f} x {ratio}: {got}");
            assert!(out > inp * 0.4 && out < inp * 2.5, "level {out} vs {inp}");
        }
    }

    #[test]
    fn unity_ratio_keeps_the_pitch() {
        let (got, out, inp) = shift(220.0, 1.0, 1.0);
        assert!((got / 220.0 - 1.0).abs() < 0.005, "{got}");
        assert!((out / inp - 1.0).abs() < 0.3, "{out} {inp}");
    }

    #[test]
    fn formant_shift_keeps_the_pitch() {
        let (got, ..) = shift(220.0, 1.0, 1.4);
        assert!((got / 220.0 - 1.0).abs() < 0.01, "{got}");
    }

    #[test]
    fn marks_measure_each_cycle_despite_a_wrong_guide_and_twin_peaks() {
        // Two near-equal peaks per cycle (strong second harmonic), and a guide that is 6 %
        // off and jitters: the marks still land one true period apart
        let f = 180.0;
        let mut a = Analysis::new(SR, SR / 70.0);
        for i in 0..SR as usize / 2 {
            let t = i as f32 / SR;
            let x = (std::f32::consts::TAU * f * t).sin() * 0.3 + (std::f32::consts::TAU * 2.0 * f * t + 0.3).sin() * 0.28;
            if i % 144 == 0 {
                let wobble = if (i / 144) % 2 == 0 { 1.06 } else { 0.97 };
                a.set_period(Some(SR / f * wobble));
            }
            a.push(x);
        }
        let marks: Vec<Mark> = (0..60).map(|k| a.marks[(a.mark_head + MARKS - k) % MARKS]).collect();
        let true_period = SR / f;
        for m in &marks {
            assert!((m.period / true_period - 1.0).abs() < 0.004, "{} vs {true_period}", m.period);
        }
        for w in marks.windows(2) {
            let d = (w[0].pos - w[1].pos) as f32;
            assert!((d - true_period).abs() <= 1.0, "{d}");
        }
    }

    #[test]
    fn a_target_period_holds_the_pitch_of_a_gliding_voice() {
        let mut a = Analysis::new(SR, SR / 70.0);
        let mut v = Voice::new(&a);
        let mut phase = 0.0f32;
        let mut out = Vec::new();
        let n = SR as usize * 2;
        for i in 0..n {
            let f = 180.0 + 80.0 * i as f32 / n as f32;
            phase = (phase + f / SR).fract();
            let x = (1..6).map(|k| (std::f32::consts::TAU * phase * k as f32).sin() / k as f32).sum::<f32>() * 0.2;
            if i % 144 == 0 {
                a.set_period(Some(SR / f));
            }
            a.push(x);
            out.push(v.process_shift(&a, Shift::Period(SR / 220.0), 1.0));
        }
        for part in [&out[SR as usize / 2..SR as usize], &out[SR as usize * 3 / 2..]] {
            let mut yin = Yin::new(SR, 60.0, 2000.0);
            let mut found = Vec::new();
            for &s in part {
                if let Some(d) = yin.push(s) {
                    found.extend(d.freq);
                }
            }
            found.sort_by(f32::total_cmp);
            let got = found[found.len() / 2];
            assert!((got / 220.0 - 1.0).abs() < 0.005, "{got}");
        }
    }

    /// A vowel: a 150 Hz pulse train through three resonances. Returns the samples and its
    /// envelope's magnitude at a frequency.
    fn vowel(n: usize) -> (Vec<f32>, impl Fn(f64) -> f64) {
        let res = [(700.0, 90.0), (1220.0, 110.0), (2600.0, 160.0)];
        let coefs: Vec<(f64, f64)> = res
            .iter()
            .map(|&(f, b): &(f64, f64)| {
                let r = (-std::f64::consts::PI * b / SR as f64).exp();
                (2.0 * r * (std::f64::consts::TAU * f / SR as f64).cos(), -r * r)
            })
            .collect();
        let mut st = [(0.0f64, 0.0f64); 3];
        let period = SR as f64 / 150.0;
        let mut out = Vec::with_capacity(n);
        for i in 0..n {
            let x = if (i as f64 % period) < 1.0 { 1.0 } else { 0.0 };
            let mut v = x;
            for (k, &(a1, a2)) in coefs.iter().enumerate() {
                let y = v + a1 * st[k].0 + a2 * st[k].1;
                st[k] = (y, st[k].0);
                v = y;
            }
            out.push(v as f32 * 0.02);
        }
        let env = move |f: f64| {
            let w = std::f64::consts::TAU * f / SR as f64;
            coefs.iter().fold(1.0, |acc, &(a1, a2)| {
                let (re, im) = (1.0 - a1 * w.cos() - a2 * (2.0 * w).cos(), a1 * w.sin() + a2 * (2.0 * w).sin());
                acc / (re * re + im * im).sqrt()
            })
        };
        (out, env)
    }

    /// How far (dB, standard deviation) the output's harmonics stray from the vowel's envelope
    /// moved by `formant`, and the output's pitch.
    fn formant_error(spectral: bool, formant: f32) -> (f64, f32) {
        let n = SR as usize * 2;
        let (input, env) = vowel(n);
        let mut a = Analysis::new(SR, SR / 70.0);
        let mut v = Voice::new(&a);
        let mut fs = FormantShifter::new(SR, a.max_period());
        let mut out = Vec::with_capacity(n);
        for &x in &input {
            a.set_period(Some(SR / 150.0));
            a.push(x);
            out.push(if spectral { v.process_shift_with(&a, Shift::Ratio(1.0), formant, &mut fs) } else { v.process(&a, 1.0, formant) });
        }
        let part = &out[SR as usize..];
        let len = part.len() as f64;
        let mut errs = Vec::new();
        for h in 1..=30 {
            let f = 150.0 * h as f64;
            let w = std::f64::consts::TAU * f / SR as f64;
            let (mut re, mut im) = (0.0, 0.0);
            for (i, &s) in part.iter().enumerate() {
                let win = 0.5 - 0.5 * (std::f64::consts::TAU * i as f64 / len).cos();
                re += s as f64 * win * (w * i as f64).cos();
                im += s as f64 * win * (w * i as f64).sin();
            }
            let got = 20.0 * (re * re + im * im).sqrt().max(1e-12).log10();
            let want = 20.0 * env(f / formant as f64).log10();
            errs.push((got - want, want));
        }
        // Harmonics within 30 dB of the strongest (the ones you hear)
        let top = errs.iter().map(|e| e.1).fold(f64::MIN, f64::max);
        let d: Vec<f64> = errs.iter().filter(|e| e.1 > top - 30.0).map(|e| e.0).collect();
        let mean = d.iter().sum::<f64>() / d.len() as f64;
        let sd = (d.iter().map(|x| (x - mean).powi(2)).sum::<f64>() / d.len() as f64).sqrt();
        let mut yin = Yin::new(SR, 60.0, 2000.0);
        let mut found = Vec::new();
        for &s in part {
            if let Some(d) = yin.push(s) {
                found.extend(d.freq);
            }
        }
        found.sort_by(f32::total_cmp);
        (sd, found[found.len() / 2])
    }

    /// Breath noise under a voiced pitch: how much the output's loudness pulses with the pitch
    /// period (max over min of the power at each point of the cycle). Pulsing noise is what
    /// sounds buzzy and metallic.
    fn noise_pulsing(spectral: bool, formant: f32, ratio: f32) -> f64 {
        let n = SR as usize * 3;
        let mut a = Analysis::new(SR, SR / 70.0);
        let mut v = Voice::new(&a);
        let mut fs = FormantShifter::new(SR, a.max_period());
        let mut seed = 12345u32;
        let period = SR as f64 / 150.0;
        let out_period = period / ratio as f64;
        let mut bins = vec![0.0f64; 32];
        let mut counts = vec![0usize; 32];
        for i in 0..n {
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            let x = (seed >> 8) as f32 / (1u32 << 24) as f32 - 0.5;
            a.set_period(Some(period as f32));
            a.push(x * 0.2);
            let y = if spectral { v.process_shift_with(&a, Shift::Ratio(ratio), formant, &mut fs) } else { v.process(&a, ratio, formant) } as f64;
            if i > SR as usize {
                // The grains land one output period apart; fold onto that cycle
                let ph = ((i - a.latency()) as f64 / out_period).fract();
                let b = (ph * 32.0) as usize % 32;
                bins[b] += y * y;
                counts[b] += 1;
            }
        }
        let p: Vec<f64> = bins.iter().zip(&counts).map(|(s, &c)| s / c.max(1) as f64).collect();
        let (lo, hi) = (p.iter().cloned().fold(f64::MAX, f64::min), p.iter().cloned().fold(0.0, f64::max));
        hi / lo.max(1e-12)
    }

    #[test]
    fn spectral_formant_shift_follows_the_moved_envelope() {
        for formant in [0.8, 1.25, 1.5] {
            let (resampled, _) = formant_error(false, formant);
            let (spectral, pitch) = formant_error(true, formant);
            let (pr, ps) = (noise_pulsing(false, formant, 1.0), noise_pulsing(true, formant, 1.0));
            eprintln!("formant {formant}: envelope error resampled {resampled:.2} dB, spectral {spectral:.2} dB; noise pulsing {pr:.2} vs {ps:.2}; pitch {pitch:.1}");
            assert!(spectral < 2.0, "{formant}: {spectral}");
            assert!((pitch / 150.0 - 1.0).abs() < 0.01, "{pitch}");
        }
        // Unmoved, the spectral voice copies its grains as they were
        let (unity, _) = formant_error(true, 1.0);
        assert!(unity < 1.5, "{unity}");
    }

    /// A vowel whose formant (and pitch ratio) change as it plays: the deepest dip of the
    /// output's level (2.5 ms windows, against the median) and the largest pitch-period error
    /// (zero crossings of the fundamental, relative), during the changes.
    fn transitions(spectral: bool, formant_at: impl Fn(usize) -> f32, ratio_at: impl Fn(usize) -> f32) -> (f32, f32) {
        let n = SR as usize * 3;
        let (input, _) = vowel(n);
        let mut a = Analysis::with_latency(SR, SR / 70.0, latency_with(SR / 70.0, 0.5), 0.5);
        let mut v = Voice::new(&a);
        let mut fs = FormantShifter::new(SR, a.max_period());
        let mut out = Vec::with_capacity(n);
        for (i, &x) in input.iter().enumerate() {
            a.set_period(Some(SR / 150.0));
            a.push(x);
            let (f, r) = (formant_at(i), ratio_at(i));
            out.push(if spectral { v.process_shift_with(&a, Shift::Ratio(r), f, &mut fs) } else { v.process_shift(&a, Shift::Ratio(r), f) });
        }
        let part = &out[SR as usize / 2..];
        let w = (4.0 * SR / 150.0).round() as usize;
        // Each cycle's level against the quieter of its neighbours four cycles away (a level
        // that simply changes with the formant isn't a dip)
        let levels: Vec<f32> = part.chunks(w).map(|c| (c.iter().map(|v| v * v).sum::<f32>() / c.len() as f32).sqrt()).collect();
        let dip = (4..levels.len() - 4).map(|i| levels[i] / levels[i - 4].min(levels[i + 4]).max(1e-9)).fold(f32::MAX, f32::min);
        // The fundamental's period, cycle by cycle, against its neighbours' median (a gap or a
        // pushed grain shows as one long cycle)
        let lp = 1.0 - (-std::f32::consts::TAU * 180.0 / SR).exp();
        let mut st = [0.0f32; 6];
        let mut last: Option<usize> = None;
        let mut periods = Vec::new();
        let mut prev = 0.0f32;
        for (i, &x) in part.iter().enumerate() {
            let mut v = x;
            for s in st.iter_mut() {
                *s += (v - *s) * lp;
                v = *s;
            }
            if prev <= 0.0 && v > 0.0 {
                if let Some(l) = last {
                    periods.push((i - l) as f32);
                }
                last = Some(i);
            }
            prev = v;
        }
        let mut worst = 0.0f32;
        for k in 4..periods.len().saturating_sub(4) {
            let mut near: Vec<f32> = periods[k - 4..k].iter().chain(&periods[k + 1..k + 5]).cloned().collect();
            near.sort_by(f32::total_cmp);
            let m = (near[3] + near[4]) / 2.0;
            worst = worst.max((periods[k] / m - 1.0).abs());
        }
        let _ = &ratio_at;
        (dip, worst)
    }

    #[test]
    fn formant_changes_play_smoothly() {
        let q = SR as usize / 8;
        type Curve = Box<dyn Fn(usize) -> f32>;
        let cases: [(&str, Curve, Curve); 6] = [
            ("steady (baseline)", Box::new(|_| 1.0), Box::new(|_| 1.0)),
            ("steady 0.8 (baseline)", Box::new(|_| 0.8), Box::new(|_| 1.0)),
            ("formant steps 1 / 0.7 / 1.4", Box::new(move |i| [1.0, 0.7, 1.0, 1.4][(i / q) % 4]), Box::new(|_| 1.0)),
            ("formant sweep 0.6..1.6", Box::new(|i| 1.1 + 0.5 * (i as f32 / SR * 3.0).sin()), Box::new(|_| 1.0)),
            ("pitch steps, formant follows", Box::new(move |i| [1.0, 1.12, 0.89, 1.06][(i / q) % 4]), Box::new(move |i| [1.0, 1.12, 0.89, 1.06][(i / q) % 4])),
            ("formant crossing 1 (vibrato)", Box::new(|i| (0.3 / 12.0 * (i as f32 / SR * std::f32::consts::TAU * 5.5).sin()).exp2()), Box::new(|_| 1.0)),
        ];
        for (name, f, r) in &cases {
            let (dip_old, jit_old) = transitions(false, f, r);
            let (dip_new, jit_new) = transitions(true, f, r);
            eprintln!("{name:32} resampled: dip {dip_old:.2}, period error {jit_old:.3}   spectral: dip {dip_new:.2}, period error {jit_new:.3}");
            // Formant changes never move a grain in time or leave a hole
            assert!(jit_new < 0.02, "{name}: period error {jit_new}");
            assert!(dip_new > 0.75, "{name}: dip {dip_new}");
        }
    }

    /// A steady, bright voice (period not a whole number of samples) through one voice:
    /// how far below the harmonics the rest of the spectrum sits (dB, up to 10 kHz). A perfectly
    /// periodic output has nothing between its harmonics; cycle-to-cycle jitter and rough grain
    /// joins fill the gaps with noise, which sounds buzzy and synthetic.
    fn harmonic_purity(f: f64, shift: Shift, formant: f32, spectral: bool) -> f64 {
        purity_of(f, shift, formant, spectral, 4.0, |t|(1..40).map(|k| (std::f64::consts::TAU * f * k as f64 * t + k as f64 * 0.7).sin() / (k as f64).powf(0.8)).sum::<f64>() * 0.05)
    }

    /// A pulse-like voice (as sung: one sharp excitation per cycle through resonances that ring
    /// and die away) at `f`.
    fn pulse_vowel(f: f64) -> impl Fn(f64) -> f64 {
        move |t: f64| {
            let ph = (t * f).fract() / f;
            [(650.0, 80.0, 1.0), (1100.0, 90.0, 0.6), (2500.0, 140.0, 0.25), (3400.0, 200.0, 0.12)]
                .iter()
                .map(|&(fr, bw, g): &(f64, f64, f64)| {
                    // Each resonance rings from every pulse (sum the last few so the tails overlap)
                    (0..4).map(|k| ph + k as f64 / f).map(|d| g * (-std::f64::consts::PI * bw * d).exp() * (std::f64::consts::TAU * fr * d).sin()).sum::<f64>()
                })
                .sum::<f64>()
                * 0.1
        }
    }

    /// The purity (see [`harmonic_purity`]) of `input` run through a voice, counting what lies
    /// within `win` Hz of a harmonic as the harmonic.
    fn purity_of(f: f64, shift: Shift, formant: f32, spectral: bool, win: f64, input: impl Fn(f64) -> f64) -> f64 {
        let n = SR as usize * 3;
        let mut a = Analysis::new(SR, SR / 70.0);
        let mut v = Voice::new(&a);
        let mut fs = FormantShifter::new(SR, a.max_period());
        let mut out = Vec::with_capacity(n);
        for i in 0..n {
            let t = i as f64 / SR as f64;
            let x = input(t);
            a.set_period(Some(SR / f as f32));
            a.push(x as f32);
            out.push(if spectral { v.process_shift_with(&a, shift, formant, &mut fs) } else { v.process_shift(&a, shift, formant) } as f64);
        }
        let f_out = match shift {
            Shift::Ratio(r) => f * r as f64,
            Shift::Period(p) => SR as f64 / p as f64,
        };
        let part = &out[SR as usize..SR as usize * 3];
        let m = part.len();
        let mut planner = realfft::RealFftPlanner::<f64>::new();
        let fft = planner.plan_fft_forward(m);
        let mut buf: Vec<f64> = part.iter().enumerate().map(|(i, &s)| s * (0.5 - 0.5 * (std::f64::consts::TAU * i as f64 / m as f64).cos())).collect();
        let mut spec = fft.make_output_vec();
        fft.process(&mut buf, &mut spec).unwrap();
        let hz = SR as f64 / m as f64;
        let (mut harm, mut rest) = (0.0, 0.0);
        for (k, c) in spec.iter().enumerate() {
            let fk = k as f64 * hz;
            if !(60.0..10_000.0).contains(&fk) {
                continue;
            }
            let h = (fk / f_out).round();
            if h >= 1.0 && (fk - h * f_out).abs() <= win {
                harm += c.norm_sqr();
            } else {
                rest += c.norm_sqr();
            }
        }
        10.0 * (harm / rest.max(1e-30)).log10()
    }

    #[test]
    fn shifted_voices_stay_periodic() {
        // Periods that aren't whole numbers of samples (most are): with marks on whole samples
        // each output cycle's length jittered by up to half a sample, which left as little as
        // 0 to 20 dB between the harmonics and the noise (a buzzy, synthetic sound)
        for f in [110.3, 220.7, 331.1, 452.9] {
            let mut row = format!("{f:6.1} Hz:");
            for (name, shift, formant) in [
                ("x1", Shift::Ratio(1.0), 1.0),
                ("+30c", Shift::Ratio((0.3f32 / 12.0).exp2()), 1.0),
                ("-70c", Shift::Ratio((-0.7f32 / 12.0).exp2()), 1.0),
                ("+5st", Shift::Ratio((5.0f32 / 12.0).exp2()), 1.0),
                ("hard", Shift::Period(SR / (f as f32 * 1.017)), 1.0),
                ("formant+3", Shift::Ratio(1.0), (3.0f32 / 12.0).exp2()),
            ] {
                let p = harmonic_purity(f, shift, formant, true);
                row += &format!("  {name} {p:5.1}");
                assert!(p > 38.0, "{f} Hz {name}: {p:.1} dB");
            }
            eprintln!("{row}");
        }
    }

    #[test]
    fn vibrato_held_at_one_pitch_stays_clean() {
        // A pulse-like voice with a ±30 cent, 5.5 Hz vibrato, held at one pitch (hard tuning).
        // The harmonics still swell and fade at the vibrato's rate as they cross the formants
        // (sidebands within 13 Hz); beyond that the output should be clean. With marks on whole
        // samples the noise there was 25 to 33 dB down; between samples, 32 to 54 dB.
        for f in [147.3, 220.7, 296.1, 391.4, 523.9] {
            let shape = pulse_vowel(f);
            let input = move |t: f64| {
                // The vibrato bends time: the pulses come at the phase of a voice whose pitch
                // swings ±0.3 semitones
                let (k, rate) = (0.3 / 12.0 * std::f64::consts::LN_2, 5.5);
                let warped = t + k / (std::f64::consts::TAU * rate) * (1.0 - (std::f64::consts::TAU * rate * t).cos());
                shape(warped)
            };
            let p = purity_of(f, Shift::Period(SR / f as f32), 1.0, true, 13.0, input);
            eprintln!("{f:6.1} Hz vibrato, hard tuned: {p:5.1} dB");
            assert!(p > if f < 200.0 { 29.0 } else { 42.0 }, "{f} Hz: {p:.1} dB");
        }
    }

    /// Purity across the singing range (run by hand).
    #[test]
    #[ignore]
    fn purity_sweep() {
        let mut f = 100.0;
        while f < 700.0 {
            eprintln!("{f:6.1} Hz  period {:7.2}  x1 {:5.1}  +30c {:5.1}", SR as f64 / f, harmonic_purity(f, Shift::Ratio(1.0), 1.0, true), harmonic_purity(f, Shift::Ratio((0.3f32 / 12.0).exp2()), 1.0, true));
            f *= 1.037;
        }
    }

    #[test]
    fn voicing_applies_from_the_time_it_describes() {
        let mut a = Analysis::new(SR, SR / 70.0);
        for _ in 0..1000 {
            a.push(0.0);
        }
        a.set_period_at(Some(200.0), 400);
        a.set_period_at(None, 800);
        assert!(!a.voiced_at(300));
        assert!(a.voiced_at(500));
        assert!(!a.voiced_at(900));
    }

    /// A sung tone that turns into bright noise at `from` seconds, while the detector goes on
    /// reporting the note. Returns the input and the output, aligned.
    fn note_then_consonant(latency: usize, from: f32) -> (Vec<f32>, Vec<f32>) {
        let mut a = Analysis::with_latency(SR, 600.0, latency, 0.6);
        let mut v = Voice::new(&a);
        let mut seed = 3u32;
        let mut last = 0.0;
        let x: Vec<f32> = (0..(SR * (from + 0.3)) as usize)
            .map(|n| {
                let t = n as f32 / SR;
                seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                let white = seed as f32 / u32::MAX as f32 - 0.5;
                let hiss = 0.3 * (white - last);
                last = white;
                if t < from { voice_tone(200.0, t) } else { hiss }
            })
            .collect();
        let mut y: Vec<f32> = x
            .iter()
            .chain(std::iter::repeat_n(&0.0, latency))
            .map(|s| {
                if a.time().is_multiple_of(144) {
                    a.set_period(Some(SR / 200.0));
                }
                a.push(*s);
                v.process(&a, 1.19, 1.0)
            })
            .collect();
        y.drain(..latency);
        (x, y)
    }

    #[test]
    fn a_consonant_passes_dry_whatever_the_detector_says() {
        let latency = latency_with(600.0, 0.6);
        let (x, y) = note_then_consonant(latency, 0.5);
        let from = (0.515 * SR) as usize;
        let to = (0.75 * SR) as usize;
        let (mut e, mut all) = (0.0, 0.0);
        for i in from..to {
            e += (x[i] - y[i]).powi(2);
            all += x[i] * x[i];
        }
        // Lined up with the input to the sample, though the note before it was shifted
        assert!(e < 0.001 * all, "{:.1} dB", 10.0 * (e / all).log10());
    }

    #[test]
    fn noise_is_heard_within_milliseconds_without_look_ahead() {
        let mut a = Analysis::with_latency(SR, 600.0, 0, 0.6);
        let (x, _) = note_then_consonant(0, 0.5);
        let mut heard = None;
        for (n, s) in x.iter().enumerate() {
            if n % 144 == 0 {
                a.set_period(Some(SR / 200.0));
            }
            a.push(*s);
            if a.noise.latest() && heard.is_none() {
                heard = Some(n as f32 / SR - 0.5);
            }
        }
        let heard = heard.expect("noise heard");
        assert!((0.0..0.01).contains(&heard), "{heard}");
    }
}
