//! The Session Series vocal chain (S-Vocals): a fixed vocal clean-up and six fader-controlled
//! stages, each with three "colors" and a clear (bypass or mute) position.
//!
//! Signal flow:
//!
//! input → balance → sensitivity → fixed high-pass (70 Hz) → Bass → Treble → Compress →
//! fixed de-esser → sensitivity undone → dry + Reverb + Delay + Pitch returns → output.
//!
//! - **Sensitivity** sets how hard the chain is driven (1.5 dB per step) and is taken back out
//!   after the compressor, so it changes the amount of compression, not the level.
//! - **Bass** (Sub shelf at 100 Hz, Lower bell at 200 Hz, Upper bell at 420 Hz) and **Treble**
//!   (Bite bell at 3.2 kHz, Top shelf at 6.5 kHz, Roof shelf at 12 kHz): 1 dB per step, so at
//!   zero the color makes no difference.
//! - **Compress**: Push (smooth RMS leveling), Spank (fast peak compression with a little FET
//!   grit) or Wall (a slow leveler into a fast, hard second stage). Each step moves the
//!   threshold 1.5 dB; makeup is automatic. Zero is the house setting.
//! - **Reverb** (Tight room 0.9 s, Large hall 2.8 s, deep Chamber 3.8 s): feedback delay
//!   networks on a filtered send.
//! - **Delay** (Slap 1/16, Eighth 1/8 ping-pong, Quarter 1/4 ping-pong) synced to the host tempo.
//! - **Pitch** (Stereo, Wide, Spreader): detuned, delayed doubles panned left and right.
//!
//! Effect faders add or take away 1 dB per step from the house level: at -10 the effect is
//! still in the mix, 10 dB down; only the clear color switches it off. Every color runs all the
//! time with its own fade, so switching colors crossfades and effect tails ring out instead of
//! being cut.

use crate::florence::{band, high_pass2, high_shelf, low_shelf, peaking};
use crate::{coef, db_to_gain, gain_to_db, soft_knee};
use craft_dsp::filter::{Biquad, BiquadState};

/// Positions of a color selector: 0 is clear (bypass or mute), then the green, blue and red
/// colors.
pub const COLORS: usize = 4;
/// Input gain per sensitivity step (dB).
pub const SENS_DB_PER_STEP: f32 = 1.5;
/// Threshold shift per Compress step (dB).
pub const COMP_DB_PER_STEP: f32 = 1.5;
/// Delay times by color (in quarter notes).
pub const DELAY_BEATS: [f32; 3] = [0.25, 0.5, 1.0];
/// The longest delay time (s), for very slow tempos.
const MAX_DELAY_S: f32 = 2.5;
/// How long a color change takes to crossfade (ms).
pub(crate) const FADE_MS: f32 = 30.0;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct VocalSettings {
    /// Fader positions, -10 to +10.
    pub sens: f32,
    pub bass: f32,
    pub treble: f32,
    pub compress: f32,
    pub reverb: f32,
    pub delay: f32,
    pub pitch: f32,
    /// Colors, 0 (clear) to 3.
    pub bass_color: usize,
    pub treble_color: usize,
    pub comp_color: usize,
    pub reverb_color: usize,
    pub delay_color: usize,
    pub pitch_color: usize,
    /// Left/right offset (dB, + raises the right side); ignored for a mono source.
    pub balance_db: f32,
    pub output_db: f32,
    /// Host tempo for the delay.
    pub bpm: f32,
    /// A mono source (the right input is a copy of the left).
    pub mono_in: bool,
}

impl Default for VocalSettings {
    fn default() -> Self {
        Self {
            sens: 0.0,
            bass: 0.0,
            treble: 0.0,
            compress: 0.0,
            reverb: 0.0,
            delay: 0.0,
            pitch: 0.0,
            bass_color: 1,
            treble_color: 1,
            comp_color: 1,
            reverb_color: 1,
            delay_color: 1,
            pitch_color: 1,
            balance_db: 0.0,
            output_db: 0.0,
            bpm: 120.0,
            mono_in: false,
        }
    }
}

/// Peaks and reduction since the meters were last cleared.
#[derive(Debug, Clone, Copy, Default)]
pub struct VocalMeters {
    /// The input after balance and sensitivity (what the sensitivity light judges), linear.
    pub input: [f32; 2],
    pub output: [f32; 2],
    /// Compressor and de-esser reduction (dB, positive).
    pub comp_gr: f32,
    pub deess_gr: f32,
}

/// Gain of an effect return for a fader position: 1 dB per step around the house level, so
/// -10 is still in the mix, 10 dB down (only the clear color switches an effect off).
pub fn fx_gain(fader: f32) -> f32 {
    db_to_gain(fader)
}

/// A 0..1 crossfade that moves at a fixed rate.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Fade {
    pub(crate) value: f32,
    pub(crate) target: f32,
}

impl Fade {
    pub(crate) fn new(on: bool) -> Self {
        let v = on as u8 as f32;
        Self { value: v, target: v }
    }

    #[inline]
    pub(crate) fn next(&mut self, step: f32) -> f32 {
        self.value += (self.target - self.value).clamp(-step, step);
        self.value
    }
}

/// One fade per color (index 0 is clear).
#[derive(Debug, Clone, Copy)]
pub(crate) struct Selector {
    fades: [Fade; COLORS],
}

impl Selector {
    pub(crate) fn new(color: usize) -> Self {
        Self { fades: std::array::from_fn(|i| Fade::new(i == color)) }
    }

    pub(crate) fn select(&mut self, color: usize) {
        for (i, f) in self.fades.iter_mut().enumerate() {
            f.target = (i == color) as u8 as f32;
        }
    }

    pub(crate) fn snap(&mut self) {
        for f in &mut self.fades {
            f.value = f.target;
        }
    }

    #[inline]
    pub(crate) fn next(&mut self, step: f32) -> [f32; COLORS] {
        std::array::from_fn(|i| self.fades[i].next(step))
    }
}

// --- Color EQ -------------------------------------------------------------------------------

/// Bass or treble: one filter per color, each with its own gain that glides to the fader value
/// when selected and to 0 dB otherwise, so color changes don't click.
#[derive(Debug, Clone)]
struct ColorEq {
    treble: bool,
    gains: [f32; 3],
    filters: [Biquad; 3],
    states: [[BiquadState; 2]; 3],
}

