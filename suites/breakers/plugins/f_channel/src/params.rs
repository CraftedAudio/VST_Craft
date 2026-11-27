//! F-Channel parameters. Parameter IDs are stored in projects and presets: never change one
//! after release.

use breakers_dsp::florence::{BandKind, ScKind, MINUS_INF_DB};
use nice_plug::prelude::*;
use std::sync::Arc;

/// Band defaults: type index, frequency, Q.
const BAND_DEFAULTS: [(i32, f32, f32); 4] = [(3, 60.0, 0.9), (0, 250.0, 1.0), (0, 1325.0, 1.0), (1, 8000.0, 0.9)];

pub fn kind_name(kind: BandKind) -> &'static str {
    match kind {
        BandKind::Bell => "Bell",
        BandKind::LowShelf => "Low Shelf",
        BandKind::LowResShelf => "Low Res Shelf",
        BandKind::HighPass => "High Pass",
        BandKind::HighShelf => "High Shelf",
        BandKind::HighResShelf => "High Res Shelf",
        BandKind::LowPass => "Low Pass",
    }
}

fn freq(name: &str, default: f32) -> FloatParam {
    FloatParam::new(name, default, FloatRange::Skewed { min: 16.0, max: 21_357.0, factor: FloatRange::skew_factor(-2.2) })
        .with_smoother(SmoothingStyle::Logarithmic(20.0))
        .with_value_to_string(Arc::new(|v| if v >= 1000.0 { format!("{:.2} kHz", v / 1000.0) } else { format!("{v:.0} Hz") }))
        .with_string_to_value(Arc::new(|s| {
            let t = s.trim().to_ascii_lowercase();
            let (num, k) = if let Some(v) = t.strip_suffix("khz") { (v, 1000.0) } else if let Some(v) = t.strip_suffix('k') { (v, 1000.0) } else { (t.trim_end_matches("hz"), 1.0) };
            num.trim().parse::<f32>().ok().map(|v| v * k)
        }))
}

fn db(name: &str, min: f32, max: f32, default: f32) -> FloatParam {
    FloatParam::new(name, default, FloatRange::Linear { min, max })
        .with_smoother(SmoothingStyle::Linear(20.0))
        .with_step_size(0.1)
        .with_unit(" dB")
}

/// A level that reads minus infinity at its bottom.
fn db_inf(name: &str, max: f32, default: f32) -> FloatParam {
    FloatParam::new(name, default, FloatRange::Linear { min: MINUS_INF_DB, max })
        .with_smoother(SmoothingStyle::Linear(20.0))
        .with_step_size(0.1)
        .with_value_to_string(Arc::new(|v| if v <= MINUS_INF_DB + 0.01 { "-inf dB".to_owned() } else { format!("{v:.1} dB") }))
        .with_string_to_value(Arc::new(|s| {
            let t = s.trim().trim_end_matches("dB").trim().to_ascii_lowercase();
            if t.contains("inf") { Some(MINUS_INF_DB) } else { t.parse().ok() }
        }))
}

fn ms(name: &str, min: f32, max: f32, default: f32) -> FloatParam {
    FloatParam::new(name, default, FloatRange::Skewed { min, max, factor: FloatRange::skew_factor(-2.0) })
        .with_value_to_string(Arc::new(|v| if v < 10.0 { format!("{v:.1} ms") } else { format!("{v:.0} ms") }))
        .with_string_to_value(Arc::new(|s| s.trim().trim_end_matches("ms").trim().parse().ok()))
}

#[derive(Params)]
pub struct BandParams {
    #[id = "on"]
    pub on: BoolParam,
    /// Index into [`BandKind::allowed`] for this band.
    #[id = "type"]
    pub kind: IntParam,
    #[id = "freq"]
    pub freq: FloatParam,
    #[id = "gain"]
    pub gain: FloatParam,
    #[id = "q"]
    pub q: FloatParam,
    index: usize,
}

