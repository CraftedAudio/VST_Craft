//! One band's processing: pre-EQ -> (oversampled: feedback + drive + nonlinear core) -> post-EQ
//! with level compensation -> dynamics -> tone -> mix with the dry band -> level and pan.

use super::styles::{compensation, model, Core, Kind, Model};
use crate::params::Style;
use craft_dsp::dsp::{time_coef, DcBlocker, DelayLine};
use craft_dsp::filter::{design_band, BandDesign, BiquadState, Shape, Sos, MAX_SECTIONS};
use craft_dsp::oversampling::{latency_for_stages, Oversampler, MAX_FACTOR};

/// Lowest feedback ringing frequency.
pub const MIN_FEEDBACK_HZ: f32 = 20.0;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BandSettings {
    pub enabled: bool,
    /// False when muted, or when another band is soloed.
    pub audible: bool,
    pub style: Style,
    /// 0..1
    pub drive: f32,
    pub drive_pan: f32,
    pub mix: f32,
    pub feedback: f32,
    pub feedback_freq: f32,
    /// -1 (gate) .. 1 (compress)
    pub dynamics: f32,
    /// Bass, mid, treble, presence in dB.
    pub tone: [f32; 4],
    pub level_db: f32,
    pub level_pan: f32,
}

impl Default for BandSettings {
    fn default() -> Self {
        Self {
            enabled: true,
            audible: true,
            style: Style::WarmTube,
            drive: 0.25,
            drive_pan: 0.0,
            mix: 1.0,
            feedback: 0.0,
            feedback_freq: 1000.0,
            dynamics: 0.0,
            tone: [0.0; 4],
            level_db: 0.0,
            level_pan: 0.0,
        }
    }
}

type State = [BiquadState; MAX_SECTIONS];

fn design_eq(stages: &[super::styles::Eq], sample_rate: f64) -> Sos {
    let mut out = Sos::identity();
    let mut part = Sos::identity();
    for &(shape, freq, gain_db, q, slope_db) in stages {
        design_band(
            &BandDesign {
                shape,
                freq: freq.min(sample_rate * 0.45),
                gain_db,
                q,
                slope_db,
            },
            sample_rate,
            &mut part,
        );
        part.sections().iter().for_each(|s| out.push(*s));
    }
    out
}

/// Pan as a balance: the opposite side is turned down.
fn balance(pan: f32) -> [f32; 2] {
    [(1.0 - pan).min(1.0), (1.0 + pan).min(1.0)]
}

pub struct Band {
    sample_rate: f32,
    stages: usize,
    os: [Oversampler; 2],
    core: [Core; 2],
    feedback: [Vec<f32>; 2],
    feedback_pos: usize,
    dry: [DelayLine; 2],
    dc: [DcBlocker; 2],

    style: Option<Style>,
    model: Model,
    pre: Sos,
    post: Sos,
    pre_state: [State; 2],
    post_state: [State; 2],
    tone_built: [f32; 4],
    tone: Sos,
    tone_state: [State; 2],

    settings: BandSettings,
    drive_gain: [f32; 2],
    comp: [f32; 2],
    comp_target: [f32; 2],
    smooth: f32,

    env: f32,
    average_db: f32,
    dyn_attack: f32,
    dyn_release: f32,
    dyn_average: f32,
}

