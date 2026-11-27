//! A program loudness meter for monitoring and logging (ITU-R BS.1770, EBU R 128, ATSC A/85).
//!
//! The signal is measured in 100 ms blocks of weighted mean square, summed over the measured
//! channels with the standard's channel weights (surrounds +1.5 dB, LFE left out). From the
//! blocks come Momentary (400 ms), Short Term (3 s in EBU mode, or the Short Time setting) and
//! three long-term values at once, so a log can hold all of them:
//!
//! - EBU: gated per BS.1770 (absolute gate at -70, relative gate 10 LU below the gated mean)
//! - LM1: the whole program, with only the absolute gate (so silence doesn't sink it)
//! - DIAL: only the blocks where dialog is detected (absolute gate as well)
//!
//! Loudness Range follows EBU Tech 3342 (3 s windows, -20 LU relative gate, 10th to 95th
//! percentile). True Peak uses 4x interpolation. Dynamic Range is the live Peak to Short-term
//! loudness Ratio (PSR): the highest True Peak over the Short Term window minus the Short Term
//! reading, so it shows how squashed the passage playing now is. Long-term values, the range, the
//! Over and Under counters, Max Short Term and the timer only advance while measuring; the meters
//! and the peak holds always run.
//!
//! Weightings other than K read in dB, a full-scale sine reading 0 (sine-referenced dBFS), except
//! Leq(M), which reads in dB SPL at the cinema calibration (a -20 dBFS sine at 2 kHz reads 85).
//!
//! The dialog detector is my own: speech has most of its energy between 300 Hz and 3 kHz, a deep
//! level swing between syllables and pauses, and its envelope moves at syllable rate (2-8 Hz).
//! When all of that holds over the last second, dialog is present (held briefly across pauses).

use craft_dsp::filter::{zpk, Biquad, BiquadState, Sos};
use craft_dsp::loudness::k_weighting;
use craft_dsp::truepeak::TruePeakDetector;
use num_complex::Complex64 as C;
use std::f64::consts::PI;

/// Up to 5.1 (L R C LFE Ls Rs); 5.0 is L R C Ls Rs.
pub const MAX_CHANNELS: usize = 6;
/// Length of a measurement block (seconds).
pub const BLOCK_S: f64 = 0.1;
/// Blocks kept for the Short Term window: two minutes, the longest Short Time.
const RING: usize = 1200;
const MOMENTARY_BLOCKS: usize = 4;
const EBU_SHORT_BLOCKS: usize = 30;
/// The absolute gate, in LUFS, and the same signal power as a plain mean-square level (dB).
const ABS_GATE_LUFS: f64 = -70.0;
const ABS_GATE: f64 = ABS_GATE_LUFS + 0.691;
const RELATIVE_GATE: f64 = 10.0;
const RANGE_GATE: f64 = 20.0;
/// BS.1770's power weight for the surround channels.
const SURROUND_WEIGHT: f64 = 1.41;
/// A Short Term warning stays lit until the level has been back inside the limit this long.
pub const WARNING_HOLD_S: f32 = 5.0;
/// Leq(M) in dB SPL is this far above sine-referenced dBFS.
const LEQ_M_SPL: f64 = 105.0;
/// Log rows are written once per this many blocks (one second).
const LOG_BLOCKS: u32 = 10;
/// DIAL counts a block this many blocks late, once the dialog detector's one-second window
/// covers it, and only if dialog was detected both then and when the block was measured (so
/// the edges of a dialog passage don't let the sound before or after it in).
const DIAL_DELAY: usize = 5;

/// Histogram of block levels (plain mean-square dB) for gating and the loudness range.
const HIST_MIN: f64 = -80.0;
const HIST_STEP: f64 = 0.1;
const HIST_BINS: usize = 1100;

/// The settings' ranges (the far end of Short Term Max, Short Term Min and Target is Off).
pub const ST_MAX_RANGE: (f32, f32) = (-36.0, -12.0);
pub const ST_MIN_RANGE: (f32, f32) = (-90.0, -12.0);
pub const TARGET_RANGE: (f32, f32) = (-33.0, -9.0);
pub const TP_MAX_RANGE: (f32, f32) = (-25.0, 0.0);
/// With Leq(M), Short Term Max and Min span these levels (dB SPL) instead, and the Target sits
/// this far above its LUFS value (-24 becomes 85).
pub const ST_MAX_SPL: (f32, f32) = (70.0, 92.0);
pub const ST_MIN_SPL: (f32, f32) = (42.0, 83.0);
pub const TARGET_SPL_OFFSET: f32 = 109.0;
/// A Long Term reading within this of the Target counts as on target.
pub const TARGET_TOLERANCE: f32 = 1.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Weighting {
    /// ITU-R BS.1770 K-weighting (LUFS).
    K,
    A,
    B,
    C,
    /// The cinema M-weighting (the ITU-R 468 curve with 0 dB at 2 kHz), in dB SPL.
    M,
    /// No weighting.
    Flat,
}

impl Weighting {
    pub const ALL: [Weighting; 6] = [Weighting::K, Weighting::A, Weighting::B, Weighting::C, Weighting::M, Weighting::Flat];

    fn index(self) -> usize {
        Self::ALL.iter().position(|w| *w == self).unwrap_or(0)
    }

    /// From a plain mean-square level (dB) to the reading.
    fn offset(self) -> f64 {
        match self {
            Weighting::K => -0.691,
            Weighting::M => 10.0 * 2f64.log10() + LEQ_M_SPL,
            _ => 10.0 * 2f64.log10(),
        }
    }

    pub fn is_spl(self) -> bool {
        self == Weighting::M
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Method {
    Ebu,
    Lm1,
    Dial,
}

impl Method {
    pub const ALL: [Method; 3] = [Method::Ebu, Method::Lm1, Method::Dial];

    pub fn index(self) -> usize {
        self as usize
    }
}

/// Which channels are measured. Not every choice exists in every layout (see
/// [`Channels::available`]); one that doesn't measures them all.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Channels {
    All,
    LeftRight,
    Left,
    Right,
    Center,
    Lfe,
    Surrounds,
}

impl Channels {
    /// The choices that make sense for a layout of `channels` channels.
    pub fn available(channels: usize) -> &'static [Channels] {
        use Channels::*;
        match channels {
            1 => &[All],
            2 => &[All, Left, Right],
            5 => &[All, LeftRight, Left, Right, Center, Surrounds],
            6 => &[All, LeftRight, Left, Right, Center, Lfe, Surrounds],
            _ => &[All],
        }
    }

    /// Loudness weight of each channel (0 = not measured) and which channels count for True
    /// Peak.
    fn weights(self, channels: usize) -> ([f64; MAX_CHANNELS], [bool; MAX_CHANNELS]) {
        let sel = if Self::available(channels).contains(&self) { self } else { Channels::All };
        let mut w = [0.0; MAX_CHANNELS];
        let mut tp = [false; MAX_CHANNELS];
        let mut pick = |list: &[usize], gain: f64| {
            for &c in list {
                w[c] = gain;
                tp[c] = true;
            }
        };
        // 5.0: L R C Ls Rs; 5.1: L R C LFE Ls Rs
        let surrounds: &[usize] = if channels == 6 { &[4, 5] } else { &[3, 4] };
        match (sel, channels) {
            (Channels::All, 1) => pick(&[0], 1.0),
            (Channels::All, 2) | (Channels::LeftRight, _) => pick(&[0, 1], 1.0),
            (Channels::All, _) => {
                pick(&[0, 1, 2], 1.0);
                pick(surrounds, SURROUND_WEIGHT);
                if channels == 6 {
                    // The LFE has no loudness weight but counts for True Peak
                    tp[3] = true;
                }
            }
            (Channels::Left, _) => pick(&[0], 1.0),
            (Channels::Right, _) => pick(&[1], 1.0),
            (Channels::Center, _) => pick(&[2], 1.0),
            (Channels::Lfe, _) => pick(&[3], 1.0),
            (Channels::Surrounds, _) => pick(surrounds, 1.0),
        }
        (w, tp)
    }
}

