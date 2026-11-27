//! B-Reverb parameters. Parameter IDs are stored in projects and presets: never change one
//! after release.

use nice_plug::prelude::*;
use serde::{Deserialize, Serialize};
use std::sync::{Arc, RwLock};

#[derive(Enum, Debug, Clone, Copy, PartialEq)]
pub enum PredelayMode {
    Free,
    Sync,
}

#[derive(Enum, Debug, Clone, Copy, PartialEq)]
pub enum TimeFilterMode {
    Damping,
    Envelope,
    #[name = "LFO"]
    Lfo,
}

#[derive(Enum, Debug, Clone, Copy, PartialEq)]
pub enum ResoType {
    #[name = "Reso LPF"]
    LowPass,
    #[name = "Reso HPF"]
    HighPass,
}

#[derive(Enum, Debug, Clone, Copy, PartialEq)]
pub enum DynamicsMode {
    Duck,
    Comp,
    #[name = "DeEss"]
    DeEss,
}

#[derive(Enum, Debug, Clone, Copy, PartialEq)]
pub enum TempoSource {
    Host,
    Internal,
}

#[derive(Enum, Debug, Clone, Copy, PartialEq)]
pub enum Digital {
    Off,
    #[name = "12 bit"]
    Bits12,
    #[name = "8 bit"]
    Bits8,
}

/// Input echo patterns.
#[derive(Enum, Debug, Clone, Copy, PartialEq)]
pub enum EchoType {
    #[name = "Slap 16th"]
    Slap16,
    #[name = "2Tap 8th"]
    Two8,
    #[name = "3Tap 8th"]
    Three8,
    #[name = "4Tap 16th"]
    Four16,
    #[name = "4Tap Dotted"]
    FourDotted,
    #[name = "6Tap 8th FB"]
    Six8,
    #[name = "6Tap Triplet"]
    SixTriplet,
}

/// Pre-delay note values (fractions of a whole note).
pub const PREDELAY_NOTES: &[(&str, f32)] = &[
    ("1/2", 1.0 / 2.0),
    ("3/8", 3.0 / 8.0),
    ("1/3", 1.0 / 3.0),
    ("1/4", 1.0 / 4.0),
    ("3/16", 3.0 / 16.0),
    ("1/6", 1.0 / 6.0),
    ("1/8", 1.0 / 8.0),
    ("3/32", 3.0 / 32.0),
    ("1/12", 1.0 / 12.0),
    ("1/16", 1.0 / 16.0),
    ("3/64", 3.0 / 64.0),
    ("1/24", 1.0 / 24.0),
    ("1/32", 1.0 / 32.0),
    ("3/128", 3.0 / 128.0),
    ("1/48", 1.0 / 48.0),
    ("1/64", 1.0 / 64.0),
    ("3/256", 3.0 / 256.0),
    ("1/96", 1.0 / 96.0),
    ("1/128", 1.0 / 128.0),
];

/// Time filter LFO note values (fractions of a whole note).
pub const LFO_NOTES: &[(&str, f32)] = &[
    ("4/1", 4.0),
    ("3/1", 3.0),
    ("2/1", 2.0),
    ("1/1", 1.0),
    ("1/2", 1.0 / 2.0),
    ("3/8", 3.0 / 8.0),
    ("1/3", 1.0 / 3.0),
    ("1/4", 1.0 / 4.0),
    ("3/16", 3.0 / 16.0),
    ("1/6", 1.0 / 6.0),
    ("1/8", 1.0 / 8.0),
    ("3/32", 3.0 / 32.0),
    ("1/12", 1.0 / 12.0),
    ("1/16", 1.0 / 16.0),
    ("3/64", 3.0 / 64.0),
    ("1/24", 1.0 / 24.0),
    ("1/32", 1.0 / 32.0),
];

pub const MAX_TIME: f32 = 12.0;
/// Echo levels at the minimum are off.
pub const ECHO_OFF_DB: f32 = -60.0;

/// Editor state saved with the project (not part of presets).
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct ViewSettings {
    pub expanded: bool,
    /// Seconds shown in the envelope display.
    pub zoom: f32,
}

impl Default for ViewSettings {
    fn default() -> Self {
        Self { expanded: false, zoom: 6.0 }
    }
}

fn list_param(name: &str, list: &'static [(&'static str, f32)], default: usize) -> IntParam {
    IntParam::new(name, default as i32, IntRange::Linear { min: 0, max: list.len() as i32 - 1 })
        .with_value_to_string(Arc::new(move |v| list[v.clamp(0, list.len() as i32 - 1) as usize].0.to_owned()))
        .with_string_to_value(Arc::new(move |s| list.iter().position(|(n, _)| n.eq_ignore_ascii_case(s.trim())).map(|i| i as i32)))
}