impl ColorEq {
    fn new(treble: bool) -> Self {
        Self { treble, gains: [0.0; 3], filters: [Biquad::IDENTITY; 3], states: Default::default() }
    }

    fn design(treble: bool, color: usize, gain_db: f64, sr: f64) -> Biquad {
        match (treble, color) {
            (false, 0) => low_shelf(100.0, gain_db, 0.6, sr),
            (false, 1) => peaking(200.0, gain_db, 0.8, sr),
            (false, _) => peaking(420.0, gain_db, 1.0, sr),
            (true, 0) => peaking(3200.0, gain_db, 0.9, sr),
            (true, 1) => high_shelf(6500.0, gain_db, 0.7, sr),
            (true, _) => high_shelf(12000.0, gain_db, 0.7, sr),
        }
    }

    /// Moves the gains toward their targets by `k` and redesigns the filters that changed.
    fn set(&mut self, fader: f32, color: usize, k: f32, sr: f32) {
        for i in 0..3 {
            let target = if color == i + 1 { fader } else { 0.0 };
            let g = self.gains[i] + (target - self.gains[i]) * k;
            let g = if (g - target).abs() < 0.002 { target } else { g };
            if g != self.gains[i] {
                self.gains[i] = g;
                self.filters[i] = if g == 0.0 { Biquad::IDENTITY } else { Self::design(self.treble, i, g as f64, sr as f64) };
            }
        }
    }

    fn snap(&mut self, fader: f32, color: usize, sr: f32) {
        for i in 0..3 {
            let g = if color == i + 1 { fader } else { 0.0 };
            self.gains[i] = g;
            self.filters[i] = if g == 0.0 { Biquad::IDENTITY } else { Self::design(self.treble, i, g as f64, sr as f64) };
        }
    }

    fn reset(&mut self) {
        self.states.iter_mut().flatten().for_each(|s| s.reset());
    }

    #[inline]
    fn process(&mut self, x: [f64; 2]) -> [f64; 2] {
        let mut y = x;
        for i in 0..3 {
            if self.gains[i] != 0.0 {
                for c in 0..2 {
                    y[c] = self.states[i][c].process(&self.filters[i], y[c]);
                }
            }
        }
        y
    }
}

// --- Compressor -----------------------------------------------------------------------------

/// One compression stage.
#[derive(Debug, Clone, Copy)]
struct Stage {
    /// Threshold at Compress 0 (dBFS).
    threshold: f32,
    ratio: f32,
    knee: f32,
    attack_ms: f32,
    release_ms: f32,
    /// RMS (mean-square over 10 ms) or peak detection.
    rms: bool,
}

/// The stages of each compressor color (Push, Spank, Wall).
const STAGES: [[Option<Stage>; 2]; 3] = [
    [Some(Stage { threshold: -24.0, ratio: 3.0, knee: 10.0, attack_ms: 8.0, release_ms: 150.0, rms: true }), None],
    [Some(Stage { threshold: -18.0, ratio: 5.0, knee: 4.0, attack_ms: 1.0, release_ms: 60.0, rms: false }), None],
    [
        Some(Stage { threshold: -28.0, ratio: 2.5, knee: 12.0, attack_ms: 15.0, release_ms: 260.0, rms: true }),
        Some(Stage { threshold: -15.0, ratio: 12.0, knee: 3.0, attack_ms: 0.3, release_ms: 40.0, rms: false }),
    ],
];

/// Levels around here get the house amount of makeup.
const MAKEUP_REF_DB: f32 = -16.0;
const MAKEUP_SHARE: f32 = 0.55;
/// Spank's drive into its saturation stage.
const SPANK_DRIVE: f32 = 1.6;

#[derive(Debug, Clone, Copy, Default)]
struct Detector {
    ms: f32,
    peak: f32,
    gr: f32,
}

impl Detector {
    #[inline]
    fn process(&mut self, st: &Stage, x: [f32; 2], shift: f32, sr: f32) -> f32 {
        let level = if st.rms {
            let e = 0.5 * (x[0] * x[0] + x[1] * x[1]);
            self.ms += (e - self.ms) * coef(10.0, sr);
            10.0 * (self.ms + 1e-20).log10() + 3.01
        } else {
            let a = x[0].abs().max(x[1].abs());
            self.peak = if a > self.peak { a } else { self.peak + (a - self.peak) * coef(5.0, sr) };
            gain_to_db(self.peak)
        };
        let target = soft_knee(level - (st.threshold + shift), st.ratio, st.knee);
        let ms = if target > self.gr { st.attack_ms } else { st.release_ms };
        self.gr += (target - self.gr) * coef(ms, sr);
        self.gr
    }
}

fn makeup_db(st: &Stage, shift: f32) -> f32 {
    (MAKEUP_REF_DB - (st.threshold + shift)).max(0.0) * (1.0 - 1.0 / st.ratio) * MAKEUP_SHARE
}

// --- De-esser -------------------------------------------------------------------------------

const DEESS_HZ: f64 = 6500.0;
const DEESS_SHELF_HZ: f64 = 4800.0;
const DEESS_MAX_DB: f32 = 8.0;

#[derive(Debug, Clone)]
struct DeEsser {
    detector: Biquad,
    det_state: BiquadState,
    band_env: f32,
    full_env: f32,
    gr: f32,
    shelf: Biquad,
    shelf_gr: f32,
    states: [BiquadState; 2],
}

impl DeEsser {
    fn new(sr: f32) -> Self {
        Self {
            detector: band(DEESS_HZ, 1.4, false, sr as f64),
            det_state: BiquadState::default(),
            band_env: 0.0,
            full_env: 0.0,
            gr: 0.0,
            shelf: Biquad::IDENTITY,
            shelf_gr: 0.0,
            states: Default::default(),
        }
    }

    fn reset(&mut self) {
        self.det_state.reset();
        self.states.iter_mut().for_each(|s| s.reset());
        self.band_env = 0.0;
        self.full_env = 0.0;
        self.gr = 0.0;
        self.shelf = Biquad::IDENTITY;
        self.shelf_gr = 0.0;
    }

