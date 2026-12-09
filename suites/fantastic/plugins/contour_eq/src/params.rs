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
    /// Mid and side each get their own copy of the band, faded and offset by the band's
    /// M/S Blend controls.
    #[id = "ms_blend"]
    #[name = "M/S Blend"]
    MsBlend,
}

impl Placement {
    pub const ALL: [Placement; 6] = [
        Placement::Stereo,
        Placement::Left,
        Placement::Right,
        Placement::Mid,
        Placement::Side,
        Placement::MsBlend,
    ];

    pub fn name(self) -> &'static str {
        Self::variants()[self.to_index()]
    }

    pub fn is_mid_side(self) -> bool {
        matches!(self, Placement::Mid | Placement::Side | Placement::MsBlend)
    }
}

/// Per-band saturation color.
#[derive(Enum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum SatType {
    /// Soft, symmetric: rounds peaks, odd harmonics.
    #[id = "tape"]
    Tape,
    /// Asymmetric: adds even harmonics.
    #[id = "tube"]
    Tube,
    /// Harder knee, brighter odd harmonics.
    #[id = "transistor"]
    Transistor,
    /// Transformer-style: harmonics weighted toward the upper mids and highs.
    #[id = "sheen"]
    Sheen,
}

impl SatType {
    pub const ALL: [SatType; 4] = [SatType::Tape, SatType::Tube, SatType::Transistor, SatType::Sheen];

    pub fn name(self) -> &'static str {
        Self::variants()[self.to_index()]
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

#[derive(Enum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum SpectralMode {
    #[id = "zl"]
    #[name = "Zero Latency"]
    ZeroLatency,
    #[id = "lp"]
    #[name = "Linear Phase"]
    LinearPhase,
}

#[derive(Enum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum SpectralSource {
    #[id = "sc"]
    #[name = "Side Chain"]
    SideChain,
    #[id = "int"]
    #[name = "Internal"]
    Internal,
}

#[derive(Enum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum SpectralOrder {
    #[id = "post"]
    #[name = "Post-EQ"]
    PostEq,
    #[id = "pre"]
    #[name = "Pre-EQ"]
    PreEq,
}

#[derive(Enum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum SpectralStereo {
    #[id = "ms"]
    #[name = "M/S"]
    MidSide,
    #[id = "lr"]
    #[name = "L/R"]
    LeftRight,
}

#[derive(Enum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum WeightPlacement {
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

impl WeightPlacement {
    pub const ALL: [WeightPlacement; 5] = [
        WeightPlacement::Stereo,
        WeightPlacement::Left,
        WeightPlacement::Right,
        WeightPlacement::Mid,
        WeightPlacement::Side,
    ];

    pub fn name(self) -> &'static str {
        Self::variants()[self.to_index()]
    }

    pub fn is_mid_side(self) -> bool {
        matches!(self, WeightPlacement::Mid | WeightPlacement::Side)
    }

    pub fn from_placement(p: Placement) -> Self {
        match p {
            Placement::Left => WeightPlacement::Left,
            Placement::Right => WeightPlacement::Right,
            Placement::Mid => WeightPlacement::Mid,
            Placement::Side => WeightPlacement::Side,
            Placement::Stereo | Placement::MsBlend => WeightPlacement::Stereo,
        }
    }
}

