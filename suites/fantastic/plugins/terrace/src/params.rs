use craft_dsp::units;
use nice_plug::prelude::*;
use serde::{Deserialize, Serialize};
use std::sync::{Arc, RwLock};

pub const NUM_BANDS: usize = 6;
pub const MIN_FREQ: f32 = 10.0;
pub const MAX_FREQ: f32 = 30_000.0;
pub const MAX_LEVEL: f32 = 36.0;
pub const MAX_RANGE: f32 = 48.0;
pub const MAX_LOOKAHEAD_MS: f32 = 20.0;
pub const RATIO_MAX: f32 = 100.0;

#[derive(Enum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum Slope {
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
    #[id = "30"]
    #[name = "30 dB/oct"]
    S30,
    #[id = "36"]
    #[name = "36 dB/oct"]
    S36,
    #[id = "48"]
    #[name = "48 dB/oct"]
    S48,
}

impl Slope {
    pub const ALL: [Slope; 7] = [
        Slope::S6,
        Slope::S12,
        Slope::S18,
        Slope::S24,
        Slope::S30,
        Slope::S36,
        Slope::S48,
    ];

    pub fn db(self) -> f64 {
        [6.0, 12.0, 18.0, 24.0, 30.0, 36.0, 48.0][self.to_index()]
    }

    /// Short label for the slope buttons in the display.
    pub fn short(self) -> &'static str {
        ["6", "12", "18", "24", "30", "36", "48"][self.to_index()]
    }
}

#[derive(Enum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum DynMode {
    #[id = "compress"]
    Compress,
    #[id = "expand"]
    Expand,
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

/// Analyzer settings, persisted with the plugin state but not automatable.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AnalyzerSettings {
    pub pre: bool,
    pub post: bool,
    pub sidechain: bool,
    /// FFT size: 1024, 2048, 4096 or 8192.
    pub resolution: usize,
    /// Release speed index: 0 = very slow ... 4 = very fast.
    pub speed: usize,
    /// Spectrum tilt in dB/oct around 1 kHz.
    pub tilt: f32,
    pub freeze: bool,
}

impl Default for AnalyzerSettings {
    fn default() -> Self {
        Self {
            pre: true,
            post: true,
            sidechain: false,
            resolution: 4096,
            speed: 2,
            tilt: 4.5,
            freeze: false,
        }
    }
}

/// Display settings that are remembered per instance.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct DisplaySettings {
    /// Band display range in dB: 3, 6, 12 or 30.
    pub range_db: f32,
}

impl Default for DisplaySettings {
    fn default() -> Self {
        Self { range_db: 12.0 }
    }
}

fn freq_param(name: &str, default: f32) -> FloatParam {
    FloatParam::new(
        name,
        default,
        FloatRange::Skewed {
            min: MIN_FREQ,
            max: MAX_FREQ,
            factor: FloatRange::skew_factor(-2.0),
        },
    )
    .with_value_to_string(Arc::new(|v| units::format_freq(v as f64)))
    .with_string_to_value(Arc::new(|s| units::parse_freq(s).map(|v| v as f32)))
}

fn db_param(name: &str, default: f32, min: f32, max: f32) -> FloatParam {
    FloatParam::new(name, default, FloatRange::Linear { min, max })
        .with_value_to_string(Arc::new(|v| format!("{v:+.2} dB")))
        .with_string_to_value(Arc::new(|s| units::parse_db(s).map(|v| v as f32)))
}

fn percent_param(name: &str, default: f32, max: f32) -> FloatParam {
    FloatParam::new(name, default, FloatRange::Linear { min: 0.0, max })
        .with_unit("%")
        .with_value_to_string(formatters::v2s_f32_rounded(0))
        .with_string_to_value(Arc::new(|s| s.trim().trim_end_matches('%').trim().parse().ok()))
}

