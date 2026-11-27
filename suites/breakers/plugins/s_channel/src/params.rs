//! S-Channel parameters. Parameter IDs are stored in projects and presets: never change one
//! after release.
//!
//! Each module's settings exist twice, once per side (left or mid as side 1, right or side as
//! side 2, see [`SideParams`]); the module switches, stereo modes, links and the master
//! section exist once.

use breakers_dsp::session::{self as dsp, MINUS_INF_DB, ORDERS, RATIO_INF};
use nice_plug::prelude::*;
use std::sync::Arc;

fn freq_text(v: f32) -> String {
    if v < 1000.0 { format!("{v:.0} Hz") } else { format!("{:.2} kHz", v / 1000.0) }
}

fn parse_freq(s: &str) -> Option<f32> {
    let t = s.trim().to_ascii_lowercase();
    if let Some(k) = t.strip_suffix("khz").or_else(|| t.strip_suffix('k')) {
        k.trim().parse::<f32>().ok().map(|v| v * 1000.0)
    } else {
        t.trim_end_matches("hz").trim().parse().ok()
    }
}

fn freq(name: String, min: f32, max: f32, default: f32) -> FloatParam {
    FloatParam::new(name, default, FloatRange::Skewed { min, max, factor: FloatRange::skew_factor(-2.2) })
        .with_smoother(SmoothingStyle::Logarithmic(20.0))
        .with_value_to_string(Arc::new(freq_text))
        .with_string_to_value(Arc::new(parse_freq))
}

fn db(name: String, min: f32, max: f32, default: f32) -> FloatParam {
    FloatParam::new(name, default, FloatRange::Linear { min, max })
        .with_smoother(SmoothingStyle::Linear(20.0))
        .with_step_size(0.1)
        .with_unit(" dB")
}

/// A level that reads minus infinity at its bottom.
fn db_inf(name: String, max: f32, default: f32) -> FloatParam {
    FloatParam::new(name, default, FloatRange::Linear { min: MINUS_INF_DB, max })
        .with_smoother(SmoothingStyle::Linear(20.0))
        .with_step_size(0.1)
        .with_value_to_string(Arc::new(|v| if v <= MINUS_INF_DB + 0.01 { "-inf dB".to_owned() } else { format!("{v:.1} dB") }))
        .with_string_to_value(Arc::new(|s| {
            let t = s.trim().trim_end_matches("dB").trim().to_ascii_lowercase();
            if t.contains("inf") { Some(MINUS_INF_DB) } else { t.parse().ok() }
        }))
}

/// A fader: minus infinity to +12 dB, with most of the travel above -30 dB.
fn fader(name: &str) -> FloatParam {
    FloatParam::new(name, 0.0, FloatRange::Skewed { min: MINUS_INF_DB, max: 12.0, factor: FloatRange::skew_factor(1.6) })
        .with_smoother(SmoothingStyle::Linear(20.0))
        .with_step_size(0.1)
        .with_value_to_string(Arc::new(|v| if v <= MINUS_INF_DB + 0.01 { "-inf dB".to_owned() } else { format!("{v:.1} dB") }))
        .with_string_to_value(Arc::new(|s| {
            let t = s.trim().trim_end_matches("dB").trim().to_ascii_lowercase();
            if t.contains("inf") { Some(MINUS_INF_DB) } else { t.parse().ok() }
        }))
}

fn ms(name: String, min: f32, max: f32, default: f32) -> FloatParam {
    FloatParam::new(name, default, FloatRange::Skewed { min, max, factor: FloatRange::skew_factor(-2.0) })
        .with_value_to_string(Arc::new(|v| if v < 10.0 { format!("{v:.1} ms") } else if v < 1000.0 { format!("{v:.0} ms") } else { format!("{:.2} s", v / 1000.0) }))
        .with_string_to_value(Arc::new(|s| {
            let t = s.trim().to_ascii_lowercase();
            if let Some(sec) = t.strip_suffix("ms") {
                sec.trim().parse().ok()
            } else if let Some(sec) = t.strip_suffix('s') {
                sec.trim().parse::<f32>().ok().map(|v| v * 1000.0)
            } else {
                t.parse().ok()
            }
        }))
}

