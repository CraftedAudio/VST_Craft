//! B-Max3 parameters. Parameter IDs are stored in projects and presets: never change one after
//! release.

use breakers_dsp::maximizer::{Dither, Shaping};
use breakers_dsp::multimax::{self, Behavior, BANDS, XOVER_RANGES};
use nice_plug::prelude::*;
use std::sync::atomic::AtomicBool;
use std::sync::Arc;

#[derive(Enum, Debug, Clone, Copy, PartialEq)]
pub enum Quantize {
    #[name = "24 bit"]
    B24,
    #[name = "22 bit"]
    B22,
    #[name = "20 bit"]
    B20,
    #[name = "18 bit"]
    B18,
    #[name = "16 bit"]
    B16,
}

impl Quantize {
    pub fn bits(self) -> u32 {
        match self {
            Quantize::B24 => 24,
            Quantize::B22 => 22,
            Quantize::B20 => 20,
            Quantize::B18 => 18,
            Quantize::B16 => 16,
        }
    }
}

#[derive(Enum, Debug, Clone, Copy, PartialEq)]
pub enum DitherType {
    #[name = "Type 1"]
    Type1,
    #[name = "Type 2"]
    Type2,
    Off,
}

impl DitherType {
    pub fn dsp(self) -> Dither {
        match self {
            DitherType::Type1 => Dither::Type1,
            DitherType::Type2 => Dither::Type2,
            DitherType::Off => Dither::Off,
        }
    }
}

#[derive(Enum, Debug, Clone, Copy, PartialEq)]
pub enum ShapingType {
    Moderate,
    Normal,
    Ultra,
    Off,
}

impl ShapingType {
    pub fn dsp(self) -> Shaping {
        match self {
            ShapingType::Moderate => Shaping::Moderate,
            ShapingType::Normal => Shaping::Normal,
            ShapingType::Ultra => Shaping::Ultra,
            ShapingType::Off => Shaping::Off,
        }
    }
}

/// The release behavior type.
#[derive(Enum, Debug, Clone, Copy, PartialEq)]
pub enum BehaviorType {
    #[name = "ARC"]
    Arc,
    Warm,
    Scaled,
    Aggressive,
    Manual,
}

impl BehaviorType {
    pub fn dsp(self) -> Behavior {
        match self {
            BehaviorType::Arc => Behavior::Arc,
            BehaviorType::Warm => Behavior::Warm,
            BehaviorType::Scaled => Behavior::Scaled,
            BehaviorType::Aggressive => Behavior::Aggressive,
            BehaviorType::Manual => Behavior::Manual,
        }
    }
}

/// Profiles: complete settings of the multiband engine (crossovers, Separation, per band
/// Priority and Release, release behavior). Choosing one in the editor writes those
/// parameters; this parameter only remembers which one was chosen.
#[derive(Enum, Debug, Clone, Copy, PartialEq)]
pub enum Profile {
    Basic,
    Warm,
    Clear,
    Transparent,
    Punchy,
    Smooth,
    #[name = "Low Focus"]
    LowFocus,
    #[name = "Single Band"]
    SingleBand,
}

pub struct ProfileData {
    pub crossovers: [f32; 4],
    /// 0 .. 100.
    pub separation: f32,
    pub priority: [f32; BANDS],
    pub release: [f32; BANDS],
    pub behavior: BehaviorType,
}

pub const DEFAULT_CROSSOVERS: [f32; 4] = [XOVER_RANGES[0].2, XOVER_RANGES[1].2, XOVER_RANGES[2].2, XOVER_RANGES[3].2];
pub const DEFAULT_RELEASE: [f32; BANDS] = [80.0, 40.0, 20.0, 10.0, 6.0];

impl Profile {
    pub const ALL: [Profile; 8] = [Profile::Basic, Profile::Warm, Profile::Clear, Profile::Transparent, Profile::Punchy, Profile::Smooth, Profile::LowFocus, Profile::SingleBand];

