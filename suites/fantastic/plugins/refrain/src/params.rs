//! Refrain parameters. Parameter IDs are stored in projects and presets: never change one
//! after release.

use crate::engine::filters::{FilterType, Routing, Style, MAX_FILTERS, MAX_FREQ, MAX_Q, MIN_FREQ, MIN_Q};
use craft_dsp::units;
use craft_mod::patch::{Patch, MAX_XY};
use nice_plug::prelude::*;
use serde::{Deserialize, Serialize};
use std::sync::{Arc, RwLock};

pub const EXTRA_TAPS: usize = 15;
pub const MAX_TIME_MS: f32 = 2000.0;
pub const MIN_LEVEL_DB: f32 = -60.0;

#[derive(Enum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum Sync {
    #[id = "off"]
    Off,
    #[id = "1/64"]
    #[name = "1/64"]
    N64,
    #[id = "1/32"]
    #[name = "1/32"]
    N32,
    #[id = "1/16"]
    #[name = "1/16"]
    N16,
    #[id = "1/8"]
    #[name = "1/8"]
    N8,
    #[id = "1/4"]
    #[name = "1/4"]
    N4,
    #[id = "1/2"]
    #[name = "1/2"]
    N2,
    #[id = "1/1"]
    #[name = "1 Bar"]
    N1,
    #[id = "2/1"]
    #[name = "2 Bars"]
    Bars2,
}

impl Sync {
    /// Length in quarter notes, or `None` when not synced.
    pub fn beats(self) -> Option<f64> {
        Some(match self {
            Sync::Off => return None,
            Sync::N64 => 1.0 / 16.0,
            Sync::N32 => 1.0 / 8.0,
            Sync::N16 => 0.25,
            Sync::N8 => 0.5,
            Sync::N4 => 1.0,
            Sync::N2 => 2.0,
            Sync::N1 => 4.0,
            Sync::Bars2 => 8.0,
        })
    }
}

#[derive(Enum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum PingPong {
    #[id = "off"]
    Off,
    #[id = "left"]
    #[name = "Start Left"]
    Left,
    #[id = "right"]
    #[name = "Start Right"]
    Right,
}

#[derive(Enum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReadModeParam {
    #[id = "tape"]
    Tape,
    #[id = "stretch"]
    Stretch,
}

#[derive(Enum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum PitchRoute {
    #[id = "loop"]
    #[name = "In Feedback"]
    InLoop,
    #[id = "out"]
    #[name = "After Feedback"]
    Out,
}

#[derive(Enum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChannelMode {
    #[id = "lr"]
    #[name = "Left/Right"]
    LeftRight,
    #[id = "ms"]
    #[name = "Mid/Side"]
    MidSide,
}

#[derive(Enum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum RoutingParam {
    #[id = "serial"]
    Serial,
    #[id = "parallel"]
    Parallel,
    #[id = "per_channel"]
    #[name = "Per Channel"]
    PerChannel,
}

impl RoutingParam {
    pub fn routing(self) -> Routing {
        match self {
            RoutingParam::Serial => Routing::Serial,
            RoutingParam::Parallel => Routing::Parallel,
            RoutingParam::PerChannel => Routing::PerChannel,
        }
    }
}

#[derive(Enum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum FilterTypeParam {
    #[id = "lp"]
    #[name = "Low Pass"]
    LowPass,
    #[id = "hp"]
    #[name = "High Pass"]
    HighPass,
    #[id = "bp"]
    #[name = "Band Pass"]
    BandPass,
    #[id = "bell"]
    Bell,
    #[id = "low_shelf"]
    #[name = "Low Shelf"]
    LowShelf,
    #[id = "high_shelf"]
    #[name = "High Shelf"]
    HighShelf,
    #[id = "notch"]
    Notch,
}

impl FilterTypeParam {
    pub const ALL: [FilterTypeParam; 7] = [
        FilterTypeParam::LowPass,
        FilterTypeParam::HighPass,
        FilterTypeParam::BandPass,
        FilterTypeParam::Bell,
        FilterTypeParam::LowShelf,
        FilterTypeParam::HighShelf,
        FilterTypeParam::Notch,
    ];

