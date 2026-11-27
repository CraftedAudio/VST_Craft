//! A one-inch four-track tube tape machine with a tape delay.
//!
//! Record path, per channel: input level → pre-emphasis (the speed's equalization) and the
//! formula's presence lift → tube record amplifier (SAT) → tape saturation (the formula sets
//! where the tape runs out of headroom, the bias how cleanly it records) → de-emphasis, head
//! bump, low cut and high frequency loss → transport (wow and flutter) → hiss. The two nonlinear
//! stages can run oversampled 4x (HQ). Each channel plays back from track 2 or track 3, which
//! differ a little in head bump, top end and azimuth, so 2+3 widens a stereo source.
//!
//! The tape delay listens to the tape's output. Its repeats go through the delay filters, a
//! little head bump and the tape's soft limit on every pass, so high feedback can build up the
//! way a real tape loop does. Slap is a single repeat, Feedback re-records the repeats, and
//! Ping-Pong sends each side's repeats to the other side.
//!
//! Levels follow [`crate::REFERENCE_DBFS`]: 0 VU is -18 dBFS.

use crate::{coef, db_to_gain, REFERENCE_DBFS};
use craft_dsp::filter::{design_band, BandDesign, BiquadState, Shape, Sos, Svf};
use craft_dsp::oversampling::{latency_for_stages, Oversampler};
use std::f32::consts::TAU;

/// The tape formulas, from the early, grainy one to the clean, flat one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Formula {
    /// Early 60s: the least headroom, more distortion from 1 to 8 kHz, a softer top.
    F62,
    /// Late 60s: a better top end and a little less distortion.
    F67,
    /// Early 70s: the flattest response and the most headroom.
    F72,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Speed {
    /// 7.5 ips: a lower, firmer head bump, less top, more wow, darker hiss.
    Low,
    /// 15 ips: the full top end, hiss an octave higher.
    High,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Bias {
    /// The recommended bias (+1.5 dB over peak bias).
    Nominal,
    /// 3 dB over: cleaner, a little darker.
    Plus3,
    /// 5 dB over: cleaner still, darker.
    Plus5,
}

/// The playback track a channel models.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Track {
    Two,
    Three,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DelayType {
    Slap,
    Feedback,
    /// Stereo only; a mono machine plays it as Feedback.
    PingPong,
}

/// The constant delay of the transport (the center of the wow and flutter), ms. It is also the
/// plugin latency in both quality modes: in HQ the oversampling filters take part of it.
pub const TRANSPORT_MS: f32 = 4.0;
/// The longest delay time, ms.
pub const MAX_DELAY_MS: f32 = 2000.0;
/// Oversampling stages in HQ (4x).
const HQ_STAGES: usize = 2;
/// Hiss at Noise 0 dB, dBFS RMS (about 46 dB below 0 VU).
const HISS_DBFS: f32 = -64.0;
/// Where the delay loop starts to limit, linear (about -6 dBFS).
const LOOP_LIMIT: f32 = 0.5;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DelaySettings {
    pub kind: DelayType,
    /// Only the delay is heard (the direct signal is removed).
    pub send_return: bool,
    /// Left and right repeat level, linear 0..1 (0.5 = -6 dB = 50 %).
    pub level: [f32; 2],
    /// Left and right delay time, ms.
    pub time_ms: [f32; 2],
    /// Delay path filters, Hz, or None for off.
    pub hp_hz: Option<f32>,
    pub lp_hz: Option<f32>,
}

impl Default for DelaySettings {
    fn default() -> Self {
        Self { kind: DelayType::Slap, send_return: false, level: [0.0; 2], time_ms: [184.0; 2], hp_hz: None, lp_hz: None }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Settings {
    pub formula: Formula,
    pub speed: Speed,
    pub bias: Bias,
    /// The track each channel plays back from.
    pub tracks: [Track; 2],
    pub input_db: f32,
    pub output_db: f32,
    /// Tube saturation, 0..30.
    pub sat: f32,
    /// -50..50 around the modeled machine (-50 depth = off).
    pub wow_depth: f32,
    pub wow_rate: f32,
    pub flutter_depth: f32,
    pub flutter_rate: f32,
    /// Hiss relative to the modeled machine, dB, or None for off.
    pub noise_db: Option<f32>,
    /// Oversample the saturation 4x.
    pub hq: bool,
    pub delay: DelaySettings,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            formula: Formula::F72,
            speed: Speed::High,
            bias: Bias::Nominal,
            tracks: [Track::Two, Track::Three],
            input_db: 0.0,
            output_db: 0.0,
            sat: 0.0,
            wow_depth: 0.0,
            wow_rate: 0.0,
            flutter_depth: 0.0,
            flutter_rate: 0.0,
            noise_db: None,
            hq: false,
            delay: DelaySettings::default(),
        }
    }
}

/// Mean squares and peaks over a block (the input after the Input level, and the output).
#[derive(Debug, Clone, Copy, Default)]
pub struct Meters {
    pub input_sum: [f32; 2],
    pub output_sum: [f32; 2],
    pub input_peak: [f32; 2],
    pub output_peak: [f32; 2],
    pub samples: usize,
}

fn design(shape: Shape, freq: f64, gain_db: f64, q: f64, slope: f64, sr: f64, out: &mut Sos) {
    let mut s = Sos::default();
    let freq = freq.min(sr * 0.45);
    design_band(&BandDesign { shape, freq, gain_db, q, slope_db: slope }, sr, &mut s);
    for b in s.sections() {
        out.push(*b);
    }
}

/// The tape's soft limit: smooth, with a slightly harder knee than a hyperbolic tangent.
#[inline]
fn tape_curve(x: f32) -> f32 {
    x / (1.0 + x.abs().powf(2.2)).powf(1.0 / 2.2)
}

/// A small deterministic random generator (xorshift), -1..1.
#[derive(Debug, Clone, Copy)]
struct Rng(u32);

impl Rng {
    fn next(&mut self) -> f32 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        self.0 = x;
        (x >> 8) as f32 / (1u32 << 23) as f32 - 1.0
    }
}