/// A pre-filter: corner frequency (Hz) and 12 dB/octave (`true`) or 6 dB/octave.
pub type PreFilter = Option<(f32, bool)>;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MeterSettings {
    pub method: Method,
    pub weighting: Weighting,
    pub channels: Channels,
    /// The Short Term window in LM1 and DIAL modes (seconds; EBU always uses 3).
    pub short_s: f32,
    pub hpf: PreFilter,
    pub lpf: PreFilter,
    /// Warning limits in the meter's units (Off = `None`).
    pub st_max: Option<f32>,
    pub st_min: Option<f32>,
    pub tp_max: f32,
}

impl Default for MeterSettings {
    fn default() -> Self {
        Self { method: Method::Ebu, weighting: Weighting::K, channels: Channels::All, short_s: 3.0, hpf: None, lpf: None, st_max: None, st_min: None, tp_max: -1.0 }
    }
}

impl MeterSettings {
    fn short_blocks(&self) -> usize {
        match self.method {
            Method::Ebu => EBU_SHORT_BLOCKS,
            _ => ((self.short_s as f64 / BLOCK_S).round() as usize).clamp(MOMENTARY_BLOCKS, RING),
        }
    }
}

/// A Short Term Max setting (LUFS scale) in the units of a weighting.
pub fn st_max_in(value: f32, weighting: Weighting) -> f32 {
    rescale(value, ST_MAX_RANGE, ST_MAX_SPL, weighting)
}

/// A Short Term Min setting (LUFS scale) in the units of a weighting.
pub fn st_min_in(value: f32, weighting: Weighting) -> f32 {
    rescale(value, ST_MIN_RANGE, ST_MIN_SPL, weighting)
}

/// A Target setting (LUFS scale) in the units of a weighting.
pub fn target_in(value: f32, weighting: Weighting) -> f32 {
    if weighting.is_spl() {
        value + TARGET_SPL_OFFSET
    } else {
        value
    }
}

fn rescale(value: f32, from: (f32, f32), spl: (f32, f32), weighting: Weighting) -> f32 {
    if weighting.is_spl() {
        spl.0 + (value - from.0) / (from.1 - from.0) * (spl.1 - spl.0)
    } else {
        value
    }
}

/// Everything the meter shows. Levels are in the weighting's units; `NEG_INFINITY` means
/// nothing has been measured yet.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Readings {
    pub momentary: f32,
    pub short_term: f32,
    /// EBU, LM1 and DIAL.
    pub long_term: [f32; 3],
    /// Loudness Range (LU).
    pub range: f32,
    /// Dynamic Range: the live Peak to Short-term loudness Ratio (LU; dB with the other
    /// weightings). `NEG_INFINITY` in silence.
    pub psr: f32,
    /// The highest True Peak in the latest block, and the hold (dBTP).
    pub true_peak: f32,
    pub true_peak_max: f32,
    pub momentary_max: f32,
    pub short_term_max: f32,
    /// Time measured since the last reset.
    pub seconds: f64,
    pub overs: u32,
    pub unders: u32,
    /// Short Term Max and Min warnings (each held for 5 s), and the True Peak Max warning (held
    /// until the True Peak hold is cleared).
    pub over: bool,
    pub under: bool,
    pub tp_over: bool,
    /// Dialog is being detected.
    pub dialog: bool,
}

impl Default for Readings {
    fn default() -> Self {
        let none = f32::NEG_INFINITY;
        Self {
            momentary: none,
            short_term: none,
            long_term: [none; 3],
            range: 0.0,
            psr: none,
            true_peak: none,
            true_peak_max: none,
            momentary_max: none,
            short_term_max: none,
            seconds: 0.0,
            overs: 0,
            unders: 0,
            over: false,
            under: false,
            tp_over: false,
            dialog: false,
        }
    }
}

impl Readings {
    pub fn long_term_for(&self, method: Method) -> f32 {
        self.long_term[method.index()]
    }

    /// Peak to Loudness Ratio: the True Peak hold above the Long Term reading (LU).
    pub fn plr(&self, method: Method) -> f32 {
        let lt = self.long_term_for(method);
        if lt.is_finite() && self.true_peak_max.is_finite() {
            self.true_peak_max - lt
        } else {
            f32::NEG_INFINITY
        }
    }
}

/// One line of the log: one second of measurement.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LogRow {
    /// Measured time at the end of the second.
    pub seconds: f64,
    pub momentary: f32,
    pub short_term: f32,
    pub long_term: [f32; 3],
    pub range: f32,
    /// Dynamic Range (PSR) at the end of the second.
    pub psr: f32,
    /// The highest True Peak during the second, and the hold.
    pub true_peak: f32,
    pub true_peak_max: f32,
    pub momentary_max: f32,
    pub short_term_max: f32,
    /// Warnings that were lit at any time during the second.
    pub over: bool,
    pub under: bool,
    pub tp_over: bool,
    pub dialog: bool,
}

pub struct Meter {
    sample_rate: f64,
    layout: usize,
    settings: MeterSettings,
    /// Weighting filters for every weighting, designed up front.
    weights: [Sos; 6],
    wstate: [[BiquadState; 4]; MAX_CHANNELS],
    pre: [Option<Biquad>; 2],
    pre_state: [[BiquadState; 2]; MAX_CHANNELS],
    gain: [f64; MAX_CHANNELS],
    tp_on: [bool; MAX_CHANNELS],
    tp: [TruePeakDetector; MAX_CHANNELS],
    block_len: usize,
    fill: usize,
    block_sum: f64,
    tp_block: f32,
    ring: Vec<f64>,
    /// Each block's highest True Peak (linear), alongside `ring`, for the Dynamic Range.
    tp_ring: Vec<f32>,
    ring_pos: usize,
    blocks_seen: usize,
    /// Gating histogram of 400 ms blocks: count and summed mean square per bin.
    gate_count: Vec<u32>,
    gate_sum: Vec<f64>,
    range_count: Vec<u32>,
    lm1: (f64, u64),
    dial: (f64, u64),
    /// Blocks waiting for DIAL: mean square (0 if gated out) and whether dialog was detected.
    dial_delay: [(f64, bool); DIAL_DELAY],
    dial_pos: usize,
    dialog: DialogDetector,
    over_hold: f32,
    under_hold: f32,
    readings: Readings,
    log_blocks: u32,
    log_row: LogRow,
    pending: Option<LogRow>,
}

impl Meter {
    /// A meter for `layout` channels (1, 2, 5 or 6). Allocates: call it outside the audio
    /// thread.
    pub fn new(sample_rate: f64, layout: usize) -> Self {
        let mut weights = [Sos::identity(); 6];
        for w in Weighting::ALL {
            weights[w.index()] = design_weighting(w, sample_rate);
        }
        let settings = MeterSettings::default();
        let (gain, tp_on) = settings.channels.weights(layout);
        Self {
            sample_rate,
            layout,
            settings,
            weights,
            wstate: Default::default(),
            pre: [None; 2],
            pre_state: Default::default(),
            gain,
            tp_on,
            tp: Default::default(),
            block_len: ((sample_rate * BLOCK_S) as usize).max(1),
            fill: 0,
            block_sum: 0.0,
            tp_block: 0.0,
            ring: vec![0.0; RING],
            tp_ring: vec![0.0; RING],
            ring_pos: 0,
            blocks_seen: 0,
            gate_count: vec![0; HIST_BINS],
            gate_sum: vec![0.0; HIST_BINS],
            range_count: vec![0; HIST_BINS],
            lm1: (0.0, 0),
            dial: (0.0, 0),
            dial_delay: [(0.0, false); DIAL_DELAY],
            dial_pos: 0,
            dialog: DialogDetector::new(sample_rate),
            over_hold: 0.0,
            under_hold: 0.0,
            readings: Readings::default(),
            log_blocks: 0,
            log_row: blank_row(),
            pending: None,
        }
    }

