//! The Maximizer: loudness maximization with a look-ahead brickwall limiter.
//!
//! Signal flow: Gain → Upward Compress → Soft Clip (4x oversampled) → Transient Emphasis →
//! limiter (the selected mode) → output level → a final brickwall stage that guarantees the
//! output level (sample or true peak).
//!
//! Every limiter shares one gain core: the gain each sample needs is released by a
//! program-dependent model, held at its minimum over the look-ahead and averaged, so the gain
//! has reached what a peak needs by the time the (delayed) peak arrives, along a smooth curve.
//! The modes differ in look-ahead and release behavior:
//!
//! - **Low Latency**: short look-ahead, adaptive release.
//! - **Adaptive I**: release slows down where the material is bass-heavy (where fast gain
//!   changes would distort) and speeds up after isolated peaks.
//! - **Adaptive II**: as I, with a shorter attack that keeps transients sharper.
//! - **Adaptive III**: the release rate is limited by a distortion estimate of the material;
//!   the style decides how far it may go (Clipping, Crisp, Balanced, Pumping).
//! - **Spectral**: the needed reduction is spread over eight bands by how much each band
//!   contributes to the peak, so the loudest region gives way most (Classic, Modern, Transient).
//! - **Multiband**: four bands with their own timing, combined the same way.
//!
//! Character (0..10) scales every release from very fast (clip-like) to very slow.

