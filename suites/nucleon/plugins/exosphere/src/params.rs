//! Exosphere parameters. Parameter IDs are stored in projects and presets: never change one
//! after release.
//!
//! Every module has its own parameter set (prefixed with the module's ID), always present
//! whether the module is in the chain or not. The chain itself is the hidden `slot_N`
//! parameters, so presets, undo and A/B comparisons include the chain order.

use crate::modules::*;
use craft_dsp::units;
use nice_plug::prelude::*;
use nucleon_dsp::channels::ChannelMode;
use nucleon_dsp::crossover::CrossoverType;
use serde::{Deserialize, Serialize};
use std::sync::{Arc, RwLock};

pub const SLOTS: usize = 21;

// ------------------------------------------------------------------------------------------
// Shared enums
// ------------------------------------------------------------------------------------------

#[derive(Enum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum ModuleKind {
    #[id = "none"]
    #[name = "Empty"]
    Empty,
    #[id = "eq1"]
    #[name = "Equalizer 1"]
    Equalizer1,
    #[id = "eq2"]
    #[name = "Equalizer 2"]
    Equalizer2,
    #[id = "dyneq"]
    #[name = "Dynamic EQ"]
    DynamicEq,
    #[id = "dyn"]
    Dynamics,
    #[id = "harm"]
    Harmonics,
    #[id = "width"]
    #[name = "Stereo Width"]
    StereoWidth,
    #[id = "micro"]
    Microdynamics,
    #[id = "max"]
    Maximizer,
    #[id = "bass"]
    #[name = "Bass Shaper"]
    BassShaper,
    #[id = "clar"]
    Clarifier,
    #[id = "lowc"]
    #[name = "Low Contrast"]
    LowContrast,
    #[id = "rebal"]
    #[name = "Mix Rebalance"]
    MixRebalance,
    #[id = "match"]
    #[name = "Match EQ"]
    MatchEq,
    #[id = "reso"]
    #[name = "Resonance Tamer"]
    ResonanceTamer,
    #[id = "tonal"]
    #[name = "Tonal Balancer"]
    TonalBalancer,
    #[id = "srceq"]
    #[name = "Source EQ"]
    SourceEq,
    #[id = "restore"]
    #[name = "Peak Restore"]
    PeakRestore,
    #[id = "rcomp"]
    #[name = "Retro Compressor"]
    RetroCompressor,
    #[id = "req"]
    #[name = "Retro EQ"]
    RetroEq,
    #[id = "rlim"]
    #[name = "Retro Limiter"]
    RetroLimiter,
    #[id = "rtape"]
    #[name = "Retro Tape"]
    RetroTape,
}

impl ModuleKind {
    /// Every module, in the order of the add menu.
    pub const ALL: [ModuleKind; 21] = [
        ModuleKind::BassShaper,
        ModuleKind::Clarifier,
        ModuleKind::DynamicEq,
        ModuleKind::Dynamics,
        ModuleKind::Equalizer1,
        ModuleKind::Equalizer2,
        ModuleKind::Harmonics,
        ModuleKind::StereoWidth,
        ModuleKind::Microdynamics,
        ModuleKind::LowContrast,
        ModuleKind::MixRebalance,
        ModuleKind::MatchEq,
        ModuleKind::Maximizer,
        ModuleKind::ResonanceTamer,
        ModuleKind::TonalBalancer,
        ModuleKind::SourceEq,
        ModuleKind::PeakRestore,
        ModuleKind::RetroCompressor,
        ModuleKind::RetroEq,
        ModuleKind::RetroLimiter,
        ModuleKind::RetroTape,
    ];

