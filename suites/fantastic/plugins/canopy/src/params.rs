use craft_dsp::dither::NoiseShaping;
use craft_dsp::units;
use nice_plug::prelude::*;
use serde::{Deserialize, Serialize};
use std::sync::{Arc, RwLock};

pub const MAX_LOOKAHEAD_MS: f32 = 5.0;

#[derive(Enum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum Style {
    #[id = "transparent"]
    Transparent,
    #[id = "punchy"]
    Punchy,
    #[id = "dynamic"]
    Dynamic,
    #[id = "allround"]
    Allround,
    #[id = "aggressive"]
    Aggressive,
    #[id = "modern"]
    Modern,
    #[id = "bus"]
    Bus,
    #[id = "safe"]
    Safe,
}

impl Style {
    pub const ALL: [Style; 8] = [
        Style::Transparent,
        Style::Punchy,
        Style::Dynamic,
        Style::Allround,
        Style::Aggressive,
        Style::Modern,
        Style::Bus,
        Style::Safe,
    ];

    pub fn name(self) -> &'static str {
        Self::variants()[self.to_index()]
    }

    pub fn description(self) -> &'static str {
        match self {
            Style::Transparent => "Stays true to the original sound, avoiding pumping and coloring",
            Style::Punchy => "The most apparent style; punchy with a bit of pumping when pushed",
            Style::Dynamic => "Enhances transients before limiting to keep punch and clarity",
            Style::Allround => "A balance between loudness and transparency for any material",
            Style::Aggressive => "Near-clipping limiting for EDM, rock and pop",
            Style::Modern => "All-purpose, transparent and very loud, even at near-zero lookahead",
            Style::Bus => "Glue, pump or squash for buses and single tracks",
            Style::Safe => "Designed to never distort; for delicate acoustic material",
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
    #[id = "8x"]
    #[name = "8x"]
    X8,
    #[id = "16x"]
    #[name = "16x"]
    X16,
    #[id = "32x"]
    #[name = "32x"]
    X32,
}

impl Oversampling {
    pub fn stages(self) -> usize {
        self.to_index()
    }
}

#[derive(Enum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum Dither {
    #[id = "off"]
    Off,
    #[id = "24"]
    #[name = "24 bits"]
    B24,
    #[id = "22"]
    #[name = "22 bits"]
    B22,
    #[id = "20"]
    #[name = "20 bits"]
    B20,
    #[id = "18"]
    #[name = "18 bits"]
    B18,
    #[id = "16"]
    #[name = "16 bits"]
    B16,
}

impl Dither {
    pub fn bits(self) -> Option<u32> {
        [None, Some(24), Some(22), Some(20), Some(18), Some(16)][self.to_index()]
    }
}

#[derive(Enum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum Shaping {
    #[id = "basic"]
    Basic,
    #[id = "optimized"]
    Optimized,
    #[id = "weighted"]
    Weighted,
}