    pub fn name(self) -> &'static str {
        match self {
            Profile::Basic => "Basic",
            Profile::Warm => "Warm",
            Profile::Clear => "Clear",
            Profile::Transparent => "Transparent",
            Profile::Punchy => "Punchy",
            Profile::Smooth => "Smooth",
            Profile::LowFocus => "Low Focus",
            Profile::SingleBand => "Single Band",
        }
    }

    pub fn description(self) -> &'static str {
        match self {
            Profile::Basic => "General purpose: a good start for any program",
            Profile::Warm => "Favors the lows, slower and more adaptive release in the bass",
            Profile::Clear => "Favors the top end; the low bands give way first",
            Profile::Transparent => "Gentler separation and longer release for the least audible limiting",
            Profile::Punchy => "Quick, aggressive release for drum-led material: the loudest",
            Profile::Smooth => "Slow, even release with mild separation: smooth and dense",
            Profile::LowFocus => "Keeps the kick and bass solid while the mids and highs give way",
            Profile::SingleBand => "No separation: the bands move together like a wide-band limiter",
        }
    }

    pub fn data(self) -> ProfileData {
        let d = DEFAULT_CROSSOVERS;
        match self {
            Profile::Basic => ProfileData { crossovers: d, separation: 100.0, priority: [0.0; BANDS], release: DEFAULT_RELEASE, behavior: BehaviorType::Arc },
            Profile::Warm => ProfileData { crossovers: [100.0, 400.0, 1500.0, 6000.0], separation: 80.0, priority: [2.0, 1.0, 0.0, -1.0, -2.0], release: [120.0, 60.0, 30.0, 15.0, 10.0], behavior: BehaviorType::Warm },
            Profile::Clear => ProfileData { crossovers: d, separation: 100.0, priority: [-2.0, -1.0, 0.0, 2.0, 3.0], release: [60.0, 30.0, 15.0, 8.0, 5.0], behavior: BehaviorType::Scaled },
            Profile::Transparent => ProfileData { crossovers: d, separation: 60.0, priority: [0.0; BANDS], release: [150.0, 80.0, 40.0, 20.0, 12.0], behavior: BehaviorType::Arc },
            Profile::Punchy => ProfileData { crossovers: [60.0, 250.0, 2000.0, 8000.0], separation: 100.0, priority: [3.0, 0.0, 0.0, 0.0, 1.0], release: [40.0, 20.0, 10.0, 6.0, 4.0], behavior: BehaviorType::Aggressive },
            Profile::Smooth => ProfileData { crossovers: d, separation: 40.0, priority: [0.0; BANDS], release: [200.0, 100.0, 50.0, 25.0, 15.0], behavior: BehaviorType::Manual },
            Profile::LowFocus => ProfileData { crossovers: [90.0, 300.0, 1278.0, 5113.0], separation: 100.0, priority: [4.0, 2.0, 0.0, -1.0, -2.0], release: [100.0, 50.0, 20.0, 10.0, 6.0], behavior: BehaviorType::Warm },
            Profile::SingleBand => ProfileData { crossovers: d, separation: 0.0, priority: [0.0; BANDS], release: [60.0; BANDS], behavior: BehaviorType::Arc },
        }
    }
}

fn level(name: &str, default: f32) -> FloatParam {
    FloatParam::new(name, default, FloatRange::Linear { min: -30.0, max: 0.0 })
        .with_smoother(SmoothingStyle::Linear(20.0))
        .with_step_size(0.1)
        .with_unit(" dB")
}

fn db12(name: String, smoothed: bool) -> FloatParam {
    let p = FloatParam::new(name, 0.0, FloatRange::Linear { min: -12.0, max: 12.0 }).with_step_size(0.1).with_unit(" dB");
    if smoothed {
        p.with_smoother(SmoothingStyle::Linear(20.0))
    } else {
        p
    }
}

fn ms_to_string() -> Arc<dyn Fn(f32) -> String + Send + Sync> {
    Arc::new(|v| if v < 10.0 { format!("{v:.2} ms") } else if v < 100.0 { format!("{v:.1} ms") } else { format!("{v:.0} ms") })
}

