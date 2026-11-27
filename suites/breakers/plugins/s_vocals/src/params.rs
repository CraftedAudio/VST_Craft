//! S-Vocals parameters. Parameter IDs and enum variant names are stored in projects and presets:
//! never change one after release.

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

/// Selector positions: the first is clear (bypass or mute), then green, blue and red.
#[derive(Enum, Debug, Clone, Copy, PartialEq)]
pub enum BassColor {
    Clear,
    Sub,
    Lower,
    Upper,
}

#[derive(Enum, Debug, Clone, Copy, PartialEq)]
pub enum TrebleColor {
    Clear,
    Bite,
    Top,
    Roof,
}

#[derive(Enum, Debug, Clone, Copy, PartialEq)]
pub enum CompColor {
    Clear,
    Push,
    Spank,
    Wall,
}

#[derive(Enum, Debug, Clone, Copy, PartialEq)]
pub enum ReverbColor {
    Clear,
    Tight,
    Large,
    Chamber,
}

#[derive(Enum, Debug, Clone, Copy, PartialEq)]
pub enum DelayColor {
    Clear,
    Slap,
    Eighth,
    Quarter,
}

#[derive(Enum, Debug, Clone, Copy, PartialEq)]
pub enum PitchColor {
    Clear,
    Stereo,
    Wide,
    Spreader,
}

#[derive(Params)]
pub struct SVocalsParams {
    /// How hard the chain is driven (1.5 dB a step, taken back out after the compressor).
    #[id = "sens"]
    pub sens: FloatParam,
    /// Left/right offset, +/- 6 dB (stereo tracks only).
    #[id = "balance"]
    pub balance: FloatParam,
    #[id = "bass"]
    pub bass: FloatParam,
    #[id = "bass_color"]
    pub bass_color: EnumParam<BassColor>,
    #[id = "treble"]
    pub treble: FloatParam,
    #[id = "treble_color"]
    pub treble_color: EnumParam<TrebleColor>,
    #[id = "compress"]
    pub compress: FloatParam,
    #[id = "comp_color"]
    pub comp_color: EnumParam<CompColor>,
    #[id = "reverb"]
    pub reverb: FloatParam,
    #[id = "reverb_color"]
    pub reverb_color: EnumParam<ReverbColor>,
    #[id = "delay"]
    pub delay: FloatParam,
    #[id = "delay_color"]
    pub delay_color: EnumParam<DelayColor>,
    #[id = "pitch"]
    pub pitch: FloatParam,
    #[id = "pitch_color"]
    pub pitch_color: EnumParam<PitchColor>,
    /// Output level, +/- 10 dB.
    #[id = "output"]
    pub output: FloatParam,
    #[id = "bypass"]
    pub bypass: BoolParam,

    /// The editor window's size in this instance, saved with the project.
    #[persist = "editor-size"]
    pub window: craft_gui::window::Remembered,
}

impl Default for SVocalsParams {
    fn default() -> Self {
        Self {
            window: Default::default(),
            sens: fader("Input Sens"),
            balance: FloatParam::new("Balance", 0.0, FloatRange::Linear { min: -6.0, max: 6.0 })
                .with_smoother(SmoothingStyle::Linear(20.0))
                .with_step_size(0.1)
                .with_unit(" dB"),
            bass: fader("Bass"),
            bass_color: EnumParam::new("Bass Color", BassColor::Sub),
            treble: fader("Treble"),
            treble_color: EnumParam::new("Treble Color", TrebleColor::Bite),
            compress: fader("Compress"),
            comp_color: EnumParam::new("Compress Color", CompColor::Push),
            reverb: fader("Reverb"),
            reverb_color: EnumParam::new("Reverb Color", ReverbColor::Tight),
            delay: fader("Delay"),
            delay_color: EnumParam::new("Delay Color", DelayColor::Slap),
            pitch: fader("Pitch"),
            pitch_color: EnumParam::new("Pitch Color", PitchColor::Stereo),
            output: fader("Output").with_unit(" dB"),
            bypass: BoolParam::new("Bypass", false),
        }
    }
}
