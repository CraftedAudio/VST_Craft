//! Smoother parameters. Parameter IDs are stored in projects and presets: never change one
//! after release.

use birchsound_dsp::curve::{Node, NODES};
use birchsound_dsp::detect::{Tuning, MAX_CUT_DB};
use birchsound_dsp::grid::BANDS;
use birchsound_dsp::smoother::{FrozenCurve, Quality, Settings};
use craft_dsp::filter::Shape;
use craft_dsp::units;
use nice_plug::params::persist::PersistentField;
use nice_plug::prelude::*;
use serde::{Deserialize, Serialize};
use std::sync::atomic::Ordering;
use std::sync::{Arc, RwLock};

pub const MAX_NODE_DEPTH: f32 = 15.0;
pub const MIN_FREQ: f32 = 20.0;
pub const MAX_FREQ: f32 = 20_000.0;

#[derive(Enum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    #[id = "soft"]
    Soft,
    #[id = "hard"]
    Hard,
}

#[derive(Enum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum StereoMode {
    #[id = "lr"]
    #[name = "L/R"]
    LeftRight,
    #[id = "ms"]
    #[name = "M/S"]
    MidSide,
}

#[derive(Enum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum QualityParam {
    #[id = "normal"]
    Normal,
    #[id = "high"]
    High,
    #[id = "ultra"]
    Ultra,
}

#[derive(Enum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum NodeShape {
    #[id = "low_cut"]
    #[name = "Low Cut"]
    LowCut,
    #[id = "low_shelf"]
    #[name = "Low Shelf"]
    LowShelf,
    #[id = "high_shelf"]
    #[name = "High Shelf"]
    HighShelf,
    #[id = "high_cut"]
    #[name = "High Cut"]
    HighCut,
    #[id = "bell"]
    Bell,
    #[id = "band_pass"]
    #[name = "Band Pass"]
    BandPass,
    #[id = "band_reject"]
    #[name = "Band Reject"]
    BandReject,
    #[id = "tilt"]
    Tilt,
}

impl NodeShape {
    pub const ALL: [NodeShape; 8] = [
        NodeShape::LowCut,
        NodeShape::LowShelf,
        NodeShape::HighShelf,
        NodeShape::HighCut,
        NodeShape::Bell,
        NodeShape::BandPass,
        NodeShape::BandReject,
        NodeShape::Tilt,
    ];

    pub fn shape(self) -> Shape {
        match self {
            NodeShape::LowCut => Shape::LowCut,
            NodeShape::LowShelf => Shape::LowShelf,
            NodeShape::HighShelf => Shape::HighShelf,
            NodeShape::HighCut => Shape::HighCut,
            NodeShape::Bell => Shape::Bell,
            NodeShape::BandPass => Shape::BandPass,
            NodeShape::BandReject => Shape::Notch,
            NodeShape::Tilt => Shape::TiltShelf,
        }
    }

    pub fn name(self) -> &'static str {
        Self::variants()[self.to_index()]
    }

    /// Cut filters have a slope; the other shapes have a Q.
    pub fn has_slope(self) -> bool {
        matches!(self, NodeShape::LowCut | NodeShape::HighCut)
    }

    pub fn has_depth(self) -> bool {
        !matches!(self, NodeShape::LowCut | NodeShape::HighCut | NodeShape::BandReject)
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
    #[id = "36"]
    #[name = "36 dB/oct"]
    S36,
    #[id = "48"]
    #[name = "48 dB/oct"]
    S48,
    #[id = "72"]
    #[name = "72 dB/oct"]
    S72,
}

impl Slope {
    pub fn db(self) -> f32 {
        [6.0, 12.0, 24.0, 36.0, 48.0, 72.0][self.to_index()]
    }
}

