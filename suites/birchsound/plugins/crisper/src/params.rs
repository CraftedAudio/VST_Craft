//! Crisper parameters. Parameter IDs are stored in projects and presets: never change one
//! after release.

use birchsound_dsp::curve::{Node, NODES};
use birchsound_dsp::analysis::Quality;
use birchsound_dsp::crisper::{Length, Settings};
use birchsound_dsp::transient::Tuning;
use craft_dsp::filter::Shape;
use craft_dsp::units;
use nice_plug::prelude::*;
use serde::{Deserialize, Serialize};
use std::sync::{Arc, RwLock};

pub const MAX_NODE_DEPTH: f32 = 15.0;
pub const MIN_FREQ: f32 = 20.0;
pub const MAX_FREQ: f32 = 20_000.0;

#[derive(Enum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    #[id = "cut"]
    Cut,
    #[id = "boost"]
    Boost,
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
pub enum WindowParam {
    #[id = "short"]
    Short,
    #[id = "medium"]
    Medium,
    #[id = "long"]
    Long,
}

#[derive(Enum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum NodeShape {
    #[id = "bell"]
    Bell,
    #[id = "low_shelf"]
    #[name = "Low Shelf"]
    LowShelf,
    #[id = "high_shelf"]
    #[name = "High Shelf"]
    HighShelf,
    #[id = "tilt"]
    Tilt,
}

impl NodeShape {
    pub const ALL: [NodeShape; 4] = [NodeShape::Bell, NodeShape::LowShelf, NodeShape::HighShelf, NodeShape::Tilt];

    pub fn shape(self) -> Shape {
        match self {
            NodeShape::Bell => Shape::Bell,
            NodeShape::LowShelf => Shape::LowShelf,
            NodeShape::HighShelf => Shape::HighShelf,
            NodeShape::Tilt => Shape::TiltShelf,
        }
    }

    pub fn name(self) -> &'static str {
        Self::variants()[self.to_index()]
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

/// One of the two outer nodes.
#[derive(Params)]
pub struct CutParams {
    #[id = "on"]
    pub on: BoolParam,
    #[id = "freq"]
    pub freq: FloatParam,
    #[id = "slope"]
    pub slope: EnumParam<Slope>,
}

/// One of the three middle nodes.
#[derive(Params)]
pub struct BandParams {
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
    /// Does the opposite of the Cut / Boost switch.
    #[id = "flip"]
    pub flip: BoolParam,
}

fn frequency(name: String, default: f32) -> FloatParam {
    FloatParam::new(name, default, FloatRange::Skewed { min: MIN_FREQ, max: MAX_FREQ, factor: FloatRange::skew_factor(-2.2) })
        .with_value_to_string(Arc::new(|v| units::format_freq(v as f64)))
        .with_string_to_value(Arc::new(parse_freq))
}

impl CutParams {
    fn new(name: &str, freq: f32) -> Self {
        Self {
            on: BoolParam::new(format!("{name} Enabled"), false),
            freq: frequency(format!("{name} Frequency"), freq),
            slope: EnumParam::new(format!("{name} Slope"), Slope::S24),
        }
    }
}

impl BandParams {
    fn new(i: usize) -> Self {
        let n = |what: &str| format!("Band {} {what}", i + 1);
        Self {
            on: BoolParam::new(n("Enabled"), true),
            shape: EnumParam::new(n("Shape"), NodeShape::Bell),
            freq: frequency(n("Frequency"), [150.0, 1200.0, 6000.0][i]),
            depth: FloatParam::new(n("Depth"), 0.0, FloatRange::Linear { min: -MAX_NODE_DEPTH, max: MAX_NODE_DEPTH }).with_step_size(0.1).with_unit(" dB"),
            q: FloatParam::new(n("Q"), 0.7, FloatRange::Skewed { min: 0.1, max: 20.0, factor: FloatRange::skew_factor(-2.0) })
                .with_value_to_string(formatters::v2s_f32_rounded(2)),
            flip: BoolParam::new(n("Opposite"), false),
        }
    }
}

/// What the editor remembers with the project.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct View {
    pub spectrum: bool,
    /// Full scale of the graph of changes, in dB.
    pub range: f32,
    pub lock_quality: bool,
}