    pub fn layout(&self) -> usize {
        self.layout
    }

    pub fn readings(&self) -> &Readings {
        &self.readings
    }

    /// Applies new settings (allocation-free). Changing what is measured doesn't clear the
    /// measurement: press Reset for that.
    pub fn set(&mut self, s: &MeterSettings) {
        if *s == self.settings {
            return;
        }
        if (s.hpf, s.lpf) != (self.settings.hpf, self.settings.lpf) {
            let sr = self.sample_rate;
            self.pre = [s.hpf.map(|(f, steep)| high_pass(f as f64, steep, sr)), s.lpf.map(|(f, steep)| low_pass(f as f64, steep, sr))];
        }
        if s.weighting != self.settings.weighting {
            self.wstate = Default::default();
        }
        (self.gain, self.tp_on) = s.channels.weights(self.layout);
        self.settings = *s;
        if self.settings.st_max.is_none() {
            self.readings.over = false;
        }
        if self.settings.st_min.is_none() {
            self.readings.under = false;
        }
    }

    /// Clears the filters, meters and the measurement (the plugin's reset).
    pub fn clear(&mut self) {
        self.wstate = Default::default();
        self.pre_state = Default::default();
        self.tp.iter_mut().for_each(TruePeakDetector::reset);
        self.fill = 0;
        self.block_sum = 0.0;
        self.tp_block = 0.0;
        self.ring.iter_mut().for_each(|v| *v = 0.0);
        self.tp_ring.iter_mut().for_each(|v| *v = 0.0);
        self.blocks_seen = 0;
        self.dialog.reset();
        self.readings = Readings::default();
        self.reset();
    }

    /// The Reset button: Long Term, Range, Overs, Unders, Max Short Term and the timer.
    pub fn reset(&mut self) {
        self.gate_count.iter_mut().for_each(|c| *c = 0);
        self.gate_sum.iter_mut().for_each(|c| *c = 0.0);
        self.range_count.iter_mut().for_each(|c| *c = 0);
        self.lm1 = (0.0, 0);
        self.dial = (0.0, 0);
        self.dial_delay = [(0.0, false); DIAL_DELAY];
        let r = &mut self.readings;
        r.long_term = [f32::NEG_INFINITY; 3];
        r.range = 0.0;
        r.short_term_max = f32::NEG_INFINITY;
        r.seconds = 0.0;
        r.overs = 0;
        r.unders = 0;
        r.over = false;
        r.under = false;
        self.over_hold = 0.0;
        self.under_hold = 0.0;
        self.log_blocks = 0;
        self.log_row = blank_row();
        self.pending = None;
    }

    /// Clears the True Peak hold (and with it the True Peak warning).
    pub fn reset_true_peak(&mut self) {
        self.readings.true_peak_max = f32::NEG_INFINITY;
        self.readings.tp_over = false;
    }

    pub fn reset_momentary_max(&mut self) {
        self.readings.momentary_max = f32::NEG_INFINITY;
    }

    /// The log row completed by the latest block, if any.
    pub fn take_row(&mut self) -> Option<LogRow> {
        self.pending.take()
    }

    /// Measures one frame (one sample of each channel). Returns `true` when a block completed
    /// and the readings changed.
    #[inline]
    pub fn push(&mut self, frame: &[f32], measuring: bool) -> bool {
        let weighting = &self.weights[self.settings.weighting.index()];
        let mut sum = 0.0;
        let mut mono = 0.0;
        for (c, &x) in frame.iter().enumerate().take(self.layout.min(MAX_CHANNELS)) {
            let peak = self.tp[c].process(x);
            if self.tp_on[c] {
                self.tp_block = self.tp_block.max(peak);
            }
            let g = self.gain[c];
            if g == 0.0 {
                continue;
            }
            let mut y = x as f64;
            for (k, f) in self.pre.iter().enumerate() {
                if let Some(f) = f {
                    y = self.pre_state[c][k].process(f, y);
                }
            }
            mono += y;
            y = weighting.process(&mut self.wstate[c], y);
            sum += g * y * y;
        }
        self.dialog.push(mono);
        self.block_sum += sum;
        self.fill += 1;
        if self.fill < self.block_len {
            return false;
        }
        self.block(measuring);
        true
    }

    fn mean_of_last(&self, n: usize) -> f64 {
        let n = n.min(self.blocks_seen).clamp(1, RING);
        (0..n).map(|i| self.ring[(self.ring_pos + RING - 1 - i) % RING]).sum::<f64>() / n as f64
    }

    fn block(&mut self, measuring: bool) {
        let ms = self.block_sum / self.block_len as f64;
        self.fill = 0;
        self.block_sum = 0.0;
        self.ring[self.ring_pos] = ms;
        self.tp_ring[self.ring_pos] = self.tp_block;
        self.ring_pos = (self.ring_pos + 1) % RING;
        self.blocks_seen += 1;

        let offset = self.settings.weighting.offset();
        let reading = |level: f64| if level.is_finite() { (level + offset) as f32 } else { f32::NEG_INFINITY };
        let short_n = self.settings.short_blocks();
        let momentary_ms = self.mean_of_last(MOMENTARY_BLOCKS);
        let momentary = power_db(momentary_ms);
        let short = power_db(self.mean_of_last(short_n));
        let short_ebu = power_db(self.mean_of_last(EBU_SHORT_BLOCKS));
        let dialog = self.dialog.update(BLOCK_S as f32);
        let tp = 20.0 * self.tp_block.max(1e-12).log10();
        self.tp_block = 0.0;

        let r = &mut self.readings;
        r.momentary = reading(momentary);
        r.short_term = reading(short);
        r.dialog = dialog;
        r.true_peak = if tp > -200.0 { tp } else { f32::NEG_INFINITY };
        r.true_peak_max = r.true_peak_max.max(r.true_peak);
        if self.blocks_seen >= MOMENTARY_BLOCKS {
            r.momentary_max = r.momentary_max.max(r.momentary);
        }
        let short_full = self.blocks_seen >= short_n;
        // Dynamic Range: the window's highest True Peak over its loudness (silence reads none)
        let window = short_n.min(self.blocks_seen).clamp(1, RING);
        let window_peak = (0..window).map(|i| self.tp_ring[(self.ring_pos + RING - 1 - i) % RING]).fold(0.0f32, f32::max);
        r.psr = if short > ABS_GATE && window_peak > 0.0 { 20.0 * window_peak.log10() - r.short_term } else { f32::NEG_INFINITY };

        if measuring {
            r.seconds += BLOCK_S;
            let audible = self.blocks_seen >= MOMENTARY_BLOCKS && momentary > ABS_GATE;
            if audible {
                if let Some(b) = bin(momentary) {
                    self.gate_count[b] += 1;
                    self.gate_sum[b] += momentary_ms;
                }
                self.lm1.0 += momentary_ms;
                self.lm1.1 += 1;
            }
            let (late_ms, late_dialog) = self.dial_delay[self.dial_pos];
            self.dial_delay[self.dial_pos] = (if audible { momentary_ms } else { 0.0 }, dialog);
            self.dial_pos = (self.dial_pos + 1) % DIAL_DELAY;
            if late_dialog && dialog && late_ms > 0.0 {
                self.dial.0 += late_ms;
                self.dial.1 += 1;
            }
            if self.blocks_seen >= EBU_SHORT_BLOCKS && short_ebu > ABS_GATE {
                if let Some(b) = bin(short_ebu) {
                    self.range_count[b] += 1;
                }
            }
            let mean = |(sum, n): (f64, u64)| if n > 0 { power_db(sum / n as f64) } else { f64::NEG_INFINITY };
            r.long_term = [reading(gated_mean(&self.gate_count, &self.gate_sum)), reading(mean(self.lm1)), reading(mean(self.dial))];
            r.range = loudness_range(&self.range_count) as f32;
            if short_full {
                r.short_term_max = r.short_term_max.max(r.short_term);
            }
        }

        // Warnings: Short Term over its Max or under its Min (silence below the absolute gate
        // isn't an Under), held until it has been back inside for five seconds
        let dt = BLOCK_S as f32;
        let audible = short_full && short > ABS_GATE;
        let over = audible && self.settings.st_max.is_some_and(|m| r.short_term > m);
        let under = audible && self.settings.st_min.is_some_and(|m| r.short_term < m);
        for (now, lit, hold, count) in [(over, &mut r.over, &mut self.over_hold, &mut r.overs), (under, &mut r.under, &mut self.under_hold, &mut r.unders)] {
            if now {
                if !*lit && measuring {
                    *count += 1;
                }
                *lit = true;
                *hold = WARNING_HOLD_S;
            } else if *lit {
                *hold -= dt;
                if *hold <= 0.0 {
                    *lit = false;
                }
            }
        }
        if r.true_peak_max > self.settings.tp_max {
            r.tp_over = true;
        }

        // One log row per measured second
        if measuring {
            let row = &mut self.log_row;
            row.true_peak = row.true_peak.max(r.true_peak);
            row.over |= r.over;
            row.under |= r.under;
            row.tp_over |= r.tp_over;
            row.dialog |= r.dialog;
            self.log_blocks += 1;
            if self.log_blocks >= LOG_BLOCKS {
                self.pending = Some(LogRow {
                    seconds: r.seconds,
                    momentary: r.momentary,
                    short_term: r.short_term,
                    long_term: r.long_term,
                    range: r.range,
                    psr: r.psr,
                    true_peak_max: r.true_peak_max,
                    momentary_max: r.momentary_max,
                    short_term_max: r.short_term_max,
                    ..*row
                });
                self.log_blocks = 0;
                *row = blank_row();
            }
        }
    }
}