    pub fn name(self) -> &'static str {
        Self::variants()[self.to_index()]
    }

    /// Short label for the chain tiles.
    pub fn short(self) -> &'static str {
        match self {
            ModuleKind::Empty => "",
            ModuleKind::Equalizer1 => "EQ 1",
            ModuleKind::Equalizer2 => "EQ 2",
            ModuleKind::DynamicEq => "Dyn EQ",
            ModuleKind::Dynamics => "Dynamics",
            ModuleKind::Harmonics => "Harmonics",
            ModuleKind::StereoWidth => "Width",
            ModuleKind::Microdynamics => "Micro",
            ModuleKind::Maximizer => "Maximizer",
            ModuleKind::BassShaper => "Bass",
            ModuleKind::Clarifier => "Clarifier",
            ModuleKind::LowContrast => "Low Contr.",
            ModuleKind::MixRebalance => "Rebalance",
            ModuleKind::MatchEq => "Match EQ",
            ModuleKind::ResonanceTamer => "Resonance",
            ModuleKind::TonalBalancer => "Tonal Bal.",
            ModuleKind::SourceEq => "Source EQ",
            ModuleKind::PeakRestore => "Restore",
            ModuleKind::RetroCompressor => "Retro Comp",
            ModuleKind::RetroEq => "Retro EQ",
            ModuleKind::RetroLimiter => "Retro Lim",
            ModuleKind::RetroTape => "Retro Tape",
        }
    }

    /// Channel modes the module offers (Stereo is always first).
    pub fn modes(self) -> &'static [ChannelModeParam] {
        use ChannelModeParam::*;
        match self {
            ModuleKind::Equalizer1 | ModuleKind::Equalizer2 | ModuleKind::DynamicEq | ModuleKind::MatchEq | ModuleKind::RetroEq => &[Stereo, MidSide, LeftRight, TransientSustain],
            ModuleKind::Clarifier | ModuleKind::LowContrast | ModuleKind::ResonanceTamer | ModuleKind::TonalBalancer | ModuleKind::Harmonics => &[Stereo, MidSide, TransientSustain],
            ModuleKind::Dynamics | ModuleKind::Microdynamics | ModuleKind::RetroCompressor => &[Stereo, MidSide],
            ModuleKind::StereoWidth => &[Stereo, TransientSustain],
            _ => &[Stereo],
        }
    }

}

#[derive(Enum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChannelModeParam {
    #[id = "stereo"]
    Stereo,
    #[id = "ms"]
    #[name = "Mid/Side"]
    MidSide,
    #[id = "lr"]
    #[name = "Left/Right"]
    LeftRight,
    #[id = "ts"]
    #[name = "Transient/Sustain"]
    TransientSustain,
}

impl ChannelModeParam {
    pub fn mode(self) -> ChannelMode {
        match self {
            ChannelModeParam::Stereo => ChannelMode::Stereo,
            ChannelModeParam::MidSide => ChannelMode::MidSide,
            ChannelModeParam::LeftRight => ChannelMode::LeftRight,
            ChannelModeParam::TransientSustain => ChannelMode::TransientSustain,
        }
    }

    pub fn name(self) -> &'static str {
        Self::variants()[self.to_index()]
    }
}

#[derive(Enum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum LaneSolo {
    #[id = "none"]
    #[name = "Off"]
    Off,
    #[id = "a"]
    A,
    #[id = "b"]
    B,
}

impl LaneSolo {
    pub fn lane(self) -> Option<usize> {
        match self {
            LaneSolo::Off => None,
            LaneSolo::A => Some(0),
            LaneSolo::B => Some(1),
        }
    }
}

#[derive(Enum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum XoverParam {
    #[id = "analog"]
    Analog,
    #[id = "digital"]
    #[name = "Digital (linear phase)"]
    Digital,
    #[id = "hybrid"]
    Hybrid,
}

impl XoverParam {
    pub fn kind(self) -> CrossoverType {
        match self {
            XoverParam::Analog => CrossoverType::Analog,
            XoverParam::Digital => CrossoverType::Digital,
            XoverParam::Hybrid => CrossoverType::Hybrid,
        }
    }
}

#[derive(Enum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum SourceFocusParam {
    #[id = "full"]
    #[name = "Full Mix"]
    FullMix,
    #[id = "vocals"]
    Vocals,
    #[id = "bass"]
    Bass,
    #[id = "drums"]
    Drums,
}