    /// Redesigns the shelf for the current reduction (once per block).
    fn update(&mut self, sr: f32) {
        if (self.gr - self.shelf_gr).abs() > 0.05 || (self.gr == 0.0 && self.shelf_gr != 0.0) {
            self.shelf_gr = if self.gr < 0.05 { 0.0 } else { self.gr };
            self.shelf = if self.shelf_gr == 0.0 { Biquad::IDENTITY } else { high_shelf(DEESS_SHELF_HZ, -self.shelf_gr as f64, 0.7, sr as f64) };
        }
    }

    #[inline]
    fn process(&mut self, x: [f64; 2], sr: f32) -> [f64; 2] {
        let mono = 0.5 * (x[0] + x[1]);
        let b = self.det_state.process(&self.detector, mono) as f32;
        let m = mono as f32;
        // Both envelopes with the same ballistics, so their ratio is fair
        self.band_env += (b * b - self.band_env) * coef(if b * b > self.band_env { 1.0 } else { 50.0 }, sr);
        self.full_env += (m * m - self.full_env) * coef(if m * m > self.full_env { 1.0 } else { 50.0 }, sr);
        let band_db = 10.0 * (self.band_env + 1e-20).log10();
        let full_db = 10.0 * (self.full_env + 1e-20).log10();
        // Sibilance: the 6.5 kHz band within 8 dB of the whole signal, and loud enough
        let excess = (band_db - full_db + 8.0).max(0.0).min((band_db + 45.0).max(0.0));
        let target = (excess * 0.8).min(DEESS_MAX_DB);
        self.gr += (target - self.gr) * coef(if target > self.gr { 1.0 } else { 80.0 }, sr);
        if self.shelf_gr == 0.0 {
            return x;
        }
        [self.states[0].process(&self.shelf, x[0]), self.states[1].process(&self.shelf, x[1])]
    }
}

// --- Reverb ---------------------------------------------------------------------------------

const FDN_LINES: usize = 8;
/// Line lengths at 48 kHz and size 1 (samples).
const FDN_LENGTHS: [f32; FDN_LINES] = [1499.0, 1693.0, 1867.0, 2053.0, 2251.0, 2399.0, 2617.0, 2789.0];
const FDN_SIGNS_L: [f32; FDN_LINES] = [1.0, -1.0, 1.0, 1.0, -1.0, 1.0, -1.0, -1.0];
const FDN_SIGNS_R: [f32; FDN_LINES] = [1.0, 1.0, -1.0, 1.0, 1.0, -1.0, -1.0, 1.0];
/// Input diffuser delays (ms) for the left and right sides.
const DIFFUSERS: [[f32; 4]; 2] = [[4.77, 3.59, 12.73, 9.31], [4.91, 3.71, 12.97, 9.53]];
const MOD_DEPTH: f32 = 6.0;

#[derive(Debug, Clone, Copy)]
pub(crate) struct RoomShape {
    pub(crate) size: f32,
    pub(crate) t60: f32,
    pub(crate) damping_hz: f32,
    pub(crate) predelay_ms: f32,
    pub(crate) send_hp: f32,
    pub(crate) send_lp: f32,
    pub(crate) diffusion: f32,
    /// House return level (dB).
    pub(crate) level_db: f32,
}

/// Tight, Large and Chamber.
const ROOMS: [RoomShape; 3] = [
    RoomShape { size: 0.55, t60: 0.9, damping_hz: 7500.0, predelay_ms: 8.0, send_hp: 250.0, send_lp: 9000.0, diffusion: 0.6, level_db: -14.0 },
    RoomShape { size: 1.25, t60: 2.8, damping_hz: 5000.0, predelay_ms: 35.0, send_hp: 300.0, send_lp: 7500.0, diffusion: 0.65, level_db: -17.0 },
    // A deep, highly reflective echo chamber: long, wide and washy
    RoomShape { size: 1.15, t60: 3.8, damping_hz: 7000.0, predelay_ms: 22.0, send_hp: 200.0, send_lp: 8500.0, diffusion: 0.75, level_db: -17.0 },
];

/// One-pole filters (high-pass and low-pass) on a send.
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct SendFilter {
    hp_k: f32,
    lp_k: f32,
    lp: [f32; 2],
    hp_lp: [f32; 2],
}

impl SendFilter {
    pub(crate) fn new(hp: f32, lp: f32, sr: f32) -> Self {
        let k = |f: f32| 1.0 - (-std::f32::consts::TAU * f / sr).exp();
        Self { hp_k: k(hp), lp_k: k(lp), ..Default::default() }
    }

    #[inline]
    pub(crate) fn process(&mut self, c: usize, x: f32) -> f32 {
        self.hp_lp[c] += (x - self.hp_lp[c]) * self.hp_k;
        let h = x - self.hp_lp[c];
        self.lp[c] += (h - self.lp[c]) * self.lp_k;
        self.lp[c]
    }

    pub(crate) fn reset(&mut self) {
        self.lp = [0.0; 2];
        self.hp_lp = [0.0; 2];
    }
}

#[derive(Debug, Clone)]
pub(crate) struct Allpass {
    buf: Vec<f32>,
    pos: usize,
}

impl Allpass {
    fn new(len: usize) -> Self {
        Self { buf: vec![0.0; len.max(1)], pos: 0 }
    }

    #[inline]
    fn process(&mut self, x: f32, g: f32) -> f32 {
        let d = self.buf[self.pos];
        let v = x + g * d;
        self.buf[self.pos] = v;
        self.pos = (self.pos + 1) % self.buf.len();
        d - g * v
    }
}

/// An eight-line feedback delay network with input diffusion, damping and slow modulation.
#[derive(Debug, Clone)]
pub(crate) struct Fdn {
    shape: RoomShape,
    sr: f32,
    lines: Vec<Vec<f32>>,
    len: [f32; FDN_LINES],
    gain: [f32; FDN_LINES],
    damp: [f32; FDN_LINES],
    damp_k: f32,
    write: usize,
    pre: [Vec<f32>; 2],
    pre_len: usize,
    pre_pos: usize,
    diffusers: [Vec<Allpass>; 2],
    send: SendFilter,
    lfo: f32,
    lfo_step: f32,
    /// Samples since the input was last non-silent; the network sleeps once the tail is gone.
    quiet: usize,
    sleep_after: usize,
    asleep: bool,
}

