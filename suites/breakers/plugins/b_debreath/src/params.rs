//! B-DeBreath parameters. Parameter IDs are stored in projects and presets: never change one
//! after release.

use nice_plug::prelude::*;
use std::sync::Arc;

/// Which path is heard.
#[derive(Enum, Debug, Clone, Copy, PartialEq)]
pub enum Monitor {
    /// The source with the breaths reduced.
    Voice,
    /// Only what was taken out.
    Breath,
}

/// Reduction at the minimum is full removal.
pub const REDUCTION_OFF_DB: f32 = -80.0;
pub const MAX_FADE_MS: f32 = 200.0;

fn fade(name: &str) -> FloatParam {
    FloatParam::new(name, 5.0, FloatRange::Skewed { min: 0.1, max: MAX_FADE_MS, factor: FloatRange::skew_factor(-2.2) })
        .with_step_size(0.1)
        .with_unit(" ms")
}

#[derive(Params)]
pub struct BDeBreathParams {
    #[id = "breath_thr"]
    pub breath_threshold: FloatParam,
    #[id = "energy_thr"]
    pub energy_threshold: FloatParam,
    #[id = "fade_out"]
    pub fade_out: FloatParam,
    #[id = "fade_in"]
    pub fade_in: FloatParam,
    #[id = "reduction"]
    pub reduction: FloatParam,
    #[id = "room_tone"]
    pub room_tone: BoolParam,
    #[id = "monitor"]
    pub monitor: EnumParam<Monitor>,
    #[id = "bypass"]
    pub bypass: BoolParam,

    /// The editor window's size in this instance, saved with the project.
    #[persist = "editor-size"]
    pub window: craft_gui::window::Remembered,
}

impl Default for BDeBreathParams {
    fn default() -> Self {
        Self {
            window: Default::default(),
            breath_threshold: FloatParam::new("Breath Threshold", 50.0, FloatRange::Linear { min: 0.0, max: 100.0 }).with_step_size(0.1),
            energy_threshold: FloatParam::new("Energy Threshold", -30.0, FloatRange::Linear { min: -64.0, max: 0.0 }).with_step_size(0.1).with_unit(" dB"),
            fade_out: fade("Fade Out"),
            fade_in: fade("Fade In"),
            reduction: FloatParam::new("Reduction", REDUCTION_OFF_DB, FloatRange::Linear { min: REDUCTION_OFF_DB, max: 0.0 })
                .with_step_size(0.1)
                .with_value_to_string(Arc::new(|v| if v <= REDUCTION_OFF_DB + 0.05 { "-Inf".into() } else { format!("{v:.1} dB") }))
                .with_string_to_value(Arc::new(|s| {
                    let t = s.trim().to_ascii_lowercase();
                    if t.contains("inf") { Some(REDUCTION_OFF_DB) } else { craft_dsp::units::parse_db(&t).map(|v| v as f32) }
                })),
            room_tone: BoolParam::new("Room Tone", true),
            monitor: EnumParam::new("Monitor", Monitor::Voice),
            bypass: BoolParam::new("Bypass", false),
        }
    }
}
