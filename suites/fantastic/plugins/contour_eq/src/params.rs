use craft_dsp::filter::Shape;
use craft_dsp::units;
use nice_plug::prelude::*;
use serde::{Deserialize, Serialize};
use std::sync::{Arc, RwLock};

pub const NUM_BANDS: usize = 24;
pub const MIN_FREQ: f32 = 10.0;
pub const MAX_FREQ: f32 = 30_000.0;
pub const MAX_GAIN: f32 = 30.0;
/// Threshold values at or above this are shown and treated as "Auto".
pub const THRESHOLD_AUTO: f32 = 0.0;

#[derive(Enum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum ShapeParam {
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

impl ShapeParam {
    pub const ALL: [ShapeParam; 10] = [
        ShapeParam::Bell,
        ShapeParam::LowShelf,
        ShapeParam::LowCut,
        ShapeParam::HighShelf,
        ShapeParam::HighCut,
        ShapeParam::Notch,
        ShapeParam::BandPass,
        ShapeParam::TiltShelf,
        ShapeParam::FlatTilt,
        ShapeParam::AllPass,
    ];

    pub fn shape(self) -> Shape {
        match self {
            ShapeParam::Bell => Shape::Bell,
            ShapeParam::LowShelf => Shape::LowShelf,
            ShapeParam::LowCut => Shape::LowCut,
            ShapeParam::HighShelf => Shape::HighShelf,
            ShapeParam::HighCut => Shape::HighCut,
            ShapeParam::Notch => Shape::Notch,
            ShapeParam::BandPass => Shape::BandPass,
            ShapeParam::TiltShelf => Shape::TiltShelf,
            ShapeParam::FlatTilt => Shape::FlatTilt,
            ShapeParam::AllPass => Shape::AllPass,
        }
    }

    pub fn name(self) -> &'static str {
        Self::variants()[self.to_index()]
    }

    pub fn from_shape(shape: Shape) -> Self {
        Self::ALL
            .into_iter()
            .find(|s| s.shape() == shape)
            .unwrap_or(ShapeParam::Bell)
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
    #[id = "30"]
    #[name = "30 dB/oct"]
    S30,
    #[id = "36"]
    #[name = "36 dB/oct"]
    S36,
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

impl SlopeParam {
    pub const ALL: [SlopeParam; 9] = [
        SlopeParam::S6,
        SlopeParam::S12,
        SlopeParam::S18,
        SlopeParam::S24,
        SlopeParam::S30,
        SlopeParam::S36,
        SlopeParam::S48,
        SlopeParam::S72,
        SlopeParam::S96,
    ];

    pub fn db(self) -> f64 {
        [6.0, 12.0, 18.0, 24.0, 30.0, 36.0, 48.0, 72.0, 96.0][self.to_index()]
    }

    /// The available slope closest to `db` dB/oct.
    pub fn from_db(db: f64) -> Self {
        Self::ALL
            .into_iter()
            .min_by(|a, b| (a.db() - db).abs().total_cmp(&(b.db() - db).abs()))
            .unwrap_or(SlopeParam::S12)
    }

    pub fn name(self) -> &'static str {
        Self::variants()[self.to_index()]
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
    pub const ALL: [Placement; 5] = [
        Placement::Stereo,
        Placement::Left,
        Placement::Right,
        Placement::Mid,
        Placement::Side,
    ];

    pub fn name(self) -> &'static str {
        Self::variants()[self.to_index()]
    }

    pub fn is_mid_side(self) -> bool {
        matches!(self, Placement::Mid | Placement::Side)
    }
}

#[derive(Enum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum Character {
    #[id = "clean"]
    Clean,
    #[id = "subtle"]
    Subtle,
    #[id = "warm"]
    Warm,
}

#[derive(Enum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum PanMode {
    #[id = "lr"]
    #[name = "Left/Right"]
    LeftRight,
    #[id = "ms"]
    #[name = "Mid/Side"]
    MidSide,
}

