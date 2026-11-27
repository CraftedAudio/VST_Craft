//! Refrain's delay engine.
//!
//! Signal flow (per channel; Left/Right or Mid/Side):
//!
//! ```text
//! input -> width (input half) -> Dynamics -> Drive -> (+ feedback) -> saturation -> Lo-Fi
//!       -> Diffuse -> Age (tape) -> Pitch (in the loop) -> delay buffer
//! delay buffer -> main tap -> filters -> feedback (pan, cross, invert) -> back to the input
//!                          -> wet
//! delay buffer -> extra taps -> filters (a second bank, same settings) -> wet
//! wet -> Pitch (after the loop) -> width (output half) -> level, pan -> ducking -> mix with dry
//! ```
//!
//! Freeze stops new input and loops the buffer as it is, untouched by the loop's processing.

pub mod delay;
pub mod effects;
pub mod filters;

use delay::{DelayLine, ReadMode, Reader};
use effects::{Age, Diffuser, Ducker, Dynamics, LoFi, PitchShifter, Wobble};
use filters::{FilterBank, FilterSettings, Routing, MAX_FILTERS};

pub const MAX_DELAY_S: f32 = 12.0;
pub const MIN_DELAY_MS: f32 = 5.0;
pub const MIN_DELAY_PITCH_MS: f32 = 45.0;
/// The main tap plus 15 extra taps.
pub const TAPS: usize = 16;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TapSettings {
    pub on: bool,
    /// Fraction of the main delay time (the main tap is 1).
    pub factor: f32,
    /// Linear gain.
    pub gain: f32,
    pub pan: f32,
}

