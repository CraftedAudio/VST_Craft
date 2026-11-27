//! B-Comp parameters. Parameter IDs are stored in projects and presets: never change one
//! after release.

use craft_dsp::tempo::NOTES;
use nice_plug::prelude::*;
use serde::{Deserialize, Serialize};
use std::sync::{Arc, RwLock};

/// How the release time is set.
#[derive(Enum, Debug, Clone, Copy, PartialEq)]
pub enum SyncMode {
    /// Note values at the host tempo.
    Host,
    /// Note values at the manual BPM.
    #[name = "BPM"]
    Bpm,
    /// Milliseconds.
    #[name = "MS"]
    Ms,
}

impl SyncMode {
    pub fn synced(self) -> bool {
        self != SyncMode::Ms
    }
}

/// Analog character.
#[derive(Enum, Debug, Clone, Copy, PartialEq)]
pub enum Analog {
    Off,
    #[name = "1"]
    One,
    #[name = "2"]
    Two,
    #[name = "3"]
    Three,
    #[name = "4"]
    Four,
}

/// What the VU meter shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum MeterMode {
    Input,
    GainReduction,
    Output,
}

/// Editor state saved with the project (not part of presets).
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct ViewSettings {
    pub meter: MeterMode,
}

impl Default for ViewSettings {
    fn default() -> Self {
        Self { meter: MeterMode::GainReduction }
    }
}

const THRESHOLD_RANGE: FloatRange = FloatRange::Linear { min: -48.0, max: 0.0 };

pub const MIN_RELEASE_MS: f32 = 3.0;
pub const MAX_RELEASE_MS: f32 = 3000.0;

/// Release in milliseconds for a note value at a tempo, within the release range.
pub fn note_release_ms(index: i32, bpm: f32) -> f32 {
    craft_dsp::tempo::note_ms(index, bpm).clamp(MIN_RELEASE_MS, MAX_RELEASE_MS)
}

#[derive(Params)]
pub struct BCompParams {
    #[id = "threshold"]
    pub threshold: FloatParam,
    #[id = "ratio"]
    pub ratio: FloatParam,
    #[id = "attack"]
    pub attack: FloatParam,
    #[id = "punch"]
    pub punch: FloatParam,
    #[id = "release"]
    pub release: FloatParam,
    #[id = "release_note"]
    pub release_note: IntParam,
    #[id = "sync"]
    pub sync: EnumParam<SyncMode>,
    #[id = "bpm"]
    pub bpm: FloatParam,
    #[id = "mix"]
    pub mix: FloatParam,
    #[id = "analog"]
    pub analog: EnumParam<Analog>,
    #[id = "limiter"]
    pub limiter: BoolParam,
    #[id = "output"]
    pub output: FloatParam,
    #[id = "bypass"]
    pub bypass: BoolParam,

    #[persist = "view"]
    pub view: Arc<RwLock<ViewSettings>>,

    /// The editor window's size in this instance, saved with the project.
    #[persist = "editor-size"]
    pub window: craft_gui::window::Remembered,
}

impl Default for BCompParams {
    fn default() -> Self {
        Self {
            window: Default::default(),
            // Reversed so that turning clockwise compresses more, as on hardware
            threshold: FloatParam::new("Threshold", -18.0, FloatRange::Reversed(&THRESHOLD_RANGE))
                .with_smoother(SmoothingStyle::Linear(20.0))
                .with_step_size(0.1)
                .with_unit(" dB"),
            ratio: FloatParam::new("Ratio", 3.0, FloatRange::Skewed { min: 1.0, max: 50.0, factor: FloatRange::skew_factor(-2.0) })
                .with_step_size(0.01)
                .with_value_to_string(Arc::new(|v| if v < 10.0 { format!("{v:.2}:1") } else { format!("{v:.1}:1") }))
                .with_string_to_value(Arc::new(|s| s.trim().trim_end_matches(":1").trim().parse().ok())),
            attack: FloatParam::new("Attack", 7.0, FloatRange::Skewed { min: 0.5, max: 100.0, factor: FloatRange::skew_factor(-1.8) })
                .with_step_size(0.01)
                .with_unit(" ms"),
            punch: FloatParam::new("Punch", 1.0, FloatRange::Linear { min: 0.0, max: 30.0 }).with_step_size(0.1),
            release: FloatParam::new("Release", 100.0, FloatRange::Skewed { min: MIN_RELEASE_MS, max: MAX_RELEASE_MS, factor: FloatRange::skew_factor(-2.2) })
                .with_step_size(0.1)
                .with_value_to_string(Arc::new(|v| if v >= 1000.0 { format!("{:.2} s", v / 1000.0) } else { format!("{v:.0} ms") }))
                .with_string_to_value(Arc::new(|s| {
                    let s = s.trim().to_ascii_lowercase();
                    if let Some(sec) = s.strip_suffix('s').filter(|r| !r.ends_with('m')) {
                        sec.trim().parse::<f32>().ok().map(|v| v * 1000.0)
                    } else {
                        s.trim_end_matches("ms").trim().parse().ok()
                    }
                })),
            release_note: IntParam::new("Release Note", 6, IntRange::Linear { min: 0, max: NOTES.len() as i32 - 1 })
                .with_value_to_string(Arc::new(|v| NOTES[v.clamp(0, NOTES.len() as i32 - 1) as usize].0.to_owned()))
                .with_string_to_value(Arc::new(|s| craft_dsp::tempo::note_index(s).map(|i| i as i32))),
            sync: EnumParam::new("Sync", SyncMode::Ms),
            bpm: FloatParam::new("BPM", 120.0, FloatRange::Linear { min: 30.0, max: 300.0 }).with_step_size(0.1),
            mix: FloatParam::new("Mix", 100.0, FloatRange::Linear { min: 1.0, max: 100.0 }).with_smoother(SmoothingStyle::Linear(20.0)).with_step_size(0.1),
            analog: EnumParam::new("Analog", Analog::Two),
            limiter: BoolParam::new("Limiter", false),
            output: FloatParam::new("Output", 0.0, FloatRange::Linear { min: -18.0, max: 18.0 })
                .with_smoother(SmoothingStyle::Linear(20.0))
                .with_step_size(0.1)
                .with_unit(" dB"),
            bypass: BoolParam::new("Bypass", false),
            view: Arc::new(RwLock::new(ViewSettings::default())),
        }
    }
}