/// The transport's speed irregularities, shared by every track: wow (slow) and flutter (fast)
/// as a delay deviation, plus a little scrape flutter on the level.
#[derive(Debug, Clone, Copy)]
struct Transport {
    wow: f32,
    flutter: f32,
    scrape: f32,
    drift: f32,
    rng: Rng,
}

impl Transport {
    /// (wow Hz, wow depth, flutter Hz, flutter depth) of the modeled machine; depths are peak
    /// speed deviation as a fraction. Both rates follow the tape speed.
    fn model(speed: Speed) -> (f32, f32, f32, f32) {
        match speed {
            Speed::High => (0.5, 0.000_45, 9.6, 0.000_25),
            Speed::Low => (0.25, 0.000_7, 4.8, 0.000_4),
        }
    }

    /// The delay deviation (seconds) and the level factor for the next sample.
    #[inline]
    fn next(&mut self, s: &Settings, sr: f32) -> (f32, f32) {
        let (wow_hz, wow_dev, fl_hz, fl_dev) = Self::model(s.speed);
        let depth = |d: f32| ((d.clamp(-50.0, 50.0) + 50.0) / 50.0).max(0.0);
        let rate = |r: f32| 2f32.powf(r.clamp(-50.0, 50.0) / 50.0);
        // The rates wander a few percent, so the wobble never sounds like a plain LFO
        self.drift = (self.drift + 0.0003 * self.rng.next()).clamp(-0.08, 0.08);
        let wr = wow_hz * rate(s.wow_rate) * (1.0 + self.drift);
        let fr = fl_hz * rate(s.flutter_rate) * (1.0 - 0.5 * self.drift);
        self.wow = (self.wow + wr / sr).fract();
        self.flutter = (self.flutter + fr / sr).fract();
        self.scrape = (self.scrape + 2.3 * fr / sr).fract();
        let (wd, fd) = (wow_dev * depth(s.wow_depth), fl_dev * depth(s.flutter_depth));
        let dev = wd / (TAU * wr) * (TAU * self.wow).sin() + fd / (TAU * fr) * (TAU * self.flutter).sin();
        let level = 1.0 + 4.0 * fd * (TAU * self.scrape).sin();
        (dev, level)
    }
}

/// One channel: its playback track, oversampler, transport buffer and delay loop.
struct Channel {
    pre: [BiquadState; 4],
    post: [BiquadState; 12],
    os: Oversampler,
    azimuth: f32,
    tape: Vec<f32>,
    hiss: [BiquadState; 4],
    echo: Vec<f32>,
    echo_hp: Svf,
    echo_lp: Svf,
    echo_bump: [BiquadState; 2],
    echo_delay: f32,
    /// The delay loop's last output (after its filters and limit).
    echo_out: f32,
}