impl Fdn {
    pub(crate) fn new(shape: RoomShape, sr: f32) -> Self {
        let scale = shape.size * sr / 48_000.0;
        let len: [f32; FDN_LINES] = std::array::from_fn(|i| (FDN_LENGTHS[i] * scale).round());
        let cap = len.iter().fold(0.0f32, |a, b| a.max(*b)) as usize + MOD_DEPTH as usize * 4 + 4;
        let gain = std::array::from_fn(|i| 10f32.powf(-3.0 * len[i] / (shape.t60 * sr)));
        let pre_len = ((shape.predelay_ms * 0.001 * sr) as usize).max(1);
        Self {
            shape,
            sr,
            lines: (0..FDN_LINES).map(|_| vec![0.0; cap]).collect(),
            len,
            gain,
            damp: [0.0; FDN_LINES],
            damp_k: 1.0 - (-std::f32::consts::TAU * shape.damping_hz / sr).exp(),
            write: 0,
            pre: [vec![0.0; pre_len + 1], vec![0.0; pre_len + 1]],
            pre_len,
            pre_pos: 0,
            diffusers: std::array::from_fn(|c| DIFFUSERS[c].iter().map(|ms| Allpass::new((ms * 0.001 * sr * shape.size.sqrt()) as usize)).collect()),
            send: SendFilter::new(shape.send_hp, shape.send_lp, sr),
            lfo: 0.0,
            lfo_step: std::f32::consts::TAU * 0.6 / sr,
            quiet: usize::MAX / 2,
            sleep_after: ((shape.t60 * 1.2 + 0.3) * sr) as usize,
            asleep: true,
        }
    }

    pub(crate) fn clear(&mut self) {
        self.lines.iter_mut().for_each(|l| l.fill(0.0));
        self.pre.iter_mut().for_each(|p| p.fill(0.0));
        for d in self.diffusers.iter_mut().flatten() {
            d.buf.fill(0.0);
        }
        self.damp = [0.0; FDN_LINES];
        self.send.reset();
    }

    pub(crate) fn reset(&mut self) {
        self.clear();
        self.quiet = usize::MAX / 2;
        self.asleep = true;
    }

    #[inline]
    pub(crate) fn process(&mut self, x: [f32; 2]) -> [f32; 2] {
        if x[0] != 0.0 || x[1] != 0.0 {
            self.quiet = 0;
            self.asleep = false;
        } else if !self.asleep {
            self.quiet += 1;
            if self.quiet > self.sleep_after {
                self.asleep = true;
                self.clear();
            }
        }
        if self.asleep {
            return [0.0; 2];
        }
        // Send filters, pre-delay and diffusion
        let mut inp = [0.0f32; 2];
        let read = (self.pre_pos + 1) % (self.pre_len + 1);
        for c in 0..2 {
            let f = self.send.process(c, x[c]);
            self.pre[c][self.pre_pos] = f;
            let mut v = self.pre[c][read];
            for d in &mut self.diffusers[c] {
                v = d.process(v, self.shape.diffusion);
            }
            inp[c] = v;
        }
        self.pre_pos = read;

        // Read the lines (slowly modulated, linear interpolation), damp and decay
        self.lfo += self.lfo_step;
        if self.lfo > std::f32::consts::TAU {
            self.lfo -= std::f32::consts::TAU;
        }
        let cap = self.lines[0].len();
        let mut v = [0.0f32; FDN_LINES];
        let mut out = [0.0f32; 2];
        for i in 0..FDN_LINES {
            let m = MOD_DEPTH * self.sr / 48_000.0 * (self.lfo + i as f32 * 0.785).sin();
            let d = self.len[i] + m;
            let pos = self.write as f32 + cap as f32 - d;
            let i0 = pos as usize % cap;
            let frac = pos.fract();
            let line = &self.lines[i];
            let s = line[i0] + (line[(i0 + 1) % cap] - line[i0]) * frac;
            out[0] += s * FDN_SIGNS_L[i];
            out[1] += s * FDN_SIGNS_R[i];
            self.damp[i] += (s - self.damp[i]) * self.damp_k;
            v[i] = self.damp[i] * self.gain[i];
        }
        // Householder feedback
        let sum: f32 = v.iter().sum::<f32>() * (2.0 / FDN_LINES as f32);
        for i in 0..FDN_LINES {
            self.lines[i][self.write] = v[i] - sum + inp[i % 2] * 0.5;
        }
        self.write = (self.write + 1) % cap;
        let norm = 1.0 / (FDN_LINES as f32).sqrt();
        [out[0] * norm, out[1] * norm]
    }
}

// --- Delay ----------------------------------------------------------------------------------

#[derive(Debug, Clone, Copy)]
struct EchoShape {
    feedback: f32,
    ping_pong: bool,
    /// Ping-pong: the first repeat comes from the right.
    start_right: bool,
    send_hp: f32,
    send_lp: f32,
    level_db: f32,
}

/// Slap, Eighth and Quarter.
const ECHOES: [EchoShape; 3] = [
    EchoShape { feedback: 0.12, ping_pong: false, start_right: false, send_hp: 300.0, send_lp: 4500.0, level_db: -16.0 },
    EchoShape { feedback: 0.28, ping_pong: true, start_right: false, send_hp: 250.0, send_lp: 5000.0, level_db: -18.0 },
    EchoShape { feedback: 0.35, ping_pong: true, start_right: true, send_hp: 250.0, send_lp: 3500.0, level_db: -19.0 },
];

#[derive(Debug, Clone)]
struct Echo {
    shape: EchoShape,
    beats: f32,
    sr: f32,
    buf: [Vec<f32>; 2],
    write: usize,
    /// Current delay time (samples), gliding to the tempo's.
    time: f32,
    send: SendFilter,
    tone: [f32; 2],
    tone_k: f32,
    quiet: usize,
    asleep: bool,
}

impl Echo {
    fn new(shape: EchoShape, beats: f32, sr: f32) -> Self {
        let cap = (MAX_DELAY_S * sr) as usize + 4;
        Self {
            shape,
            beats,
            sr,
            buf: [vec![0.0; cap], vec![0.0; cap]],
            write: 0,
            time: beats * 0.5 * sr,
            send: SendFilter::new(shape.send_hp, shape.send_lp, sr),
            tone: [0.0; 2],
            tone_k: 1.0 - (-std::f32::consts::TAU * shape.send_lp / sr).exp(),
            quiet: usize::MAX / 2,
            asleep: true,
        }
    }

