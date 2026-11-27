//! Factory presets for Tandem. Parameters that aren't listed load at their defaults.
//!
//! Presets hold the sound: the doubles, their variation, tone, levels and pans. The vocal range
//! and Low Latency describe the track and the session, so presets leave them (and bypass) as
//! they are.

use craft_gui::presets::{FactoryPreset, Val::*};
use craft_gui::suite::PluginId;

pub const PLUGIN: PluginId = PluginId::new(&aldebaran_kit::SUITE, "Tandem");

/// Settings that presets never store or change.
pub const NOT_IN_PRESETS: &[&str] = &["bypass", "range", "low_latency"];

pub static FACTORY: &[FactoryPreset] = &[
    // Doubles
    FactoryPreset { folder: "Doubles", name: "Default", description: "A natural double in the middle, a little under the voice", values: &[] },
    FactoryPreset {
        folder: "Doubles",
        name: "Tight Double",
        description: "A practiced second take: close in pitch and time, the S sounds tucked away",
        values: &[("pitch", F(14.0)), ("timing", F(12.0)), ("sibilance", F(70.0)), ("double_level", F(-4.0))],
    },
    FactoryPreset {
        folder: "Doubles",
        name: "Loose Double",
        description: "A take sung once and kept: wandering pitch, words landing early and late",
        values: &[("pitch", F(55.0)), ("timing", F(70.0)), ("vibrato", F(15.0)), ("sibilance", F(65.0)), ("double_level", F(-3.0))],
    },
    FactoryPreset {
        folder: "Doubles",
        name: "Off to One Side",
        description: "The voice left of center and its double to the right",
        values: &[("pitch", F(30.0)), ("timing", F(35.0)), ("original_pan", F(-30.0)), ("double_pan", F(55.0)), ("double_level", F(-2.0))],
    },
    FactoryPreset {
        folder: "Doubles",
        name: "Different Singer",
        description: "Someone else on the same line: a deeper throat and a steadier vibrato",
        values: &[("pitch", F(35.0)), ("timing", F(40.0)), ("timbre", F(45.0)), ("vibrato", F(-45.0)), ("double_pan", F(35.0)), ("double_level", F(-3.0))],
    },
    FactoryPreset {
        folder: "Doubles",
        name: "Whisper Double",
        description: "A thin, airy double far under the voice",
        values: &[("pitch", F(25.0)), ("timing", F(25.0)), ("timbre", F(-20.0)), ("low_cut", F(400.0)), ("sibilance", F(85.0)), ("double_level", F(-12.0))],
    },
    // Pairs
    FactoryPreset {
        folder: "Pairs",
        name: "Wide Pair",
        description: "Two doubles left and right, the voice in the middle: a classic stacked lead",
        values: &[("doubles", E("Pair")), ("pitch", F(28.0)), ("timing", F(32.0)), ("double_pan", F(75.0)), ("double_level", F(-5.0)), ("double2_level", F(-5.0)), ("sibilance", F(65.0))],
    },
    FactoryPreset {
        folder: "Pairs",
        name: "Hard-Panned Pair",
        description: "Two doubles on the far left and right",
        values: &[("doubles", E("Pair")), ("pitch", F(30.0)), ("timing", F(35.0)), ("double_pan", F(100.0)), ("double_level", F(-4.0)), ("double2_level", F(-4.0)), ("sibilance", F(70.0))],
    },
    FactoryPreset {
        folder: "Pairs",
        name: "Pair Only",
        description: "No voice, only the two doubles wide: for a backing track of its own",
        values: &[("doubles", E("Pair")), ("pitch", F(35.0)), ("timing", F(40.0)), ("double_pan", F(85.0)), ("original_level", F(-60.0)), ("double_level", F(0.0)), ("double2_level", F(0.0)), ("low_cut", F(120.0))],
    },
    FactoryPreset {
        folder: "Pairs",
        name: "Chorus Lift",
        description: "A pair tucked under the voice, thinned below, for a bigger chorus",
        values: &[("doubles", E("Pair")), ("pitch", F(25.0)), ("timing", F(25.0)), ("double_pan", F(55.0)), ("double_level", F(-8.0)), ("double2_level", F(-8.0)), ("low_cut", F(180.0)), ("high_cut", F(12000.0))],
    },
    // Octaves
    FactoryPreset {
        folder: "Octaves",
        name: "Octave Down",
        description: "A darker voice an octave below, under the lead",
        values: &[("interval_1", E("Octave Down")), ("pitch", F(15.0)), ("timing", F(15.0)), ("timbre", F(15.0)), ("double_level", F(-9.0)), ("high_cut", F(6000.0))],
    },
    FactoryPreset {
        folder: "Octaves",
        name: "Octave Up",
        description: "A light voice an octave above, thinned below",
        values: &[("interval_1", E("Octave Up")), ("pitch", F(15.0)), ("timing", F(15.0)), ("timbre", F(-10.0)), ("double_level", F(-12.0)), ("low_cut", F(300.0)), ("sibilance", F(80.0))],
    },
    FactoryPreset {
        folder: "Octaves",
        name: "Unison and Octave",
        description: "A double in unison on one side and an octave down on the other",
        values: &[("doubles", E("Pair")), ("interval_2", E("Octave Down")), ("pitch", F(25.0)), ("timing", F(25.0)), ("double_pan", F(60.0)), ("double_level", F(-5.0)), ("double2_level", F(-9.0))],
    },
    // Effects
    FactoryPreset {
        folder: "Effects",
        name: "Seasick Twin",
        description: "Everything at full: a wobbling, smeared second voice",
        values: &[("pitch", F(100.0)), ("timing", F(80.0)), ("vibrato", F(100.0)), ("timbre", F(30.0)), ("double_pan", F(40.0)), ("double_level", F(-2.0))],
    },
    FactoryPreset {
        folder: "Effects",
        name: "Steady Twin",
        description: "A double with no vibrato and no drift, exactly in time: a machine-steady shadow",
        values: &[("pitch", F(0.0)), ("timing", F(0.0)), ("vibrato", F(-100.0)), ("timbre", F(-25.0)), ("double_level", F(-6.0))],
    },
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn factory_presets_are_valid() {
        let params = crate::params::TandemParams::default();
        craft_gui::presets::validate_factory(&params, FACTORY).unwrap();
    }

    #[test]
    fn excluded_ids_exist() {
        use nice_plug::prelude::Params;
        let params = crate::params::TandemParams::default();
        let ids: Vec<String> = params.param_map().into_iter().map(|(id, _, _)| id).collect();
        for id in NOT_IN_PRESETS {
            assert!(ids.iter().any(|i| i == id), "{id}");
        }
    }
}
