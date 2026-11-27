//! V-PEQ 1A parameters. Parameter IDs are stored in projects and presets: never change
//! one after release.

use breakers_kit::classic::Mains;
use nice_plug::prelude::*;

#[derive(Enum, Debug, Clone, Copy, PartialEq)]
pub enum LowFreq {
    #[name = "20"]
    Hz20,
    #[name = "30"]
    Hz30,
    #[name = "60"]
    Hz60,
    #[name = "100"]
    Hz100,
}

#[derive(Enum, Debug, Clone, Copy, PartialEq)]
pub enum HighFreq {
    #[name = "3"]
    K3,
    #[name = "4"]
    K4,
    #[name = "5"]
    K5,
    #[name = "8"]
    K8,
    #[name = "10"]
    K10,
    #[name = "12"]
    K12,
    #[name = "16"]
    K16,
}

#[derive(Enum, Debug, Clone, Copy, PartialEq)]
pub enum AttenFreq {
    #[name = "5"]
    K5,
    #[name = "10"]
    K10,
    #[name = "20"]
    K20,
}

fn amount(name: &str) -> FloatParam {
    FloatParam::new(name, 0.0, FloatRange::Linear { min: 0.0, max: 10.0 }).with_smoother(SmoothingStyle::Linear(30.0)).with_step_size(0.1)
}

#[derive(Params)]
pub struct VPEQ1AParams {
    #[id = "low_boost"]
    pub low_boost: FloatParam,
    #[id = "low_atten"]
    pub low_atten: FloatParam,
    #[id = "low_freq"]
    pub low_freq: EnumParam<LowFreq>,
    #[id = "high_boost"]
    pub high_boost: FloatParam,
    #[id = "bandwidth"]
    pub bandwidth: FloatParam,
    #[id = "high_freq"]
    pub high_freq: EnumParam<HighFreq>,
    #[id = "high_atten"]
    pub high_atten: FloatParam,
    #[id = "atten_sel"]
    pub atten_sel: EnumParam<AttenFreq>,
    #[id = "eq_in"]
    pub eq_in: BoolParam,
    #[id = "mains"]
    pub mains: EnumParam<Mains>,
    #[id = "gain"]
    pub gain: FloatParam,
    #[id = "bypass"]
    pub bypass: BoolParam,

    /// The editor window's size in this instance, saved with the project.
    #[persist = "editor-size"]
    pub window: craft_gui::window::Remembered,
}

impl Default for VPEQ1AParams {
    fn default() -> Self {
        Self {
            window: Default::default(),
            low_boost: amount("Low Boost"),
            low_atten: amount("Low Atten"),
            low_freq: EnumParam::new("Low Frequency", LowFreq::Hz30),
            high_boost: amount("High Boost"),
            bandwidth: amount("Bandwidth"),
            high_freq: EnumParam::new("High Frequency", HighFreq::K3),
            high_atten: amount("High Atten"),
            atten_sel: EnumParam::new("Atten Select", AttenFreq::K20),
            eq_in: BoolParam::new("EQ In", true),
            mains: EnumParam::new("Mains", Mains::Hz60),
            gain: FloatParam::new("Gain", 0.0, FloatRange::Linear { min: -18.0, max: 18.0 }).with_smoother(SmoothingStyle::Linear(20.0)).with_step_size(0.1).with_unit(" dB"),
            bypass: BoolParam::new("Bypass", false),
        }
    }
}
