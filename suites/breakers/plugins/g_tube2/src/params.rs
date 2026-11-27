//! G-Tube2 parameters. Parameter IDs and enum variant names are stored in projects and presets:
//! never change one after release.

use breakers_dsp::tubes::{OUT_RANGE_DB, SENSITIVITY_RANGE_DB, TONE_RANGE_DB};
use nice_plug::prelude::*;
use std::sync::Arc;

fn gain(name: &str, range: f32) -> FloatParam {
    FloatParam::new(name, 0.0, FloatRange::Linear { min: -range, max: range })
        .with_smoother(SmoothingStyle::Linear(20.0))
        .with_step_size(0.1)
        .with_value_to_string(Arc::new(|v| if v.abs() < 0.05 { "0.0 dB".to_owned() } else { format!("{v:+.1} dB") }))
        .with_string_to_value(Arc::new(|s| s.trim().trim_end_matches("dB").trim().trim_start_matches('+').parse().ok()))
}

/// A 0..10 saturation knob.
fn amount(name: &str, default: f32) -> FloatParam {
    FloatParam::new(name, default, FloatRange::Linear { min: 0.0, max: 10.0 })
        .with_smoother(SmoothingStyle::Linear(30.0))
        .with_step_size(0.01)
        .with_value_to_string(Arc::new(|v| format!("{v:.1}")))
}

/// The Beast stage's tube.
#[derive(Enum, Debug, Clone, Copy, PartialEq)]
pub enum TubeType {
    #[name = "Type A"]
    A,
    #[name = "Type B"]
    B,
}

/// Oversampling of the tube engine.
#[derive(Enum, Debug, Clone, Copy, PartialEq)]
pub enum UpSample {
    Off,
    #[name = "2x"]
    X2,
    #[name = "4x"]
    X4,
    #[name = "8x"]
    X8,
}

impl UpSample {
    /// The number of 2x stages.
    pub fn stages(self) -> usize {
        self as usize
    }
}

#[derive(Params)]
pub struct GTube2Params {
    /// Level into the tubes, compensated at the output.
    #[id = "sensitivity"]
    pub sensitivity: FloatParam,
    /// Even-harmonic stage, 0..10.
    #[id = "beauty"]
    pub beauty: FloatParam,
    /// Odd-harmonic stage, 0..10.
    #[id = "beast"]
    pub beast: FloatParam,
    #[id = "tube_type"]
    pub tube_type: EnumParam<TubeType>,
    /// Bass kept out of the tubes, 0..100.
    #[id = "bass_relief"]
    pub bass_relief: FloatParam,
    #[id = "transformer"]
    pub transformer: BoolParam,
    #[id = "tone_pre"]
    pub tone_pre: FloatParam,
    #[id = "tone_post"]
    pub tone_post: FloatParam,
    /// Wet share, 0..100 %.
    #[id = "mix"]
    pub mix: FloatParam,
    #[id = "out"]
    pub out: FloatParam,
    #[id = "upsample"]
    pub upsample: EnumParam<UpSample>,
    #[id = "bypass"]
    pub bypass: BoolParam,

    /// The editor window's size in this instance, saved with the project.
    #[persist = "editor-size"]
    pub window: craft_gui::window::Remembered,
}

impl Default for GTube2Params {
    fn default() -> Self {
        Self {
            window: Default::default(),
            sensitivity: gain("Sensitivity", SENSITIVITY_RANGE_DB),
            beauty: amount("Beauty", 3.0),
            beast: amount("Beast", 1.0),
            tube_type: EnumParam::new("Tube Type", TubeType::A),
            bass_relief: FloatParam::new("Bass Relief", 0.0, FloatRange::Linear { min: 0.0, max: 100.0 })
                .with_smoother(SmoothingStyle::Linear(30.0))
                .with_step_size(0.1)
                .with_value_to_string(Arc::new(|v| format!("{v:.0}"))),
            transformer: BoolParam::new("Transformer", true).with_value_to_string(Arc::new(|v| if v { "On" } else { "Off" }.to_owned())),
            tone_pre: gain("Tone Pre", TONE_RANGE_DB),
            tone_post: gain("Tone Post", TONE_RANGE_DB),
            mix: FloatParam::new("Mix", 100.0, FloatRange::Linear { min: 0.0, max: 100.0 })
                .with_smoother(SmoothingStyle::Linear(20.0))
                .with_step_size(0.1)
                .with_unit(" %"),
            out: gain("Out", OUT_RANGE_DB),
            upsample: EnumParam::new("UpSample", UpSample::X2),
            bypass: BoolParam::new("Bypass", false),
        }
    }
}
