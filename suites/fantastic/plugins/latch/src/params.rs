use craft_dsp::units;
use nice_plug::prelude::*;
use serde::{Deserialize, Serialize};
use std::sync::{Arc, RwLock};

pub const MAX_LOOKAHEAD_MS: f32 = 10.0;
pub const RATIO_MAX: f32 = 100.0;
pub const MAX_RANGE: f32 = 100.0;
/// Upward expansion never boosts by more than this.
pub const MAX_UPWARD_RANGE: f32 = 24.0;
pub const SC_FILTER_MIN: f32 = 10.0;
pub const SC_FILTER_MAX: f32 = 20_000.0;
/// Wet/dry levels at or below this are off.
pub const LEVEL_OFF: f32 = -60.0;

#[derive(Enum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum Style {
    #[id = "classic"]
    Classic,
    #[id = "clean"]
    Clean,
    #[id = "vocal"]
    Vocal,
    #[id = "guitar"]
    Guitar,
    #[id = "upward"]
    Upward,
    #[id = "ducking"]
    Ducking,
}

impl Style {
    pub const ALL: [Style; 6] = [Style::Classic, Style::Clean, Style::Vocal, Style::Guitar, Style::Upward, Style::Ducking];

    pub fn name(self) -> &'static str {
        Self::variants()[self.to_index()]
    }

    pub fn description(self) -> &'static str {
        match self {
            Style::Classic => "Channel strip gating: aggressive or subtle, great on drums",
            Style::Clean => "As clean as possible, minimal flutter and distortion",
            Style::Vocal => "Opens gently on breaths, releases gently but quickly enough",
            Style::Guitar => "Follows the natural decay of a guitar, for gating before distortion",
            Style::Upward => "Amplifies signals above the threshold (own threshold and ratio)",
            Style::Ducking => "Inverted gating: lowers the signal while the side chain is loud",
        }
    }
}

#[derive(Enum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum Oversampling {
    #[id = "off"]
    Off,
    #[id = "2x"]
    #[name = "2x"]
    X2,
    #[id = "4x"]
    #[name = "4x"]
    X4,
}

impl Oversampling {
    pub fn stages(self) -> usize {
        self.to_index()
    }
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

/// Editor settings remembered per instance.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct DisplaySettings {
    pub show_display: bool,
}

impl Default for DisplaySettings {
    fn default() -> Self {
        Self { show_display: true }
    }
}

fn db_param(name: &str, default: f32, min: f32, max: f32) -> FloatParam {
    FloatParam::new(name, default, FloatRange::Linear { min, max })
        .with_smoother(SmoothingStyle::Linear(20.0))
        .with_value_to_string(Arc::new(|v| format!("{v:.1} dB")))
        .with_string_to_value(Arc::new(|s| units::parse_db(s).map(|v| v as f32)))
}

fn ratio_param(name: &str, default: f32, max: f32) -> FloatParam {
    FloatParam::new(
        name,
        default,
        FloatRange::Skewed {
            min: 1.0,
            max,
            factor: FloatRange::skew_factor(-2.0),
        },
    )
    .with_value_to_string(Arc::new(|v| format!("{v:.2}:1")))
    .with_string_to_value(Arc::new(|s| s.trim().trim_end_matches(":1").trim().parse().ok()))
}

fn time_param(name: &str, default: f32, min: f32, max: f32) -> FloatParam {
    FloatParam::new(
        name,
        default,
        FloatRange::Skewed {
            min,
            max,
            factor: FloatRange::skew_factor(-2.0),
        },
    )
    .with_value_to_string(Arc::new(|v| if v < 10.0 { format!("{v:.2} ms") } else if v < 1000.0 { format!("{v:.0} ms") } else { format!("{:.2} s", v / 1000.0) }))
    .with_string_to_value(Arc::new(|s| {
        let s = s.trim().to_ascii_lowercase();
        if let Some(v) = s.strip_suffix("ms") {
            v.trim().parse().ok()
        } else if let Some(v) = s.strip_suffix('s') {
            v.trim().parse::<f32>().ok().map(|v| v * 1000.0)
        } else {
            s.parse().ok()
        }
    }))
}

fn freq_param(name: &str, default: f32) -> FloatParam {
    FloatParam::new(
        name,
        default,
        FloatRange::Skewed {
            min: SC_FILTER_MIN,
            max: SC_FILTER_MAX,
            factor: FloatRange::skew_factor(-2.0),
        },
    )
    .with_value_to_string(Arc::new(|v| {
        if v <= SC_FILTER_MIN * 1.01 || v >= SC_FILTER_MAX * 0.99 {
            "Off".to_string()
        } else {
            units::format_freq(v as f64)
        }
    }))
    .with_string_to_value(Arc::new(|s| units::parse_freq(s).map(|v| v as f32)))
}

fn pan_param(name: &str) -> FloatParam {
    FloatParam::new(name, 0.0, FloatRange::Linear { min: -1.0, max: 1.0 })
        .with_smoother(SmoothingStyle::Linear(30.0))
        .with_value_to_string(formatters::v2s_f32_panning())
        .with_string_to_value(formatters::s2v_f32_panning())
}

fn level_param(name: &str, default: f32) -> FloatParam {
    FloatParam::new(name, default, FloatRange::Linear { min: LEVEL_OFF, max: 12.0 })
        .with_smoother(SmoothingStyle::Linear(30.0))
        .with_value_to_string(Arc::new(|v| if v <= LEVEL_OFF + 0.05 { "Off".to_string() } else { format!("{v:+.1} dB") }))
        .with_string_to_value(Arc::new(|s| {
            if s.trim().eq_ignore_ascii_case("off") {
                Some(LEVEL_OFF)
            } else {
                units::parse_db(s).map(|v| v as f32)
            }
        }))
}