fn percent(name: String, default: f32) -> FloatParam {
    FloatParam::new(name, default, FloatRange::Linear { min: 0.0, max: 100.0 }).with_smoother(SmoothingStyle::Linear(20.0)).with_step_size(0.1).with_unit(" %")
}

fn q(name: String) -> FloatParam {
    FloatParam::new(name, 1.0, FloatRange::Skewed { min: 0.2, max: 10.0, factor: FloatRange::skew_factor(-1.8) })
        .with_smoother(SmoothingStyle::Logarithmic(20.0))
        .with_value_to_string(Arc::new(|v| format!("{v:.2}")))
}

#[derive(Enum, Debug, Clone, Copy, PartialEq)]
pub enum StereoMode {
    #[name = "Stereo"]
    Stereo,
    #[name = "Duo"]
    Duo,
    #[name = "M/S"]
    MidSide,
}

impl StereoMode {
    pub fn dsp(self) -> dsp::StereoMode {
        match self {
            Self::Stereo => dsp::StereoMode::Stereo,
            Self::Duo => dsp::StereoMode::Duo,
            Self::MidSide => dsp::StereoMode::MidSide,
        }
    }
}

#[derive(Enum, Debug, Clone, Copy, PartialEq)]
pub enum SatType {
    Odd,
    Even,
    Heavy,
    Crush,
}

#[derive(Enum, Debug, Clone, Copy, PartialEq)]
pub enum Slope {
    #[name = "6 dB/oct"]
    S6,
    #[name = "12 dB/oct"]
    S12,
    #[name = "18 dB/oct"]
    S18,
    #[name = "24 dB/oct"]
    S24,
}

#[derive(Enum, Debug, Clone, Copy, PartialEq)]
pub enum Thump {
    #[name = "2 dB"]
    Two,
    #[name = "4 dB"]
    Four,
}

#[derive(Enum, Debug, Clone, Copy, PartialEq)]
pub enum GateMode {
    Gate,
    #[name = "Expander"]
    Exp,
}

#[derive(Enum, Debug, Clone, Copy, PartialEq)]
pub enum DsShape {
    #[name = "Low Shelf"]
    LowShelf,
    Bell,
    Narrow,
    #[name = "High Shelf"]
    HighShelf,
}

#[derive(Enum, Debug, Clone, Copy, PartialEq)]
pub enum CompType {
    #[name = "VCA"]
    Vca,
    #[name = "FET"]
    Fet,
    #[name = "OPT"]
    Opt,
    #[name = "SOFT"]
    Soft,
}

#[derive(Enum, Debug, Clone, Copy, PartialEq)]
pub enum Monitor {
    Stereo,
    Mono,
    #[name = "Left"]
    Left,
    #[name = "Right"]
    Right,
    #[name = "Mid"]
    Mid,
    #[name = "Side"]
    Side,
}

#[derive(Enum, Debug, Clone, Copy, PartialEq)]
pub enum VuSource {
    #[name = "Input"]
    Input,
    #[name = "Gain Reduction"]
    Gr,
    #[name = "Output"]
    Output,
}

/// One DS band of one side.
#[derive(Params)]
pub struct DsBandParams {
    #[id = "on"]
    pub on: BoolParam,
    #[id = "shape"]
    pub shape: EnumParam<DsShape>,
    #[id = "freq"]
    pub freq: FloatParam,
    #[id = "thr"]
    pub threshold: FloatParam,
    #[id = "listen"]
    pub listen: BoolParam,
}

impl DsBandParams {
    fn new(band: usize, side: &str, shape: DsShape, f: f32) -> Self {
        let n = |what: &str| format!("DS {band} {what} {side}");
        Self {
            on: BoolParam::new(n("On"), true),
            shape: EnumParam::new(n("Shape"), shape),
            freq: freq(n("Frequency"), 20.0, 20_000.0, f),
            threshold: db(n("Threshold"), -48.0, 0.0, 0.0),
            listen: BoolParam::new(n("Listen"), false),
        }
    }
}

