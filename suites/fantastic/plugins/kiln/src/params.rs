use craft_dsp::units;
use craft_mod::patch::{Patch, MAX_XY};
use nice_plug::prelude::*;
use serde::{Deserialize, Serialize};
use std::sync::{Arc, RwLock};

pub const MAX_BANDS: usize = 6;
pub const MAX_CROSSOVERS: usize = MAX_BANDS - 1;
pub const MIN_FREQ: f32 = 20.0;
pub const MAX_FREQ: f32 = 20_000.0;
/// Level values at or below this are "-inf" (silent).
pub const LEVEL_MIN: f32 = -60.0;
pub const LEVEL_MAX: f32 = 36.0;
pub const TONE_RANGE: f32 = 12.0;

/// Distortion styles, grouped by family.
#[derive(Enum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum Style {
    #[id = "tube_subtle"]
    #[name = "Subtle Tube"]
    SubtleTube,
    #[id = "tube_clean"]
    #[name = "Clean Tube"]
    CleanTube,
    #[id = "tube_warm"]
    #[name = "Warm Tube"]
    WarmTube,
    #[id = "tube_radio"]
    #[name = "Radio Tube"]
    RadioTube,
    #[id = "tube_juicy"]
    #[name = "Juicy Tube"]
    JuicyTube,
    #[id = "tube_broken"]
    #[name = "Broken Tube"]
    BrokenTube,
    #[id = "tape_subtle"]
    #[name = "Subtle Tape"]
    SubtleTape,
    #[id = "tape_clean"]
    #[name = "Clean Tape"]
    CleanTape,
    #[id = "tape_warm"]
    #[name = "Warm Tape"]
    WarmTape,
    #[id = "tape_extreme"]
    #[name = "Extreme Tape"]
    ExtremeTape,
    #[id = "amp_clean"]
    #[name = "Clean Amp"]
    CleanAmp,
    #[id = "amp_american"]
    #[name = "American Amp"]
    AmericanAmp,
    #[id = "amp_british"]
    #[name = "British Amp"]
    BritishAmp,
    #[id = "amp_crunchy"]
    #[name = "Crunchy Amp"]
    CrunchyAmp,
    #[id = "amp_smooth"]
    #[name = "Smooth Lead"]
    SmoothLead,
    #[id = "amp_scream"]
    #[name = "Screaming Lead"]
    ScreamingLead,
    #[id = "xfmr_subtle"]
    #[name = "Subtle Transformer"]
    SubtleTransformer,
    #[id = "xfmr_warm"]
    #[name = "Warm Transformer"]
    WarmTransformer,
    #[id = "xfmr_lush"]
    #[name = "Lush Transformer"]
    LushTransformer,
    #[id = "sat_gentle"]
    #[name = "Gentle Saturation"]
    GentleSaturation,
    #[id = "sat_heavy"]
    #[name = "Heavy Saturation"]
    HeavySaturation,
    #[id = "fx_smudge"]
    #[name = "Smudge"]
    Smudge,
    #[id = "fx_breakdown"]
    #[name = "Breakdown"]
    Breakdown,
    #[id = "fx_foldback"]
    #[name = "Foldback"]
    Foldback,
    #[id = "fx_rectify"]
    #[name = "Rectify"]
    Rectify,
    #[id = "fx_destroy"]
    #[name = "Destroy"]
    Destroy,
}

impl Style {
    pub fn name(self) -> &'static str {
        Self::variants()[self.to_index()]
    }

    pub fn family(self) -> &'static str {
        use Style::*;
        match self {
            SubtleTube | CleanTube | WarmTube | RadioTube | JuicyTube | BrokenTube => "Tube",
            SubtleTape | CleanTape | WarmTape | ExtremeTape => "Tape",
            CleanAmp | AmericanAmp | BritishAmp | CrunchyAmp | SmoothLead | ScreamingLead => "Amp",
            SubtleTransformer | WarmTransformer | LushTransformer => "Transformer",
            GentleSaturation | HeavySaturation => "Saturation",
            Smudge | Breakdown | Foldback | Rectify | Destroy => "FX",
        }
    }

    pub const FAMILIES: [&'static str; 6] = ["Tube", "Tape", "Amp", "Transformer", "Saturation", "FX"];

    pub fn all() -> impl Iterator<Item = Style> {
        (0..Self::variants().len()).map(Style::from_index)
    }
}

#[derive(Enum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum Slope {
    #[id = "6"]
    #[name = "6 dB/oct"]
    S6,
    #[id = "12"]
    #[name = "12 dB/oct"]
    S12,
    #[id = "24"]
    #[name = "24 dB/oct"]
    S24,
    #[id = "48"]
    #[name = "48 dB/oct"]
    S48,
}

