//! C-FET 76 parameters. Parameter IDs are stored in projects and presets: never change one
//! after release.

use breakers_kit::classic::{Mains, MeterMode};
use nice_plug::prelude::*;
use std::sync::Arc;

#[derive(Enum, Debug, Clone, Copy, PartialEq)]
pub enum Ratio {
    #[name = "4:1"]
    R4,
    #[name = "8:1"]
    R8,
    #[name = "12:1"]
    R12,
    #[name = "20:1"]
    R20,
    All,
}

#[derive(Enum, Debug, Clone, Copy, PartialEq)]
pub enum Revision {
    /// The earlier silver-faced revision.
    Bluey,
    /// The later low-noise black-faced revision.
    Blacky,
}

/// Input and Output at the minimum are off.
pub const LEVEL_OFF: f32 = -60.0;
/// Gain of the input amplifier ahead of the Input control.
pub const INPUT_GAIN_DB: f32 = 30.0;
/// Gain of the output amplifier ahead of the Output control.
pub const OUTPUT_GAIN_DB: f32 = 18.0;

/// Linear gain of an Input or Output control setting plus its amplifier.
pub fn level_gain(db: f32, amp_db: f32) -> f32 {
    if db <= LEVEL_OFF + 0.05 { 0.0 } else { 10f32.powf((db + amp_db) / 20.0) }
}

fn level(name: &str, default: f32) -> FloatParam {
    FloatParam::new(name, default, FloatRange::Linear { min: LEVEL_OFF, max: 0.0 })
        .with_smoother(SmoothingStyle::Linear(20.0))
        .with_step_size(0.1)
        .with_value_to_string(Arc::new(|v| if v <= LEVEL_OFF + 0.05 { "-Inf".into() } else { format!("{v:.1} dB") }))
        .with_string_to_value(Arc::new(|s| {
            let t = s.trim().to_ascii_lowercase();
            if t.contains("inf") { Some(LEVEL_OFF) } else { craft_dsp::units::parse_db(&t).map(|v| v as f32) }
        }))
}

fn speed(name: &str, default: f32) -> FloatParam {
    FloatParam::new(name, default, FloatRange::Linear { min: 1.0, max: 7.0 }).with_step_size(0.01)
}

#[derive(Params)]
pub struct CFET76Params {
    #[id = "input"]
    pub input: FloatParam,
    #[id = "output"]
    pub output: FloatParam,
    #[id = "attack"]
    pub attack: FloatParam,
    #[id = "release"]
    pub release: FloatParam,
    #[id = "ratio"]
    pub ratio: EnumParam<Ratio>,
    #[id = "comp_off"]
    pub comp_off: BoolParam,
    #[id = "revision"]
    pub revision: EnumParam<Revision>,
    #[id = "analog"]
    pub analog: EnumParam<Mains>,
    #[id = "meter"]
    pub meter: EnumParam<MeterMode>,
    #[id = "bypass"]
    pub bypass: BoolParam,

    /// The editor window's size in this instance, saved with the project.
    #[persist = "editor-size"]
    pub window: craft_gui::window::Remembered,
}

impl Default for CFET76Params {
    fn default() -> Self {
        Self {
            window: Default::default(),
            input: level("Input", -30.0),
            output: level("Output", -18.0),
            attack: speed("Attack", 3.0),
            release: speed("Release", 4.0),
            ratio: EnumParam::new("Ratio", Ratio::R4),
            comp_off: BoolParam::new("Comp Off", false),
            revision: EnumParam::new("Revision", Revision::Blacky),
            analog: EnumParam::new("Analog", Mains::Hz60),
            meter: EnumParam::new("Meter", MeterMode::GainReduction),
            bypass: BoolParam::new("Bypass", false),
        }
    }
}