impl Band {
    pub fn new(sample_rate: f32) -> Self {
        let max_rate = sample_rate * MAX_FACTOR as f32;
        let fb_len = (max_rate / MIN_FEEDBACK_HZ) as usize + 4;
        let sr = sample_rate as f64;
        Self {
            sample_rate,
            stages: 0,
            os: Default::default(),
            core: [Core::new(max_rate), Core::new(max_rate)],
            feedback: [vec![0.0; fb_len], vec![0.0; fb_len]],
            feedback_pos: 0,
            dry: [DelayLine::new(latency_for_stages(5) + 1), DelayLine::new(latency_for_stages(5) + 1)],
            dc: [DcBlocker::default(), DcBlocker::default()],
            style: None,
            model: model(Style::WarmTube),
            pre: Sos::identity(),
            post: Sos::identity(),
            pre_state: [[BiquadState::default(); MAX_SECTIONS]; 2],
            post_state: [[BiquadState::default(); MAX_SECTIONS]; 2],
            tone_built: [f32::NAN; 4],
            tone: Sos::identity(),
            tone_state: [[BiquadState::default(); MAX_SECTIONS]; 2],
            settings: BandSettings::default(),
            drive_gain: [1.0; 2],
            comp: [1.0; 2],
            comp_target: [1.0; 2],
            smooth: time_coef(0.02, sr) as f32,
            env: 0.0,
            average_db: -30.0,
            dyn_attack: time_coef(0.001, sr) as f32,
            dyn_release: time_coef(0.08, sr) as f32,
            dyn_average: time_coef(0.4, sr) as f32,
        }
    }

    pub fn reset(&mut self) {
        self.os.iter_mut().for_each(Oversampler::reset);
        self.core.iter_mut().for_each(Core::reset);
        self.feedback.iter_mut().for_each(|b| b.iter_mut().for_each(|v| *v = 0.0));
        self.dry.iter_mut().for_each(DelayLine::reset);
        self.dc.iter_mut().for_each(DcBlocker::reset);
        self.pre_state = [[BiquadState::default(); MAX_SECTIONS]; 2];
        self.post_state = [[BiquadState::default(); MAX_SECTIONS]; 2];
        self.tone_state = [[BiquadState::default(); MAX_SECTIONS]; 2];
        self.env = 0.0;
        self.average_db = -30.0;
    }

    pub fn set_stages(&mut self, stages: usize) {
        if stages != self.stages {
            self.stages = stages;
            for o in &mut self.os {
                o.set_stages(stages);
            }
            let latency = latency_for_stages(stages);
            self.dry.iter_mut().for_each(|d| d.set_delay(latency));
            self.core.iter_mut().for_each(Core::reset);
            self.feedback.iter_mut().for_each(|b| b.iter_mut().for_each(|v| *v = 0.0));
        }
    }

    /// Takes the per-block settings.
    pub fn set(&mut self, s: &BandSettings) {
        let sr = self.sample_rate as f64;
        if self.style != Some(s.style) {
            self.style = Some(s.style);
            self.model = model(s.style);
            self.pre = design_eq(self.model.pre, sr);
            self.post = design_eq(self.model.post, sr);
            self.pre_state = [[BiquadState::default(); MAX_SECTIONS]; 2];
            self.post_state = [[BiquadState::default(); MAX_SECTIONS]; 2];
        }
        if s.tone.iter().zip(&self.tone_built).any(|(a, b)| (a - b).abs() > 0.01 || b.is_nan()) {
            self.tone_built = s.tone;
            let [bass, mid, treble, presence] = s.tone;
            let stages = [
                (Shape::LowShelf, 100.0, bass as f64, 1.0, 12.0),
                (Shape::Bell, 1000.0, mid as f64, 0.7, 12.0),
                (Shape::HighShelf, 6000.0, treble as f64, 1.0, 12.0),
                (Shape::Bell, 3500.0, presence as f64, 1.4, 12.0),
            ];
            self.tone = design_eq(&stages, sr);
        }
        let m = &self.model;
        for c in 0..2 {
            // The drive pan ring shifts drive between the channels
            let pan_db = if c == 0 { -12.0 } else { 12.0 } * s.drive_pan;
            let db = m.base_db + m.drive_db * s.drive + pan_db;
            self.drive_gain[c] = 10f32.powf(db / 20.0);
            self.comp_target[c] = compensation(m, self.drive_gain[c], s.drive);
        }
        self.settings = *s;
    }

