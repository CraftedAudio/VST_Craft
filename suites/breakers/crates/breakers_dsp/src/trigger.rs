//! Drum triggering: finds the hits in a drum track so samples can replace or reinforce them.
//!
//! - [`Detector`] works on the track's input and, optionally, on a bleed reference (the other
//!   drums of the kit). Both go through the same detection filters (low and high cut). Each
//!   signal is turned into a fast envelope, and with Suppression the reference's envelope is
//!   taken off the track's. The result, the "suppressed" envelope, is what decides hits: it has
//!   to cross Detail (an absolute threshold), rise far enough above the level just before it
//!   (how far is set by Sensitivity) and not be too far below the hits before it (also
//!   Sensitivity). After a hit the detector is blind for the ReTrigger time.
//! - The hit's level is measured over a short window after its onset, so a hit is reported a
//!   few milliseconds after it starts, with its onset time. A plugin with look-ahead latency
//!   longer than that window can start its sample exactly at the onset.
//! - [`Gate`] is a transient-driven gate: it opens on each hit (not on a level threshold) and
//!   closes after Hold and Release.
//! - [`velocity_curve`] and [`dynamics_db`] shape how hit levels become sample levels.
//! - [`synth`] renders the built-in drum sounds.

use craft_dsp::filter::Svf;

/// The latency modes' look-ahead in milliseconds: Live, Low, Normal.
pub const LATENCY_MS: [f32; 3] = [4.0, 11.6, 23.2];
/// How long after its onset each mode measures a hit's level (ms). The rest of the latency is
/// time the plugin can wait for other tracks' audio (bleed references).
pub const MEASURE_MS: [f32; 3] = [2.0, 3.0, 5.0];

/// Levels below this (about -96 dBFS) count as silence.
const FLOOR: f32 = 1.6e-5;
/// Hits are reported with velocities from 0 to 1 on a dB scale spanning this range below full
/// scale (a hit at 0 dBFS is 1, one at -48 dBFS or quieter is the minimum).
pub const VELOCITY_RANGE_DB: f32 = 48.0;
/// How far back an onset is looked for, before the point where the threshold was crossed (ms).
const ONSET_LOOKBACK_MS: f32 = 2.0;
const HISTORY: usize = 512;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DetectorSettings {
    /// Absolute threshold (linear, 1 = full scale).
    pub detail: f32,
    /// 0..100: higher finds quieter and less sharp hits.
    pub sensitivity: f32,
    /// The blind time after a hit (ms).
    pub retrigger_ms: f32,
    /// Detection filters (Hz). At their ends (20 Hz, 20 kHz) they're off.
    pub low_cut_hz: f32,
    pub high_cut_hz: f32,
    /// 0..100: how much of the bleed reference is taken off the track's envelope.
    pub suppression: f32,
}

impl Default for DetectorSettings {
    fn default() -> Self {
        Self { detail: 0.1, sensitivity: 50.0, retrigger_ms: 30.0, low_cut_hz: 20.0, high_cut_hz: 20_000.0, suppression: 0.0 }
    }
}

/// A hit found by the detector.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Hit {
    /// The sample (counted from the detector's start or last reset) where the hit begins.
    pub onset: u64,
    /// 0..1 (see [`VELOCITY_RANGE_DB`]).
    pub velocity: f32,
    /// The peak of the suppressed envelope over the measuring window (linear).
    pub peak: f32,
}

/// What the detector saw at one sample, for drawing.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Frame {
    /// The track's filtered level (envelope).
    pub level: f32,
    /// The envelope after suppression (equal to `level` without a reference).
    pub suppressed: f32,
    /// A hit was confirmed at this sample (its onset is a little earlier).
    pub hit: bool,
    /// The detector is blind (ReTrigger) or measuring a hit.
    pub blind: bool,
}

/// One-pole smoothing coefficient for a time constant in seconds.
fn coef(seconds: f32, sample_rate: f32) -> f32 {
    if seconds <= 0.0 {
        0.0
    } else {
        (-1.0 / (seconds * sample_rate)).exp()
    }
}

pub fn db(x: f32) -> f32 {
    20.0 * x.max(1e-9).log10()
}

pub fn gain(db: f32) -> f32 {
    10f32.powf(db / 20.0)
}

/// Two cascaded state variable filters (24 dB per octave) for the detection band.
#[derive(Clone, Copy, Default)]
struct Band {
    hp: [Svf; 2],
    lp: [Svf; 2],
    hp_on: bool,
    lp_on: bool,
}