impl Channel {
    fn new(tape_len: usize, echo_len: usize) -> Self {
        Self {
            pre: Default::default(),
            post: Default::default(),
            os: Oversampler::default(),
            azimuth: 0.0,
            tape: vec![0.0; tape_len],
            hiss: Default::default(),
            echo: vec![0.0; echo_len],
            echo_hp: Svf::default(),
            echo_lp: Svf::default(),
            echo_bump: Default::default(),
            echo_delay: 0.0,
            echo_out: 0.0,
        }
    }

    fn reset(&mut self) {
        self.pre.iter_mut().chain(self.post.iter_mut()).chain(self.hiss.iter_mut()).chain(self.echo_bump.iter_mut()).for_each(BiquadState::reset);
        self.os.reset();
        self.azimuth = 0.0;
        self.tape.fill(0.0);
        self.echo.fill(0.0);
        self.echo_hp.reset();
        self.echo_lp.reset();
        self.echo_out = 0.0;
    }
}

/// Reads `buf` `delay` samples behind `pos` (cubic interpolation).
#[inline]
fn read(buf: &[f32], pos: usize, delay: f32) -> f32 {
    let len = buf.len();
    let d = delay.clamp(1.0, (len - 4) as f32);
    let i = d.floor() as usize;
    let t = d - i as f32;
    let at = |k: usize| buf[(pos + len - k) % len];
    let (y0, y1, y2, y3) = (at(i - 1), at(i), at(i + 1), at(i + 2));
    let c1 = 0.5 * (y2 - y0);
    let c2 = y0 - 2.5 * y1 + 2.0 * y2 - 0.5 * y3;
    let c3 = 0.5 * (y3 - y0) + 1.5 * (y1 - y2);
    ((c3 * t + c2) * t + c1) * t + y1
}

/// The tape machine (up to two channels).
pub struct FourTrack {
    sr: f32,
    settings: Settings,
    designed: Option<(Formula, Speed, Bias)>,
    pre: Sos,
    /// De-emphasis and tone for track 2 and track 3.
    post: [Sos; 2],
    hiss: Sos,
    echo_bump: Sos,
    /// First-order allpass coefficient of track 3's azimuth.
    azimuth: f32,
    ch: [Channel; 2],
    pos: usize,
    echo_pos: usize,
    transport: Transport,
    /// Smoothed input and output gains.
    gains: [f32; 2],
    gain_coef: f32,
    glide_coef: f32,
    noise: Rng,
}

impl FourTrack {
    pub fn new(sample_rate: f32) -> Self {
        let sr = sample_rate;
        let tape_len = (TRANSPORT_MS * 0.001 * sr) as usize + 16;
        let echo_len = ((MAX_DELAY_MS + 60.0) * 0.001 * sr) as usize + 8;
        let tan = (std::f32::consts::PI * 9000f32.min(0.45 * sr) / sr).tan();
        let mut t = Self {
            sr,
            settings: Settings::default(),
            designed: None,
            pre: Sos::default(),
            post: [Sos::default(), Sos::default()],
            hiss: Sos::default(),
            echo_bump: Sos::default(),
            azimuth: (tan - 1.0) / (tan + 1.0),
            ch: [Channel::new(tape_len, echo_len), Channel::new(tape_len, echo_len)],
            pos: 0,
            echo_pos: 0,
            transport: Transport { wow: 0.0, flutter: 0.25, scrape: 0.6, drift: 0.0, rng: Rng(0x5EED_3737) },
            gains: [1.0; 2],
            gain_coef: coef(15.0, sr),
            glide_coef: coef(90.0, sr),
            noise: Rng(0x1234_5678),
        };
        design(Shape::Bell, 90.0, 1.5, 0.9, 12.0, sr as f64, &mut t.echo_bump);
        t.set(&Settings::default());
        t.snap();
        t
    }

    /// The plugin latency, samples (the same with and without HQ).
    pub fn latency_for(sample_rate: f32) -> usize {
        (TRANSPORT_MS * 0.001 * sample_rate).round() as usize
    }

    pub fn latency(&self) -> usize {
        Self::latency_for(self.sr)
    }

    pub fn reset(&mut self) {
        self.ch.iter_mut().for_each(Channel::reset);
        self.snap();
    }

