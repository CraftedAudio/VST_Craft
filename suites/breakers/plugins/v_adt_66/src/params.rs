//! V-ADT 66 parameters. Parameter IDs and enum variant names are stored in projects and presets:
//! never change one after release.

use breakers_dsp::adt::{LfoShape as DspShape, LEVEL_OFF_DB, MAX_RANGE_MS, POSITION_RANGE_MS};
use nice_plug::prelude::*;
use std::sync::Arc;

#[derive(Enum, Debug, Clone, Copy, PartialEq)]
pub enum InputSource {
    Left,
    #[name = "L+R"]
    Both,
    Right,
}

#[derive(Enum, Debug, Clone, Copy, PartialEq)]
pub enum Monitor {
    Stereo,
    Mono,
}

/// What the Varispeed knob does when it's let go.
#[derive(Enum, Debug, Clone, Copy, PartialEq)]
pub enum VarispeedMode {
    /// Stays where it was left.
    Latch,
    /// Springs back to 0.
    Touch,
}

#[derive(Enum, Debug, Clone, Copy, PartialEq)]
pub enum LfoShape {
    Sine,
    Triangle,
    #[name = "Reverse Sine"]
    ReverseSine,
    #[name = "Reverse Triangle"]
    ReverseTriangle,
    Random,
}

impl LfoShape {
    pub fn dsp(self) -> DspShape {
        match self {
            Self::Sine => DspShape::Sine,
            Self::Triangle => DspShape::Triangle,
            Self::ReverseSine => DspShape::ReverseSine,
            Self::ReverseTriangle => DspShape::ReverseTriangle,
            Self::Random => DspShape::Random,
        }
    }
}

/// LFO cycle lengths in bars when synced.
#[derive(Enum, Debug, Clone, Copy, PartialEq)]
pub enum Bars {
    #[name = "1/4"]
    Quarter,
    #[name = "1/2"]
    Half,
    #[name = "1"]
    One,
    #[name = "1 1/2"]
    OneHalf,
    #[name = "2"]
    Two,
    #[name = "2 1/2"]
    TwoHalf,
    #[name = "3"]
    Three,
    #[name = "3 1/2"]
    ThreeHalf,
    #[name = "4"]
    Four,
    #[name = "6"]
    Six,
    #[name = "8"]
    Eight,
    #[name = "9"]
    Nine,
    #[name = "12"]
    Twelve,
    #[name = "16"]
    Sixteen,
}

impl Bars {
    pub fn bars(self) -> f32 {
        [0.25, 0.5, 1.0, 1.5, 2.0, 2.5, 3.0, 3.5, 4.0, 6.0, 8.0, 9.0, 12.0, 16.0][self as usize]
    }
}

fn ms_range(name: &str, default: i32) -> IntParam {
    IntParam::new(name, default, IntRange::Linear { min: 1, max: MAX_RANGE_MS as i32 }).with_value_to_string(Arc::new(|v| format!("+/-{v} ms")))
}

fn pan(name: &str, default: f32) -> FloatParam {
    FloatParam::new(name, default, FloatRange::Linear { min: -100.0, max: 100.0 })
        .with_smoother(SmoothingStyle::Linear(20.0))
        .with_step_size(1.0)
        .with_value_to_string(Arc::new(|v| {
            let r = v.round();
            if r == 0.0 {
                "C".to_owned()
            } else if r < 0.0 {
                format!("{}L", -r)
            } else {
                format!("{r}R")
            }
        }))
        .with_string_to_value(Arc::new(|s| {
            let t = s.trim().to_ascii_uppercase();
            if t == "C" {
                Some(0.0)
            } else if let Some(v) = t.strip_suffix('L') {
                v.trim().parse::<f32>().ok().map(|v| -v)
            } else if let Some(v) = t.strip_suffix('R') {
                v.trim().parse().ok()
            } else {
                t.parse().ok()
            }
        }))
}

fn drive(name: &str) -> FloatParam {
    FloatParam::new(name, 5.0, FloatRange::Linear { min: 0.0, max: 30.0 })
        .with_smoother(SmoothingStyle::Linear(30.0))
        .with_step_size(0.1)
        .with_value_to_string(Arc::new(|v| format!("{v:.1}")))
}

fn level(name: &str) -> FloatParam {
    FloatParam::new(name, 0.0, FloatRange::Skewed { min: LEVEL_OFF_DB, max: 12.0, factor: FloatRange::skew_factor(1.2) })
        .with_smoother(SmoothingStyle::Linear(20.0))
        .with_step_size(0.1)
        .with_value_to_string(Arc::new(|v| if v <= LEVEL_OFF_DB { "-inf".to_owned() } else { format!("{v:+.1} dB") }))
        .with_string_to_value(Arc::new(|s| {
            let t = s.trim().trim_end_matches("dB").trim();
            if t.eq_ignore_ascii_case("-inf") || t.eq_ignore_ascii_case("off") {
                Some(LEVEL_OFF_DB)
            } else {
                t.trim_start_matches('+').parse().ok()
            }
        }))
}

