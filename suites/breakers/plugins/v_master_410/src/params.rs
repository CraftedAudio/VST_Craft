//! V-Master 410 parameters. Parameter IDs are stored in projects and presets: never change one
//! after release.
//!
//! Each module's settings exist twice, once per side (left or mid as side 1, right or side as
//! side 2, see [`SideParams`]); the module switches, stereo modes, links, the stereo-only
//! input controls and the output section exist once.

use breakers_dsp::transfer::{self as dsp, FILTER_HP, FILTER_LP, PRESENCE_FREQS, SC_BELL_RANGE, SC_HP_RANGE, SC_LP_RANGE, TONE_FREQS};
use nice_plug::prelude::*;
use std::sync::atomic::AtomicBool;
use std::sync::Arc;

fn parse_freq(s: &str) -> Option<f32> {
    let t = s.trim().to_ascii_lowercase();
    if let Some(k) = t.strip_suffix("khz").or_else(|| t.strip_suffix('k')) {
        k.trim().parse::<f32>().ok().map(|v| v * 1000.0)
    } else {
        t.trim_end_matches("hz").trim().parse().ok()
    }
}

fn freq(name: String, range: (f32, f32), default: f32) -> FloatParam {
    FloatParam::new(name, default, FloatRange::Skewed { min: range.0, max: range.1, factor: FloatRange::skew_factor(-1.6) })
        .with_smoother(SmoothingStyle::Logarithmic(20.0))
        .with_value_to_string(Arc::new(|v| if v < 1000.0 { format!("{v:.0} Hz") } else { format!("{:.2} kHz", v / 1000.0) }))
        .with_string_to_value(Arc::new(parse_freq))
}

fn db(name: String, min: f32, max: f32, default: f32, step: f32) -> FloatParam {
    FloatParam::new(name, default, FloatRange::Linear { min, max })
        .with_smoother(SmoothingStyle::Linear(20.0))
        .with_step_size(step)
        .with_unit(" dB")
        .with_value_to_string(Arc::new(move |v| if step < 0.1 { format!("{v:.2}") } else { format!("{v:.1}") }))
}

/// A stepped selector with fixed position names.
fn stepped(name: String, default: i32, names: &'static [&'static str]) -> IntParam {
    let max = names.len() as i32 - 1;
    IntParam::new(name, default, IntRange::Linear { min: 0, max })
        .with_value_to_string(Arc::new(move |v| names[v.clamp(0, max) as usize].to_owned()))
        .with_string_to_value(Arc::new(move |s| {
            let t = s.trim().to_ascii_lowercase().replace(' ', "");
            names.iter().position(|n| n.to_ascii_lowercase().replace(' ', "") == t).map(|i| i as i32)
        }))
}

/// The position names of each tone band's frequency selector.
pub const TONE_FREQ_NAMES: [[&str; 5]; 4] = [
    ["32 Hz", "45 Hz", "64 Hz", "91 Hz", "128 Hz"],
    ["181 Hz", "256 Hz", "362 Hz", "512 Hz", "724 Hz"],
    ["1.02 kHz", "1.45 kHz", "2.05 kHz", "2.6 kHz", "3.25 kHz"],
    ["4.1 kHz", "5.8 kHz", "8.1 kHz", "11 kHz", "16 kHz"],
];
pub const HP_NAMES: [&str; 5] = ["Low", "40 Hz", "63 Hz", "80 Hz", "110 Hz"];
pub const LP_NAMES: [&str; 6] = ["8 kHz", "10 kHz", "12 kHz", "15 kHz", "20 kHz", "High"];
pub const PRESENCE_NAMES: [&str; 8] = ["0.5 kHz", "0.8 kHz", "1.2 kHz", "1.8 kHz", "2.8 kHz", "4.2 kHz", "6.5 kHz", "10 kHz"];
const RECOVERY_NAMES: [&str; 6] = ["1", "2", "3", "4", "5", "6"];

