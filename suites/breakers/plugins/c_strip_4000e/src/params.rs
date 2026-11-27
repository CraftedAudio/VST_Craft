//! C-Strip 4000E parameters. Parameter IDs are stored in projects and presets: never change
//! one after release.

use breakers_dsp::console::{HPF_MAX, HPF_MIN, LPF_MAX, LPF_MIN};
use nice_plug::prelude::*;
use std::sync::Arc;

#[derive(Enum, Debug, Clone, Copy, PartialEq)]
pub enum MeterSource {
    Input,
    Output,
}

/// Filter knobs fully left are out.
pub const HPF_OUT: f32 = 15.0;
pub const LPF_OUT: f32 = 2900.0;
/// The ratio knob's top position is infinity (limiting).
pub const RATIO_INF: f32 = 21.0;

pub fn hpf(v: f32) -> Option<f32> {
    (v >= HPF_MIN - 0.01).then_some(v)
}

pub fn lpf(v: f32) -> Option<f32> {
    (v >= LPF_MIN - 0.5).then_some(v)
}

pub fn ratio(v: f32) -> f32 {
    if v >= RATIO_INF - 0.05 { f32::INFINITY } else { v }
}

fn freq(name: &str, default: f32, min: f32, max: f32, out_below: Option<f32>) -> FloatParam {
    FloatParam::new(name, default, FloatRange::Skewed { min, max, factor: FloatRange::skew_factor(-2.0) })
        .with_smoother(SmoothingStyle::Logarithmic(30.0))
        .with_value_to_string(Arc::new(move |v| match out_below {
            Some(limit) if v < limit - 0.01 => "Out".into(),
            _ => craft_dsp::units::format_freq(v as f64),
        }))
        .with_string_to_value(Arc::new(move |s| if s.trim().eq_ignore_ascii_case("out") { Some(min) } else { craft_dsp::units::parse_freq(s).map(|f| f as f32) }))
}

fn gain(name: &str) -> FloatParam {
    FloatParam::new(name, 0.0, FloatRange::Linear { min: -18.0, max: 18.0 }).with_smoother(SmoothingStyle::Linear(30.0)).with_step_size(0.1).with_unit(" dB")
}

fn q(name: &str) -> FloatParam {
    FloatParam::new(name, 1.0, FloatRange::Skewed { min: 0.1, max: 3.5, factor: FloatRange::skew_factor(-1.2) }).with_smoother(SmoothingStyle::Linear(30.0)).with_step_size(0.01)
}

fn release(name: &str) -> FloatParam {
    FloatParam::new(name, 0.1, FloatRange::Skewed { min: 0.1, max: 4.0, factor: FloatRange::skew_factor(-1.5) }).with_step_size(0.01).with_unit(" s")
}

const COMP_THRESHOLD_RANGE: FloatRange = FloatRange::Linear { min: -20.0, max: 10.0 };

#[derive(Params)]
pub struct CStrip4000EParams {
    // Filters
    #[id = "hpf"]
    pub hpf: FloatParam,
    #[id = "lpf"]
    pub lpf: FloatParam,
    #[id = "split"]
    pub split: BoolParam,
    // EQ
    #[id = "hf_gain"]
    pub hf_gain: FloatParam,
    #[id = "hf_freq"]
    pub hf_freq: FloatParam,
    #[id = "hf_bell"]
    pub hf_bell: BoolParam,
    #[id = "hmf_gain"]
    pub hmf_gain: FloatParam,
    #[id = "hmf_freq"]
    pub hmf_freq: FloatParam,
    #[id = "hmf_q"]
    pub hmf_q: FloatParam,
    #[id = "lmf_gain"]
    pub lmf_gain: FloatParam,
    #[id = "lmf_freq"]
    pub lmf_freq: FloatParam,
    #[id = "lmf_q"]
    pub lmf_q: FloatParam,
    #[id = "lf_gain"]
    pub lf_gain: FloatParam,
    #[id = "lf_freq"]
    pub lf_freq: FloatParam,
    #[id = "lf_bell"]
    pub lf_bell: BoolParam,
    #[id = "eq_bypass"]
    pub eq_bypass: BoolParam,
    #[id = "eq_dyn_sc"]
    pub eq_dyn_sc: BoolParam,
    // Dynamics
    #[id = "ratio"]
    pub ratio: FloatParam,
    #[id = "comp_thr"]
    pub comp_threshold: FloatParam,
    #[id = "comp_rel"]
    pub comp_release: FloatParam,
    #[id = "comp_fast"]
    pub comp_fast: BoolParam,
    #[id = "exp_thr"]
    pub exp_threshold: FloatParam,
    #[id = "exp_range"]
    pub exp_range: FloatParam,
    #[id = "exp_rel"]
    pub exp_release: FloatParam,
    #[id = "exp_fast"]
    pub exp_fast: BoolParam,
    #[id = "gate"]
    pub gate: BoolParam,
    #[id = "dyn_bypass"]
    pub dyn_bypass: BoolParam,
    #[id = "dyn_ch_out"]
    pub dyn_ch_out: BoolParam,
    // Master
    #[id = "input"]
    pub input: FloatParam,
    #[id = "output"]
    pub output: FloatParam,
    #[id = "phase"]
    pub phase: BoolParam,
    #[id = "analog"]
    pub analog: BoolParam,
    #[id = "meter"]
    pub meter: EnumParam<MeterSource>,
    #[id = "bypass"]
    pub bypass: BoolParam,