fn blank_row() -> LogRow {
    let none = f32::NEG_INFINITY;
    LogRow {
        seconds: 0.0,
        momentary: none,
        short_term: none,
        long_term: [none; 3],
        range: 0.0,
        psr: none,
        true_peak: none,
        true_peak_max: none,
        momentary_max: none,
        short_term_max: none,
        over: false,
        under: false,
        tp_over: false,
        dialog: false,
    }
}

/// Mean square to dB (`NEG_INFINITY` for silence).
fn power_db(ms: f64) -> f64 {
    if ms > 1e-15 {
        10.0 * ms.log10()
    } else {
        f64::NEG_INFINITY
    }
}

fn bin(level: f64) -> Option<usize> {
    let b = ((level - HIST_MIN) / HIST_STEP).floor();
    (b >= 0.0).then(|| (b as usize).min(HIST_BINS - 1))
}

fn bin_level(i: usize) -> f64 {
    HIST_MIN + (i as f64 + 0.5) * HIST_STEP
}

/// BS.1770 gated loudness: the power mean of the blocks above the absolute gate and above the
/// relative gate (10 LU under the absolute-gated mean). Exact, since every bin also keeps the
/// sum of its blocks' mean squares.
fn gated_mean(count: &[u32], sum: &[f64]) -> f64 {
    let mean_above = |gate: f64| {
        let (mut s, mut n) = (0.0, 0u64);
        for i in 0..HIST_BINS {
            if count[i] > 0 && bin_level(i) > gate {
                s += sum[i];
                n += count[i] as u64;
            }
        }
        (n > 0).then(|| power_db(s / n as f64))
    };
    match mean_above(ABS_GATE) {
        Some(abs) => mean_above(abs - RELATIVE_GATE).unwrap_or(f64::NEG_INFINITY),
        None => f64::NEG_INFINITY,
    }
}

/// EBU Tech 3342 loudness range of the 3 s windows in the histogram.
fn loudness_range(count: &[u32]) -> f64 {
    let (mut s, mut n) = (0.0, 0u64);
    for (i, &c) in count.iter().enumerate() {
        if c > 0 && bin_level(i) > ABS_GATE {
            s += c as f64 * 10f64.powf(bin_level(i) / 10.0);
            n += c as u64;
        }
    }
    if n < 2 {
        return 0.0;
    }
    let gate = power_db(s / n as f64) - RANGE_GATE;
    let total: u64 = count.iter().enumerate().filter(|(i, _)| bin_level(*i) > gate).map(|(_, &c)| c as u64).sum();
    if total < 2 {
        return 0.0;
    }
    let percentile = |p: f64| {
        let target = ((p * total as f64).ceil() as u64).max(1);
        let mut acc = 0;
        for (i, &c) in count.iter().enumerate() {
            if bin_level(i) > gate {
                acc += c as u64;
                if acc >= target {
                    return bin_level(i);
                }
            }
        }
        bin_level(HIST_BINS - 1)
    };
    percentile(0.95) - percentile(0.10)
}

// ---------------------------------------------------------------------------------------------
// Filters

/// The weighting filter, as biquads.
fn design_weighting(w: Weighting, sr: f64) -> Sos {
    let mut sos = Sos::identity();
    match w {
        Weighting::K => {
            for s in k_weighting(sr) {
                sos.push(s);
            }
        }
        // IEC 61672 pole frequencies; zeros at DC
        Weighting::A => sos = analog(4, &real_poles(&[20.598997, 20.598997, 107.65265, 737.86223, 12194.217, 12194.217]), 1000.0, sr),
        Weighting::B => sos = analog(3, &real_poles(&[20.598997, 20.598997, 158.48932, 12194.217, 12194.217]), 1000.0, sr),
        Weighting::C => sos = analog(2, &real_poles(&[20.598997, 20.598997, 12194.217, 12194.217]), 1000.0, sr),
        Weighting::M => sos = m_weighting(sr),
        Weighting::Flat => {}
    }
    sos
}

/// Real poles at these frequencies (Hz), as s-plane roots in hertz (s / 2 pi).
fn real_poles(hz: &[f64]) -> zpk::Roots {
    let mut p = zpk::Roots::new();
    for &f in hz {
        p.push(C::new(-f, 0.0));
    }
    p
}

/// The poles of the ITU-R 468 weighting curve (s / 2 pi, Hz). The standard gives the response
/// as `k f / |h1(f) + j h2(f)|`, where `h1 + j h2` is a sixth-order polynomial in `j f`; its roots,
/// found once, are the poles.
fn itu_468_poles() -> zpk::Roots {
    // Coefficients of f^k in h1 (even) and h2 (odd), scaled to f in units of 10 kHz
    let h = [1.0, 5.559488023498642e-4, 1.363894795463638e-7, 2.118150887518656e-11, 2.043828333606125e-15, 1.306612257412824e-19, 4.737338981378384e-24];
    // h1 + j h2 = sum d_k (j f)^k with d_k = h_k (the signs work out), so the polynomial in
    // u = s / (2 pi 10 kHz) has these coefficients
    let c: [f64; 7] = std::array::from_fn(|k| h[k] * 1e4f64.powi(k as i32));
    let mut p = zpk::Roots::new();
    for u in poly_roots(&c) {
        p.push(u * 1e4);
    }
    p
}

