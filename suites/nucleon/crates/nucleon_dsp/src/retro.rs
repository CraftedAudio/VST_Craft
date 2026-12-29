//! The Retro modules: a feedback compressor, a passive tube equalizer, a variable-mu limiter
//! and a two-track tape machine. Original models of classic studio behavior.

use crate::channels::{ChannelMode, Router};
use crate::maximizer::Brickwall;
use crate::util::{coef, db_to_gain, gain_to_db, MAX_BLOCK};
use breakers_dsp::analog::Color;
use craft_dsp::filter::{design_band, BandDesign, BiquadState, Shape, Sos, MAX_SECTIONS};
use craft_dsp::oversampling::{latency_for_stages, Oversampler};

fn push(out: &mut Sos, shape: Shape, freq: f32, gain: f32, q: f32, slope: f32, sr: f32) {
    let mut s = Sos::identity();
    design_band(&BandDesign { shape, freq: freq as f64, gain_db: gain as f64, q: q as f64, slope_db: slope as f64 }, sr as f64, &mut s);
    for b in s.sections() {
        out.push(*b);
    }
}

// ---------------------------------------------------------------------------------------------
// Retro Compressor
// ---------------------------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum CompCharacter {
    /// Crisp, transient-forward.
    Sharp,
    #[default]
    Balanced,
    /// Thick, rounded, slower.
    Smooth,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RetroCompLane {
    pub character: CompCharacter,
    pub threshold: f32,
    pub ratio: f32,
    pub attack_ms: f32,
    pub release_ms: f32,
    pub gain: f32,
    pub auto_gain: bool,
}

impl Default for RetroCompLane {
    fn default() -> Self {
        Self { character: CompCharacter::Balanced, threshold: 0.0, ratio: 2.0, attack_ms: 10.0, release_ms: 150.0, gain: 0.0, auto_gain: false }
    }
}

/// The detector's filter: a high-pass, a bell and a high shelf.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DetectorFilter {
    pub hp_on: bool,
    pub hp_freq: f32,
    pub bell_on: bool,
    pub bell_freq: f32,
    pub bell_gain: f32,
    pub bell_q: f32,
    pub shelf_on: bool,
    pub shelf_freq: f32,
    pub shelf_gain: f32,
}

impl Default for DetectorFilter {
    fn default() -> Self {
        Self { hp_on: false, hp_freq: 80.0, bell_on: false, bell_freq: 3000.0, bell_gain: 6.0, bell_q: 0.8, shelf_on: false, shelf_freq: 6000.0, shelf_gain: 6.0 }
    }
}

