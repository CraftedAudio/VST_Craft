use craft_dsp::filter::Shape;
use craft_dsp::units;
use nice_plug::prelude::*;
use serde::{Deserialize, Serialize};
use std::sync::{Arc, RwLock};

pub const NUM_SC_BANDS: usize = 6;
/// Ratio values at or above this act as infinity (limiting).
pub const RATIO_INF: f32 = 100.0;
/// Dry gain at or below this is off.
pub const DRY_OFF: f32 = -60.0;
pub const MAX_LOOKAHEAD_MS: f32 = 20.0;

#[derive(Enum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum Style {
    #[id = "clean"]
    Clean,
    #[id = "versatile"]
    Versatile,
    #[id = "smooth"]
    Smooth,
    #[id = "punch"]
    Punch,
    #[id = "upward"]
    Upward,
    #[id = "ttm"]
    #[name = "TTM"]
    Ttm,
    #[id = "opel"]
    #[name = "Op-El"]
    OpEl,
    #[id = "varimu"]
    #[name = "Vari-Mu"]
    VariMu,
    #[id = "classic"]
    Classic,
    #[id = "opto"]
    Opto,
    #[id = "vocal"]
    Vocal,
    #[id = "mastering"]
    Mastering,
    #[id = "bus"]
    Bus,
    #[id = "pumping"]
    Pumping,
}

impl Style {
    pub fn name(self) -> &'static str {
        Self::variants()[self.to_index()]
    }

    /// The manual's grouping, for the style menu.
    pub const GROUPS: [(&'static str, &'static [Style]); 3] = [
        (
            "Modern",
            &[
                Style::Clean,
                Style::Versatile,
                Style::Smooth,
                Style::Punch,
                Style::Upward,
                Style::Ttm,
            ],
        ),
        (
            "Classic",
            &[Style::OpEl, Style::VariMu, Style::Classic, Style::Opto],
        ),
        (
            "Utility",
            &[Style::Vocal, Style::Mastering, Style::Bus, Style::Pumping],
        ),
    ];

    pub fn description(self) -> &'static str {
        match self {
            Style::Clean => "All-round, low distortion, feed-forward, program dependent",
            Style::Versatile => "Punchy at longer attack times, tight and smooth at short ones",
            Style::Smooth => "Stays smooth at all times; great for glue with low ratios",
            Style::Punch => "Traditional, analog-like behavior",
            Style::Upward => "Raises the level when it drops below the threshold",
            Style::Ttm => "Three-band upward and downward compression; threshold acts as a target",
            Style::OpEl => "Opto-like tube compression, smooth and warm",
            Style::VariMu => "Variable-mu tube feedback compression; drive it with level",
            Style::Classic => "Vintage feedback compression, very program dependent",
            Style::Opto => "Relatively slow, very soft knee, linear opto style",
            Style::Vocal => "Automatic knee and ratio; just set the threshold",
            Style::Mastering => "As transparent as possible while catching fast transients",
            Style::Bus => "Glue for buses, drums and mixes",
            Style::Pumping => "Deep, over-the-top pumping",
        }
    }
}

#[derive(Enum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum CharacterMode {
    #[id = "off"]
    Off,
    #[id = "tube"]
    Tube,
    #[id = "diode"]
    Diode,
    #[id = "bright"]
    Bright,
}

#[derive(Enum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum Routing {
    #[id = "pre"]
    Pre,
    #[id = "post"]
    Post,
}

#[derive(Enum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum TriggerInput {
    #[id = "internal"]
    Internal,
    #[id = "external"]
    External,
    #[id = "sync"]
    #[name = "Host Sync"]
    HostSync,
    #[id = "midi"]
    #[name = "MIDI"]
    Midi,
}

#[derive(Enum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum SyncRate {
    #[id = "1/1"]
    #[name = "1/1"]
    Whole,
    #[id = "1/2"]
    #[name = "1/2"]
    Half,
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

impl SyncRate {
    /// Length of one period in quarter-note beats.
    pub fn beats(self) -> f64 {
        [4.0, 2.0, 1.0, 0.5, 0.25, 0.125][self.to_index()]
    }
}

