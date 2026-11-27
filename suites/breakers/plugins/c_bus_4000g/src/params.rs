//! C-Bus 4000G parameters. Parameter IDs are stored in projects and presets: never change one
//! after release.

use breakers_dsp::buscomp::{ATTACKS_MS, RATIOS, RELEASES_S};
use nice_plug::prelude::*;

#[derive(Enum, Debug, Clone, Copy, PartialEq)]
pub enum Attack {
    #[name = "0.1 ms"]
    A01,
    #[name = "0.3 ms"]
    A03,
    #[name = "1 ms"]
    A1,
    #[name = "3 ms"]
    A3,
    #[name = "10 ms"]
    A10,
    #[name = "30 ms"]
    A30,
}

impl Attack {
    pub fn ms(self) -> f32 {
        ATTACKS_MS[self as usize]
    }

    /// The short label printed around the knob.
    pub const LABELS: [&'static str; 6] = [".1", ".3", "1", "3", "10", "30"];
}

#[derive(Enum, Debug, Clone, Copy, PartialEq)]
pub enum Release {
    #[name = "0.1 s"]
    R01,
    #[name = "0.3 s"]
    R03,
    #[name = "0.6 s"]
    R06,
    #[name = "1.2 s"]
    R12,
    Auto,
}

impl Release {
    /// None = Auto.
    pub fn seconds(self) -> Option<f32> {
        RELEASES_S.get(self as usize).copied()
    }

    pub const LABELS: [&'static str; 5] = [".1", ".3", ".6", "1.2", "A"];
}

#[derive(Enum, Debug, Clone, Copy, PartialEq)]
pub enum Ratio {
    #[name = "2:1"]
    R2,
    #[name = "4:1"]
    R4,
    #[name = "10:1"]
    R10,
}

impl Ratio {
    pub fn value(self) -> f32 {
        RATIOS[self as usize]
    }

    pub const LABELS: [&'static str; 3] = ["2", "4", "10"];
}

/// Autofade: pressing Fade starts a fade out, pressing again fades back in, a third press
/// skips straight back to unity.
#[derive(Enum, Debug, Clone, Copy, PartialEq)]
pub enum Fade {
    Off,
    #[name = "Fade Out"]
    Out,
    #[name = "Fade In"]
    In,
}

impl Fade {
    pub fn next(self) -> Self {
        match self {
            Fade::Off => Fade::Out,
            Fade::Out => Fade::In,
            Fade::In => Fade::Off,
        }
    }
}

#[derive(Params)]
pub struct CBus4000GParams {
    #[id = "threshold"]
    pub threshold: FloatParam,
    #[id = "makeup"]
    pub makeup: FloatParam,
    #[id = "attack"]
    pub attack: EnumParam<Attack>,
    #[id = "release"]
    pub release: EnumParam<Release>,
    #[id = "ratio"]
    pub ratio: EnumParam<Ratio>,
    /// The side chain listens to the external input (when the host provides one).
    #[id = "ext_sc"]
    pub external_sc: BoolParam,
    #[id = "fade"]
    pub fade: EnumParam<Fade>,
    #[id = "fade_rate"]
    pub fade_rate: FloatParam,
    #[id = "analog"]
    pub analog: BoolParam,
    /// The In button is the inverse of this.
    #[id = "bypass"]
    pub bypass: BoolParam,

    /// The editor window's size in this instance, saved with the project.
    #[persist = "editor-size"]
    pub window: craft_gui::window::Remembered,
}

impl Default for CBus4000GParams {
    fn default() -> Self {
        Self {
            window: Default::default(),
            threshold: FloatParam::new("Threshold", 0.0, FloatRange::Linear { min: -15.0, max: 15.0 })
                .with_smoother(SmoothingStyle::Linear(20.0))
                .with_step_size(0.1)
                .with_unit(" dB"),
            makeup: FloatParam::new("Make Up", 0.0, FloatRange::Linear { min: -5.0, max: 15.0 })
                .with_smoother(SmoothingStyle::Linear(20.0))
                .with_step_size(0.1)
                .with_unit(" dB"),
            attack: EnumParam::new("Attack", Attack::A10),
            release: EnumParam::new("Release", Release::Auto),
            ratio: EnumParam::new("Ratio", Ratio::R4),
            external_sc: BoolParam::new("External Side Chain", false),
            fade: EnumParam::new("Autofade", Fade::Off),
            fade_rate: FloatParam::new("Fade Rate", 10.0, FloatRange::Skewed { min: 1.0, max: 60.0, factor: FloatRange::skew_factor(-1.0) })
                .with_step_size(0.1)
                .with_unit(" s"),
            analog: BoolParam::new("Analogue", true),
            bypass: BoolParam::new("Bypass", false),
        }
    }
}