    fn target(&self, bpm: f32) -> f32 {
        (self.beats * 60.0 / bpm.clamp(20.0, 999.0) * self.sr).min(MAX_DELAY_S * self.sr - 2.0)
    }

    fn reset(&mut self, bpm: f32) {
        self.buf.iter_mut().for_each(|b| b.fill(0.0));
        self.send.reset();
        self.tone = [0.0; 2];
        self.time = self.target(bpm);
        self.quiet = usize::MAX / 2;
        self.asleep = true;
    }

    #[inline]
    fn process(&mut self, x: [f32; 2], bpm: f32) -> [f32; 2] {
        let target = self.target(bpm);
        self.time += (target - self.time) * coef(150.0, self.sr);
        if x[0] != 0.0 || x[1] != 0.0 {
            self.quiet = 0;
            if self.asleep {
                self.asleep = false;
                self.time = target;
            }
        } else if !self.asleep {
            self.quiet += 1;
            // Repeats fall 60 dB after this many delay times
            let repeats = (-3.0 / self.shape.feedback.log10()).max(1.0) + 1.0;
            if self.quiet as f32 > self.time * repeats * if self.shape.ping_pong { 2.0 } else { 1.0 } {
                self.asleep = true;
                self.buf.iter_mut().for_each(|b| b.fill(0.0));
                self.tone = [0.0; 2];
            }
        }
        if self.asleep {
            return [0.0; 2];
        }
        let cap = self.buf[0].len();
        let pos = self.write as f32 + cap as f32 - self.time;
        let i0 = pos as usize % cap;
        let frac = pos.fract();
        let mut r = [0.0f32; 2];
        for c in 0..2 {
            let b = &self.buf[c];
            r[c] = b[i0] + (b[(i0 + 1) % cap] - b[i0]) * frac;
            // Each repeat a little darker
            self.tone[c] += (r[c] - self.tone[c]) * self.tone_k;
        }
        let fb = self.shape.feedback;
        let s = [self.send.process(0, x[0]), self.send.process(1, x[1])];
        if self.shape.ping_pong {
            let mono = 0.5 * (s[0] + s[1]);
            let (a, b) = if self.shape.start_right { (1, 0) } else { (0, 1) };
            self.buf[a][self.write] = mono + fb * self.tone[b];
            self.buf[b][self.write] = fb * self.tone[a];
        } else {
            for c in 0..2 {
                self.buf[c][self.write] = s[c] + fb * self.tone[c];
            }
        }
        self.write = (self.write + 1) % cap;
        r
    }
}

// --- Pitch doubler --------------------------------------------------------------------------

#[derive(Debug, Clone, Copy)]
pub(crate) struct Voice {
    pub(crate) cents: f32,
    pub(crate) delay_ms: f32,
    /// Output side: 0 left, 1 right.
    pub(crate) side: usize,
    pub(crate) gain: f32,
    /// Slow pitch drift (cents) and its rate (Hz).
    pub(crate) wobble: f32,
    pub(crate) wobble_hz: f32,
}

pub(crate) const NO_VOICE: Voice = Voice { cents: 0.0, delay_ms: 0.0, side: 0, gain: 0.0, wobble: 0.0, wobble_hz: 0.0 };

/// Stereo, Wide and Spreader (up to four voices each) and their house levels.
const DOUBLES: [([Voice; 4], f32); 3] = [
    (
        [
            Voice { cents: 9.0, delay_ms: 12.0, side: 0, gain: 1.0, wobble: 0.0, wobble_hz: 0.0 },
            Voice { cents: -9.0, delay_ms: 18.0, side: 1, gain: 1.0, wobble: 0.0, wobble_hz: 0.0 },
            NO_VOICE,
            NO_VOICE,
        ],
        -11.0,
    ),
    (
        [
            Voice { cents: 16.0, delay_ms: 22.0, side: 0, gain: 1.0, wobble: 0.0, wobble_hz: 0.0 },
            Voice { cents: -16.0, delay_ms: 30.0, side: 1, gain: 1.0, wobble: 0.0, wobble_hz: 0.0 },
            NO_VOICE,
            NO_VOICE,
        ],
        -11.0,
    ),
    (
        [
            Voice { cents: 24.0, delay_ms: 36.0, side: 0, gain: 0.8, wobble: 3.0, wobble_hz: 0.23 },
            Voice { cents: -7.0, delay_ms: 10.0, side: 0, gain: 0.6, wobble: 2.0, wobble_hz: 0.37 },
            Voice { cents: -24.0, delay_ms: 42.0, side: 1, gain: 0.8, wobble: 3.0, wobble_hz: 0.29 },
            Voice { cents: 7.0, delay_ms: 14.0, side: 1, gain: 0.6, wobble: 2.0, wobble_hz: 0.41 },
        ],
        -13.0,
    ),
];
/// The pitch shifter's grain length (ms).
const GRAIN_MS: f32 = 50.0;

/// A two-tap delay-line pitch shifter with a slowly drifting offset.
#[derive(Debug, Clone, Copy, Default)]
struct Shifter {
    phase: f32,
    lfo: f32,
}

#[derive(Debug, Clone)]
pub(crate) struct Doubler {
    sr: f32,
    buf: [Vec<f32>; 2],
    write: usize,
    shifters: [[Shifter; 4]; 3],
    grain: f32,
    /// The three colors' voices (and house levels, unused here).
    table: &'static [([Voice; 4], f32); 3],
}

impl Doubler {
    pub(crate) fn new(sr: f32, table: &'static [([Voice; 4], f32); 3]) -> Self {
        let longest = table.iter().flat_map(|t| t.0.iter()).fold(0.0f32, |a, v| a.max(v.delay_ms));
        let cap = ((longest + GRAIN_MS + 10.0) * 0.001 * sr) as usize;
        let mut shifters = [[Shifter::default(); 4]; 3];
        for (k, set) in shifters.iter_mut().enumerate() {
            for (v, s) in set.iter_mut().enumerate() {
                s.phase = (k * 4 + v) as f32 * 0.137 % 1.0;
            }
        }
        Self { sr, buf: [vec![0.0; cap], vec![0.0; cap]], write: 0, shifters, grain: GRAIN_MS * 0.001 * sr, table }
    }