/// Analyzer settings, persisted with the plugin state but not automatable.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct AnalyzerSettings {
    pub pre: bool,
    pub post: bool,
    pub sidechain: bool,
    /// Vertical range in dB: 60, 90 or 120.
    pub range_db: f32,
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
            range_db: 90.0,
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
    /// EQ display range in dB: 3, 6, 12 or 30.
    pub range_db: f32,
    pub show_meter: bool,
    pub show_piano: bool,
    /// Dragging in an empty display (no bands yet) starts EQ Sketch.
    pub auto_sketch: bool,
}

impl Default for DisplaySettings {
    fn default() -> Self {
        Self {
            range_db: 12.0,
            show_meter: true,
            show_piano: false,
            auto_sketch: true,
        }
    }
}

#[derive(Params)]
pub struct BandParams {
    #[id = "used"]
    pub used: BoolParam,
    #[id = "enabled"]
    pub enabled: BoolParam,
    #[id = "shape"]
    pub shape: EnumParam<ShapeParam>,
    #[id = "slope"]
    pub slope: EnumParam<SlopeParam>,
    #[id = "freq"]
    pub freq: FloatParam,
    #[id = "gain"]
    pub gain: FloatParam,
    #[id = "q"]
    pub q: FloatParam,
    #[id = "place"]
    pub placement: EnumParam<Placement>,
    #[id = "gainq"]
    pub gain_q: BoolParam,

    #[id = "dynrange"]
    pub dyn_range: FloatParam,
    #[id = "dynon"]
    pub dyn_enabled: BoolParam,
    #[id = "dyncustom"]
    pub dyn_custom: BoolParam,
    #[id = "thresh"]
    pub threshold: FloatParam,
    #[id = "attack"]
    pub attack: FloatParam,
    #[id = "release"]
    pub release: FloatParam,
    #[id = "sc"]
    pub sidechain: BoolParam,
}

impl Default for BandParams {
    fn default() -> Self {
        Self {
            used: BoolParam::new("Used", false),
            enabled: BoolParam::new("Enabled", true),
            shape: EnumParam::new("Shape", ShapeParam::Bell),
            slope: EnumParam::new("Slope", SlopeParam::S12),
            freq: FloatParam::new(
                "Frequency",
                1000.0,
                FloatRange::Skewed {
                    min: MIN_FREQ,
                    max: MAX_FREQ,
                    factor: FloatRange::skew_factor(-2.0),
                },
            )
            .with_smoother(SmoothingStyle::Logarithmic(30.0))
            .with_value_to_string(Arc::new(|v| units::format_freq(v as f64)))
            .with_string_to_value(Arc::new(|s| units::parse_freq(s).map(|v| v as f32))),
            gain: FloatParam::new(
                "Gain",
                0.0,
                FloatRange::Linear {
                    min: -MAX_GAIN,
                    max: MAX_GAIN,
                },
            )
            .with_smoother(SmoothingStyle::Linear(30.0))
            .with_value_to_string(Arc::new(|v| format!("{v:+.2} dB")))
            .with_string_to_value(Arc::new(|s| units::parse_db(s).map(|v| v as f32))),
            q: FloatParam::new(
                "Q",
                1.0,
                FloatRange::Skewed {
                    min: 0.025,
                    max: 40.0,
                    factor: FloatRange::skew_factor(-2.2),
                },
            )
            .with_smoother(SmoothingStyle::Logarithmic(30.0))
            .with_value_to_string(Arc::new(|v| format!("{v:.3}")))
            .with_string_to_value(Arc::new(|s| s.trim().parse().ok())),
            placement: EnumParam::new("Stereo Placement", Placement::Stereo),
            gain_q: BoolParam::new("Gain-Q Interaction", false),

            dyn_range: FloatParam::new(
                "Dynamic Range",
                0.0,
                FloatRange::Linear {
                    min: -MAX_GAIN,
                    max: MAX_GAIN,
                },
            )
            .with_value_to_string(Arc::new(|v| format!("{v:+.2} dB")))
            .with_string_to_value(Arc::new(|s| units::parse_db(s).map(|v| v as f32))),
            dyn_enabled: BoolParam::new("Dynamics Enabled", true),
            dyn_custom: BoolParam::new("Custom Dynamics", false),
            threshold: FloatParam::new(
                "Threshold",
                THRESHOLD_AUTO,
                FloatRange::Linear {
                    min: -60.0,
                    max: THRESHOLD_AUTO,
                },
            )
            .with_value_to_string(Arc::new(|v| {
                if v >= THRESHOLD_AUTO - 0.05 {
                    "Auto".to_string()
                } else {
                    format!("{v:.1} dB")
                }
            }))
            .with_string_to_value(Arc::new(|s| {
                if s.trim().eq_ignore_ascii_case("auto") {
                    Some(THRESHOLD_AUTO)
                } else {
                    units::parse_db(s).map(|v| v as f32)
                }
            })),
            attack: percent_param("Attack"),
            release: percent_param("Release"),
            sidechain: BoolParam::new("External Side Chain", false),
        }
    }
}