// The tables above must follow the DSP's
const _: () = assert!(TONE_FREQS.len() == 4 && FILTER_HP.len() == HP_NAMES.len() && FILTER_LP.len() == LP_NAMES.len() && PRESENCE_FREQS.len() == PRESENCE_NAMES.len());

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
pub enum TapeEq {
    #[name = "NAB>IEC 7.5"]
    NabIec75,
    #[name = "NAB>IEC 15"]
    NabIec15,
    #[name = "Flat"]
    Flat,
    #[name = "IEC>NAB 15"]
    IecNab15,
    #[name = "IEC>NAB 7.5"]
    IecNab75,
}

impl TapeEq {
    pub fn dsp(self) -> dsp::TapeEq {
        match self {
            Self::NabIec75 => dsp::TapeEq::NabIec75,
            Self::NabIec15 => dsp::TapeEq::NabIec15,
            Self::Flat => dsp::TapeEq::Flat,
            Self::IecNab15 => dsp::TapeEq::IecNab15,
            Self::IecNab75 => dsp::TapeEq::IecNab75,
        }
    }
}

#[derive(Enum, Debug, Clone, Copy, PartialEq)]
pub enum Phase {
    #[name = "L+90"]
    Left90,
    #[name = "Stereo"]
    Stereo,
    #[name = "R+90"]
    Right90,
}

#[derive(Enum, Debug, Clone, Copy, PartialEq)]
pub enum Shape {
    #[name = "Low"]
    LowShelf,
    #[name = "Blunt"]
    Blunt,
    #[name = "Medium"]
    Medium,
    #[name = "Sharp"]
    Sharp,
    #[name = "High"]
    HighShelf,
}

impl Shape {
    pub fn dsp(self) -> dsp::Shape {
        match self {
            Self::LowShelf => dsp::Shape::LowShelf,
            Self::Blunt => dsp::Shape::Blunt,
            Self::Medium => dsp::Shape::Medium,
            Self::Sharp => dsp::Shape::Sharp,
            Self::HighShelf => dsp::Shape::HighShelf,
        }
    }
}

#[derive(Enum, Debug, Clone, Copy, PartialEq)]
pub enum LimiterType {
    Original,
    Modern,
    Limit,
}

#[derive(Enum, Debug, Clone, Copy, PartialEq)]
pub enum Monitor {
    #[name = "Left"]
    Left,
    #[name = "Stereo"]
    Stereo,
    #[name = "Right"]
    Right,
    #[name = "Mid"]
    Mid,
    #[name = "Mono"]
    Mono,
    #[name = "Side"]
    Side,
}

#[derive(Enum, Debug, Clone, Copy, PartialEq)]
pub enum MeterSource {
    #[name = "Input"]
    Input,
    #[name = "Gain Reduction"]
    Gr,
    #[name = "Output"]
    Output,
}

/// One tone band of one side.
#[derive(Params)]
pub struct BandParams {
    #[id = "on"]
    pub on: BoolParam,
    #[id = "freq"]
    pub freq: IntParam,
    #[id = "gain"]
    pub gain: FloatParam,
    #[id = "shape"]
    pub shape: EnumParam<Shape>,
    #[id = "solo"]
    pub solo: BoolParam,
}

impl BandParams {
    fn new(band: usize, side: &str, shape: Shape) -> Self {
        let n = |what: &str| format!("Tone {} {what} {side}", band + 1);
        Self {
            on: BoolParam::new(n("On"), true),
            freq: stepped(n("Frequency"), 2, &TONE_FREQ_NAMES[band]),
            gain: db(n("Gain"), -10.0, 10.0, 0.0, 0.05),
            shape: EnumParam::new(n("Shape"), shape),
            solo: BoolParam::new(n("Solo"), false),
        }
    }
}

/// Everything one side (left or mid, right or side) of the four processing modules has.
#[derive(Params)]
pub struct SideParams {
    // Input
    #[id = "in_gain"]
    pub in_gain: FloatParam,
    #[id = "in_tape"]
    pub tape: EnumParam<TapeEq>,
    #[id = "in_pole"]
    pub pole: BoolParam,

    // Tone, lowest band first
    #[nested(id_prefix = "t1", group = "Tone 1")]
    pub t1: BandParams,
    #[nested(id_prefix = "t2", group = "Tone 2")]
    pub t2: BandParams,
    #[nested(id_prefix = "t3", group = "Tone 3")]
    pub t3: BandParams,
    #[nested(id_prefix = "t4", group = "Tone 4")]
    pub t4: BandParams,