fn pan_param(name: &str) -> FloatParam {
    FloatParam::new(name, 0.0, FloatRange::Linear { min: -1.0, max: 1.0 })
        .with_smoother(SmoothingStyle::Linear(30.0))
        .with_value_to_string(formatters::v2s_f32_panning())
        .with_string_to_value(formatters::s2v_f32_panning())
}

#[derive(Params)]
pub struct BandParams {
    #[id = "used"]
    pub used: BoolParam,
    #[id = "lo"]
    pub freq_lo: FloatParam,
    #[id = "hi"]
    pub freq_hi: FloatParam,
    #[id = "slope_lo"]
    pub slope_lo: EnumParam<Slope>,
    #[id = "slope_hi"]
    pub slope_hi: EnumParam<Slope>,

    #[id = "thresh"]
    pub threshold: FloatParam,
    #[id = "range"]
    pub range: FloatParam,
    #[id = "mode"]
    pub mode: EnumParam<DynMode>,
    #[id = "attack"]
    pub attack: FloatParam,
    #[id = "release"]
    pub release: FloatParam,
    #[id = "ratio"]
    pub ratio: FloatParam,
    #[id = "knee"]
    pub knee: FloatParam,
    #[id = "look"]
    pub lookahead: FloatParam,
    #[id = "level"]
    pub level: FloatParam,
    #[id = "pan"]
    pub pan: FloatParam,

    #[id = "bypass"]
    pub bypass: BoolParam,
    #[id = "solo"]
    pub solo: BoolParam,
    #[id = "mute"]
    pub mute: BoolParam,

    // Expert controls
    #[id = "scfree"]
    pub sc_free: BoolParam,
    #[id = "sclo"]
    pub sc_lo: FloatParam,
    #[id = "schi"]
    pub sc_hi: FloatParam,
    #[id = "scext"]
    pub sc_ext: BoolParam,
    #[id = "audition"]
    pub audition: BoolParam,
    #[id = "link"]
    pub link: FloatParam,
    #[id = "linkside"]
    pub link_side: BoolParam,
}

impl Default for BandParams {
    fn default() -> Self {
        Self {
            used: BoolParam::new("Used", false),
            freq_lo: freq_param("Low Crossover", 200.0),
            freq_hi: freq_param("High Crossover", 2000.0),
            slope_lo: EnumParam::new("Low Slope", Slope::S12),
            slope_hi: EnumParam::new("High Slope", Slope::S12),

            threshold: FloatParam::new("Threshold", -20.0, FloatRange::Linear { min: -80.0, max: 0.0 })
                .with_smoother(SmoothingStyle::Linear(20.0))
                .with_value_to_string(Arc::new(|v| format!("{v:.1} dB")))
                .with_string_to_value(Arc::new(|s| units::parse_db(s).map(|v| v as f32))),
            range: db_param("Range", -12.0, -MAX_RANGE, MAX_RANGE),
            mode: EnumParam::new("Dynamics Mode", DynMode::Compress),
            attack: percent_param("Attack", 50.0, 100.0),
            release: percent_param("Release", 50.0, 100.0),
            ratio: FloatParam::new(
                "Ratio",
                2.0,
                FloatRange::Skewed {
                    min: 1.0,
                    max: RATIO_MAX,
                    factor: FloatRange::skew_factor(-2.2),
                },
            )
            .with_value_to_string(Arc::new(|v| {
                if v >= RATIO_MAX - 0.01 {
                    "100:1".to_string()
                } else {
                    format!("{v:.2}:1")
                }
            }))
            .with_string_to_value(Arc::new(|s| s.trim().trim_end_matches(":1").trim().parse().ok())),
            knee: FloatParam::new("Knee", 12.0, FloatRange::Linear { min: 0.0, max: 48.0 })
                .with_value_to_string(Arc::new(|v| format!("{v:.1} dB")))
                .with_string_to_value(Arc::new(|s| units::parse_db(s).map(|v| v as f32))),
            lookahead: FloatParam::new(
                "Lookahead",
                5.0,
                FloatRange::Linear {
                    min: 0.0,
                    max: MAX_LOOKAHEAD_MS,
                },
            )
            .with_value_to_string(Arc::new(|v| format!("{v:.1} ms")))
            .with_string_to_value(Arc::new(|s| s.trim().trim_end_matches("ms").trim().parse().ok())),
            level: db_param("Output Level", 0.0, -MAX_LEVEL, MAX_LEVEL)
                .with_smoother(SmoothingStyle::Linear(30.0)),
            pan: pan_param("Output Pan")
                .with_value_to_string(Arc::new(|v| {
                    if v.abs() < 0.005 {
                        "Center".to_string()
                    } else if v < 0.0 {
                        format!("{:.0}% Mid", -v * 100.0)
                    } else {
                        format!("{:.0}% Side", v * 100.0)
                    }
                })),

            bypass: BoolParam::new("Bypass", false),
            solo: BoolParam::new("Solo", false),
            mute: BoolParam::new("Mute", false),

            sc_free: BoolParam::new("Side Chain Free", false),
            sc_lo: freq_param("Side Chain Low", 100.0),
            sc_hi: freq_param("Side Chain High", 1000.0),
            sc_ext: BoolParam::new("External Side Chain", false),
            audition: BoolParam::new("Audition Side Chain", false),
            link: percent_param("Stereo Link", 100.0, 200.0),
            link_side: BoolParam::new("Stereo Link Side", false),
        }
    }
}

