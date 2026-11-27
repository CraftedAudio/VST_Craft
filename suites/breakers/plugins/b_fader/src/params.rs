//! B-Fader parameters. Parameter IDs are stored in projects and presets: never change one
//! after release.

use breakers_dsp::rider::{RiderSettings, RANGE_MIN_GAP, RIDE_MAX, SENS_MAX, SPILL_MAX, SPILL_MIN, TARGET_MAX, TARGET_MIN};
use nice_plug::prelude::*;
use std::sync::Arc;

/// Slow first, so the attack switch reads Fast at the top like the spec's.
#[derive(Enum, Debug, Clone, Copy, PartialEq)]
pub enum Attack {
    Slow,
    Fast,
}

/// What drives the Rider fader.
#[derive(Enum, Debug, Clone, Copy, PartialEq)]
pub enum AutoMode {
    /// The internal engine; nothing is sent to the host.
    Off,
    /// The internal engine, with every move sent to the host's automation lane.
    Write,
    /// The host's automation lane.
    Read,
}

fn db(name: &str, default: f32, min: f32, max: f32) -> FloatParam {
    FloatParam::new(name, default, FloatRange::Linear { min, max })
        .with_step_size(0.1)
        .with_unit(" dB")
        .with_value_to_string(Arc::new(|v| format!("{v:.1}")))
}

#[derive(Params)]
pub struct BFaderParams {
    #[id = "target"]
    pub target: FloatParam,
    /// Live mode only: signals below this never count as vocal.
    #[id = "spill"]
    pub spill: FloatParam,
    #[id = "vocal_sens"]
    pub vocal_sens: FloatParam,
    #[id = "music_sens"]
    pub music_sens: FloatParam,
    #[id = "attack"]
    pub attack: EnumParam<Attack>,
    #[id = "range_min"]
    pub range_min: FloatParam,
    #[id = "range_max"]
    pub range_max: FloatParam,
    #[id = "idle"]
    pub idle: FloatParam,
    /// The Rider fader: written by the engine in Write mode, read in Read mode, set by hand when
    /// grabbed.
    #[id = "rider"]
    pub rider: FloatParam,
    #[id = "automation"]
    pub automation: EnumParam<AutoMode>,
    #[id = "output"]
    pub output: FloatParam,
    /// Live mode: the Spill control is in use.
    #[id = "live"]
    pub live: BoolParam,
    #[id = "bypass"]
    pub bypass: BoolParam,

    /// The editor window's size in this instance, saved with the project.
    #[persist = "editor-size"]
    pub window: craft_gui::window::Remembered,
}

impl BFaderParams {
    pub fn settings(&self) -> RiderSettings {
        RiderSettings {
            target_db: self.target.value(),
            vocal_sens_db: self.vocal_sens.value(),
            music_sens_db: self.music_sens.value(),
            fast: self.attack.value() == Attack::Fast,
            live: self.live.value(),
            spill_db: self.spill.value(),
            range_min_db: self.range_min.value(),
            range_max_db: self.range_max.value(),
            idle_db: self.idle.value(),
        }
    }
}

impl Default for BFaderParams {
    fn default() -> Self {
        Self {
            window: Default::default(),
            target: db("Target", -21.0, TARGET_MIN, TARGET_MAX),
            spill: db("Spill", SPILL_MIN, SPILL_MIN, SPILL_MAX),
            vocal_sens: db("Vocal Sensitivity", 0.0, -SENS_MAX, SENS_MAX),
            music_sens: db("Music Sensitivity", 0.0, -SENS_MAX, SENS_MAX),
            attack: EnumParam::new("Attack", Attack::Slow),
            range_min: db("Range Min", -6.0, -RIDE_MAX, RIDE_MAX - RANGE_MIN_GAP),
            range_max: db("Range Max", 6.0, -RIDE_MAX + RANGE_MIN_GAP, RIDE_MAX),
            idle: db("Idle", 0.0, -RIDE_MAX, RIDE_MAX),
            rider: db("Rider", 0.0, -RIDE_MAX, RIDE_MAX).with_smoother(SmoothingStyle::Linear(20.0)),
            automation: EnumParam::new("Automation", AutoMode::Off),
            output: db("Output", 0.0, -12.0, 12.0).with_smoother(SmoothingStyle::Linear(20.0)),
            live: BoolParam::new("Live", false),
            bypass: BoolParam::new("Bypass", false),
        }
    }
}