fn freq(name: &str, default: f32, min: f32, max: f32) -> FloatParam {
    FloatParam::new(name, default, FloatRange::Skewed { min, max, factor: FloatRange::skew_factor(-2.0) })
        .with_value_to_string(Arc::new(|v| craft_dsp::units::format_freq(v as f64)))
        .with_string_to_value(Arc::new(|s| craft_dsp::units::parse_freq(s).map(|f| f as f32)))
}

fn gain(name: &str, default: f32, min: f32, max: f32) -> FloatParam {
    FloatParam::new(name, default, FloatRange::Linear { min, max }).with_step_size(0.1).with_unit(" dB")
}

fn amount(name: &str, default: f32, max: f32) -> FloatParam {
    FloatParam::new(name, default, FloatRange::Linear { min: 0.0, max }).with_step_size(if max > 10.0 { 0.1 } else { 0.01 })
}

fn echo_level(name: &str, default: f32) -> FloatParam {
    FloatParam::new(name, default, FloatRange::Linear { min: ECHO_OFF_DB, max: 0.0 })
        .with_step_size(0.1)
        .with_value_to_string(Arc::new(|v| if v <= ECHO_OFF_DB + 0.05 { "Off".into() } else { format!("{v:.1} dB") }))
        .with_string_to_value(Arc::new(|s| if s.trim().eq_ignore_ascii_case("off") { Some(ECHO_OFF_DB) } else { craft_dsp::units::parse_db(s).map(|v| v as f32) }))
}

fn ratio(name: &str, default: f32) -> FloatParam {
    FloatParam::new(name, default, FloatRange::Linear { min: 0.1, max: 2.0 })
        .with_step_size(0.01)
        .with_value_to_string(Arc::new(|v| format!("x{v:.2}")))
        .with_string_to_value(Arc::new(|s| s.trim().trim_start_matches(['x', 'X']).parse().ok()))
}

fn percent(name: &str, default: f32) -> FloatParam {
    FloatParam::new(name, default, FloatRange::Linear { min: 0.0, max: 100.0 }).with_step_size(0.1).with_unit("%")
}

#[derive(Params)]
pub struct BReverbParams {
    // Main
    #[id = "pre_mode"]
    pub predelay_mode: EnumParam<PredelayMode>,
    #[id = "predelay"]
    pub predelay: FloatParam,
    #[id = "pre_note"]
    pub predelay_note: IntParam,
    #[id = "buildup"]
    pub buildup: FloatParam,
    #[id = "size"]
    pub size: FloatParam,
    #[id = "time"]
    pub time: FloatParam,
    #[id = "er_select"]
    pub er_select: IntParam,
    #[id = "balance"]
    pub balance: FloatParam,
    #[id = "mix"]
    pub mix: FloatParam,
    #[id = "output"]
    pub output: FloatParam,
    #[id = "reverse"]
    pub reverse: BoolParam,

    // Decay envelope
    #[id = "x_time"]
    pub x_time: FloatParam,
    #[id = "x_gain"]
    pub x_gain: FloatParam,
    #[id = "density"]
    pub density: FloatParam,

    // Input echoes
    #[id = "ie_on"]
    pub ie_on: BoolParam,
    #[id = "ie_type"]
    pub ie_type: EnumParam<EchoType>,
    #[id = "ie_discrete"]
    pub ie_discrete: FloatParam,
    #[id = "ie_diffused"]
    pub ie_diffused: FloatParam,

    // Output echoes
    #[id = "oe_on"]
    pub oe_on: BoolParam,
    #[id = "oe_amount"]
    pub oe_amount: FloatParam,
    #[id = "oe_size"]
    pub oe_size: FloatParam,
    #[id = "oe_tone"]
    pub oe_tone: FloatParam,

    // Dynamics
    #[id = "dyn_on"]
    pub dyn_on: BoolParam,
    #[id = "dyn_mode"]
    pub dyn_mode: EnumParam<DynamicsMode>,
    #[id = "dyn_thresh"]
    pub dyn_threshold: FloatParam,
    #[id = "dyn_recovery"]
    pub dyn_recovery: FloatParam,
    #[id = "dyn_range"]
    pub dyn_range: FloatParam,

    // EQ
    #[id = "er_freq"]
    pub er_freq: FloatParam,
    #[id = "er_gain"]
    pub er_gain: FloatParam,
    #[id = "ls_on"]
    pub ls_on: BoolParam,
    #[id = "ls_freq"]
    pub ls_freq: FloatParam,
    #[id = "ls_gain"]
    pub ls_gain: FloatParam,
    #[id = "lb_on"]
    pub lb_on: BoolParam,
    #[id = "lb_freq"]
    pub lb_freq: FloatParam,
    #[id = "lb_gain"]
    pub lb_gain: FloatParam,
    #[id = "lb_q"]
    pub lb_q: FloatParam,
    #[id = "hb_on"]
    pub hb_on: BoolParam,
    #[id = "hb_freq"]
    pub hb_freq: FloatParam,
    #[id = "hb_gain"]
    pub hb_gain: FloatParam,
    #[id = "hb_q"]
    pub hb_q: FloatParam,
    #[id = "hs_on"]
    pub hs_on: BoolParam,
    #[id = "hs_freq"]
    pub hs_freq: FloatParam,
    #[id = "hs_gain"]
    pub hs_gain: FloatParam,

