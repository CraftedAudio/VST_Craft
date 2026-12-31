//! Fuller parameters. Parameter IDs are stored in projects and presets: never change one
//! after release.

use birchsound_dsp::analysis::FrozenCurve;
use birchsound_dsp::balance::{Range, Tone, Tuning, HIGHEST_HZ, LOWEST_HZ, MAX_DB, TONES};
use birchsound_dsp::fuller::{Mode, Settings};
use birchsound_dsp::grid::BANDS;
use craft_dsp::units;
use nice_plug::params::persist::PersistentField;
use nice_plug::prelude::*;
use serde::{Deserialize, Serialize};
use std::sync::atomic::Ordering;
use std::sync::{Arc, RwLock};

#[derive(Enum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum QualityParam {
    #[id = "normal"]
    Normal,
    #[id = "high"]
    High,
    #[id = "low_latency"]
    #[name = "Low Latency"]
    LowLatency,
}

#[derive(Enum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum StereoMode {
    #[id = "linked"]
    Linked,
    #[id = "lr"]
    #[name = "L/R Split"]
    LeftRight,
    #[id = "ms"]
    #[name = "M/S Split"]
    MidSide,
}

/// Name, frequency range and default frequency of the tone controls.
pub const AREAS: [(&str, f32, f32, f32); TONES] =
    [("Lows", 30.0, 400.0, 120.0), ("Lo-Mids", 150.0, 1200.0, 400.0), ("Hi-Mids", 900.0, 8000.0, 2500.0), ("Highs", 3000.0, 18_000.0, 9000.0)];

#[derive(Params)]
pub struct ToneParams {
    #[id = "on"]
    pub on: BoolParam,
    /// Both channels when linked, left or mid when split.
    #[id = "level"]
    pub level: FloatParam,
    /// Right or side; only used when split.
    #[id = "level_b"]
    pub level_b: FloatParam,
    #[id = "freq"]
    pub freq: FloatParam,
}

impl ToneParams {
    fn new(i: usize) -> Self {
        let (name, min, max, default) = AREAS[i];
        let level = |what: &str| {
            FloatParam::new(format!("{name} {what}"), 0.0, FloatRange::Linear { min: -10.0, max: 10.0 })
                .with_step_size(0.1)
                .with_value_to_string(Arc::new(|v| if v == 0.0 { "0.0".into() } else { format!("{v:+.1}") }))
        };
        Self {
            on: BoolParam::new(format!("{name} On"), true),
            level: level("Level"),
            level_b: level("Level R/S"),
            freq: hz(format!("{name} Frequency"), default, min, max),
        }
    }

    pub fn tone(&self, split: bool) -> Tone {
        let a = self.level.value();
        Tone { on: self.on.value(), level: [a, if split { self.level_b.value() } else { a }], hz: self.freq.value() }
    }
}

/// What the editor remembers with the project.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct View {
    pub spectrum: bool,
    /// Full scale of the graph, in dB either way.
    pub range: f32,
    /// The channel shown on the graph when split.
    pub channel: usize,
    /// The two handles of a tone control move together.
    pub together: bool,
    pub lock_quality: bool,
    pub lock_calibration: bool,
}

impl Default for View {
    fn default() -> Self {
        Self { spectrum: true, range: 12.0, channel: 0, together: false, lock_quality: false, lock_calibration: false }
    }
}

/// The learned curve, saved with the project.
#[derive(Clone, Default)]
pub struct Frozen(pub Arc<FrozenCurve>);

#[derive(Debug, Default, Serialize, Deserialize)]
pub struct FrozenData {
    amount: f32,
    /// One list per channel; empty when nothing has been learned.
    gains: Vec<Vec<f32>>,
}

impl<'a> PersistentField<'a, FrozenData> for Frozen {
    fn set(&self, data: FrozenData) {
        let ok = data.gains.len() == 2 && data.gains.iter().all(|c| c.len() == BANDS && c.iter().all(|v| v.abs() <= MAX_DB));
        self.0.ready.store(false, Ordering::Release);
        if ok && data.amount.is_finite() {
            for (to, from) in self.0.cuts.iter().flatten().zip(data.gains.iter().flatten()) {
                to.store(*from, Ordering::Relaxed);
            }
            self.0.depth.store(data.amount, Ordering::Relaxed);
            self.0.ready.store(true, Ordering::Release);
        }
    }

    fn map<F, R>(&self, f: F) -> R
    where
        F: Fn(&FrozenData) -> R,
    {
        let c = &self.0;
        let gains = if c.ready.load(Ordering::Acquire) {
            // Two decimals are plenty and keep projects small
            c.cuts.iter().map(|c| c.iter().map(|v| (v.load(Ordering::Relaxed) * 100.0).round() / 100.0).collect()).collect()
        } else {
            Vec::new()
        };
        f(&FrozenData { amount: c.depth.load(Ordering::Relaxed), gains })
    }
}