    /// Jumps gains and delay times to their targets.
    pub fn snap(&mut self) {
        let s = self.settings;
        self.gains = [db_to_gain(s.input_db), db_to_gain(s.output_db)];
        for (c, ch) in self.ch.iter_mut().enumerate() {
            ch.echo_delay = s.delay.time_ms[c].clamp(1.0, MAX_DELAY_MS) * 0.001 * self.sr;
        }
    }

    fn design(&mut self, formula: Formula, speed: Speed, bias: Bias) {
        let sr = self.sr as f64;
        // CCIR equalization: 35 us at 15 ips, 70 us at 7.5 ips
        let emphasis = match speed {
            Speed::High => 4547.0,
            Speed::Low => 2274.0,
        };
        // The older formulas distort more from 1 to 8 kHz: more of that band reaches the tape
        let presence = match formula {
            Formula::F62 => 5.0,
            Formula::F67 => 2.5,
            Formula::F72 => 0.0,
        };
        self.pre.clear();
        design(Shape::HighShelf, emphasis, 8.0, 0.7, 12.0, sr, &mut self.pre);
        if presence > 0.0 {
            design(Shape::Bell, 3000.0, presence, 0.6, 12.0, sr, &mut self.pre);
        }
        let top = match (speed, formula) {
            (Speed::High, Formula::F62) => -2.5,
            (Speed::High, Formula::F67) => -0.8,
            (Speed::High, Formula::F72) => 0.0,
            (Speed::Low, Formula::F62) => -3.5,
            (Speed::Low, Formula::F67) => -2.0,
            (Speed::Low, Formula::F72) => -1.0,
        };
        let bias_top = match bias {
            Bias::Nominal => 0.0,
            Bias::Plus3 => -1.5,
            Bias::Plus5 => -3.0,
        };
        for (t, post) in self.post.iter_mut().enumerate() {
            // Track 3: its head bump a little higher and fuller, its top a little softer
            let (bump_f, bump_g, hf) = if t == 0 { (1.0, 0.0, 1.0) } else { (1.1, 0.3, 0.93) };
            post.clear();
            design(Shape::HighShelf, emphasis, -8.0, 0.7, 12.0, sr, post);
            if presence > 0.0 {
                design(Shape::Bell, 3000.0, -presence, 0.6, 12.0, sr, post);
            }
            match speed {
                Speed::High => {
                    design(Shape::LowCut, 25.0, 0.0, 0.7, 12.0, sr, post);
                    design(Shape::Bell, 68.0 * bump_f, 1.2 + bump_g, 1.2, 12.0, sr, post);
                    design(Shape::Bell, 150.0 * bump_f, -0.5, 1.5, 12.0, sr, post);
                    design(Shape::HighCut, 21_000.0 * hf, 0.0, 0.7, 12.0, sr, post);
                    design(Shape::HighShelf, 10_000.0 * hf, top + bias_top, 0.7, 12.0, sr, post);
                }
                Speed::Low => {
                    design(Shape::LowCut, 18.0, 0.0, 0.7, 12.0, sr, post);
                    design(Shape::Bell, 42.0 * bump_f, 2.0 + bump_g, 1.3, 12.0, sr, post);
                    design(Shape::Bell, 95.0 * bump_f, -0.8, 1.5, 12.0, sr, post);
                    design(Shape::HighCut, 13_000.0 * hf, 0.0, 0.7, 12.0, sr, post);
                    design(Shape::HighShelf, 6000.0 * hf, top + bias_top, 0.7, 12.0, sr, post);
                }
            }
        }
        // Hiss: an octave higher at 15 ips
        self.hiss.clear();
        let corner = match speed {
            Speed::High => 2000.0,
            Speed::Low => 1000.0,
        };
        design(Shape::LowCut, 60.0, 0.0, 0.7, 12.0, sr, &mut self.hiss);
        design(Shape::HighShelf, corner, 9.0, 0.7, 12.0, sr, &mut self.hiss);
        self.designed = Some((formula, speed, bias));
    }