    pub fn ty(self) -> FilterType {
        match self {
            FilterTypeParam::LowPass => FilterType::LowPass,
            FilterTypeParam::HighPass => FilterType::HighPass,
            FilterTypeParam::BandPass => FilterType::BandPass,
            FilterTypeParam::Bell => FilterType::Bell,
            FilterTypeParam::LowShelf => FilterType::LowShelf,
            FilterTypeParam::HighShelf => FilterType::HighShelf,
            FilterTypeParam::Notch => FilterType::Notch,
        }
    }

    pub fn name(self) -> &'static str {
        Self::variants()[self.to_index()]
    }
}

#[derive(Enum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum StyleParam {
    #[id = "clean"]
    Clean,
    #[id = "smooth"]
    Smooth,
    #[id = "warm"]
    Warm,
    #[id = "tube"]
    Tube,
    #[id = "raw"]
    Raw,
    #[id = "gentle"]
    Gentle,
    #[id = "ladder"]
    Ladder,
    #[id = "diode"]
    Diode,
    #[id = "acid"]
    Acid,
    #[id = "scream"]
    Scream,
    #[id = "vintage"]
    Vintage,
}

impl StyleParam {
    pub const ALL: [StyleParam; 11] = [
        StyleParam::Clean,
        StyleParam::Smooth,
        StyleParam::Warm,
        StyleParam::Tube,
        StyleParam::Raw,
        StyleParam::Gentle,
        StyleParam::Ladder,
        StyleParam::Diode,
        StyleParam::Acid,
        StyleParam::Scream,
        StyleParam::Vintage,
    ];

    pub fn style(self) -> Style {
        match self {
            StyleParam::Clean => Style::Clean,
            StyleParam::Smooth => Style::Smooth,
            StyleParam::Warm => Style::Warm,
            StyleParam::Tube => Style::Tube,
            StyleParam::Raw => Style::Raw,
            StyleParam::Gentle => Style::Gentle,
            StyleParam::Ladder => Style::Ladder,
            StyleParam::Diode => Style::Diode,
            StyleParam::Acid => Style::Acid,
            StyleParam::Scream => Style::Scream,
            StyleParam::Vintage => Style::Vintage,
        }
    }

    pub fn name(self) -> &'static str {
        Self::variants()[self.to_index()]
    }

    pub fn description(self) -> &'static str {
        match self {
            StyleParam::Clean => "No saturation: a clean, linear filter",
            StyleParam::Smooth => "Soft, rounded resonance that never gets harsh",
            StyleParam::Warm => "Gently driven, with even harmonics",
            StyleParam::Tube => "Asymmetric tube-like drive in and around the filter",
            StyleParam::Raw => "Hard-clipped resonance, edgy and loud",
            StyleParam::Gentle => "Mild and polite, the resonance stays low",
            StyleParam::Ladder => "A four-stage transistor ladder: fat, with a deep resonance",
            StyleParam::Diode => "A diode ladder: thinner bass, squelchy resonance",
            StyleParam::Acid => "A ladder pushed hard: rubbery and squealing",
            StyleParam::Scream => "Overdriven two-pole: aggressive, screaming peaks",
            StyleParam::Vintage => "Smooth drive with a slightly loose resonance",
        }
    }
}

#[derive(Enum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum SlopeParam {
    #[id = "6"]
    #[name = "6 dB/oct"]
    S6,
    #[id = "12"]
    #[name = "12 dB/oct"]
    S12,
    #[id = "18"]
    #[name = "18 dB/oct"]
    S18,
    #[id = "24"]
    #[name = "24 dB/oct"]
    S24,
    #[id = "36"]
    #[name = "36 dB/oct"]
    S36,
    #[id = "48"]
    #[name = "48 dB/oct"]
    S48,
}

impl SlopeParam {
    pub const ALL: [SlopeParam; 6] = [SlopeParam::S6, SlopeParam::S12, SlopeParam::S18, SlopeParam::S24, SlopeParam::S36, SlopeParam::S48];
    /// Band pass filters: 6, 12 or 24.
    pub const BAND: [SlopeParam; 3] = [SlopeParam::S6, SlopeParam::S12, SlopeParam::S24];

    pub fn db(self) -> u8 {
        [6, 12, 18, 24, 36, 48][self.to_index()]
    }

    pub fn name(self) -> &'static str {
        Self::variants()[self.to_index()]
    }
}