/// The roots of a polynomial of degree 6 (coefficients from the constant term up), by the
/// Durand-Kerner iteration.
fn poly_roots(c: &[f64; 7]) -> [C; 6] {
    let lead = c[6];
    let eval = |z: C| (0..7).rev().fold(C::new(0.0, 0.0), |acc, k| acc * z + c[k] / lead);
    let mut z: [C; 6] = std::array::from_fn(|i| C::new(0.4, 0.9).powu(i as u32 + 1));
    for _ in 0..500 {
        for i in 0..6 {
            let mut den = C::new(1.0, 0.0);
            for j in 0..6 {
                if j != i {
                    den *= z[i] - z[j];
                }
            }
            z[i] -= eval(z[i]) / den;
        }
    }
    z
}

/// An analog filter with `dc_zeros` zeros at DC and these poles (s / 2 pi, Hz), digitized by the
/// bilinear transform with every pole prewarped to its own frequency, then set to unity gain
/// at `unity_hz`.
fn analog(dc_zeros: usize, poles: &zpk::Roots, unity_hz: f64, sr: f64) -> Sos {
    let fs2 = 2.0 * sr;
    let mut dz = zpk::Roots::new();
    let mut dp = zpk::Roots::new();
    for _ in 0..dc_zeros {
        dz.push(C::new(1.0, 0.0));
    }
    for &p in poles.as_slice() {
        let f = p.norm();
        let warped = fs2 * (PI * f.min(sr * 0.45) / sr).tan();
        let s = p / f * warped;
        dp.push((fs2 + s) / (fs2 - s));
    }
    while dz.len() < dp.len() {
        dz.push(C::new(-1.0, 0.0));
    }
    let mut sos = Sos::identity();
    zpk::to_sos(&dz, &dp, &mut sos);
    let g = sos.magnitude(unity_hz, sr);
    sos.scale(1.0 / g);
    sos
}

/// The M-weighting. Its resonance sits near 10 kHz, which the bilinear transform squeezes at
/// 44.1 and 48 kHz, so there the poles are placed by the matched z-transform instead, with two
/// zeros on the negative real axis restoring the roll-off above the peak (within about 0.5 dB of
/// the curve up to 12.5 kHz). At higher rates the bilinear design is accurate as it is.
fn m_weighting(sr: f64) -> Sos {
    let poles = itu_468_poles();
    if sr >= 80_000.0 {
        return analog(1, &poles, 2000.0, sr);
    }
    let mut zeros = zpk::Roots::new();
    for z in [1.0, -1.0, -0.3] {
        zeros.push(C::new(z, 0.0));
    }
    matched(&zeros, &poles, 2000.0, sr)
}

/// A filter with these digital zeros and analog poles (s / 2 pi, Hz) placed by the matched
/// z-transform (`z = e^(s T)`), set to unity gain at `unity_hz`.
fn matched(zeros: &zpk::Roots, poles: &zpk::Roots, unity_hz: f64, sr: f64) -> Sos {
    let dz = *zeros;
    let mut dp = zpk::Roots::new();
    for &p in poles.as_slice() {
        dp.push((p * (2.0 * PI / sr)).exp());
    }
    let mut sos = Sos::identity();
    zpk::to_sos(&dz, &dp, &mut sos);
    let g = sos.magnitude(unity_hz, sr);
    sos.scale(1.0 / g);
    sos
}

/// Butterworth high-pass: second order (12 dB/octave) or first order.
fn high_pass(f: f64, steep: bool, sr: f64) -> Biquad {
    let f = f.clamp(1.0, sr * 0.45);
    if steep {
        let w = 2.0 * PI * f / sr;
        let (cos, alpha) = (w.cos(), w.sin() / (2.0 * std::f64::consts::FRAC_1_SQRT_2));
        let a0 = 1.0 + alpha;
        Biquad { b0: (1.0 + cos) / 2.0 / a0, b1: -(1.0 + cos) / a0, b2: (1.0 + cos) / 2.0 / a0, a1: -2.0 * cos / a0, a2: (1.0 - alpha) / a0 }
    } else {
        let k = (PI * f / sr).tan();
        Biquad { b0: 1.0 / (k + 1.0), b1: -1.0 / (k + 1.0), b2: 0.0, a1: (k - 1.0) / (k + 1.0), a2: 0.0 }
    }
}

/// Butterworth low-pass: second order (12 dB/octave) or first order.
fn low_pass(f: f64, steep: bool, sr: f64) -> Biquad {
    let f = f.clamp(1.0, sr * 0.45);
    if steep {
        let w = 2.0 * PI * f / sr;
        let (cos, alpha) = (w.cos(), w.sin() / (2.0 * std::f64::consts::FRAC_1_SQRT_2));
        let a0 = 1.0 + alpha;
        Biquad { b0: (1.0 - cos) / 2.0 / a0, b1: (1.0 - cos) / a0, b2: (1.0 - cos) / 2.0 / a0, a1: -2.0 * cos / a0, a2: (1.0 - alpha) / a0 }
    } else {
        let k = (PI * f / sr).tan();
        Biquad { b0: k / (k + 1.0), b1: k / (k + 1.0), b2: 0.0, a1: (k - 1.0) / (k + 1.0), a2: 0.0 }
    }
}

// ---------------------------------------------------------------------------------------------
// Dialog detection

/// 10 ms analysis frames; the features look at the last second.
const FRAMES: usize = 100;
/// The speech band.
const SPEECH_LO_HZ: f64 = 300.0;
const SPEECH_HI_HZ: f64 = 3000.0;
/// Below this (dBFS) nothing counts as dialog.
const DIALOG_FLOOR_DB: f32 = -55.0;
/// At least this share of the energy must lie in the speech band.
const DIALOG_BAND_SHARE: f32 = 0.4;
/// Syllables and pauses: the speech band's frame levels must spread this much (90th to 10th
/// percentile, dB).
const DIALOG_DEPTH_DB: f32 = 12.0;
/// The share of the envelope's movement at syllable rate (2-8 Hz) among everything up to 25 Hz.
const DIALOG_SYLLABIC: f32 = 0.4;
/// Dialog stays detected this long after the features last agreed (seconds), across pauses.
const DIALOG_HOLD_S: f32 = 0.6;

struct DialogDetector {
    band: [Biquad; 2],
    state: [BiquadState; 2],
    frame_len: usize,
    fill: usize,
    speech_sum: f64,
    total_sum: f64,
    speech: [f32; FRAMES],
    total: [f32; FRAMES],
    pos: usize,
    frames: usize,
    hold: f32,
    /// Hann window and the DFT table for the modulation spectrum.
    window: [f32; FRAMES],
    cos: [f32; FRAMES],
    sin: [f32; FRAMES],
}

/// What the detector measured over the last second.
#[derive(Debug, Clone, Copy)]
struct Features {
    level_db: f32,
    band_share: f32,
    depth_db: f32,
    syllabic: f32,
}

impl Features {
    fn is_speech(&self) -> bool {
        self.level_db > DIALOG_FLOOR_DB && self.band_share > DIALOG_BAND_SHARE && self.depth_db > DIALOG_DEPTH_DB && self.syllabic > DIALOG_SYLLABIC
    }
}