/// One EQ band of one side. `kind` is 0 = resonant shelf, 1 = shelf, 2 = parametric (High,
/// Low) or 0 = wide, 1 = narrow, 2 = parametric (Mid, Tone).
#[derive(Params)]
pub struct EqBandParams {
    #[id = "on"]
    pub on: BoolParam,
    #[id = "type"]
    pub kind: IntParam,
    #[id = "gain"]
    pub gain: FloatParam,
    #[id = "freq"]
    pub freq: FloatParam,
    #[id = "q"]
    pub q: FloatParam,
}

impl EqBandParams {
    fn new(band: &str, side: &str, shelf: bool, f: f32) -> Self {
        let n = |what: &str| format!("EQ {band} {what} {side}");
        let names: &'static [&'static str] = if shelf { &["Resonant Shelf", "Shelf", "Parametric"] } else { &["Wide", "Narrow", "Parametric"] };
        Self {
            on: BoolParam::new(n("On"), true),
            kind: IntParam::new(n("Type"), if shelf { 1 } else { 0 }, IntRange::Linear { min: 0, max: 2 })
                .with_value_to_string(Arc::new(move |v| names[v.clamp(0, 2) as usize].to_owned()))
                .with_string_to_value(Arc::new(move |s| names.iter().position(|n| n.eq_ignore_ascii_case(s.trim())).map(|i| i as i32))),
            gain: db(n("Gain"), -18.0, 18.0, 0.0),
            freq: freq(n("Frequency"), 20.0, 20_000.0, f),
            q: q(n("Q")),
        }
    }
}

/// Everything one side (left or mid, right or side) of the five modules has.
#[derive(Params)]
pub struct SideParams {
    // Pre
    #[id = "pre_sat_on"]
    pub sat_on: BoolParam,
    #[id = "pre_sat"]
    pub sat: FloatParam,
    #[id = "pre_sat_type"]
    pub sat_type: EnumParam<SatType>,
    #[id = "pre_hp_on"]
    pub hp_on: BoolParam,
    #[id = "pre_hp_freq"]
    pub hp_freq: FloatParam,
    #[id = "pre_hp_slope"]
    pub hp_slope: EnumParam<Slope>,
    #[id = "pre_hp_res"]
    pub hp_res: FloatParam,
    #[id = "pre_lp_on"]
    pub lp_on: BoolParam,
    #[id = "pre_lp_freq"]
    pub lp_freq: FloatParam,
    #[id = "pre_lp_slope"]
    pub lp_slope: EnumParam<Slope>,
    #[id = "pre_lp_res"]
    pub lp_res: FloatParam,
    #[id = "pre_thump_on"]
    pub thump_on: BoolParam,
    #[id = "pre_thump"]
    pub thump: EnumParam<Thump>,

    // Gate
    #[id = "gate_mode"]
    pub gate_mode: EnumParam<GateMode>,
    #[id = "gate_thr"]
    pub gate_threshold: FloatParam,
    #[id = "gate_floor"]
    pub gate_floor: FloatParam,
    #[id = "gate_close"]
    pub gate_close: FloatParam,
    #[id = "gate_att"]
    pub gate_attack: FloatParam,
    #[id = "gate_rel"]
    pub gate_release: FloatParam,
    #[id = "gate_sc_hp"]
    pub gate_sc_hp: FloatParam,
    #[id = "gate_sc_lp"]
    pub gate_sc_lp: FloatParam,

    // DS
    #[nested(id_prefix = "ds1", group = "DS 1")]
    pub ds1: DsBandParams,
    #[nested(id_prefix = "ds2", group = "DS 2")]
    pub ds2: DsBandParams,