/// Editor settings remembered per instance.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct DisplaySettings {
    pub tap_edit: bool,
    pub analyzer: bool,
    pub show_all_sources: bool,
    pub auto_collapse: bool,
    pub show_flow: bool,
}

impl Default for DisplaySettings {
    fn default() -> Self {
        Self { tap_edit: false, analyzer: true, show_all_sources: true, auto_collapse: true, show_flow: true }
    }
}

fn parse_num(s: &str, suffix: &str) -> Option<f32> {
    let s = s.trim().to_lowercase();
    s.trim_end_matches(suffix).trim().trim_end_matches('%').trim().parse().ok()
}

fn percent(name: &str, default: f32, min: f32, max: f32) -> FloatParam {
    FloatParam::new(name, default, FloatRange::Linear { min, max })
        .with_smoother(SmoothingStyle::Linear(30.0))
        .with_unit("%")
        .with_value_to_string(formatters::v2s_f32_rounded(0))
        .with_string_to_value(Arc::new(|s| parse_num(s, "%")))
}

fn level_db(name: &str, default: f32, max: f32) -> FloatParam {
    FloatParam::new(name, default, FloatRange::Linear { min: MIN_LEVEL_DB, max })
        .with_smoother(SmoothingStyle::Linear(30.0))
        .with_value_to_string(Arc::new(|v| if v <= MIN_LEVEL_DB + 0.01 { "-inf dB".into() } else { format!("{v:+.1} dB") }))
        .with_string_to_value(Arc::new(|s| {
            let t = s.trim().to_lowercase();
            if t.starts_with("-inf") || t == "off" {
                return Some(MIN_LEVEL_DB);
            }
            units::parse_db(s).map(|v| v as f32)
        }))
}

fn io_db(name: &str) -> FloatParam {
    FloatParam::new(name, 0.0, FloatRange::Linear { min: -36.0, max: 36.0 })
        .with_smoother(SmoothingStyle::Linear(30.0))
        .with_value_to_string(Arc::new(|v| format!("{v:+.1} dB")))
        .with_string_to_value(Arc::new(|s| units::parse_db(s).map(|v| v as f32)))
}

fn pan(name: &str) -> FloatParam {
    FloatParam::new(name, 0.0, FloatRange::Linear { min: -1.0, max: 1.0 })
        .with_smoother(SmoothingStyle::Linear(30.0))
        .with_value_to_string(formatters::v2s_f32_panning())
        .with_string_to_value(formatters::s2v_f32_panning())
}

fn freq(name: &str, default: f32) -> FloatParam {
    FloatParam::new(name, default, FloatRange::Skewed { min: MIN_FREQ, max: MAX_FREQ, factor: FloatRange::skew_factor(-2.0) })
        .with_value_to_string(Arc::new(|v| units::format_freq(v as f64)))
        .with_string_to_value(Arc::new(|s| units::parse_freq(s).map(|v| v as f32)))
}

/// Delay time pan: how much longer one side is (up to 400%). Typing "d" or "t" gives a dotted
/// or triplet relation between the sides.
fn format_time_pan(v: f32) -> String {
    if v.abs() < 0.005 {
        "Center".into()
    } else {
        format!("{} {:.0}%", if v < 0.0 { "L" } else { "R" }, 100.0 + 300.0 * v.abs())
    }
}

fn parse_time_pan(s: &str) -> Option<f32> {
    let t = s.trim().to_lowercase();
    let (sign, rest) = if let Some(r) = t.strip_prefix('l') {
        (-1.0, r.trim())
    } else if let Some(r) = t.strip_prefix('r') {
        (1.0, r.trim())
    } else {
        (1.0, t.as_str())
    };
    let pct: f32 = match rest {
        "d" | "dotted" => 150.0,
        "t" | "triplet" => 400.0 / 3.0,
        "c" | "center" | "" => 100.0,
        r => r.trim_end_matches('%').trim().parse().ok()?,
    };
    Some(sign * ((pct - 100.0) / 300.0).clamp(0.0, 1.0))
}

fn parse_offset(s: &str) -> Option<f32> {
    match s.trim().to_lowercase().as_str() {
        "d" | "dotted" => Some(150.0),
        "t" | "triplet" => Some(200.0 / 3.0),
        t => parse_num(t, "%"),
    }
}