#[derive(Params)]
pub struct NodeParams {
    /// Whether the node exists.
    #[id = "used"]
    pub used: BoolParam,
    #[id = "on"]
    pub on: BoolParam,
    #[id = "shape"]
    pub shape: EnumParam<NodeShape>,
    #[id = "freq"]
    pub freq: FloatParam,
    #[id = "depth"]
    pub depth: FloatParam,
    #[id = "q"]
    pub q: FloatParam,
    #[id = "slope"]
    pub slope: EnumParam<Slope>,
    #[id = "focus"]
    pub focus: FloatParam,
    #[id = "maxcut"]
    pub max_cut: FloatParam,
}

impl NodeParams {
    fn new(i: usize) -> Self {
        let n = |what: &str| format!("Band {} {what}", i + 1);
        Self {
            used: BoolParam::new(n("Used"), false),
            on: BoolParam::new(n("Enabled"), true),
            shape: EnumParam::new(n("Shape"), NodeShape::Bell),
            freq: FloatParam::new(n("Frequency"), 1000.0, FloatRange::Skewed { min: MIN_FREQ, max: MAX_FREQ, factor: FloatRange::skew_factor(-2.2) })
                .with_value_to_string(Arc::new(|v| units::format_freq(v as f64)))
                .with_string_to_value(Arc::new(parse_freq)),
            depth: FloatParam::new(n("Depth"), 0.0, FloatRange::Linear { min: -MAX_NODE_DEPTH, max: MAX_NODE_DEPTH }).with_step_size(0.1).with_unit(" dB"),
            q: FloatParam::new(n("Q"), 1.0, FloatRange::Skewed { min: 0.1, max: 20.0, factor: FloatRange::skew_factor(-2.0) })
                .with_value_to_string(formatters::v2s_f32_rounded(2)),
            slope: EnumParam::new(n("Slope"), Slope::S24),
            focus: focus(n("Focus")),
            max_cut: max_cut(n("Max Cut")),
        }
    }

    pub fn node(&self) -> Node {
        let shape = self.shape.value();
        Node {
            on: self.used.value() && self.on.value(),
            shape: shape.shape(),
            freq: self.freq.value(),
            depth: self.depth.value(),
            q: if shape.has_slope() { 1.0 } else { self.q.value() },
            slope_db: if shape.has_slope() { self.slope.value().db() } else { 12.0 },
            focus: self.focus.value() / 100.0,
            max_cut: limit(self.max_cut.value()),
            flip: false,
        }
    }
}

/// What the editor remembers with the project.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct View {
    pub side_panel: bool,
    pub spectrum: bool,
    /// Full scale of the reduction graph, in dB.
    pub range: f32,
    pub lock_quality: bool,
    pub lock_latency: bool,
}

impl Default for View {
    fn default() -> Self {
        Self { side_panel: true, spectrum: true, range: 12.0, lock_quality: false, lock_latency: false }
    }
}

/// The learned curve, saved with the project.
#[derive(Clone, Default)]
pub struct Frozen(pub Arc<FrozenCurve>);

#[derive(Debug, Default, Serialize, Deserialize)]
pub struct FrozenData {
    depth: f32,
    /// One list per channel; empty when nothing has been learned.
    cuts: Vec<Vec<f32>>,
}

impl<'a> PersistentField<'a, FrozenData> for Frozen {
    fn set(&self, data: FrozenData) {
        let ok = data.cuts.len() == 2 && data.cuts.iter().all(|c| c.len() == BANDS && c.iter().all(|v| (0.0..=MAX_CUT_DB).contains(v)));
        self.0.ready.store(false, Ordering::Release);
        if ok && data.depth.is_finite() {
            for (to, from) in self.0.cuts.iter().flatten().zip(data.cuts.iter().flatten()) {
                to.store(*from, Ordering::Relaxed);
            }
            self.0.depth.store(data.depth, Ordering::Relaxed);
            self.0.ready.store(true, Ordering::Release);
        }
    }

