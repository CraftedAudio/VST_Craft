//! Chorale parameters. Parameter IDs are stored in projects and presets: never change one
//! after release.
//!
//! Where every singer stands (the stage) and which choir it is (the seed) aren't parameters:
//! they're saved with the project in [`Stage`].

use crate::stage::Stage;
use craft_tune::choir::SECTIONS;
use nice_plug::prelude::*;
use std::sync::{Arc, RwLock};

#[derive(Enum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChoirSize {
    #[name = "4"]
    Four,
    #[name = "8"]
    Eight,
    #[name = "16"]
    Sixteen,
    #[name = "32"]
    ThirtyTwo,
}

impl ChoirSize {
    pub fn singers(self) -> usize {
        4 << self.to_index()
    }
}

/// The sections' names, front to back.
pub const SECTION_NAMES: [&str; SECTIONS] = ["Front Row", "Middle Row", "Back Row"];

#[derive(Params)]
pub struct ChoraleParams {
    #[id = "size"]
    pub size: EnumParam<ChoirSize>,
    #[id = "vibrato"]
    pub vibrato: FloatParam,
    #[id = "pitch"]
    pub pitch: FloatParam,
    #[id = "timing"]
    pub timing: FloatParam,
    #[id = "timbre"]
    pub timbre: FloatParam,
    #[id = "spread"]
    pub spread: FloatParam,
    #[id = "depth"]
    pub depth: FloatParam,
    #[id = "room_on"]
    pub room_on: BoolParam,
    #[id = "room"]
    pub room: FloatParam,
    #[id = "room_size"]
    pub room_size: FloatParam,
    #[id = "low_cut"]
    pub low_cut: FloatParam,
    #[id = "mix"]
    pub mix: FloatParam,
    #[id = "output"]
    pub output: FloatParam,
    #[nested(array, group = "Sections")]
    pub sections: [SectionParams; SECTIONS],
    #[id = "bypass"]
    pub bypass: BoolParam,

    /// Where the singers stand, and which choir it is.
    #[persist = "stage"]
    pub stage: Arc<RwLock<Stage>>,

    /// The editor window's size in this instance, saved with the project.
    #[persist = "editor-size"]
    pub window: craft_gui::window::Remembered,
}

/// One section's level, mute and solo. Their IDs end in the section's number (`level_1` is
/// the front row).
#[derive(Params)]
pub struct SectionParams {
    #[id = "level"]
    pub level: FloatParam,
    #[id = "mute"]
    pub mute: BoolParam,
    #[id = "solo"]
    pub solo: BoolParam,
}

impl SectionParams {
    fn new(name: &str) -> Self {
        Self {
            level: FloatParam::new(format!("{name} Level"), 0.0, FloatRange::Linear { min: -24.0, max: 6.0 }).with_step_size(0.1).with_unit(" dB"),
            mute: BoolParam::new(format!("{name} Mute"), false),
            solo: BoolParam::new(format!("{name} Solo"), false),
        }
    }
}

fn percent(name: &str, default: f32) -> FloatParam {
    FloatParam::new(name, default, FloatRange::Linear { min: 0.0, max: 100.0 }).with_step_size(1.0).with_unit(" %").with_value_to_string(Arc::new(|v| format!("{v:.0}")))
}

impl Default for ChoraleParams {
    fn default() -> Self {
        Self {
            size: EnumParam::new("Choir Size", ChoirSize::Eight),
            vibrato: percent("Vibrato Variation", 35.0),
            pitch: percent("Pitch Variation", 35.0),
            timing: percent("Timing Variation", 30.0),
            timbre: percent("Timbre Variation", 35.0),
            spread: percent("Stereo Spread", 70.0),
            depth: percent("Depth", 50.0),
            room_on: BoolParam::new("Room", true),
            room: percent("Room Level", 25.0),
            room_size: percent("Room Size", 45.0),
            low_cut: FloatParam::new("Low Cut", 20.0, FloatRange::Skewed { min: 20.0, max: 1000.0, factor: FloatRange::skew_factor(-1.6) })
                .with_step_size(1.0)
                .with_value_to_string(Arc::new(|v| if v <= 20.5 { "Off".to_owned() } else { format!("{v:.0} Hz") }))
                .with_string_to_value(Arc::new(|s| {
                    let t = s.trim().trim_end_matches("Hz").trim();
                    if t.eq_ignore_ascii_case("off") {
                        Some(20.0)
                    } else {
                        t.parse().ok()
                    }
                })),
            mix: percent("Mix", 50.0),
            output: FloatParam::new("Output", 0.0, FloatRange::Linear { min: -24.0, max: 12.0 }).with_step_size(0.1).with_unit(" dB"),
            sections: [SectionParams::new("Front Row"), SectionParams::new("Middle Row"), SectionParams::new("Back Row")],
            bypass: BoolParam::new("Bypass", false).make_bypass(),
            stage: Arc::new(RwLock::new(Stage::default())),
            window: Default::default(),
        }
    }
}

impl ChoraleParams {
    /// Each section's gain after level, mute and solo.
    pub fn section_gains(&self) -> [f32; SECTIONS] {
        let any_solo = self.sections.iter().any(|s| s.solo.value());
        std::array::from_fn(|i| {
            let s = &self.sections[i];
            let heard = !s.mute.value() && (!any_solo || s.solo.value());
            if heard {
                util::db_to_gain(s.level.value())
            } else {
                0.0
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sizes_and_section_ids() {
        assert_eq!(ChoirSize::Four.singers(), 4);
        assert_eq!(ChoirSize::ThirtyTwo.singers(), 32);
        let p = ChoraleParams::default();
        let ids: Vec<String> = p.param_map().into_iter().map(|(id, _, _)| id).collect();
        for id in ["level_1", "mute_2", "solo_3", "size", "low_cut"] {
            assert!(ids.iter().any(|i| i == id), "{id} missing from {ids:?}");
        }
    }

    #[test]
    fn every_section_is_heard_by_default() {
        assert_eq!(ChoraleParams::default().section_gains(), [1.0; 3]);
    }
}