fn format_ms(v: f32) -> String {
    if v < 1000.0 {
        format!("{v:.1} ms")
    } else {
        format!("{:.3} s", v / 1000.0)
    }
}

fn parse_ms(s: &str) -> Option<f32> {
    let t = s.trim().to_lowercase();
    if let Some(ms) = t.strip_suffix("ms") {
        return ms.trim().parse().ok();
    }
    if let Some(sec) = t.strip_suffix('s') {
        return sec.trim().parse::<f32>().ok().map(|v| v * 1000.0);
    }
    t.parse().ok()
}

#[derive(Params)]
pub struct FilterParams {
    #[id = "fused"]
    pub used: BoolParam,
    #[id = "fon"]
    pub enabled: BoolParam,
    #[id = "ftype"]
    pub ty: EnumParam<FilterTypeParam>,
    #[id = "fstyle"]
    pub style: EnumParam<StyleParam>,
    #[id = "ffreq"]
    pub freq: FloatParam,
    #[id = "fgain"]
    pub gain: FloatParam,
    #[id = "fq"]
    pub q: FloatParam,
    #[id = "fslope"]
    pub slope: EnumParam<SlopeParam>,
    #[id = "fpan"]
    pub pan: FloatParam,
}

impl Default for FilterParams {
    fn default() -> Self {
        Self {
            used: BoolParam::new("Used", false),
            enabled: BoolParam::new("Enabled", true),
            ty: EnumParam::new("Shape", FilterTypeParam::LowPass),
            style: EnumParam::new("Style", StyleParam::Smooth),
            freq: freq("Frequency", 1000.0),
            gain: FloatParam::new("Gain", 0.0, FloatRange::Linear { min: -24.0, max: 24.0 })
                .with_value_to_string(Arc::new(|v| format!("{v:+.1} dB")))
                .with_string_to_value(Arc::new(|s| units::parse_db(s).map(|v| v as f32))),
            q: FloatParam::new("Q", std::f32::consts::FRAC_1_SQRT_2, FloatRange::Skewed { min: MIN_Q, max: MAX_Q, factor: FloatRange::skew_factor(-2.0) })
                .with_value_to_string(Arc::new(|v| format!("{v:.2}")))
                .with_string_to_value(Arc::new(|s| s.trim().parse().ok())),
            slope: EnumParam::new("Slope", SlopeParam::S12),
            pan: pan("Pan"),
        }
    }
}

#[derive(Params)]
pub struct TapParams {
    #[id = "tused"]
    pub used: BoolParam,
    #[id = "ton"]
    pub enabled: BoolParam,
    /// Fraction of the main delay time.
    #[id = "tfactor"]
    pub factor: FloatParam,
    #[id = "tlevel"]
    pub level: FloatParam,
    #[id = "tpan"]
    pub pan: FloatParam,
}

impl Default for TapParams {
    fn default() -> Self {
        Self {
            used: BoolParam::new("Used", false),
            enabled: BoolParam::new("Enabled", true),
            factor: FloatParam::new("Time", 0.5, FloatRange::Linear { min: 0.0, max: 1.0 })
                .with_value_to_string(Arc::new(|v| format!("{:.1}%", v * 100.0)))
                .with_string_to_value(Arc::new(|s| parse_num(s, "%").map(|v| v / 100.0))),
            level: level_db("Level", 0.0, 6.0),
            pan: pan("Pan"),
        }
    }
}

#[derive(Params)]
pub struct XyParams {
    #[id = "xyx"]
    pub x: FloatParam,
    #[id = "xyy"]
    pub y: FloatParam,
}

impl Default for XyParams {
    fn default() -> Self {
        let axis = |name: &str| {
            FloatParam::new(name, 0.5, FloatRange::Linear { min: 0.0, max: 1.0 })
                .with_value_to_string(Arc::new(|v| format!("{:.0}%", v * 100.0)))
                .with_string_to_value(Arc::new(|s| parse_num(s, "%").map(|v| v / 100.0)))
        };
        Self { x: axis("XY X"), y: axis("XY Y") }
    }
}