#[derive(Enum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum LinkMode {
    #[id = "mid"]
    Mid,
    #[id = "side"]
    Side,
    #[id = "m>s"]
    #[name = "M>S"]
    MidToSide,
    #[id = "s>m"]
    #[name = "S>M"]
    SideToMid,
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
pub enum MaxLookahead {
    #[id = "off"]
    Off,
    #[id = "1"]
    #[name = "1 ms"]
    Ms1,
    #[id = "2"]
    #[name = "2 ms"]
    Ms2,
    #[id = "5"]
    #[name = "5 ms"]
    Ms5,
    #[id = "10"]
    #[name = "10 ms"]
    Ms10,
    #[id = "20"]
    #[name = "20 ms"]
    Ms20,
}

impl MaxLookahead {
    pub fn ms(self) -> f32 {
        [0.0, 1.0, 2.0, 5.0, 10.0, 20.0][self.to_index()]
    }
}

#[derive(Enum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScShape {
    #[id = "bell"]
    Bell,
    #[id = "low_shelf"]
    #[name = "Low Shelf"]
    LowShelf,
    #[id = "low_cut"]
    #[name = "Low Cut"]
    LowCut,
    #[id = "high_shelf"]
    #[name = "High Shelf"]
    HighShelf,
    #[id = "high_cut"]
    #[name = "High Cut"]
    HighCut,
    #[id = "notch"]
    Notch,
    #[id = "band_pass"]
    #[name = "Band Pass"]
    BandPass,
    #[id = "tilt_shelf"]
    #[name = "Tilt Shelf"]
    TiltShelf,
    #[id = "flat_tilt"]
    #[name = "Flat Tilt"]
    FlatTilt,
    #[id = "all_pass"]
    #[name = "All Pass"]
    AllPass,
}

impl ScShape {
    pub const ALL: [ScShape; 10] = [
        ScShape::Bell,
        ScShape::LowShelf,
        ScShape::LowCut,
        ScShape::HighShelf,
        ScShape::HighCut,
        ScShape::Notch,
        ScShape::BandPass,
        ScShape::TiltShelf,
        ScShape::FlatTilt,
        ScShape::AllPass,
    ];

    pub fn shape(self) -> Shape {
        match self {
            ScShape::Bell => Shape::Bell,
            ScShape::LowShelf => Shape::LowShelf,
            ScShape::LowCut => Shape::LowCut,
            ScShape::HighShelf => Shape::HighShelf,
            ScShape::HighCut => Shape::HighCut,
            ScShape::Notch => Shape::Notch,
            ScShape::BandPass => Shape::BandPass,
            ScShape::TiltShelf => Shape::TiltShelf,
            ScShape::FlatTilt => Shape::FlatTilt,
            ScShape::AllPass => Shape::AllPass,
        }
    }

    pub fn name(self) -> &'static str {
        Self::variants()[self.to_index()]
    }
}

pub const SLOPES: [f32; 9] = [6.0, 12.0, 18.0, 24.0, 30.0, 36.0, 48.0, 72.0, 96.0];

#[derive(Enum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScPlacement {
    #[id = "stereo"]
    Stereo,
    #[id = "mid"]
    Mid,
    #[id = "side"]
    Side,
}

#[derive(Params)]
pub struct ScBandParams {
    #[id = "used"]
    pub used: BoolParam,
    #[id = "enabled"]
    pub enabled: BoolParam,
    #[id = "shape"]
    pub shape: EnumParam<ScShape>,
    #[id = "slope"]
    pub slope: FloatParam,
    #[id = "freq"]
    pub freq: FloatParam,
    #[id = "gain"]
    pub gain: FloatParam,
    #[id = "q"]
    pub q: FloatParam,
    #[id = "place"]
    pub placement: EnumParam<ScPlacement>,
}