    // Limiter
    #[id = "lim_rec"]
    pub recovery: IntParam,
    #[id = "lim_makeup"]
    pub makeup: FloatParam,
    #[id = "lim_ratio"]
    pub ratio: FloatParam,
    #[id = "lim_mix"]
    pub mix: FloatParam,
    #[id = "sc_hp_on"]
    pub sc_hp_on: BoolParam,
    #[id = "sc_hp"]
    pub sc_hp: FloatParam,
    #[id = "sc_bell_on"]
    pub sc_bell_on: BoolParam,
    #[id = "sc_bell"]
    pub sc_bell: FloatParam,
    #[id = "sc_bell_gain"]
    pub sc_bell_gain: FloatParam,
    #[id = "sc_lp_on"]
    pub sc_lp_on: BoolParam,
    #[id = "sc_lp"]
    pub sc_lp: FloatParam,
    #[id = "sc_listen"]
    pub sc_listen: BoolParam,

    // Filter
    #[id = "flt_hp"]
    pub hp: IntParam,
    #[id = "flt_pres"]
    pub presence: IntParam,
    #[id = "flt_pres_gain"]
    pub presence_gain: FloatParam,
    #[id = "flt_lp"]
    pub lp: IntParam,
}

impl SideParams {
    fn new(side: &str) -> Self {
        let n = |what: &str| format!("{what} {side}");
        Self {
            in_gain: db(n("Input"), -24.0, 24.0, 0.0, 0.1),
            tape: EnumParam::new(n("Tape Equalizer"), TapeEq::Flat),
            pole: BoolParam::new(n("Pole"), false),

            t1: BandParams::new(0, side, Shape::LowShelf),
            t2: BandParams::new(1, side, Shape::Medium),
            t3: BandParams::new(2, side, Shape::Medium),
            t4: BandParams::new(3, side, Shape::HighShelf),

            recovery: IntParam::new(n("Recovery"), 3, IntRange::Linear { min: 1, max: 6 }).with_value_to_string(Arc::new(|v| RECOVERY_NAMES[(v.clamp(1, 6) - 1) as usize].to_owned())),
            makeup: db(n("Make Up"), -12.0, 12.0, 0.0, 0.1),
            ratio: FloatParam::new(n("Ratio"), 50.0, FloatRange::Linear { min: 1.0, max: 100.0 }).with_smoother(SmoothingStyle::Linear(20.0)).with_step_size(1.0).with_value_to_string(Arc::new(|v| format!("{v:.0}"))),
            mix: FloatParam::new(n("Mix"), 100.0, FloatRange::Linear { min: 0.0, max: 100.0 }).with_smoother(SmoothingStyle::Linear(20.0)).with_step_size(1.0).with_unit(" %").with_value_to_string(Arc::new(|v| format!("{v:.0}"))),
            sc_hp_on: BoolParam::new(n("SC High Pass On"), false),
            sc_hp: freq(n("SC High Pass"), SC_HP_RANGE, 150.0),
            sc_bell_on: BoolParam::new(n("SC Bell On"), false),
            sc_bell: freq(n("SC Bell"), SC_BELL_RANGE, 1000.0),
            sc_bell_gain: db(n("SC Bell Gain"), -40.0, 40.0, 0.0, 0.1),
            sc_lp_on: BoolParam::new(n("SC Low Pass On"), false),
            sc_lp: freq(n("SC Low Pass"), SC_LP_RANGE, 12_000.0),
            sc_listen: BoolParam::new(n("SC Listen"), false),

            hp: stepped(n("High Pass"), 0, &HP_NAMES),
            presence: stepped(n("Presence"), 4, &PRESENCE_NAMES),
            presence_gain: db(n("Presence Gain"), -10.0, 10.0, 0.0, 0.1),
            lp: stepped(n("Low Pass"), 5, &LP_NAMES),
        }
    }