#[derive(Enum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum BitDepthParam {
    #[id = "24"]
    #[name = "24 bit"]
    B24,
    #[id = "20"]
    #[name = "20 bit"]
    B20,
    #[id = "16"]
    #[name = "16 bit"]
    B16,
    #[id = "12"]
    #[name = "12 bit"]
    B12,
    #[id = "8"]
    #[name = "8 bit"]
    B8,
}

impl BitDepthParam {
    pub fn bits(self) -> u32 {
        [24, 20, 16, 12, 8][self.to_index()]
    }
}

#[derive(Enum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum DitherAmountParam {
    #[id = "off"]
    Off,
    #[id = "low"]
    Low,
    #[id = "medium"]
    Medium,
    #[id = "strong"]
    Strong,
}

#[derive(Enum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum CodecFormatParam {
    #[id = "mp3"]
    #[name = "MP3-style"]
    Mp3,
    #[id = "aac"]
    #[name = "AAC-style"]
    Aac,
}

#[derive(Enum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum BitRateParam {
    #[id = "96"]
    #[name = "96 kbps"]
    K96,
    #[id = "112"]
    #[name = "112 kbps"]
    K112,
    #[id = "128"]
    #[name = "128 kbps"]
    K128,
    #[id = "160"]
    #[name = "160 kbps"]
    K160,
    #[id = "192"]
    #[name = "192 kbps"]
    K192,
    #[id = "224"]
    #[name = "224 kbps"]
    K224,
    #[id = "256"]
    #[name = "256 kbps"]
    K256,
    #[id = "320"]
    #[name = "320 kbps"]
    K320,
}

impl BitRateParam {
    pub fn kbps(self) -> u32 {
        nucleon_dsp::codec::BIT_RATES[self.to_index()]
    }
}

// ------------------------------------------------------------------------------------------
// Constructors
// ------------------------------------------------------------------------------------------

pub fn db(name: impl Into<String>, default: f32, min: f32, max: f32) -> FloatParam {
    FloatParam::new(name, default, FloatRange::Linear { min, max })
        .with_smoother(SmoothingStyle::Linear(20.0))
        .with_step_size(0.01)
        .with_value_to_string(Arc::new(|v| format!("{v:+.1} dB")))
        .with_string_to_value(Arc::new(|s| units::parse_db(s).map(|v| v as f32)))
}

pub fn level(name: impl Into<String>, default: f32, min: f32, max: f32) -> FloatParam {
    FloatParam::new(name, default, FloatRange::Linear { min, max })
        .with_step_size(0.01)
        .with_value_to_string(Arc::new(|v| format!("{v:.1} dB")))
        .with_string_to_value(Arc::new(|s| units::parse_db(s).map(|v| v as f32)))
}

pub fn freq(name: impl Into<String>, default: f32, min: f32, max: f32) -> FloatParam {
    FloatParam::new(name, default, FloatRange::Skewed { min, max, factor: FloatRange::skew_factor(-2.0) })
        .with_value_to_string(Arc::new(|v| units::format_freq(v as f64)))
        .with_string_to_value(Arc::new(|s| units::parse_freq(s).map(|v| v as f32)))
}

pub fn pct(name: impl Into<String>, default: f32, max: f32) -> FloatParam {
    FloatParam::new(name, default, FloatRange::Linear { min: 0.0, max })
        .with_step_size(0.1)
        .with_unit(" %")
        .with_value_to_string(formatters::v2s_f32_rounded(0))
}

pub fn bipolar(name: impl Into<String>, default: f32, range: f32) -> FloatParam {
    FloatParam::new(name, default, FloatRange::Linear { min: -range, max: range })
        .with_step_size(0.1)
        .with_value_to_string(formatters::v2s_f32_rounded(0))
}

pub fn ms(name: impl Into<String>, default: f32, min: f32, max: f32) -> FloatParam {
    FloatParam::new(name, default, FloatRange::Skewed { min, max, factor: FloatRange::skew_factor(-1.5) })
        .with_value_to_string(Arc::new(|v| if v >= 1000.0 { format!("{:.2} s", v / 1000.0) } else if v >= 10.0 { format!("{v:.0} ms") } else { format!("{v:.1} ms") }))
        .with_string_to_value(Arc::new(|s| {
            let t = s.trim().to_ascii_lowercase();
            if let Some(v) = t.strip_suffix("ms") {
                v.trim().parse().ok()
            } else if let Some(v) = t.strip_suffix('s') {
                v.trim().parse::<f32>().ok().map(|v| v * 1000.0)
            } else {
                t.parse().ok()
            }
        }))
}