impl Slope {
    pub const ALL: [Slope; 4] = [Slope::S6, Slope::S12, Slope::S24, Slope::S48];

    pub fn db(self) -> u32 {
        [6, 12, 24, 48][self.to_index()]
    }

    pub fn short(self) -> &'static str {
        ["6", "12", "24", "48"][self.to_index()]
    }
}

#[derive(Enum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum Quality {
    #[id = "off"]
    Off,
    #[id = "good"]
    #[name = "Good (8x)"]
    Good,
    #[id = "superb"]
    #[name = "Superb (32x)"]
    Superb,
}

impl Quality {
    /// Oversampling stages (2x each).
    pub fn stages(self) -> usize {
        [0, 3, 5][self.to_index()]
    }
}

#[derive(Enum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChannelMode {
    #[id = "stereo"]
    #[name = "Stereo"]
    Stereo,
    #[id = "midside"]
    #[name = "Mid/Side"]
    MidSide,
}

/// Editor settings remembered per instance.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct DisplaySettings {
    pub analyzer: bool,
    /// Show every modulation source (otherwise only XY controllers and sliders).
    pub show_all_sources: bool,
    pub auto_collapse: bool,
    pub show_flow: bool,
}

impl Default for DisplaySettings {
    fn default() -> Self {
        Self { analyzer: true, show_all_sources: true, auto_collapse: true, show_flow: true }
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
                .with_string_to_value(Arc::new(|s| s.trim().trim_end_matches('%').trim().parse::<f32>().ok().map(|v| v / 100.0)))
        };
        Self { x: axis("XY X"), y: axis("XY Y") }
    }
}

fn percent(name: &str, default: f32, min: f32, max: f32) -> FloatParam {
    FloatParam::new(name, default, FloatRange::Linear { min, max })
        .with_smoother(SmoothingStyle::Linear(30.0))
        .with_unit("%")
        .with_value_to_string(formatters::v2s_f32_rounded(0))
        .with_string_to_value(Arc::new(|s| s.trim().trim_end_matches('%').trim().parse().ok()))
}

fn freq_param(name: &str, default: f32, min: f32, max: f32) -> FloatParam {
    FloatParam::new(
        name,
        default,
        FloatRange::Skewed {
            min,
            max,
            factor: FloatRange::skew_factor(-2.0),
        },
    )
    .with_smoother(SmoothingStyle::Logarithmic(30.0))
    .with_value_to_string(Arc::new(|v| units::format_freq(v as f64)))
    .with_string_to_value(Arc::new(|s| units::parse_freq(s).map(|v| v as f32)))
}

fn db_param(name: &str, min: f32, max: f32) -> FloatParam {
    FloatParam::new(name, 0.0, FloatRange::Linear { min, max })
        .with_smoother(SmoothingStyle::Linear(30.0))
        .with_value_to_string(Arc::new(|v| format!("{v:+.1} dB")))
        .with_string_to_value(Arc::new(|s| units::parse_db(s).map(|v| v as f32)))
}

fn pan_param(name: &str) -> FloatParam {
    FloatParam::new(name, 0.0, FloatRange::Linear { min: -1.0, max: 1.0 })
        .with_smoother(SmoothingStyle::Linear(30.0))
        .with_value_to_string(formatters::v2s_f32_panning())
        .with_string_to_value(formatters::s2v_f32_panning())
}

#[derive(Params)]
pub struct BandParams {
    #[id = "on"]
    pub enabled: BoolParam,
    #[id = "solo"]
    pub solo: BoolParam,
    #[id = "mute"]
    pub mute: BoolParam,
    #[id = "style"]
    pub style: EnumParam<Style>,
    #[id = "drive"]
    pub drive: FloatParam,
    #[id = "drivepan"]
    pub drive_pan: FloatParam,
    #[id = "mix"]
    pub mix: FloatParam,
    #[id = "fb"]
    pub feedback: FloatParam,
    #[id = "fbfreq"]
    pub feedback_freq: FloatParam,
    #[id = "dyn"]
    pub dynamics: FloatParam,
    #[id = "bass"]
    pub bass: FloatParam,
    #[id = "mid"]
    pub mid: FloatParam,
    #[id = "treble"]
    pub treble: FloatParam,
    #[id = "presence"]
    pub presence: FloatParam,
    #[id = "level"]
    pub level: FloatParam,
    #[id = "levelpan"]
    pub level_pan: FloatParam,
}