/// Shared frequency parameter builder used by both Main EQ and Spectral Weighting EQ bands.
pub fn freq_param() -> FloatParam {
    FloatParam::new(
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
    .with_string_to_value(Arc::new(|s| units::parse_freq(s).map(|v| v as f32)))
}

/// Shared gain parameter builder used by both Main EQ and Spectral Weighting EQ bands.
pub fn gain_param() -> FloatParam {
    FloatParam::new(
        "Gain",
        0.0,
        FloatRange::Linear {
            min: -MAX_GAIN,
            max: MAX_GAIN,
        },
    )
    .with_smoother(SmoothingStyle::Linear(30.0))
    .with_value_to_string(Arc::new(|v| format!("{v:+.2} dB")))
    .with_string_to_value(Arc::new(|s| units::parse_db(s).map(|v| v as f32)))
}

/// Shared Q parameter builder used by both Main EQ and Spectral Weighting EQ bands.
pub fn q_param() -> FloatParam {
    FloatParam::new(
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
    .with_string_to_value(Arc::new(|s| s.trim().parse().ok()))
}

/// One band of the 24-band Spectral detector weighting EQ.
#[derive(Params)]
pub struct SpectralBandParams {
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
    pub placement: EnumParam<WeightPlacement>,
}

impl Default for SpectralBandParams {
    fn default() -> Self {
        Self {
            used: BoolParam::new("Used", false),
            enabled: BoolParam::new("Enabled", true),
            shape: EnumParam::new("Shape", ShapeParam::Bell),
            slope: EnumParam::new("Slope", SlopeParam::S12),
            freq: freq_param(),
            gain: gain_param(),
            q: q_param(),
            placement: EnumParam::new("Stereo Placement", WeightPlacement::Stereo),
        }
    }
}

impl SpectralBandParams {
    pub fn shape(&self) -> Shape {
        self.shape.value().shape()
    }
}

#[derive(Params)]
pub struct SpectralParams {
    #[id = "on"]
    pub enabled: BoolParam,
    #[id = "mode"]
    pub mode: EnumParam<SpectralMode>,
    #[id = "src"]
    pub source: EnumParam<SpectralSource>,
    #[id = "order"]
    pub order: EnumParam<SpectralOrder>,
    #[id = "depth"]
    pub depth: FloatParam,
    #[id = "sharp"]
    pub sharpness: FloatParam,
    #[id = "thresh"]
    pub threshold: FloatParam,
    #[id = "att"]
    pub attack: FloatParam,
    #[id = "rel"]
    pub release: FloatParam,
    #[id = "lo"]
    pub low_cut: FloatParam,
    #[id = "hi"]
    pub high_cut: FloatParam,
    #[id = "stmode"]
    pub stereo_mode: EnumParam<SpectralStereo>,
    #[id = "bal"]
    pub balance: FloatParam,
    #[id = "link"]
    pub stereo_link: FloatParam,
    #[id = "delta"]
    pub delta: BoolParam,
    #[id = "listen"]
    pub listen: BoolParam,
    #[id = "eq_on"]
    pub weight_eq_enabled: BoolParam,
    #[nested(array, group = "Spectral Band")]
    pub bands: Box<[SpectralBandParams; NUM_BANDS]>,
}

impl Default for SpectralParams {
    fn default() -> Self {
        Self {
            enabled: BoolParam::new("Spectral Enabled", false),
            mode: EnumParam::new("Spectral Mode", SpectralMode::ZeroLatency),
            source: EnumParam::new("Spectral Source", SpectralSource::SideChain),
            order: EnumParam::new("Spectral Order", SpectralOrder::PostEq),
            depth: FloatParam::new("Spectral Depth", 40.0, FloatRange::Linear { min: 0.0, max: 100.0 })
                .with_smoother(SmoothingStyle::Linear(30.0))
                .with_unit("%")
                .with_value_to_string(formatters::v2s_f32_rounded(0)),
            sharpness: FloatParam::new("Spectral Sharpness", 35.0, FloatRange::Linear { min: 0.0, max: 100.0 })
                .with_smoother(SmoothingStyle::Linear(30.0))
                .with_unit("%")
                .with_value_to_string(formatters::v2s_f32_rounded(0)),
            threshold: FloatParam::new("Spectral Threshold", -24.0, FloatRange::Linear { min: -60.0, max: 0.0 })
                .with_smoother(SmoothingStyle::Linear(20.0))
                .with_value_to_string(Arc::new(|v| format!("{v:.1} dB")))
                .with_string_to_value(Arc::new(|s| units::parse_db(s).map(|v| v as f32))),
            attack: FloatParam::new(
                "Spectral Attack",
                8.0,
                FloatRange::Skewed {
                    min: 0.5,
                    max: 200.0,
                    factor: FloatRange::skew_factor(-2.0),
                },
            )
            .with_value_to_string(Arc::new(|v| format!("{v:.1} ms")))
            .with_string_to_value(Arc::new(|s| s.trim().trim_end_matches("ms").trim().parse().ok())),
            release: FloatParam::new(
                "Spectral Release",
                120.0,
                FloatRange::Skewed {
                    min: 10.0,
                    max: 1000.0,
                    factor: FloatRange::skew_factor(-2.0),
                },
            )
            .with_value_to_string(Arc::new(|v| format!("{v:.0} ms")))
            .with_string_to_value(Arc::new(|s| s.trim().trim_end_matches("ms").trim().parse().ok())),
            low_cut: FloatParam::new(
                "Spectral Low Cut",
                20.0,
                FloatRange::Skewed {
                    min: 20.0,
                    max: 20_000.0,
                    factor: FloatRange::skew_factor(-2.0),
                },
            )
            .with_smoother(SmoothingStyle::Logarithmic(30.0))
            .with_value_to_string(Arc::new(|v| units::format_freq(v as f64)))
            .with_string_to_value(Arc::new(|s| units::parse_freq(s).map(|v| v as f32))),
            high_cut: FloatParam::new(
                "Spectral High Cut",
                20_000.0,
                FloatRange::Skewed {
                    min: 20.0,
                    max: 20_000.0,
                    factor: FloatRange::skew_factor(-2.0),
                },
            )
            .with_smoother(SmoothingStyle::Logarithmic(30.0))
            .with_value_to_string(Arc::new(|v| units::format_freq(v as f64)))
            .with_string_to_value(Arc::new(|s| units::parse_freq(s).map(|v| v as f32))),
            stereo_mode: EnumParam::new("Spectral Stereo Mode", SpectralStereo::MidSide),
            balance: FloatParam::new("Spectral Balance", 0.0, FloatRange::Linear { min: -100.0, max: 100.0 })
                .with_smoother(SmoothingStyle::Linear(30.0))
                .with_value_to_string(Arc::new(|v| {
                    let (a, b) = ms_weights(v as f64);
                    if a >= 0.999 && b >= 0.999 {
                        "Center".to_string()
                    } else if b <= 0.001 {
                        "Left / Mid".to_string()
                    } else if a <= 0.001 {
                        "Right / Side".to_string()
                    } else {
                        format!("{:.0} / {:.0}", a * 100.0, b * 100.0)
                    }
                }))
                .with_string_to_value(Arc::new(|s| {
                    let t = s.trim();
                    if t.eq_ignore_ascii_case("center") {
                        Some(0.0)
                    } else {
                        t.trim_end_matches('%').trim().parse().ok()
                    }
                })),
            stereo_link: FloatParam::new("Spectral Stereo Link", 100.0, FloatRange::Linear { min: 0.0, max: 100.0 })
                .with_unit("%")
                .with_value_to_string(formatters::v2s_f32_rounded(0)),
            delta: BoolParam::new("Spectral Delta", false),
            listen: BoolParam::new("Spectral Listen", false),
            weight_eq_enabled: BoolParam::new("Spectral Weight EQ", true),
            bands: boxed_bands(),
        }
    }
}

/// Builds a large band array directly on the heap (hosts may construct plugins on small stacks).
fn boxed_bands<T: Default, const N: usize>() -> Box<[T; N]> {
    let v: Vec<T> = (0..N).map(|_| T::default()).collect();
    match v.into_boxed_slice().try_into() {
        Ok(b) => b,
        Err(_) => unreachable!("length is N"),
    }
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

    /// Saturation color and amount (0 = off).
    #[id = "sattype"]
    pub sat_type: EnumParam<SatType>,
    #[id = "satamt"]
    pub sat_amount: FloatParam,

    /// M/S Blend placement: -100 = mid only, 0 = both in full, +100 = side only.
    #[id = "msblend"]
    pub ms_blend: FloatParam,
    /// M/S Blend placement: the side copy's frequency relative to the band, in octaves.
    #[id = "msfreq"]
    pub ms_freq: FloatParam,
    /// M/S Blend placement: the side copy's gain relative to the band, in dB.
    #[id = "msgain"]
    pub ms_gain: FloatParam,
}

impl Default for BandParams {
    fn default() -> Self {
        Self {
            used: BoolParam::new("Used", false),
            enabled: BoolParam::new("Enabled", true),
            shape: EnumParam::new("Shape", ShapeParam::Bell),
            slope: EnumParam::new("Slope", SlopeParam::S12),
            freq: freq_param(),
            gain: gain_param(),
            q: q_param(),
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

            sat_type: EnumParam::new("Saturation Type", SatType::Tape),
            sat_amount: FloatParam::new("Saturation", 0.0, FloatRange::Linear { min: 0.0, max: 100.0 })
                .with_smoother(SmoothingStyle::Linear(30.0))
                .with_unit("%")
                .with_value_to_string(formatters::v2s_f32_rounded(0)),

            ms_blend: FloatParam::new("M/S Blend", 0.0, FloatRange::Linear { min: -100.0, max: 100.0 })
                .with_smoother(SmoothingStyle::Linear(30.0))
                .with_value_to_string(Arc::new(|v| {
                    let (m, s) = ms_weights(v as f64);
                    if m >= 0.999 && s >= 0.999 {
                        "M+S".to_string()
                    } else if s <= 0.001 {
                        "Mid".to_string()
                    } else if m <= 0.001 {
                        "Side".to_string()
                    } else {
                        format!("M {:.0} / S {:.0}", m * 100.0, s * 100.0)
                    }
                }))
                .with_string_to_value(Arc::new(|s| {
                    let t = s.trim();
                    if t.eq_ignore_ascii_case("mid") || t.eq_ignore_ascii_case("m") {
                        Some(-100.0)
                    } else if t.eq_ignore_ascii_case("side") || t.eq_ignore_ascii_case("s") {
                        Some(100.0)
                    } else if t.eq_ignore_ascii_case("m+s") {
                        Some(0.0)
                    } else {
                        t.trim_end_matches('%').trim().parse().ok()
                    }
                })),
            ms_freq: FloatParam::new("Side Frequency Offset", 0.0, FloatRange::Linear { min: -3.0, max: 3.0 })
                .with_smoother(SmoothingStyle::Linear(30.0))
                .with_value_to_string(Arc::new(|v| format!("{v:+.2} oct")))
                .with_string_to_value(Arc::new(|s| s.trim().trim_end_matches("oct").trim().parse().ok())),
            ms_gain: FloatParam::new("Side Gain Offset", 0.0, FloatRange::Linear { min: -MAX_GAIN, max: MAX_GAIN })
                .with_smoother(SmoothingStyle::Linear(30.0))
                .with_value_to_string(Arc::new(|v| format!("{v:+.2} dB")))
                .with_string_to_value(Arc::new(|s| units::parse_db(s).map(|v| v as f32))),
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

/// Mid and side weights for an M/S Blend value (-100 = mid only, 0 = both, +100 = side only).
pub fn ms_weights(blend: f64) -> (f64, f64) {
    let b = (blend / 100.0).clamp(-1.0, 1.0);
    ((1.0 - b).min(1.0), (1.0 + b).min(1.0))
}

/// The two copies of an M/S Blend band, from the band's design (gain already scaled and with
/// dynamics applied) and its blend controls. Returns `[(mid design, mid mix), (side design, side
/// mix)]`: gain shapes fade by scaling their gain (mix stays 1); shapes without gain fade by
/// mixing the filtered signal with the dry one.
pub fn ms_blend_designs(
    base: &craft_dsp::filter::BandDesign,
    blend: f64,
    freq_oct: f64,
    side_gain_db: f64,
    gain_q: bool,
) -> [(craft_dsp::filter::BandDesign, f64); 2] {
    let (mw, sw) = ms_weights(blend);
    let side_freq = (base.freq * 2f64.powf(freq_oct)).clamp(MIN_FREQ as f64, MAX_FREQ as f64);
    let make = |w: f64, freq: f64, extra: f64| {
        let mut d = craft_dsp::filter::BandDesign { freq, ..*base };
        if base.shape.has_gain() {
            d.gain_db = ((base.gain_db + extra) * w).clamp(-60.0, 60.0);
            (d, 1.0)
        } else {
            (d, w)
        }
    };
    let (mut mid, mut side) = (make(mw, base.freq, 0.0), make(sw, side_freq, side_gain_db));
    for (d, _) in [&mut mid, &mut side] {
        d.q = effective_q(d.q, d.gain_db, d.shape, gain_q);
    }
    [mid, side]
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
    pub bands: Box<[BandParams; NUM_BANDS]>,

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

    #[nested(id_prefix = "spec", group = "Spectral")]
    pub spectral: SpectralParams,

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
            bands: boxed_bands(),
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

            spectral: SpectralParams::default(),

            analyzer: Arc::new(RwLock::new(AnalyzerSettings::default())),
            display: Arc::new(RwLock::new(DisplaySettings::default())),
        }
    }
}