    pub(crate) fn reset(&mut self) {
        self.buf.iter_mut().for_each(|b| b.fill(0.0));
    }

    #[inline]
    pub(crate) fn read(buf: &[f32], write: usize, delay: f32) -> f32 {
        let cap = buf.len();
        let pos = write as f32 + cap as f32 - delay;
        let i0 = pos as usize % cap;
        let frac = pos.fract();
        buf[i0] + (buf[(i0 + 1) % cap] - buf[i0]) * frac
    }

    /// Processes one sample; `mix` holds each color's level (0 skips it).
    #[inline]
    pub(crate) fn process(&mut self, x: [f32; 2], mix: [f32; 3]) -> [f32; 2] {
        let cap = self.buf[0].len();
        self.buf[0][self.write] = x[0];
        self.buf[1][self.write] = x[1];
        let mut out = [0.0f32; 2];
        for (k, (voices, _)) in self.table.iter().enumerate() {
            if mix[k] == 0.0 {
                continue;
            }
            for (v, voice) in voices.iter().enumerate() {
                if voice.gain == 0.0 {
                    continue;
                }
                let sh = &mut self.shifters[k][v];
                let mut cents = voice.cents;
                if voice.wobble != 0.0 {
                    sh.lfo += std::f32::consts::TAU * voice.wobble_hz / self.sr;
                    if sh.lfo > std::f32::consts::TAU {
                        sh.lfo -= std::f32::consts::TAU;
                    }
                    cents += voice.wobble * sh.lfo.sin();
                }
                let ratio = 2f32.powf(cents / 1200.0);
                sh.phase = (sh.phase + (1.0 - ratio) / self.grain).rem_euclid(1.0);
                let base = voice.delay_ms * 0.001 * self.sr;
                let (pa, pb) = (sh.phase, (sh.phase + 0.5) % 1.0);
                let src = &self.buf[voice.side];
                let a = Self::read(src, self.write, base + pa * self.grain);
                let b = Self::read(src, self.write, base + pb * self.grain);
                let wa = (std::f32::consts::PI * pa).sin().powi(2);
                let wb = (std::f32::consts::PI * pb).sin().powi(2);
                out[voice.side] += (a * wa + b * wb) * voice.gain * mix[k];
            }
        }
        self.write = (self.write + 1) % cap;
        out
    }
}

// --- The chain ------------------------------------------------------------------------------

pub struct Vocals {
    sr: f32,
    settings: VocalSettings,
    hp: Biquad,
    hp_state: [BiquadState; 2],
    bass: ColorEq,
    treble: ColorEq,
    comp: Selector,
    detectors: [[Detector; 2]; 3],
    deess: DeEsser,
    rooms: [Fdn; 3],
    reverb_sel: Selector,
    echoes: [Echo; 3],
    delay_sel: Selector,
    doubler: Doubler,
    pitch_sel: Selector,
    /// Block-rate values (smoothed by the plugin's parameters).
    sens_gain: f32,
    balance: [f32; 2],
    comp_shift: f32,
    makeup: [f32; 3],
    returns: [f32; 3],
    /// House levels (linear) of the reverb, delay and pitch colors.
    house: [[f32; 3]; 3],
    output_gain: f32,
    step: f32,
}

impl Vocals {
    pub fn new(sample_rate: f32) -> Self {
        let sr = sample_rate;
        let s = VocalSettings::default();
        let mut v = Self {
            sr,
            settings: s,
            hp: high_pass2(70.0, std::f64::consts::FRAC_1_SQRT_2, sr as f64),
            hp_state: Default::default(),
            bass: ColorEq::new(false),
            treble: ColorEq::new(true),
            comp: Selector::new(s.comp_color),
            detectors: Default::default(),
            deess: DeEsser::new(sr),
            rooms: std::array::from_fn(|i| Fdn::new(ROOMS[i], sr)),
            reverb_sel: Selector::new(s.reverb_color),
            echoes: std::array::from_fn(|i| Echo::new(ECHOES[i], DELAY_BEATS[i], sr)),
            delay_sel: Selector::new(s.delay_color),
            doubler: Doubler::new(sr, &DOUBLES),
            pitch_sel: Selector::new(s.pitch_color),
            sens_gain: 1.0,
            balance: [1.0; 2],
            comp_shift: 0.0,
            makeup: [1.0; 3],
            returns: [1.0; 3],
            house: [
                ROOMS.map(|r| db_to_gain(r.level_db)),
                ECHOES.map(|e| db_to_gain(e.level_db)),
                DOUBLES.map(|d| db_to_gain(d.1)),
            ],
            output_gain: 1.0,
            step: 1.0 / (FADE_MS * 0.001 * sr),
        };
        v.set(s, 0);
        v.snap();
        v
    }

    /// Latency in samples (none: everything runs in real time).
    pub fn latency(&self) -> usize {
        0
    }

    pub fn reset(&mut self) {
        self.hp_state.iter_mut().for_each(|s| s.reset());
        self.bass.reset();
        self.treble.reset();
        self.detectors = Default::default();
        self.deess.reset();
        self.rooms.iter_mut().for_each(|r| r.reset());
        let bpm = self.settings.bpm;
        self.echoes.iter_mut().for_each(|e| e.reset(bpm));
        self.doubler.reset();
        self.snap();
    }

    /// Jumps every crossfade and glide to its target (after loading a state).
    pub fn snap(&mut self) {
        let s = self.settings;
        self.bass.snap(s.bass, s.bass_color, self.sr);
        self.treble.snap(s.treble, s.treble_color, self.sr);
        self.comp.snap();
        self.reverb_sel.snap();
        self.delay_sel.snap();
        self.pitch_sel.snap();
    }