    // Time filters
    #[id = "tf_mode"]
    pub tf_mode: EnumParam<TimeFilterMode>,
    #[id = "lf_cutoff"]
    pub lf_cutoff: FloatParam,
    #[id = "lf_ratio"]
    pub lf_ratio: FloatParam,
    #[id = "hf_cutoff"]
    pub hf_cutoff: FloatParam,
    #[id = "hf_ratio"]
    pub hf_ratio: FloatParam,
    #[id = "rf_f1"]
    pub rf_f1: FloatParam,
    #[id = "rf_f2"]
    pub rf_f2: FloatParam,
    #[id = "rf_type"]
    pub rf_type: EnumParam<ResoType>,
    #[id = "rf_q"]
    pub rf_q: FloatParam,
    #[id = "rf_mix"]
    pub rf_mix: FloatParam,
    #[id = "rf_flip"]
    pub rf_flip: BoolParam,
    #[id = "env_attack"]
    pub env_attack: FloatParam,
    #[id = "env_decay"]
    pub env_decay: FloatParam,
    #[id = "lfo_sync"]
    pub lfo_sync: BoolParam,
    #[id = "lfo_rate"]
    pub lfo_rate: FloatParam,
    #[id = "lfo_note"]
    pub lfo_note: IntParam,

    // Modulation
    #[id = "mod_on"]
    pub mod_on: BoolParam,
    #[id = "am_depth"]
    pub am_depth: FloatParam,
    #[id = "am_rate"]
    pub am_rate: FloatParam,
    #[id = "fm_mix"]
    pub fm_mix: FloatParam,

    // Global
    #[id = "drive"]
    pub drive: FloatParam,
    #[id = "tempo_src"]
    pub tempo_source: EnumParam<TempoSource>,
    #[id = "tempo"]
    pub tempo: FloatParam,
    #[id = "analog"]
    pub analog: BoolParam,
    #[id = "digital"]
    pub digital: EnumParam<Digital>,

    #[id = "bypass"]
    pub bypass: BoolParam,

    #[persist = "view"]
    pub view: Arc<RwLock<ViewSettings>>,

    /// The editor window's size in this instance, saved with the project.
    #[persist = "editor-size"]
    pub window: craft_gui::window::Remembered,
}