impl DetectorFilter {
    pub fn design(&self, sr: f32, out: &mut Sos) {
        out.clear();
        if self.hp_on {
            push(out, Shape::LowCut, self.hp_freq, 0.0, 1.0, 12.0, sr);
        }
        if self.bell_on {
            push(out, Shape::Bell, self.bell_freq, self.bell_gain, self.bell_q, 12.0, sr);
        }
        if self.shelf_on {
            push(out, Shape::HighShelf, self.shelf_freq, self.shelf_gain, 1.0, 12.0, sr);
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RetroCompSettings {
    pub mode: ChannelMode,
    pub lanes: [RetroCompLane; 2],
    pub filter: DetectorFilter,
    pub filter_solo: bool,
    pub lane_on: [bool; 2],
    pub solo_lane: Option<usize>,
}

impl Default for RetroCompSettings {
    fn default() -> Self {
        Self { mode: ChannelMode::Stereo, lanes: [RetroCompLane::default(); 2], filter: DetectorFilter::default(), filter_solo: false, lane_on: [true; 2], solo_lane: None }
    }
}

#[derive(Clone, Copy, Default)]
struct CompLane {
    last: [f32; 2],
    det: [[BiquadState; MAX_SECTIONS]; 2],
    ms: f32,
    pk: f32,
    gr: f32,
    slow: f32,
    in_pow: f32,
    out_pow: f32,
    makeup: f32,
}

#[derive(Debug, Clone, Copy, Default)]
pub struct CompMeter {
    pub input_db: f32,
    pub reduction_db: f32,
}

pub struct RetroCompressor {
    sr: f32,
    settings: RetroCompSettings,
    router: Router,
    lanes: [CompLane; 2],
    color: [[Color; 2]; 2],
    det_sos: Sos,
    det_key: Option<DetectorFilter>,
    pub meters: [CompMeter; 2],
}

impl RetroCompressor {
    pub fn new(sample_rate: f32) -> Self {
        Self {
            sr: sample_rate,
            settings: RetroCompSettings::default(),
            router: Router::new(sample_rate),
            lanes: [CompLane::default(); 2],
            color: Default::default(),
            det_sos: Sos::identity(),
            det_key: None,
            meters: [CompMeter::default(); 2],
        }
    }

    pub fn latency(&self) -> usize {
        0
    }

    pub fn reset(&mut self) {
        self.router.reset();
        self.lanes = [CompLane::default(); 2];
        self.color.iter_mut().flatten().for_each(Color::reset);
    }

    pub fn set(&mut self, s: &RetroCompSettings) {
        if s.mode != self.settings.mode {
            self.reset();
        }
        if self.det_key != Some(s.filter) {
            s.filter.design(self.sr, &mut self.det_sos);
            self.det_key = Some(s.filter);
        }
        self.settings = *s;
    }

    /// Static gain reduction (dB) of the feedback loop for an output level.
    pub fn curve(lane: &RetroCompLane, level: f32) -> f32 {
        let knee = match lane.character {
            CompCharacter::Sharp => 2.0,
            CompCharacter::Balanced => 6.0,
            CompCharacter::Smooth => 12.0,
        };
        let over = level - lane.threshold;
        let soft = if over <= -knee / 2.0 {
            0.0
        } else if over < knee / 2.0 {
            (over + knee / 2.0).powi(2) / (2.0 * knee)
        } else {
            over
        };
        // A feedback detector sees the output: reduction = (out - threshold) * (ratio - 1)
        (soft * (lane.ratio.max(1.0) - 1.0)).min(40.0)
    }

    pub fn process(&mut self, l: &mut [f32], r: &mut [f32]) {
        let n = l.len().min(MAX_BLOCK);
        let s = self.settings;
        let sr = self.sr;
        self.router.split(s.mode, &l[..n], &r[..n]);
        let chans = s.mode.lane_channels();
        for lane in 0..s.mode.lanes() {
            let p = s.lanes[lane];
            let active = s.lane_on[lane];
            let (rms_ms, prog, even) = match p.character {
                CompCharacter::Sharp => (0.0, 0.3, 0.0),
                CompCharacter::Balanced => (5.0, 0.6, 0.02),
                CompCharacter::Smooth => (15.0, 1.0, 0.05),
            };
            let c_rms = if rms_ms > 0.0 { coef(rms_ms, sr) } else { 1.0 };
            let c_pk = coef(20.0, sr);
            let ca = coef(p.attack_ms.max(0.05), sr);
            let cr = coef(p.release_ms.max(5.0), sr);
            let c_slow = coef(p.release_ms.max(5.0) * 6.0, sr);
            let c_charge = coef(500.0, sr);
            let c_auto = coef(2000.0, sr);
            let gain = db_to_gain(p.gain);
            let st = &mut self.lanes[lane];
            let colors = &mut self.color[lane];
            let [a, b] = self.router.lane(lane);
            let mut meter = CompMeter { input_db: -150.0, reduction_db: 0.0 };
            for i in 0..n {
                let x = [a[i], if chans == 2 { b[i] } else { 0.0 }];
                // Feedback: the detector hears the previous output through its filter (before the
                // auto gain, which would otherwise drive the compressor harder and cancel itself)
                let mut d = 0.0f32;
                for c in 0..chans {
                    let v = self.det_sos.process(&mut st.det[c], st.last[c] as f64) as f32;
                    d = d.max(v.abs());
                }
                if s.filter_solo {
                    // Hear what drives the detector (the filtered input, in this case)
                    for c in 0..chans {
                        let v = self.det_sos.process(&mut st.det[c], x[c] as f64) as f32;
                        if c == 0 { a[i] = v } else { b[i] = v }
                    }
                    continue;
                }
                st.ms += (d * d - st.ms) * c_rms;
                st.pk = d.max(st.pk - st.pk * c_pk);
                let level = if rms_ms > 0.0 { 10.0 * (st.ms + 1e-20).log10() + 3.01 } else { gain_to_db(st.pk) };
                let target = if active { Self::curve(&p, level) } else { 0.0 };
                // Fast element, and a slow one that only charges while compression is sustained
                if target > st.gr {
                    st.gr += (target - st.gr) * ca;
                } else {
                    st.gr += (target - st.gr) * cr;
                }
                if st.gr > st.slow {
                    st.slow += (st.gr - st.slow) * c_charge;
                } else {
                    st.slow += (st.gr - st.slow) * c_slow;
                }
                let gr = st.gr.max(st.slow * prog);
                let applied = db_to_gain(st.makeup);
                let g = db_to_gain(-gr) * gain * applied;
                let mut y = [0.0f32; 2];
                for c in 0..chans {
                    let v = x[c] * g;
                    y[c] = if even > 0.0 && active { colors[c].process(v, even, 0.0) } else { v };
                }
                if p.auto_gain && active {
                    let pin = x[0] * x[0] + x[1] * x[1];
                    let pout = (y[0] * y[0] + y[1] * y[1]) / (applied * applied);
                    st.in_pow += (pin - st.in_pow) * c_auto;
                    st.out_pow += (pout - st.out_pow) * c_auto;
                    if st.in_pow > 1e-9 {
                        st.makeup = (10.0 * (st.in_pow / (st.out_pow + 1e-20)).log10()).clamp(0.0, 24.0) - p.gain;
                        st.makeup = st.makeup.max(0.0);
                    }
                } else {
                    st.makeup = 0.0;
                }
                let before_makeup = applied.recip();
                st.last = [y[0] * before_makeup, if chans == 2 { y[1] * before_makeup } else { y[0] * before_makeup }];
                meter.input_db = meter.input_db.max(gain_to_db(x[0].abs().max(x[1].abs())));
                meter.reduction_db = meter.reduction_db.max(gr);
                a[i] = y[0];
                if chans == 2 {
                    b[i] = y[1];
                }
            }
            self.meters[lane] = meter;
        }
        self.router.merge(&mut l[..n], &mut r[..n], s.solo_lane);
    }
}

// ---------------------------------------------------------------------------------------------
// Retro EQ
// ---------------------------------------------------------------------------------------------

pub const LOW_FREQS: [f32; 5] = [20.0, 30.0, 45.0, 60.0, 100.0];
pub const HIGH_BOOST_FREQS: [f32; 7] = [3000.0, 4000.0, 5000.0, 8000.0, 10_000.0, 12_000.0, 16_000.0];
pub const HIGH_CUT_FREQS: [f32; 3] = [5000.0, 10_000.0, 20_000.0];
pub const LOW_MID_FREQS: [f32; 5] = [200.0, 300.0, 500.0, 700.0, 1000.0];
pub const MID_FREQS: [f32; 11] = [200.0, 300.0, 500.0, 700.0, 1000.0, 1500.0, 2000.0, 3000.0, 4000.0, 5000.0, 7000.0];
pub const HIGH_MID_FREQS: [f32; 5] = [1500.0, 2000.0, 3000.0, 4000.0, 5000.0];

/// One channel set of the passive equalizer. Amounts are 0..10 like the knobs.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RetroEqLane {
    pub low_freq: usize,
    pub low_boost: f32,
    pub low_cut: f32,
    pub high_boost_freq: usize,
    pub high_boost: f32,
    /// 0 (sharp) .. 10 (broad)
    pub high_bandwidth: f32,
    pub high_cut_freq: usize,
    pub high_cut: f32,
    pub low_mid_freq: usize,
    pub low_mid: f32,
    pub mid_freq: usize,
    pub mid_cut: f32,
    pub high_mid_freq: usize,
    pub high_mid: f32,
}

impl Default for RetroEqLane {
    fn default() -> Self {
        Self {
            low_freq: 1,
            low_boost: 0.0,
            low_cut: 0.0,
            high_boost_freq: 3,
            high_boost: 0.0,
            high_bandwidth: 5.0,
            high_cut_freq: 2,
            high_cut: 0.0,
            low_mid_freq: 1,
            low_mid: 0.0,
            mid_freq: 4,
            mid_cut: 0.0,
            high_mid_freq: 2,
            high_mid: 0.0,
        }
    }
}

/// The passive curve of a lane as filter sections.
pub fn retro_eq_design(s: &RetroEqLane, sr: f32, out: &mut Sos) {
    out.clear();
    let boost = (s.low_boost / 10.0).clamp(0.0, 1.0);
    let atten = (s.low_cut / 10.0).clamp(0.0, 1.0);
    let f = LOW_FREQS[s.low_freq.min(4)];
    if boost > 0.0 {
        // Boost and attenuation interact: together they leave a deep boost with a dip above
        let g = boost * 15.0 + 0.55 * atten * 15.0 * (boost * 1.7).min(1.0);
        push(out, Shape::LowShelf, f, g, 0.75, 12.0, sr);
    }
    if atten > 0.0 {
        push(out, Shape::LowShelf, f * 3.0, -atten * 15.0, 0.8, 12.0, sr);
    }
    let hb = (s.high_boost / 10.0).clamp(0.0, 1.0);
    if hb > 0.0 {
        let fb = HIGH_BOOST_FREQS[s.high_boost_freq.min(6)].min(sr * 0.42);
        // Narrower with more boost, as passive networks behave
        let base_q = 2.5 * (0.4f32 / 2.5).powf((s.high_bandwidth / 10.0).clamp(0.0, 1.0));
        push(out, Shape::Bell, fb, hb * 16.0, base_q * (0.8 + 0.4 * hb), 12.0, sr);
    }
    let hc = (s.high_cut / 10.0).clamp(0.0, 1.0);
    if hc > 0.0 {
        let fc = HIGH_CUT_FREQS[s.high_cut_freq.min(2)].min(sr * 0.42);
        push(out, Shape::HighShelf, fc, -hc * 16.0, 0.5, 12.0, sr);
    }
    let bell = |out: &mut Sos, freq: f32, amount: f32, sign: f32| {
        let a = (amount / 10.0).clamp(0.0, 1.0);
        if a > 0.0 {
            let g = sign * a * 10.0;
            push(out, Shape::Bell, freq.min(sr * 0.42), g, 0.6 + 0.12 * g.abs(), 12.0, sr);
        }
    };
    bell(out, LOW_MID_FREQS[s.low_mid_freq.min(4)], s.low_mid, 1.0);
    bell(out, MID_FREQS[s.mid_freq.min(10)], s.mid_cut, -1.0);
    bell(out, HIGH_MID_FREQS[s.high_mid_freq.min(4)], s.high_mid, 1.0);
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RetroEqSettings {
    pub mode: ChannelMode,
    pub lanes: [RetroEqLane; 2],
    pub lane_on: [bool; 2],
    pub solo_lane: Option<usize>,
}

impl Default for RetroEqSettings {
    fn default() -> Self {
        Self { mode: ChannelMode::Stereo, lanes: [RetroEqLane::default(); 2], lane_on: [true; 2], solo_lane: None }
    }
}

pub struct RetroEq {
    sr: f32,
    settings: RetroEqSettings,
    router: Router,
    sos: [Sos; 2],
    designed: [Option<RetroEqLane>; 2],
    state: [[[BiquadState; MAX_SECTIONS]; 2]; 2],
    color: [[Color; 2]; 2],
}

impl RetroEq {
    pub fn new(sample_rate: f32) -> Self {
        Self {
            sr: sample_rate,
            settings: RetroEqSettings::default(),
            router: Router::new(sample_rate),
            sos: [Sos::identity(); 2],
            designed: [None; 2],
            state: [[[BiquadState::default(); MAX_SECTIONS]; 2]; 2],
            color: Default::default(),
        }
    }

    pub fn latency(&self) -> usize {
        0
    }

    pub fn reset(&mut self) {
        self.router.reset();
        self.state = [[[BiquadState::default(); MAX_SECTIONS]; 2]; 2];
        self.color.iter_mut().flatten().for_each(Color::reset);
    }

    pub fn set(&mut self, s: &RetroEqSettings) {
        if s.mode != self.settings.mode {
            self.reset();
        }
        for lane in 0..2 {
            if self.designed[lane] != Some(s.lanes[lane]) {
                retro_eq_design(&s.lanes[lane], self.sr, &mut self.sos[lane]);
                self.designed[lane] = Some(s.lanes[lane]);
            }
        }
        self.settings = *s;
    }

    pub fn process(&mut self, l: &mut [f32], r: &mut [f32]) {
        let n = l.len().min(MAX_BLOCK);
        let s = self.settings;
        self.router.split(s.mode, &l[..n], &r[..n]);
        let chans = s.mode.lane_channels();
        for lane in 0..s.mode.lanes() {
            if !s.lane_on[lane] {
                continue;
            }
            let sos = &self.sos[lane];
            let [a, b] = self.router.lane(lane);
            for c in 0..chans {
                let buf = if c == 0 { &mut a[..n] } else { &mut b[..n] };
                let st = &mut self.state[lane][c];
                let color = &mut self.color[lane][c];
                for x in buf.iter_mut() {
                    // The tube make-up stage after the passive network
                    let y = sos.process(st, *x as f64) as f32;
                    *x = color.process(y, 0.03, 0.4);
                }
            }
        }
        self.router.merge(&mut l[..n], &mut r[..n], s.solo_lane);
    }
}

// ---------------------------------------------------------------------------------------------
// Retro Limiter
// ---------------------------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum LimiterCharacter {
    /// Fast attack, program release, thick low end.
    #[default]
    Analog,
    /// Feedback limiting with tube coloration.
    Tube,
    /// The tube curve followed by a transparent modern limiter.
    Modern,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RetroLimiterSettings {
    pub character: LimiterCharacter,
    pub threshold: f32,
    pub ceiling: f32,
    pub true_peak: bool,
    /// 0 (fast) .. 10 (slow).
    pub speed: f32,
}

impl Default for RetroLimiterSettings {
    fn default() -> Self {
        Self { character: LimiterCharacter::Analog, threshold: 0.0, ceiling: -0.3, true_peak: false, speed: 5.0 }
    }
}

pub struct RetroLimiter {
    sr: f32,
    settings: RetroLimiterSettings,
    level: f32,
    gr: f32,
    multi: f32,
    last: [f32; 2],
    color: [Color; 2],
    brickwall: Brickwall,
    pub reduction_db: f32,
    pub input_db: f32,
}

impl RetroLimiter {
    pub fn new(sample_rate: f32) -> Self {
        Self {
            sr: sample_rate,
            settings: RetroLimiterSettings::default(),
            level: 0.0,
            gr: 0.0,
            multi: 0.0,
            last: [0.0; 2],
            color: Default::default(),
            brickwall: Brickwall::new(sample_rate, 1.5),
            reduction_db: 0.0,
            input_db: -150.0,
        }
    }

    pub fn latency(&self) -> usize {
        self.brickwall.latency()
    }

    pub fn reset(&mut self) {
        self.level = 0.0;
        self.gr = 0.0;
        self.multi = 0.0;
        self.last = [0.0; 2];
        self.color.iter_mut().for_each(Color::reset);
        self.brickwall.reset();
    }

    pub fn set(&mut self, s: &RetroLimiterSettings) {
        self.settings = *s;
    }

    pub fn process(&mut self, l: &mut [f32], r: &mut [f32]) {
        let n = l.len().min(MAX_BLOCK);
        let s = self.settings;
        let sr = self.sr;
        let t = (s.speed / 10.0).clamp(0.0, 1.0);
        let (attack_ms, release_ms) = match s.character {
            LimiterCharacter::Analog => (0.2 + 1.8 * t, 60.0 * 30f32.powf(t)),
            LimiterCharacter::Tube => (0.5 + 4.5 * t, 100.0 * 25f32.powf(t)),
            LimiterCharacter::Modern => (0.3 + 2.0 * t, 50.0 * 30f32.powf(t)),
        };
        let ca = coef(attack_ms, sr);
        let cr = coef(release_ms, sr);
        let c_multi_up = coef(400.0, sr);
        let c_multi_down = coef(release_ms * 5.0, sr);
        let c_lvl_a = coef(0.05, sr);
        let c_lvl_r = coef(5.0, sr);
        // The threshold drives the tubes: lowering it limits harder and comes out louder
        let drive = db_to_gain(-s.threshold.min(0.0));
        let ceiling = db_to_gain(s.ceiling.min(0.0));
        let (even, odd) = match s.character {
            LimiterCharacter::Analog => (0.02, 0.6),
            LimiterCharacter::Tube => (0.06, 0.3),
            LimiterCharacter::Modern => (0.03, 0.0),
        };
        let mut red = 0.0f32;
        let mut inp = -150.0f32;
        for i in 0..n {
            let x = [l[i] * drive, r[i] * drive];
            inp = inp.max(gain_to_db(x[0].abs().max(x[1].abs())));
            let det = if s.character == LimiterCharacter::Tube { self.last[0].abs().max(self.last[1].abs()) } else { x[0].abs().max(x[1].abs()) };
            let c = if det > self.level { c_lvl_a } else { c_lvl_r };
            self.level += (det - self.level) * c;
            // The remote-cutoff curve: soft onset, steadily rising ratio, around 0 dBFS
            let target = breakers_dsp::varimu::curve(gain_to_db(self.level + 1e-9) + 4.0);
            let k = if target > self.gr { ca } else { cr };
            self.gr += (target - self.gr) * k;
            let mt = 0.7 * target;
            let km = if mt > self.multi { c_multi_up } else { c_multi_down };
            self.multi += (mt - self.multi) * km;
            let gr = self.gr.max(self.multi);
            red = red.max(gr);
            let g = db_to_gain(-gr);
            let mut y = [x[0] * g, x[1] * g];
            for c in 0..2 {
                y[c] = self.color[c].process(y[c], even, odd);
            }
            self.last = y;
            // Nothing passes the ceiling
            let release = if s.character == LimiterCharacter::Modern { 20.0 + 200.0 * t } else { 30.0 };
            let out = self.brickwall.process(y, ceiling, s.true_peak, release, true);
            l[i] = out[0];
            r[i] = out[1];
        }
        self.reduction_db = red + self.brickwall.reduction_db;
        self.input_db = inp;
    }
}

// ---------------------------------------------------------------------------------------------
// Retro Tape
// ---------------------------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TapeSpeed {
    Ips7,
    #[default]
    Ips15,
    Ips30,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RetroTapeSettings {
    pub speed: TapeSpeed,
    /// Input drive, dB.
    pub drive: f32,
    /// -100..100
    pub bias: f32,
    /// 0..100: even-order harmonics.
    pub harmonics: f32,
    /// 0..10: the head bump.
    pub low_emphasis: f32,
    /// 0..10: high-frequency compensation (4 is flat).
    pub high_emphasis: f32,
}

impl Default for RetroTapeSettings {
    fn default() -> Self {
        Self { speed: TapeSpeed::Ips15, drive: 0.0, bias: 0.0, harmonics: 20.0, low_emphasis: 3.0, high_emphasis: 4.0 }
    }
}

const TAPE_OS: usize = 1;

pub struct RetroTape {
    sr: f32,
    settings: RetroTapeSettings,
    designed: Option<RetroTapeSettings>,
    pre: Sos,
    de: Sos,
    tone: Sos,
    os: [Oversampler; 2],
    pre_state: [[BiquadState; 4]; 2],
    de_state: [[BiquadState; 4]; 2],
    tone_state: [[BiquadState; MAX_SECTIONS]; 2],
    dc: [craft_dsp::dsp::DcBlocker; 2],
}

impl RetroTape {
    pub fn new(sample_rate: f32) -> Self {
        let os = std::array::from_fn(|_| {
            let mut o = Oversampler::default();
            o.set_stages(TAPE_OS);
            o
        });
        let mut t = Self {
            sr: sample_rate,
            settings: RetroTapeSettings::default(),
            designed: None,
            pre: Sos::identity(),
            de: Sos::identity(),
            tone: Sos::identity(),
            os,
            pre_state: Default::default(),
            de_state: Default::default(),
            tone_state: [[BiquadState::default(); MAX_SECTIONS]; 2],
            dc: [craft_dsp::dsp::DcBlocker::new(0.9995); 2],
        };
        t.design(&RetroTapeSettings::default());
        t
    }

    pub fn latency(&self) -> usize {
        latency_for_stages(TAPE_OS)
    }

    pub fn reset(&mut self) {
        self.os.iter_mut().for_each(Oversampler::reset);
        self.pre_state = Default::default();
        self.de_state = Default::default();
        self.tone_state = [[BiquadState::default(); MAX_SECTIONS]; 2];
        self.dc.iter_mut().for_each(|d| d.reset());
    }

    /// (emphasis corner, head bump, high-frequency loss corner) for a speed.
    fn speed_constants(speed: TapeSpeed) -> (f32, f32, f32) {
        match speed {
            TapeSpeed::Ips7 => (1800.0, 45.0, 11_000.0),
            TapeSpeed::Ips15 => (3200.0, 70.0, 17_000.0),
            TapeSpeed::Ips30 => (5000.0, 110.0, 24_000.0),
        }
    }

    fn design(&mut self, s: &RetroTapeSettings) {
        let sr = self.sr;
        let os_rate = sr * (1 << TAPE_OS) as f32;
        let (emph, bump, loss) = Self::speed_constants(s.speed);
        // Negative bias records the highs hotter (more high-frequency distortion)
        let emph_db = 9.0 - 6.0 * (s.bias / 100.0).clamp(-1.0, 1.0);
        self.pre.clear();
        self.de.clear();
        push(&mut self.pre, Shape::HighShelf, emph, emph_db, 0.7, 12.0, os_rate);
        push(&mut self.de, Shape::HighShelf, emph, -emph_db, 0.7, 12.0, os_rate);
        self.tone.clear();
        // Low-end loss below the head bump, the bump itself, high-frequency loss and the
        // playback compensation for it
        push(&mut self.tone, Shape::LowCut, bump / 2.5, 0.0, 1.0, 12.0, sr);
        let bump_db = s.low_emphasis.clamp(0.0, 10.0);
        if bump_db > 0.01 {
            push(&mut self.tone, Shape::Bell, bump, bump_db, 1.3, 12.0, sr);
        }
        if loss < sr * 0.45 {
            push(&mut self.tone, Shape::HighCut, loss, 0.0, 1.0, 12.0, sr);
        }
        let comp = 1.5 + (s.high_emphasis.clamp(0.0, 10.0) - 4.0) * 1.2;
        push(&mut self.tone, Shape::HighShelf, (loss * 0.6).min(sr * 0.4), comp, 0.7, 12.0, sr);
        self.designed = Some(*s);
    }

    pub fn set(&mut self, s: &RetroTapeSettings) {
        let filters = self.designed.is_none_or(|d| d.speed != s.speed || d.bias != s.bias || d.low_emphasis != s.low_emphasis || d.high_emphasis != s.high_emphasis);
        if filters {
            self.design(s);
        }
        self.settings = *s;
    }

    pub fn process(&mut self, l: &mut [f32], r: &mut [f32]) {
        let n = l.len().min(MAX_BLOCK);
        let s = self.settings;
        let drive = db_to_gain(s.drive);
        // Positive bias rounds the curve earlier (more compression of the dynamics)
        let knee = 1.0 + 0.6 * (s.bias / 100.0).clamp(0.0, 1.0);
        let even = (s.harmonics / 100.0).clamp(0.0, 1.0) * 0.12;
        // Internal level compensation: about the inverse of the drive, less as it saturates
        let comp = 1.0 / drive.max(1e-3);
        for (c, buf) in [&mut l[..n], &mut r[..n]].into_iter().enumerate() {
            for x in buf.iter_mut() {
                let hi = self.os[c].upsample(*x * drive);
                for v in hi.iter_mut() {
                    let e = self.pre.process(&mut self.pre_state[c], *v as f64) as f32 * knee * 0.8;
                    let e2 = e * e;
                    let sat = (e * (27.0 + e2) / (27.0 + 9.0 * e2)).clamp(-1.0, 1.0) / (knee * 0.8);
                    let sat = sat + even * sat * sat;
                    *v = self.de.process(&mut self.de_state[c], sat as f64) as f32;
                }
                let y = self.os[c].downsample();
                let y = self.dc[c].process(y);
                *x = self.tone.process(&mut self.tone_state[c], (y * comp) as f64) as f32;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SR: f32 = 48_000.0;

    fn tone_db(f: impl FnMut(&mut [f32], &mut [f32]), freq: f32, amp: f32, latency: usize) -> f32 {
        let mut f = f;
        let total = 48_000;
        let x: Vec<f32> = (0..total).map(|i| amp * (2.0 * std::f32::consts::PI * freq * i as f32 / SR).sin()).collect();
        let (mut l, mut r) = (x.clone(), x.clone());
        for k in 0..total / MAX_BLOCK {
            let rg = k * MAX_BLOCK..(k + 1) * MAX_BLOCK;
            f(&mut l[rg.clone()], &mut r[rg]);
        }
        let end = (total / MAX_BLOCK) * MAX_BLOCK;
        let po = l[end - 9600..end].iter().fold(0.0f32, |m, v| m.max(v.abs()));
        let pi = x[end - 9600 - latency..end - latency].iter().fold(0.0f32, |m, v| m.max(v.abs()));
        20.0 * (po / pi).log10()
    }

    #[test]
    fn compressor_follows_its_ratio() {
        let mut c = RetroCompressor::new(SR);
        let mut s = RetroCompSettings::default();
        s.lanes[0] = RetroCompLane { character: CompCharacter::Sharp, threshold: -20.0, ratio: 4.0, attack_ms: 5.0, release_ms: 100.0, ..Default::default() };
        c.set(&s);
        // 0 dBFS in: 4:1 above -20 gives about -15 dB
        let g = tone_db(|l, r| c.process(l, r), 1000.0, 1.0, 0);
        assert!((g + 15.0).abs() < 1.5, "{g}");
        c.reset();
        let quiet = tone_db(|l, r| c.process(l, r), 1000.0, 0.01, 0);
        assert!(quiet.abs() < 0.3, "{quiet}");
    }

    #[test]
    fn auto_gain_keeps_the_level_at_any_ratio() {
        for character in [CompCharacter::Sharp, CompCharacter::Balanced, CompCharacter::Smooth] {
            for (threshold, ratio) in [(-16.0, 2.0), (-26.0, 8.0), (-20.0, 20.0)] {
                let mut c = RetroCompressor::new(SR);
                let mut s = RetroCompSettings::default();
                s.lanes[0] = RetroCompLane { character, threshold, ratio, attack_ms: 10.0, release_ms: 100.0, auto_gain: true, ..Default::default() };
                c.set(&s);
                // A few seconds for the average to settle
                for _ in 0..4 {
                    tone_db(|l, r| c.process(l, r), 1000.0, 0.5, 0);
                }
                let g = tone_db(|l, r| c.process(l, r), 1000.0, 0.5, 0);
                assert!(g.abs() < 1.5, "{character:?} {threshold} dB {ratio}:1 {g}");
                // The makeup doesn't change how hard it compresses
                let with = c.meters[0].reduction_db;
                s.lanes[0].auto_gain = false;
                c.set(&s);
                tone_db(|l, r| c.process(l, r), 1000.0, 0.5, 0);
                let without = c.meters[0].reduction_db;
                assert!(with > 3.0 && (with - without).abs() < 1.0, "{character:?} {ratio}:1 {with} {without}");
            }
        }
    }

    #[test]
    fn retro_eq_is_flat_at_zero_and_boosts_lows() {
        let mut e = RetroEq::new(SR);
        e.set(&RetroEqSettings::default());
        assert!(tone_db(|l, r| e.process(l, r), 1000.0, 0.1, 0).abs() < 0.1);
        let mut s = RetroEqSettings::default();
        s.lanes[0].low_boost = 6.0;
        e.set(&s);
        // Half the shelf's gain at its corner (30 Hz), most of it an octave below
        let corner = tone_db(|l, r| e.process(l, r), 30.0, 0.1, 0);
        let below = tone_db(|l, r| e.process(l, r), 15.0, 0.1, 0);
        assert!(corner > 3.0 && below > 6.0, "{corner} {below}");
    }

    #[test]
    fn retro_limiter_holds_its_ceiling() {
        let mut lim = RetroLimiter::new(SR);
        lim.set(&RetroLimiterSettings { threshold: -12.0, ceiling: -1.0, ..Default::default() });
        let total = 48_000;
        let x: Vec<f32> = (0..total).map(|i| 0.9 * (i as f32 * 0.03).sin() * if i % 9000 < 300 { 1.0 } else { 0.4 }).collect();
        let (mut l, mut r) = (x.clone(), x.clone());
        for k in 0..total / MAX_BLOCK {
            let rg = k * MAX_BLOCK..(k + 1) * MAX_BLOCK;
            lim.process(&mut l[rg.clone()], &mut r[rg]);
        }
        let peak = l.iter().fold(0.0f32, |m, v| m.max(v.abs()));
        assert!(peak <= db_to_gain(-1.0) * 1.0001, "{peak}");
        assert!(lim.reduction_db > 3.0);
    }

    #[test]
    fn tape_is_about_unity_and_bump_follows_low_emphasis() {
        let mut t = RetroTape::new(SR);
        t.set(&RetroTapeSettings { low_emphasis: 0.0, ..Default::default() });
        let lat = t.latency();
        let mid = tone_db(|l, r| t.process(l, r), 1000.0, 0.1, lat);
        assert!(mid.abs() < 1.0, "{mid}");
        let flat = tone_db(|l, r| t.process(l, r), 70.0, 0.1, lat);
        t.set(&RetroTapeSettings { low_emphasis: 8.0, ..Default::default() });
        let bumped = tone_db(|l, r| t.process(l, r), 70.0, 0.1, lat);
        assert!(bumped > flat + 5.0, "{flat} -> {bumped}");
    }
}