    /// Processes one frame of this band's signal. `activity` (0..1) scales the feedback down
    /// when the input goes silent (unless feedback is unrestricted).
    #[inline]
    pub fn process(&mut self, x: [f64; 2], channels: usize, activity: f32) -> [f64; 2] {
        let s = self.settings;
        let mut dry = [0.0f64; 2];
        for c in 0..channels {
            dry[c] = self.dry[c].process(x[c] as f32) as f64;
        }
        if !s.audible {
            return [0.0; 2];
        }
        if !s.enabled {
            return dry;
        }

        let factor = 1usize << self.stages;
        let rate = self.sample_rate * factor as f32;
        let fb_len = self.feedback[0].len();
        let fb_delay = ((rate / s.feedback_freq.max(MIN_FEEDBACK_HZ)) as usize).clamp(1, fb_len - 1);
        let fb_gain = s.feedback * 0.95 * activity;
        let kind = self.model.kind;

        let mut wet = [0.0f64; 2];
        let start_pos = self.feedback_pos;
        for c in 0..channels {
            let pre = self.pre.process(&mut self.pre_state[c], x[c]) as f32;
            let mut up = [0.0f32; MAX_FACTOR];
            up[..factor].copy_from_slice(self.os[c].upsample(pre));
            let g = self.drive_gain[c];
            let buf = &mut self.feedback[c];
            let mut pos = start_pos;
            for v in up[..factor].iter_mut() {
                let fb = buf[(pos + fb_len - fb_delay) % fb_len];
                let y = self.core[c].process(kind, (*v + fb_gain * fb) * g, s.drive, rate, factor as u32);
                buf[pos] = y;
                pos = (pos + 1) % fb_len;
                *v = y;
            }
            self.os[c].upsample_buffer().copy_from_slice(&up[..factor]);
            let down = self.os[c].downsample();
            self.comp[c] += (self.comp_target[c] - self.comp[c]) * self.smooth;
            let mut y = self.post.process(&mut self.post_state[c], down as f64) * self.comp[c] as f64;
            if kind == Kind::Rectify {
                y = self.dc[c].process(y as f32) as f64;
            }
            wet[c] = y;
        }
        self.feedback_pos = (start_pos + factor) % fb_len;

        // Dynamics: positive compresses (pumping), negative gates, both relative to the band's
        // own recent level, so no threshold needs setting
        if s.dynamics.abs() > 0.001 {
            let level = wet[0].abs().max(wet[1].abs()) as f32;
            let coef = if level > self.env { self.dyn_attack } else { self.dyn_release };
            self.env += (level - self.env) * coef;
            let env_db = 20.0 * (self.env + 1e-9).log10();
            if env_db > -70.0 {
                self.average_db += (env_db - self.average_db) * self.dyn_average;
            }
            let d = s.dynamics;
            let gain_db = if d > 0.0 {
                let over = env_db - (self.average_db - 3.0);
                let reduction = if over > 0.0 { over * (1.0 - 1.0 / (1.0 + 9.0 * d)) } else { 0.0 };
                -reduction + 4.0 * d
            } else {
                let under = (self.average_db - 6.0) - env_db;
                -(under.max(0.0) * -d * 3.0).min(60.0)
            };
            let k = 10f64.powf(gain_db as f64 / 20.0);
            wet = [wet[0] * k, wet[1] * k];
        }

        let level = if s.level_db <= crate::params::LEVEL_MIN + 0.05 { 0.0 } else { 10f64.powf(s.level_db as f64 / 20.0) };
        let bal = balance(s.level_pan);
        let mut out = [0.0f64; 2];
        for c in 0..channels {
            let toned = self.tone.process(&mut self.tone_state[c], wet[c]);
            let mixed = dry[c] * (1.0 - s.mix as f64) + toned * s.mix as f64;
            out[c] = mixed * level * if channels > 1 { bal[c] as f64 } else { 1.0 };
        }
        out
    }
}