pub fn q(name: impl Into<String>, default: f32) -> FloatParam {
    FloatParam::new(name, default, FloatRange::Skewed { min: 0.1, max: 30.0, factor: FloatRange::skew_factor(-2.0) })
        .with_value_to_string(Arc::new(|v| format!("{v:.2}")))
        .with_string_to_value(Arc::new(|s| s.trim().parse().ok()))
}

pub fn ratio(name: impl Into<String>, default: f32, min: f32, max: f32) -> FloatParam {
    FloatParam::new(name, default, FloatRange::Skewed { min, max, factor: FloatRange::skew_factor(-1.6) })
        .with_value_to_string(Arc::new(|v| format!("{v:.2}:1")))
        .with_string_to_value(Arc::new(|s| s.trim().trim_end_matches(":1").parse().ok()))
}

pub fn knob10(name: impl Into<String>, default: f32) -> FloatParam {
    FloatParam::new(name, default, FloatRange::Linear { min: 0.0, max: 10.0 }).with_step_size(0.05).with_value_to_string(formatters::v2s_f32_rounded(1))
}

pub fn switch(name: impl Into<String>, default: bool) -> BoolParam {
    BoolParam::new(name, default)
}

/// A monitoring switch: not automatable, not in presets.
pub fn monitor(name: impl Into<String>) -> BoolParam {
    BoolParam::new(name, false).non_automatable()
}

/// Display name of a lane ("" for A, " (B)" for B).
pub fn lane_suffix(lane: usize) -> &'static str {
    if lane == 0 {
        ""
    } else {
        " (B)"
    }
}

// ------------------------------------------------------------------------------------------
// Top level
// ------------------------------------------------------------------------------------------

#[derive(Params)]
pub struct SlotParams {
    #[id = "slot"]
    pub kind: EnumParam<ModuleKind>,
}

impl SlotParams {
    fn new(i: usize) -> Self {
        Self { kind: EnumParam::new(format!("Chain Slot {}", i + 1), ModuleKind::Empty).hide().non_automatable() }
    }
}

#[derive(Params)]
pub struct DitherParams {
    #[id = "dither_bits"]
    pub bits: EnumParam<BitDepthParam>,
    #[id = "dither_amount"]
    pub amount: EnumParam<DitherAmountParam>,
    #[id = "dither_blank"]
    pub auto_blank: BoolParam,
    #[id = "dither_harm"]
    pub harmonic_suppression: BoolParam,
    #[id = "dither_limit"]
    pub limit_peaks: BoolParam,
    #[id = "dither_shape"]
    pub shaping: FloatParam,
    #[id = "dc_filter"]
    pub dc_filter: BoolParam,
}

#[derive(Params)]
pub struct CodecParams {
    #[id = "codec_format"]
    pub format: EnumParam<CodecFormatParam>,
    #[id = "codec_rate"]
    pub rate: EnumParam<BitRateParam>,
    #[id = "codec_solo"]
    pub solo: BoolParam,
}

/// Interface state remembered per instance (not automatable, not part of presets).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ViewState {
    /// Index of the selected chain slot.
    pub selected: usize,
    pub navigator: bool,
    /// Per module kind (by index): selected view and band/node.
    pub views: Vec<u8>,
    pub meter_type: u8,
    pub meter_scale: u8,
    pub meter_source_ms: bool,
    pub meter_range: f32,
    pub spectrum_tilt: f32,
    pub spectrum_speed: u8,
    pub spectrum_type: u8,
    pub show_peak_hold: bool,
    pub zoom_bass: f32,
    pub alt_solo_q: f32,
    pub modern_gain_match: bool,
    pub show_reference_spectrum: bool,
    pub replace_input_with_reference: bool,
    pub tooltips: bool,
    pub true_peak_meters: bool,
}