    /// New settings for the next `block` samples.
    pub fn set(&mut self, s: VocalSettings, block: usize) {
        self.settings = s;
        let k = 1.0 - (-(block as f32) / (FADE_MS * 0.001 * self.sr)).exp();
        self.bass.set(s.bass, s.bass_color, k, self.sr);
        self.treble.set(s.treble, s.treble_color, k, self.sr);
        self.comp.select(s.comp_color);
        self.reverb_sel.select(s.reverb_color);
        self.delay_sel.select(s.delay_color);
        self.pitch_sel.select(s.pitch_color);
        self.deess.update(self.sr);
        self.sens_gain = db_to_gain(s.sens * SENS_DB_PER_STEP);
        self.balance = if s.mono_in { [1.0; 2] } else { [db_to_gain(-s.balance_db / 2.0), db_to_gain(s.balance_db / 2.0)] };
        self.comp_shift = -s.compress * COMP_DB_PER_STEP;
        for (i, stages) in STAGES.iter().enumerate() {
            // The first stage sets the makeup; a later one only catches what gets past it
            let db: f32 = stages.iter().flatten().enumerate().map(|(j, st)| makeup_db(st, self.comp_shift) * if j == 0 { 1.0 } else { 0.3 }).sum();
            self.makeup[i] = db_to_gain(db);
        }
        self.returns = [fx_gain(s.reverb), fx_gain(s.delay), fx_gain(s.pitch)];
        self.output_gain = db_to_gain(s.output_db);
    }