impl BandParams {
    fn new(index: usize) -> Self {
        let n = index + 1;
        let (kind, f, q) = BAND_DEFAULTS[index];
        let allowed = BandKind::allowed(index);
        Self {
            // Band 1 starts off: its default is the high-pass
            on: BoolParam::new(format!("Band {n} On"), index != 0),
            kind: IntParam::new(format!("Band {n} Type"), kind, IntRange::Linear { min: 0, max: allowed.len() as i32 - 1 })
                .with_value_to_string(Arc::new(move |v| kind_name(allowed[(v.max(0) as usize).min(allowed.len() - 1)]).to_owned()))
                .with_string_to_value(Arc::new(move |s| allowed.iter().position(|k| kind_name(*k).eq_ignore_ascii_case(s.trim())).map(|i| i as i32))),
            freq: freq(&format!("Band {n} Freq"), f),
            gain: db(&format!("Band {n} Gain"), -18.0, 18.0, 0.0),
            q: FloatParam::new(format!("Band {n} Q"), q, FloatRange::Skewed { min: 0.1, max: 10.0, factor: FloatRange::skew_factor(-1.5) })
                .with_smoother(SmoothingStyle::Logarithmic(20.0))
                .with_value_to_string(Arc::new(|v| format!("{v:.2}"))),
            index,
        }
    }

    pub fn kind(&self) -> BandKind {
        let allowed = BandKind::allowed(self.index);
        allowed[(self.kind.value().max(0) as usize).min(allowed.len() - 1)]
    }
}

#[derive(Enum, Debug, Clone, Copy, PartialEq)]
pub enum GateMode {
    Gate,
    #[name = "Expander"]
    Exp,
}

#[derive(Enum, Debug, Clone, Copy, PartialEq)]
pub enum CompMode {
    /// The full compressor: threshold, ratio, attack, release.
    #[name = "Comp"]
    Comp,
    /// The vocal compressor: the ratio follows the threshold.
    Vox,
}

#[derive(Enum, Debug, Clone, Copy, PartialEq)]
pub enum ScSource {
    #[name = "Internal"]
    Int,
    #[name = "Pre-EQ"]
    PreEq,
    #[name = "External"]
    Ext,
}

#[derive(Enum, Debug, Clone, Copy, PartialEq)]
pub enum ScType {
    #[name = "HPF"]
    Hpf,
    #[name = "LPF"]
    Lpf,
    #[name = "BPF"]
    Bpf,
    #[name = "BRF"]
    Brf,
}

impl ScType {
    pub fn dsp(self) -> ScKind {
        match self {
            ScType::Hpf => ScKind::HighPass,
            ScType::Lpf => ScKind::LowPass,
            ScType::Bpf => ScKind::BandPass,
            ScType::Brf => ScKind::BandReject,
        }
    }
}

#[derive(Enum, Debug, Clone, Copy, PartialEq)]
pub enum Order {
    #[name = "EQ > Dyn"]
    EqDyn,
    #[name = "Dyn > EQ"]
    DynEq,
}

#[derive(Params)]
pub struct ScParams {
    /// The side-chain filter.
    #[id = "on"]
    pub on: BoolParam,
    #[id = "src"]
    pub source: EnumParam<ScSource>,
    #[id = "type"]
    pub kind: EnumParam<ScType>,
    #[id = "freq"]
    pub freq: FloatParam,
    #[id = "bw"]
    pub bw: FloatParam,
    /// Hear the side chain (monitoring only).
    #[id = "listen"]
    pub listen: BoolParam,
}

impl ScParams {
    fn new(prefix: &str, kind: ScType) -> Self {
        Self {
            on: BoolParam::new(format!("{prefix} SC Filter"), false),
            source: EnumParam::new(format!("{prefix} SC Source"), ScSource::Int),
            kind: EnumParam::new(format!("{prefix} SC Type"), kind),
            freq: freq(&format!("{prefix} SC Freq"), 733.0),
            bw: FloatParam::new(format!("{prefix} SC BW"), 1.0, FloatRange::Skewed { min: 0.1, max: 8.0, factor: FloatRange::skew_factor(-1.5) })
                .with_value_to_string(Arc::new(|v| format!("{v:.2}"))),
            listen: BoolParam::new(format!("{prefix} SC Listen"), false),
        }
    }
}

#[derive(Params)]
pub struct FChannelParams {
    #[id = "eq_on"]
    pub eq_on: BoolParam,
    #[nested(array, group = "Band")]
    pub bands: [BandParams; 4],