    // EQ
    #[nested(id_prefix = "eq_hi", group = "EQ High")]
    pub eq_high: EqBandParams,
    #[nested(id_prefix = "eq_mid", group = "EQ Mid")]
    pub eq_mid: EqBandParams,
    #[nested(id_prefix = "eq_tone", group = "EQ Tone")]
    pub eq_tone: EqBandParams,
    #[nested(id_prefix = "eq_lo", group = "EQ Low")]
    pub eq_low: EqBandParams,

    // Comp
    #[id = "comp_type"]
    pub comp_type: EnumParam<CompType>,
    #[id = "comp_thr"]
    pub comp_threshold: FloatParam,
    #[id = "comp_ratio"]
    pub comp_ratio: FloatParam,
    #[id = "comp_att"]
    pub comp_attack: FloatParam,
    #[id = "comp_rel"]
    pub comp_release: FloatParam,
    #[id = "comp_mix"]
    pub comp_mix: FloatParam,
    #[id = "comp_out"]
    pub comp_output: FloatParam,
    #[id = "comp_ls_on"]
    pub comp_ls_on: BoolParam,
    #[id = "comp_ls_gain"]
    pub comp_ls_gain: FloatParam,
    #[id = "comp_ls_freq"]
    pub comp_ls_freq: FloatParam,
    #[id = "comp_bell_on"]
    pub comp_bell_on: BoolParam,
    #[id = "comp_bell_gain"]
    pub comp_bell_gain: FloatParam,
    #[id = "comp_bell_freq"]
    pub comp_bell_freq: FloatParam,
    #[id = "comp_hp_on"]
    pub comp_hp_on: BoolParam,
    #[id = "comp_hp_freq"]
    pub comp_hp_freq: FloatParam,
    #[id = "comp_listen"]
    pub comp_listen: BoolParam,
}

