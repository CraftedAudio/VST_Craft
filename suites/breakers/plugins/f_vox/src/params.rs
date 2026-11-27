//! F-Vox parameters. Parameter IDs are stored in projects and presets: never change one after
//! release.

use breakers_dsp::florence::MINUS_INF_DB;
use nice_plug::prelude::*;
use std::sync::Arc;

fn level(name: &str, min: f32, default: f32) -> FloatParam {
    FloatParam::new(name, default, FloatRange::Linear { min, max: 0.0 })
        .with_smoother(SmoothingStyle::Linear(20.0))
        .with_step_size(0.1)
        .with_unit(" dB")
}

#[derive(Params)]
pub struct FVoxParams {
    /// Gate threshold: minus infinity (off) to 0 dBFS.
    #[id = "gate"]
    pub gate: FloatParam,
    /// Compression: threshold and ratio in one control, 0 to -36 dB.
    #[id = "comp"]
    pub comp: FloatParam,
    /// Output ceiling, 0 to -36 dB.
    #[id = "gain"]
    pub gain: FloatParam,
    /// Comp and Gain move together (the level stays put while the compression changes).
    #[id = "link"]
    pub link: BoolParam,
    #[id = "bypass"]
    pub bypass: BoolParam,

    /// The editor window's size in this instance, saved with the project.
    #[persist = "editor-size"]
    pub window: craft_gui::window::Remembered,
}

impl Default for FVoxParams {
    fn default() -> Self {
        Self {
            window: Default::default(),
            gate: FloatParam::new("Gate", MINUS_INF_DB, FloatRange::Linear { min: MINUS_INF_DB, max: 0.0 })
                .with_smoother(SmoothingStyle::Linear(20.0))
                .with_step_size(0.1)
                .with_value_to_string(Arc::new(|v| if v <= MINUS_INF_DB + 0.01 { "-inf dB".to_owned() } else { format!("{v:.1} dB") }))
                .with_string_to_value(Arc::new(|s| {
                    let t = s.trim().trim_end_matches("dB").trim().to_ascii_lowercase();
                    if t.contains("inf") || t == "off" { Some(MINUS_INF_DB) } else { t.parse().ok() }
                })),
            comp: level("Comp", -36.0, 0.0),
            gain: level("Gain", -36.0, 0.0),
            link: BoolParam::new("Link", false),
            bypass: BoolParam::new("Bypass", false),
        }
    }
}