#[derive(Params)]
pub struct FullerParams {
    #[id = "amount"]
    pub amount: FloatParam,
    #[id = "attack"]
    pub attack: FloatParam,
    #[id = "release"]
    pub release: FloatParam,
    #[id = "max_boost"]
    pub max_boost: FloatParam,
    #[id = "max_cut"]
    pub max_cut: FloatParam,
    #[id = "noise_guard"]
    pub noise_guard: FloatParam,
    #[id = "protect_trans"]
    pub protect_transients: FloatParam,

    #[nested(array, group = "Tone")]
    pub tones: [ToneParams; TONES],

    #[id = "range_low"]
    pub range_low: FloatParam,
    #[id = "range_high"]
    pub range_high: FloatParam,
    #[id = "range_exclude"]
    pub range_exclude: BoolParam,
    #[id = "low_cut"]
    pub low_cut: FloatParam,
    #[id = "high_cut"]
    pub high_cut: FloatParam,

    #[id = "stereo_mode"]
    pub stereo_mode: EnumParam<StereoMode>,
    #[id = "link"]
    pub link: FloatParam,
    #[id = "focus"]
    pub focus: FloatParam,

    #[id = "squash_cal"]
    pub squash_cal: FloatParam,
    #[id = "wet_trim"]
    pub wet_trim: FloatParam,
    #[id = "auto_gain"]
    pub auto_gain: BoolParam,
    #[id = "mix"]
    pub mix: FloatParam,
    #[id = "out_gain"]
    pub out_gain: FloatParam,
    #[id = "quality"]
    pub quality: EnumParam<QualityParam>,