impl SideParams {
    fn new(side: &str) -> Self {
        let n = |what: &str| format!("{what} {side}");
        Self {
            sat_on: BoolParam::new(n("Pre Saturation On"), false),
            sat: percent(n("Pre Saturation"), 0.0),
            sat_type: EnumParam::new(n("Pre Saturation Type"), SatType::Odd),
            hp_on: BoolParam::new(n("Pre HP On"), false),
            hp_freq: freq(n("Pre HP Frequency"), 20.0, 20_000.0, 20.0),
            hp_slope: EnumParam::new(n("Pre HP Slope"), Slope::S12),
            hp_res: FloatParam::new(n("Pre HP Resonance"), 1.0, FloatRange::Skewed { min: 0.1, max: 4.0, factor: FloatRange::skew_factor(-1.0) }).with_value_to_string(Arc::new(|v| format!("{v:.2}"))),
            lp_on: BoolParam::new(n("Pre LP On"), false),
            lp_freq: freq(n("Pre LP Frequency"), 20.0, 20_000.0, 20_000.0),
            lp_slope: EnumParam::new(n("Pre LP Slope"), Slope::S12),
            lp_res: FloatParam::new(n("Pre LP Resonance"), 1.0, FloatRange::Skewed { min: 0.1, max: 4.0, factor: FloatRange::skew_factor(-1.0) }).with_value_to_string(Arc::new(|v| format!("{v:.2}"))),
            thump_on: BoolParam::new(n("Pre Thump On"), false),
            thump: EnumParam::new(n("Pre Thump"), Thump::Two),

            gate_mode: EnumParam::new(n("Gate Mode"), GateMode::Gate),
            gate_threshold: db_inf(n("Gate Threshold"), 0.0, MINUS_INF_DB),
            gate_floor: db(n("Gate Floor"), -60.0, 0.0, -60.0),
            gate_close: db(n("Gate Close"), -48.0, 0.0, 0.0),
            gate_attack: ms(n("Gate Attack"), 0.1, 1000.0, 1.0),
            gate_release: ms(n("Gate Release"), 1.0, 10_000.0, 150.0),
            gate_sc_hp: freq(n("Gate SC HP"), 20.0, 15_000.0, 20.0),
            gate_sc_lp: freq(n("Gate SC LP"), 20.0, 15_000.0, 15_000.0),

            ds1: DsBandParams::new(1, side, DsShape::HighShelf, 6000.0),
            ds2: DsBandParams::new(2, side, DsShape::Bell, 3000.0),

            eq_high: EqBandParams::new("High", side, true, 8000.0),
            eq_mid: EqBandParams::new("Mid", side, false, 2000.0),
            eq_tone: EqBandParams::new("Tone", side, false, 500.0),
            eq_low: EqBandParams::new("Low", side, true, 100.0),

            comp_type: EnumParam::new(n("Comp Type"), CompType::Vca),
            comp_threshold: db(n("Comp Threshold"), -50.0, 0.0, 0.0),
            comp_ratio: FloatParam::new(n("Comp Ratio"), 4.0, FloatRange::Skewed { min: 1.0, max: RATIO_INF, factor: FloatRange::skew_factor(-2.2) })
                .with_smoother(SmoothingStyle::Logarithmic(20.0))
                .with_value_to_string(Arc::new(|v| if v >= RATIO_INF - 0.01 { "inf:1".to_owned() } else if v < 10.0 { format!("{v:.2}:1") } else { format!("{v:.1}:1") }))
                .with_string_to_value(Arc::new(|s| {
                    let t = s.trim().trim_end_matches(":1").trim().to_ascii_lowercase();
                    if t.contains("inf") { Some(RATIO_INF) } else { t.parse().ok() }
                })),
            comp_attack: ms(n("Comp Attack"), 0.4, 150.0, 10.0),
            comp_release: ms(n("Comp Release"), 50.0, 5000.0, 200.0),
            comp_mix: percent(n("Comp Mix"), 100.0),
            comp_output: db(n("Comp Output"), -12.0, 12.0, 0.0),
            comp_ls_on: BoolParam::new(n("Comp SC Low Shelf On"), false),
            comp_ls_gain: db(n("Comp SC Low Shelf Gain"), -18.0, 18.0, 0.0),
            comp_ls_freq: freq(n("Comp SC Low Shelf Frequency"), 20.0, 20_000.0, 100.0),
            comp_bell_on: BoolParam::new(n("Comp SC Bell On"), false),
            comp_bell_gain: db(n("Comp SC Bell Gain"), -18.0, 18.0, 0.0),
            comp_bell_freq: freq(n("Comp SC Bell Frequency"), 20.0, 20_000.0, 1000.0),
            comp_hp_on: BoolParam::new(n("Comp SC HP On"), false),
            comp_hp_freq: freq(n("Comp SC HP Frequency"), 20.0, 20_000.0, 80.0),
            comp_listen: BoolParam::new(n("Comp SC Listen"), false),
        }
    }
}

/// A module's switches.
#[derive(Params)]
pub struct ModuleParams {
    #[id = "on"]
    pub on: BoolParam,
    #[id = "mode"]
    pub mode: EnumParam<StereoMode>,
    /// The expanded view's sides move together.
    #[id = "link"]
    pub link: BoolParam,
}

impl ModuleParams {
    fn new(name: &str) -> Self {
        Self {
            on: BoolParam::new(format!("{name} On"), false),
            mode: EnumParam::new(format!("{name} Stereo Mode"), StereoMode::Stereo),
            link: BoolParam::new(format!("{name} Link"), true),
        }
    }
}

#[derive(Params)]
pub struct SChannelParams {
    /// Side 1: left (or mid in M/S).
    #[nested(id_prefix = "a", group = "Left or Mid")]
    pub a: SideParams,
    /// Side 2: right (or side in M/S).
    #[nested(id_prefix = "b", group = "Right or Side")]
    pub b: SideParams,

    #[nested(id_prefix = "pre", group = "Pre")]
    pub pre: ModuleParams,
    #[nested(id_prefix = "gate", group = "Gate")]
    pub gate: ModuleParams,
    #[nested(id_prefix = "ds", group = "DS")]
    pub ds: ModuleParams,
    #[nested(id_prefix = "eq", group = "EQ")]
    pub eq: ModuleParams,
    #[nested(id_prefix = "comp", group = "Comp")]
    pub comp: ModuleParams,