    /// The editor window's size in this instance, saved with the project.
    #[persist = "editor-size"]
    pub window: craft_gui::window::Remembered,
}

impl Default for CStrip4000EParams {
    fn default() -> Self {
        Self {
            window: Default::default(),
            hpf: freq("HP Filter", HPF_OUT, HPF_OUT, HPF_MAX, Some(HPF_MIN)),
            lpf: freq("LP Filter", LPF_OUT, LPF_OUT, LPF_MAX, Some(LPF_MIN)),
            split: BoolParam::new("Split", false),
            hf_gain: gain("HF Gain"),
            hf_freq: freq("HF Freq", 8000.0, 1500.0, 16_000.0, None),
            hf_bell: BoolParam::new("HF Bell", false),
            hmf_gain: gain("HMF Gain"),
            hmf_freq: freq("HMF Freq", 2500.0, 600.0, 7000.0, None),
            hmf_q: q("HMF Q"),
            lmf_gain: gain("LMF Gain"),
            lmf_freq: freq("LMF Freq", 600.0, 200.0, 2500.0, None),
            lmf_q: q("LMF Q"),
            lf_gain: gain("LF Gain"),
            lf_freq: freq("LF Freq", 100.0, 30.0, 450.0, None),
            lf_bell: BoolParam::new("LF Bell", false),
            eq_bypass: BoolParam::new("EQ Bypass", false),
            eq_dyn_sc: BoolParam::new("EQ to Dyn S-C", false),
            ratio: FloatParam::new("Ratio", 1.0, FloatRange::Skewed { min: 1.0, max: RATIO_INF, factor: FloatRange::skew_factor(-1.8) })
                .with_step_size(0.01)
                .with_value_to_string(Arc::new(|v| if v >= RATIO_INF - 0.05 { "Inf:1".into() } else { format!("{v:.2}:1") }))
                .with_string_to_value(Arc::new(|s| {
                    let t = s.trim().trim_end_matches(":1").trim();
                    if t.eq_ignore_ascii_case("inf") { Some(RATIO_INF) } else { t.parse().ok() }
                })),
            // Reversed so that turning clockwise compresses more, as on the console
            comp_threshold: FloatParam::new("Comp Threshold", 10.0, FloatRange::Reversed(&COMP_THRESHOLD_RANGE)).with_smoother(SmoothingStyle::Linear(20.0)).with_step_size(0.1).with_unit(" dB"),
            comp_release: release("Comp Release"),
            comp_fast: BoolParam::new("Comp Fast Attack", false),
            exp_threshold: FloatParam::new("Exp Threshold", -30.0, FloatRange::Linear { min: -30.0, max: 10.0 }).with_step_size(0.1).with_unit(" dB"),
            exp_range: FloatParam::new("Exp Range", 0.0, FloatRange::Linear { min: 0.0, max: 40.0 }).with_step_size(0.1).with_unit(" dB"),
            exp_release: release("Exp Release"),
            exp_fast: BoolParam::new("Exp Fast Attack", false),
            gate: BoolParam::new("Gate", false),
            dyn_bypass: BoolParam::new("Dyn Bypass", false),
            dyn_ch_out: BoolParam::new("Dyn to Ch Out", false),
            input: FloatParam::new("Input Trim", 0.0, FloatRange::Linear { min: -18.0, max: 18.0 }).with_smoother(SmoothingStyle::Linear(20.0)).with_step_size(0.1).with_unit(" dB"),
            output: FloatParam::new("Output", 0.0, FloatRange::Linear { min: -24.0, max: 12.0 }).with_smoother(SmoothingStyle::Linear(20.0)).with_step_size(0.1).with_unit(" dB"),
            phase: BoolParam::new("Phase Reverse", false),
            analog: BoolParam::new("Analogue", true),
            meter: EnumParam::new("Meter", MeterSource::Output),
            bypass: BoolParam::new("Bypass", false),
        }
    }
}
