use craft_dsp::units;
use nice_plug::prelude::*;
use serde::{Deserialize, Serialize};
use std::sync::{Arc, RwLock};

/// Threshold values at or below this read as -inf (Single Vocal mode: every sibilant is reduced
/// by about the full Range).
pub const THRESHOLD_MIN: f32 = -80.0;
pub const MAX_RANGE: f32 = 24.0;
pub const MAX_LOOKAHEAD_MS: f32 = 15.0;
pub const FILTER_MIN: f32 = 2000.0;
pub const FILTER_MAX: f32 = 20_000.0;

#[derive(Enum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    #[id = "single_vocal"]
    #[name = "Single Vocal"]
    SingleVocal,
    #[id = "allround"]
    Allround,
}

#[derive(Enum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum Processing {
    #[id = "wide"]
    #[name = "Wide Band"]
    WideBand,
    #[id = "split"]
    #[name = "Split Band"]
    SplitBand,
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

/// Editor settings remembered per instance.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct DisplaySettings {
    /// Level display range in dB.
    pub range_db: f32,
    pub show_display: bool,
}

impl Default for DisplaySettings {
    fn default() -> Self {
        Self {
            range_db: 48.0,
            show_display: true,
        }
    }
}

fn freq_param(name: &str, default: f32) -> FloatParam {
    FloatParam::new(
        name,
        default,
        FloatRange::Skewed {
            min: FILTER_MIN,
            max: FILTER_MAX,
            factor: FloatRange::skew_factor(-1.0),
        },
    )
    .with_smoother(SmoothingStyle::Logarithmic(30.0))
    .with_value_to_string(Arc::new(|v| units::format_freq(v as f64)))
    .with_string_to_value(Arc::new(|s| units::parse_freq(s).map(|v| v as f32)))
}

fn db_param(name: &str, min: f32, max: f32) -> FloatParam {
    FloatParam::new(name, 0.0, FloatRange::Linear { min, max })
        .with_smoother(SmoothingStyle::Linear(30.0))
        .with_value_to_string(Arc::new(|v| format!("{v:+.2} dB")))
        .with_string_to_value(Arc::new(|s| units::parse_db(s).map(|v| v as f32)))
}

fn pan_param(name: &str) -> FloatParam {
    FloatParam::new(name, 0.0, FloatRange::Linear { min: -1.0, max: 1.0 })
        .with_smoother(SmoothingStyle::Linear(30.0))
        .with_value_to_string(formatters::v2s_f32_panning())
        .with_string_to_value(formatters::s2v_f32_panning())
}

#[derive(Params)]
pub struct ShushParams {
    #[id = "thresh"]
    pub threshold: FloatParam,
    #[id = "range"]
    pub range: FloatParam,
    #[id = "mode"]
    pub mode: EnumParam<Mode>,
    #[id = "hp"]
    pub hp_freq: FloatParam,
    #[id = "lp"]
    pub lp_freq: FloatParam,
    #[id = "processing"]
    pub processing: EnumParam<Processing>,
    #[id = "sc_ext"]
    pub sc_ext: BoolParam,
    #[id = "audition_trig"]
    pub audition_trigger: BoolParam,
    #[id = "audition_sc"]
    pub audition_sidechain: BoolParam,
    #[id = "link"]
    pub link: FloatParam,
    #[id = "link_side"]
    pub link_side: BoolParam,
    #[id = "lookahead"]
    pub lookahead: FloatParam,
    #[id = "lookahead_on"]
    pub lookahead_on: BoolParam,
    #[id = "oversampling"]
    pub oversampling: EnumParam<Oversampling>,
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

impl Default for ShushParams {
    fn default() -> Self {
        Self {
            window: Default::default(),
            threshold: FloatParam::new(
                "Threshold",
                -30.0,
                FloatRange::Linear {
                    min: THRESHOLD_MIN,
                    max: 0.0,
                },
            )
            .with_smoother(SmoothingStyle::Linear(20.0))
            .with_value_to_string(Arc::new(|v| {
                if v <= THRESHOLD_MIN + 0.05 {
                    "-inf dB".to_string()
                } else {
                    format!("{v:.1} dB")
                }
            }))
            .with_string_to_value(Arc::new(|s| {
                if s.trim().to_ascii_lowercase().starts_with("-inf") {
                    Some(THRESHOLD_MIN)
                } else {
                    units::parse_db(s).map(|v| v as f32)
                }
            })),
            range: FloatParam::new("Range", 6.0, FloatRange::Linear { min: 0.0, max: MAX_RANGE })
                .with_smoother(SmoothingStyle::Linear(20.0))
                .with_value_to_string(Arc::new(|v| format!("{v:.1} dB")))
                .with_string_to_value(Arc::new(|s| units::parse_db(s).map(|v| v.abs() as f32))),
            mode: EnumParam::new("Mode", Mode::SingleVocal),
            hp_freq: freq_param("High Pass", 6000.0),
            lp_freq: freq_param("Low Pass", FILTER_MAX),
            processing: EnumParam::new("Processing", Processing::WideBand),
            sc_ext: BoolParam::new("External Side Chain", false),
            audition_trigger: BoolParam::new("Audition Triggering", false),
            audition_sidechain: BoolParam::new("Audition Side Chain", false),
            link: FloatParam::new("Stereo Link", 100.0, FloatRange::Linear { min: 0.0, max: 200.0 })
                .with_unit("%")
                .with_value_to_string(formatters::v2s_f32_rounded(0))
                .with_string_to_value(Arc::new(|s| s.trim().trim_end_matches('%').trim().parse().ok())),
            link_side: BoolParam::new("Stereo Link Side", false),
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
            lookahead_on: BoolParam::new("Lookahead Enabled", true),
            oversampling: EnumParam::new("Oversampling", Oversampling::Off),
            input_level: db_param("Input Level", -36.0, 36.0),
            input_pan: pan_param("Input Pan"),
            output_level: db_param("Output Level", -36.0, 36.0),
            output_pan: pan_param("Output Pan"),
            bypass: BoolParam::new("Bypass", false),

            display: Arc::new(RwLock::new(DisplaySettings::default())),
        }
    }
}