    fn map<F, R>(&self, f: F) -> R
    where
        F: Fn(&FrozenData) -> R,
    {
        let c = &self.0;
        let cuts = if c.ready.load(Ordering::Acquire) {
            // Two decimals are plenty and keep projects small
            c.cuts.iter().map(|c| c.iter().map(|v| (v.load(Ordering::Relaxed) * 100.0).round() / 100.0).collect()).collect()
        } else {
            Vec::new()
        };
        f(&FrozenData { depth: c.depth.load(Ordering::Relaxed), cuts })
    }
}

#[derive(Params)]
pub struct SmootherParams {
    #[id = "mode"]
    pub mode: EnumParam<Mode>,
    #[id = "depth"]
    pub depth: FloatParam,
    #[id = "detail"]
    pub detail: FloatParam,
    #[id = "attack"]
    pub attack: FloatParam,
    #[id = "release"]
    pub release: FloatParam,

    #[id = "stereo_mode"]
    pub stereo_mode: EnumParam<StereoMode>,
    #[id = "link"]
    pub link: FloatParam,
    #[id = "focus"]
    pub focus: FloatParam,
    #[id = "detail_low"]
    pub detail_low: FloatParam,
    #[id = "detail_high"]
    pub detail_high: FloatParam,
    #[id = "attack_low"]
    pub attack_low: FloatParam,
    #[id = "attack_high"]
    pub attack_high: FloatParam,
    #[id = "release_low"]
    pub release_low: FloatParam,
    #[id = "release_high"]
    pub release_high: FloatParam,
    #[id = "max_cut"]
    pub max_cut: FloatParam,
    #[id = "wet_trim"]
    pub wet_trim: FloatParam,
    #[id = "protect_harm"]
    pub protect_harmonics: FloatParam,
    #[id = "protect_trans"]
    pub protect_transients: FloatParam,

    #[id = "bypass"]
    pub bypass: BoolParam,
    #[id = "delta"]
    pub delta: BoolParam,
    #[id = "freeze"]
    pub freeze: BoolParam,
    #[id = "auto_gain"]
    pub auto_gain: BoolParam,
    #[id = "mix"]
    pub mix: FloatParam,
    #[id = "out_gain"]
    pub out_gain: FloatParam,
    #[id = "quality"]
    pub quality: EnumParam<QualityParam>,
    #[id = "linear_phase"]
    pub linear_phase: BoolParam,
    #[id = "low_latency"]
    pub low_latency: BoolParam,
    #[id = "sidechain"]
    pub sidechain: BoolParam,
    #[id = "sc_listen"]
    pub sidechain_listen: BoolParam,

    #[nested(array, group = "Band")]
    pub nodes: [NodeParams; NODES],

    #[persist = "frozen"]
    pub frozen: Frozen,
    #[persist = "view"]
    pub view: RwLock<View>,
    /// The editor window's size in this instance, saved with the project.
    #[persist = "editor-size"]
    pub window: craft_gui::window::Remembered,
}

/// Frequencies as people type them: "6300", "6.3k", "6,3k" or "6k3".
fn parse_freq(s: &str) -> Option<f32> {
    let s = s.trim().to_lowercase().replace(',', ".");
    let s = match s.split_once('k') {
        Some((whole, rest)) if rest.starts_with(|c: char| c.is_ascii_digit()) && !whole.contains('.') => format!("{whole}.{rest}k"),
        _ => s,
    };
    units::parse_freq(&s).map(|v| v as f32)
}

/// A 0..10 control.
fn amount(name: &str, default: f32) -> FloatParam {
    FloatParam::new(name, default, FloatRange::Linear { min: 0.0, max: 10.0 }).with_step_size(0.1)
}

fn tilt(name: &str) -> FloatParam {
    FloatParam::new(name, 0.0, FloatRange::Linear { min: -10.0, max: 10.0 })
        .with_step_size(0.1)
        .with_value_to_string(Arc::new(|v| if v == 0.0 { "0".into() } else { format!("{v:+.1}") }))
}