impl Default for BandParams {
    fn default() -> Self {
        Self {
            enabled: BoolParam::new("Enabled", true),
            solo: BoolParam::new("Solo", false),
            mute: BoolParam::new("Mute", false),
            style: EnumParam::new("Style", Style::WarmTube),
            drive: percent("Drive", 25.0, 0.0, 100.0),
            drive_pan: pan_param("Drive Pan"),
            mix: percent("Mix", 100.0, 0.0, 100.0),
            feedback: percent("Feedback", 0.0, 0.0, 100.0),
            feedback_freq: freq_param("Feedback Frequency", 1000.0, 20.0, 20_000.0),
            dynamics: percent("Dynamics", 0.0, -100.0, 100.0),
            bass: db_param("Bass", -TONE_RANGE, TONE_RANGE),
            mid: db_param("Mid", -TONE_RANGE, TONE_RANGE),
            treble: db_param("Treble", -TONE_RANGE, TONE_RANGE),
            presence: db_param("Presence", -TONE_RANGE, TONE_RANGE),
            level: FloatParam::new(
                "Level",
                0.0,
                FloatRange::Linear {
                    min: LEVEL_MIN,
                    max: LEVEL_MAX,
                },
            )
            .with_smoother(SmoothingStyle::Linear(30.0))
            .with_value_to_string(Arc::new(|v| {
                if v <= LEVEL_MIN + 0.05 {
                    "-inf dB".to_string()
                } else {
                    format!("{v:+.1} dB")
                }
            }))
            .with_string_to_value(Arc::new(|s| {
                if s.trim().to_ascii_lowercase().starts_with("-inf") {
                    Some(LEVEL_MIN)
                } else {
                    units::parse_db(s).map(|v| v as f32)
                }
            })),
            level_pan: pan_param("Level Pan"),
        }
    }
}

#[derive(Params)]
pub struct CrossoverParams {
    #[id = "xfreq"]
    pub freq: FloatParam,
    #[id = "xslope"]
    pub slope: EnumParam<Slope>,
}

impl CrossoverParams {
    fn new(freq: f32) -> Self {
        Self {
            freq: freq_param("Crossover", freq, MIN_FREQ, MAX_FREQ),
            slope: EnumParam::new("Crossover Slope", Slope::S24),
        }
    }
}

#[derive(Params)]
pub struct KilnParams {
    /// Number of bands in use (1 to 6).
    #[id = "bands"]
    pub band_count: IntParam,
    #[nested(array, group = "Band")]
    pub bands: [BandParams; MAX_BANDS],
    #[nested(array, group = "Crossover")]
    pub crossovers: [CrossoverParams; MAX_CROSSOVERS],

    #[id = "hq"]
    pub quality: EnumParam<Quality>,
    #[id = "unrestricted"]
    pub unrestricted_feedback: BoolParam,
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
    #[id = "mix"]
    pub mix: FloatParam,
    #[id = "bypass"]
    pub bypass: BoolParam,

    // XY controllers and sliders
    #[nested(array, group = "XY Controllers")]
    pub xy: [XyParams; MAX_XY],

    /// The modulation sources and slots.
    #[persist = "mod-patch"]
    pub patch: Arc<RwLock<Patch>>,
    #[persist = "display"]
    pub display: Arc<RwLock<DisplaySettings>>,

    /// The editor window's size in this instance, saved with the project.
    #[persist = "editor-size"]
    pub window: craft_gui::window::Remembered,
}

impl Default for KilnParams {
    fn default() -> Self {
        Self {
            window: Default::default(),
            band_count: IntParam::new("Bands", 1, IntRange::Linear { min: 1, max: MAX_BANDS as i32 }),
            bands: Default::default(),
            crossovers: [
                CrossoverParams::new(120.0),
                CrossoverParams::new(600.0),
                CrossoverParams::new(2000.0),
                CrossoverParams::new(5000.0),
                CrossoverParams::new(10_000.0),
            ],
            quality: EnumParam::new("High Quality", Quality::Off),
            unrestricted_feedback: BoolParam::new("Unrestricted Feedback", false),
            channel_mode: EnumParam::new("Channel Mode", ChannelMode::Stereo),
            input_level: db_param("Input Level", -36.0, 36.0),
            input_pan: pan_param("Input Pan"),
            output_level: db_param("Output Level", -36.0, 36.0),
            output_pan: pan_param("Output Pan"),
            mix: percent("Mix", 100.0, 0.0, 100.0),
            bypass: BoolParam::new("Bypass", false),
            xy: Default::default(),
            patch: Arc::new(RwLock::new(Patch::default())),
            display: Arc::new(RwLock::new(DisplaySettings::default())),
        }
    }
}