impl DialogDetector {
    fn new(sr: f64) -> Self {
        Self {
            band: [high_pass(SPEECH_LO_HZ, true, sr), low_pass(SPEECH_HI_HZ, true, sr)],
            state: Default::default(),
            frame_len: ((sr * 0.01) as usize).max(1),
            fill: 0,
            speech_sum: 0.0,
            total_sum: 0.0,
            speech: [0.0; FRAMES],
            total: [0.0; FRAMES],
            pos: 0,
            frames: 0,
            hold: 0.0,
            window: std::array::from_fn(|i| (0.5 - 0.5 * (2.0 * PI * (i as f64 + 0.5) / FRAMES as f64).cos()) as f32),
            cos: std::array::from_fn(|i| (2.0 * PI * i as f64 / FRAMES as f64).cos() as f32),
            sin: std::array::from_fn(|i| (2.0 * PI * i as f64 / FRAMES as f64).sin() as f32),
        }
    }

    fn reset(&mut self) {
        self.state = Default::default();
        self.fill = 0;
        self.speech_sum = 0.0;
        self.total_sum = 0.0;
        self.frames = 0;
        self.hold = 0.0;
    }

    #[inline]
    fn push(&mut self, x: f64) {
        let mut y = x;
        for (s, f) in self.state.iter_mut().zip(&self.band) {
            y = s.process(f, y);
        }
        self.speech_sum += y * y;
        self.total_sum += x * x;
        self.fill += 1;
        if self.fill == self.frame_len {
            let n = self.frame_len as f64;
            self.speech[self.pos] = (self.speech_sum / n) as f32;
            self.total[self.pos] = (self.total_sum / n) as f32;
            self.pos = (self.pos + 1) % FRAMES;
            self.frames += 1;
            self.fill = 0;
            self.speech_sum = 0.0;
            self.total_sum = 0.0;
        }
    }

    /// Called once per block: whether dialog is present.
    fn update(&mut self, dt: f32) -> bool {
        if self.features().is_some_and(|f| f.is_speech()) {
            self.hold = DIALOG_HOLD_S;
        } else {
            self.hold = (self.hold - dt).max(0.0);
        }
        self.hold > 0.0
    }

