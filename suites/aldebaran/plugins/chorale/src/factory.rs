//! Factory presets for Chorale. Parameters that aren't listed load at their defaults.
//!
//! Presets hold the sound: the choir's size, variations, placement, room and mix. The stage
//! (where each singer stands) and the seed are the project's, and stay as they are; so do
//! bypass and the sections' mutes and solos (monitoring).

use craft_gui::presets::{FactoryPreset, Val::*};
use craft_gui::suite::PluginId;

pub const PLUGIN: PluginId = PluginId::new(&aldebaran_kit::SUITE, "Chorale");

/// Settings that presets never store or change.
pub const NOT_IN_PRESETS: &[&str] = &["bypass", "mute_1", "mute_2", "mute_3", "solo_1", "solo_2", "solo_3"];

pub static FACTORY: &[FactoryPreset] = &[
    // Choirs
    FactoryPreset { folder: "Choirs", name: "Default", description: "Eight singers in a small room, half voice and half choir", values: &[] },
    FactoryPreset {
        folder: "Choirs",
        name: "Small Group",
        description: "Four singers close together: a vocal group rather than a choir",
        values: &[("size", E("4")), ("vibrato", F(30.0)), ("pitch", F(25.0)), ("timing", F(20.0)), ("timbre", F(45.0)), ("spread", F(60.0)), ("depth", F(25.0)), ("room", F(20.0)), ("room_size", F(30.0))],
    },
    FactoryPreset {
        folder: "Choirs",
        name: "Chamber Choir",
        description: "Eight trained singers: tight pitch and timing, a little vibrato, a warm room",
        values: &[("size", E("8")), ("vibrato", F(25.0)), ("pitch", F(20.0)), ("timing", F(18.0)), ("timbre", F(35.0)), ("spread", F(75.0)), ("depth", F(45.0)), ("room", F(30.0)), ("room_size", F(50.0)), ("mix", F(60.0))],
    },
    FactoryPreset {
        folder: "Choirs",
        name: "Church Choir",
        description: "Sixteen voices in rows, in a stone church",
        values: &[("size", E("16")), ("vibrato", F(35.0)), ("pitch", F(35.0)), ("timing", F(30.0)), ("timbre", F(40.0)), ("spread", F(80.0)), ("depth", F(60.0)), ("room", F(42.0)), ("room_size", F(75.0)), ("mix", F(65.0))],
    },
    FactoryPreset {
        folder: "Choirs",
        name: "Cathedral",
        description: "Thirty-two voices far back in a vast, ringing hall",
        values: &[("size", E("32")), ("vibrato", F(35.0)), ("pitch", F(40.0)), ("timing", F(40.0)), ("timbre", F(45.0)), ("spread", F(100.0)), ("depth", F(85.0)), ("room", F(60.0)), ("room_size", F(100.0)), ("mix", F(75.0)), ("low_cut", F(90.0))],
    },
    FactoryPreset {
        folder: "Choirs",
        name: "Gospel Section",
        description: "Sixteen strong voices with wide, free vibrato and loose entries",
        values: &[("size", E("16")), ("vibrato", F(60.0)), ("pitch", F(40.0)), ("timing", F(38.0)), ("timbre", F(55.0)), ("spread", F(85.0)), ("depth", F(40.0)), ("room", F(25.0)), ("room_size", F(55.0)), ("mix", F(55.0))],
    },
    FactoryPreset {
        folder: "Choirs",
        name: "Crowd Singalong",
        description: "Thirty-two untrained voices: loose pitch, late entries, every throat different",
        values: &[("size", E("32")), ("vibrato", F(45.0)), ("pitch", F(80.0)), ("timing", F(75.0)), ("timbre", F(85.0)), ("spread", F(100.0)), ("depth", F(100.0)), ("room", F(45.0)), ("room_size", F(85.0)), ("mix", F(80.0))],
    },
    // Doubles and stacks
    FactoryPreset {
        folder: "Doubles & Stacks",
        name: "Tight Double",
        description: "Four close copies with little variation: a thicker lead, dry",
        values: &[("size", E("4")), ("vibrato", F(10.0)), ("pitch", F(15.0)), ("timing", F(10.0)), ("timbre", F(20.0)), ("spread", F(80.0)), ("depth", F(0.0)), ("room_on", B(false)), ("mix", F(45.0))],
    },
    FactoryPreset {
        folder: "Doubles & Stacks",
        name: "Unison Lead",
        description: "A lead that sounds like a few singers on one line, kept narrow",
        values: &[("size", E("4")), ("vibrato", F(15.0)), ("pitch", F(12.0)), ("timing", F(6.0)), ("timbre", F(30.0)), ("spread", F(40.0)), ("depth", F(10.0)), ("room", F(12.0)), ("mix", F(40.0))],
    },
    FactoryPreset {
        folder: "Doubles & Stacks",
        name: "Wide Stack",
        description: "Eight backing voices spread hard left and right, no room",
        values: &[("size", E("8")), ("vibrato", F(20.0)), ("pitch", F(25.0)), ("timing", F(15.0)), ("timbre", F(40.0)), ("spread", F(100.0)), ("depth", F(10.0)), ("room_on", B(false)), ("mix", F(60.0)), ("low_cut", F(150.0))],
    },
    FactoryPreset {
        folder: "Doubles & Stacks",
        name: "Backing Pad",
        description: "Sixteen voices only, thinned below and set back: a bed under the lead",
        values: &[("size", E("16")), ("vibrato", F(30.0)), ("pitch", F(30.0)), ("timing", F(30.0)), ("timbre", F(45.0)), ("spread", F(90.0)), ("depth", F(70.0)), ("room", F(35.0)), ("room_size", F(60.0)), ("mix", F(100.0)), ("low_cut", F(220.0)), ("output", F(-3.0))],
    },
    FactoryPreset {
        folder: "Doubles & Stacks",
        name: "Dry Ensemble",
        description: "Sixteen voices placed by level, delay and air only, for your own reverb",
        values: &[("size", E("16")), ("spread", F(85.0)), ("depth", F(65.0)), ("room_on", B(false)), ("mix", F(65.0))],
    },
    // Effects
    FactoryPreset {
        folder: "Effects",
        name: "Seasick Choir",
        description: "Every variation at full: wobbly, smeared and loose",
        values: &[("size", E("16")), ("vibrato", F(100.0)), ("pitch", F(100.0)), ("timing", F(70.0)), ("timbre", F(70.0)), ("spread", F(100.0)), ("depth", F(60.0)), ("room", F(30.0)), ("mix", F(85.0))],
    },
    FactoryPreset {
        folder: "Effects",
        name: "Ghost Choir",
        description: "Thirty-two distant voices, only the choir, thin and drenched",
        values: &[("size", E("32")), ("vibrato", F(40.0)), ("pitch", F(45.0)), ("timing", F(55.0)), ("timbre", F(60.0)), ("spread", F(100.0)), ("depth", F(100.0)), ("room", F(85.0)), ("room_size", F(100.0)), ("mix", F(100.0)), ("low_cut", F(320.0)), ("output", F(-2.0))],
    },
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn factory_presets_are_valid() {
        let params = crate::params::ChoraleParams::default();
        craft_gui::presets::validate_factory(&params, FACTORY).unwrap();
    }

    #[test]
    fn excluded_ids_exist() {
        use nice_plug::prelude::Params;
        let params = crate::params::ChoraleParams::default();
        let ids: Vec<String> = params.param_map().into_iter().map(|(id, _, _)| id).collect();
        for id in NOT_IN_PRESETS {
            assert!(ids.iter().any(|i| i == id), "{id}");
        }
    }
}