impl Default for TapSettings {
    fn default() -> Self {
        Self { on: false, factor: 1.0, gain: 1.0, pan: 0.0 }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Settings {
    /// Per channel, after sync, offset and the time pan.
    pub delay_ms: [f32; 2],
    pub read_mode: ReadMode,
    pub freeze: bool,
    /// The channel ping-pong starts in, when on.
    pub ping_pong: Option<usize>,
    /// 0..2
    pub feedback: f32,
    pub feedback_pan: f32,
    /// 0..1
    pub cross: f32,
    pub invert: [bool; 2],
    /// 0..1
    pub width: f32,
    /// Linear wet gain and its balance.
    pub wet: f32,
    pub wet_pan: f32,
    /// 0..1
    pub mix: f32,
    pub mid_side: bool,
    pub drive: f32,
    pub lofi: f32,
    pub diffuse: f32,
    pub dynamics: f32,
    pub pitch_on: bool,
    pub pitch: f32,
    pub pitch_mirror: bool,
    pub pitch_in_loop: bool,
    pub filters: [FilterSettings; MAX_FILTERS],
    pub routing: Routing,
    pub auto_mute: bool,
    pub taps: [TapSettings; TAPS],
    pub duck: f32,
    pub duck_release: f32,
    pub wow: f32,
    pub age: f32,
    /// Linear input and output gains per channel (level and balance), on the wet path.
    pub in_gain: [f32; 2],
    pub out_gain: [f32; 2],
}

impl Default for Settings {
    fn default() -> Self {
        let mut taps = [TapSettings::default(); TAPS];
        taps[0].on = true;
        Self {
            delay_ms: [375.0; 2],
            read_mode: ReadMode::Tape,
            freeze: false,
            ping_pong: None,
            feedback: 0.4,
            feedback_pan: 0.0,
            cross: 0.0,
            invert: [false; 2],
            width: 1.0,
            wet: 1.0,
            wet_pan: 0.0,
            mix: 0.3,
            mid_side: false,
            drive: 0.0,
            lofi: 0.0,
            diffuse: 0.0,
            dynamics: 0.0,
            pitch_on: false,
            pitch: 0.0,
            pitch_mirror: false,
            pitch_in_loop: true,
            filters: [FilterSettings::default(); MAX_FILTERS],
            routing: Routing::Serial,
            auto_mute: true,
            taps,
            duck: 0.0,
            duck_release: 0.25,
            wow: 0.0,
            age: 0.0,
            in_gain: [1.0; 2],
            out_gain: [1.0; 2],
        }
    }
}

/// Balance gains for a pan of -1..1 (center is unity).
#[inline]
pub fn balance(pan: f32) -> [f32; 2] {
    [(1.0 - pan).min(1.0), (1.0 + pan).min(1.0)]
}

struct Smooth {
    v: f32,
}

impl Smooth {
    #[inline]
    fn next(&mut self, target: f32, k: f32) -> f32 {
        self.v += (target - self.v) * k;
        self.v
    }
}

pub struct Engine {
    sample_rate: f32,
    lines: [DelayLine; 2],
    readers: [Reader; 2],
    filters: FilterBank,
    tap_filters: FilterBank,
    lofi: LoFi,
    diffuser: Diffuser,
    dynamics: Dynamics,
    pitch_loop: PitchShifter,
    pitch_out: PitchShifter,
    wobble: Wobble,
    age: Age,
    ducker: Ducker,
    s: Settings,
    fb: [f32; 2],
    dc: [[f32; 2]; 2],
    freeze: f32,
    smooth: [Smooth; 6],
    smooth_k: f32,
    first: bool,
    /// Peak levels for the displays: dry input, and the wet output.
    pub in_peak: f32,
    pub wet_peak: f32,
    /// The latest wet output (mono), for the analyzer.
    pub wet_out: f32,
}

impl Engine {
    pub fn new(sample_rate: f32) -> Self {
        let max = (MAX_DELAY_S * sample_rate) as usize + (0.05 * sample_rate) as usize;
        Self {
            sample_rate,
            lines: [DelayLine::new(max), DelayLine::new(max)],
            readers: [Reader::new(0.375 * sample_rate); 2],
            filters: FilterBank::new(sample_rate),
            tap_filters: FilterBank::new(sample_rate),
            lofi: LoFi::new(sample_rate),
            diffuser: Diffuser::new(sample_rate),
            dynamics: Dynamics::new(sample_rate),
            pitch_loop: PitchShifter::new(sample_rate),
            pitch_out: PitchShifter::new(sample_rate),
            wobble: Wobble::new(sample_rate),
            age: Age::new(sample_rate),
            ducker: Ducker::new(sample_rate),
            s: Settings::default(),
            fb: [0.0; 2],
            dc: [[0.0; 2]; 2],
            freeze: 0.0,
            smooth: std::array::from_fn(|_| Smooth { v: 0.0 }),
            smooth_k: 1.0 - (-1.0 / (0.004 * sample_rate)).exp(),
            first: true,
            in_peak: 0.0,
            wet_peak: 0.0,
            wet_out: 0.0,
        }
    }

    pub fn reset(&mut self) {
        for l in &mut self.lines {
            l.reset();
        }
        self.filters.reset();
        self.tap_filters.reset();
        self.lofi.reset();
        self.diffuser.reset();
        self.dynamics.reset();
        self.pitch_loop.reset();
        self.pitch_out.reset();
        self.age.reset();
        self.ducker.reset();
        self.fb = [0.0; 2];
        self.dc = [[0.0; 2]; 2];
        self.first = true;
    }

    fn min_delay(&self) -> f32 {
        if self.s.pitch_on {
            MIN_DELAY_PITCH_MS
        } else {
            MIN_DELAY_MS
        }
    }

    fn target(&self, c: usize) -> f32 {
        let ms = self.s.delay_ms[c].clamp(self.min_delay(), MAX_DELAY_S * 1000.0);
        ms * 0.001 * self.sample_rate
    }

    pub fn set(&mut self, s: &Settings) {
        self.s = *s;
        self.filters.update(&s.filters, s.routing);
        self.tap_filters.update(&s.filters, s.routing);
        self.filters.auto_mute = s.auto_mute;
        self.tap_filters.auto_mute = s.auto_mute;
        if self.first {
            self.first = false;
            for c in 0..2 {
                let t = self.target(c);
                self.readers[c].jump(t);
            }
            let targets = [s.feedback, s.wet, s.mix, if s.freeze { 1.0 } else { 0.0 }, s.drive, s.width];
            for (sm, t) in self.smooth.iter_mut().zip(targets) {
                sm.v = t;
            }
            self.freeze = if s.freeze { 1.0 } else { 0.0 };
        }
    }

    /// Processes one stereo sample (mono tracks pass the same sample twice).
    #[inline]
    pub fn process(&mut self, dry: [f32; 2]) -> [f32; 2] {
        let s = self.s;
        let sr = self.sample_rate;
        let k = self.smooth_k;
        let feedback = self.smooth[0].next(s.feedback, k);
        let wet_gain = self.smooth[1].next(s.wet, k);
        let mix = self.smooth[2].next(s.mix, k);
        let freeze_step = 1.0 / (0.02 * sr);
        self.freeze += ((if s.freeze { 1.0 } else { 0.0 }) - self.freeze).clamp(-freeze_step, freeze_step);
        let fz = self.freeze;
        let drive = self.smooth[4].next(s.drive, k);
        let width = self.smooth[5].next(s.width, k);
        let (drive_in, drive_out) = effects::drive_gains(drive);

        let dry_peak = dry[0].abs().max(dry[1].abs());
        self.in_peak = self.in_peak.max(dry_peak);

        // Input stage (in Mid/Side mode the input balance works between mid and side)
        let mut x = dry;
        if s.mid_side {
            x = [0.5 * (x[0] + x[1]), 0.5 * (x[0] - x[1])];
        }
        x = [x[0] * s.in_gain[0], x[1] * s.in_gain[1]];
        let w_in = (width * 2.0).clamp(0.0, 1.0);
        let w_out = (width * 2.0 - 1.0).clamp(0.0, 1.0);
        x = apply_width(x, w_in, s.mid_side);
        let g = self.dynamics.gain(x[0].abs().max(x[1].abs()), s.dynamics);
        x = [x[0] * g * drive_in, x[1] * g * drive_in];
        if let Some(start) = s.ping_pong {
            let m = 0.5 * (x[0] + x[1]);
            x = [0.0; 2];
            x[start.min(1)] = m;
        }

        // Read
        let comp = if s.pitch_on { self.pitch_loop.latency() } else { 0.0 };
        let wob = if s.read_mode == ReadMode::Tape { self.wobble.step(s.wow) } else { [0.0; 2] };
        let mut heads = [[(0.0, 0.0); 2]; 2];
        let mut main = [0.0; 2];
        for c in 0..2 {
            let target = self.target(c);
            heads[c] = self.readers[c].step(target, s.read_mode, sr);
            for &(d, w) in &heads[c] {
                if w > 1e-5 {
                    main[c] += w * self.lines[c].read(d + wob[c] - comp - 1.0);
                }
            }
        }
        let filtered = self.filters.process(main);

        // Feedback
        let (straight, cross) = if s.ping_pong.is_some() { (0.0, 1.0) } else { (1.0 - s.cross, s.cross) };
        let pan = s.feedback_pan.clamp(-1.0, 1.0);
        let fb_gain = [(1.0 - pan).min(1.0), (1.0 + pan).min(1.0)];
        let r = 1.0 - std::f32::consts::TAU * 5.0 / sr;
        for c in 0..2 {
            let o = 1 - c;
            let mut v = (filtered[c] * straight + filtered[o] * cross) * feedback * fb_gain[c];
            if s.invert[c] {
                v = -v;
            }
            // DC blocker
            let y = v - self.dc[c][0] + r * self.dc[c][1];
            self.dc[c] = [v, y];
            self.fb[c] = y;
        }

        // Write
        let mut w = [x[0] + self.fb[0], x[1] + self.fb[1]];
        w = [effects::loop_saturate(w[0]), effects::loop_saturate(w[1])];
        w = self.lofi.process(w, s.lofi);
        w = self.diffuser.process(w, s.diffuse);
        if s.read_mode == ReadMode::Tape {
            w = self.age.process(w, s.age);
        }
        let semis = if s.pitch_mirror { [s.pitch, -s.pitch] } else { [s.pitch, s.pitch] };
        if s.pitch_on && s.pitch_in_loop {
            w = self.pitch_loop.process(w, semis);
        }
        for c in 0..2 {
            // Frozen: the buffer loops as it is
            let v = (1.0 - fz) * w[c] + fz * main[c];
            self.lines[c].push(if v.is_finite() { v } else { 0.0 });
        }

        // Wet: the main tap and the extra taps
        let main_tap = s.taps[0];
        let mut wet = [0.0; 2];
        if main_tap.on {
            let b = balance(main_tap.pan);
            wet = [filtered[0] * main_tap.gain * b[0], filtered[1] * main_tap.gain * b[1]];
        }
        let mut taps = [0.0; 2];
        let mut any = false;
        for t in s.taps[1..].iter().filter(|t| t.on) {
            any = true;
            let b = balance(t.pan);
            for c in 0..2 {
                let mut v = 0.0;
                for &(d, wgt) in &heads[c] {
                    if wgt > 1e-5 {
                        v += wgt * self.lines[c].read(d * t.factor + wob[c] - comp - 1.0);
                    }
                }
                taps[c] += v * t.gain * b[c];
            }
        }
        if any {
            let tf = self.tap_filters.process(taps);
            wet[0] += tf[0];
            wet[1] += tf[1];
        }
        if s.pitch_on && !s.pitch_in_loop {
            wet = self.pitch_out.process(wet, semis);
        }
        wet = apply_width(wet, w_out, s.mid_side);
        // Level and balance (between mid and side in Mid/Side mode)
        let b = balance(s.wet_pan);
        let duck = self.ducker.gain(dry_peak, s.duck, s.duck_release);
        for c in 0..2 {
            wet[c] *= wet_gain * b[c] * drive_out * duck * s.out_gain[c];
        }
        if s.mid_side {
            wet = [wet[0] + wet[1], wet[0] - wet[1]];
        }
        self.wet_peak = self.wet_peak.max(wet[0].abs().max(wet[1].abs()));
        self.wet_out = 0.5 * (wet[0] + wet[1]);
        [dry[0] * (1.0 - mix) + wet[0] * mix, dry[1] * (1.0 - mix) + wet[1] * mix]
    }
}

/// Scales the side signal (`amount` 0 is mono).
#[inline]
fn apply_width(x: [f32; 2], amount: f32, mid_side: bool) -> [f32; 2] {
    if amount >= 1.0 {
        return x;
    }
    if mid_side {
        [x[0], x[1] * amount]
    } else {
        let m = 0.5 * (x[0] + x[1]);
        let sd = 0.5 * (x[0] - x[1]) * amount;
        [m + sd, m - sd]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SR: f32 = 48_000.0;

    fn impulse_response(s: Settings, seconds: f32) -> Vec<[f32; 2]> {
        let mut e = Engine::new(SR);
        e.set(&s);
        (0..(seconds * SR) as usize)
            .map(|n| {
                let x = if n == 0 { 0.5 } else { 0.0 };
                e.process([x, x])
            })
            .collect()
    }

    fn peaks(out: &[[f32; 2]], ch: usize) -> Vec<(usize, f32)> {
        let mut p = Vec::new();
        for n in 1..out.len() - 1 {
            let v = out[n][ch].abs();
            if v > 0.01 && v >= out[n - 1][ch].abs() && v > out[n + 1][ch].abs() {
                p.push((n, v));
            }
        }
        p
    }

    fn wet_only() -> Settings {
        Settings { mix: 1.0, ..Settings::default() }
    }

    #[test]
    fn echoes_arrive_on_time_and_decay_by_the_feedback() {
        let s = Settings { delay_ms: [100.0; 2], feedback: 0.5, ..wet_only() };
        let out = impulse_response(s, 0.5);
        let p = peaks(&out, 0);
        assert!(p.len() >= 3, "{p:?}");
        for (k, (n, v)) in p.iter().take(3).enumerate() {
            let expected = (k + 1) as f32 * 4800.0;
            assert!((*n as f32 - expected).abs() <= 2.0, "echo {k} at {n}");
            let level = 0.5 * 0.5f32.powi(k as i32);
            assert!((v - level).abs() < 0.02, "echo {k}: {v} vs {level}");
        }
    }

    #[test]
    fn ping_pong_alternates() {
        let s = Settings { delay_ms: [100.0; 2], feedback: 0.7, ping_pong: Some(0), ..wet_only() };
        let out = impulse_response(s, 0.45);
        let left: Vec<usize> = peaks(&out, 0).iter().map(|p| p.0 / 4800).collect();
        let right: Vec<usize> = peaks(&out, 1).iter().map(|p| p.0 / 4800).collect();
        assert_eq!(&left[..2], &[1, 3]);
        assert_eq!(&right[..2], &[2, 4]);
    }

    #[test]
    fn delay_pan_and_cross_feedback() {
        // Right channel at 200% of the time
        let s = Settings { delay_ms: [100.0, 200.0], feedback: 0.0, ..wet_only() };
        let out = impulse_response(s, 0.3);
        assert_eq!(peaks(&out, 0)[0].0 / 100, 48);
        assert_eq!(peaks(&out, 1)[0].0 / 100, 96);
    }

    #[test]
    fn freeze_loops_forever() {
        let mut e = Engine::new(SR);
        let mut s = Settings { delay_ms: [50.0; 2], feedback: 0.0, ..wet_only() };
        e.set(&s);
        for n in 0..2400 {
            let x = if n < 480 { (n as f32 * 0.05).sin() * 0.5 } else { 0.0 };
            e.process([x, x]);
        }
        s.freeze = true;
        e.set(&s);
        let mut energy_late = 0.0;
        for n in 0..(SR as usize * 3) {
            let y = e.process([0.3, 0.3]); // ignored while frozen
            if n > SR as usize * 2 {
                energy_late += y[0] * y[0];
            }
        }
        assert!(energy_late > 1.0, "{energy_late}");
    }

    #[test]
    fn high_feedback_stays_bounded() {
        let s = Settings { delay_ms: [20.0; 2], feedback: 2.0, ..wet_only() };
        let mut e = Engine::new(SR);
        e.set(&s);
        let mut peak = 0.0f32;
        for n in 0..(SR as usize * 4) {
            let x = if n < 100 { 0.8 } else { 0.0 };
            let y = e.process([x, x]);
            assert!(y[0].is_finite());
            peak = peak.max(y[0].abs());
        }
        assert!(peak < 2.0, "{peak}");
    }

    #[test]
    fn taps_add_echoes_at_their_fraction() {
        let mut s = Settings { delay_ms: [200.0; 2], feedback: 0.0, ..wet_only() };
        s.taps[1] = TapSettings { on: true, factor: 0.25, gain: 1.0, pan: 0.0 };
        let out = impulse_response(s, 0.3);
        let p: Vec<usize> = peaks(&out, 0).iter().map(|p| (p.0 as f32 / 48.0).round() as usize).collect();
        assert!(p.contains(&50) && p.contains(&200), "{p:?}");
    }

    /// `cargo test -p refrain --release -- --ignored engine_cpu --nocapture`
    #[test]
    #[ignore]
    fn engine_cpu() {
        use filters::{FilterType, Style};
        let cases: [(&str, Settings); 3] = [
            ("plain delay", Settings { delay_ms: [375.0, 500.0], feedback: 0.6, ..Settings::default() }),
            ("6 filters, 15 taps", {
                let mut s = Settings { delay_ms: [375.0, 500.0], feedback: 0.6, ..Settings::default() };
                let styles = [Style::Ladder, Style::Smooth, Style::Acid, Style::Tube, Style::Scream, Style::Clean];
                for (k, f) in s.filters.iter_mut().enumerate() {
                    *f = FilterSettings { on: true, ty: if k % 2 == 0 { FilterType::LowPass } else { FilterType::HighPass }, style: styles[k], freq: 300.0 * (k + 1) as f32, q: 2.0, slope: 24, ..Default::default() };
                }
                for (k, t) in s.taps.iter_mut().enumerate() {
                    *t = TapSettings { on: true, factor: (k as f32 + 1.0) / 17.0, gain: 0.5, pan: 0.0 };
                }
                s
            }),
            ("everything on", {
                let mut s = Settings { delay_ms: [375.0, 500.0], feedback: 0.6, drive: 0.5, lofi: 0.3, diffuse: 0.6, dynamics: 0.5, pitch_on: true, pitch: 7.0, wow: 0.5, age: 0.5, duck: 0.5, ..Settings::default() };
                for (k, f) in s.filters.iter_mut().enumerate() {
                    *f = FilterSettings { on: true, ty: FilterType::LowPass, style: Style::Ladder, freq: 400.0 * (k + 1) as f32, q: 2.0, slope: 48, ..Default::default() };
                }
                for (k, t) in s.taps.iter_mut().enumerate() {
                    *t = TapSettings { on: true, factor: (k as f32 + 1.0) / 17.0, gain: 0.5, pan: 0.0 };
                }
                s
            }),
        ];
        for (name, s) in cases {
            let mut e = Engine::new(SR);
            e.set(&s);
            let seconds = 10.0;
            let n = (SR * seconds) as usize;
            let mut x = 0x1234_5678u32;
            let start = std::time::Instant::now();
            let mut acc = 0.0f32;
            for k in 0..n {
                if k % 32 == 0 {
                    e.set(&s);
                }
                x ^= x << 13;
                x ^= x >> 17;
                x ^= x << 5;
                let v = (x as f32 / u32::MAX as f32 - 0.5) * 0.5;
                let y = e.process([v, v]);
                acc += y[0];
            }
            let pct = start.elapsed().as_secs_f64() / seconds as f64 * 100.0;
            println!("{name}: {pct:.2}% of one core ({acc:.1})");
        }
    }

    #[test]
    fn pitch_keeps_the_echo_time() {
        let s = Settings { delay_ms: [100.0; 2], feedback: 0.0, pitch_on: true, pitch: 0.0, ..wet_only() };
        let out = impulse_response(s, 0.2);
        let first = peaks(&out, 0)[0].0;
        assert!((first as f32 - 4800.0).abs() < 60.0, "{first}");
    }
}
