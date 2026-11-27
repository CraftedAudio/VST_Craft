use craft_dsp::filter::Shape;
use craft_dsp::units;
use nice_plug::prelude::*;
use serde::{Deserialize, Serialize};
use std::sync::{Arc, RwLock};

pub const NUM_DECAY_BANDS: usize = 6;
pub const NUM_POST_BANDS: usize = 6;
pub const MIN_FREQ: f32 = 20.0;
pub const MAX_FREQ: f32 = 20_000.0;
/// Decay rate band range: 1/4x to 4x.
pub const MAX_RATE_OCT: f32 = 2.0;
pub const MAX_POST_GAIN: f32 = 30.0;
pub const MAX_PREDELAY_MS: f32 = 500.0;

#[derive(Enum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum Style {
    #[id = "modern"]
    Modern,
    #[id = "vintage"]
    Vintage,
    #[id = "plate"]
    Plate,
}

#[derive(Enum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum Sync {
    #[id = "off"]
    Off,
    #[id = "1/4"]
    #[name = "1/4"]
    Quarter,
    #[id = "1/8"]
    #[name = "1/8"]
    Eighth,
    #[id = "1/16"]
    #[name = "1/16"]
    Sixteenth,
    #[id = "1/32"]
    #[name = "1/32"]
    ThirtySecond,
}

impl Sync {
    /// Length in quarter notes, or `None` when not synced.
    pub fn beats(self) -> Option<f64> {
        match self {
            Sync::Off => None,
            Sync::Quarter => Some(1.0),
            Sync::Eighth => Some(0.5),
            Sync::Sixteenth => Some(0.25),
            Sync::ThirtySecond => Some(0.125),
        }
    }
}

#[derive(Enum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum DecayShape {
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

impl DecayShape {
    pub const ALL: [DecayShape; 4] = [DecayShape::Bell, DecayShape::LowShelf, DecayShape::HighShelf, DecayShape::Notch];

    pub fn shape(self) -> Shape {
        match self {
            DecayShape::Bell => Shape::Bell,
            DecayShape::LowShelf => Shape::LowShelf,
            DecayShape::HighShelf => Shape::HighShelf,
            DecayShape::Notch => Shape::Notch,
        }
    }

    pub fn name(self) -> &'static str {
        Self::variants()[self.to_index()]
    }
}

#[derive(Enum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum PostShape {
    #[id = "bell"]
    Bell,
    #[id = "low_shelf"]
    #[name = "Low Shelf"]
    LowShelf,
    #[id = "high_shelf"]
    #[name = "High Shelf"]
    HighShelf,
    #[id = "low_cut"]
    #[name = "Low Cut"]
    LowCut,
    #[id = "high_cut"]
    #[name = "High Cut"]
    HighCut,
}

impl PostShape {
    pub const ALL: [PostShape; 5] = [PostShape::Bell, PostShape::LowShelf, PostShape::HighShelf, PostShape::LowCut, PostShape::HighCut];

    pub fn shape(self) -> Shape {
        match self {
            PostShape::Bell => Shape::Bell,
            PostShape::LowShelf => Shape::LowShelf,
            PostShape::HighShelf => Shape::HighShelf,
            PostShape::LowCut => Shape::LowCut,
            PostShape::HighCut => Shape::HighCut,
        }
    }

    pub fn name(self) -> &'static str {
        Self::variants()[self.to_index()]
    }

    pub fn is_cut(self) -> bool {
        matches!(self, PostShape::LowCut | PostShape::HighCut)
    }
}

#[derive(Enum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum CutSlope {
    #[id = "12"]
    #[name = "12 dB/oct"]
    S12,
    #[id = "24"]
    #[name = "24 dB/oct"]
    S24,
    #[id = "48"]
    #[name = "48 dB/oct"]
    S48,
    #[id = "72"]
    #[name = "72 dB/oct"]
    S72,
    #[id = "96"]
    #[name = "96 dB/oct"]
    S96,
}

impl CutSlope {
    pub const ALL: [CutSlope; 5] = [CutSlope::S12, CutSlope::S24, CutSlope::S48, CutSlope::S72, CutSlope::S96];

    pub fn db(self) -> f64 {
        [12.0, 24.0, 48.0, 72.0, 96.0][self.to_index()]
    }
}

#[derive(Enum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum Placement {
    #[id = "stereo"]
    Stereo,
    #[id = "left"]
    Left,
    #[id = "right"]
    Right,
    #[id = "mid"]
    Mid,
    #[id = "side"]
    Side,
}

impl Placement {
    pub const ALL: [Placement; 5] = [Placement::Stereo, Placement::Left, Placement::Right, Placement::Mid, Placement::Side];