impl Default for ViewState {
    fn default() -> Self {
        Self {
            selected: 0,
            navigator: false,
            views: vec![0; 32],
            meter_type: 2,
            meter_scale: 0,
            meter_source_ms: false,
            meter_range: 60.0,
            spectrum_tilt: 3.0,
            spectrum_speed: 2,
            spectrum_type: 0,
            show_peak_hold: true,
            zoom_bass: 1.0,
            alt_solo_q: 4.0,
            modern_gain_match: true,
            show_reference_spectrum: false,
            replace_input_with_reference: false,
            tooltips: true,
            true_peak_meters: false,
        }
    }
}

/// Spectrum snapshots and curves that belong to the session (Match EQ snapshots, custom
/// targets, the navigator's state, reference tracks).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SessionData {
    /// Match EQ snapshots per lane: reference and apply-to (dB on the eqfit grid).
    pub match_reference: [Vec<f32>; 2],
    pub match_apply: [Vec<f32>; 2],
    /// Custom targets made from reference files.
    pub custom_targets: Vec<crate::navigator::StoredTarget>,
    /// The tonal target the Tonal Balancer uses when set to "Navigator".
    pub navigator_tonal: Vec<f32>,
    pub navigator: crate::navigator::NavigatorState,
    /// Reference tracks (paths) and the selected one.
    pub references: Vec<crate::reference::ReferenceInfo>,
    pub reference_selected: usize,
    pub reference_gain: f32,
}

#[derive(Params)]
pub struct ExosphereParams {
    #[id = "in_l"]
    pub input_l: FloatParam,
    #[id = "in_r"]
    pub input_r: FloatParam,
    #[id = "out_l"]
    pub output_l: FloatParam,
    #[id = "out_r"]
    pub output_r: FloatParam,
    #[id = "in_link"]
    pub input_link: BoolParam,
    #[id = "out_link"]
    pub output_link: BoolParam,
    #[id = "bypass"]
    pub bypass: BoolParam,
    #[id = "gain_match"]
    pub gain_match: BoolParam,
    #[id = "mono"]
    pub mono: BoolParam,
    #[id = "swap"]
    pub swap: BoolParam,
    #[id = "ref_on"]
    pub reference_on: BoolParam,
    #[id = "codec_on"]
    pub codec_on: BoolParam,
    #[id = "dither_on"]
    pub dither_on: BoolParam,
    #[id = "focus"]
    pub source_focus: EnumParam<SourceFocusParam>,

    #[nested(array, group = "Chain")]
    pub slots: [SlotParams; SLOTS],

    #[nested(group = "Dither")]
    pub dither: DitherParams,
    #[nested(group = "Codec")]
    pub codec: CodecParams,