    pub fn bands(&self) -> [&BandParams; 4] {
        [&self.t1, &self.t2, &self.t3, &self.t4]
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
pub struct VMaster410Params {
    /// Side 1: left (or mid in M/S).
    #[nested(id_prefix = "a", group = "Left or Mid")]
    pub a: SideParams,
    /// Side 2: right (or side in M/S).
    #[nested(id_prefix = "b", group = "Right or Side")]
    pub b: SideParams,

    #[nested(id_prefix = "in", group = "Input")]
    pub input: ModuleParams,
    #[nested(id_prefix = "tone", group = "Tone")]
    pub tone: ModuleParams,
    #[nested(id_prefix = "lim", group = "Limiter")]
    pub limiter: ModuleParams,
    #[nested(id_prefix = "flt", group = "Filter")]
    pub filter: ModuleParams,

    #[id = "transpose"]
    pub transpose: BoolParam,
    #[id = "balance"]
    pub balance: FloatParam,
    #[id = "phase"]
    pub phase: EnumParam<Phase>,
    #[id = "lim_type"]
    pub lim_type: EnumParam<LimiterType>,
    /// The side-chain filters' master switch.
    #[id = "sc_on"]
    pub sc_on: BoolParam,

    /// The order of Tone, Limiter and Filter: an index into `transfer::ORDERS`.
    #[id = "order"]
    pub order: IntParam,

    #[id = "spread"]
    pub spread: FloatParam,
    #[id = "monitor"]
    pub monitor: EnumParam<Monitor>,
    #[id = "out_l"]
    pub out_l: FloatParam,
    #[id = "out_r"]
    pub out_r: FloatParam,
    #[id = "out_link"]
    pub out_link: BoolParam,

    /// Live mode: no up-sampling and minimum-phase side-chain filters, no latency.
    #[id = "live"]
    pub live: BoolParam,
    #[id = "meter_src"]
    pub meter_source: EnumParam<MeterSource>,
    /// The peak meters hold their maxima.
    #[id = "ppm_hold"]
    pub ppm_hold: BoolParam,
    #[id = "bypass"]
    pub bypass: BoolParam,

    /// The meter bridge is folded out.
    #[persist = "bridge"]
    pub bridge: Arc<AtomicBool>,

    /// The editor window's size in this instance, saved with the project.
    #[persist = "editor-size"]
    pub window: craft_gui::window::Remembered,
}

impl Default for VMaster410Params {
    fn default() -> Self {
        let out = |name: &str| db(name.into(), -24.0, 12.0, 0.0, 0.1);
        Self {
            window: Default::default(),
            a: SideParams::new("L/M"),
            b: SideParams::new("R/S"),
            input: ModuleParams::new("Input"),
            tone: ModuleParams::new("Tone"),
            limiter: ModuleParams::new("Limiter"),
            filter: ModuleParams::new("Filter"),
            transpose: BoolParam::new("Transpose", false),
            balance: db("Balance".into(), -5.0, 5.0, 0.0, 0.05),
            phase: EnumParam::new("Phase", Phase::Stereo),
            lim_type: EnumParam::new("Limiter Type", LimiterType::Original),
            sc_on: BoolParam::new("SC Filters", false),
            order: IntParam::new("Module Order", 0, IntRange::Linear { min: 0, max: dsp::ORDERS.len() as i32 - 1 }).with_value_to_string(Arc::new(|v| {
                let names = ["Tone", "Limiter", "Filter"];
                dsp::ORDERS[v.clamp(0, 5) as usize].iter().map(|m| names[*m]).collect::<Vec<_>>().join(" > ")
            })),
            spread: db("Spreader".into(), -5.0, 5.0, 0.0, 0.1),
            monitor: EnumParam::new("Monitor", Monitor::Stereo),
            out_l: out("Output L"),
            out_r: out("Output R"),
            out_link: BoolParam::new("Output Link", true),
            live: BoolParam::new("Live", false),
            meter_source: EnumParam::new("Meter Source", MeterSource::Output),
            ppm_hold: BoolParam::new("Peak Hold", false),
            bypass: BoolParam::new("Bypass", false),
            bridge: Arc::new(AtomicBool::new(false)),
        }
    }
}

impl VMaster410Params {
    /// The reorderable modules' switches in DSP order (Tone, Limiter, Filter).
    pub fn reorderable(&self) -> [&ModuleParams; 3] {
        [&self.tone, &self.limiter, &self.filter]
    }
}
