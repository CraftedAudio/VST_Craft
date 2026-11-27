//! A vocal gain rider: automatic fader riding that keeps a vocal at a target level, the way an
//! engineer rides the fader, without compressing it.
//!
//! The vocal detector measures the vocal's level (RMS over a window set by Attack, above a rumble
//! filter) and compares it with one fixed threshold: Vocal Sensitivity, relative to the target
//! (and, in Live mode, never below the Spill level). It doesn't try to tell singing from speech:
//! above the threshold the vocal is active and the rider moves toward the gain that puts it at
//! the target; below it (breaths, dead air, bleed) the rider slowly returns to the idle position.
//! The music side chain offsets the target by how much the instrumental has risen above its
//! recent level, scaled by Music Sensitivity (dB for dB at 0).
//!
//! Zero latency: the rider reacts to what has already happened, like a hand on a fader.

use crate::coef;
use craft_dsp::filter::Svf;

pub const TARGET_MIN: f32 = -42.0;
pub const TARGET_MAX: f32 = 0.0;
pub const SPILL_MIN: f32 = -48.0;
pub const SPILL_MAX: f32 = -12.0;
/// Vocal and Music Sensitivity span plus and minus this (dB).
pub const SENS_MAX: f32 = 12.0;
/// The rider moves within plus and minus this (dB).
pub const RIDE_MAX: f32 = 12.0;
/// The smallest gap between Range Min and Range Max (dB).
pub const RANGE_MIN_GAP: f32 = 1.0;

/// Decisions are made once per this many samples; the gain is ramped in between.
const BLOCK: usize = 16;
/// The vocal detector ignores rumble and handling noise below this.
const VOCAL_HP_HZ: f32 = 120.0;
/// At Vocal Sensitivity 0 a signal must be within this many dB of the target to count as vocal.
const VOCAL_WINDOW_DB: f32 = 18.0;
/// The slow glide to the idle position.
const IDLE_MS: f32 = 450.0;
/// The music detector's window (long enough to ride over single beats) and the glide of the
/// target lift it causes.
const MUSIC_MS: f32 = 400.0;
const LIFT_MS: f32 = 600.0;
/// Music quieter than this is silence: it neither lifts the target nor moves the reference.
const MUSIC_SILENT_DB: f32 = -60.0;
/// The music's reference level follows quieter passages over a few seconds and louder ones only
/// very slowly (dB per second), so a louder section keeps its lift.
const REF_FALL_MS: f32 = 3000.0;
const REF_RISE: f32 = 0.1;
/// When music starts (or returns from silence) the reference follows it outright for this long
/// (seconds), so the music's entrance isn't mistaken for a rise.
const MUSIC_SETTLE: f32 = 1.5;
const MUSIC_LIFT_MAX: f32 = 12.0;
/// The music activity light is fully lit at this much lift.
const LIFT_FULL_DB: f32 = 6.0;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RiderSettings {
    /// The vocal level (dBFS RMS) the rider aims for.
    pub target_db: f32,
    /// Positive values count quieter signals as vocal.
    pub vocal_sens_db: f32,
    /// How much the target follows rises in the music: none at -12, dB for dB at 0, twice at +12.
    pub music_sens_db: f32,
    /// Fast or Slow attack: the detector window and the rider's speed.
    pub fast: bool,
    /// Live mode: signals below the Spill level never count as vocal.
    pub live: bool,
    pub spill_db: f32,
    pub range_min_db: f32,
    pub range_max_db: f32,
    /// Where the rider rests when nobody is singing.
    pub idle_db: f32,
}

impl Default for RiderSettings {
    fn default() -> Self {
        Self { target_db: -21.0, vocal_sens_db: 0.0, music_sens_db: 0.0, fast: false, live: false, spill_db: SPILL_MIN, range_min_db: -6.0, range_max_db: 6.0, idle_db: 0.0 }
    }
}

impl RiderSettings {
    /// The range (with at least [`RANGE_MIN_GAP`] between its ends) and the idle position,
    /// kept inside it.
    pub fn bounds(&self) -> (f32, f32, f32) {
        let lo = self.range_min_db.clamp(-RIDE_MAX, RIDE_MAX - RANGE_MIN_GAP);
        let hi = self.range_max_db.clamp(lo + RANGE_MIN_GAP, RIDE_MAX);
        (lo, hi, self.idle_db.clamp(lo, hi))
    }