impl Band {
    fn set(&mut self, low_cut: f32, high_cut: f32, sample_rate: f32) {
        self.hp_on = low_cut > 20.5;
        self.lp_on = high_cut < 19_900.0 && high_cut < sample_rate * 0.45;
        // Butterworth fourth order: Q of 0.54 and 1.31
        for (f, q) in self.hp.iter_mut().zip([0.541, 1.307]) {
            f.set(low_cut.max(10.0), q, sample_rate);
        }
        for (f, q) in self.lp.iter_mut().zip([0.541, 1.307]) {
            f.set(high_cut.min(sample_rate * 0.45), q, sample_rate);
        }
    }

    fn reset(&mut self) {
        for f in self.hp.iter_mut().chain(self.lp.iter_mut()) {
            f.reset();
        }
    }

    #[inline]
    fn process(&mut self, mut x: f32) -> f32 {
        if self.hp_on {
            let y = self.hp[0].highpass(x);
            x = self.hp[1].highpass(y);
        }
        if self.lp_on {
            let y = self.lp[0].lowpass(x);
            x = self.lp[1].lowpass(y);
        }
        x
    }
}

/// A peak envelope that holds each peak for longer than half a period of the lowest drum
/// fundamentals (so it doesn't ripple between the waveform's peaks), then falls quickly.
#[derive(Debug, Clone, Copy, Default)]
struct PeakHold {
    value: f32,
    left: u32,
    hold: u32,
    rel: f32,
}

impl PeakHold {
    fn new(hold_s: f32, release_s: f32, sample_rate: f32) -> Self {
        Self { value: 0.0, left: 0, hold: (hold_s * sample_rate) as u32, rel: coef(release_s, sample_rate) }
    }

