//! Factory presets for C-Opto 3A. Parameters that aren't listed load at their defaults.
//!
//! Typical use of this kind of leveler: Peak Reduction around 3-5 for a few dB of reduction,
//! Gain to make the level back up, Limit for firmer control, HiFreq away from flat to make
//! bright sources compress harder (a de-esser of sorts).

use craft_gui::presets::{FactoryPreset, Val::*};
use craft_gui::suite::PluginId;

pub const PLUGIN: PluginId = PluginId::new(&breakers_kit::SUITE, "C-Opto 3A");

/// Monitoring states that presets never store or change.
pub const NOT_IN_PRESETS: &[&str] = &["bypass", "meter"];

pub static FACTORY: &[FactoryPreset] = &[
    FactoryPreset { folder: "Vocals", name: "Solid Vocal", description: "Firm, present leveling with a solid-state edge", values: &[("peak_red", F(4.5)), ("gain", F(5.8)), ("mode", E("Comp")), ("hi_freq", F(100.0))] },
    FactoryPreset { folder: "Vocals", name: "Rock Vocal Limit", description: "Pinned and aggressive", values: &[("peak_red", F(5.5)), ("gain", F(6.6)), ("mode", E("Limiter")), ("hi_freq", F(100.0))] },
    FactoryPreset { folder: "Vocals", name: "De-Ess Leveler", description: "HiFreq down: bright esses drive the compression harder", values: &[("peak_red", F(4.0)), ("gain", F(5.4)), ("mode", E("Comp")), ("hi_freq", F(25.0))] },
    FactoryPreset { folder: "Guitars", name: "Electric Guitar Bite", description: "Tightens distorted rhythm guitars", values: &[("peak_red", F(5.0)), ("gain", F(6.2)), ("mode", E("Comp")), ("hi_freq", F(100.0))] },
    FactoryPreset { folder: "Guitars", name: "Acoustic Even", description: "Smooth strumming", values: &[("peak_red", F(3.8)), ("gain", F(5.2)), ("mode", E("Comp")), ("hi_freq", F(70.0))] },
    FactoryPreset { folder: "Bass", name: "Bass Punch", description: "Even, punchy bass", values: &[("peak_red", F(5.0)), ("gain", F(6.0)), ("mode", E("Comp")), ("hi_freq", F(100.0))] },
    FactoryPreset { folder: "Drums", name: "Snare Body", description: "Brings up the snare's ring", values: &[("peak_red", F(5.5)), ("gain", F(6.5)), ("mode", E("Limiter")), ("hi_freq", F(100.0))] },
    FactoryPreset { folder: "Drums", name: "Overheads Smooth", description: "Tames cymbal peaks", values: &[("peak_red", F(4.0)), ("gain", F(5.2)), ("mode", E("Comp")), ("hi_freq", F(40.0))] },
    FactoryPreset { folder: "Keys", name: "Piano Even", description: "Gentle control for piano and keys", values: &[("peak_red", F(3.5)), ("gain", F(4.9)), ("mode", E("Comp")), ("hi_freq", F(100.0))] },
    FactoryPreset { folder: "Bus", name: "Drum Bus Grip", description: "Holds the kit together", values: &[("peak_red", F(4.5)), ("gain", F(5.6)), ("mode", E("Comp")), ("hi_freq", F(100.0))] },
    FactoryPreset { folder: "Bus", name: "Mix Bus Touch", description: "A dB or two of glue", values: &[("peak_red", F(2.6)), ("gain", F(4.4)), ("mode", E("Comp")), ("hi_freq", F(100.0))] },
];
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn factory_presets_are_valid() {
        let params = crate::params::COpto3AParams::default();
        craft_gui::presets::validate_factory(&params, FACTORY).unwrap();
    }
}