    pub fn process(&mut self, x: [f32; 2], meters: &mut VocalMeters) -> [f32; 2] {
        let sr = self.sr;
        let x = if self.settings.mono_in { [x[0], x[0]] } else { x };
        let driven = [x[0] * self.balance[0] * self.sens_gain, x[1] * self.balance[1] * self.sens_gain];
        meters.input[0] = meters.input[0].max(driven[0].abs());
        meters.input[1] = meters.input[1].max(driven[1].abs());

        // Fixed high-pass, then the color EQs
        let mut v = [0.0f64; 2];
        for c in 0..2 {
            v[c] = self.hp_state[c].process(&self.hp, driven[c] as f64);
        }
        let v = self.treble.process(self.bass.process(v));
        let e = [v[0] as f32, v[1] as f32];

        // Compress: every color runs, the selector crossfades between them
        let fades = self.comp.next(self.step);
        let mut y = [e[0] * fades[0], e[1] * fades[0]];
        let mut gr_total = 0.0;
        for k in 0..3 {
            // Stages in series: each one hears the signal after the reduction before it
            let mut gr = 0.0;
            for (st, det) in STAGES[k].iter().zip(self.detectors[k].iter_mut()) {
                if let Some(st) = st {
                    let g = db_to_gain(-gr);
                    gr += det.process(st, [e[0] * g, e[1] * g], self.comp_shift, sr);
                }
            }
            if fades[k + 1] == 0.0 {
                continue;
            }
            gr_total += gr * fades[k + 1];
            let g = db_to_gain(-gr) * self.makeup[k] * fades[k + 1];
            for c in 0..2 {
                let mut s = e[c] * g;
                if k == 1 {
                    // Spank: a touch of grit on the peaks
                    s = (s * SPANK_DRIVE).tanh() / SPANK_DRIVE;
                }
                y[c] += s;
            }
        }
        meters.comp_gr = meters.comp_gr.max(gr_total);

        // Fixed de-esser, then take the sensitivity back out
        let d = self.deess.process([y[0] as f64, y[1] as f64], sr);
        meters.deess_gr = meters.deess_gr.max(self.deess.gr);
        let undo = 1.0 / self.sens_gain;
        let dry = [d[0] as f32 * undo, d[1] as f32 * undo];

        // Effects (the clear color stops a send; its tail rings out)
        let mut wet = [0.0f32; 2];
        let rf = self.reverb_sel.next(self.step);
        let mut verb = [0.0f32; 2];
        for k in 0..3 {
            let send = rf[k + 1] * self.house[0][k];
            let r = self.rooms[k].process([dry[0] * send, dry[1] * send]);
            verb[0] += r[0];
            verb[1] += r[1];
        }
        let df = self.delay_sel.next(self.step);
        let mut echo = [0.0f32; 2];
        let bpm = self.settings.bpm;
        for k in 0..3 {
            let send = df[k + 1] * self.house[1][k];
            let r = self.echoes[k].process([dry[0] * send, dry[1] * send], bpm);
            echo[0] += r[0];
            echo[1] += r[1];
        }
        let pf = self.pitch_sel.next(self.step);
        let mix: [f32; 3] = std::array::from_fn(|k| pf[k + 1] * self.house[2][k]);
        let dbl = self.doubler.process(dry, mix);
        for c in 0..2 {
            wet[c] = verb[c] * self.returns[0] + echo[c] * self.returns[1] + dbl[c] * self.returns[2];
        }

        let out = [(dry[0] + wet[0]) * self.output_gain, (dry[1] + wet[1]) * self.output_gain];
        meters.output[0] = meters.output[0].max(out[0].abs());
        meters.output[1] = meters.output[1].max(out[1].abs());
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SR: f32 = 48_000.0;

    fn quiet() -> VocalSettings {
        VocalSettings { comp_color: 0, reverb_color: 0, delay_color: 0, pitch_color: 0, ..Default::default() }
    }

    /// RMS gain for a sine at `freq` (after the first 0.5 s).
    fn sine_gain(s: VocalSettings, freq: f32, amp: f32) -> f32 {
        let mut v = Vocals::new(SR);
        v.set(s, 32);
        v.snap();
        let mut m = VocalMeters::default();
        let (mut ei, mut eo) = (0.0f64, 0.0f64);
        for n in 0..(SR as usize) {
            if n % 32 == 0 {
                v.set(s, 32);
            }
            let x = amp * (std::f32::consts::TAU * freq * n as f32 / SR).sin();
            let y = v.process([x, x], &mut m);
            if n > SR as usize / 2 {
                ei += (x * x) as f64;
                eo += (y[0] * y[0]) as f64;
            }
        }
        (eo / ei).sqrt() as f32
    }

    #[test]
    fn clear_chain_is_transparent_in_the_midrange() {
        let g = sine_gain(quiet(), 1000.0, 0.1);
        assert!((gain_to_db(g)).abs() < 0.3, "{}", gain_to_db(g));
    }

    #[test]
    fn eq_colors_do_nothing_at_zero_and_boost_when_raised() {
        for color in 0..COLORS {
            let s = VocalSettings { bass_color: color, treble_color: color, ..quiet() };
            let g = sine_gain(s, 1000.0, 0.1);
            assert!(gain_to_db(g).abs() < 0.3);
        }
        let flat = sine_gain(quiet(), 100.0, 0.1);
        let sub = sine_gain(VocalSettings { bass: 8.0, bass_color: 1, ..quiet() }, 100.0, 0.1);
        assert!(gain_to_db(sub / flat) > 3.0);
        // Quiet enough that the de-esser leaves the tone alone
        let flat = sine_gain(quiet(), 12000.0, 0.003);
        let roof = sine_gain(VocalSettings { treble: 10.0, treble_color: 3, ..quiet() }, 12000.0, 0.003);
        assert!(gain_to_db(roof / flat) > 3.0);
    }

    #[test]
    fn compress_fader_sets_the_amount() {
        let mut v = Vocals::new(SR);
        let mut gr = Vec::new();
        for compress in [-10.0, 0.0, 10.0] {
            for color in 1..COLORS {
                let s = VocalSettings { compress, comp_color: color, ..quiet() };
                v.set(s, 32);
                v.snap();
                let mut m = VocalMeters::default();
                for n in 0..(SR as usize) {
                    if n == SR as usize / 2 {
                        m = VocalMeters::default();
                    }
                    let x = 0.4 * (std::f32::consts::TAU * 440.0 * n as f32 / SR).sin();
                    v.process([x, x], &mut m);
                }
                gr.push((compress, color, m.comp_gr));
            }
        }
        for color in 1..COLORS {
            let at = |c: f32| gr.iter().find(|g| g.0 == c && g.1 == color).unwrap().2;
            assert!(at(-10.0) < at(0.0) && at(0.0) < at(10.0), "{gr:?}");
            assert!(at(0.0) > 2.0, "{gr:?}");
        }
    }

    #[test]
    fn sensitivity_changes_compression_not_level() {
        let lo = sine_gain(VocalSettings { sens: -5.0, ..quiet() }, 1000.0, 0.1);
        let hi = sine_gain(VocalSettings { sens: 5.0, ..quiet() }, 1000.0, 0.1);
        assert!(gain_to_db(hi / lo).abs() < 0.3);
    }

    #[test]
    fn reverb_rings_on_and_delay_repeats_on_the_beat() {
        let mut v = Vocals::new(SR);
        let s = VocalSettings { comp_color: 0, reverb: 0.0, reverb_color: 2, delay_color: 0, pitch_color: 0, ..Default::default() };
        v.set(s, 32);
        v.snap();
        let mut m = VocalMeters::default();
        let mut tail = 0.0f32;
        for n in 0..(SR as usize) {
            let x = if n < 480 { 0.5 } else { 0.0 };
            let y = v.process([x, x], &mut m);
            if n > SR as usize / 2 {
                tail = tail.max(y[0].abs());
            }
        }
        assert!(tail > 1e-4, "{tail}");

        // An eighth note at 120 BPM: 250 ms
        let mut v = Vocals::new(SR);
        let s = VocalSettings { comp_color: 0, reverb_color: 0, delay: 0.0, delay_color: 2, pitch_color: 0, bpm: 120.0, ..Default::default() };
        v.set(s, 32);
        v.snap();
        let mut peak = (0usize, 0.0f32);
        for n in 0..(SR as usize / 2) {
            let x = if n == 0 { 1.0 } else { 0.0 };
            let y = v.process([x, x], &mut m);
            if n > 100 && y[0].abs() > peak.1 {
                peak = (n, y[0].abs());
            }
        }
        let expected = (0.25 * SR) as usize;
        assert!(peak.0.abs_diff(expected) < 200, "{peak:?} vs {expected}");
    }

    #[test]
    fn doubler_widens_a_mono_source() {
        let mut v = Vocals::new(SR);
        let s = VocalSettings { comp_color: 0, reverb_color: 0, delay_color: 0, pitch: 0.0, pitch_color: 3, mono_in: true, ..Default::default() };
        v.set(s, 32);
        v.snap();
        let mut m = VocalMeters::default();
        let mut side = 0.0f64;
        for n in 0..(SR as usize) {
            let x = 0.3 * (std::f32::consts::TAU * 220.0 * n as f32 / SR).sin();
            let y = v.process([x, 0.0], &mut m);
            assert!(y[0].is_finite() && y[1].is_finite());
            side += ((y[0] - y[1]) as f64).powi(2);
        }
        assert!(side > 1.0, "{side}");
    }

    #[test]
    fn de_esser_tames_sibilance() {
        let mut v = Vocals::new(SR);
        v.set(quiet(), 32);
        let mut m = VocalMeters::default();
        for n in 0..(SR as usize / 2) {
            if n % 32 == 0 {
                v.set(quiet(), 32);
            }
            let x = 0.3 * (std::f32::consts::TAU * 6500.0 * n as f32 / SR).sin();
            v.process([x, x], &mut m);
        }
        assert!(m.deess_gr > 3.0, "{}", m.deess_gr);

        // A bright, buzzy voice without sibilance is left alone
        let mut v = Vocals::new(SR);
        v.set(quiet(), 32);
        let mut m = VocalMeters::default();
        for n in 0..(SR as usize / 2) {
            if n % 32 == 0 {
                v.set(quiet(), 32);
            }
            let x = 0.3 * (2.0 * (n as f32 * 220.0 / SR).fract() - 1.0);
            v.process([x, x], &mut m);
        }
        assert!(m.deess_gr < 1.5, "{}", m.deess_gr);
    }

    #[test]
    fn effects_stay_in_the_mix_at_the_bottom() {
        assert!((gain_to_db(fx_gain(-10.0)) + 10.0).abs() < 1e-3);
        assert!((fx_gain(0.0) - 1.0).abs() < 1e-6);
        assert!((gain_to_db(fx_gain(10.0)) - 10.0).abs() < 1e-3);
    }

    #[test]
    fn chamber_is_the_longest_room() {
        let t = ROOMS.map(|r| r.t60);
        assert!(t[0] <= 1.0 && (2.0..=3.0).contains(&t[1]) && t[2] >= 3.5, "{t:?}");
    }
}
