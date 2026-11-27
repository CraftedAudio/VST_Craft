//! Tandem parameters. Parameter IDs are stored in projects and presets: never change one after
//! release.

use craft_tune::detect::VocalRange;
use craft_tune::doubler::Interval;
use nice_plug::prelude::*;
use std::sync::Arc;

#[derive(Enum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum Range {
    #[name = "Soprano"]
    Soprano,
    #[name = "Alto/Tenor"]
    AltoTenor,
    #[name = "Baritone/Bass"]
    BaritoneBass,
    #[name = "Instrument"]
    Instrument,
}

impl Range {
    pub fn vocal(self) -> VocalRange {
        match self {
            Range::Soprano => VocalRange::Soprano,
            Range::AltoTenor => VocalRange::AltoTenor,
            Range::BaritoneBass => VocalRange::BaritoneBass,
            Range::Instrument => VocalRange::Instrument,
        }
    }
}

#[derive(Enum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum Doubles {
    #[name = "Single"]
    Single,
    #[name = "Pair"]
    Pair,
}

#[derive(Enum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum IntervalChoice {
    #[name = "Unison"]
    Unison,
    #[name = "Octave Down"]
    OctaveDown,
    #[name = "Octave Up"]
    OctaveUp,
}

impl IntervalChoice {
    pub fn interval(self) -> Interval {
        match self {
            IntervalChoice::Unison => Interval::Unison,
            IntervalChoice::OctaveDown => Interval::OctaveDown,
            IntervalChoice::OctaveUp => Interval::OctaveUp,
        }
    }
}

#[derive(Params)]
pub struct TandemParams {
    #[id = "range"]
    pub range: EnumParam<Range>,
    #[id = "low_latency"]
    pub low_latency: BoolParam,
    #[id = "doubles"]
    pub doubles: EnumParam<Doubles>,
    #[id = "interval_1"]
    pub interval_1: EnumParam<IntervalChoice>,
    #[id = "interval_2"]
    pub interval_2: EnumParam<IntervalChoice>,
    #[id = "pitch"]
    pub pitch: FloatParam,
    #[id = "timing"]
    pub timing: FloatParam,
    #[id = "timbre"]
    pub timbre: FloatParam,
    #[id = "vibrato"]
    pub vibrato: FloatParam,
    #[id = "sibilance"]
    pub sibilance: FloatParam,
    #[id = "low_cut"]
    pub low_cut: FloatParam,
    #[id = "high_cut"]
    pub high_cut: FloatParam,
    #[id = "original_level"]
    pub original_level: FloatParam,
    #[id = "double_level"]
    pub double_level: FloatParam,
    #[id = "double2_level"]
    pub double2_level: FloatParam,
    #[id = "original_pan"]
    pub original_pan: FloatParam,
    #[id = "double_pan"]
    pub double_pan: FloatParam,
    #[id = "bypass"]
    pub bypass: BoolParam,

    /// The editor window's size in this instance, saved with the project.
    #[persist = "editor-size"]
    pub window: craft_gui::window::Remembered,
}

/// The lowest level, shown as Off.
pub const LEVEL_OFF_DB: f32 = -60.0;

fn percent(name: &str, default: f32) -> FloatParam {
    FloatParam::new(name, default, FloatRange::Linear { min: 0.0, max: 100.0 }).with_step_size(1.0).with_unit(" %").with_value_to_string(Arc::new(|v| format!("{v:.0}")))
}

fn bipolar(name: &str) -> FloatParam {
    FloatParam::new(name, 0.0, FloatRange::Linear { min: -100.0, max: 100.0 }).with_step_size(1.0).with_unit(" %").with_value_to_string(Arc::new(|v| if v.abs() < 0.5 { "0".to_owned() } else { format!("{v:+.0}") }))
}

fn level(name: &str, default: f32) -> FloatParam {
    FloatParam::new(name, default, FloatRange::Skewed { min: LEVEL_OFF_DB, max: 6.0, factor: FloatRange::skew_factor(1.0) })
        .with_step_size(0.1)
        .with_value_to_string(Arc::new(|v| if v <= LEVEL_OFF_DB + 0.05 { "Off".to_owned() } else { format!("{v:.1} dB") }))
        .with_string_to_value(Arc::new(|s| {
            let t = s.trim().trim_end_matches("dB").trim();
            if t.eq_ignore_ascii_case("off") {
                Some(LEVEL_OFF_DB)
            } else {
                t.parse().ok()
            }
        }))
}