impl Shaping {
    pub fn shaping(self) -> NoiseShaping {
        match self {
            Shaping::Basic => NoiseShaping::Basic,
            Shaping::Optimized => NoiseShaping::Optimized,
            Shaping::Weighted => NoiseShaping::Weighted,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum MeterScale {
    Db16,
    Db32,
    Db48,
    K12,
    K14,
    K20,
    Loudness,
}

impl MeterScale {
    pub const ALL: [MeterScale; 7] = [
        MeterScale::Db16,
        MeterScale::Db32,
        MeterScale::Db48,
        MeterScale::K12,
        MeterScale::K14,
        MeterScale::K20,
        MeterScale::Loudness,
    ];

    pub fn name(self) -> &'static str {
        match self {
            MeterScale::Db16 => "16 dB",
            MeterScale::Db32 => "32 dB",
            MeterScale::Db48 => "48 dB",
            MeterScale::K12 => "K-12",
            MeterScale::K14 => "K-14",
            MeterScale::K20 => "K-20",
            MeterScale::Loudness => "Loudness",
        }
    }

    /// Range in dB below full scale shown by the level meters and display.
    pub fn range_db(self) -> f32 {
        match self {
            MeterScale::Db16 => 16.0,
            MeterScale::Db32 => 32.0,
            MeterScale::Db48 => 48.0,
            MeterScale::K12 => 36.0,
            MeterScale::K14 => 38.0,
            MeterScale::K20 => 44.0,
            MeterScale::Loudness => 32.0,
        }
    }

    /// For K-System scales: the dBFS level labeled 0.
    pub fn k_reference(self) -> Option<f32> {
        match self {
            MeterScale::K12 => Some(-12.0),
            MeterScale::K14 => Some(-14.0),
            MeterScale::K20 => Some(-20.0),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum DisplayMode {
    Fast,
    Slow,
    Infinite,
    Off,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum TimeScale {
    Momentary,
    ShortTerm,
    Integrated,
}

/// GUI and metering settings remembered per instance (not part of presets).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct DisplaySettings {
    pub meter_scale: MeterScale,
    pub true_peak_metering: bool,
    pub display_mode: DisplayMode,
    pub loudness_target: f32,
    pub time_scale: TimeScale,
    /// Loudness meter shows +18 LU above the target instead of +9.
    pub loudness_wide: bool,
    pub compact: bool,
    pub advanced_open: bool,
    pub lock_output: bool,
}

impl Default for DisplaySettings {
    fn default() -> Self {
        Self {
            meter_scale: MeterScale::Db32,
            true_peak_metering: true,
            display_mode: DisplayMode::Fast,
            loudness_target: -14.0,
            time_scale: TimeScale::ShortTerm,
            loudness_wide: false,
            compact: false,
            advanced_open: true,
            lock_output: false,
        }
    }
}

fn db_param(name: &str, default: f32, min: f32, max: f32) -> FloatParam {
    FloatParam::new(name, default, FloatRange::Linear { min, max })
        .with_smoother(SmoothingStyle::Linear(20.0))
        .with_value_to_string(Arc::new(|v| format!("{v:+.2} dB")))
        .with_string_to_value(Arc::new(|s| units::parse_db(s).map(|v| v as f32)))
}

fn ms_param(name: &str, default: f32, min: f32, max: f32, skew: f32) -> FloatParam {
    FloatParam::new(
        name,
        default,
        FloatRange::Skewed {
            min,
            max,
            factor: FloatRange::skew_factor(skew),
        },
    )
    .with_value_to_string(Arc::new(|v| {
        if v < 10.0 {
            format!("{v:.2} ms")
        } else if v < 1000.0 {
            format!("{v:.0} ms")
        } else {
            format!("{:.2} s", v / 1000.0)
        }
    }))
    .with_string_to_value(Arc::new(|s| {
        let t = s.trim().to_ascii_lowercase();
        if let Some(sec) = t.strip_suffix('s').filter(|x| !x.ends_with('m')) {
            sec.trim().parse::<f32>().ok().map(|v| v * 1000.0)
        } else {
            t.trim_end_matches("ms").trim().parse().ok()
        }
    }))
}

fn percent_param(name: &str, default: f32) -> FloatParam {
    FloatParam::new(name, default, FloatRange::Linear { min: 0.0, max: 100.0 })
        .with_unit("%")
        .with_value_to_string(formatters::v2s_f32_rounded(0))
}

#[derive(Params)]
pub struct CanopyParams {
    #[id = "gain"]
    pub gain: FloatParam,
    #[id = "output"]
    pub output: FloatParam,
    #[id = "style"]
    pub style: EnumParam<Style>,
    #[id = "lookahead"]
    pub lookahead: FloatParam,
    #[id = "attack"]
    pub attack: FloatParam,
    #[id = "release"]
    pub release: FloatParam,
    #[id = "link_transient"]
    pub link_transient: FloatParam,
    #[id = "link_release"]
    pub link_release: FloatParam,
    #[id = "true_peak"]
    pub true_peak: BoolParam,
    #[id = "oversampling"]
    pub oversampling: EnumParam<Oversampling>,
    #[id = "dither"]
    pub dither: EnumParam<Dither>,
    #[id = "shaping"]
    pub shaping: EnumParam<Shaping>,
    #[id = "dc_filter"]
    pub dc_filter: BoolParam,
    #[id = "sc_trigger"]
    pub sidechain_trigger: BoolParam,
    #[id = "unity_gain"]
    pub unity_gain: BoolParam,
    #[id = "audition"]
    pub audition: BoolParam,
    #[id = "bypass"]
    pub bypass: BoolParam,

    #[persist = "display"]
    pub display: Arc<RwLock<DisplaySettings>>,

    /// The editor window's size in this instance, saved with the project.
    #[persist = "editor-size"]
    pub window: craft_gui::window::Remembered,
}

impl Default for CanopyParams {
    fn default() -> Self {
        Self {
            window: Default::default(),
            gain: db_param("Gain", 0.0, 0.0, 30.0),
            output: db_param("Output Level", 0.0, -30.0, 0.0),
            style: EnumParam::new("Style", Style::Modern),
            lookahead: ms_param("Lookahead", 1.0, 0.0, MAX_LOOKAHEAD_MS, -1.0),
            attack: ms_param("Attack", 30.0, 0.0, 10_000.0, -3.0),
            release: ms_param("Release", 300.0, 1.0, 10_000.0, -2.0),
            link_transient: percent_param("Channel Link Transients", 75.0),
            link_release: percent_param("Channel Link Release", 100.0),
            true_peak: BoolParam::new("True Peak Limiting", false),
            oversampling: EnumParam::new("Oversampling", Oversampling::Off),
            dither: EnumParam::new("Dither", Dither::Off),
            shaping: EnumParam::new("Noise Shaping", Shaping::Optimized),
            dc_filter: BoolParam::new("Filter DC Offset", false),
            sidechain_trigger: BoolParam::new("Side Chain Triggering", false),
            unity_gain: BoolParam::new("Unity Gain", false),
            audition: BoolParam::new("Audition Limiting", false),
            bypass: BoolParam::new("Bypass", false),
            display: Arc::new(RwLock::new(DisplaySettings::default())),
        }
    }
}