    #[nested(id_prefix = "eq1", group = "Equalizer 1")]
    pub eq1: Arc<EqParams>,
    #[nested(id_prefix = "eq2", group = "Equalizer 2")]
    pub eq2: Arc<EqParams>,
    #[nested(id_prefix = "deq", group = "Dynamic EQ")]
    pub dyneq: Arc<DynEqParams>,
    #[nested(id_prefix = "dyn", group = "Dynamics")]
    pub dynamics: Arc<DynamicsParams>,
    #[nested(id_prefix = "exc", group = "Harmonics")]
    pub harmonics: Arc<HarmonicsParams>,
    #[nested(id_prefix = "img", group = "Stereo Width")]
    pub width: Arc<WidthParams>,
    #[nested(id_prefix = "imp", group = "Microdynamics")]
    pub micro: Arc<MicroParams>,
    #[nested(id_prefix = "max", group = "Maximizer")]
    pub maximizer: Arc<MaximizerParams>,
    #[nested(id_prefix = "bass", group = "Bass Shaper")]
    pub bass: Arc<BassParams>,
    #[nested(id_prefix = "clr", group = "Clarifier")]
    pub clarity: Arc<ClarityParams>,
    #[nested(id_prefix = "lef", group = "Low Contrast")]
    pub low_contrast: Arc<LowContrastParams>,
    #[nested(id_prefix = "reb", group = "Mix Rebalance")]
    pub rebalance: Arc<RebalanceParams>,
    #[nested(id_prefix = "mtc", group = "Match EQ")]
    pub match_eq: Arc<MatchEqParams>,
    #[nested(id_prefix = "spc", group = "Resonance Tamer")]
    pub resonance: Arc<ResonanceParams>,
    #[nested(id_prefix = "stb", group = "Tonal Balancer")]
    pub tonal: Arc<TonalParams>,
    #[nested(id_prefix = "stm", group = "Source EQ")]
    pub source_eq: Arc<SourceEqParams>,
    #[nested(id_prefix = "unl", group = "Peak Restore")]
    pub restore: Arc<RestoreParams>,
    #[nested(id_prefix = "vcm", group = "Retro Compressor")]
    pub retro_comp: Arc<RetroCompParams>,
    #[nested(id_prefix = "veq", group = "Retro EQ")]
    pub retro_eq: Arc<RetroEqParams>,
    #[nested(id_prefix = "vlm", group = "Retro Limiter")]
    pub retro_lim: Arc<RetroLimParams>,
    #[nested(id_prefix = "vtp", group = "Retro Tape")]
    pub retro_tape: Arc<RetroTapeParams>,

    #[persist = "view"]
    pub view: Arc<RwLock<ViewState>>,
    #[persist = "session"]
    pub session: Arc<RwLock<SessionData>>,

    /// The editor window's size in this instance, saved with the project.
    #[persist = "editor-size"]
    pub window: craft_gui::window::Remembered,
}

impl Default for ExosphereParams {
    fn default() -> Self {
        Self {
            window: Default::default(),
            input_l: db("Input Gain L", 0.0, -24.0, 24.0),
            input_r: db("Input Gain R", 0.0, -24.0, 24.0),
            output_l: db("Output Gain L", 0.0, -24.0, 24.0),
            output_r: db("Output Gain R", 0.0, -24.0, 24.0),
            input_link: switch("Input Link", true),
            output_link: switch("Output Link", true),
            bypass: switch("Bypass", false),
            gain_match: switch("Gain Match", false),
            mono: monitor("Sum to Mono"),
            swap: monitor("Swap Channels"),
            reference_on: monitor("Reference Playback"),
            codec_on: monitor("Codec Monitor"),
            dither_on: switch("Dither", false),
            source_focus: EnumParam::new("Source Focus", SourceFocusParam::FullMix),
            slots: std::array::from_fn(SlotParams::new),
            dither: DitherParams {
                bits: EnumParam::new("Dither Bit Depth", BitDepthParam::B16),
                amount: EnumParam::new("Dither Amount", DitherAmountParam::Medium),
                auto_blank: switch("Dither Auto-Blanking", true),
                harmonic_suppression: switch("Dither Harmonic Suppression", false),
                limit_peaks: switch("Dither Limit Peaks", true),
                shaping: pct("Dither Noise Shaping", 50.0, 100.0),
                dc_filter: switch("DC Filter", false),
            },
            codec: CodecParams {
                format: EnumParam::new("Codec Format", CodecFormatParam::Mp3).non_automatable(),
                rate: EnumParam::new("Codec Bit Rate", BitRateParam::K128).non_automatable(),
                solo: monitor("Codec Solo Artifacts"),
            },
            eq1: Arc::new(EqParams::new("EQ1")),
            eq2: Arc::new(EqParams::new("EQ2")),
            dyneq: Arc::new(DynEqParams::new()),
            dynamics: Arc::new(DynamicsParams::new()),
            harmonics: Arc::new(HarmonicsParams::new()),
            width: Arc::new(WidthParams::new()),
            micro: Arc::new(MicroParams::new()),
            maximizer: Arc::new(MaximizerParams::new()),
            bass: Arc::new(BassParams::new()),
            clarity: Arc::new(ClarityParams::new()),
            low_contrast: Arc::new(LowContrastParams::new()),
            rebalance: Arc::new(RebalanceParams::new()),
            match_eq: Arc::new(MatchEqParams::new()),
            resonance: Arc::new(ResonanceParams::new()),
            tonal: Arc::new(TonalParams::new()),
            source_eq: Arc::new(SourceEqParams::new()),
            restore: Arc::new(RestoreParams::new()),
            retro_comp: Arc::new(RetroCompParams::new()),
            retro_eq: Arc::new(RetroEqParams::new()),
            retro_lim: Arc::new(RetroLimParams::new()),
            retro_tape: Arc::new(RetroTapeParams::new()),
            view: Arc::new(RwLock::new(ViewState::default())),
            session: Arc::new(RwLock::new(SessionData::default())),
        }
    }
}