    /// The level (dBFS RMS) a signal must exceed to count as vocal.
    pub fn vocal_threshold_db(&self) -> f32 {
        let threshold = self.target_db - VOCAL_WINDOW_DB - self.vocal_sens_db;
        if self.live {
            threshold.max(self.spill_db)
        } else {
            threshold
        }
    }

    /// dB of target lift per dB the music rises.
    pub fn music_slope(&self) -> f32 {
        ((self.music_sens_db + SENS_MAX) / SENS_MAX).max(0.0)
    }
}

/// Time constants (ms) for an attack setting.
struct Timing {
    /// The vocal detector's RMS window.
    level: f32,
    /// The rider's glide when raising and lowering the gain (lowering is quicker, so loud
    /// entries are caught sooner).
    up: f32,
    down: f32,
}

fn timing(fast: bool) -> Timing {
    if fast {
        Timing { level: 40.0, up: 90.0, down: 45.0 }
    } else {
        Timing { level: 120.0, up: 320.0, down: 160.0 }
    }
}

fn power_db(ms: f32) -> f32 {
    10.0 * (ms + 1e-12).log10()
}

/// One-pole smoothing of a value updated once per block.
fn glide(value: &mut f32, target: f32, ms: f32, block_s: f32) {
    *value += (target - *value) * (1.0 - (-block_s * 1000.0 / ms).exp());
}

pub struct Rider {
    sample_rate: f32,
    settings: RiderSettings,
    hp: Svf,
    vocal_ms: f32,
    music_ms: f32,
    level_db: f32,
    active: bool,
    /// The music's recent level (dBFS RMS), and the seconds left before it starts lagging behind.
    music_ref_db: f32,
    music_settle: f32,
    /// The rider position at the last decision, and the target lift from the music.
    gain_db: f32,
    lift_db: f32,
    /// The ramped output and its per-sample step.
    out_db: f32,
    step: f32,
    count: usize,
}

impl Rider {
    pub fn new(sample_rate: f32) -> Self {
        let mut r = Self {
            sample_rate,
            settings: RiderSettings::default(),
            hp: Svf::new(VOCAL_HP_HZ, std::f32::consts::FRAC_1_SQRT_2, sample_rate),
            vocal_ms: 0.0,
            music_ms: 0.0,
            level_db: -120.0,
            active: false,
            music_ref_db: -120.0,
            music_settle: MUSIC_SETTLE,
            gain_db: 0.0,
            lift_db: 0.0,
            out_db: 0.0,
            step: 0.0,
            count: 0,
        };
        r.reset();
        r
    }

    pub fn set(&mut self, settings: &RiderSettings) {
        self.settings = *settings;
    }

    pub fn reset(&mut self) {
        self.hp.reset();
        self.vocal_ms = 0.0;
        self.music_ms = 0.0;
        self.level_db = -120.0;
        self.active = false;
        self.music_ref_db = -120.0;
        self.music_settle = MUSIC_SETTLE;
        self.lift_db = 0.0;
        let idle = self.settings.bounds().2;
        self.gain_db = idle;
        self.out_db = idle;
        self.step = 0.0;
        self.count = 0;
    }

    /// Moves the rider to `db` at once (after a manual move or reading automation), so automatic
    /// riding carries on from there.
    pub fn set_gain(&mut self, db: f32) {
        self.gain_db = db;
        self.out_db = db;
        self.step = 0.0;
    }

    /// The vocal detector's level (dBFS RMS).
    pub fn level_db(&self) -> f32 {
        self.level_db
    }

    /// Whether the vocal is active (Ride) rather than idle.
    pub fn active(&self) -> bool {
        self.active
    }

    /// How much the music is lifting the target, 0 to 1.
    pub fn music_activity(&self) -> f32 {
        (self.lift_db / LIFT_FULL_DB).clamp(0.0, 1.0)
    }

    /// The music's lift of the target (dB).
    pub fn lift_db(&self) -> f32 {
        self.lift_db
    }