/// "L 40", "C" or "R 40".
pub fn pan_text(v: f32) -> String {
    if v.abs() < 0.5 {
        "C".to_owned()
    } else if v < 0.0 {
        format!("L {:.0}", -v)
    } else {
        format!("R {v:.0}")
    }
}

fn pan(name: &str, default: f32) -> FloatParam {
    FloatParam::new(name, default, FloatRange::Linear { min: -100.0, max: 100.0 }).with_step_size(1.0).with_value_to_string(Arc::new(pan_text)).with_string_to_value(Arc::new(|s| {
        let t = s.trim().to_ascii_uppercase();
        if t == "C" {
            return Some(0.0);
        }
        if let Some(v) = t.strip_prefix('L') {
            return v.trim().parse::<f32>().ok().map(|v| -v);
        }
        if let Some(v) = t.strip_prefix('R') {
            return v.trim().parse().ok();
        }
        t.parse().ok()
    }))
}

/// A frequency knob that shows Off at `off`.
fn cut(name: &str, default: f32, min: f32, max: f32, off: f32, skew: f32) -> FloatParam {
    FloatParam::new(name, default, FloatRange::Skewed { min, max, factor: FloatRange::skew_factor(skew) })
        .with_step_size(1.0)
        .with_value_to_string(Arc::new(move |v| {
            if (v - off).abs() < 0.5 {
                "Off".to_owned()
            } else if v >= 1000.0 {
                format!("{:.1} kHz", v / 1000.0)
            } else {
                format!("{v:.0} Hz")
            }
        }))
        .with_string_to_value(Arc::new(move |s| {
            let t = s.trim().to_ascii_lowercase();
            if t == "off" {
                return Some(off);
            }
            if let Some(k) = t.strip_suffix("khz") {
                return k.trim().parse::<f32>().ok().map(|v| v * 1000.0);
            }
            t.trim_end_matches("hz").trim().parse().ok()
        }))
}

impl Default for TandemParams {
    fn default() -> Self {
        Self {
            range: EnumParam::new("Vocal Range", Range::AltoTenor),
            low_latency: BoolParam::new("Low Latency", false),
            doubles: EnumParam::new("Doubles", Doubles::Single),
            interval_1: EnumParam::new("Double Interval", IntervalChoice::Unison),
            interval_2: EnumParam::new("Double 2 Interval", IntervalChoice::Unison),
            pitch: percent("Pitch Variation", 30.0),
            timing: percent("Timing Variation", 30.0),
            timbre: bipolar("Vocal Timbre"),
            vibrato: bipolar("Vibrato"),
            sibilance: percent("Sibilance Tamer", 50.0),
            low_cut: cut("Double Low Cut", 20.0, 20.0, 1000.0, 20.0, -1.6),
            high_cut: cut("Double High Cut", 20_000.0, 1000.0, 20_000.0, 20_000.0, -1.0),
            original_level: level("Original Level", 0.0),
            double_level: level("Double Level", -3.0),
            double2_level: level("Double 2 Level", -3.0),
            original_pan: pan("Original Pan", 0.0),
            double_pan: pan("Double Pan", 0.0),
            bypass: BoolParam::new("Bypass", false).make_bypass(),
            window: Default::default(),
        }
    }
}

/// A level parameter's gain (Off is silence).
pub fn gain(p: &FloatParam) -> f32 {
    let v = p.value();
    if v <= LEVEL_OFF_DB + 0.05 {
        0.0
    } else {
        util::db_to_gain(v)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn texts_round_trip() {
        let p = TandemParams::default();
        assert_eq!(p.original_pan.normalized_value_to_string(0.5, true), "C");
        assert_eq!(p.double_pan.string_to_normalized_value("L 50"), Some(0.25));
        assert_eq!(p.low_cut.normalized_value_to_string(0.0, true), "Off");
        assert_eq!(p.high_cut.normalized_value_to_string(1.0, true), "Off");
        assert_eq!(p.original_level.normalized_value_to_string(0.0, true), "Off");
        assert_eq!(gain(&p.original_level), 1.0);
        assert_eq!(p.timbre.normalized_value_to_string(0.5, true), "0 %");
    }
}