fn string_to_ms() -> Arc<dyn Fn(&str) -> Option<f32> + Send + Sync> {
    Arc::new(|s| {
        let t = s.trim().to_ascii_lowercase();
        let (num, factor) = if let Some(v) = t.strip_suffix("ms") { (v, 1.0) } else if let Some(v) = t.strip_suffix('s') { (v, 1000.0) } else { (t.as_str(), 1.0) };
        num.trim().parse::<f32>().ok().map(|v| v * factor)
    })
}

fn hz_to_string() -> Arc<dyn Fn(f32) -> String + Send + Sync> {
    Arc::new(|v| if v < 1000.0 { format!("{v:.0} Hz") } else { format!("{:.2} kHz", v / 1000.0) })
}

fn string_to_hz() -> Arc<dyn Fn(&str) -> Option<f32> + Send + Sync> {
    Arc::new(|s| {
        let t = s.trim().to_ascii_lowercase();
        let (num, factor) = if let Some(v) = t.strip_suffix("khz") { (v, 1000.0) } else if let Some(v) = t.strip_suffix('k') { (v, 1000.0) } else if let Some(v) = t.strip_suffix("hz") { (v, 1.0) } else { (t.as_str(), 1.0) };
        num.trim().parse::<f32>().ok().map(|v| v * factor)
    })
}

/// One band's controls.
#[derive(Params)]
pub struct BandParams {
    /// Gain before the limiter (an EQ move).
    #[id = "gain"]
    pub gain: FloatParam,
    /// How much this band is spared when limiting.
    #[id = "prio"]
    pub priority: FloatParam,
    /// Reference release time.
    #[id = "rel"]
    pub release: FloatParam,
}

impl BandParams {
    fn new(band: usize) -> Self {
        let n = band + 1;
        Self {
            gain: db12(format!("Band {n} Gain"), true),
            priority: db12(format!("Band {n} Priority"), false),
            release: FloatParam::new(format!("Band {n} Release"), DEFAULT_RELEASE[band], FloatRange::Skewed { min: 0.1, max: 5000.0, factor: FloatRange::skew_factor(-2.6) })
                .with_step_size(0.01)
                .with_value_to_string(ms_to_string())
                .with_string_to_value(string_to_ms()),
        }
    }
}

fn crossover(k: usize) -> FloatParam {
    let (min, max, default) = XOVER_RANGES[k];
    let name = ["Low Xover", "Low Mid Xover", "Hi Mid Xover", "Hi Xover"][k];
    FloatParam::new(name, default, FloatRange::Skewed { min, max, factor: FloatRange::skew_factor(-1.0) })
        .with_step_size(1.0)
        .with_value_to_string(hz_to_string())
        .with_string_to_value(string_to_hz())
}

#[derive(Params)]
pub struct BMax3Params {
    #[id = "threshold"]
    pub threshold: FloatParam,
    #[id = "ceiling"]
    pub ceiling: FloatParam,
    /// Scales every band's release.
    #[id = "release"]
    pub release: FloatParam,
    #[id = "behavior"]
    pub behavior: EnumParam<BehaviorType>,
    /// The profile last chosen (the editor writes its settings).
    #[id = "profile"]
    pub profile: EnumParam<Profile>,
    #[id = "separation"]
    pub separation: FloatParam,
    #[id = "xover1"]
    pub xover1: FloatParam,
    #[id = "xover2"]
    pub xover2: FloatParam,
    #[id = "xover3"]
    pub xover3: FloatParam,
    #[id = "xover4"]
    pub xover4: FloatParam,
    #[nested(id_prefix = "b1", group = "Band 1")]
    pub b1: BandParams,
    #[nested(id_prefix = "b2", group = "Band 2")]
    pub b2: BandParams,
    #[nested(id_prefix = "b3", group = "Band 3")]
    pub b3: BandParams,
    #[nested(id_prefix = "b4", group = "Band 4")]
    pub b4: BandParams,
    #[nested(id_prefix = "b5", group = "Band 5")]
    pub b5: BandParams,
    #[id = "quantize"]
    pub quantize: EnumParam<Quantize>,
    #[id = "dither"]
    pub dither: EnumParam<DitherType>,
    #[id = "shaping"]
    pub shaping: EnumParam<ShapingType>,
    #[id = "bypass"]
    pub bypass: BoolParam,