    #[id = "gate_filters"]
    pub gate_filters: BoolParam,
    #[id = "gate_ext"]
    pub gate_ext: BoolParam,
    /// The gate's side-chain HP and LP move together (a band-pass of fixed width).
    #[id = "gate_sc_link"]
    pub gate_sc_link: BoolParam,
    #[id = "ds_ext"]
    pub ds_ext: BoolParam,
    #[id = "ds_out"]
    pub ds_output: FloatParam,
    #[id = "comp_filters"]
    pub comp_filters: BoolParam,
    #[id = "comp_ext"]
    pub comp_ext: BoolParam,

    /// The module order, an index into the 120 possible orders (0 = Pre, Gate, DS, EQ, Comp).
    #[id = "order"]
    pub order: IntParam,

    #[id = "in_l"]
    pub input_l: FloatParam,
    #[id = "in_r"]
    pub input_r: FloatParam,
    #[id = "out_l"]
    pub output_l: FloatParam,
    #[id = "out_r"]
    pub output_r: FloatParam,
    #[id = "fader_link"]
    pub fader_link: BoolParam,
    #[id = "phase_l"]
    pub phase_l: BoolParam,
    #[id = "phase_r"]
    pub phase_r: BoolParam,
    #[id = "limit_on"]
    pub limit_on: BoolParam,
    #[id = "limit"]
    pub limit: FloatParam,
    #[id = "monitor"]
    pub monitor: EnumParam<Monitor>,
    #[id = "vu_src"]
    pub vu_source: EnumParam<VuSource>,
    /// The level that reads 0 VU, 4 to 26 dB below full scale.
    #[id = "vu_trim"]
    pub vu_trim: FloatParam,
    #[id = "bypass"]
    pub bypass: BoolParam,

    /// The editor window's size in this instance, saved with the project.
    #[persist = "editor-size"]
    pub window: craft_gui::window::Remembered,
}

impl Default for SChannelParams {
    fn default() -> Self {
        Self {
            window: Default::default(),
            a: SideParams::new("L/M"),
            b: SideParams::new("R/S"),
            pre: ModuleParams::new("Pre"),
            gate: ModuleParams::new("Gate"),
            ds: ModuleParams::new("DS"),
            eq: ModuleParams::new("EQ"),
            comp: ModuleParams::new("Comp"),
            gate_filters: BoolParam::new("Gate SC Filters", false),
            gate_ext: BoolParam::new("Gate External SC", false),
            gate_sc_link: BoolParam::new("Gate SC Filter Link", false),
            ds_ext: BoolParam::new("DS External SC", false),
            ds_output: db("DS Output".into(), -12.0, 12.0, 0.0),
            comp_filters: BoolParam::new("Comp SC Filters", false),
            comp_ext: BoolParam::new("Comp External SC", false),
            order: IntParam::new("Module Order", 0, IntRange::Linear { min: 0, max: ORDERS as i32 - 1 }),
            input_l: fader("Input L"),
            input_r: fader("Input R"),
            output_l: fader("Output L"),
            output_r: fader("Output R"),
            fader_link: BoolParam::new("Fader Link", true),
            phase_l: BoolParam::new("Phase L", false),
            phase_r: BoolParam::new("Phase R", false),
            limit_on: BoolParam::new("Limiter On", false),
            limit: db("Limiter Threshold".into(), -30.0, 0.0, 0.0),
            monitor: EnumParam::new("Monitor", Monitor::Stereo),
            vu_source: EnumParam::new("VU Source", VuSource::Output),
            vu_trim: FloatParam::new("VU Trim", 18.0, FloatRange::Linear { min: 4.0, max: 26.0 }).with_step_size(0.5).with_unit(" dB"),
            bypass: BoolParam::new("Bypass", false),
        }
    }
}

impl SChannelParams {
    /// The module switches in [`dsp::MODULES`] order.
    pub fn modules(&self) -> [&ModuleParams; 5] {
        [&self.pre, &self.gate, &self.ds, &self.eq, &self.comp]
    }
}