    pub fn name(self) -> &'static str {
        Self::variants()[self.to_index()]
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum AnalyzerMode {
    ReverbPost,
    PrePost,
    Off,
}

/// Editor settings remembered per instance.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct DisplaySettings {
    /// Post EQ display range in dB: 9, 18 or 30.
    pub post_range_db: f32,
    pub analyzer: AnalyzerMode,
    pub show_meter: bool,
}

impl Default for DisplaySettings {
    fn default() -> Self {
        Self {
            post_range_db: 18.0,
            analyzer: AnalyzerMode::ReverbPost,
            show_meter: true,
        }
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

fn q_param() -> FloatParam {
    FloatParam::new(
        "Q",
        1.0,
        FloatRange::Skewed {
            min: 0.1,
            max: 20.0,
            factor: FloatRange::skew_factor(-2.0),
        },
    )
    .with_value_to_string(Arc::new(|v| format!("{v:.2}")))
    .with_string_to_value(Arc::new(|s| s.trim().parse().ok()))
}

fn percent_param(name: &str, default: f32, max: f32) -> FloatParam {
    FloatParam::new(name, default, FloatRange::Linear { min: 0.0, max })
        .with_smoother(SmoothingStyle::Linear(50.0))
        .with_unit("%")
        .with_value_to_string(formatters::v2s_f32_rounded(0))
        .with_string_to_value(Arc::new(|s| s.trim().trim_end_matches('%').trim().parse().ok()))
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

/// A rate multiplier as a percentage: "50%" is half the decay time.
fn format_rate(octaves: f32) -> String {
    format!("{:.0}%", 100.0 * 2f32.powf(octaves))
}

fn parse_rate(s: &str) -> Option<f32> {
    let v: f32 = s.trim().trim_end_matches('%').trim().parse().ok()?;
    (v > 0.0).then(|| (v / 100.0).log2().clamp(-MAX_RATE_OCT, MAX_RATE_OCT))
}

#[derive(Params)]
pub struct DecayBandParams {
    #[id = "dused"]
    pub used: BoolParam,
    #[id = "don"]
    pub enabled: BoolParam,
    #[id = "dshape"]
    pub shape: EnumParam<DecayShape>,
    #[id = "dfreq"]
    pub freq: FloatParam,
    /// Decay rate change in octaves (-2..2, so 25%..400%).
    #[id = "drate"]
    pub rate: FloatParam,
    #[id = "dq"]
    pub q: FloatParam,
}

impl Default for DecayBandParams {
    fn default() -> Self {
        Self {
            used: BoolParam::new("Used", false),
            enabled: BoolParam::new("Enabled", true),
            shape: EnumParam::new("Shape", DecayShape::Bell),
            freq: freq_param("Frequency", 1000.0),
            rate: FloatParam::new(
                "Decay Rate",
                0.0,
                FloatRange::Linear {
                    min: -MAX_RATE_OCT,
                    max: MAX_RATE_OCT,
                },
            )
            .with_value_to_string(Arc::new(format_rate))
            .with_string_to_value(Arc::new(parse_rate)),
            q: q_param(),
        }
    }
}

#[derive(Params)]
pub struct PostBandParams {
    #[id = "pused"]
    pub used: BoolParam,
    #[id = "pon"]
    pub enabled: BoolParam,
    #[id = "pshape"]
    pub shape: EnumParam<PostShape>,
    #[id = "pfreq"]
    pub freq: FloatParam,
    #[id = "pgain"]
    pub gain: FloatParam,
    #[id = "pq"]
    pub q: FloatParam,
    #[id = "pslope"]
    pub slope: EnumParam<CutSlope>,
    #[id = "pplace"]
    pub placement: EnumParam<Placement>,
}

impl Default for PostBandParams {
    fn default() -> Self {
        Self {
            used: BoolParam::new("Used", false),
            enabled: BoolParam::new("Enabled", true),
            shape: EnumParam::new("Shape", PostShape::Bell),
            freq: freq_param("Frequency", 1000.0),
            gain: db_param("Gain", -MAX_POST_GAIN, MAX_POST_GAIN),
            q: q_param(),
            slope: EnumParam::new("Slope", CutSlope::S24),
            placement: EnumParam::new("Stereo Placement", Placement::Stereo),
        }
    }
}

#[derive(Params)]
pub struct CellarParams {
    #[id = "space"]
    pub space: FloatParam,
    #[id = "decay"]
    pub decay_rate: FloatParam,
    #[id = "style"]
    pub style: EnumParam<Style>,
    #[id = "predelay"]
    pub predelay: FloatParam,
    #[id = "predelay_sync"]
    pub predelay_sync: EnumParam<Sync>,
    #[id = "predelay_offset"]
    pub predelay_offset: FloatParam,
    #[id = "character"]
    pub character: FloatParam,
    #[id = "thickness"]
    pub thickness: FloatParam,
    #[id = "distance"]
    pub distance: FloatParam,
    #[id = "brightness"]
    pub brightness: FloatParam,
    #[id = "width"]
    pub width: FloatParam,
    #[id = "ducking"]
    pub ducking: FloatParam,
    #[id = "gate"]
    pub gate: BoolParam,
    #[id = "gate_time"]
    pub gate_time: FloatParam,
    #[id = "gate_sync"]
    pub gate_sync: EnumParam<Sync>,
    #[id = "freeze"]
    pub freeze: BoolParam,
    #[id = "mix"]
    pub mix: FloatParam,

    #[nested(array, group = "Decay Rate EQ")]
    pub decay_bands: [DecayBandParams; NUM_DECAY_BANDS],
    #[nested(array, group = "Post EQ")]
    pub post_bands: [PostBandParams; NUM_POST_BANDS],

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

impl Default for CellarParams {
    fn default() -> Self {
        Self {
            window: Default::default(),
            space: FloatParam::new("Space", 0.5, FloatRange::Linear { min: 0.0, max: 1.0 })
                .with_smoother(SmoothingStyle::Linear(80.0))
                .with_value_to_string(Arc::new(crate::engine::rooms::describe))
                .with_string_to_value(Arc::new(|s| {
                    let s = s.trim();
                    if let Some(p) = s.strip_suffix('%') {
                        return p.trim().parse::<f32>().ok().map(|v| v / 100.0);
                    }
                    s.parse().ok()
                })),
            decay_rate: FloatParam::new(
                "Decay Rate",
                100.0,
                FloatRange::Skewed {
                    min: 25.0,
                    max: 400.0,
                    factor: FloatRange::skew_factor(-1.0),
                },
            )
            .with_smoother(SmoothingStyle::Logarithmic(80.0))
            .with_unit("%")
            .with_value_to_string(formatters::v2s_f32_rounded(0))
            .with_string_to_value(Arc::new(|s| s.trim().trim_end_matches('%').trim().parse().ok())),
            style: EnumParam::new("Style", Style::Modern),
            predelay: FloatParam::new(
                "Predelay",
                0.0,
                FloatRange::Skewed {
                    min: 0.0,
                    max: MAX_PREDELAY_MS,
                    factor: FloatRange::skew_factor(-1.5),
                },
            )
            .with_smoother(SmoothingStyle::Linear(80.0))
            .with_value_to_string(Arc::new(|v| format!("{v:.1} ms")))
            .with_string_to_value(Arc::new(|s| s.trim().trim_end_matches("ms").trim().parse().ok())),
            predelay_sync: EnumParam::new("Predelay Sync", Sync::Off),
            predelay_offset: FloatParam::new(
                "Predelay Offset",
                100.0,
                FloatRange::Skewed {
                    min: 50.0,
                    max: 200.0,
                    factor: FloatRange::skew_factor(-1.0),
                },
            )
            .with_unit("%")
            .with_value_to_string(formatters::v2s_f32_rounded(0)),
            character: percent_param("Character", 25.0, 100.0),
            thickness: percent_param("Thickness", 50.0, 100.0),
            distance: percent_param("Distance", 30.0, 100.0),
            brightness: percent_param("Brightness", 50.0, 100.0),
            width: percent_param("Stereo Width", 100.0, 150.0),
            ducking: percent_param("Ducking", 0.0, 100.0),
            gate: BoolParam::new("Auto Gate", false),
            gate_time: FloatParam::new(
                "Auto Gate Time",
                250.0,
                FloatRange::Skewed {
                    min: 20.0,
                    max: 2000.0,
                    factor: FloatRange::skew_factor(-1.5),
                },
            )
            .with_value_to_string(Arc::new(|v| format!("{v:.0} ms")))
            .with_string_to_value(Arc::new(|s| s.trim().trim_end_matches("ms").trim().parse().ok())),
            gate_sync: EnumParam::new("Auto Gate Sync", Sync::Off),
            freeze: BoolParam::new("Freeze", false),
            mix: percent_param("Mix", 30.0, 100.0),

            decay_bands: Default::default(),
            post_bands: Default::default(),

            input_level: db_param("Input Level", -36.0, 36.0),
            input_pan: pan_param("Input Pan"),
            output_level: db_param("Output Level", -36.0, 36.0),
            output_pan: pan_param("Output Pan"),
            bypass: BoolParam::new("Bypass", false),

            display: Arc::new(RwLock::new(DisplaySettings::default())),
        }
    }
}
