//! S-Effects parameters. Parameter IDs and enum variant names are stored in projects and
//! presets: never change one after release.

use nice_plug::prelude::*;
use std::sync::Arc;

/// A fader from -10 to +10 in 0.1 steps (0 is the house setting).
fn fader(name: &str) -> FloatParam {
    FloatParam::new(name, 0.0, FloatRange::Linear { min: -10.0, max: 10.0 })
        .with_smoother(SmoothingStyle::Linear(20.0))
        .with_step_size(0.1)
        .with_value_to_string(Arc::new(|v| if v.abs() < 0.05 { "0.0".to_owned() } else { format!("{v:+.1}") }))
        .with_string_to_value(Arc::new(|s| s.trim().trim_start_matches('+').parse().ok()))
}

/// The long delay's send: Hold feeds it, Off mutes it, Throw feeds it while held (the editor
/// returns it to Off on release; automation can write it like any other value).
#[derive(Enum, Debug, Clone, Copy, PartialEq)]
pub enum LongSend {
    Hold,
    Off,
    Throw,
}

/// Selector positions: the first is clear (bypass or mute), then green, blue and red.
#[derive(Enum, Debug, Clone, Copy, PartialEq)]
pub enum EqColor {
    Clear,
    Top,
    Filter,
    Telephone,
}

#[derive(Enum, Debug, Clone, Copy, PartialEq)]
pub enum DistColor {
    Clear,
    Drive,
    Crunch,
    Fuzz,
}

#[derive(Enum, Debug, Clone, Copy, PartialEq)]
pub enum ReverbColor {
    Clear,
    Room,
    Hall,
    Canyon,
}

#[derive(Enum, Debug, Clone, Copy, PartialEq)]
pub enum ShortColor {
    Clear,
    Slap,
    Eighth,
    #[name = "Dot Eighth"]
    DotEighth,
}

#[derive(Enum, Debug, Clone, Copy, PartialEq)]
pub enum LongColor {
    Clear,
    Quarter,
    Half,
    Whole,
}

#[derive(Enum, Debug, Clone, Copy, PartialEq)]
pub enum PitchColor {
    Clear,
    #[name = "Tape Phase"]
    TapePhase,
    Chorus,
    Wide,
}

#[derive(Params)]
pub struct SEffectsParams {
    /// How hard the distortion is driven (1.5 dB a step, taken back out after it).
    #[id = "sens"]
    pub sens: FloatParam,
    /// Left/right offset, +/- 6 dB (stereo tracks only).
    #[id = "balance"]
    pub balance: FloatParam,
    #[id = "long_send"]
    pub long_send: EnumParam<LongSend>,
    #[id = "eq"]
    pub eq: FloatParam,
    #[id = "eq_color"]
    pub eq_color: EnumParam<EqColor>,
    #[id = "distortion"]
    pub distortion: FloatParam,
    #[id = "dist_color"]
    pub dist_color: EnumParam<DistColor>,
    #[id = "reverb"]
    pub reverb: FloatParam,
    #[id = "reverb_color"]
    pub reverb_color: EnumParam<ReverbColor>,
    #[id = "short_delay"]
    pub short_delay: FloatParam,
    #[id = "short_color"]
    pub short_color: EnumParam<ShortColor>,
    #[id = "long_delay"]
    pub long_delay: FloatParam,
    #[id = "long_color"]
    pub long_color: EnumParam<LongColor>,
    #[id = "pitch"]
    pub pitch: FloatParam,
    #[id = "pitch_color"]
    pub pitch_color: EnumParam<PitchColor>,
    /// Pass the processed signal: on for an insert, off on an effects return.
    #[id = "direct"]
    pub direct: BoolParam,
    /// Lowers the reverb and delay returns while the input is loud, 0 to 100 %.
    #[id = "duck"]
    pub duck: FloatParam,
    /// Output level, +/- 10 dB.
    #[id = "output"]
    pub output: FloatParam,
    #[id = "bypass"]
    pub bypass: BoolParam,

    /// The editor window's size in this instance, saved with the project.
    #[persist = "editor-size"]
    pub window: craft_gui::window::Remembered,
}

impl Default for SEffectsParams {
    fn default() -> Self {
        Self {
            window: Default::default(),
            sens: fader("Input Sens"),
            balance: FloatParam::new("Balance", 0.0, FloatRange::Linear { min: -6.0, max: 6.0 })
                .with_smoother(SmoothingStyle::Linear(20.0))
                .with_step_size(0.1)
                .with_unit(" dB"),
            long_send: EnumParam::new("Send Long Delay", LongSend::Off),
            eq: fader("EQ"),
            eq_color: EnumParam::new("EQ Color", EqColor::Top),
            distortion: fader("Distortion"),
            dist_color: EnumParam::new("Distortion Color", DistColor::Drive),
            reverb: fader("Reverb"),
            reverb_color: EnumParam::new("Reverb Color", ReverbColor::Room),
            short_delay: fader("Short Delay"),
            short_color: EnumParam::new("Short Delay Color", ShortColor::Slap),
            long_delay: fader("Long Delay"),
            long_color: EnumParam::new("Long Delay Color", LongColor::Quarter),
            pitch: fader("Pitch"),
            pitch_color: EnumParam::new("Pitch Color", PitchColor::TapePhase),
            direct: BoolParam::new("Direct", true),
            duck: FloatParam::new("Duck", 0.0, FloatRange::Linear { min: 0.0, max: 100.0 })
                .with_smoother(SmoothingStyle::Linear(20.0))
                .with_step_size(1.0)
                .with_unit(" %"),
            output: fader("Output").with_unit(" dB"),
            bypass: BoolParam::new("Bypass", false),
        }
    }
}
