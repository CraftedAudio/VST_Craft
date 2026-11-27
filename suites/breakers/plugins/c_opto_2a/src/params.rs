//! C-Opto 2A parameters. Parameter IDs are stored in projects and presets: never change one
//! after release.

use breakers_kit::classic::{Mains, MeterMode};
use nice_plug::prelude::*;
use std::sync::Arc;

#[derive(Enum, Debug, Clone, Copy, PartialEq)]
pub enum Mode {
    #[name = "Comp"]
    Compress,
    #[name = "Limiter"]
    Limit,
}

/// The Gain control's unity position.
pub const GAIN_UNITY: f32 = 32.28;

/// Makeup gain in dB for the Gain control (0..100, unity at [`GAIN_UNITY`]).
pub fn gain_db(gain: f32) -> f32 {
    (gain - GAIN_UNITY) * 0.6
}

/// Threshold in dBFS for the Peak Reduction control (0..100). Like the hardware the scale is
/// not linear: most of the useful range sits between 30 and 50.
pub fn threshold(peak_reduction: f32) -> f32 {
    10.0 - 60.0 * (peak_reduction / 100.0).clamp(0.0, 1.0).powf(0.8)
}

#[derive(Params)]
pub struct COpto2AParams {
    #[id = "gain"]
    pub gain: FloatParam,
    #[id = "peak_red"]
    pub peak_reduction: FloatParam,
    #[id = "mode"]
    pub mode: EnumParam<Mode>,
    #[id = "hi_freq"]
    pub hi_freq: FloatParam,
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

impl Default for COpto2AParams {
    fn default() -> Self {
        Self {
            window: Default::default(),
            gain: FloatParam::new("Gain", 40.0, FloatRange::Linear { min: 0.0, max: 100.0 }).with_smoother(SmoothingStyle::Linear(20.0)).with_step_size(0.01),
            peak_reduction: FloatParam::new("Peak Reduction", 46.0, FloatRange::Linear { min: 0.0, max: 100.0 }).with_smoother(SmoothingStyle::Linear(20.0)).with_step_size(0.01),
            mode: EnumParam::new("Mode", Mode::Compress),
            hi_freq: FloatParam::new("HiFreq", 50.0, FloatRange::Linear { min: 0.0, max: 100.0 })
                .with_step_size(0.1)
                .with_value_to_string(Arc::new(|v| if v >= 99.95 { "Flat".into() } else { format!("{v:.1}") }))
                .with_string_to_value(Arc::new(|s| if s.trim().eq_ignore_ascii_case("flat") { Some(100.0) } else { s.trim().parse().ok() })),
            analog: EnumParam::new("Analog", Mains::Hz60),
            meter: EnumParam::new("VU Display", MeterMode::GainReduction),
            bypass: BoolParam::new("Bypass", false),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scales() {
        assert!(gain_db(GAIN_UNITY).abs() < 1e-6);
        assert!(threshold(0.0) >= 10.0 - 1e-6);
        assert!(threshold(46.0) < -18.0 && threshold(46.0) > -26.0);
    }
}