    /// Applies new settings (once per block).
    pub fn set(&mut self, s: &Settings) {
        let key = (s.formula, s.speed, s.bias);
        if self.designed != Some(key) {
            self.design(s.formula, s.speed, s.bias);
        }
        let stages = if s.hq { HQ_STAGES } else { 0 };
        let sr = self.sr;
        for ch in &mut self.ch {
            ch.os.set_stages(stages);
            ch.echo_hp.set(s.delay.hp_hz.unwrap_or(16.0).clamp(10.0, 0.45 * sr), 0.7, sr);
            ch.echo_lp.set(s.delay.lp_hz.unwrap_or(20_000.0).clamp(10.0, 0.45 * sr), 0.7, sr);
        }
        self.settings = *s;
    }

    /// Where the tape stops being linear for the formula and bias: (drive into the curve, even
    /// harmonic amount).
    fn tape_drive(s: &Settings) -> (f32, f32) {
        // Maximum output level above 0 VU
        let mol_db = match s.formula {
            Formula::F62 => 6.0,
            Formula::F67 => 8.0,
            Formula::F72 => 10.0,
        };
        let (bias_db, even) = match s.bias {
            Bias::Nominal => (0.0, 0.05),
            Bias::Plus3 => (-1.5, 0.03),
            Bias::Plus5 => (-3.0, 0.02),
        };
        (db_to_gain(bias_db - mol_db), even)
    }