#[derive(Params)]
pub struct LatchParams {
    #[id = "thresh"]
    pub threshold: FloatParam,
    #[id = "ratio"]
    pub ratio: FloatParam,
    #[id = "range"]
    pub range: FloatParam,
    /// Upward expansion uses its own threshold and ratio, with smaller ranges.
    #[id = "up_thresh"]
    pub up_threshold: FloatParam,
    #[id = "up_ratio"]
    pub up_ratio: FloatParam,
    #[id = "style"]
    pub style: EnumParam<Style>,
    #[id = "attack"]
    pub attack: FloatParam,
    #[id = "release"]
    pub release: FloatParam,
    #[id = "hold"]
    pub hold: FloatParam,
    #[id = "knee"]
    pub knee: FloatParam,
    #[id = "lookahead"]
    pub lookahead: FloatParam,
    #[id = "lookahead_on"]
    pub lookahead_on: BoolParam,

    // Expert
    #[id = "expert"]
    pub expert: BoolParam,
    #[id = "sc_ext"]
    pub sc_ext: BoolParam,
    #[id = "sc_audition"]
    pub sc_audition: BoolParam,
    #[id = "sc_hp"]
    pub sc_hp: FloatParam,
    #[id = "sc_lp"]
    pub sc_lp: FloatParam,
    #[id = "sc_gain_l"]
    pub sc_gain_l: FloatParam,
    #[id = "sc_gain_r"]
    pub sc_gain_r: FloatParam,
    /// Where each detector's signal comes from: -1 = left (or mid) input, +1 = right (or side).
    #[id = "sc_mix_l"]
    pub sc_mix_l: FloatParam,
    #[id = "sc_mix_r"]
    pub sc_mix_r: FloatParam,
    #[id = "wet"]
    pub wet: FloatParam,
    #[id = "wet_pan"]
    pub wet_pan: FloatParam,
    #[id = "dry"]
    pub dry: FloatParam,
    #[id = "dry_pan"]
    pub dry_pan: FloatParam,

    #[id = "midi"]
    pub midi: BoolParam,
    #[id = "oversampling"]
    pub oversampling: EnumParam<Oversampling>,
    #[id = "channel_mode"]
    pub channel_mode: EnumParam<ChannelMode>,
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

    #[persist = "display"]
    pub display: Arc<RwLock<DisplaySettings>>,

    /// The editor window's size in this instance, saved with the project.
    #[persist = "editor-size"]
    pub window: craft_gui::window::Remembered,
}

impl Default for LatchParams {
    fn default() -> Self {
        Self {
            window: Default::default(),
            threshold: db_param("Threshold", -40.0, -80.0, 0.0),
            ratio: ratio_param("Ratio", 4.0, RATIO_MAX),
            range: db_param("Range", 40.0, 0.0, MAX_RANGE),
            up_threshold: db_param("Upward Threshold", -20.0, -50.0, 0.0),
            up_ratio: ratio_param("Upward Ratio", 1.5, 4.0),
            style: EnumParam::new("Style", Style::Classic),
            attack: time_param("Attack", 1.0, 0.01, 250.0),
            release: time_param("Release", 100.0, 5.0, 5000.0),
            hold: time_param("Hold", 10.0, 0.0, 250.0).with_value_to_string(Arc::new(|v| format!("{v:.0} ms"))),
            knee: db_param("Knee", 0.0, 0.0, 48.0),
            lookahead: time_param("Lookahead", 1.0, 0.0, MAX_LOOKAHEAD_MS).with_value_to_string(Arc::new(|v| format!("{v:.2} ms"))),
            lookahead_on: BoolParam::new("Lookahead Enabled", false),

            expert: BoolParam::new("Expert Mode", false),
            sc_ext: BoolParam::new("External Side Chain", false),
            sc_audition: BoolParam::new("Audition Side Chain", false),
            sc_hp: freq_param("Side Chain High Pass", SC_FILTER_MIN),
            sc_lp: freq_param("Side Chain Low Pass", SC_FILTER_MAX),
            sc_gain_l: db_param("Side Chain Gain L", 0.0, -36.0, 36.0),
            sc_gain_r: db_param("Side Chain Gain R", 0.0, -36.0, 36.0),
            sc_mix_l: pan_param("Side Chain Mix L"),
            sc_mix_r: pan_param("Side Chain Mix R"),
            wet: level_param("Wet", 0.0),
            wet_pan: pan_param("Wet Pan"),
            dry: level_param("Dry", LEVEL_OFF),
            dry_pan: pan_param("Dry Pan"),

            midi: BoolParam::new("MIDI Triggering", true),
            oversampling: EnumParam::new("Oversampling", Oversampling::Off),
            channel_mode: EnumParam::new("Channel Mode", ChannelMode::LeftRight),
            input_level: db_param("Input Level", 0.0, -36.0, 36.0).with_value_to_string(Arc::new(|v| format!("{v:+.1} dB"))),
            input_pan: pan_param("Input Pan"),
            output_level: db_param("Output Level", 0.0, -36.0, 36.0).with_value_to_string(Arc::new(|v| format!("{v:+.1} dB"))),
            output_pan: pan_param("Output Pan"),
            bypass: BoolParam::new("Bypass", false),

            display: Arc::new(RwLock::new(DisplaySettings::default())),
        }
    }
}
