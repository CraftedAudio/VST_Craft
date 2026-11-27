//! B-Stereo parameters. Parameter IDs are stored in projects and presets: never change one after
//! release.

use breakers_dsp::imager::{ImagerSettings, ASYMMETRY_MAX, BASS_TRIM_MAX, GAIN_MIN, ROTATION_MAX, SHUFFLE_HZ_MAX, SHUFFLE_HZ_MIN, SHUFFLE_MAX, WIDTH_MAX};
use nice_plug::prelude::*;
use std::sync::Arc;

fn smoothed(param: FloatParam) -> FloatParam {
    param.with_smoother(SmoothingStyle::Linear(20.0))
}

/// "+" for normal polarity, "-" for inverted.
fn polarity(name: &str) -> BoolParam {
    BoolParam::new(name, false).with_value_to_string(Arc::new(|v| if v { "-".to_owned() } else { "+".to_owned() }))
}

#[derive(Params)]
pub struct BStereoParams {
    #[id = "gain"]
    pub gain: FloatParam,
    #[id = "width"]
    pub width: FloatParam,
    #[id = "shuffle"]
    pub shuffle: FloatParam,
    #[id = "freq"]
    pub freq: FloatParam,
    #[id = "asymmetry"]
    pub asymmetry: FloatParam,
    #[id = "rotation"]
    pub rotation: FloatParam,
    #[id = "bass_trim"]
    pub bass_trim: FloatParam,
    /// Inputs carry M and S instead of L and R.
    #[id = "ms_input"]
    pub ms_input: BoolParam,
    /// Input polarity (L and R, or M and S in M/S mode).
    #[id = "invert_1"]
    pub invert_1: BoolParam,
    #[id = "invert_2"]
    pub invert_2: BoolParam,
    #[id = "swap"]
    pub swap: BoolParam,
    /// The meters show M and S instead of L and R (display only).
    #[id = "meter_ms"]
    pub meter_ms: BoolParam,
    #[id = "bypass"]
    pub bypass: BoolParam,

    /// The editor window's size in this instance, saved with the project.
    #[persist = "editor-size"]
    pub window: craft_gui::window::Remembered,
}

impl BStereoParams {
    /// The current settings, advancing the smoothers by `steps` samples (0 for the targets).
    pub fn settings(&self, steps: u32) -> ImagerSettings {
        let v = |p: &FloatParam| if steps > 0 { p.smoothed.next_step(steps) } else { p.value() };
        ImagerSettings {
            ms_input: self.ms_input.value(),
            invert: [self.invert_1.value(), self.invert_2.value()],
            swap: self.swap.value(),
            width: v(&self.width),
            asymmetry: v(&self.asymmetry),
            rotation: v(&self.rotation),
            shuffle: v(&self.shuffle),
            shuffle_hz: v(&self.freq),
            bass_trim_db: v(&self.bass_trim),
            gain_db: v(&self.gain),
        }
    }
}

impl Default for BStereoParams {
    fn default() -> Self {
        Self {
            window: Default::default(),
            gain: smoothed(FloatParam::new("Gain", 0.0, FloatRange::Linear { min: GAIN_MIN, max: 0.0 }))
                .with_step_size(0.1)
                .with_unit(" dB"),
            width: smoothed(FloatParam::new("Width", 1.0, FloatRange::Linear { min: 0.0, max: WIDTH_MAX })).with_step_size(0.01),
            shuffle: smoothed(FloatParam::new("Shuffle", 1.0, FloatRange::Linear { min: 1.0, max: SHUFFLE_MAX })).with_step_size(0.1),
            freq: smoothed(FloatParam::new("Shuffle Freq", 650.0, FloatRange::Skewed { min: SHUFFLE_HZ_MIN, max: SHUFFLE_HZ_MAX, factor: FloatRange::skew_factor(-1.0) }))
                .with_step_size(10.0)
                .with_unit(" Hz"),
            asymmetry: smoothed(FloatParam::new("Asymmetry", 0.0, FloatRange::Linear { min: -ASYMMETRY_MAX, max: ASYMMETRY_MAX })).with_step_size(1.0),
            rotation: smoothed(FloatParam::new("Rotation", 0.0, FloatRange::Linear { min: -ROTATION_MAX, max: ROTATION_MAX })).with_step_size(0.1),
            bass_trim: smoothed(FloatParam::new("Bass Trim", 0.0, FloatRange::Linear { min: -BASS_TRIM_MAX, max: BASS_TRIM_MAX }))
                .with_step_size(0.1)
                .with_unit(" dB"),
            ms_input: BoolParam::new("Input Mode", false).with_value_to_string(Arc::new(|v| if v { "M-S".to_owned() } else { "L-R".to_owned() })),
            invert_1: polarity("Polarity 1"),
            invert_2: polarity("Polarity 2"),
            swap: BoolParam::new("Swap", false),
            meter_ms: BoolParam::new("Meter Mode", false).with_value_to_string(Arc::new(|v| if v { "M-S".to_owned() } else { "L-R".to_owned() })),
            bypass: BoolParam::new("Bypass", false),
        }
    }
}