#[derive(Params)]
pub struct RefrainParams {
    // Delay
    #[id = "time"]
    pub time: FloatParam,
    #[id = "time_pan"]
    pub time_pan: FloatParam,
    #[id = "sync"]
    pub sync: EnumParam<Sync>,
    #[id = "offset"]
    pub offset: FloatParam,
    #[id = "freeze"]
    pub freeze: BoolParam,
    #[id = "ping_pong"]
    pub ping_pong: EnumParam<PingPong>,
    #[id = "read_mode"]
    pub read_mode: EnumParam<ReadModeParam>,

    // Feedback
    #[id = "feedback"]
    pub feedback: FloatParam,
    #[id = "fb_pan"]
    pub feedback_pan: FloatParam,
    #[id = "cross"]
    pub cross: FloatParam,
    #[id = "invert_l"]
    pub invert_l: BoolParam,
    #[id = "invert_r"]
    pub invert_r: BoolParam,

    // Output
    #[id = "width"]
    pub width: FloatParam,
    #[id = "wet"]
    pub wet: FloatParam,
    #[id = "wet_pan"]
    pub wet_pan: FloatParam,
    #[id = "mix"]
    pub mix: FloatParam,

    // Effects
    #[id = "drive_on"]
    pub drive_on: BoolParam,
    #[id = "drive"]
    pub drive: FloatParam,
    #[id = "lofi_on"]
    pub lofi_on: BoolParam,
    #[id = "lofi"]
    pub lofi: FloatParam,
    #[id = "diffuse_on"]
    pub diffuse_on: BoolParam,
    #[id = "diffuse"]
    pub diffuse: FloatParam,
    #[id = "dyn_on"]
    pub dynamics_on: BoolParam,
    #[id = "dynamics"]
    pub dynamics: FloatParam,
    #[id = "pitch_on"]
    pub pitch_on: BoolParam,
    #[id = "pitch"]
    pub pitch: FloatParam,
    #[id = "pitch_mirror"]
    pub pitch_mirror: BoolParam,
    #[id = "pitch_route"]
    pub pitch_route: EnumParam<PitchRoute>,

    // Ducking and tape character
    #[id = "duck"]
    pub duck: FloatParam,
    #[id = "duck_release"]
    pub duck_release: FloatParam,
    #[id = "wow"]
    pub wow: FloatParam,
    #[id = "age"]
    pub age: FloatParam,

    // Taps
    #[id = "tap_on"]
    pub tap_on: BoolParam,
    #[id = "tap_level"]
    pub tap_level: FloatParam,
    #[id = "tap_pan"]
    pub tap_pan: FloatParam,
    #[nested(array, group = "Taps")]
    pub taps: [TapParams; EXTRA_TAPS],

    // Filters
    #[nested(array, group = "Filters")]
    pub filters: [FilterParams; MAX_FILTERS],
    #[id = "routing"]
    pub routing: EnumParam<RoutingParam>,

    // XY controllers and sliders
    #[nested(array, group = "XY Controllers")]
    pub xy: [XyParams; MAX_XY],

    // Global
    #[id = "channel_mode"]
    pub channel_mode: EnumParam<ChannelMode>,
    #[id = "auto_mute"]
    pub auto_mute: BoolParam,
    #[id = "in_level"]
    pub input_level: FloatParam,
    #[id = "in_pan"]
    pub input_pan: FloatParam,
    #[id = "out_level"]
    pub output_level: FloatParam,
    #[id = "out_pan"]
    pub output_pan: FloatParam,
    #[id = "bypass"]
    pub bypass: BoolParam,

    /// The modulation sources and slots.
    #[persist = "mod-patch"]
    pub patch: Arc<RwLock<Patch>>,
    #[persist = "display"]
    pub display: Arc<RwLock<DisplaySettings>>,
    /// The editor window's size in this instance, saved with the project.
    #[persist = "editor-size"]
    pub window: craft_gui::window::Remembered,
}

