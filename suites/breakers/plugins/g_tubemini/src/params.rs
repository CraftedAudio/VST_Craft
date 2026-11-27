//! G-TubeMini parameters. Parameter IDs and enum variant names are stored in projects and
//! presets: never change one after release.

use nice_plug::prelude::*;
use std::sync::Arc;

/// The three-position input switch.
#[derive(Enum, Debug, Clone, Copy, PartialEq)]
pub enum Sensitivity {
    Soft,
    Normal,
    High,
}

#[derive(Params)]
pub struct GTubeMiniParams {
    /// Level into the tube (-6, 0 or +6 dB), compensated at the output.
    #[id = "sensitivity"]
    pub sensitivity: EnumParam<Sensitivity>,
    /// Tube saturation, 0..10.
    #[id = "drive"]
    pub drive: FloatParam,
    #[id = "out"]
    pub out: FloatParam,
    #[id = "bypass"]
    pub bypass: BoolParam,

    /// The editor window's size in this instance, saved with the project.
    #[persist = "editor-size"]
    pub window: craft_gui::window::Remembered,
}

impl Default for GTubeMiniParams {
    fn default() -> Self {
        Self {
            window: Default::default(),
            sensitivity: EnumParam::new("Sensitivity", Sensitivity::Normal),
            drive: FloatParam::new("Drive", 3.0, FloatRange::Linear { min: 0.0, max: 10.0 })
                .with_smoother(SmoothingStyle::Linear(30.0))
                .with_step_size(0.01)
                .with_value_to_string(Arc::new(|v| format!("{v:.1}"))),
            out: FloatParam::new("Out", 0.0, FloatRange::Linear { min: -18.0, max: 18.0 })
                .with_smoother(SmoothingStyle::Linear(20.0))
                .with_step_size(0.1)
                .with_value_to_string(Arc::new(|v| if v.abs() < 0.05 { "0.0 dB".to_owned() } else { format!("{v:+.1} dB") }))
                .with_string_to_value(Arc::new(|s| s.trim().trim_end_matches("dB").trim().trim_start_matches('+').parse().ok())),
            bypass: BoolParam::new("Bypass", false),
        }
    }
}