impl ExosphereParams {
    /// The chain in slot order (empty slots skipped).
    pub fn chain(&self) -> ([ModuleKind; SLOTS], usize) {
        let mut out = [ModuleKind::Empty; SLOTS];
        let mut n = 0;
        for s in &self.slots {
            let k = s.kind.value();
            if k != ModuleKind::Empty && !out[..n].contains(&k) {
                out[n] = k;
                n += 1;
            }
        }
        (out, n)
    }

    /// The common header parameters of a module.
    pub fn header(&self, kind: ModuleKind) -> Option<Header<'_>> {
        macro_rules! h {
            ($p:expr) => {
                Some(Header { on: &$p.on, solo: &$p.solo, delta: &$p.delta })
            };
        }
        match kind {
            ModuleKind::Empty => None,
            ModuleKind::Equalizer1 => h!(self.eq1),
            ModuleKind::Equalizer2 => h!(self.eq2),
            ModuleKind::DynamicEq => h!(self.dyneq),
            ModuleKind::Dynamics => h!(self.dynamics),
            ModuleKind::Harmonics => h!(self.harmonics),
            ModuleKind::StereoWidth => h!(self.width),
            ModuleKind::Microdynamics => h!(self.micro),
            ModuleKind::Maximizer => h!(self.maximizer),
            ModuleKind::BassShaper => h!(self.bass),
            ModuleKind::Clarifier => h!(self.clarity),
            ModuleKind::LowContrast => h!(self.low_contrast),
            ModuleKind::MixRebalance => h!(self.rebalance),
            ModuleKind::MatchEq => h!(self.match_eq),
            ModuleKind::ResonanceTamer => h!(self.resonance),
            ModuleKind::TonalBalancer => h!(self.tonal),
            ModuleKind::SourceEq => h!(self.source_eq),
            ModuleKind::PeakRestore => h!(self.restore),
            ModuleKind::RetroCompressor => h!(self.retro_comp),
            ModuleKind::RetroEq => h!(self.retro_eq),
            ModuleKind::RetroLimiter => h!(self.retro_lim),
            ModuleKind::RetroTape => h!(self.retro_tape),
        }
    }

    /// The channel-mode parameters of a module, if it has any.
    pub fn lanes(&self, kind: ModuleKind) -> Option<&LaneParams> {
        match kind {
            ModuleKind::Equalizer1 => Some(&self.eq1.lanes_hdr),
            ModuleKind::Equalizer2 => Some(&self.eq2.lanes_hdr),
            ModuleKind::DynamicEq => Some(&self.dyneq.lanes_hdr),
            ModuleKind::Dynamics => Some(&self.dynamics.lanes_hdr),
            ModuleKind::Harmonics => Some(&self.harmonics.lanes_hdr),
            ModuleKind::StereoWidth => Some(&self.width.lanes_hdr),
            ModuleKind::Microdynamics => Some(&self.micro.lanes_hdr),
            ModuleKind::Clarifier => Some(&self.clarity.lanes_hdr),
            ModuleKind::LowContrast => Some(&self.low_contrast.lanes_hdr),
            ModuleKind::MatchEq => Some(&self.match_eq.lanes_hdr),
            ModuleKind::ResonanceTamer => Some(&self.resonance.lanes_hdr),
            ModuleKind::TonalBalancer => Some(&self.tonal.lanes_hdr),
            ModuleKind::RetroCompressor => Some(&self.retro_comp.lanes_hdr),
            ModuleKind::RetroEq => Some(&self.retro_eq.lanes_hdr),
            _ => None,
        }
    }
}