    #[id = "bypass"]
    pub bypass: BoolParam,
    #[id = "delta"]
    pub delta: BoolParam,
    #[id = "freeze"]
    pub freeze: BoolParam,
    #[id = "sidechain"]
    pub sidechain: BoolParam,
    #[id = "sc_listen"]
    pub sidechain_listen: BoolParam,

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

fn hz(name: impl Into<String>, default: f32, min: f32, max: f32) -> FloatParam {
    // Even steps per octave
    let factor = 0.5f32.ln() / (((min * max).sqrt() - min) / (max - min)).ln();
    FloatParam::new(name, default, FloatRange::Skewed { min, max, factor })
        .with_value_to_string(Arc::new(|v| units::format_freq(v as f64)))
        .with_string_to_value(Arc::new(parse_freq))
}

/// A frequency that is off at one end of its range.
fn edge(name: &str, off: f32) -> FloatParam {
    let is_off = move |v: f32| (v / off - 1.0).abs() < 0.005;
    hz(name, off, LOWEST_HZ, HIGHEST_HZ)
        .with_value_to_string(Arc::new(move |v| if is_off(v) { "Off".into() } else { units::format_freq(v as f64) }))
        .with_string_to_value(Arc::new(move |s| if s.trim().eq_ignore_ascii_case("off") { Some(off) } else { parse_freq(s) }))
}

/// A 0..10 control.
fn amount(name: &str, default: f32) -> FloatParam {
    FloatParam::new(name, default, FloatRange::Linear { min: 0.0, max: 10.0 }).with_step_size(0.1)
}

fn gain(name: &str) -> FloatParam {
    FloatParam::new(name, 0.0, FloatRange::Linear { min: -24.0, max: 24.0 }).with_step_size(0.1).with_unit(" dB")
}

fn percent(name: &str, default: f32) -> FloatParam {
    FloatParam::new(name, default, FloatRange::Linear { min: 0.0, max: 100.0 }).with_step_size(1.0).with_unit(" %").with_value_to_string(formatters::v2s_f32_rounded(0))
}

/// -100 = first channel (left or mid) only, 100 = second (right or side) only.
fn focus() -> FloatParam {
    FloatParam::new("Stereo Focus", 0.0, FloatRange::Linear { min: -100.0, max: 100.0 })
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
fn most(name: &str) -> FloatParam {
    FloatParam::new(name, MAX_DB, FloatRange::Skewed { min: 0.0, max: MAX_DB, factor: FloatRange::skew_factor(-1.2) })
        .with_step_size(0.1)
        .with_value_to_string(Arc::new(|v| if limit(v).is_none() { "Off".into() } else { format!("{v:.1} dB") }))
        .with_string_to_value(Arc::new(|s| if s.trim().eq_ignore_ascii_case("off") { Some(MAX_DB) } else { units::parse_db(s).map(|v| v.abs() as f32) }))
}

pub fn limit(v: f32) -> Option<f32> {
    (v < MAX_DB - 0.05).then_some(v)
}

impl Default for FullerParams {
    fn default() -> Self {
        Self {
            amount: amount("Amount", 5.0),
            attack: amount("Attack", 4.0),
            release: amount("Release", 4.0),
            max_boost: most("Max Boost"),
            max_cut: most("Max Cut"),
            noise_guard: percent("Noise Guard", 30.0),
            protect_transients: percent("Protect Transients", 0.0),
            tones: std::array::from_fn(ToneParams::new),
            range_low: hz("Range Low", LOWEST_HZ, LOWEST_HZ, HIGHEST_HZ),
            range_high: hz("Range High", HIGHEST_HZ, LOWEST_HZ, HIGHEST_HZ),
            range_exclude: BoolParam::new("Range Exclude", false),
            low_cut: edge("Low Cut", LOWEST_HZ),
            high_cut: edge("High Cut", HIGHEST_HZ),
            stereo_mode: EnumParam::new("Stereo Mode", StereoMode::Linked),
            link: percent("Stereo Link", 0.0),
            focus: focus(),
            squash_cal: gain("Squash Cal"),
            wet_trim: gain("Wet Trim"),
            auto_gain: BoolParam::new("Auto Gain", false),
            mix: percent("Mix", 100.0),
            out_gain: gain("Out Gain"),
            quality: EnumParam::new("Quality", QualityParam::Normal),
            bypass: BoolParam::new("Bypass", false),
            delta: BoolParam::new("Delta", false),
            freeze: BoolParam::new("Freeze", false),
            sidechain: BoolParam::new("Side Chain", false),
            sidechain_listen: BoolParam::new("Side Chain Listen", false),
            frozen: Frozen::default(),
            view: RwLock::default(),
            window: Default::default(),
        }
    }
}

impl FullerParams {
    pub fn split(&self) -> bool {
        self.stereo_mode.value() != StereoMode::Linked
    }

    pub fn range(&self) -> Range {
        Range { low: self.range_low.value(), high: self.range_high.value(), exclude: self.range_exclude.value() }
    }

    /// The engine settings for the current values, without the parts that aren't parameters.
    pub fn settings(&self) -> Settings {
        let split = self.split();
        let (low, high) = (self.low_cut.value(), self.high_cut.value());
        Settings {
            amount: self.amount.value(),
            tuning: Tuning {
                attack: self.attack.value(),
                release: self.release.value(),
                tones: std::array::from_fn(|i| self.tones[i].tone(split)),
                range: self.range(),
                fine: false,
            },
            mode: match self.quality.value() {
                QualityParam::Normal => Mode::Normal,
                QualityParam::High => Mode::High,
                QualityParam::LowLatency => Mode::LowLatency,
            },
            mid_side: self.stereo_mode.value() == StereoMode::MidSide,
            link: if split { self.link.value() / 100.0 } else { 1.0 },
            focus: if split { self.focus.value() / 100.0 } else { 0.0 },
            calibration_db: self.squash_cal.value(),
            wet_trim_db: self.wet_trim.value(),
            auto_gain: self.auto_gain.value(),
            mix: self.mix.value() / 100.0,
            out_db: self.out_gain.value(),
            low_cut: (low > LOWEST_HZ * 1.005).then_some(low),
            high_cut: (high < HIGHEST_HZ * 0.995).then_some(high),
            max_boost: limit(self.max_boost.value()),
            max_cut: limit(self.max_cut.value()),
            noise_guard: self.noise_guard.value() / 100.0,
            protect_transients: self.protect_transients.value() / 100.0,
            delta: self.delta.value(),
            bypass: self.bypass.value(),
            sidechain: self.sidechain.value(),
            sidechain_listen: self.sidechain_listen.value(),
            listen: None,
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
        assert_eq!(a.map(|d| d.gains.len()), 0);
        a.0.cuts[1][40].store(-6.25, Ordering::Relaxed);
        a.0.depth.store(4.0, Ordering::Relaxed);
        a.0.ready.store(true, Ordering::Release);
        let json = a.map(|d| serde_json::to_string(d).unwrap());
        let b = Frozen::default();
        PersistentField::set(&b, serde_json::from_str(&json).unwrap());
        assert!(b.0.ready.load(Ordering::Acquire));
        assert_eq!(b.0.cuts[1][40].load(Ordering::Relaxed), -6.25);
        // Damaged data clears the curve instead of loading it
        PersistentField::set(&b, FrozenData { amount: 1.0, gains: vec![vec![0.0; 3]; 2] });
        assert!(!b.0.ready.load(Ordering::Acquire));
    }

    #[test]
    fn values_can_be_typed() {
        let p = FullerParams::default();
        let plain = |f: &FloatParam, s: &str| f.string_to_normalized_value(s).map(|n| f.preview_plain(n));
        assert!((plain(&p.tones[2].freq, "2k5").unwrap() - 2500.0).abs() < 5.0);
        assert!((plain(&p.low_cut, "off").unwrap() - 20.0).abs() < 0.01);
        assert!((plain(&p.high_cut, "12k").unwrap() - 12_000.0).abs() < 20.0);
        assert_eq!(plain(&p.focus, "L 40"), Some(-40.0));
        assert_eq!(plain(&p.max_boost, "off"), Some(MAX_DB));
        assert!((plain(&p.max_cut, "6 dB").unwrap() - 6.0).abs() < 0.06);
        // Frequencies are spread evenly over octaves
        assert!((p.range_low.preview_plain(0.5) - 632.0).abs() < 5.0);
    }

    #[test]
    fn output_filters_are_off_by_default() {
        let s = FullerParams::default().settings();
        assert!(s.low_cut.is_none() && s.high_cut.is_none() && s.max_boost.is_none() && s.max_cut.is_none());
    }
}