    /// Processes one frame. `channels` is 1 or 2.
    #[inline]
    pub fn process(&mut self, x: [f32; 2], channels: usize, meters: &mut Meters) -> [f32; 2] {
        let s = self.settings;
        let sr = self.sr;
        let reference = db_to_gain(REFERENCE_DBFS);
        let k = self.gain_coef;
        self.gains[0] += (db_to_gain(s.input_db) - self.gains[0]) * k;
        self.gains[1] += (db_to_gain(s.output_db) - self.gains[1]) * k;
        let (input_gain, output_gain) = (self.gains[0], self.gains[1]);

        let (drive, even) = Self::tape_drive(&s);
        let tube = (s.sat > 0.05).then(|| {
            let g = db_to_gain(s.sat.min(30.0));
            let b = 0.25f32;
            (g, b, b.tanh(), (0.25 * g).tanh() * (1.0 - b.tanh().powi(2)))
        });
        let (dev, flutter_level) = self.transport.next(&s, sr);
        let os_latency = latency_for_stages(if s.hq { HQ_STAGES } else { 0 }) as f32;
        let base = TRANSPORT_MS * 0.001 * sr - os_latency;
        let delay = base + (dev * sr).clamp(-(base - 2.0), base - 2.0);
        let hiss_level = s.noise_db.map(|db| db_to_gain(HISS_DBFS + db));
        let hiss_white = if hiss_level.is_some() { [self.noise.next(), self.noise.next()] } else { [0.0; 2] };

        let len = self.ch[0].tape.len();
        self.pos = (self.pos + 1) % len;
        let mut tape_out = [0.0f32; 2];
        for c in 0..channels {
            let track = s.tracks[c] as usize;
            let ch = &mut self.ch[c];
            let rec = x[c] * input_gain;
            meters.input_sum[c] += rec * rec;
            meters.input_peak[c] = meters.input_peak[c].max(rec.abs());

            // Record: emphasis, then the nonlinear stages (oversampled in HQ)
            let e = self.pre.process(&mut ch.pre, rec as f64) as f32 / reference;
            for v in ch.os.upsample(e) {
                let mut u = *v;
                if let Some((g, b, tb, norm)) = tube {
                    u = ((0.25 * g * u + b).tanh() - tb) / norm;
                }
                let w = tape_curve(u * drive);
                *v = (w + even * w * w) / drive;
            }
            let recorded = ch.os.downsample() * reference;
            let mut y = self.post[track].process(&mut ch.post, recorded as f64) as f32;
            if track == 1 {
                // Azimuth: track 3's head sits a hair off, shifting the phase of the highs
                let a = self.azimuth;
                let out = a * y + ch.azimuth;
                ch.azimuth = y - a * out;
                y = out;
            }

            // Transport
            ch.tape[self.pos] = y;
            let mut v = read(&ch.tape, self.pos, delay) * flutter_level;
            if let Some(level) = hiss_level {
                let h = self.hiss.process(&mut ch.hiss, hiss_white[c] as f64) as f32;
                // Modulation noise rides on the signal
                v += h * level * (1.0 + 6.0 * (v / reference).abs().min(4.0));
            }
            tape_out[c] = v;
        }
        if channels == 1 {
            tape_out[1] = tape_out[0];
        }

        // Tape delay
        let d = s.delay;
        let mut wet = [0.0f32; 2];
        let any_delay = d.level[0] > 0.0 || (channels > 1 && d.level[1] > 0.0) || d.send_return;
        if any_delay {
            let echo_len = self.ch[0].echo.len();
            self.echo_pos = (self.echo_pos + 1) % echo_len;
            let kind = if channels < 2 && d.kind == DelayType::PingPong { DelayType::Feedback } else { d.kind };
            let mut echo = [0.0f32; 2];
            for c in 0..channels {
                let ch = &mut self.ch[c];
                let target = d.time_ms[c].clamp(1.0, MAX_DELAY_MS) * 0.001 * sr;
                ch.echo_delay += (target - ch.echo_delay) * self.glide_coef;
                let mut e = read(&ch.echo, self.echo_pos, ch.echo_delay);
                if d.hp_hz.is_some() {
                    e = ch.echo_hp.highpass(e);
                }
                if d.lp_hz.is_some() {
                    e = ch.echo_lp.lowpass(e);
                }
                e = self.echo_bump.process(&mut ch.echo_bump, e as f64) as f32;
                e = tape_curve(e / LOOP_LIMIT) * LOOP_LIMIT;
                ch.echo_out = e;
                echo[c] = e;
                wet[c] = d.level[c] * e;
            }
            let pos = self.echo_pos;
            match kind {
                DelayType::Slap => {
                    for c in 0..channels {
                        self.ch[c].echo[pos] = tape_out[c];
                    }
                }
                DelayType::Feedback => {
                    for c in 0..channels {
                        self.ch[c].echo[pos] = tape_out[c] + d.level[c] * echo[c];
                    }
                }
                DelayType::PingPong => {
                    let mono = 0.5 * (tape_out[0] + tape_out[1]);
                    self.ch[0].echo[pos] = mono + d.level[1] * echo[1];
                    self.ch[1].echo[pos] = d.level[0] * echo[0];
                }
            }
            if channels == 1 {
                wet[1] = wet[0];
            }
        }

        let mut out = [0.0f32; 2];
        for c in 0..2 {
            let direct = if d.send_return { 0.0 } else { tape_out[c] };
            out[c] = (direct + wet[c]) * output_gain;
        }
        for c in 0..channels {
            meters.output_sum[c] += out[c] * out[c];
            meters.output_peak[c] = meters.output_peak[c].max(out[c].abs());
        }
        if channels == 1 {
            meters.input_sum[1] = meters.input_sum[0];
            meters.output_sum[1] = meters.output_sum[0];
            meters.input_peak[1] = meters.input_peak[0];
            meters.output_peak[1] = meters.output_peak[0];
        }
        meters.samples += 1;
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SR: f32 = 48_000.0;

    fn quiet() -> Settings {
        Settings { wow_depth: -50.0, flutter_depth: -50.0, ..Settings::default() }
    }

    fn run(s: &Settings, x: &[[f32; 2]], channels: usize) -> Vec<[f32; 2]> {
        let mut t = FourTrack::new(SR);
        t.set(s);
        t.snap();
        let mut m = Meters::default();
        x.iter().map(|&v| t.process(v, channels, &mut m)).collect()
    }

    fn sine(freq: f32, amp: f32, n: usize) -> Vec<[f32; 2]> {
        // The phase is wrapped in f64 so long tones stay exact in f32
        (0..n).map(|i| [amp * (TAU * (freq as f64 * i as f64 / SR as f64).fract() as f32).sin(); 2]).collect()
    }

    /// Level of the component at `freq` in the second half of `y`, dB re `amp`.
    fn level_at(y: &[[f32; 2]], c: usize, freq: f32, amp: f32) -> f32 {
        let half = &y[y.len() / 2..];
        let (mut re, mut im) = (0.0f64, 0.0f64);
        for (i, v) in half.iter().enumerate() {
            let ph = (TAU * freq * i as f32 / SR) as f64;
            re += v[c] as f64 * ph.cos();
            im += v[c] as f64 * ph.sin();
        }
        let mag = 2.0 * (re * re + im * im).sqrt() / half.len() as f64;
        20.0 * (mag as f32 / amp).log10()
    }

    /// Total harmonic distortion (harmonics 2-7 against the fundamental), dB.
    fn thd(y: &[[f32; 2]], freq: f32) -> f32 {
        let f = level_at(y, 0, freq, 1.0);
        let h: f32 = (2..=7).map(|k| 10f32.powf(level_at(y, 0, freq * k as f32, 1.0) / 10.0)).sum();
        10.0 * h.log10() - f
    }

    #[test]
    fn close_to_unity_at_low_level_with_the_reported_latency() {
        let mut x = vec![[0.0f32; 2]; 4800];
        x[100] = [0.05, 0.05];
        for hq in [false, true] {
            let s = Settings { hq, ..quiet() };
            let y = run(&s, &x, 2);
            let peak = (0..x.len()).max_by(|&a, &b| y[a][0].abs().partial_cmp(&y[b][0].abs()).unwrap()).unwrap();
            let lag = peak as i32 - 100;
            let latency = FourTrack::latency_for(SR) as i32;
            assert!((lag - latency).abs() <= 3, "hq {hq}: impulse at {lag}, latency {latency}");
            let g = level_at(&run(&s, &sine(1000.0, 0.02, 48_000), 2), 0, 1000.0, 0.02);
            assert!(g.abs() < 1.0, "hq {hq}: {g} dB at 1 kHz");
        }
    }

    #[test]
    fn the_early_formula_distorts_more() {
        let x = sine(2000.0, 0.25, 48_000);
        let hot = |formula| thd(&run(&Settings { formula, input_db: 6.0, ..quiet() }, &x, 1), 2000.0);
        let (early, late) = (hot(Formula::F62), hot(Formula::F72));
        assert!(early > late + 4.0, "THD {early} vs {late} dB");
    }

    #[test]
    fn more_input_and_sat_add_distortion() {
        let x = sine(500.0, 0.12, 48_000);
        let at = |input_db, sat| thd(&run(&Settings { input_db, sat, ..quiet() }, &x, 1), 500.0);
        let clean = at(-12.0, 0.0);
        assert!(at(12.0, 0.0) > clean + 15.0);
        assert!(at(-12.0, 20.0) > clean + 15.0);
    }

    #[test]
    fn low_speed_and_over_bias_lose_top_end() {
        let x = sine(14_000.0, 0.01, 48_000);
        let top = |speed, bias| level_at(&run(&Settings { speed, bias, ..quiet() }, &x, 1), 0, 14_000.0, 0.01);
        let reference = top(Speed::High, Bias::Nominal);
        assert!(reference > -1.5, "{reference}");
        assert!(top(Speed::Low, Bias::Nominal) < reference - 4.0);
        assert!(top(Speed::High, Bias::Plus5) < reference - 2.0);
    }

    #[test]
    fn tracks_two_and_three_differ() {
        let x = sine(12_000.0, 0.01, 24_000);
        let y = run(&Settings { tracks: [Track::Two, Track::Three], ..quiet() }, &x, 2);
        let diff: f32 = y[12_000..].iter().map(|v| (v[0] - v[1]).abs()).sum::<f32>() / 12_000.0;
        assert!(diff > 0.001, "{diff}");
        let same = run(&Settings { tracks: [Track::Two, Track::Two], ..quiet() }, &x, 2);
        assert!(same[12_000..].iter().all(|v| (v[0] - v[1]).abs() < 1e-6));
    }

    #[test]
    fn slap_feedback_and_send_return() {
        let mut x = vec![[0.0f32; 2]; 48_000];
        x[0] = [0.1, 0.1];
        let at = |y: &[[f32; 2]], ms: f32| {
            let i = (ms * 0.001 * SR) as usize + FourTrack::latency_for(SR);
            y[i - 40..i + 40].iter().map(|v| v[0].abs()).fold(0.0, f32::max)
        };
        let delay = |kind, send_return| DelaySettings { kind, send_return, level: [0.5; 2], time_ms: [100.0; 2], ..DelaySettings::default() };
        let slap = run(&Settings { delay: delay(DelayType::Slap, false), ..quiet() }, &x, 2);
        let direct = at(&slap, 0.0);
        let first = at(&slap, 100.0);
        assert!((first / direct - 0.5).abs() < 0.12, "first repeat {first} of {direct}");
        assert!(at(&slap, 200.0) < 0.05 * direct, "slap repeats");
        let fb = run(&Settings { delay: delay(DelayType::Feedback, false), ..quiet() }, &x, 2);
        let second = at(&fb, 200.0) / at(&fb, 0.0);
        assert!((0.15..0.4).contains(&second), "second repeat {second}");
        let sr = run(&Settings { delay: delay(DelayType::Slap, true), ..quiet() }, &x, 2);
        assert!(at(&sr, 0.0) < 0.01 * direct && at(&sr, 100.0) > 0.3 * direct);
    }

    #[test]
    fn ping_pong_alternates_sides() {
        let mut x = vec![[0.0f32; 2]; 48_000];
        x[0] = [0.1, 0.1];
        let s = Settings { delay: DelaySettings { kind: DelayType::PingPong, level: [0.6; 2], time_ms: [100.0; 2], ..DelaySettings::default() }, ..quiet() };
        let y = run(&s, &x, 2);
        let at = |c: usize, ms: f32| {
            let i = (ms * 0.001 * SR) as usize + FourTrack::latency_for(SR);
            y[i - 40..i + 40].iter().map(|v| v[c].abs()).fold(0.0, f32::max)
        };
        assert!(at(0, 100.0) > 4.0 * at(1, 100.0));
        assert!(at(1, 200.0) > 4.0 * at(0, 200.0));
    }

    #[test]
    fn hq_cuts_aliasing() {
        // A hot 7 kHz tone: its 5th harmonic (35 kHz) folds back to 13 kHz without oversampling
        let x = sine(7000.0, 0.3, 48_000);
        let alias = |hq| level_at(&run(&Settings { hq, sat: 18.0, input_db: 6.0, ..quiet() }, &x, 1), 0, 13_000.0, 0.3);
        let (plain, hq) = (alias(false), alias(true));
        assert!(hq < plain - 10.0, "alias {plain} -> {hq} dB");
    }

    #[test]
    fn noise_is_off_until_asked_for() {
        let x = vec![[0.0f32; 2]; 24_000];
        let silent = run(&quiet(), &x, 1);
        assert!(silent.iter().all(|v| v[0] == 0.0));
        let hiss = run(&Settings { noise_db: Some(0.0), ..quiet() }, &x, 1);
        let rms = (hiss[12_000..].iter().map(|v| v[0] * v[0]).sum::<f32>() / 12_000.0).sqrt();
        let db = 20.0 * rms.log10();
        assert!((-72.0..-56.0).contains(&db), "hiss {db} dBFS");
    }

    /// Prints the share of one core a stereo machine takes at 48 kHz, with everything on
    /// (`cargo test --release -p breakers_dsp cpu_report -- --ignored --nocapture`).
    #[test]
    #[ignore]
    fn cpu_report() {
        let x = sine(440.0, 0.1, 480_000);
        for hq in [false, true] {
            let s = Settings { hq, sat: 10.0, noise_db: Some(0.0), delay: DelaySettings { kind: DelayType::PingPong, level: [0.5; 2], time_ms: [300.0; 2], hp_hz: Some(100.0), lp_hz: Some(5000.0), ..DelaySettings::default() }, ..Settings::default() };
            let mut t = FourTrack::new(SR);
            t.set(&s);
            let mut m = Meters::default();
            let start = std::time::Instant::now();
            let mut acc = 0.0;
            for v in &x {
                acc += t.process(*v, 2, &mut m)[0];
            }
            let secs = start.elapsed().as_secs_f64();
            println!("hq {hq}: {:.2} % of a core ({acc:.1})", 100.0 * secs / 10.0);
        }
    }

    #[test]
    fn wow_moves_the_pitch_and_off_holds_it() {
        // Zero-crossing intervals of a 1 kHz tone spread out with wow and stay put without
        let x = sine(1000.0, 0.02, 96_000);
        let spread = |depth| {
            let y = run(&Settings { wow_depth: depth, wow_rate: 50.0, ..quiet() }, &x, 1);
            let mut crossings = Vec::new();
            for i in 48_000..y.len() {
                if y[i - 1][0] < 0.0 && y[i][0] >= 0.0 {
                    let f = y[i - 1][0] / (y[i - 1][0] - y[i][0]);
                    crossings.push(i as f32 - 1.0 + f);
                }
            }
            let periods: Vec<f32> = crossings.windows(2).map(|w| w[1] - w[0]).collect();
            let (lo, hi) = periods.iter().fold((f32::MAX, f32::MIN), |(a, b), &p| (a.min(p), b.max(p)));
            hi - lo
        };
        assert!(spread(-50.0) < 0.01);
        assert!(spread(50.0) > 0.03);
    }
}