impl Default for BReverbParams {
    fn default() -> Self {
        Self {
            window: Default::default(),
            predelay_mode: EnumParam::new("Pre-Delay Mode", PredelayMode::Free),
            predelay: FloatParam::new("Pre-Delay", 24.0, FloatRange::Skewed { min: 0.0, max: 500.0, factor: FloatRange::skew_factor(-1.5) })
                .with_step_size(0.1)
                .with_unit(" ms"),
            predelay_note: list_param("Pre-Delay Note", PREDELAY_NOTES, 16),
            buildup: FloatParam::new("Build Up", 0.025, FloatRange::Skewed { min: 0.0, max: 2.0, factor: FloatRange::skew_factor(-1.5) })
                .with_step_size(0.001)
                .with_unit(" s"),
            size: FloatParam::new("Size", 1.0, FloatRange::Skewed { min: 0.5, max: 2.0, factor: FloatRange::skew_factor(-1.0) }).with_step_size(0.01),
            time: FloatParam::new("Reverb Time", 4.21, FloatRange::Skewed { min: 0.1, max: MAX_TIME, factor: FloatRange::skew_factor(-1.6) })
                .with_step_size(0.01)
                .with_unit(" s"),
            er_select: IntParam::new("ER Select", 5, IntRange::Linear { min: 1, max: 10 }),
            balance: amount("ER/Tail", 73.2, 100.0),
            mix: amount("Dry/Wet", 100.0, 100.0).with_smoother(SmoothingStyle::Linear(20.0)),
            output: gain("Output", 0.0, -24.0, 18.0).with_smoother(SmoothingStyle::Linear(20.0)),
            reverse: BoolParam::new("Reverse", false),

            x_time: percent("X-Time", 50.0),
            x_gain: gain("X-Gain", -60.0, -120.0, 12.0),
            density: percent("Density", 100.0),

            ie_on: BoolParam::new("Input Echoes", false),
            ie_type: EnumParam::new("Echo Type", EchoType::Six8),
            ie_discrete: echo_level("Discrete", -18.4),
            ie_diffused: echo_level("Diffused", -29.0),

            oe_on: BoolParam::new("Output Echoes", false),
            oe_amount: amount("Echo Amount", 5.81, 10.0),
            oe_size: percent("Echo Size", 65.0),
            oe_tone: amount("Echo Tone", 7.2, 10.0),

            dyn_on: BoolParam::new("Dynamics", false),
            dyn_mode: EnumParam::new("Dynamics Mode", DynamicsMode::Duck),
            dyn_threshold: FloatParam::new("Threshold", -18.0, FloatRange::Linear { min: -50.0, max: 0.0 }).with_step_size(0.1),
            dyn_recovery: FloatParam::new("Recovery", 300.0, FloatRange::Skewed { min: 30.0, max: 3000.0, factor: FloatRange::skew_factor(-2.0) })
                .with_step_size(1.0)
                .with_unit(" ms"),
            dyn_range: gain("Range", -18.0, -24.0, 0.0),

            er_freq: freq("ER Filter Freq", 2958.0, 1000.0, 14000.0),
            er_gain: gain("ER Filter Gain", -22.5, -80.0, 12.0),
            ls_on: BoolParam::new("LoShelf", false),
            ls_freq: freq("LoShelf Freq", 240.0, 20.0, 1000.0),
            ls_gain: gain("LoShelf Gain", 0.0, -80.0, 12.0),
            lb_on: BoolParam::new("LoBell", false),
            lb_freq: freq("LoBell Freq", 604.0, 60.0, 4000.0),
            lb_gain: gain("LoBell Gain", -1.0, -24.0, 12.0),
            lb_q: FloatParam::new("LoBell Q", 0.7, FloatRange::Skewed { min: 0.26, max: 6.5, factor: FloatRange::skew_factor(-1.5) }).with_step_size(0.01),
            hb_on: BoolParam::new("HiBell", false),
            hb_freq: freq("HiBell Freq", 2398.0, 1000.0, 15000.0),
            hb_gain: gain("HiBell Gain", 0.0, -24.0, 12.0),
            hb_q: FloatParam::new("HiBell Q", 0.7, FloatRange::Skewed { min: 0.26, max: 6.5, factor: FloatRange::skew_factor(-1.5) }).with_step_size(0.01),
            hs_on: BoolParam::new("HiShelf", true),
            hs_freq: freq("HiShelf Freq", 2192.0, 2000.0, 16000.0),
            hs_gain: gain("HiShelf Gain", -30.9, -80.0, 12.0),

            tf_mode: EnumParam::new("Time Filter", TimeFilterMode::Damping),
            lf_cutoff: freq("LF Cutoff", 721.0, 50.0, 1600.0),
            lf_ratio: ratio("LF Ratio", 1.2),
            hf_cutoff: freq("HF Cutoff", 3699.0, 1000.0, 15000.0),
            hf_ratio: ratio("HF Ratio", 0.89),
            rf_f1: freq("F1", 100.0, 100.0, 15000.0),
            rf_f2: freq("F2", 6695.0, 100.0, 15000.0),
            rf_type: EnumParam::new("Filter Type", ResoType::LowPass),
            rf_q: FloatParam::new("Filter Q", 1.2, FloatRange::Skewed { min: 0.5, max: 10.0, factor: FloatRange::skew_factor(-1.5) }).with_step_size(0.01),
            rf_mix: amount("Filter Mix", 100.0, 100.0),
            rf_flip: BoolParam::new("Flip", false),
            env_attack: percent("Attack Time", 0.0),
            env_decay: percent("Decay Time", 34.4),
            lfo_sync: BoolParam::new("LFO Sync", false),
            lfo_rate: FloatParam::new("LFO Rate", 2.0, FloatRange::Skewed { min: 0.1, max: 20.0, factor: FloatRange::skew_factor(-1.5) })
                .with_step_size(0.01)
                .with_unit(" Hz"),
            lfo_note: list_param("LFO Note", LFO_NOTES, 7),

            mod_on: BoolParam::new("Modulation", false),
            am_depth: amount("AM Depth", 20.0, 100.0),
            am_rate: amount("AM Rate", 20.0, 100.0),
            fm_mix: percent("FM Mix", 100.0),

            drive: amount("Drive", 0.0, 100.0),
            tempo_source: EnumParam::new("Tempo Source", TempoSource::Host),
            tempo: FloatParam::new("Tempo", 120.0, FloatRange::Linear { min: 40.0, max: 240.0 }).with_step_size(0.1).with_unit(" BPM"),
            analog: BoolParam::new("Analog", false),
            digital: EnumParam::new("Digital", Digital::Off),

            bypass: BoolParam::new("Bypass", false),
            view: Arc::new(RwLock::new(ViewSettings::default())),
        }
    }
}