use crate::util::{coef, db_to_gain, gain_to_db, MAX_BLOCK};
use craft_dsp::dsp::{BoxAverage, DelayLine, SlidingMin};
use craft_dsp::filter::{design_band, BandDesign, BiquadState, Shape, Sos};
use craft_dsp::oversampling::{latency_for_stages, Oversampler};
use craft_dsp::truepeak::{TruePeakDetector, LATENCY as TP_LATENCY};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Style3 {
    Clipping,
    Crisp,
    #[default]
    Balanced,
    Pumping,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SpectralStyle {
    Classic,
    #[default]
    Modern,
    Transient,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum MaxMode {
    LowLatency,
    Adaptive1,
    #[default]
    Adaptive2,
    Adaptive3(Style3),
    Spectral(SpectralStyle),
    Multiband,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SoftClipMode {
    #[default]
    Light,
    Moderate,
    Heavy,
}

impl SoftClipMode {
    /// Level where saturation begins (dBFS).
    pub fn onset_db(self) -> f32 {
        match self {
            SoftClipMode::Light => -3.0,
            SoftClipMode::Moderate => -9.0,
            SoftClipMode::Heavy => -30.0,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MaximizerSettings {
    pub mode: MaxMode,
    /// Input gain into the limiter, dB.
    pub gain: f32,
    /// Output level (ceiling), dBFS.
    pub ceiling: f32,
    pub true_peak: bool,
    /// 0 (fast) ..10 (slow).
    pub character: f32,
    /// Maximum lift of quiet passages, dB (0 = off).
    pub upward: f32,
    pub soft_clip: bool,
    /// 0..1
    pub soft_clip_amount: f32,
    pub soft_clip_mode: SoftClipMode,
    pub transient_emphasis: bool,
    /// 0..1
    pub transient_amount: f32,
    /// Stereo independence of the transient and sustained gain reduction, 0..1.
    pub independence_transient: f32,
    pub independence_sustain: f32,
    /// Output only what the maximizer changes (without the gain and output level).
    pub delta: bool,
}

impl Default for MaximizerSettings {
    fn default() -> Self {
        Self {
            mode: MaxMode::Adaptive2,
            gain: 0.0,
            ceiling: -0.3,
            true_peak: true,
            character: 3.0,
            upward: 0.0,
            soft_clip: false,
            soft_clip_amount: 0.5,
            soft_clip_mode: SoftClipMode::Light,
            transient_emphasis: false,
            transient_amount: 0.3,
            independence_transient: 0.0,
            independence_sustain: 0.0,
            delta: false,
        }
    }
}

/// Look-ahead layout of a mode: (attack averaging ms, hold ms). The hold must be at least the
/// attack so the gain never rises again before a peak has passed.
fn timing(mode: MaxMode) -> (f32, f32) {
    match mode {
        MaxMode::LowLatency => (0.6, 1.0),
        MaxMode::Adaptive1 => (2.0, 2.0),
        MaxMode::Adaptive2 => (1.0, 2.5),
        MaxMode::Adaptive3(_) => (3.0, 3.0),
        MaxMode::Spectral(_) => (3.0, 3.5),
        MaxMode::Multiband => (4.0, 4.0),
    }
}

/// The longest look-ahead of any mode, ms (sizes the buffers).
const MAX_LOOKAHEAD_MS: f32 = 4.0;
const SAFETY_MS: f32 = 0.8;
const SOFT_CLIP_STAGES: usize = 2;

/// Base release time for a Character setting, ms.
pub fn release_ms(character: f32) -> f32 {
    1.5 * 400f32.powf(character.clamp(0.0, 10.0) / 10.0)
}

/// The released, held and averaged gain for one detector.
struct GainCore {
    hold: SlidingMin,
    avg: BoxAverage,
    /// Released gain reduction, dB (positive).
    env: f32,
    /// Slowly tracked reduction: what the material sits at.
    sustained: f32,
    /// Smoothed share of low-frequency energy (0..1).
    lf: f32,
}

impl GainCore {
    fn new(capacity: usize) -> Self {
        Self { hold: SlidingMin::new(capacity), avg: BoxAverage::new(capacity, 1.0), env: 0.0, sustained: 0.0, lf: 0.0 }
    }

    fn configure(&mut self, attack: usize, hold: usize) {
        self.hold.set_window(hold.max(1));
        self.avg.set_len(attack.max(1));
    }

    fn reset(&mut self) {
        self.hold.reset();
        self.avg.reset(1.0);
        self.env = 0.0;
        self.sustained = 0.0;
    }

    /// One step: `need_db` is the reduction this sample needs; `release` the release time
    /// in ms before adaptation; `rel_coef` maps ms to a coefficient. Returns the linear gain.
    #[inline]
    fn step(&mut self, need_db: f32, release: f32, adapt: bool, sr: f32, c_sus: (f32, f32)) -> f32 {
        if need_db >= self.env {
            self.env = need_db;
        } else {
            let mut tau = release;
            if adapt {
                // After a lone peak (well above the sustained level) let go quickly; while the
                // whole passage sits in the limiter release slowly (less distortion)
                if self.env > self.sustained + 1.0 {
                    tau *= 0.5;
                } else {
                    tau *= 1.0 + 3.0 * (self.sustained / 6.0).min(1.0);
                }
                tau *= 1.0 + 3.0 * self.lf;
            }
            self.env += (need_db - self.env) * coef(tau.max(0.05), sr);
        }
        let c = if self.env > self.sustained { c_sus.0 } else { c_sus.1 };
        self.sustained += (self.env - self.sustained) * c;
        let g = db_to_gain(-self.env);
        let held = self.hold.push(g);
        self.avg.push(held)
    }
}

/// Complementary first-order splits into `N` bands that add back up to exactly the input.
struct Filterbank<const N: usize> {
    lows: [Sos; N],
    states: [[[BiquadState; 2]; N]; 2],
}

impl<const N: usize> Filterbank<N> {
    fn new(freqs: &[f32], sr: f32) -> Self {
        let lows = std::array::from_fn(|i| {
            let mut s = Sos::identity();
            if i + 1 < N {
                design_band(&BandDesign { shape: Shape::HighCut, freq: freqs[i] as f64, gain_db: 0.0, q: 1.0, slope_db: 12.0 }, sr as f64, &mut s);
            }
            s
        });
        Self { lows, states: [[[BiquadState::default(); 2]; N]; 2] }
    }

    fn reset(&mut self) {
        self.states = [[[BiquadState::default(); 2]; N]; 2];
    }

    #[inline]
    fn split(&mut self, ch: usize, x: f32, out: &mut [f32; N]) {
        let mut rest = x as f64;
        for i in 0..N - 1 {
            let low = self.lows[i].process(&mut self.states[ch][i], rest);
            out[i] = low as f32;
            rest -= low;
        }
        out[N - 1] = rest as f32;
    }
}

const SPECTRAL_BANDS: usize = 8;
const SPECTRAL_FREQS: [f32; 7] = [90.0, 220.0, 500.0, 1100.0, 2400.0, 5000.0, 10_000.0];
const MULTI_BANDS: usize = 4;
const MULTI_FREQS: [f32; 3] = [150.0, 1500.0, 7000.0];
/// Release multipliers of the four Multiband bands (bass slowest).
const MULTI_RELEASE: [f32; 4] = [3.0, 1.4, 0.8, 0.5];

/// Live values for the meters.
#[derive(Debug, Clone, Copy, Default)]
pub struct MaximizerMeter {
    /// Gain reduction per channel, dB (positive).
    pub reduction: [f32; 2],
    /// Lift from Upward Compress, dB.
    pub boost: f32,
}

pub struct Maximizer {
    sr: f32,
    settings: MaximizerSettings,
    // Pre-limiter stages
    up_env: [f32; 2],
    up_gain: f32,
    clip_os: [Oversampler; 2],
    clip_delay: [DelayLine; 2],
    te_fast: [f32; 2],
    te_slow: [f32; 2],
    // Detection
    tp: [TruePeakDetector; 2],
    tp_delay: [DelayLine; 2],
    lf_state: [[BiquadState; 2]; 2],
    lf_sos: Sos,
    lf_power: [f32; 2],
    all_power: [f32; 2],
    // Single-band cores: linked, left, right
    cores: [GainCore; 3],
    sus_link: f32,
    sus_ch: [f32; 2],
    // Spectral and multiband
    spectral: Filterbank<SPECTRAL_BANDS>,
    multi: Filterbank<MULTI_BANDS>,
    band_cores: Vec<GainCore>,
    band_env: [[f32; SPECTRAL_BANDS]; 2],
    band_delay: Vec<DelayLine>,
    // Audio delay through the look-ahead
    audio_delay: [DelayLine; 2],
    lookahead: usize,
    // Final brickwall
    safety: [GainCore; 1],
    safety_tp: [TruePeakDetector; 2],
    safety_delay: [DelayLine; 2],
    safety_tp_delay: [DelayLine; 2],
    safety_len: usize,
    // Delta: the input path aligned with the output
    dry_delay: [DelayLine; 2],
    c_sus: (f32, f32),
    c_lf: f32,
    c_band: f32,
    pub meter: MaximizerMeter,
    /// Samples the final guard had to clip (should stay at zero: the limiter holds the ceiling).
    pub clamped: u64,
}

impl Maximizer {
    pub fn new(sample_rate: f32) -> Self {
        let max_la = (MAX_LOOKAHEAD_MS * 0.001 * sample_rate).ceil() as usize + 2;
        let safety_len = ((SAFETY_MS * 0.001 * sample_rate).round() as usize).max(1);
        let clip_lat = latency_for_stages(SOFT_CLIP_STAGES);
        let total = max_la + TP_LATENCY + safety_len + TP_LATENCY + clip_lat + 8;
        let mut lf_sos = Sos::identity();
        design_band(&BandDesign { shape: Shape::HighCut, freq: 150.0, gain_db: 0.0, q: 1.0, slope_db: 12.0 }, sample_rate as f64, &mut lf_sos);
        let clip_os = std::array::from_fn(|_| {
            let mut o = Oversampler::default();
            o.set_stages(SOFT_CLIP_STAGES);
            o
        });
        let mut m = Self {
            sr: sample_rate,
            settings: MaximizerSettings::default(),
            up_env: [0.0; 2],
            up_gain: 0.0,
            clip_os,
            clip_delay: [DelayLine::new(clip_lat + 1), DelayLine::new(clip_lat + 1)],
            te_fast: [0.0; 2],
            te_slow: [0.0; 2],
            tp: Default::default(),
            tp_delay: [DelayLine::new(TP_LATENCY + 1), DelayLine::new(TP_LATENCY + 1)],
            lf_state: Default::default(),
            lf_sos,
            lf_power: [0.0; 2],
            all_power: [0.0; 2],
            cores: [GainCore::new(max_la), GainCore::new(max_la), GainCore::new(max_la)],
            sus_link: 0.0,
            sus_ch: [0.0; 2],
            spectral: Filterbank::new(&SPECTRAL_FREQS, sample_rate),
            multi: Filterbank::new(&MULTI_FREQS, sample_rate),
            band_cores: (0..SPECTRAL_BANDS).map(|_| GainCore::new(max_la)).collect(),
            band_env: [[0.0; SPECTRAL_BANDS]; 2],
            band_delay: (0..SPECTRAL_BANDS * 2).map(|_| DelayLine::new(max_la + TP_LATENCY + 2)).collect(),
            audio_delay: [DelayLine::new(max_la + TP_LATENCY + 2), DelayLine::new(max_la + TP_LATENCY + 2)],
            lookahead: 0,
            safety: [GainCore::new(safety_len + 2)],
            safety_tp: Default::default(),
            safety_delay: [DelayLine::new(safety_len + TP_LATENCY + 2), DelayLine::new(safety_len + TP_LATENCY + 2)],
            safety_tp_delay: [DelayLine::new(TP_LATENCY + 1), DelayLine::new(TP_LATENCY + 1)],
            safety_len,
            dry_delay: [DelayLine::new(total), DelayLine::new(total)],
            c_sus: (coef(150.0, sample_rate), coef(600.0, sample_rate)),
            c_lf: coef(60.0, sample_rate),
            c_band: coef(5.0, sample_rate),
            meter: MaximizerMeter::default(),
            clamped: 0,
        };
        m.configure(MaxMode::Adaptive2);
        m
    }

    fn configure(&mut self, mode: MaxMode) {
        let (attack_ms, hold_ms) = timing(mode);
        let attack = ((attack_ms * 0.001 * self.sr).round() as usize).max(1);
        // With the audio delayed by `attack` samples behind the detector, the averaged gain is
        // down to a peak's need when the peak comes out as long as the hold spans at least
        // `attack + 1` samples
        let hold = ((hold_ms * 0.001 * self.sr).round() as usize).max(attack + 1);
        for c in self.cores.iter_mut().chain(self.band_cores.iter_mut()) {
            c.configure(attack, hold);
        }
        self.safety[0].configure(self.safety_len, self.safety_len + 1);
        self.lookahead = attack;
        let d = self.lookahead + TP_LATENCY;
        self.audio_delay.iter_mut().for_each(|l| l.set_delay(d));
        self.band_delay.iter_mut().for_each(|l| l.set_delay(d));
        self.tp_delay.iter_mut().for_each(|l| l.set_delay(TP_LATENCY));
        self.safety_tp_delay.iter_mut().for_each(|l| l.set_delay(TP_LATENCY));
        self.safety_delay.iter_mut().for_each(|l| l.set_delay(self.safety_len + TP_LATENCY));
        self.clip_delay.iter_mut().for_each(|l| l.set_delay(latency_for_stages(SOFT_CLIP_STAGES)));
        let total = self.latency_for(mode);
        self.dry_delay.iter_mut().for_each(|l| l.set_delay(total));
    }

    /// Latency of a mode in samples.
    pub fn latency_for(&self, mode: MaxMode) -> usize {
        let (attack_ms, _) = timing(mode);
        let attack = ((attack_ms * 0.001 * self.sr).round() as usize).max(1);
        latency_for_stages(SOFT_CLIP_STAGES) + attack + TP_LATENCY + self.safety_len + TP_LATENCY
    }

    pub fn latency(&self) -> usize {
        self.latency_for(self.settings.mode)
    }

    pub fn reset(&mut self) {
        self.up_env = [0.0; 2];
        self.up_gain = 0.0;
        self.clip_os.iter_mut().for_each(Oversampler::reset);
        self.te_fast = [0.0; 2];
        self.te_slow = [0.0; 2];
        self.tp.iter_mut().chain(self.safety_tp.iter_mut()).for_each(TruePeakDetector::reset);
        self.lf_state = Default::default();
        self.lf_power = [0.0; 2];
        self.all_power = [0.0; 2];
        self.cores.iter_mut().chain(self.band_cores.iter_mut()).chain(self.safety.iter_mut()).for_each(GainCore::reset);
        self.spectral.reset();
        self.multi.reset();
        self.band_env = [[0.0; SPECTRAL_BANDS]; 2];
        for l in self
            .clip_delay
            .iter_mut()
            .chain(self.tp_delay.iter_mut())
            .chain(self.band_delay.iter_mut())
            .chain(self.audio_delay.iter_mut())
            .chain(self.safety_delay.iter_mut())
            .chain(self.safety_tp_delay.iter_mut())
            .chain(self.dry_delay.iter_mut())
        {
            l.reset();
        }
        self.sus_link = 0.0;
        self.sus_ch = [0.0; 2];
    }

    pub fn set(&mut self, s: &MaximizerSettings) {
        let mode_changed = std::mem::discriminant(&s.mode) != std::mem::discriminant(&self.settings.mode);
        self.settings = *s;
        if mode_changed {
            self.configure(s.mode);
            self.reset();
        }
    }

    pub fn settings(&self) -> &MaximizerSettings {
        &self.settings
    }

    /// The reduction (dB) this sample needs to stay under the ceiling.
    #[inline]
    fn need_db(peak: f32, ceiling: f32) -> f32 {
        if peak > ceiling {
            gain_to_db(peak / ceiling)
        } else {
            0.0
        }
    }

    pub fn process(&mut self, l: &mut [f32], r: &mut [f32]) {
        let n = l.len().min(MAX_BLOCK);
        let s = self.settings;
        let sr = self.sr;
        let gain = db_to_gain(s.gain);
        let ceiling = db_to_gain(s.ceiling.min(0.0));
        // The main limiter aims a little under the ceiling so the safety stage rarely works
        let main_ceiling = ceiling * db_to_gain(-0.05);
        let base_release = release_ms(s.character);
        let (release_scale, adapt, clip_peaks) = match s.mode {
            MaxMode::LowLatency => (1.0, true, false),
            MaxMode::Adaptive1 | MaxMode::Adaptive2 => (1.0, true, false),
            MaxMode::Adaptive3(style) => match style {
                Style3::Clipping => (0.25, true, true),
                Style3::Crisp => (0.5, true, false),
                Style3::Balanced => (1.0, true, false),
                Style3::Pumping => (3.0, false, false),
            },
            MaxMode::Spectral(_) | MaxMode::Multiband => (1.0, true, false),
        };
        let release = base_release * release_scale;
        let lf_weight = !matches!(s.mode, MaxMode::LowLatency);
        let upward = s.upward.clamp(0.0, 12.0);
        let c_up_a = coef(30.0, sr);
        let c_up_r = coef(250.0, sr);
        let onset = db_to_gain(s.soft_clip_mode.onset_db());
        let te_amount = if s.transient_emphasis { s.transient_amount.clamp(0.0, 1.0) } else { 0.0 };
        let (c_tf_a, c_tf_r, c_ts) = (coef(0.5, sr), coef(30.0, sr), coef(40.0, sr));
        let independent = s.independence_sustain > 0.001 || s.independence_transient > 0.001;
        let mut meter = MaximizerMeter::default();

        for i in 0..n {
            let mut x = [l[i] * gain, r[i] * gain];
            let dry_in = x;

            // Upward compress: lift what sits below full scale, up to `upward` dB at -30 dBFS
            if upward > 0.0 {
                let mut env = 0.0f32;
                for c in 0..2 {
                    let a = x[c] * x[c];
                    let k = if a > self.up_env[c] { c_up_a } else { c_up_r };
                    self.up_env[c] += (a - self.up_env[c]) * k;
                    env = env.max(self.up_env[c]);
                }
                let level_db = 10.0 * (env + 1e-12).log10() + 3.0;
                let fade = ((level_db + 70.0) / 20.0).clamp(0.0, 1.0);
                let target = upward * (-level_db / 30.0).clamp(0.0, 1.0) * fade;
                self.up_gain += (target - self.up_gain) * coef(20.0, sr);
                let g = db_to_gain(self.up_gain);
                x = [x[0] * g, x[1] * g];
                meter.boost = meter.boost.max(self.up_gain);
            }

            // Soft clip, oversampled (or the matching delay when off)
            for c in 0..2 {
                let hi = self.clip_os[c].upsample(x[c]);
                if s.soft_clip && s.soft_clip_amount > 0.0 {
                    let amt = s.soft_clip_amount.clamp(0.0, 1.0);
                    for v in hi.iter_mut() {
                        *v = *v * (1.0 - amt) + soft_clip_to(*v, onset) * amt;
                    }
                }
                let y = self.clip_os[c].downsample();
                let d = self.clip_delay[c].process(x[c]);
                x[c] = if s.soft_clip && s.soft_clip_amount > 0.0 { y } else { d };
            }

            // Transient emphasis: lift attacks before the limiter catches them
            if te_amount > 0.0 {
                let lvl = x[0].abs().max(x[1].abs());
                let k = if lvl > self.te_fast[0] { c_tf_a } else { c_tf_r };
                self.te_fast[0] += (lvl - self.te_fast[0]) * k;
                self.te_slow[0] += (self.te_fast[0] - self.te_slow[0]) * c_ts;
                let jump = gain_to_db(self.te_fast[0] + 1e-6) - gain_to_db(self.te_slow[0] + 1e-6);
                let g = db_to_gain((jump * 0.5 * te_amount).clamp(0.0, 6.0));
                x = [x[0] * g, x[1] * g];
            }

            // Clipping style: shave the very top before limiting
            if clip_peaks {
                let t = main_ceiling * db_to_gain(1.5);
                for v in x.iter_mut() {
                    *v = soft_clip_to(*v / t, 0.7) * t;
                }
            }

            // Detection (sample peaks delayed like the true peaks, so timing is identical)
            let mut peak = [0.0f32; 2];
            for c in 0..2 {
                let tp = self.tp[c].process(x[c]);
                let sp = self.tp_delay[c].process(x[c]).abs();
                peak[c] = if s.true_peak { tp.max(sp) } else { sp };
                if lf_weight {
                    let low = self.lf_sos.process(&mut self.lf_state[c], x[c] as f64) as f32;
                    self.lf_power[c] += (low * low - self.lf_power[c]) * self.c_lf;
                    self.all_power[c] += (x[c] * x[c] - self.all_power[c]) * self.c_lf;
                }
            }
            let lf = if lf_weight {
                ((self.lf_power[0] + self.lf_power[1]) / (self.all_power[0] + self.all_power[1] + 1e-12)).clamp(0.0, 1.0)
            } else {
                0.0
            };

            let mut out = [0.0f32; 2];
            match s.mode {
                MaxMode::Spectral(_) | MaxMode::Multiband => {
                    let multi = s.mode == MaxMode::Multiband;
                    let beta = match s.mode {
                        MaxMode::Spectral(SpectralStyle::Classic) => 0.3,
                        MaxMode::Spectral(SpectralStyle::Modern) => 0.65,
                        MaxMode::Spectral(SpectralStyle::Transient) => 0.65,
                        _ => 0.75,
                    };
                    let nb = if multi { MULTI_BANDS } else { SPECTRAL_BANDS };
                    let mut bands = [[0.0f32; SPECTRAL_BANDS]; 2];
                    for c in 0..2 {
                        if multi {
                            let mut b4 = [0.0f32; MULTI_BANDS];
                            self.multi.split(c, x[c], &mut b4);
                            bands[c][..MULTI_BANDS].copy_from_slice(&b4);
                        } else {
                            self.spectral.split(c, x[c], &mut bands[c]);
                        }
                        for b in 0..nb {
                            let a = bands[c][b].abs();
                            let e = &mut self.band_env[c][b];
                            *e = a.max(*e - *e * self.c_band);
                        }
                    }
                    // Reduction the sum needs, and each band's share of the peak
                    let need = Self::need_db(peak[0].max(peak[1]), main_ceiling);
                    let total: f32 = (0..nb).map(|b| self.band_env[0][b].max(self.band_env[1][b])).sum::<f32>() + 1e-9;
                    // The dominant bands take more of the reduction, quiet bands less. Weights
                    // are normalized so the peak-weighted reduction is what the sum needs.
                    let mut weights = [0.0f32; SPECTRAL_BANDS];
                    let mut norm = 0.0f32;
                    for b in 0..nb {
                        let frac = self.band_env[0][b].max(self.band_env[1][b]) / total;
                        let mut w = (1.0 - beta) + beta * (frac * nb as f32).min(3.0);
                        if s.mode == MaxMode::Spectral(SpectralStyle::Transient) && b >= nb / 2 {
                            w *= 0.7;
                        }
                        weights[b] = w;
                        norm += frac * w;
                    }
                    let norm = norm.max(0.2);
                    for b in 0..nb {
                        let weight = (weights[b] / norm).min(4.0);
                        let band_rel = if multi { release * MULTI_RELEASE[b] } else { release };
                        let g = self.band_cores[b].step(need * weight, band_rel, adapt, sr, self.c_sus);
                        for c in 0..2 {
                            let d = self.band_delay[b * 2 + c].process(bands[c][b]);
                            out[c] += d * g;
                        }
                    }
                }
                _ => {
                    let link = self.cores[0].step(Self::need_db(peak[0].max(peak[1]), main_ceiling), release, adapt, sr, self.c_sus);
                    self.cores[0].lf = lf;
                    let delayed = [self.audio_delay[0].process(x[0]), self.audio_delay[1].process(x[1])];
                    if independent {
                        let own = [
                            self.cores[1].step(Self::need_db(peak[0], main_ceiling), release, adapt, sr, self.c_sus),
                            self.cores[2].step(Self::need_db(peak[1], main_ceiling), release, adapt, sr, self.c_sus),
                        ];
                        self.cores[1].lf = lf;
                        self.cores[2].lf = lf;
                        // Split each reduction into its sustained part and the transient rest
                        let gr_link = -gain_to_db(link);
                        let c_s = if gr_link < self.sus_link { coef(20.0, sr) } else { coef(300.0, sr) };
                        self.sus_link += (gr_link - self.sus_link) * c_s;
                        for c in 0..2 {
                            let gr = -gain_to_db(own[c]);
                            let c_s = if gr < self.sus_ch[c] { coef(20.0, sr) } else { coef(300.0, sr) };
                            self.sus_ch[c] += (gr - self.sus_ch[c]) * c_s;
                            let sus = self.sus_link + (self.sus_ch[c] - self.sus_link) * s.independence_sustain;
                            let tr_link = gr_link - self.sus_link;
                            let tr_own = gr - self.sus_ch[c];
                            let tr = tr_link + (tr_own - tr_link) * s.independence_transient;
                            out[c] = delayed[c] * db_to_gain(-(sus + tr).max(0.0));
                        }
                    } else {
                        out = [delayed[0] * link, delayed[1] * link];
                    }
                }
            }

            // Final brickwall at the true ceiling
            let mut sp = [0.0f32; 2];
            for c in 0..2 {
                let tp = self.safety_tp[c].process(out[c]);
                let d = self.safety_tp_delay[c].process(out[c]).abs();
                sp[c] = if s.true_peak { tp.max(d) } else { d };
            }
            let g = self.safety[0].step(Self::need_db(sp[0].max(sp[1]), ceiling), 30.0, false, sr, self.c_sus);
            let mut y = [self.safety_delay[0].process(out[0]) * g, self.safety_delay[1].process(out[1]) * g];
            // Rounding guard: never past the ceiling
            for v in y.iter_mut() {
                if v.abs() > ceiling * 1.000_01 {
                    self.clamped += 1;
                }
                *v = v.clamp(-ceiling, ceiling);
            }

            let dry = [self.dry_delay[0].process(dry_in[0]), self.dry_delay[1].process(dry_in[1])];
            if s.delta {
                y = [y[0] - dry[0], y[1] - dry[1]];
            }
            meter.reduction[0] = meter.reduction[0].max(-gain_to_db(g) + self.cores_gr(0));
            meter.reduction[1] = meter.reduction[1].max(-gain_to_db(g) + self.cores_gr(1));
            l[i] = y[0];
            r[i] = y[1];
        }
        self.meter = meter;
    }

    /// Current reduction of the main limiter for a channel, dB.
    fn cores_gr(&self, _ch: usize) -> f32 {
        match self.settings.mode {
            MaxMode::Spectral(_) | MaxMode::Multiband => {
                let nb = if self.settings.mode == MaxMode::Multiband { MULTI_BANDS } else { SPECTRAL_BANDS };
                (0..nb).map(|b| self.band_cores[b].env).fold(0.0f32, f32::max)
            }
            _ => self.cores[0].env,
        }
    }
}

/// A stand-alone look-ahead brickwall limiter (stereo-linked) at a ceiling, for modules that
/// need a guaranteed output level.
pub struct Brickwall {
    sr: f32,
    core: GainCore,
    tp: [TruePeakDetector; 2],
    tp_delay: [DelayLine; 2],
    delay: [DelayLine; 2],
    len: usize,
    c_sus: (f32, f32),
    pub reduction_db: f32,
}

impl Brickwall {
    pub fn new(sample_rate: f32, lookahead_ms: f32) -> Self {
        let len = ((lookahead_ms * 0.001 * sample_rate).round() as usize).max(1);
        let mut core = GainCore::new(len + 2);
        core.configure(len, len + 1);
        let mut tp_delay = [DelayLine::new(TP_LATENCY + 1), DelayLine::new(TP_LATENCY + 1)];
        tp_delay.iter_mut().for_each(|d| d.set_delay(TP_LATENCY));
        let mut delay = [DelayLine::new(len + TP_LATENCY + 1), DelayLine::new(len + TP_LATENCY + 1)];
        delay.iter_mut().for_each(|d| d.set_delay(len + TP_LATENCY));
        Self {
            sr: sample_rate,
            core,
            tp: Default::default(),
            tp_delay,
            delay,
            len,
            c_sus: (coef(150.0, sample_rate), coef(600.0, sample_rate)),
            reduction_db: 0.0,
        }
    }

    pub fn latency(&self) -> usize {
        self.len + TP_LATENCY
    }

    pub fn reset(&mut self) {
        self.core.reset();
        self.tp.iter_mut().for_each(TruePeakDetector::reset);
        self.tp_delay.iter_mut().chain(self.delay.iter_mut()).for_each(DelayLine::reset);
    }

    /// One frame through the limiter: `ceiling` linear, `release_ms` the release time.
    #[inline]
    pub fn process(&mut self, x: [f32; 2], ceiling: f32, true_peak: bool, release_ms: f32, adaptive: bool) -> [f32; 2] {
        let mut peak = 0.0f32;
        for c in 0..2 {
            let tp = self.tp[c].process(x[c]);
            let sp = self.tp_delay[c].process(x[c]).abs();
            peak = peak.max(if true_peak { tp.max(sp) } else { sp });
        }
        let need = if peak > ceiling { gain_to_db(peak / ceiling) } else { 0.0 };
        let g = self.core.step(need, release_ms, adaptive, self.sr, self.c_sus);
        self.reduction_db = self.core.env;
        let y = [self.delay[0].process(x[0]) * g, self.delay[1].process(x[1]) * g];
        [y[0].clamp(-ceiling, ceiling), y[1].clamp(-ceiling, ceiling)]
    }
}

/// Saturates above `onset` (linear) toward 1.0, continuous in value and slope.
#[inline]
pub fn soft_clip_to(x: f32, onset: f32) -> f32 {
    let a = x.abs();
    if a <= onset {
        x
    } else {
        let room = (1.0 - onset).max(1e-3);
        x.signum() * (onset + room * ((a - onset) / room).tanh())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SR: f32 = 48_000.0;

    fn program(i: usize) -> [f32; 2] {
        let t = i as f32 / SR;
        let kick = (-((t * 2.0).fract()) * 18.0).exp() * (std::f32::consts::TAU * 50.0 * t).sin();
        let tone = 0.3 * (std::f32::consts::TAU * 440.0 * t).sin() + 0.2 * (std::f32::consts::TAU * 3000.0 * t).sin();
        let noise = ((i * 7919 % 1000) as f32 / 500.0 - 1.0) * 0.1;
        [0.7 * kick + tone + noise, 0.6 * kick + tone - noise]
    }

    fn run(s: MaximizerSettings, seconds: f32) -> (Vec<f32>, Vec<f32>, u64) {
        let mut m = Maximizer::new(SR);
        m.set(&s);
        let total = (SR * seconds) as usize;
        let (mut l, mut r): (Vec<f32>, Vec<f32>) = (0..total).map(|i| (program(i)[0], program(i)[1])).unzip();
        let mut start = 0;
        while start < total {
            let end = (start + MAX_BLOCK).min(total);
            m.process(&mut l[start..end], &mut r[start..end]);
            start = end;
        }
        (l, r, m.clamped)
    }

    #[test]
    fn every_mode_holds_the_ceiling() {
        let modes = [
            MaxMode::LowLatency,
            MaxMode::Adaptive1,
            MaxMode::Adaptive2,
            MaxMode::Adaptive3(Style3::Clipping),
            MaxMode::Adaptive3(Style3::Balanced),
            MaxMode::Adaptive3(Style3::Pumping),
            MaxMode::Spectral(SpectralStyle::Classic),
            MaxMode::Spectral(SpectralStyle::Modern),
            MaxMode::Multiband,
        ];
        for mode in modes {
            let s = MaximizerSettings { mode, gain: 12.0, ceiling: -1.0, true_peak: false, ..Default::default() };
            let (l, r, clamped) = run(s, 2.0);
            let limit = db_to_gain(-1.0) * 1.0001;
            let peak = l.iter().chain(&r).fold(0.0f32, |m, v| m.max(v.abs()));
            assert!(peak <= limit, "{mode:?}: {peak}");
            assert_eq!(clamped, 0, "{mode:?}: the guard had to clip");
            // And it's loud: well over the input's level
            let rms = (l[48_000..].iter().map(|v| v * v).sum::<f32>() / 48_000.0).sqrt();
            assert!(rms > 0.3, "{mode:?}: rms {rms}");
        }
    }

    #[test]
    fn transparent_below_the_ceiling() {
        let s = MaximizerSettings { gain: -12.0, ceiling: 0.0, ..Default::default() };
        let mut m = Maximizer::new(SR);
        m.set(&s);
        let lat = m.latency();
        let total = 24_000;
        let input: Vec<f32> = (0..total).map(|i| program(i)[0]).collect();
        let (mut l, mut r) = (input.clone(), input.clone());
        let mut start = 0;
        while start < total {
            let end = (start + MAX_BLOCK).min(total);
            m.process(&mut l[start..end], &mut r[start..end]);
            start = end;
        }
        let g = db_to_gain(-12.0);
        for i in lat + 100..total {
            assert!((l[i] - input[i - lat] * g).abs() < 1e-4, "{i}: {} vs {}", l[i], input[i - lat] * g);
        }
    }

    #[test]
    fn true_peak_mode_limits_intersample_peaks() {
        let s = MaximizerSettings { gain: 10.0, ceiling: -1.0, true_peak: true, ..Default::default() };
        let (l, _, _) = run(s, 1.5);
        let mut det = TruePeakDetector::default();
        let tp = l.iter().map(|&v| det.process(v)).fold(0.0f32, f32::max);
        assert!(gain_to_db(tp) < -0.8, "true peak {}", gain_to_db(tp));
    }

    #[test]
    fn soft_clip_curve() {
        assert_eq!(soft_clip_to(0.2, 0.5), 0.2);
        assert!(soft_clip_to(5.0, 0.5) <= 1.0);
        assert!((soft_clip_to(0.5001, 0.5) - 0.5001).abs() < 1e-3);
    }
}