    #[inline]
    fn next(&mut self, x: f32) -> f32 {
        if x >= self.value {
            self.value = x;
            self.left = self.hold;
        } else if self.left > 0 {
            self.left -= 1;
        } else {
            self.value = x.max(self.value * self.rel);
        }
        self.value
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum State {
    Idle,
    /// A hit crossed the threshold: measuring its level until `until`.
    Measuring { onset: u64, until: u64, peak: f32 },
}

/// The hit detector. Feed it one sample at a time with [`Detector::process`].
pub struct Detector {
    sample_rate: f32,
    settings: DetectorSettings,
    track: Band,
    bleed: Band,
    /// Envelopes of the track and of the reference (the reference's falls more slowly, so it
    /// covers bleed arriving a little later at the track's microphone).
    env: PeakHold,
    ref_env: PeakHold,
    /// The suppressed envelope's level before the current moment (attack and release smoothed):
    /// a hit must rise above it.
    background: f32,
    bg_att: f32,
    bg_rel: f32,
    /// The recent hits' peak level, decaying: a hit far below it is ignored.
    memory: f32,
    mem_rel: f32,
    /// Derived from the settings.
    rise: f32,
    floor: f32,
    bleed_k: f32,
    measure: u64,
    blind: u64,
    lookback: usize,
    state: State,
    blind_until: u64,
    /// The track's envelope over the last samples, for finding onsets.
    history: [f32; HISTORY],
    n: u64,
}

impl Detector {
    /// `measure_ms` is how long a hit's level is measured after its onset before it's reported.
    pub fn new(sample_rate: f32, measure_ms: f32) -> Self {
        let mut d = Self {
            sample_rate,
            settings: DetectorSettings::default(),
            track: Band::default(),
            bleed: Band::default(),
            env: PeakHold::new(0.015, 0.003, sample_rate),
            ref_env: PeakHold::new(0.02, 0.01, sample_rate),
            background: 0.0,
            bg_att: coef(0.012, sample_rate),
            bg_rel: coef(0.008, sample_rate),
            memory: 0.0,
            mem_rel: coef(0.7, sample_rate),
            rise: 1.0,
            floor: 0.0,
            bleed_k: 0.0,
            measure: 1,
            blind: 1,
            lookback: ((ONSET_LOOKBACK_MS * 0.001 * sample_rate) as usize).clamp(1, HISTORY - 1),
            state: State::Idle,
            blind_until: 0,
            history: [0.0; HISTORY],
            n: 0,
        };
        d.set_measure_ms(measure_ms);
        d.set(DetectorSettings::default());
        d
    }

    pub fn set_measure_ms(&mut self, ms: f32) {
        self.measure = ((ms * 0.001 * self.sample_rate) as u64).max(1);
    }

    pub fn settings(&self) -> DetectorSettings {
        self.settings
    }

    pub fn set(&mut self, s: DetectorSettings) {
        if s.low_cut_hz != self.settings.low_cut_hz || s.high_cut_hz != self.settings.high_cut_hz || self.n == 0 {
            self.track.set(s.low_cut_hz, s.high_cut_hz, self.sample_rate);
            self.bleed.set(s.low_cut_hz, s.high_cut_hz, self.sample_rate);
        }
        let sens = s.sensitivity.clamp(0.0, 100.0);
        // Rise above the level before: 15.5 dB at 0, 8.5 dB at 50, 1.5 dB at 100
        self.rise = gain(1.5 + 14.0 * (1.0 - sens / 100.0));
        // How far below the recent hits a hit may be: 6 dB at 0, 27 dB at 50, 48 dB at 100
        self.floor = gain(-(6.0 + 0.42 * sens));
        let sup = s.suppression.clamp(0.0, 100.0) / 100.0;
        self.bleed_k = 6.0 * sup * sup;
        self.blind = ((s.retrigger_ms.max(1.0) * 0.001 * self.sample_rate) as u64).max(1);
        self.settings = s;
    }

    /// Starts over, sample time included (hit onsets count from 0 again, like the caller's).
    pub fn reset(&mut self) {
        self.n = 0;
        self.track.reset();
        self.bleed.reset();
        self.env.value = 0.0;
        self.ref_env.value = 0.0;
        self.background = 0.0;
        self.memory = 0.0;
        self.state = State::Idle;
        self.blind_until = 0;
        self.history = [0.0; HISTORY];
    }

    /// The number of samples processed so far (the next sample's time).
    pub fn now(&self) -> u64 {
        self.n
    }

    /// Whether a reference is being used (Suppression above 0).
    pub fn suppressing(&self) -> bool {
        self.bleed_k > 0.0
    }

    /// Processes one sample of the track (`x`) and of the bleed reference (`reference`, 0 when
    /// there is none). Returns a hit when one is confirmed.
    #[inline]
    pub fn process(&mut self, x: f32, reference: f32) -> (Option<Hit>, Frame) {
        let n = self.n;
        self.n += 1;
        let env = self.env.next(self.track.process(x).abs());
        let s = if self.bleed_k > 0.0 {
            let r = self.ref_env.next(self.bleed.process(reference).abs());
            (env - self.bleed_k * r).max(0.0)
        } else {
            env
        };
        self.history[(n as usize) % HISTORY] = env;
        self.memory *= self.mem_rel;

        let mut hit = None;
        let mut frame = Frame { level: env, suppressed: s, hit: false, blind: n < self.blind_until };
        match self.state {
            State::Measuring { onset, until, peak } => {
                let peak = peak.max(s);
                frame.blind = true;
                if n + 1 >= until {
                    self.state = State::Idle;
                    self.memory = self.memory.max(peak);
                    let velocity = ((db(peak) + VELOCITY_RANGE_DB) / VELOCITY_RANGE_DB).clamp(1.0 / 127.0, 1.0);
                    hit = Some(Hit { onset, velocity, peak });
                    frame.hit = true;
                    // While blind the background follows the hit's own decay
                    self.background = peak;
                } else {
                    self.state = State::Measuring { onset, until, peak };
                }
            }
            State::Idle => {
                let ready = n >= self.blind_until;
                if ready && s > self.settings.detail.max(FLOOR) && s > self.rise * self.background && s > self.floor * self.memory {
                    let onset = self.find_onset(n);
                    self.blind_until = onset + self.blind;
                    self.state = State::Measuring { onset, until: onset + self.measure, peak: s };
                    frame.blind = true;
                    if n + 1 >= onset + self.measure {
                        // The window is already over (a very short one): report now
                        self.state = State::Idle;
                        self.memory = self.memory.max(s);
                        let velocity = ((db(s) + VELOCITY_RANGE_DB) / VELOCITY_RANGE_DB).clamp(1.0 / 127.0, 1.0);
                        hit = Some(Hit { onset, velocity, peak: s });
                        frame.hit = true;
                        self.background = s;
                    }
                }
            }
        }
        if !matches!(self.state, State::Measuring { .. }) && !frame.hit {
            let c = if s > self.background { self.bg_att } else { self.bg_rel };
            self.background = s + c * (self.background - s);
        }
        (hit, frame)
    }

    /// The onset of a hit whose envelope crossed the threshold at `n`: the earliest sample, at
    /// most the lookback before, from which the envelope rose without pause above a quarter of
    /// its level at `n`.
    fn find_onset(&self, n: u64) -> u64 {
        let level = self.history[(n as usize) % HISTORY];
        let limit = (self.lookback as u64).min(n);
        let mut onset = n;
        for back in 1..=limit {
            let i = n - back;
            let v = self.history[(i as usize) % HISTORY];
            if v < 0.25 * level || v > self.history[((i + 1) as usize) % HISTORY] + 1e-9 {
                break;
            }
            onset = i;
        }
        onset
    }
}

/// A transient-driven gate: [`Gate::open`] on each hit; it rises over Attack, stays open for
/// Hold and closes over Release.
#[derive(Debug, Clone)]
pub struct Gate {
    sample_rate: f32,
    attack_step: f32,
    hold: u32,
    release: f32,
    gain: f32,
    phase: GatePhase,
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum GatePhase {
    Closed,
    Opening,
    Holding(u32),
    Releasing,
}

impl Gate {
    pub fn new(sample_rate: f32) -> Self {
        let mut g = Self { sample_rate, attack_step: 1.0, hold: 0, release: 0.0, gain: 0.0, phase: GatePhase::Closed };
        g.set(0.1, 50.0, 100.0);
        g
    }

    /// Attack, Hold and Release in milliseconds. Release falls 80 dB in its time.
    pub fn set(&mut self, attack_ms: f32, hold_ms: f32, release_ms: f32) {
        self.attack_step = 1.0 / (attack_ms.max(0.01) * 0.001 * self.sample_rate).max(1.0);
        self.hold = (hold_ms.max(0.0) * 0.001 * self.sample_rate) as u32;
        let n = (release_ms.max(0.1) * 0.001 * self.sample_rate).max(1.0);
        self.release = (gain(-80.0).ln() / n).exp();
    }

    pub fn reset(&mut self) {
        self.gain = 0.0;
        self.phase = GatePhase::Closed;
    }

    pub fn open(&mut self) {
        self.phase = GatePhase::Opening;
    }

    pub fn is_closed(&self) -> bool {
        self.phase == GatePhase::Closed
    }

    #[inline]
    pub fn next(&mut self) -> f32 {
        match self.phase {
            GatePhase::Closed => {}
            GatePhase::Opening => {
                self.gain += self.attack_step;
                if self.gain >= 1.0 {
                    self.gain = 1.0;
                    self.phase = GatePhase::Holding(self.hold);
                }
            }
            GatePhase::Holding(left) => {
                self.phase = if left == 0 { GatePhase::Releasing } else { GatePhase::Holding(left - 1) };
            }
            GatePhase::Releasing => {
                self.gain *= self.release;
                if self.gain < 1e-4 {
                    self.gain = 0.0;
                    self.phase = GatePhase::Closed;
                }
            }
        }
        self.gain
    }
}

/// The Velocity curve: 50 is linear; above bends soft hits up (64 becomes about 80 at 75),
/// below bends them down. `v` and the result are 0..1.
pub fn velocity_curve(v: f32, knob: f32) -> f32 {
    let gamma = 2f32.powf((50.0 - knob.clamp(0.0, 100.0)) / 25.0);
    v.clamp(0.0, 1.0).powf(gamma)
}

/// The level (dB) a hit of velocity `v` (0..1) plays at, with Dynamics 0..200: 100 follows the
/// usual curve (amplitude by the square of velocity, so 64 of 127 is about -12 dB); lower
/// narrows the range (0 plays every hit at full level), higher widens it.
pub fn dynamics_db(v: f32, dynamics: f32) -> f32 {
    40.0 * v.max(1.0 / 127.0).log10() * dynamics.clamp(0.0, 200.0) / 100.0
}

/// The built-in drums, synthesized at load time.
pub mod synth {
    use std::f32::consts::TAU;

    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub enum Drum {
        KickPunch,
        KickRound,
        KickTight,
        KickSub,
        SnareCrack,
        SnareFat,
        SnareTight,
        Rimshot,
        Clap,
        TomHigh,
        TomMid,
        TomFloor,
    }

    impl Drum {
        pub const ALL: [Drum; 12] = [
            Drum::KickPunch,
            Drum::KickRound,
            Drum::KickTight,
            Drum::KickSub,
            Drum::SnareCrack,
            Drum::SnareFat,
            Drum::SnareTight,
            Drum::Rimshot,
            Drum::Clap,
            Drum::TomHigh,
            Drum::TomMid,
            Drum::TomFloor,
        ];

        pub fn name(self) -> &'static str {
            match self {
                Drum::KickPunch => "Kick Punch",
                Drum::KickRound => "Kick Round",
                Drum::KickTight => "Kick Tight",
                Drum::KickSub => "Kick Sub",
                Drum::SnareCrack => "Snare Crack",
                Drum::SnareFat => "Snare Fat",
                Drum::SnareTight => "Snare Tight",
                Drum::Rimshot => "Rimshot",
                Drum::Clap => "Clap",
                Drum::TomHigh => "Tom High",
                Drum::TomMid => "Tom Mid",
                Drum::TomFloor => "Tom Floor",
            }
        }

        /// A stable id for saving (never change one).
        pub fn id(self) -> &'static str {
            match self {
                Drum::KickPunch => "kick-punch",
                Drum::KickRound => "kick-round",
                Drum::KickTight => "kick-tight",
                Drum::KickSub => "kick-sub",
                Drum::SnareCrack => "snare-crack",
                Drum::SnareFat => "snare-fat",
                Drum::SnareTight => "snare-tight",
                Drum::Rimshot => "rimshot",
                Drum::Clap => "clap",
                Drum::TomHigh => "tom-high",
                Drum::TomMid => "tom-mid",
                Drum::TomFloor => "tom-floor",
            }
        }

        pub fn from_id(id: &str) -> Option<Drum> {
            Drum::ALL.into_iter().find(|d| d.id() == id)
        }

        /// The group it's listed under.
        pub fn group(self) -> &'static str {
            match self {
                Drum::KickPunch | Drum::KickRound | Drum::KickTight | Drum::KickSub => "Kicks",
                Drum::SnareCrack | Drum::SnareFat | Drum::SnareTight | Drum::Rimshot | Drum::Clap => "Snares",
                _ => "Toms",
            }
        }
    }

