//! S-BigVocal parameters. Parameter IDs and enum variant names are stored in projects and
//! presets: never change one after release.

use breakers_dsp::bigvocal::{EQ_RANGE_DB, HI_CUT_MAX_HZ, HI_CUT_MIN_HZ, HI_CUT_OFF_HZ, LO_CUT_MAX_HZ, LO_CUT_MIN_HZ, LO_CUT_OFF_HZ, MID_DIP_MAX_HZ, MID_DIP_MIN_HZ, MID_DIP_OFF_HZ};
use nice_plug::prelude::*;
use std::sync::Arc;

pub fn freq_text(v: f32) -> String {
    if v < 1000.0 { format!("{v:.0} Hz") } else { format!("{:.1} kHz", v / 1000.0) }
}

fn parse_freq(s: &str) -> Option<f32> {
    let t = s.trim().to_ascii_lowercase();
    if let Some(k) = t.strip_suffix("khz").or_else(|| t.strip_suffix('k')) {
        k.trim().parse::<f32>().ok().map(|v| v * 1000.0)
    } else {
        t.trim_end_matches("hz").trim().parse().ok()
    }
}

/// A frequency knob whose far end (below `off_below`, or above `off_above`) is Off.
fn cut(name: &str, min: f32, max: f32, off_below: Option<f32>, off_above: Option<f32>) -> FloatParam {
    let default = if off_below.is_some() { min } else { max };
    FloatParam::new(name, default, FloatRange::Skewed { min, max, factor: FloatRange::skew_factor(-2.0) })
        .with_smoother(SmoothingStyle::Logarithmic(20.0))
        .with_value_to_string(Arc::new(move |v| {
            if off_below.is_some_and(|f| v < f) || off_above.is_some_and(|f| v >= f) {
                "Off".to_owned()
            } else {
                freq_text(v)
            }
        }))
        .with_string_to_value(Arc::new(move |s| if s.trim().eq_ignore_ascii_case("off") { Some(default) } else { parse_freq(s) }))
}

/// A 0..100 knob; `zero_off` shows 0 as Off.
fn amount(name: &str, default: f32, zero_off: bool) -> FloatParam {
    FloatParam::new(name, default, FloatRange::Linear { min: 0.0, max: 100.0 })
        .with_smoother(SmoothingStyle::Linear(20.0))
        .with_step_size(0.1)
        .with_value_to_string(Arc::new(move |v| if zero_off && v < 0.05 { "Off".to_owned() } else { format!("{v:.1}") }))
        .with_string_to_value(Arc::new(|s| if s.trim().eq_ignore_ascii_case("off") { Some(0.0) } else { s.trim().parse().ok() }))
}

fn gain(name: &str, range: f32) -> FloatParam {
    FloatParam::new(name, 0.0, FloatRange::Linear { min: -range, max: range })
        .with_smoother(SmoothingStyle::Linear(20.0))
        .with_step_size(0.1)
        .with_value_to_string(Arc::new(|v| if v.abs() < 0.05 { "0.0 dB".to_owned() } else { format!("{v:+.1} dB") }))
        .with_string_to_value(Arc::new(|s| s.trim().trim_end_matches("dB").trim().trim_start_matches('+').parse().ok()))
}

#[derive(Enum, Debug, Clone, Copy, PartialEq)]
pub enum FocusMode {
    Off,
    #[name = "Focus 1"]
    One,
    #[name = "Focus 2"]
    Two,
}

/// What the two meters show.
#[derive(Enum, Debug, Clone, Copy, PartialEq)]
pub enum MeterMode {
    #[name = "IN"]
    Input,
    #[name = "GR"]
    Reduction,
    #[name = "D-S"]
    DeEss,
    #[name = "OUT"]
    Output,
}

#[derive(Params)]
pub struct SBigVocalParams {
    /// Input level, +/- 24 dB (ahead of everything, sets how hard the compressor works).
    #[id = "input"]
    pub input: FloatParam,
    #[id = "lo_cut"]
    pub lo_cut: FloatParam,
    #[id = "hi_cut"]
    pub hi_cut: FloatParam,
    #[id = "mid_dip"]
    pub mid_dip: FloatParam,
    #[id = "deesser"]
    pub deesser: FloatParam,
    #[id = "compress"]
    pub compress: FloatParam,
    #[id = "lows"]
    pub lows: FloatParam,
    #[id = "presence"]
    pub presence: FloatParam,
    #[id = "air"]
    pub air: FloatParam,
    #[id = "focus"]
    pub focus: EnumParam<FocusMode>,
    #[id = "focus_amount"]
    pub focus_amount: FloatParam,
    #[id = "tube"]
    pub tube: FloatParam,
    #[id = "solid_state"]
    pub solid_state: FloatParam,
    #[id = "sat_lo_cut"]
    pub sat_lo_cut: FloatParam,
    #[id = "sat_hi_cut"]
    pub sat_hi_cut: FloatParam,
    /// Wet share of the whole chain, 0 to 100 %.
    #[id = "mix"]
    pub mix: FloatParam,
    #[id = "output"]
    pub output: FloatParam,
    #[id = "meter"]
    pub meter: EnumParam<MeterMode>,
    #[id = "bypass"]
    pub bypass: BoolParam,

    /// The editor window's size in this instance, saved with the project.
    #[persist = "editor-size"]
    pub window: craft_gui::window::Remembered,
}

impl Default for SBigVocalParams {
    fn default() -> Self {
        Self {
            window: Default::default(),
            input: gain("Input", 24.0),
            lo_cut: cut("LoCut", LO_CUT_MIN_HZ, LO_CUT_MAX_HZ, Some(LO_CUT_OFF_HZ), None),
            hi_cut: cut("HiCut", HI_CUT_MIN_HZ, HI_CUT_MAX_HZ, None, Some(HI_CUT_OFF_HZ)),
            mid_dip: cut("MidDip", MID_DIP_MIN_HZ, MID_DIP_MAX_HZ, Some(MID_DIP_OFF_HZ), None),
            deesser: amount("DeEsser", 0.0, true),
            compress: amount("Compress", 0.0, false),
            lows: gain("Lows", EQ_RANGE_DB),
            presence: gain("Presence", EQ_RANGE_DB),
            air: gain("Air", EQ_RANGE_DB),
            focus: EnumParam::new("Focus", FocusMode::Off),
            focus_amount: amount("Focus Amount", 50.0, false),
            tube: amount("Tube", 0.0, true),
            solid_state: amount("Solid State", 0.0, true),
            sat_lo_cut: cut("Sat LoCut", LO_CUT_MIN_HZ, LO_CUT_MAX_HZ, Some(LO_CUT_OFF_HZ), None),
            sat_hi_cut: cut("Sat HiCut", HI_CUT_MIN_HZ, HI_CUT_MAX_HZ, None, Some(HI_CUT_OFF_HZ)),
            mix: FloatParam::new("Mix", 100.0, FloatRange::Linear { min: 0.0, max: 100.0 })
                .with_smoother(SmoothingStyle::Linear(20.0))
                .with_step_size(0.1)
                .with_unit(" %"),
            output: gain("Output", 24.0),
            meter: EnumParam::new("Meter", MeterMode::Output),
            bypass: BoolParam::new("Bypass", false),
        }
    }
}