impl Default for ScBandParams {
    fn default() -> Self {
        Self {
            used: BoolParam::new("Used", false),
            enabled: BoolParam::new("Enabled", true),
            shape: EnumParam::new("Shape", ScShape::Bell),
            slope: FloatParam::new(
                "Slope",
                12.0,
                FloatRange::Linear {
                    min: 6.0,
                    max: 96.0,
                },
            )
            .with_step_size(6.0)
            .with_unit(" dB/oct"),
            freq: FloatParam::new(
                "Frequency",
                1000.0,
                FloatRange::Skewed {
                    min: 10.0,
                    max: 30_000.0,
                    factor: FloatRange::skew_factor(-2.0),
                },
            )
            .with_value_to_string(Arc::new(|v| units::format_freq(v as f64)))
            .with_string_to_value(Arc::new(|s| units::parse_freq(s).map(|v| v as f32))),
            gain: db_param("Gain", 0.0, -30.0, 30.0),
            q: FloatParam::new(
                "Q",
                1.0,
                FloatRange::Skewed {
                    min: 0.025,
                    max: 40.0,
                    factor: FloatRange::skew_factor(-2.2),
                },
            )
            .with_value_to_string(Arc::new(|v| format!("{v:.3}"))),
            placement: EnumParam::new("Placement", ScPlacement::Stereo),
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
        if v < 1.0 {
            format!("{v:.3} ms")
        } else if v < 100.0 {
            format!("{v:.1} ms")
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

fn percent_param(name: &str, default: f32, min: f32, max: f32) -> FloatParam {
    FloatParam::new(name, default, FloatRange::Linear { min, max })
        .with_smoother(SmoothingStyle::Linear(20.0))
        .with_unit("%")
        .with_value_to_string(formatters::v2s_f32_rounded(0))
}

fn pan_param(name: &str) -> FloatParam {
    FloatParam::new(name, 0.0, FloatRange::Linear { min: -1.0, max: 1.0 })
        .with_smoother(SmoothingStyle::Linear(20.0))
        .with_value_to_string(formatters::v2s_f32_panning())
        .with_string_to_value(formatters::s2v_f32_panning())
}

/// GUI settings remembered per instance.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct DisplaySettings {
    pub show_knee: bool,
    pub show_input_meter: bool,
    /// Range of the meters and displays in dB.
    pub meter_range: f32,
    pub compact: bool,
    pub sidechain_open: bool,
}

impl Default for DisplaySettings {
    fn default() -> Self {
        Self {
            show_knee: true,
            show_input_meter: false,
            meter_range: 48.0,
            compact: false,
            sidechain_open: false,
        }
    }
}

#[derive(Params)]
pub struct TaperParams {
    // Dynamics
    #[id = "thresh"]
    pub threshold: FloatParam,
    #[id = "auto_thresh"]
    pub auto_threshold: BoolParam,
    #[id = "ratio"]
    pub ratio: FloatParam,
    #[id = "knee"]
    pub knee: FloatParam,
    #[id = "range"]
    pub range: FloatParam,
    #[id = "audition_trig"]
    pub audition_trigger: BoolParam,

    // Time
    #[id = "attack"]
    pub attack: FloatParam,
    #[id = "release"]
    pub release: FloatParam,
    #[id = "auto_release"]
    pub auto_release: BoolParam,
    #[id = "lookahead"]
    pub lookahead: FloatParam,
    #[id = "hold"]
    pub hold: FloatParam,

    // Wet/dry
    #[id = "wet_gain"]
    pub wet_gain: FloatParam,
    #[id = "wet_pan"]
    pub wet_pan: FloatParam,
    #[id = "auto_gain"]
    pub auto_gain: BoolParam,
    #[id = "dry_gain"]
    pub dry_gain: FloatParam,

    // Style and character
    #[id = "style"]
    pub style: EnumParam<Style>,
    #[id = "character"]
    pub character: EnumParam<CharacterMode>,
    #[id = "drive"]
    pub drive: FloatParam,
    #[id = "routing"]
    pub routing: EnumParam<Routing>,

    // Side chain
    #[id = "sc_level"]
    pub sc_level: FloatParam,
    #[id = "sc_audition"]
    pub sc_audition: BoolParam,
    #[id = "sc_input"]
    pub sc_input: EnumParam<TriggerInput>,
    #[id = "sync_rate"]
    pub sync_rate: EnumParam<SyncRate>,
    #[id = "sync_offset"]
    pub sync_offset: FloatParam,
    #[id = "sync_length"]
    pub sync_length: FloatParam,
    #[id = "link"]
    pub stereo_link: FloatParam,
    #[id = "link_mode"]
    pub link_mode: EnumParam<LinkMode>,
    #[nested(array, group = "Side Chain EQ")]
    pub sc_bands: [ScBandParams; NUM_SC_BANDS],

    // Input/output
    #[id = "in_gain"]
    pub input_gain: FloatParam,
    #[id = "in_pan"]
    pub input_pan: FloatParam,
    #[id = "out_gain"]
    pub output_gain: FloatParam,
    #[id = "out_pan"]
    pub output_pan: FloatParam,
    #[id = "mix"]
    pub mix: FloatParam,
    #[id = "bypass"]
    pub bypass: BoolParam,
    #[id = "oversampling"]
    pub oversampling: EnumParam<Oversampling>,
    #[id = "max_lookahead"]
    pub max_lookahead: EnumParam<MaxLookahead>,

    #[persist = "display"]
    pub display: Arc<RwLock<DisplaySettings>>,

    /// The editor window's size in this instance, saved with the project.
    #[persist = "editor-size"]
    pub window: craft_gui::window::Remembered,
}

impl Default for TaperParams {
    fn default() -> Self {
        Self {
            window: Default::default(),
            threshold: db_param("Threshold", -18.0, -60.0, 0.0),
            auto_threshold: BoolParam::new("Auto Threshold", false),
            ratio: FloatParam::new(
                "Ratio",
                4.0,
                FloatRange::Skewed {
                    min: 1.0,
                    max: RATIO_INF,
                    factor: FloatRange::skew_factor(-2.0),
                },
            )
            .with_value_to_string(Arc::new(|v| {
                if v >= RATIO_INF - 0.01 {
                    "∞:1".to_string()
                } else {
                    format!("{v:.2}:1")
                }
            }))
            .with_string_to_value(Arc::new(|s| {
                let t = s.trim().trim_end_matches(":1").trim();
                if t.eq_ignore_ascii_case("inf") || t == "∞" {
                    Some(RATIO_INF)
                } else {
                    t.parse().ok()
                }
            })),
            knee: db_param("Knee", 12.0, 0.0, 72.0),
            range: db_param("Range", 60.0, 0.0, 60.0),
            audition_trigger: BoolParam::new("Audition Triggering", false),

            attack: ms_param("Attack", 10.0, 0.005, 250.0, -2.5),
            release: ms_param("Release", 150.0, 10.0, 2500.0, -1.6),
            auto_release: BoolParam::new("Auto Release", false),
            lookahead: ms_param("Lookahead", 0.0, 0.0, MAX_LOOKAHEAD_MS, -1.0),
            hold: ms_param("Hold", 0.0, 0.0, 500.0, -1.5),

            wet_gain: db_param("Wet Gain", 0.0, -36.0, 36.0),
            wet_pan: pan_param("Wet Mid/Side Balance"),
            auto_gain: BoolParam::new("Auto Gain", false),
            dry_gain: db_param("Dry Gain", DRY_OFF, DRY_OFF, 36.0).with_value_to_string(Arc::new(
                |v| {
                    if v <= DRY_OFF + 0.01 {
                        "Off".to_string()
                    } else {
                        format!("{v:+.2} dB")
                    }
                },
            )),

            style: EnumParam::new("Style", Style::Clean),
            character: EnumParam::new("Character", CharacterMode::Off),
            drive: percent_param("Drive", 30.0, 0.0, 100.0),
            routing: EnumParam::new("Character Routing", Routing::Post),

            sc_level: db_param("Side Chain Level", 0.0, -36.0, 36.0),
            sc_audition: BoolParam::new("Side Chain Audition", false),
            sc_input: EnumParam::new("Side Chain Input", TriggerInput::Internal),
            sync_rate: EnumParam::new("Sync Rate", SyncRate::Quarter),
            sync_offset: percent_param("Sync Offset", 100.0, 50.0, 200.0),
            sync_length: percent_param("Pulse Length", 25.0, 1.0, 100.0),
            stereo_link: percent_param("Stereo Link", 100.0, 0.0, 200.0),
            link_mode: EnumParam::new("Stereo Link Mode", LinkMode::Mid),
            sc_bands: Default::default(),

            input_gain: db_param("Input Level", 0.0, -36.0, 36.0),
            input_pan: pan_param("Input Pan"),
            output_gain: db_param("Output Level", 0.0, -36.0, 36.0),
            output_pan: pan_param("Output Pan"),
            mix: percent_param("Mix", 100.0, 0.0, 200.0),
            bypass: BoolParam::new("Bypass", false),
            oversampling: EnumParam::new("Oversampling", Oversampling::Off),
            max_lookahead: EnumParam::new("Maximum Lookahead", MaxLookahead::Off),

            display: Arc::new(RwLock::new(DisplaySettings::default())),
        }
    }
}