impl Default for View {
    fn default() -> Self {
        Self { spectrum: true, range: 12.0, lock_quality: false }
    }
}

#[derive(Params)]
pub struct CrisperParams {
    #[id = "mode"]
    pub mode: EnumParam<Mode>,
    #[id = "depth"]
    pub depth: FloatParam,
    #[id = "sensitivity"]
    pub sensitivity: FloatParam,
    #[id = "sharpness"]
    pub sharpness: FloatParam,
    #[id = "decay"]
    pub decay: FloatParam,
    #[id = "decay_tilt"]
    pub decay_tilt: FloatParam,
    #[id = "ignore_notes"]
    pub ignore_notes: FloatParam,

    #[id = "stereo_mode"]
    pub stereo_mode: EnumParam<StereoMode>,
    #[id = "link"]
    pub link: FloatParam,
    #[id = "focus"]
    pub focus: FloatParam,

    #[id = "bypass"]
    pub bypass: BoolParam,
    #[id = "delta"]
    pub delta: BoolParam,
    #[id = "auto_gain"]
    pub auto_gain: BoolParam,
    #[id = "wet_trim"]
    pub trim: FloatParam,
    #[id = "mix"]
    pub mix: FloatParam,
    #[id = "out_gain"]
    pub out_gain: FloatParam,
    #[id = "clip_safe"]
    pub clip_safe: BoolParam,
    #[id = "window"]
    pub window_length: EnumParam<WindowParam>,
    #[id = "quality"]
    pub quality: EnumParam<QualityParam>,
    #[id = "linear_phase"]
    pub linear_phase: BoolParam,
    #[id = "low_latency"]
    pub low_latency: BoolParam,

    #[nested(id_prefix = "lowcut", group = "Low Cut")]
    pub low_cut: CutParams,
    #[nested(array, group = "Band")]
    pub bands: [BandParams; 3],
    #[nested(id_prefix = "highcut", group = "High Cut")]
    pub high_cut: CutParams,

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

/// -10 = the lows last longer, 10 = the highs do.
fn tilt(name: &str, default: f32) -> FloatParam {
    FloatParam::new(name, default, FloatRange::Linear { min: -10.0, max: 10.0 })
        .with_step_size(0.1)
        .with_value_to_string(Arc::new(|v| match (v * 10.0).round() {
            0.0 => "Even".into(),
            v if v < 0.0 => format!("Lows {:.1}", -v / 10.0),
            v => format!("Highs {:.1}", v / 10.0),
        }))
        .with_string_to_value(Arc::new(|s| signed(s, &["even"], &['l'])))
}

/// A number with a name for its direction: "L 40", "R/S 25", "Lows 3".
fn signed(s: &str, zero: &[&str], negative: &[char]) -> Option<f32> {
    let s = s.trim().to_lowercase();
    if zero.contains(&s.as_str()) {
        return Some(0.0);
    }
    let digits: String = s.chars().filter(|c| c.is_ascii_digit() || matches!(c, '.' | '-')).collect();
    let v: f32 = digits.parse().ok()?;
    Some(if s.starts_with(negative) { -v.abs() } else { v })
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
        .with_string_to_value(Arc::new(|s| signed(s, &["even"], &['l', 'm'])))
}

impl Default for CrisperParams {
    fn default() -> Self {
        let t = Tuning::default();
        Self {
            mode: EnumParam::new("Mode", Mode::Cut),
            depth: amount("Depth", 5.0),
            sensitivity: amount("Sensitivity", t.sensitivity),
            sharpness: amount("Sharpness", t.sharpness),
            decay: amount("Decay", t.decay),
            decay_tilt: tilt("Decay Low/High", t.decay_tilt),
            ignore_notes: percent("Ignore Notes", 0.0),
            stereo_mode: EnumParam::new("Stereo Mode", StereoMode::LeftRight),
            link: percent("Stereo Link", 100.0),
            focus: focus("Stereo Focus"),
            bypass: BoolParam::new("Bypass", false),
            delta: BoolParam::new("Delta", false),
            auto_gain: BoolParam::new("Auto Gain", false),
            trim: gain("Wet Trim"),
            mix: percent("Mix", 100.0),
            out_gain: gain("Out Gain"),
            clip_safe: BoolParam::new("Clip Safe", false),
            window_length: EnumParam::new("Window", WindowParam::Medium),
            quality: EnumParam::new("Quality", QualityParam::Normal),
            linear_phase: BoolParam::new("Linear Phase", false),
            low_latency: BoolParam::new("Low Latency", false),
            low_cut: CutParams::new("Low Cut", 40.0),
            bands: std::array::from_fn(BandParams::new),
            high_cut: CutParams::new("High Cut", 14_000.0),
            view: RwLock::default(),
            window: Default::default(),
        }
    }
}

impl CrisperParams {
    /// The nodes in the order of the graph: Low Cut, three bands, High Cut.
    pub fn nodes(&self) -> [Node; NODES] {
        let mut nodes = [Node::default(); NODES];
        for (i, c, shape) in [(0, &self.low_cut, Shape::LowCut), (4, &self.high_cut, Shape::HighCut)] {
            nodes[i] = Node { on: c.on.value(), shape, freq: c.freq.value(), slope_db: c.slope.value().db(), ..Default::default() };
        }
        for (n, b) in nodes[1..4].iter_mut().zip(&self.bands) {
            *n = Node { on: b.on.value(), shape: b.shape.value().shape(), freq: b.freq.value(), depth: b.depth.value(), q: b.q.value(), flip: b.flip.value(), ..Default::default() };
        }
        nodes
    }