fn percent_param(name: &str) -> FloatParam {
    FloatParam::new(name, 50.0, FloatRange::Linear { min: 0.0, max: 100.0 })
        .with_unit("%")
        .with_value_to_string(formatters::v2s_f32_rounded(0))
}

impl BandParams {
    pub fn shape(&self) -> Shape {
        self.shape.value().shape()
    }

    pub fn is_dynamic(&self) -> bool {
        self.shape().supports_dynamics() && self.dyn_range.value().abs() > 0.005
    }

}

/// Applies analog-console-like gain/Q interaction to bell filters.
pub fn effective_q(q: f64, gain_db: f64, shape: Shape, gain_q: bool) -> f64 {
    if gain_q && shape == Shape::Bell {
        q * (1.0 + gain_db.abs() / 18.0)
    } else {
        q
    }
}

#[derive(Params)]
pub struct EqParams {
    #[nested(array, group = "Band")]
    pub bands: [BandParams; NUM_BANDS],

    #[id = "out_gain"]
    pub output_gain: FloatParam,
    #[id = "out_pan"]
    pub output_pan: FloatParam,
    #[id = "pan_mode"]
    pub pan_mode: EnumParam<PanMode>,
    #[id = "phase_inv"]
    pub phase_invert: BoolParam,
    #[id = "auto_gain"]
    pub auto_gain: BoolParam,
    #[id = "gain_scale"]
    pub gain_scale: FloatParam,
    #[id = "character"]
    pub character: EnumParam<Character>,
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

impl Default for EqParams {
    fn default() -> Self {
        Self {
            window: Default::default(),
            bands: Default::default(),
            output_gain: FloatParam::new(
                "Output Gain",
                0.0,
                FloatRange::Linear {
                    min: -36.0,
                    max: 36.0,
                },
            )
            .with_smoother(SmoothingStyle::Linear(30.0))
            .with_value_to_string(Arc::new(|v| format!("{v:+.2} dB")))
            .with_string_to_value(Arc::new(|s| units::parse_db(s).map(|v| v as f32))),
            output_pan: FloatParam::new(
                "Output Pan",
                0.0,
                FloatRange::Linear { min: -1.0, max: 1.0 },
            )
            .with_smoother(SmoothingStyle::Linear(30.0))
            .with_value_to_string(formatters::v2s_f32_panning())
            .with_string_to_value(formatters::s2v_f32_panning()),
            pan_mode: EnumParam::new("Output Pan Mode", PanMode::LeftRight),
            phase_invert: BoolParam::new("Phase Invert", false),
            auto_gain: BoolParam::new("Auto Gain", false),
            gain_scale: FloatParam::new(
                "Gain Scale",
                100.0,
                FloatRange::Linear {
                    min: -100.0,
                    max: 200.0,
                },
            )
            .with_smoother(SmoothingStyle::Linear(30.0))
            .with_unit("%")
            .with_value_to_string(formatters::v2s_f32_rounded(0)),
            character: EnumParam::new("Character", Character::Clean),
            bypass: BoolParam::new("Bypass", false),

            analyzer: Arc::new(RwLock::new(AnalyzerSettings::default())),
            display: Arc::new(RwLock::new(DisplaySettings::default())),
        }
    }
}