fn gain(name: &str) -> FloatParam {
    FloatParam::new(name, 0.0, FloatRange::Linear { min: -24.0, max: 24.0 }).with_step_size(0.1).with_unit(" dB")
}

fn percent(name: &str, default: f32) -> FloatParam {
    FloatParam::new(name, default, FloatRange::Linear { min: 0.0, max: 100.0 }).with_step_size(1.0).with_unit(" %").with_value_to_string(formatters::v2s_f32_rounded(0))
}

/// -100 = first channel (left or mid) only, 100 = second (right or side) only.
fn focus(name: impl Into<String>) -> FloatParam {
    FloatParam::new(name, 0.0, FloatRange::Linear { min: -100.0, max: 100.0 })
        .with_step_size(1.0)
        .with_value_to_string(Arc::new(|v| match v.round() as i32 {
            0 => "Even".into(),
            v if v < 0 => format!("L/M {}", -v),
            v => format!("R/S {v}"),
        }))
        .with_string_to_value(Arc::new(|s| {
            let s = s.trim().to_lowercase();
            if s == "even" {
                return Some(0.0);
            }
            let digits: String = s.chars().filter(|c| c.is_ascii_digit() || matches!(c, '.' | '-')).collect();
            let v: f32 = digits.parse().ok()?;
            Some(if s.starts_with(['l', 'm']) { -v.abs() } else { v })
        }))
}

/// The top of the range means no limit.
fn max_cut(name: impl Into<String>) -> FloatParam {
    FloatParam::new(name, MAX_CUT_DB, FloatRange::Skewed { min: 0.5, max: MAX_CUT_DB, factor: FloatRange::skew_factor(-1.5) })
        .with_step_size(0.1)
        .with_value_to_string(Arc::new(|v| if limit(v).is_none() { "Off".into() } else { format!("{v:.1} dB") }))
        .with_string_to_value(Arc::new(|s| if s.trim().eq_ignore_ascii_case("off") { Some(MAX_CUT_DB) } else { units::parse_db(s).map(|v| v.abs() as f32) }))
}

fn limit(v: f32) -> Option<f32> {
    (v < MAX_CUT_DB - 0.05).then_some(v)
}

impl Default for SmootherParams {
    fn default() -> Self {
        Self {
            mode: EnumParam::new("Mode", Mode::Soft),
            depth: amount("Depth", 5.0),
            detail: amount("Detail", 5.0),
            attack: amount("Attack", 5.0),
            release: amount("Release", 3.0),
            stereo_mode: EnumParam::new("Stereo Mode", StereoMode::LeftRight),
            link: percent("Stereo Link", 100.0),
            focus: focus("Stereo Focus"),
            detail_low: tilt("Detail Tilt Low"),
            detail_high: tilt("Detail Tilt High"),
            attack_low: tilt("Attack Tilt Low"),
            attack_high: tilt("Attack Tilt High"),
            release_low: tilt("Release Tilt Low"),
            release_high: tilt("Release Tilt High"),
            max_cut: max_cut("Max Cut"),
            wet_trim: gain("Wet Trim"),
            protect_harmonics: percent("Protect Harmonics", 0.0),
            protect_transients: percent("Protect Transients", 0.0),
            bypass: BoolParam::new("Bypass", false),
            delta: BoolParam::new("Delta", false),
            freeze: BoolParam::new("Freeze", false),
            auto_gain: BoolParam::new("Auto Gain", false),
            mix: percent("Mix", 100.0),
            out_gain: gain("Out Gain"),
            quality: EnumParam::new("Quality", QualityParam::Normal),
            linear_phase: BoolParam::new("Linear Phase", false),
            low_latency: BoolParam::new("Low Latency", false),
            sidechain: BoolParam::new("Side Chain", false),
            sidechain_listen: BoolParam::new("Side Chain Listen", false),
            nodes: std::array::from_fn(NodeParams::new),
            frozen: Frozen::default(),
            view: RwLock::default(),
            window: Default::default(),
        }
    }
}

