//! V-Tape 15 parameters. Parameter IDs are stored in projects and presets: never change one
//! after release.

use nice_plug::prelude::*;
use std::sync::Arc;

#[derive(Enum, Debug, Clone, Copy, PartialEq)]
pub enum Speed {
    #[name = "7.5 ips"]
    Low,
    #[name = "15 ips"]
    High,
}

#[derive(Enum, Debug, Clone, Copy, PartialEq)]
pub enum Monitor {
    Repro,
    Input,
}

#[derive(Enum, Debug, Clone, Copy, PartialEq)]
pub enum Bias {
    Nominal,
    Over,
}

#[derive(Enum, Debug, Clone, Copy, PartialEq)]
pub enum DelayType {
    Slap,
    Feedback,
}

#[derive(Enum, Debug, Clone, Copy, PartialEq)]
pub enum MeterSource {
    #[name = "In"]
    Input,
    #[name = "Out"]
    Output,
}

/// Noise at the minimum is off.
pub const NOISE_OFF: f32 = -41.0;
pub const MAX_DELAY_MS: f32 = 500.0;

fn level(name: &str) -> FloatParam {
    FloatParam::new(name, 0.0, FloatRange::Linear { min: -18.0, max: 18.0 }).with_smoother(SmoothingStyle::Linear(20.0)).with_step_size(0.1).with_unit(" dB")
}

#[derive(Params)]
pub struct VTape15Params {
    #[id = "speed"]
    pub speed: EnumParam<Speed>,
    #[id = "monitor"]
    pub monitor: EnumParam<Monitor>,
    #[id = "bias"]
    pub bias: EnumParam<Bias>,
    #[id = "record"]
    pub record: FloatParam,
    #[id = "link"]
    pub link: BoolParam,
    #[id = "playback"]
    pub playback: FloatParam,
    #[id = "flux"]
    pub flux: FloatParam,
    #[id = "wow"]
    pub wow_flutter: FloatParam,
    #[id = "noise"]
    pub noise: FloatParam,
    #[id = "delay_time"]
    pub delay_time: FloatParam,
    #[id = "delay_type"]
    pub delay_type: EnumParam<DelayType>,
    #[id = "delay_level"]
    pub delay_level: FloatParam,
    #[id = "lowpass"]
    pub lowpass: FloatParam,
    #[id = "meter"]
    pub meter: EnumParam<MeterSource>,
    #[id = "vu_cal"]
    pub vu_cal: FloatParam,
    #[id = "bypass"]
    pub bypass: BoolParam,

    /// The editor window's size in this instance, saved with the project.
    #[persist = "editor-size"]
    pub window: craft_gui::window::Remembered,
}

impl Default for VTape15Params {
    fn default() -> Self {
        Self {
            window: Default::default(),
            speed: EnumParam::new("Speed", Speed::High),
            monitor: EnumParam::new("Monitor", Monitor::Repro),
            bias: EnumParam::new("Bias", Bias::Over),
            record: level("Record Level"),
            link: BoolParam::new("Link I/O", true),
            playback: level("Playback Level"),
            flux: FloatParam::new("Flux", 185.0, FloatRange::Skewed { min: 150.0, max: 1020.0, factor: FloatRange::skew_factor(-1.5) })
                .with_step_size(1.0)
                .with_unit(" nWb/m"),
            wow_flutter: FloatParam::new("Wow & Flutter", 50.0, FloatRange::Linear { min: 0.0, max: 100.0 }).with_step_size(0.1),
            noise: FloatParam::new("Noise", NOISE_OFF, FloatRange::Linear { min: NOISE_OFF, max: 0.0 })
                .with_step_size(0.1)
                .with_value_to_string(Arc::new(|v| if v <= NOISE_OFF + 0.05 { "Off".into() } else { format!("{v:.1} dB") }))
                .with_string_to_value(Arc::new(|s| if s.trim().eq_ignore_ascii_case("off") { Some(NOISE_OFF) } else { craft_dsp::units::parse_db(s).map(|v| v as f32) })),
            delay_time: FloatParam::new("Delay Time", 133.0, FloatRange::Skewed { min: 1.0, max: MAX_DELAY_MS, factor: FloatRange::skew_factor(-1.0) })
                .with_step_size(0.1)
                .with_unit(" ms"),
            delay_type: EnumParam::new("Delay Type", DelayType::Feedback),
            delay_level: FloatParam::new("Delay Level", 0.0, FloatRange::Linear { min: 0.0, max: 100.0 })
                .with_step_size(0.1)
                .with_value_to_string(Arc::new(|v| if v <= 0.05 { "Off".into() } else { format!("{v:.1}") })),
            lowpass: FloatParam::new("Delay Lowpass", 3500.0, FloatRange::Skewed { min: 200.0, max: 16_000.0, factor: FloatRange::skew_factor(-2.0) })
                .with_value_to_string(Arc::new(|v| craft_dsp::units::format_freq(v as f64)))
                .with_string_to_value(Arc::new(|s| craft_dsp::units::parse_freq(s).map(|f| f as f32))),
            meter: EnumParam::new("VU Source", MeterSource::Output),
            vu_cal: FloatParam::new("VU Calibration", -18.0, FloatRange::Linear { min: -24.0, max: -8.0 }).with_step_size(0.1).with_unit(" dBFS"),
            bypass: BoolParam::new("Bypass", false),
        }
    }
}