    fn features(&self) -> Option<Features> {
        if self.frames < FRAMES {
            return None;
        }
        let speech: f32 = self.speech.iter().sum();
        let total: f32 = self.total.iter().sum();
        let level_db = 10.0 * (total / FRAMES as f32 * 2.0 + 1e-20).log10();
        let band_share = speech / total.max(1e-20);

        let mut levels: [f32; FRAMES] = std::array::from_fn(|i| 10.0 * (self.speech[i] + 1e-12).log10());
        levels.sort_unstable_by(f32::total_cmp);
        let depth_db = levels[FRAMES * 9 / 10] - levels[FRAMES / 10];

        // Modulation spectrum of the speech band's envelope, oldest frame first (1 Hz bins)
        let env: [f32; FRAMES] = std::array::from_fn(|i| self.speech[(self.pos + i) % FRAMES].sqrt());
        let mean = env.iter().sum::<f32>() / FRAMES as f32;
        let (mut syllabic, mut all) = (0.0, 0.0);
        for m in 1..=25 {
            let (mut re, mut im) = (0.0, 0.0);
            for (i, e) in env.iter().enumerate() {
                let v = (e - mean) * self.window[i];
                let k = (m * i) % FRAMES;
                re += v * self.cos[k];
                im -= v * self.sin[k];
            }
            let p = re * re + im * im;
            all += p;
            if (2..=8).contains(&m) {
                syllabic += p;
            }
        }
        Some(Features { level_db, band_share, depth_db, syllabic: syllabic / (all + 1e-20) })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f64::consts::TAU;

    const SR: f64 = 48_000.0;

    fn tone(amp: f64, hz: f64, n: usize) -> impl Iterator<Item = f32> {
        (0..n).map(move |i| (amp * (TAU * hz * i as f64 / SR).sin()) as f32)
    }

    fn settings() -> MeterSettings {
        MeterSettings::default()
    }

    /// Runs a stereo signal through a meter, measuring.
    fn run_stereo(m: &mut Meter, signal: impl Iterator<Item = f32>) {
        for x in signal {
            m.push(&[x, x], true);
        }
    }

    #[test]
    fn a_stereo_sine_reads_the_same_on_every_time_scale() {
        // A -20 dBFS 1 kHz sine on both channels reads -20 LUFS
        let mut m = Meter::new(SR, 2);
        run_stereo(&mut m, tone(0.1, 1000.0, 48_000 * 10));
        let r = m.readings();
        for v in [r.momentary, r.short_term, r.long_term[0], r.long_term[1]] {
            assert!((v + 20.0).abs() < 0.1, "{r:?}");
        }
        assert!(r.range < 0.3, "{r:?}");
        assert!((r.seconds - 10.0).abs() < 0.05);
    }

    #[test]
    fn ebu_gating_drops_quiet_passages_but_lm1_does_not() {
        // EBU Tech 3341 case 3: -36, -23, -36 LUFS for 10, 60, 10 s reads -23 integrated
        let mut m = Meter::new(SR, 2);
        let level = |lufs: f64| 10f64.powf(lufs / 20.0);
        run_stereo(&mut m, tone(level(-36.0), 1000.0, 48_000 * 10));
        run_stereo(&mut m, tone(level(-23.0), 1000.0, 48_000 * 60));
        run_stereo(&mut m, tone(level(-36.0), 1000.0, 48_000 * 10));
        let r = m.readings();
        assert!((r.long_term[0] + 23.0).abs() < 0.1, "EBU {r:?}");
        // The whole program's power mean: about -24.2
        assert!((r.long_term[1] + 24.2).abs() < 0.2, "LM1 {r:?}");
    }

    #[test]
    fn silence_is_gated_out() {
        let mut m = Meter::new(SR, 2);
        run_stereo(&mut m, tone(0.1, 1000.0, 48_000 * 10));
        run_stereo(&mut m, std::iter::repeat(0.0).take(48_000 * 10));
        let r = m.readings();
        assert!((r.long_term[0] + 20.0).abs() < 0.1, "{r:?}");
        // LM1 keeps the blocks that straddle the end of the tone
        assert!((r.long_term[1] + 20.0).abs() < 0.15, "{r:?}");
        assert_eq!(r.short_term, f32::NEG_INFINITY);
    }

    #[test]
    fn dynamic_range_is_the_peak_over_the_short_term_loudness() {
        // A stereo 1 kHz sine at -20 dBFS peaks at -20 dBTP and reads -20 LUFS: PSR 0
        let mut m = Meter::new(SR, 2);
        assert_eq!(m.readings().psr, f32::NEG_INFINITY);
        run_stereo(&mut m, tone(0.1, 1000.0, 48_000 * 4));
        assert!(m.readings().psr.abs() < 0.3, "{:?}", m.readings());
        // Add a short 0 dBFS click once a second: the peak jumps 20 dB (a little more between the
        // samples of its hard edges), the loudness barely moves
        let clicky = tone(0.1, 1000.0, 48_000 * 4).enumerate().map(|(i, x)| if i % 48_000 < 24 { 1.0 } else { x });
        run_stereo(&mut m, clicky);
        let psr = m.readings().psr;
        assert!(psr > 18.5 && psr < 21.5, "{psr}");
        // Silence reads none
        run_stereo(&mut m, std::iter::repeat(0.0).take(48_000 * 4));
        assert_eq!(m.readings().psr, f32::NEG_INFINITY);
    }

    #[test]
    fn loudness_range_spans_two_levels() {
        let mut m = Meter::new(SR, 2);
        run_stereo(&mut m, tone(0.1, 1000.0, 48_000 * 20));
        run_stereo(&mut m, tone(0.0316, 1000.0, 48_000 * 20));
        let r = m.readings();
        assert!(r.range > 9.0 && r.range < 11.5, "{r:?}");
    }

    #[test]
    fn surrounds_weigh_more_and_the_lfe_is_left_out() {
        let mut m = Meter::new(SR, 6);
        // -20 dBFS on Ls only: one channel reads -23.0, +1.5 dB for a surround
        for x in tone(0.1, 1000.0, 48_000 * 4) {
            m.push(&[0.0, 0.0, 0.0, 0.0, x, 0.0], true);
        }
        assert!((m.readings().momentary + 21.5).abs() < 0.1, "{:?}", m.readings());
        let mut m = Meter::new(SR, 6);
        for x in tone(0.5, 60.0, 48_000 * 4) {
            m.push(&[0.0, 0.0, 0.0, x, 0.0, 0.0], true);
        }
        assert_eq!(m.readings().momentary, f32::NEG_INFINITY);
        // ...but the LFE counts for True Peak
        assert!((m.readings().true_peak_max + 6.0).abs() < 0.3, "{:?}", m.readings());
        // Measured on its own it reads
        m.set(&MeterSettings { channels: Channels::Lfe, ..settings() });
        for x in tone(0.5, 60.0, 48_000) {
            m.push(&[0.0, 0.0, 0.0, x, 0.0, 0.0], true);
        }
        assert!(m.readings().momentary > -20.0, "{:?}", m.readings());
    }

    #[test]
    fn single_channels_can_be_measured() {
        let mut m = Meter::new(SR, 2);
        m.set(&MeterSettings { channels: Channels::Right, ..settings() });
        for x in tone(0.1, 1000.0, 48_000) {
            m.push(&[x, 0.0], true);
        }
        assert_eq!(m.readings().momentary, f32::NEG_INFINITY);
        // A choice the layout doesn't have measures everything
        m.set(&MeterSettings { channels: Channels::Center, ..settings() });
        for x in tone(0.1, 1000.0, 48_000) {
            m.push(&[x, x], true);
        }
        assert!((m.readings().momentary + 20.0).abs() < 0.1, "{:?}", m.readings());
    }

    #[test]
    fn true_peak_finds_inter_sample_peaks() {
        // fs/4 sampled 45 degrees off its peaks: the samples reach 0.707, the wave 1.0 (0 dBTP)
        let mut m = Meter::new(SR, 1);
        for n in 0..48_000 {
            let x = (std::f32::consts::FRAC_PI_2 * n as f32 + std::f32::consts::FRAC_PI_4).sin();
            m.push(&[x], true);
        }
        let tp = m.readings().true_peak_max;
        assert!(tp > -0.2 && tp < 0.3, "{tp}");
        assert!(m.readings().tp_over, "over the default -1 dBTP limit");
        m.reset_true_peak();
        assert!(!m.readings().tp_over);
    }

    fn response_db(w: Weighting, hz: f64) -> f64 {
        20.0 * design_weighting(w, SR).magnitude(hz, SR).log10()
    }

    #[test]
    fn weighting_curves_match_their_standards() {
        // IEC 61672 A, B and C (0 dB at 1 kHz)
        for (w, hz, db) in [
            (Weighting::A, 31.5, -39.4),
            (Weighting::A, 100.0, -19.1),
            (Weighting::A, 1000.0, 0.0),
            (Weighting::A, 4000.0, 1.0),
            (Weighting::A, 10_000.0, -2.5),
            (Weighting::B, 100.0, -5.6),
            (Weighting::C, 31.5, -3.0),
            (Weighting::C, 8000.0, -3.0),
        ] {
            // Within IEC 61672 class 1 tolerances; the top octave is the least exact
            let got = response_db(w, hz);
            let tolerance = if hz >= 8000.0 { 1.0 } else { 0.6 };
            assert!((got - db).abs() < tolerance, "{w:?} at {hz} Hz: {got:.2}, want {db}");
        }
        assert!(response_db(Weighting::Flat, 50.0).abs() < 1e-9);
    }

    #[test]
    fn leq_m_reads_in_db_spl() {
        // A -20 dBFS 2 kHz sine reads 85 dB SPL
        let mut m = Meter::new(SR, 1);
        m.set(&MeterSettings { weighting: Weighting::M, ..settings() });
        for x in tone(0.1, 2000.0, 48_000 * 2) {
            m.push(&[x], true);
        }
        assert!((m.readings().momentary - 85.0).abs() < 0.2, "{:?}", m.readings());
        assert!((st_max_in(-36.0, Weighting::M) - 70.0).abs() < 1e-4);
        assert!((st_min_in(-12.0, Weighting::M) - 83.0).abs() < 1e-4);
        assert!((target_in(-24.0, Weighting::M) - 85.0).abs() < 1e-4);
        assert_eq!(st_max_in(-20.0, Weighting::K), -20.0);
    }

    #[test]
    fn a_full_scale_sine_reads_0_db_unweighted() {
        let mut m = Meter::new(SR, 1);
        m.set(&MeterSettings { weighting: Weighting::Flat, ..settings() });
        for x in tone(1.0, 500.0, 48_000) {
            m.push(&[x], true);
        }
        assert!(m.readings().momentary.abs() < 0.05, "{:?}", m.readings());
    }

    #[test]
    fn the_pre_filters_cut_outside_their_band() {
        let mut m = Meter::new(SR, 1);
        m.set(&MeterSettings { weighting: Weighting::Flat, hpf: Some((1000.0, true)), ..settings() });
        for x in tone(1.0, 100.0, 48_000) {
            m.push(&[x], true);
        }
        // Two octaves and a third below a 12 dB/octave corner: about -40 dB
        assert!((m.readings().momentary + 40.0).abs() < 1.5, "{:?}", m.readings());
        let mut m = Meter::new(SR, 1);
        m.set(&MeterSettings { weighting: Weighting::Flat, lpf: Some((1000.0, false)), ..settings() });
        for x in tone(1.0, 1000.0, 48_000) {
            m.push(&[x], true);
        }
        assert!((m.readings().momentary + 3.0).abs() < 0.2, "{:?}", m.readings());
    }

    #[test]
    fn short_time_sets_the_window_outside_ebu_mode() {
        let mut m = Meter::new(SR, 2);
        m.set(&MeterSettings { method: Method::Lm1, short_s: 10.0, ..settings() });
        run_stereo(&mut m, tone(0.1, 1000.0, 48_000 * 10));
        run_stereo(&mut m, std::iter::repeat(0.0).take(48_000 * 5));
        // Half the 10 s window is still the tone: 3 dB down
        assert!((m.readings().short_term + 23.0).abs() < 0.2, "{:?}", m.readings());
        m.set(&MeterSettings { method: Method::Ebu, short_s: 10.0, ..settings() });
        assert!(m.readings().short_term.is_finite());
        run_stereo(&mut m, std::iter::repeat(0.0).take(4800));
        // EBU mode is always 3 s, all silence by now
        assert_eq!(m.readings().short_term, f32::NEG_INFINITY);
    }

    #[test]
    fn overs_and_unders_count_once_and_hold_for_five_seconds() {
        let mut m = Meter::new(SR, 2);
        m.set(&MeterSettings { st_max: Some(-18.0), st_min: Some(-30.0), ..settings() });
        run_stereo(&mut m, tone(0.1, 1000.0, 48_000 * 4));
        assert!(!m.readings().over && !m.readings().under);
        // -14 LUFS for 4 s: one Over
        run_stereo(&mut m, tone(0.2, 1000.0, 48_000 * 4));
        assert!(m.readings().over);
        assert_eq!(m.readings().overs, 1);
        // Back to -20: still lit for a while (the 3 s window, then the 5 s hold)
        run_stereo(&mut m, tone(0.1, 1000.0, 48_000 * 6));
        assert!(m.readings().over);
        run_stereo(&mut m, tone(0.1, 1000.0, 48_000 * 3));
        assert!(!m.readings().over);
        assert_eq!(m.readings().overs, 1);
        // -36 LUFS: an Under
        run_stereo(&mut m, tone(0.016, 1000.0, 48_000 * 5));
        assert!(m.readings().under);
        assert_eq!(m.readings().unders, 1);
        m.reset();
        assert_eq!((m.readings().overs, m.readings().unders), (0, 0));
    }

    #[test]
    fn silence_is_not_an_under() {
        let mut m = Meter::new(SR, 2);
        m.set(&MeterSettings { st_min: Some(-30.0), ..settings() });
        run_stereo(&mut m, std::iter::repeat(0.0).take(48_000 * 5));
        assert_eq!(m.readings().unders, 0);
    }

    #[test]
    fn nothing_accumulates_while_paused() {
        let mut m = Meter::new(SR, 2);
        for x in tone(0.1, 1000.0, 48_000 * 5) {
            m.push(&[x, x], false);
        }
        let r = m.readings();
        assert_eq!(r.seconds, 0.0);
        assert_eq!(r.long_term[0], f32::NEG_INFINITY);
        // The meters run anyway
        assert!((r.short_term + 20.0).abs() < 0.1);
        assert!(m.take_row().is_none());
    }

    #[test]
    fn a_log_row_every_measured_second() {
        let mut m = Meter::new(SR, 2);
        m.set(&MeterSettings { st_max: Some(-25.0), ..settings() });
        let mut rows = Vec::new();
        for x in tone(0.1, 1000.0, 48_000 * 5) {
            if m.push(&[x, x], true) {
                rows.extend(m.take_row());
            }
        }
        assert_eq!(rows.len(), 5);
        assert!((rows[4].seconds - 5.0).abs() < 0.05);
        assert!((rows[4].long_term[0] + 20.0).abs() < 0.1);
        assert!(rows[4].over && !rows[0].over, "{rows:?}");
    }

    /// A voice: a buzzy 120-160 Hz glottal tone shaped by three formants, in syllables at about
    /// 4.5 per second with a breath pause now and then.
    fn speech(seconds: f64, amp: f64) -> Vec<f32> {
        let n = (SR * seconds) as usize;
        let mut out = Vec::with_capacity(n);
        let mut phase = 0.0;
        for i in 0..n {
            let t = i as f64 / SR;
            let f0 = 140.0 + 20.0 * (TAU * 0.7 * t).sin();
            phase += f0 / SR;
            let mut v = 0.0;
            for k in 1..=24 {
                let f = f0 * k as f64;
                let formant = |c: f64, bw: f64| 1.0 / (1.0 + ((f - c) / bw).powi(2));
                // The vowel changes from syllable to syllable
                let shift = 1.0 + 0.25 * (TAU * 2.2 * t).sin();
                let g = formant(600.0 * shift, 150.0) + 0.6 * formant(1500.0 / shift, 200.0) + 0.3 * formant(2600.0, 250.0);
                v += g * (TAU * k as f64 * phase).sin();
            }
            let syl = (t * 4.5).fract();
            let env = if syl < 0.7 { (std::f64::consts::PI * syl / 0.7).sin().powi(2) } else { 0.0 };
            let pause = if (t % 2.5) > 2.1 { 0.0 } else { 1.0 };
            out.push((amp * env * pause * v * 0.3) as f32);
        }
        out
    }

    /// A band: bass and a sustained chord, a kick on every beat and hats on the off-beats.
    fn music(seconds: f64, amp: f64) -> Vec<f32> {
        let n = (SR * seconds) as usize;
        let mut noise = 12345u32;
        (0..n)
            .map(|i| {
                let t = i as f64 / SR;
                let chord: f64 = [110.0, 220.0, 277.2, 329.6, 440.0, 554.4, 659.3].iter().map(|f| (TAU * f * t).sin() * (1.0 + 0.3 * (TAU * 3.0 * f * t).sin())).sum::<f64>() / 5.0;
                let beat = (t * 2.0).fract();
                let kick = (-beat * 18.0).exp() * (TAU * 55.0 * t * (1.0 + (-beat * 30.0).exp())).sin() * 1.5;
                noise = noise.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                let white = (noise >> 9) as f64 / (1u32 << 23) as f64 * 2.0 - 1.0;
                let off = ((t * 2.0) + 0.5).fract();
                let hat = (-off * 60.0).exp() * white * 0.4;
                (amp * (chord + kick + hat)) as f32
            })
            .collect()
    }

    fn dialog_share(signal: &[f32]) -> f32 {
        let mut d = DialogDetector::new(SR);
        let block = (SR * BLOCK_S) as usize;
        let (mut on, mut total) = (0, 0);
        for (i, x) in signal.iter().enumerate() {
            d.push(*x as f64);
            if (i + 1) % block == 0 && i > SR as usize * 2 {
                total += 1;
                if d.update(BLOCK_S as f32) {
                    on += 1;
                }
            } else if (i + 1) % block == 0 {
                d.update(BLOCK_S as f32);
            }
        }
        on as f32 / total as f32
    }

    #[test]
    fn dialog_is_told_from_music() {
        let s = dialog_share(&speech(12.0, 0.3));
        assert!(s > 0.8, "speech detected {s}");
        let m = dialog_share(&music(12.0, 0.3));
        assert!(m < 0.1, "music detected as dialog {m}");
        let quiet = dialog_share(&speech(12.0, 0.001));
        assert!(quiet < 0.05, "too quiet to count {quiet}");
        // A voice over a quieter music bed still counts
        let mix: Vec<f32> = speech(12.0, 0.3).iter().zip(music(12.0, 0.06)).map(|(a, b)| a + b).collect();
        let over = dialog_share(&mix);
        assert!(over > 0.6, "dialog over music {over}");
    }

    #[test]
    fn dial_integrates_only_the_dialog() {
        let mut m = Meter::new(SR, 1);
        // Loud music, then quieter speech: DIAL reads the speech, LM1 something in between
        let alone = |signal: Vec<f32>| {
            let mut m = Meter::new(SR, 1);
            for x in signal {
                m.push(&[x], true);
            }
            m.readings().long_term[1]
        };
        let music_lt = alone(music(15.0, 0.3));
        let speech_lt = alone(speech(15.0, 0.1));
        for x in music(15.0, 0.3).into_iter().chain(speech(15.0, 0.1)) {
            m.push(&[x], true);
        }
        let r = m.readings();
        assert!(music_lt > speech_lt + 6.0, "{music_lt} {speech_lt}");
        assert!((r.long_term[2] - speech_lt).abs() < 1.5, "DIAL {} vs speech {speech_lt}", r.long_term[2]);
        assert!(r.long_term[1] > speech_lt + 3.0, "LM1 {r:?}");
    }

    #[test]
    fn the_m_weighting_follows_the_468_curve_at_common_rates() {
        // ITU-R 468 table (0 dB at 1 kHz); M is the same curve with 0 dB at 2 kHz
        let table = [(31.5, -29.9), (100.0, -19.8), (1000.0, 0.0), (2000.0, 5.6), (4000.0, 10.5), (6300.0, 12.2), (8000.0, 11.4), (10_000.0, 8.1), (12_500.0, 0.0)];
        for sr in [44_100.0, 48_000.0, 96_000.0] {
            let sos = design_weighting(Weighting::M, sr);
            for (hz, db) in table {
                if hz > sr * 0.27 {
                    continue;
                }
                let got = 20.0 * sos.magnitude(hz, sr).log10() + 5.6;
                let tolerance = if hz > 10_000.0 { 1.5 } else { 0.6 };
                assert!((got - db).abs() < tolerance, "M at {hz} Hz, {sr} Hz: {got:.2}, want {db}");
            }
        }
    }

    #[test]
    fn the_468_poles_are_stable() {
        for p in itu_468_poles().as_slice() {
            assert!(p.re < 0.0, "{p}");
        }
    }
}