/// References to a module's power, solo and delta switches.
pub struct Header<'a> {
    pub on: &'a BoolParam,
    pub solo: &'a BoolParam,
    pub delta: &'a BoolParam,
}

/// Channel mode, lane switches and link of a module with two parameter sets.
#[derive(Params)]
pub struct LaneParams {
    #[id = "mode"]
    pub mode: EnumParam<ChannelModeParam>,
    #[id = "link"]
    pub link: BoolParam,
    #[id = "lane_a"]
    pub lane_a: BoolParam,
    #[id = "lane_b"]
    pub lane_b: BoolParam,
    #[id = "lane_solo"]
    pub lane_solo: EnumParam<LaneSolo>,
}

impl LaneParams {
    pub fn new(module: &str) -> Self {
        Self {
            mode: EnumParam::new(format!("{module} Channel Mode"), ChannelModeParam::Stereo),
            link: switch(format!("{module} Channel Link"), true),
            lane_a: switch(format!("{module} Channel A On"), true),
            lane_b: switch(format!("{module} Channel B On"), true),
            lane_solo: EnumParam::new(format!("{module} Channel Solo"), LaneSolo::Off).non_automatable(),
        }
    }

    /// The effective mode for a module (falls back to Stereo if the module doesn't offer it).
    pub fn mode_for(&self, kind: ModuleKind) -> ChannelMode {
        let m = self.mode.value();
        if kind.modes().contains(&m) {
            m.mode()
        } else {
            ChannelMode::Stereo
        }
    }

    pub fn lane_on(&self) -> [bool; 2] {
        [self.lane_a.value(), self.lane_b.value()]
    }
}

/// Crossover parameters of a multiband module.
#[derive(Params)]
pub struct XoverParams {
    #[id = "bands"]
    pub bands: IntParam,
    #[id = "x1"]
    pub x1: FloatParam,
    #[id = "x2"]
    pub x2: FloatParam,
    #[id = "x3"]
    pub x3: FloatParam,
    #[id = "xtype"]
    pub kind: EnumParam<XoverParam>,
    #[id = "xq"]
    pub q: FloatParam,
    #[id = "band_solo"]
    pub band_solo: IntParam,
}

impl XoverParams {
    pub fn new(module: &str, defaults: [f32; 3]) -> Self {
        Self {
            bands: IntParam::new(format!("{module} Bands"), 1, IntRange::Linear { min: 1, max: 4 }),
            x1: freq(format!("{module} Crossover 1"), defaults[0], 20.0, 20_000.0),
            x2: freq(format!("{module} Crossover 2"), defaults[1], 20.0, 20_000.0),
            x3: freq(format!("{module} Crossover 3"), defaults[2], 20.0, 20_000.0),
            kind: EnumParam::new(format!("{module} Crossover Type"), XoverParam::Analog),
            q: FloatParam::new(format!("{module} Crossover Q"), 1.0, FloatRange::Skewed { min: 0.3, max: 6.0, factor: FloatRange::skew_factor(-1.0) })
                .with_value_to_string(Arc::new(|v| format!("{v:.2}"))),
            band_solo: IntParam::new(format!("{module} Band Solo"), 0, IntRange::Linear { min: 0, max: 4 }).non_automatable(),
        }
    }

    pub fn settings(&self) -> nucleon_dsp::crossover::CrossoverSettings {
        nucleon_dsp::crossover::CrossoverSettings {
            kind: self.kind.value().kind(),
            bands: self.bands.value() as usize,
            freqs: [self.x1.value(), self.x2.value(), self.x3.value()],
            q: self.q.value(),
        }
    }

    pub fn solo(&self) -> Option<usize> {
        let b = self.band_solo.value();
        (b > 0).then(|| (b - 1) as usize)
    }

    pub fn freq_params(&self) -> [&FloatParam; 3] {
        [&self.x1, &self.x2, &self.x3]
    }
}