impl Default for RefrainParams {
    fn default() -> Self {
        Self {
            time: FloatParam::new("Delay Time", 375.0, FloatRange::Skewed { min: 5.0, max: MAX_TIME_MS, factor: FloatRange::skew_factor(-1.6) })
                .with_value_to_string(Arc::new(format_ms))
                .with_string_to_value(Arc::new(parse_ms)),
            time_pan: FloatParam::new("Delay Time Pan", 0.0, FloatRange::Linear { min: -1.0, max: 1.0 })
                .with_value_to_string(Arc::new(format_time_pan))
                .with_string_to_value(Arc::new(parse_time_pan)),
            sync: EnumParam::new("Delay Sync", Sync::Off),
            offset: FloatParam::new("Delay Offset", 100.0, FloatRange::Skewed { min: 50.0, max: 200.0, factor: FloatRange::skew_factor(-1.0) })
                .with_unit("%")
                .with_value_to_string(formatters::v2s_f32_rounded(1))
                .with_string_to_value(Arc::new(parse_offset)),
            freeze: BoolParam::new("Freeze", false),
            ping_pong: EnumParam::new("Ping Pong", PingPong::Off),
            read_mode: EnumParam::new("Read Mode", ReadModeParam::Tape),

            feedback: percent("Feedback", 40.0, 0.0, 200.0),
            feedback_pan: pan("Feedback Pan"),
            cross: percent("Cross Feedback", 0.0, 0.0, 100.0),
            invert_l: BoolParam::new("Invert Left Feedback", false),
            invert_r: BoolParam::new("Invert Right Feedback", false),

            width: percent("Stereo Width", 100.0, 0.0, 100.0),
            wet: level_db("Wet Level", 0.0, 12.0),
            wet_pan: pan("Wet Pan"),
            mix: percent("Mix", 30.0, 0.0, 100.0),

            drive_on: BoolParam::new("Drive Enabled", false),
            drive: percent("Drive", 30.0, 0.0, 100.0),
            lofi_on: BoolParam::new("Lo-Fi Enabled", false),
            lofi: percent("Lo-Fi", 30.0, 0.0, 100.0),
            diffuse_on: BoolParam::new("Diffuse Enabled", false),
            diffuse: percent("Diffuse", 30.0, 0.0, 100.0),
            dynamics_on: BoolParam::new("Dynamics Enabled", false),
            dynamics: percent("Dynamics", 0.0, -100.0, 100.0),
            pitch_on: BoolParam::new("Pitch Enabled", false),
            pitch: FloatParam::new("Pitch", 0.0, FloatRange::Linear { min: -12.0, max: 12.0 })
                .with_value_to_string(Arc::new(|v| format!("{v:+.2} st")))
                .with_string_to_value(Arc::new(|s| parse_num(s, "st"))),
            pitch_mirror: BoolParam::new("Pitch Mirror", false),
            pitch_route: EnumParam::new("Pitch Routing", PitchRoute::InLoop),

            duck: percent("Ducking", 0.0, 0.0, 100.0),
            duck_release: FloatParam::new("Duck Release", 250.0, FloatRange::Skewed { min: 20.0, max: 2000.0, factor: FloatRange::skew_factor(-1.5) })
                .with_value_to_string(Arc::new(format_ms))
                .with_string_to_value(Arc::new(parse_ms)),
            wow: percent("Wow & Flutter", 0.0, 0.0, 100.0),
            age: percent("Age", 0.0, 0.0, 100.0),

            tap_on: BoolParam::new("Main Tap Enabled", true),
            tap_level: level_db("Main Tap Level", 0.0, 6.0),
            tap_pan: pan("Main Tap Pan"),
            taps: Default::default(),

            filters: Default::default(),
            routing: EnumParam::new("Filter Routing", RoutingParam::Serial),

            xy: Default::default(),

            channel_mode: EnumParam::new("Channel Mode", ChannelMode::LeftRight),
            auto_mute: BoolParam::new("Auto Mute Self-Osc", true),
            input_level: io_db("Input Level"),
            input_pan: pan("Input Pan"),
            output_level: io_db("Output Level"),
            output_pan: pan("Output Pan"),
            bypass: BoolParam::new("Bypass", false),

            patch: Arc::new(RwLock::new(Patch::default())),
            display: Arc::new(RwLock::new(DisplaySettings::default())),
            window: Default::default(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_entry() {
        assert_eq!(parse_time_pan("L d"), Some(-1.0 / 6.0));
        assert_eq!(parse_time_pan("r400%"), Some(1.0));
        assert_eq!(format_time_pan(-1.0), "L 400%");
        assert_eq!(parse_offset("t"), Some(200.0 / 3.0));
        assert_eq!(parse_ms("1.5 s"), Some(1500.0));
    }
}