    /// The editor window's size in this instance, saved with the project.
    #[persist = "editor-size"]
    pub window: craft_gui::window::Remembered,
    /// The multiband controls are folded out.
    #[persist = "advanced"]
    pub advanced: Arc<AtomicBool>,
}

impl BMax3Params {
    pub fn band(&self, k: usize) -> &BandParams {
        [&self.b1, &self.b2, &self.b3, &self.b4, &self.b5][k]
    }

    pub fn crossover(&self, k: usize) -> &FloatParam {
        [&self.xover1, &self.xover2, &self.xover3, &self.xover4][k]
    }

    /// The crossovers as set (kept in order and apart).
    pub fn crossovers(&self) -> [f32; 4] {
        multimax::sanitize_crossovers(std::array::from_fn(|k| self.crossover(k).value()))
    }

    /// Whether the multiband settings still match `profile`.
    pub fn matches(&self, profile: Profile) -> bool {
        let d = profile.data();
        let close = |a: f32, b: f32| (a - b).abs() <= 0.01 * b.abs().max(1.0);
        (0..4).all(|k| close(self.crossover(k).value(), d.crossovers[k]))
            && close(self.separation.value(), d.separation)
            && (0..BANDS).all(|k| close(self.band(k).priority.value(), d.priority[k]) && close(self.band(k).release.value(), d.release[k]))
            && self.behavior.value() == d.behavior
    }
}

impl Default for BMax3Params {
    fn default() -> Self {
        Self {
            window: Default::default(),
            advanced: Arc::new(AtomicBool::new(false)),
            threshold: level("Threshold", 0.0),
            ceiling: level("Out Ceiling", 0.0),
            release: FloatParam::new("Master Release", 1.0, FloatRange::Skewed { min: 0.1, max: 10.0, factor: FloatRange::skew_factor(-1.6) })
                .with_step_size(0.01)
                .with_value_to_string(Arc::new(|v| format!("{v:.2}")))
                .with_string_to_value(Arc::new(|s| s.trim().trim_start_matches('x').trim_end_matches('x').trim().parse().ok())),
            behavior: EnumParam::new("Release Behavior", BehaviorType::Arc),
            profile: EnumParam::new("Profile", Profile::Basic).non_automatable(),
            separation: FloatParam::new("Separation", 100.0, FloatRange::Linear { min: 0.0, max: 100.0 }).with_step_size(1.0),
            xover1: crossover(0),
            xover2: crossover(1),
            xover3: crossover(2),
            xover4: crossover(3),
            b1: BandParams::new(0),
            b2: BandParams::new(1),
            b3: BandParams::new(2),
            b4: BandParams::new(3),
            b5: BandParams::new(4),
            quantize: EnumParam::new("Quantize", Quantize::B24),
            dither: EnumParam::new("Dither", DitherType::Type1),
            shaping: EnumParam::new("Shaping", ShapingType::Normal),
            bypass: BoolParam::new("Bypass", false),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_defaults_are_the_basic_profile() {
        assert!(BMax3Params::default().matches(Profile::Basic));
    }

    #[test]
    fn profiles_are_in_range() {
        for p in Profile::ALL {
            let d = p.data();
            assert_eq!(multimax::sanitize_crossovers(d.crossovers), d.crossovers, "{}", p.name());
            assert!(d.priority.iter().all(|v| v.abs() <= 12.0));
            assert!(d.release.iter().all(|v| (0.1..=5000.0).contains(v)));
        }
    }
}
