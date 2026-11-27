//! F-Comp parameters. Parameter IDs are stored in projects and presets: never change one after
//! release.

use nice_plug::prelude::*;
use std::sync::Arc;

fn db(name: &str, min: f32, max: f32, default: f32) -> FloatParam {
    FloatParam::new(name, default, FloatRange::Linear { min, max })
        .with_smoother(SmoothingStyle::Linear(20.0))
        .with_step_size(0.1)
        .with_unit(" dB")
}

fn ms(name: &str, min: f32, max: f32, default: f32) -> FloatParam {
    FloatParam::new(name, default, FloatRange::Skewed { min, max, factor: FloatRange::skew_factor(-2.0) })
        .with_value_to_string(Arc::new(|v| if v < 10.0 { format!("{v:.1} ms") } else { format!("{v:.0} ms") }))
        .with_string_to_value(Arc::new(|s| s.trim().trim_end_matches("ms").trim().parse().ok()))
}

#[derive(Enum, Debug, Clone, Copy, PartialEq)]
pub enum Behavior {
    /// Release speeds up below 3 dB of reduction and slows down above it.
    Electro,
    /// Release slows down below 3 dB of reduction and speeds up above it.
    Opto,
}

#[derive(Enum, Debug, Clone, Copy, PartialEq)]
pub enum Character {
    /// Low harmonics that grow with the reduction.
    Warm,
    /// No added harmonics.
    Smooth,
}

#[derive(Params)]
pub struct FCompParams {
    /// 0 to -60 dBFS.
    #[id = "thresh"]
    pub threshold: FloatParam,
    /// 0.5:1 (expansion) to 50:1.
    #[id = "ratio"]
    pub ratio: FloatParam,
    #[id = "attack"]
    pub attack: FloatParam,
    #[id = "release"]
    pub release: FloatParam,
    /// Makeup gain, +/- 30 dB.
    #[id = "gain"]
    pub gain: FloatParam,
    /// Compressed signal in the output, 0 to 100 % (parallel compression below 100).
    #[id = "mix"]
    pub mix: FloatParam,
    /// Output trim after the mix, +/- 18 dB.
    #[id = "trim"]
    pub trim: FloatParam,
    /// Automatic release (off: manual).
    #[id = "arc"]
    pub arc: BoolParam,
    #[id = "behavior"]
    pub behavior: EnumParam<Behavior>,
    #[id = "character"]
    pub character: EnumParam<Character>,
    #[id = "bypass"]
    pub bypass: BoolParam,

    /// The editor window's size in this instance, saved with the project.
    #[persist = "editor-size"]
    pub window: craft_gui::window::Remembered,
}

impl Default for FCompParams {
    fn default() -> Self {
        Self {
            window: Default::default(),
            threshold: db("Threshold", -60.0, 0.0, 0.0),
            ratio: FloatParam::new("Ratio", 2.0, FloatRange::Skewed { min: 0.5, max: 50.0, factor: FloatRange::skew_factor(-2.0) })
                .with_smoother(SmoothingStyle::Logarithmic(20.0))
                .with_value_to_string(Arc::new(|v| if v < 10.0 { format!("{v:.2}:1") } else { format!("{v:.1}:1") }))
                .with_string_to_value(Arc::new(|s| s.trim().trim_end_matches(":1").trim().parse().ok())),
            attack: ms("Attack", 0.5, 5000.0, 16.0),
            release: ms("Release", 5.0, 5000.0, 160.0),
            gain: db("Gain", -30.0, 30.0, 0.0),
            mix: FloatParam::new("Mix", 100.0, FloatRange::Linear { min: 0.0, max: 100.0 })
                .with_smoother(SmoothingStyle::Linear(20.0))
                .with_step_size(0.1)
                .with_unit(" %"),
            trim: db("Trim", -18.0, 18.0, 0.0),
            arc: BoolParam::new("ARC", true),
            behavior: EnumParam::new("Behavior", Behavior::Electro),
            character: EnumParam::new("Character", Character::Warm),
            bypass: BoolParam::new("Bypass", false),
        }
    }
}