    #[id = "gate_on"]
    pub gate_on: BoolParam,
    #[id = "gate_mode"]
    pub gate_mode: EnumParam<GateMode>,
    #[id = "gate_thr"]
    pub gate_threshold: FloatParam,
    #[id = "gate_floor"]
    pub gate_floor: FloatParam,
    #[id = "gate_rel"]
    pub gate_release: FloatParam,
    #[nested(id_prefix = "gsc", group = "Gate Side Chain")]
    pub gate_sc: ScParams,

    #[id = "comp_on"]
    pub comp_on: BoolParam,
    #[id = "comp_mode"]
    pub comp_mode: EnumParam<CompMode>,
    #[id = "comp_thr"]
    pub comp_threshold: FloatParam,
    #[id = "comp_ratio"]
    pub comp_ratio: FloatParam,
    #[id = "comp_att"]
    pub comp_attack: FloatParam,
    #[id = "comp_rel"]
    pub comp_release: FloatParam,
    #[id = "comp_arc"]
    pub comp_arc: BoolParam,
    #[nested(id_prefix = "csc", group = "Comp Side Chain")]
    pub comp_sc: ScParams,

    #[id = "order"]
    pub order: EnumParam<Order>,
    #[id = "out"]
    pub output: FloatParam,
    #[id = "phase"]
    pub phase: BoolParam,
    /// Rotation (stereo) or pan (mono in, stereo out), degrees.
    #[id = "rotate"]
    pub rotate: FloatParam,
    #[id = "bypass"]
    pub bypass: BoolParam,

    /// The editor window's size in this instance, saved with the project.
    #[persist = "editor-size"]
    pub window: craft_gui::window::Remembered,
}

impl Default for FChannelParams {
    fn default() -> Self {
        Self {
            window: Default::default(),
            eq_on: BoolParam::new("EQ On", true),
            bands: [BandParams::new(0), BandParams::new(1), BandParams::new(2), BandParams::new(3)],
            gate_on: BoolParam::new("Gate On", true),
            gate_mode: EnumParam::new("Gate Mode", GateMode::Exp),
            gate_threshold: db_inf("Gate Threshold", 18.0, MINUS_INF_DB),
            gate_floor: db_inf("Gate Floor", 0.0, MINUS_INF_DB),
            gate_release: ms("Gate Release", 10.0, 5000.0, 250.0),
            gate_sc: ScParams::new("Gate", ScType::Hpf),
            comp_on: BoolParam::new("Comp On", true),
            comp_mode: EnumParam::new("Comp Mode", CompMode::Comp),
            comp_threshold: db("Comp Threshold", -60.0, 18.0, 0.0),
            comp_ratio: FloatParam::new("Comp Ratio", 1.0, FloatRange::Skewed { min: 0.5, max: 50.0, factor: FloatRange::skew_factor(-2.0) })
                .with_smoother(SmoothingStyle::Logarithmic(20.0))
                .with_value_to_string(Arc::new(|v| format!("{v:.2}:1")))
                .with_string_to_value(Arc::new(|s| s.trim().trim_end_matches(":1").trim().parse().ok())),
            comp_attack: ms("Comp Attack", 0.0, 500.0, 16.0),
            comp_release: ms("Comp Release", 5.0, 5000.0, 160.0),
            comp_arc: BoolParam::new("Comp ARC", true),
            comp_sc: ScParams::new("Comp", ScType::Lpf),
            order: EnumParam::new("Signal Path", Order::EqDyn),
            output: db("Output", -30.0, 30.0, 0.0),
            phase: BoolParam::new("Phase Reverse", false),
            rotate: FloatParam::new("Rotate", 0.0, FloatRange::Linear { min: -45.0, max: 45.0 })
                .with_smoother(SmoothingStyle::Linear(20.0))
                .with_step_size(0.5)
                .with_value_to_string(Arc::new(|v| format!("{v:.1}°")))
                .with_string_to_value(Arc::new(|s| s.trim().trim_end_matches('°').trim().parse().ok())),
            bypass: BoolParam::new("Bypass", false),
        }
    }
}