    /// The engine settings for the current values, without the parts that aren't parameters.
    pub fn settings(&self) -> Settings {
        Settings {
            tuning: Tuning {
                sensitivity: self.sensitivity.value(),
                sharpness: self.sharpness.value(),
                decay: self.decay.value(),
                decay_tilt: self.decay_tilt.value(),
                ignore_notes: self.ignore_notes.value() / 100.0,
            },
            boost: self.mode.value() == Mode::Boost,
            depth: self.depth.value(),
            mid_side: self.stereo_mode.value() == StereoMode::MidSide,
            link: self.link.value() / 100.0,
            focus: self.focus.value() / 100.0,
            trim_db: self.trim.value(),
            auto_gain: self.auto_gain.value(),
            mix: self.mix.value() / 100.0,
            out_db: self.out_gain.value(),
            clip_safe: self.clip_safe.value(),
            delta: self.delta.value(),
            bypass: self.bypass.value(),
            length: match self.window_length.value() {
                WindowParam::Short => Length::Short,
                WindowParam::Medium => Length::Medium,
                WindowParam::Long => Length::Long,
            },
            quality: match self.quality.value() {
                QualityParam::Normal => Quality::Normal,
                QualityParam::High => Quality::High,
                QualityParam::Ultra => Quality::Ultra,
            },
            linear: self.linear_phase.value(),
            low_latency: self.low_latency.value(),
            nodes: self.nodes(),
            listen: None,
            listen_delta: true,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn values_can_be_typed() {
        let p = CrisperParams::default();
        let plain = |f: &FloatParam, s: &str| f.string_to_normalized_value(s).map(|n| f.preview_plain(n));
        assert!((plain(&p.bands[0].freq, "6k3").unwrap() - 6300.0).abs() < 5.0);
        assert_eq!(plain(&p.focus, "L 40"), Some(-40.0));
        assert_eq!(plain(&p.focus, "R/S 25"), Some(25.0));
        for v in [-3.5, 0.0, 4.0] {
            let text = p.decay_tilt.normalized_value_to_string(p.decay_tilt.preview_normalized(v), true);
            assert!((plain(&p.decay_tilt, &text).unwrap() - v).abs() < 0.01, "{text}");
        }
    }
}