impl SmootherParams {
    /// The overall Max Cut in dB; infinite when off.
    pub fn overall_limit(&self) -> f32 {
        limit(self.max_cut.value()).unwrap_or(f32::INFINITY)
    }

    /// The engine settings for the current values, without the parts that aren't parameters.
    pub fn settings(&self) -> Settings {
        Settings {
            tuning: Tuning {
                hard: self.mode.value() == Mode::Hard,
                detail: self.detail.value(),
                attack: self.attack.value(),
                release: self.release.value(),
                detail_tilt: [self.detail_low.value(), self.detail_high.value()],
                attack_tilt: [self.attack_low.value(), self.attack_high.value()],
                release_tilt: [self.release_low.value(), self.release_high.value()],
            },
            depth: self.depth.value(),
            mid_side: self.stereo_mode.value() == StereoMode::MidSide,
            link: self.link.value() / 100.0,
            focus: self.focus.value() / 100.0,
            max_cut: limit(self.max_cut.value()),
            wet_trim_db: self.wet_trim.value(),
            mix: self.mix.value() / 100.0,
            out_db: self.out_gain.value(),
            delta: self.delta.value(),
            bypass: self.bypass.value(),
            quality: match self.quality.value() {
                QualityParam::Normal => Quality::Normal,
                QualityParam::High => Quality::High,
                QualityParam::Ultra => Quality::Ultra,
            },
            linear: self.linear_phase.value(),
            low_latency: self.low_latency.value(),
            sidechain: self.sidechain.value(),
            sidechain_listen: self.sidechain_listen.value(),
            nodes: std::array::from_fn(|i| self.nodes[i].node()),
            listen: None,
            listen_delta: true,
            protect_harmonics: self.protect_harmonics.value() / 100.0,
            protect_transients: self.protect_transients.value() / 100.0,
            auto_gain: self.auto_gain.value(),
            freeze: self.freeze.value(),
            learn: false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn learned_curves_survive_saving() {
        let a = Frozen::default();
        assert_eq!(a.map(|d| d.cuts.len()), 0);
        a.0.cuts[1][40].store(6.25, Ordering::Relaxed);
        a.0.depth.store(4.0, Ordering::Relaxed);
        a.0.ready.store(true, Ordering::Release);
        let json = a.map(|d| serde_json::to_string(d).unwrap());
        let b = Frozen::default();
        PersistentField::set(&b, serde_json::from_str(&json).unwrap());
        assert!(b.0.ready.load(Ordering::Acquire));
        assert_eq!(b.0.cuts[1][40].load(Ordering::Relaxed), 6.25);
        // Damaged data clears the curve instead of loading it
        PersistentField::set(&b, FrozenData { depth: 1.0, cuts: vec![vec![0.0; 3]; 2] });
        assert!(!b.0.ready.load(Ordering::Acquire));
    }

    #[test]
    fn values_can_be_typed() {
        let p = SmootherParams::default();
        let plain = |f: &FloatParam, s: &str| f.string_to_normalized_value(s).map(|n| f.preview_plain(n));
        assert!((plain(&p.nodes[0].freq, "6k3").unwrap() - 6300.0).abs() < 5.0);
        assert!((plain(&p.nodes[0].freq, "6,3k").unwrap() - 6300.0).abs() < 5.0);
        assert_eq!(plain(&p.focus, "L 40"), Some(-40.0));
        assert_eq!(plain(&p.focus, "R/S 25"), Some(25.0));
        assert_eq!(plain(&p.max_cut, "off"), Some(MAX_CUT_DB));
        assert!((plain(&p.max_cut, "6 dB").unwrap() - 6.0).abs() < 0.06);
    }
}