fn position(name: &str, default: f32) -> FloatParam {
    FloatParam::new(name, default, FloatRange::Linear { min: -POSITION_RANGE_MS, max: POSITION_RANGE_MS })
        .with_smoother(SmoothingStyle::Linear(30.0))
        .with_step_size(0.01)
        .with_value_to_string(Arc::new(|v| format!("{v:+.2} ms")))
        .with_string_to_value(Arc::new(|s| s.trim().trim_end_matches("ms").trim().trim_start_matches('+').parse().ok()))
}

/// The controls of one output strip.
#[derive(Params)]
pub struct StripParams {
    #[id = "pan"]
    pub pan: FloatParam,
    #[id = "drive"]
    pub drive: FloatParam,
    #[id = "mute"]
    pub mute: BoolParam,
    #[id = "phase"]
    pub phase: BoolParam,
    #[id = "level"]
    pub level: FloatParam,
}

impl StripParams {
    fn new(name: &str, pan_default: f32) -> Self {
        Self {
            pan: pan(&format!("{name} Pan"), pan_default),
            drive: drive(&format!("{name} Drive")),
            mute: BoolParam::new(format!("{name} Mute"), false),
            phase: BoolParam::new(format!("{name} Phase"), false),
            level: level(&format!("{name} Level")),
        }
    }
}

#[derive(Params)]
pub struct VAdt66Params {
    /// Where the double sits relative to the source (negative = ahead).
    #[id = "position"]
    pub position: FloatParam,
    #[id = "position2"]
    pub position2: FloatParam,
    /// The second double.
    #[id = "adt2"]
    pub adt2: BoolParam,
    /// No latency; the doubles only play after the source.
    #[id = "live"]
    pub live: BoolParam,
    #[id = "input"]
    pub input: EnumParam<InputSource>,
    #[id = "monitor"]
    pub monitor: EnumParam<Monitor>,

    /// -1..1 of the Varispeed range.
    #[id = "varispeed"]
    pub varispeed: FloatParam,
    #[id = "vs_range"]
    pub vs_range: IntParam,
    #[id = "vs_mode"]
    pub vs_mode: EnumParam<VarispeedMode>,

    #[id = "lfo_on"]
    pub lfo_on: BoolParam,
    #[id = "lfo_range"]
    pub lfo_range: IntParam,
    #[id = "lfo_rate"]
    pub lfo_rate: FloatParam,
    #[id = "lfo_bars"]
    pub lfo_bars: EnumParam<Bars>,
    #[id = "lfo_shape"]
    pub lfo_shape: EnumParam<LfoShape>,
    #[id = "lfo_sync"]
    pub lfo_sync: BoolParam,

    #[nested(id_prefix = "src", group = "SRC")]
    pub src: StripParams,
    #[nested(id_prefix = "adt", group = "ADT")]
    pub adt: StripParams,
    #[nested(id_prefix = "adt2", group = "ADT 2")]
    pub adt2_strip: StripParams,

    #[id = "bypass"]
    pub bypass: BoolParam,

    /// The editor window's size in this instance, saved with the project.
    #[persist = "editor-size"]
    pub window: craft_gui::window::Remembered,
}

impl Default for VAdt66Params {
    fn default() -> Self {
        Self {
            window: Default::default(),
            position: position("ADT Position", 12.0),
            position2: position("ADT 2 Position", -14.0),
            adt2: BoolParam::new("ADT 2", false),
            live: BoolParam::new("Live", false),
            input: EnumParam::new("Input Source", InputSource::Both),
            monitor: EnumParam::new("Monitor", Monitor::Stereo),
            varispeed: FloatParam::new("Varispeed", 0.0, FloatRange::Linear { min: -1.0, max: 1.0 })
                .with_step_size(0.001)
                .with_value_to_string(Arc::new(|v| format!("{:+.0} %", v * 100.0)))
                .with_string_to_value(Arc::new(|s| s.trim().trim_end_matches('%').trim().trim_start_matches('+').parse::<f32>().ok().map(|v| v / 100.0))),
            vs_range: ms_range("Varispeed Range", 10),
            vs_mode: EnumParam::new("Varispeed Mode", VarispeedMode::Latch),
            lfo_on: BoolParam::new("LFO", true),
            lfo_range: ms_range("LFO Range", 3),
            lfo_rate: FloatParam::new("LFO Rate", 0.6, FloatRange::Skewed { min: 0.02, max: 10.0, factor: FloatRange::skew_factor(-2.0) })
                .with_step_size(0.01)
                .with_value_to_string(Arc::new(|v| format!("{v:.2} Hz")))
                .with_string_to_value(Arc::new(|s| s.trim().trim_end_matches("Hz").trim().parse().ok())),
            lfo_bars: EnumParam::new("LFO Rate (Bars)", Bars::Two),
            lfo_shape: EnumParam::new("LFO Shape", LfoShape::Random),
            lfo_sync: BoolParam::new("LFO Sync", false),
            src: StripParams::new("SRC", -50.0),
            adt: StripParams::new("ADT", 50.0),
            adt2_strip: StripParams::new("ADT 2", 0.0),
            bypass: BoolParam::new("Bypass", false),
        }
    }
}