    /// Feeds one sample of the vocal (mono) and of the music side chain, if connected; returns
    /// the rider position (dB).
    #[inline]
    pub fn process(&mut self, vocal: f32, music: Option<f32>) -> f32 {
        let t = timing(self.settings.fast);
        let v = self.hp.highpass(vocal);
        self.vocal_ms += (v * v - self.vocal_ms) * coef(t.level, self.sample_rate);
        if let Some(m) = music {
            self.music_ms += (m * m - self.music_ms) * coef(MUSIC_MS, self.sample_rate);
        }
        self.count += 1;
        if self.count >= BLOCK {
            self.count = 0;
            self.decide(music.is_some());
            self.step = (self.gain_db - self.out_db) / BLOCK as f32;
        }
        self.out_db += self.step;
        self.out_db
    }

    fn decide(&mut self, music: bool) {
        let s = self.settings;
        let t = timing(s.fast);
        let dt = BLOCK as f32 / self.sample_rate;
        let (lo, hi, idle) = s.bounds();
        let level = power_db(self.vocal_ms);
        self.level_db = level;

        // Vocal activity: one fixed threshold
        self.active = level > s.vocal_threshold_db();

        // Music that rises above its recent level lifts the target
        let mut lift = 0.0;
        let music_db = power_db(self.music_ms);
        if music && music_db > MUSIC_SILENT_DB {
            if self.music_settle > 0.0 {
                self.music_settle -= dt;
                self.music_ref_db = music_db;
            } else if music_db < self.music_ref_db {
                glide(&mut self.music_ref_db, music_db, REF_FALL_MS, dt);
            } else {
                self.music_ref_db = (self.music_ref_db + REF_RISE * dt).min(music_db);
            }
            lift = (s.music_slope() * (music_db - self.music_ref_db)).clamp(0.0, MUSIC_LIFT_MAX);
        } else {
            self.music_settle = MUSIC_SETTLE;
        }
        glide(&mut self.lift_db, lift, LIFT_MS, dt);

        if self.active {
            // Chase the gain that puts the vocal on the target
            let want = (s.target_db + self.lift_db - level).clamp(lo, hi);
            let ms = if want < self.gain_db { t.down } else { t.up };
            glide(&mut self.gain_db, want, ms, dt);
        } else {
            glide(&mut self.gain_db, idle, IDLE_MS, dt);
        }
        self.gain_db = self.gain_db.clamp(lo, hi);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SR: f32 = 48_000.0;

    /// A 1 kHz tone at `db` dBFS RMS for `secs`, returning the last rider position.
    fn run(r: &mut Rider, db: f32, music_db: Option<f32>, secs: f32) -> f32 {
        let amp = 10f32.powf(db / 20.0) * std::f32::consts::SQRT_2;
        let music_amp = music_db.map(|m| 10f32.powf(m / 20.0) * std::f32::consts::SQRT_2);
        let mut out = 0.0;
        for n in 0..(secs * SR) as usize {
            let ph = std::f32::consts::TAU * n as f32 / SR;
            out = r.process(amp * (1000.0 * ph).sin(), music_amp.map(|a| a * (220.0 * ph).sin()));
        }
        out
    }

    fn rider(settings: RiderSettings) -> Rider {
        let mut r = Rider::new(SR);
        r.set(&settings);
        r.reset();
        r
    }

    fn wide() -> RiderSettings {
        RiderSettings { range_min_db: -12.0, range_max_db: 12.0, ..RiderSettings::default() }
    }

    #[test]
    fn brings_quiet_and_loud_vocals_to_the_target() {
        let mut r = rider(wide());
        let g = run(&mut r, -30.0, None, 3.0);
        assert!((g - 9.0).abs() < 0.5, "quiet: {g}");
        assert!(r.active());
        let g = run(&mut r, -12.0, None, 3.0);
        assert!((g + 9.0).abs() < 0.5, "loud: {g}");
    }

    #[test]
    fn stays_inside_the_range() {
        let mut r = rider(RiderSettings::default());
        assert!((run(&mut r, -36.0, None, 3.0) - 6.0).abs() < 1e-3);
        assert!((run(&mut r, -6.0, None, 3.0) + 6.0).abs() < 1e-3);
        // The ends never cross
        let s = RiderSettings { range_min_db: 8.0, range_max_db: -3.0, idle_db: -9.0, ..RiderSettings::default() };
        assert_eq!(s.bounds(), (8.0, 9.0, 8.0));
    }

    #[test]
    fn returns_to_idle_when_the_vocal_stops() {
        let mut r = rider(RiderSettings { idle_db: 2.0, ..wide() });
        run(&mut r, -30.0, None, 2.0);
        // The return is a slow glide, not a jump
        let leaving = run(&mut r, -120.0, None, 0.3);
        assert!(leaving > 5.0, "{leaving}");
        let g = run(&mut r, -120.0, None, 3.0);
        assert!(!r.active());
        assert!((g - 2.0).abs() < 0.1, "{g}");
    }

    #[test]
    fn ignores_signals_below_the_sensitivity() {
        // Threshold at sensitivity 0: target -21 - 18 = -39 dBFS
        let mut r = rider(RiderSettings { idle_db: 1.0, ..wide() });
        let g = run(&mut r, -45.0, None, 3.0);
        assert!(!r.active());
        assert!((g - 1.0).abs() < 1e-3);
    }

    #[test]
    fn sensitivity_moves_the_threshold() {
        let active = |sens: f32, db: f32| {
            let mut r = rider(RiderSettings { vocal_sens_db: sens, ..wide() });
            run(&mut r, db, None, 2.0);
            r.active()
        };
        assert!(!active(0.0, -45.0) && active(12.0, -45.0));
        assert!(active(0.0, -35.0) && !active(-12.0, -35.0));
    }

    #[test]
    fn spill_gates_in_live_mode_only() {
        let s = RiderSettings { live: true, spill_db: -30.0, ..wide() };
        let mut r = rider(s);
        run(&mut r, -36.0, None, 2.0);
        assert!(!r.active());
        let mut r = rider(RiderSettings { live: false, ..s });
        run(&mut r, -36.0, None, 2.0);
        assert!(r.active());
    }

    #[test]
    fn louder_music_lifts_the_target() {
        let mut r = rider(wide());
        let alone = run(&mut r, -26.0, None, 3.0);
        // Steady music, however loud, settles to no lift
        let steady = |sens: f32| {
            let mut r = rider(RiderSettings { music_sens_db: sens, ..wide() });
            let g = run(&mut r, -26.0, Some(-14.0), 4.0);
            (r, g)
        };
        let (mut r, g) = steady(0.0);
        assert!((g - alone).abs() < 0.1, "{alone} {g}");
        // The music jumps 3 dB: the vocal rides up about 3 dB (less the reference's slow rise)
        let g = run(&mut r, -26.0, Some(-11.0), 3.0);
        assert!((r.lift_db() - 2.7).abs() < 0.3, "{}", r.lift_db());
        assert!((g - alone - r.lift_db()).abs() < 0.2, "{alone} {g}");
        // Music Sensitivity scales it: none at -12, twice at +12
        let (mut r, _) = steady(-12.0);
        run(&mut r, -26.0, Some(-11.0), 3.0);
        assert!(r.lift_db().abs() < 0.05, "{}", r.lift_db());
        let (mut r, _) = steady(12.0);
        run(&mut r, -26.0, Some(-11.0), 3.0);
        assert!((r.lift_db() - 5.4).abs() < 0.5, "{}", r.lift_db());
        // Quieter music never lowers the vocal
        let (mut r, _) = steady(0.0);
        let g = run(&mut r, -26.0, Some(-24.0), 3.0);
        assert!(r.lift_db() < 0.05 && (g - alone).abs() < 0.1);
    }

    #[test]
    fn fast_attack_rides_sooner() {
        let reach = |fast: bool| {
            let mut r = rider(RiderSettings { fast, ..wide() });
            (1..=300).find(|k| {
                run(&mut r, -30.0, None, 0.01);
                r.out_db > 8.0 && *k > 0
            })
        };
        let (fast, slow) = (reach(true).unwrap(), reach(false).unwrap());
        assert!(fast * 2 < slow, "{fast} {slow}");
    }
}
