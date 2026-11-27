//! V-Mu 670 parameters. Parameter IDs are stored in projects and presets: never change one
//! after release.

use breakers_kit::classic::Mains;
use nice_plug::prelude::*;

#[derive(Enum, Debug, Clone, Copy, PartialEq)]
pub enum Link {
    /// Two separate compressors.
    #[name = "Left/Right"]
    LeftRight,
    /// One detector for both; the upper controls set both channels.
    Linked,
    /// Sum (upper) and difference (lower) through a matrix.
    #[name = "Lat/Vert"]
    LatVert,
}

/// The Input control's unity position.
pub const INPUT_UNITY: f32 = -14.0;

/// Threshold in dBFS for the Threshold control (0..10). Not linear, like the hardware: at 0
/// (+2 dBFS) program material passes uncompressed unless the Input drives it hard; around
/// 3-5 a mix peaking at -6 dBFS gets a few dB of gain reduction; 10 (-40 dBFS) is heavy
/// limiting.
pub fn threshold(setting: f32) -> f32 {
    2.0 - 42.0 * (setting / 10.0).clamp(0.0, 1.0).powf(0.7)
}

fn input(name: &str) -> FloatParam {
    FloatParam::new(name, INPUT_UNITY, FloatRange::Linear { min: -20.0, max: 0.0 }).with_step_size(1.0).with_unit(" dB")
}

fn thresh(name: &str) -> FloatParam {
    FloatParam::new(name, 0.0, FloatRange::Linear { min: 0.0, max: 10.0 }).with_smoother(SmoothingStyle::Linear(20.0)).with_step_size(0.1)
}

fn time_constant(name: &str) -> IntParam {
    IntParam::new(name, 1, IntRange::Linear { min: 1, max: 6 })
}

fn output(name: &str) -> FloatParam {
    FloatParam::new(name, 0.0, FloatRange::Linear { min: -18.0, max: 18.0 }).with_smoother(SmoothingStyle::Linear(20.0)).with_step_size(0.1).with_unit(" dB")
}

#[derive(Params)]
pub struct VMu670Params {
    #[id = "in_l"]
    pub input_l: FloatParam,
    #[id = "thr_l"]
    pub threshold_l: FloatParam,
    #[id = "tc_l"]
    pub time_l: IntParam,
    #[id = "out_l"]
    pub output_l: FloatParam,
    #[id = "in_r"]
    pub input_r: FloatParam,
    #[id = "thr_r"]
    pub threshold_r: FloatParam,
    #[id = "tc_r"]
    pub time_r: IntParam,
    #[id = "out_r"]
    pub output_r: FloatParam,
    #[id = "link"]
    pub link: EnumParam<Link>,
    #[id = "on"]
    pub on: BoolParam,
    #[id = "mains"]
    pub mains: EnumParam<Mains>,
    #[id = "bypass"]
    pub bypass: BoolParam,

    /// The editor window's size in this instance, saved with the project.
    #[persist = "editor-size"]
    pub window: craft_gui::window::Remembered,
}

impl Default for VMu670Params {
    fn default() -> Self {
        Self {
            window: Default::default(),
            input_l: input("Input L/Lat"),
            threshold_l: thresh("Threshold L/Lat"),
            time_l: time_constant("Time Constant L/Lat"),
            output_l: output("Output L/Lat"),
            input_r: input("Input R/Vert"),
            threshold_r: thresh("Threshold R/Vert"),
            time_r: time_constant("Time Constant R/Vert"),
            output_r: output("Output R/Vert"),
            link: EnumParam::new("Link", Link::Linked),
            on: BoolParam::new("On", true),
            mains: EnumParam::new("Mains", Mains::Hz60),
            bypass: BoolParam::new("Bypass", false),
        }
    }
}
