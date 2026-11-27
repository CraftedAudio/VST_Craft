//! Shellac parameters. Parameter IDs and enum variant names are stored in projects and presets:
//! never change one after release.

use nice_plug::prelude::*;
use nucleon_dsp::vinyl::NOISE_OFF_DB;
use std::sync::Arc;

fn gain(name: &str, min: f32, max: f32, default: f32) -> FloatParam {
    FloatParam::new(name, default, FloatRange::Linear { min, max })
        .with_smoother(SmoothingStyle::Linear(20.0))
        .with_step_size(0.1)
        .with_unit(" dB")
}

fn percent(name: &str, default: f32) -> FloatParam {
    FloatParam::new(name, default, FloatRange::Linear { min: 0.0, max: 100.0 })
        .with_smoother(SmoothingStyle::Linear(30.0))
        .with_step_size(1.0)
        .with_unit(" %")
}

/// A noise level from Off up to 0 dB.
fn noise(name: &str) -> FloatParam {
    FloatParam::new(name, NOISE_OFF_DB, FloatRange::Linear { min: NOISE_OFF_DB, max: 0.0 })
        .with_smoother(SmoothingStyle::Linear(30.0))
        .with_step_size(0.5)
        .with_value_to_string(Arc::new(|v| if v <= NOISE_OFF_DB + 0.01 { "Off".to_owned() } else { format!("{v:.1} dB") }))
        .with_string_to_value(Arc::new(|s| {
            let s = s.trim();
            if s.eq_ignore_ascii_case("off") { Some(NOISE_OFF_DB) } else { s.trim_end_matches("dB").trim().parse().ok() }
        }))
}

#[derive(Enum, Debug, Clone, Copy, PartialEq)]
pub enum Decade {
    #[name = "1930"]
    Y1930,
    #[name = "1950"]
    Y1950,
    #[name = "1960"]
    Y1960,
    #[name = "1970"]
    Y1970,
    #[name = "1980"]
    Y1980,
    #[name = "2000"]
    Y2000,
}

#[derive(Enum, Debug, Clone, Copy, PartialEq)]
pub enum Rpm {
    #[name = "33"]
    R33,
    #[name = "45"]
    R45,
    #[name = "78"]
    R78,
}

impl Rpm {
    pub fn value(self) -> f32 {
        match self {
            Rpm::R33 => 100.0 / 3.0,
            Rpm::R45 => 45.0,
            Rpm::R78 => 78.0,
        }
    }
}

#[derive(Enum, Debug, Clone, Copy, PartialEq)]
pub enum WarpModel {
    /// Warped all the way around: one slow rise and fall per rotation.
    Bowl,
    /// Two highs and two lows per rotation.
    Saddle,
    /// A single warp on one edge.
    Edge,
    /// A small, sharp dimple.
    Dimple,
    /// A wavy edge.
    Ripple,
}

#[derive(Params)]
pub struct ShellacParams {
    /// Level into the record: hotter means more wear distortion.
    #[id = "input"]
    pub input: FloatParam,
    #[id = "output"]
    pub output: FloatParam,
    /// Sums the output to mono.
    #[id = "mono"]
    pub mono: BoolParam,
    #[id = "bypass"]
    pub bypass: BoolParam,
    #[id = "decade"]
    pub decade: EnumParam<Decade>,
    #[id = "rpm"]
    pub rpm: EnumParam<Rpm>,
    #[id = "spindown"]
    pub spindown: BoolParam,
    #[id = "lofi"]
    pub lofi: BoolParam,
    #[id = "wear"]
    pub wear: FloatParam,
    #[id = "mechanical"]
    pub mechanical: FloatParam,
    #[id = "electrical"]
    pub electrical: FloatParam,
    #[id = "dust"]
    pub dust: FloatParam,
    #[id = "dust_gain"]
    pub dust_gain: FloatParam,
    #[id = "scratch"]
    pub scratch: FloatParam,
    #[id = "scratch_gain"]
    pub scratch_gain: FloatParam,
    #[id = "warp"]
    pub warp: FloatParam,
    #[id = "warp_model"]
    pub warp_model: EnumParam<WarpModel>,

    /// The editor window's size in this instance, saved with the project.
    #[persist = "editor-size"]
    pub window: craft_gui::window::Remembered,
}

impl Default for ShellacParams {
    fn default() -> Self {
        Self {
            window: Default::default(),
            input: gain("Input", -24.0, 24.0, 0.0),
            output: gain("Output", -24.0, 24.0, 0.0),
            mono: BoolParam::new("Mono", false),
            bypass: BoolParam::new("Bypass", false),
            decade: EnumParam::new("Decade", Decade::Y1970),
            rpm: EnumParam::new("RPM", Rpm::R33),
            spindown: BoolParam::new("Spindown", false),
            lofi: BoolParam::new("Lo-fi", false),
            wear: percent("Wear", 0.0),
            mechanical: noise("Mechanical"),
            electrical: noise("Electrical"),
            dust: percent("Dust", 30.0),
            dust_gain: gain("Dust Gain", -24.0, 12.0, 0.0),
            scratch: percent("Scratch", 0.0),
            scratch_gain: gain("Scratch Gain", -24.0, 12.0, 0.0),
            warp: percent("Warp", 0.0),
            warp_model: EnumParam::new("Warp Model", WarpModel::Bowl),
        }
    }
}
