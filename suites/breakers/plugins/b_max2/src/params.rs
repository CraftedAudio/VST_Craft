//! B-Max2 parameters. Parameter IDs are stored in projects and presets: never change one after
//! release.

use breakers_dsp::maximizer::{Dither, Shaping};
use nice_plug::prelude::*;
use std::sync::Arc;

#[derive(Enum, Debug, Clone, Copy, PartialEq)]
pub enum Quantize {
    #[name = "24 bit"]
    B24,
    #[name = "22 bit"]
    B22,
    #[name = "20 bit"]
    B20,
    #[name = "18 bit"]
    B18,
    #[name = "16 bit"]
    B16,
}

impl Quantize {
    pub fn bits(self) -> u32 {
        match self {
            Quantize::B24 => 24,
            Quantize::B22 => 22,
            Quantize::B20 => 20,
            Quantize::B18 => 18,
            Quantize::B16 => 16,
        }
    }
}

#[derive(Enum, Debug, Clone, Copy, PartialEq)]
pub enum DitherType {
    #[name = "Type 1"]
    Type1,
    #[name = "Type 2"]
    Type2,
    Off,
}

impl DitherType {
    pub fn dsp(self) -> Dither {
        match self {
            DitherType::Type1 => Dither::Type1,
            DitherType::Type2 => Dither::Type2,
            DitherType::Off => Dither::Off,
        }
    }
}

#[derive(Enum, Debug, Clone, Copy, PartialEq)]
pub enum ShapingType {
    Moderate,
    Normal,
    Ultra,
    Off,
}

impl ShapingType {
    pub fn dsp(self) -> Shaping {
        match self {
            ShapingType::Moderate => Shaping::Moderate,
            ShapingType::Normal => Shaping::Normal,
            ShapingType::Ultra => Shaping::Ultra,
            ShapingType::Off => Shaping::Off,
        }
    }
}

fn level(name: &str, default: f32) -> FloatParam {
    FloatParam::new(name, default, FloatRange::Linear { min: -30.0, max: 0.0 })
        .with_smoother(SmoothingStyle::Linear(20.0))
        .with_step_size(0.1)
        .with_unit(" dB")
}

#[derive(Params)]
pub struct BMax2Params {
    #[id = "threshold"]
    pub threshold: FloatParam,
    #[id = "ceiling"]
    pub ceiling: FloatParam,
    #[id = "release"]
    pub release: FloatParam,
    /// Automatic release.
    #[id = "arc"]
    pub arc: BoolParam,
    #[id = "quantize"]
    pub quantize: EnumParam<Quantize>,
    #[id = "dither"]
    pub dither: EnumParam<DitherType>,
    #[id = "shaping"]
    pub shaping: EnumParam<ShapingType>,
    #[id = "bypass"]
    pub bypass: BoolParam,

    /// The editor window's size in this instance, saved with the project.
    #[persist = "editor-size"]
    pub window: craft_gui::window::Remembered,
}

impl Default for BMax2Params {
    fn default() -> Self {
        Self {
            window: Default::default(),
            threshold: level("Threshold", 0.0),
            ceiling: level("Out Ceiling", 0.0),
            release: FloatParam::new("Release", 100.0, FloatRange::Skewed { min: 0.01, max: 1000.0, factor: FloatRange::skew_factor(-2.8) })
                .with_step_size(0.01)
                .with_value_to_string(Arc::new(|v| if v < 10.0 { format!("{v:.2} ms") } else { format!("{v:.0} ms") }))
                .with_string_to_value(Arc::new(|s| {
                    let t = s.trim().to_ascii_lowercase();
                    let (num, factor) = if let Some(v) = t.strip_suffix("ms") { (v, 1.0) } else if let Some(v) = t.strip_suffix('s') { (v, 1000.0) } else { (t.as_str(), 1.0) };
                    num.trim().parse::<f32>().ok().map(|v| v * factor)
                })),
            arc: BoolParam::new("ARC", true),
            quantize: EnumParam::new("Quantize", Quantize::B24),
            dither: EnumParam::new("Dither", DitherType::Type1),
            shaping: EnumParam::new("Shaping", ShapingType::Normal),
            bypass: BoolParam::new("Bypass", false),
        }
    }
}