    /// Velocity layers and round robins of each built-in drum.
    pub const LAYERS: usize = 6;
    pub const ROUND_ROBINS: usize = 3;

    struct Noise(u32);

    impl Noise {
        fn next(&mut self) -> f32 {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 17;
            self.0 ^= self.0 << 5;
            (self.0 as f32 / u32::MAX as f32) * 2.0 - 1.0
        }
    }

    /// A one-pole low pass and the difference (high pass) at once.
    #[derive(Default)]
    struct OnePole {
        z: f32,
    }

    impl OnePole {
        fn low(&mut self, x: f32, c: f32) -> f32 {
            self.z += c * (x - self.z);
            self.z
        }
    }

    fn lp_coef(freq: f32, sr: f32) -> f32 {
        1.0 - (-TAU * freq / sr).exp()
    }

    /// Renders one hit (mono). `level` 0..1 is the layer (soft to hard: harder hits are brighter,
    /// with more attack and a wider pitch sweep), `variant` picks a slightly different take (round
    /// robin). The result is normalized to a peak of about 0.9 times the layer's natural level.
    pub fn render(drum: Drum, level: f32, variant: u32, sample_rate: f32) -> Vec<f32> {
        let sr = sample_rate;
        let level = level.clamp(0.0, 1.0);
        let mut noise = Noise(0x9E37_79B9 ^ (variant.wrapping_mul(0x85EB_CA6B)) ^ ((level * 1000.0) as u32).wrapping_mul(0xC2B2_AE35) ^ (drum as u32 + 1).wrapping_mul(0x27D4_EB2F));
        let detune = 1.0 + 0.012 * (variant as f32 - 1.0);
        let len_s = match drum {
            Drum::KickSub => 1.1,
            Drum::KickPunch | Drum::KickRound => 0.7,
            Drum::KickTight => 0.45,
            Drum::TomFloor => 1.2,
            Drum::TomMid => 0.9,
            Drum::TomHigh => 0.75,
            Drum::Clap => 0.5,
            _ => 0.6,
        };
        let n = (len_s * sr) as usize;
        let mut out = vec![0.0f32; n];
        let hard = 0.35 + 0.65 * level;
        match drum {
            Drum::KickPunch | Drum::KickRound | Drum::KickTight | Drum::KickSub => {
                // (start Hz, end Hz, sweep time, body decay, click amount, drive)
                let (f0, f1, ts, decay, click, drive) = match drum {
                    Drum::KickPunch => (180.0, 52.0, 0.035, 0.32, 0.5, 2.2),
                    Drum::KickRound => (120.0, 48.0, 0.06, 0.42, 0.18, 1.3),
                    Drum::KickTight => (230.0, 62.0, 0.02, 0.16, 0.7, 2.6),
                    _ => (90.0, 38.0, 0.09, 0.75, 0.1, 1.6),
                };
                let f1 = f1 * detune;
                let sweep = f0 * (0.6 + 0.4 * hard) * detune;
                let mut phase = 0.0f32;
                let mut lp = OnePole::default();
                let mut lp2 = OnePole::default();
                let click_c = lp_coef(3000.0 + 5000.0 * level, sr);
                for (i, y) in out.iter_mut().enumerate() {
                    let t = i as f32 / sr;
                    let f = f1 + (sweep - f1) * (-t / ts).exp();
                    phase += TAU * f / sr;
                    let body = phase.sin() * (-t / decay).exp() * (t * sr / 24.0).min(1.0);
                    let burst = noise.next() * (-t / 0.0025).exp();
                    let c = lp.low(burst, click_c);
                    let c = c - lp2.low(c, lp_coef(400.0, sr));
                    let x = body + click * hard * 3.0 * c;
                    let d = drive * (0.5 + 0.5 * hard);
                    *y = (x * d).tanh() / d.tanh();
                }
            }
            Drum::TomHigh | Drum::TomMid | Drum::TomFloor => {
                let (f, decay) = match drum {
                    Drum::TomHigh => (196.0, 0.32),
                    Drum::TomMid => (146.0, 0.42),
                    _ => (98.0, 0.6),
                };
                let f = f * detune;
                let modes = [(1.0, 1.0, 1.0), (1.59, 0.35, 0.55), (2.14, 0.18, 0.35), (2.65, 0.1, 0.25)];
                let mut phases = [0.0f32; 4];
                let mut lp = OnePole::default();
                let mut hp = OnePole::default();
                let nc = lp_coef(1500.0 + 4000.0 * level, sr);
                for (i, y) in out.iter_mut().enumerate() {
                    let t = i as f32 / sr;
                    // The pitch drops a little as the head settles
                    let bend = 1.0 + 0.18 * hard * (-t / 0.05).exp();
                    let mut x = 0.0;
                    for (k, (ratio, amp, dk)) in modes.iter().enumerate() {
                        phases[k] += TAU * f * ratio * bend / sr;
                        x += phases[k].sin() * amp * (1.0 + level * (k as f32) * 0.3) * (-t / (decay * dk)).exp();
                    }
                    let nz = lp.low(noise.next(), nc);
                    let nz = nz - hp.low(nz, lp_coef(300.0, sr));
                    x += 1.2 * hard * nz * (-t / 0.02).exp();
                    *y = (x * (0.8 + hard) * 0.6).tanh() * (t * sr / 16.0).min(1.0);
                }
            }
            Drum::Clap => {
                let mut lp = OnePole::default();
                let mut hp = OnePole::default();
                let c = lp_coef(2400.0 + 1800.0 * level, sr);
                let offsets = [0.0, 0.009, 0.019, 0.031];
                for (i, y) in out.iter_mut().enumerate() {
                    let t = i as f32 / sr;
                    let mut e = 0.0f32;
                    for (k, o) in offsets.iter().enumerate() {
                        if t >= *o {
                            let dt = t - o;
                            e += if k + 1 == offsets.len() { (-dt / (0.09 + 0.05 * level)).exp() } else { (-dt / 0.006).exp() * 0.9 };
                        }
                    }
                    let nz = lp.low(noise.next(), c);
                    let nz = nz - hp.low(nz, lp_coef(700.0, sr));
                    *y = 3.0 * nz * e.min(1.2);
                }
            }
            _ => {
                // Snares and the rimshot: two shell modes, a stick transient and the wires (noise)
                let (f, shell_decay, wires, wire_decay, crack, ring) = match drum {
                    Drum::SnareCrack => (205.0, 0.09, 0.9, 0.17, 0.9, 0.0),
                    Drum::SnareFat => (168.0, 0.14, 0.75, 0.24, 0.5, 0.0),
                    Drum::SnareTight => (250.0, 0.06, 0.8, 0.11, 1.0, 0.0),
                    _ => (230.0, 0.07, 0.45, 0.12, 1.2, 1.0),
                };
                let f = f * detune;
                let mut p1 = 0.0f32;
                let mut p2 = 0.0f32;
                let mut p3 = 0.0f32;
                let mut lp = OnePole::default();
                let mut hp = OnePole::default();
                let mut clp = OnePole::default();
                let wc = lp_coef(5000.0 + 5000.0 * level, sr);
                for (i, y) in out.iter_mut().enumerate() {
                    let t = i as f32 / sr;
                    let bend = 1.0 + 0.25 * hard * (-t / 0.01).exp();
                    p1 += TAU * f * bend / sr;
                    p2 += TAU * f * 1.71 * bend / sr;
                    p3 += TAU * 1720.0 * detune / sr;
                    let shell = (p1.sin() + 0.55 * p2.sin()) * (-t / shell_decay).exp();
                    let nz = lp.low(noise.next(), wc);
                    let nz = nz - hp.low(nz, lp_coef(900.0 - 300.0 * level, sr));
                    let w = 2.4 * wires * (0.6 + 0.6 * level) * nz * (-t / wire_decay).exp() * (t * sr / 40.0).min(1.0);
                    let stick = crack * hard * clp.low(noise.next(), lp_coef(9000.0, sr)) * (-t / 0.0015).exp() * 2.5;
                    let rim = ring * hard * p3.sin() * (-t / 0.03).exp() * 0.6;
                    *y = ((shell * (0.7 + 0.3 * hard) + w + stick + rim) * 0.9).tanh();
                }
            }
        }
        // Natural level: harder layers are louder (about 18 dB from softest to hardest)
        let peak = out.iter().fold(0.0f32, |m, x| m.max(x.abs())).max(1e-9);
        let target = 0.9 * super::gain(-18.0 * (1.0 - level));
        // A short fade at the end
        let fade = (0.01 * sr) as usize;
        let len = out.len();
        for (i, y) in out.iter_mut().enumerate() {
            *y *= target / peak;
            if i + fade > len {
                *y *= (len - i) as f32 / fade as f32;
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SR: f32 = 48_000.0;

    /// A decaying drum-like hit (a damped 180 Hz tone with a sharp start) at `at` seconds.
    fn add_hit(buf: &mut [f32], at: f32, amp: f32, freq: f32) {
        let start = (at * SR) as usize;
        for (i, y) in buf[start..].iter_mut().enumerate() {
            let t = i as f32 / SR;
            *y += amp * (std::f32::consts::TAU * freq * t).sin() * (-t / 0.06).exp();
        }
    }

    fn detect(x: &[f32], r: &[f32], s: DetectorSettings) -> Vec<Hit> {
        let mut d = Detector::new(SR, MEASURE_MS[2]);
        d.set(s);
        x.iter().zip(r.iter().chain(std::iter::repeat(&0.0))).filter_map(|(a, b)| d.process(*a, *b).0).collect()
    }

    #[test]
    fn finds_each_hit_once_with_its_onset() {
        let mut x = vec![0.0f32; (2.0 * SR) as usize];
        let times = [0.1f32, 0.45, 0.8, 1.2, 1.6];
        for t in times {
            add_hit(&mut x, t, 0.7, 180.0);
        }
        let hits = detect(&x, &[], DetectorSettings::default());
        assert_eq!(hits.len(), times.len(), "{hits:?}");
        for (h, t) in hits.iter().zip(times) {
            let err = h.onset as f32 / SR - t;
            assert!((-0.0002..0.0003).contains(&err), "onset off by {} ms", err * 1000.0);
        }
    }

    #[test]
    fn velocity_follows_level() {
        let mut x = vec![0.0f32; (2.0 * SR) as usize];
        for (i, a) in [0.05f32, 0.2, 0.8].iter().enumerate() {
            add_hit(&mut x, 0.2 + 0.5 * i as f32, *a, 200.0);
        }
        let hits = detect(&x, &[], DetectorSettings { detail: 0.02, sensitivity: 90.0, ..Default::default() });
        assert_eq!(hits.len(), 3, "{hits:?}");
        assert!(hits[0].velocity < hits[1].velocity && hits[1].velocity < hits[2].velocity);
        // 12 dB steps on a 48 dB scale
        assert!((hits[2].velocity - hits[1].velocity - 0.25).abs() < 0.05, "{hits:?}");
    }

    #[test]
    fn detail_and_retrigger() {
        let mut x = vec![0.0f32; SR as usize];
        add_hit(&mut x, 0.1, 0.05, 180.0);
        add_hit(&mut x, 0.3, 0.6, 180.0);
        // A firmer stroke 15 ms after a hit (with this tone it adds about 8 dB at its peak)
        add_hit(&mut x, 0.6, 0.3, 180.0);
        add_hit(&mut x, 0.615, 0.9, 180.0);
        let hits = detect(&x, &[], DetectorSettings { detail: 0.1, retrigger_ms: 30.0, ..Default::default() });
        assert_eq!(hits.len(), 2, "quiet hit below Detail and the flam inside ReTrigger: {hits:?}");
        let hits = detect(&x, &[], DetectorSettings { detail: 0.1, retrigger_ms: 8.0, sensitivity: 70.0, ..Default::default() });
        assert_eq!(hits.len(), 3, "the flam with a short ReTrigger: {hits:?}");
    }

    #[test]
    fn decaying_ring_does_not_retrigger() {
        // A long ringing low tom with a slow beat in its decay
        let mut x = vec![0.0f32; SR as usize];
        let start = (0.1 * SR) as usize;
        for (i, y) in x[start..].iter_mut().enumerate() {
            let t = i as f32 / SR;
            let beat = 1.0 + 0.3 * (std::f32::consts::TAU * 7.0 * t).sin();
            *y = 0.8 * (std::f32::consts::TAU * 90.0 * t).sin() * (-t / 0.4).exp() * beat;
        }
        let hits = detect(&x, &[], DetectorSettings { detail: 0.05, retrigger_ms: 10.0, ..Default::default() });
        assert_eq!(hits.len(), 1, "{hits:?}");
    }

    #[test]
    fn sensitivity_finds_ghost_notes() {
        let mut x = vec![0.0f32; (1.5 * SR) as usize];
        add_hit(&mut x, 0.1, 0.8, 200.0);
        add_hit(&mut x, 0.35, 0.025, 200.0);
        add_hit(&mut x, 0.6, 0.8, 200.0);
        let low = detect(&x, &[], DetectorSettings { detail: 0.01, sensitivity: 20.0, ..Default::default() });
        let high = detect(&x, &[], DetectorSettings { detail: 0.01, sensitivity: 95.0, ..Default::default() });
        assert_eq!(low.len(), 2, "{low:?}");
        assert_eq!(high.len(), 3, "{high:?}");
    }

    #[test]
    fn suppression_ignores_bleed_but_keeps_hits() {
        // The snare track: snare hits at 0.2 and 0.7, and kick bleed (louder than a ghost
        // note) at 0.45, which the kick track (the reference) has at full level
        let len = SR as usize;
        let mut snare = vec![0.0f32; len];
        let mut kick = vec![0.0f32; len];
        add_hit(&mut snare, 0.2, 0.6, 220.0);
        add_hit(&mut snare, 0.7, 0.6, 220.0);
        add_hit(&mut kick, 0.45, 0.9, 70.0);
        // Bleed arrives 1 ms later and 14 dB down
        add_hit(&mut snare, 0.451, 0.18, 70.0);
        // The snare bleeds into the kick track too
        add_hit(&mut kick, 0.201, 0.12, 220.0);
        add_hit(&mut kick, 0.701, 0.12, 220.0);
        let s = DetectorSettings { detail: 0.05, ..Default::default() };
        let plain = detect(&snare, &[], s);
        assert_eq!(plain.len(), 3, "without suppression the bleed triggers: {plain:?}");
        let sup = detect(&snare, &kick, DetectorSettings { suppression: 50.0, ..s });
        assert_eq!(sup.len(), 2, "{sup:?}");
        assert!(sup.iter().all(|h| (h.onset as f32 / SR - 0.45).abs() > 0.1));
    }

    #[test]
    fn gate_opens_holds_and_closes() {
        let mut g = Gate::new(SR);
        g.set(1.0, 10.0, 20.0);
        assert_eq!(g.next(), 0.0);
        g.open();
        let mut v = Vec::new();
        for _ in 0..(0.05 * SR) as usize {
            v.push(g.next());
        }
        let ms = |t: f32| (t * 0.001 * SR) as usize;
        assert!(v[ms(0.5)] > 0.4 && v[ms(0.5)] < 0.6);
        assert_eq!(v[ms(5.0)], 1.0);
        assert!(v[ms(10.5)] > 0.99);
        assert!(v[ms(21.0)] < 0.05);
        assert!(g.is_closed());
    }

    #[test]
    fn curves() {
        assert!((velocity_curve(0.5, 50.0) - 0.5).abs() < 1e-6);
        let up = velocity_curve(64.0 / 127.0, 75.0) * 127.0;
        assert!(up > 85.0 && up < 95.0, "{up}");
        assert!(velocity_curve(64.0 / 127.0, 25.0) * 127.0 < 40.0);
        assert!((dynamics_db(64.0 / 127.0, 100.0) + 11.9).abs() < 0.2);
        assert_eq!(dynamics_db(0.2, 0.0), 0.0);
        assert!(dynamics_db(0.5, 200.0) < 2.0 * dynamics_db(0.5, 100.0) + 0.01);
    }

    #[test]
    fn built_in_drums_are_clean_and_layered() {
        for d in synth::Drum::ALL {
            let soft = synth::render(d, 0.0, 0, SR);
            let hard = synth::render(d, 1.0, 2, SR);
            for x in soft.iter().chain(hard.iter()) {
                assert!(x.is_finite() && x.abs() <= 1.0);
            }
            let peak = |v: &[f32]| v.iter().fold(0.0f32, |m, x| m.max(x.abs()));
            let ratio = db(peak(&hard)) - db(peak(&soft));
            assert!((ratio - 18.0).abs() < 0.5, "{:?} {ratio}", d);
            // They start right away (no silence before the hit)
            let first = hard.iter().position(|x| x.abs() > 0.05).unwrap();
            assert!(first < (0.004 * SR) as usize, "{d:?} starts at {first}");
            assert_eq!(synth::Drum::from_id(d.id()), Some(d));
        }
    }
}