impl BandParams {
    /// Geometric center of the band, using the audible range for open edges.
    pub fn center(&self) -> f32 {
        center_of(self.freq_lo.value(), self.freq_hi.value())
    }
}

pub fn center_of(lo: f32, hi: f32) -> f32 {
    (lo.max(20.0) * hi.min(20_000.0).max(lo.max(20.0))).sqrt()
}

#[derive(Params)]
pub struct TerraceParams {
    #[nested(array, group = "Band")]
    pub bands: [BandParams; NUM_BANDS],

    #[id = "oversampling"]
    pub oversampling: EnumParam<Oversampling>,
    #[id = "lookahead_on"]
    pub lookahead_on: BoolParam,
    #[id = "expert"]
    pub expert: BoolParam,
    #[id = "in_level"]
    pub input_level: FloatParam,
    #[id = "in_pan"]
    pub input_pan: FloatParam,
    #[id = "out_level"]
    pub output_level: FloatParam,
    #[id = "out_pan"]
    pub output_pan: FloatParam,
    #[id = "mix"]
    pub mix: FloatParam,
    #[id = "bypass"]
    pub bypass: BoolParam,

    #[persist = "analyzer"]
    pub analyzer: Arc<RwLock<AnalyzerSettings>>,
    #[persist = "display"]
    pub display: Arc<RwLock<DisplaySettings>>,

    /// The editor window's size in this instance, saved with the project.
    #[persist = "editor-size"]
    pub window: craft_gui::window::Remembered,
}

impl Default for TerraceParams {
    fn default() -> Self {
        Self {
            window: Default::default(),
            bands: Default::default(),
            oversampling: EnumParam::new("Oversampling", Oversampling::Off),
            lookahead_on: BoolParam::new("Lookahead Enabled", true),
            expert: BoolParam::new("Expert Mode", false),
            input_level: db_param("Input Level", 0.0, -36.0, 36.0)
                .with_smoother(SmoothingStyle::Linear(30.0)),
            input_pan: pan_param("Input Pan"),
            output_level: db_param("Output Level", 0.0, -36.0, 36.0)
                .with_smoother(SmoothingStyle::Linear(30.0)),
            output_pan: pan_param("Output Pan"),
            mix: percent_param("Mix", 100.0, 200.0).with_smoother(SmoothingStyle::Linear(30.0)),
            bypass: BoolParam::new("Bypass", false),

            analyzer: Arc::new(RwLock::new(AnalyzerSettings::default())),
            display: Arc::new(RwLock::new(DisplaySettings::default())),
        }
    }
}
