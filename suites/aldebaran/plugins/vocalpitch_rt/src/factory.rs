//! Factory presets for VocalPitch RT. Parameters that aren't listed load at their defaults.
//!
//! Presets hold the sound: correction, vibrato and the formant section. What belongs to the
//! song or the singer (range, key, scale, keyboard edits, reference pitch, MIDI targets) stays
//! as it is when a preset loads.

use craft_gui::presets::{FactoryPreset, Val::*};
use craft_gui::suite::PluginId;

pub const PLUGIN: PluginId = PluginId::new(&aldebaran_kit::SUITE, "VocalPitch RT");

/// Settings that presets never store or change.
pub const NOT_IN_PRESETS: &[&str] = &[
    "bypass", "range", "key", "scale", "detune", "midi", "octave_sync", "note_1", "note_2", "note_3", "note_4", "note_5", "note_6", "note_7", "note_8", "note_9", "note_10", "note_11", "note_12", "note_13", "note_14",
    "note_15", "note_16", "note_17", "note_18", "note_19", "note_20", "note_21", "note_22", "note_23", "note_24", "note_25", "note_26", "note_27", "note_28", "note_29", "note_30", "note_31", "note_32", "note_33", "note_34",
    "note_35", "note_36", "note_37", "note_38", "note_39", "note_40", "note_41", "note_42", "note_43", "note_44", "note_45", "note_46", "note_47", "note_48", "note_49", "note_50", "note_51", "note_52", "note_53", "note_54",
    "note_55", "note_56", "note_57", "note_58", "note_59", "note_60", "note_61", "note_62", "note_63", "note_64", "note_65", "note_66", "note_67", "note_68", "note_69", "note_70", "note_71", "note_72", "note_73", "note_74",
    "note_75", "note_76", "note_77", "note_78",
];

pub static FACTORY: &[FactoryPreset] = &[
    // Natural correction
    FactoryPreset {
        folder: "Natural",
        name: "Default",
        description: "A quick, clean correction that keeps the vibrato",
        values: &[("retune", F(20.0))],
    },
    FactoryPreset {
        folder: "Natural",
        name: "Transparent Studio",
        description: "Slow enough to be invisible: the notes settle in tune, the performance stays untouched",
        values: &[("latency", E("High Quality")), ("retune", F(60.0)), ("humanize", F(30.0)), ("expression", F(25.0))],
    },
    FactoryPreset {
        folder: "Natural",
        name: "Gentle Polish",
        description: "Only nudges notes that are close to in tune; bends and slides pass through",
        values: &[("latency", E("High Quality")), ("retune", F(90.0)), ("humanize", F(20.0)), ("expression", F(45.0))],
    },
    FactoryPreset {
        folder: "Natural",
        name: "Pop Lead",
        description: "Tight on short notes, relaxed on long ones",
        values: &[("retune", F(30.0)), ("humanize", F(35.0)), ("expression", F(15.0))],
    },
    FactoryPreset {
        folder: "Natural",
        name: "Ballad Sustain",
        description: "Long notes keep their natural drift and wide vibrato",
        values: &[("latency", E("High Quality")), ("retune", F(45.0)), ("humanize", F(65.0)), ("expression", F(20.0)), ("vib_threshold", E("Wide"))],
    },
    FactoryPreset {
        folder: "Natural",
        name: "Tight Backing Vocals",
        description: "Stacks lock together: quick correction and a little less vibrato",
        values: &[("retune", F(12.0)), ("humanize", F(10.0)), ("vib_amount", F(-40.0))],
    },
    FactoryPreset {
        folder: "Natural",
        name: "Melodic Rap",
        description: "Pulls sung notes in tune and leaves spoken passages alone",
        values: &[("retune", F(18.0)), ("expression", F(55.0)), ("vib_threshold", E("Narrow"))],
    },
    FactoryPreset {
        folder: "Natural",
        name: "Live Stage",
        description: "No latency for monitoring and stage use, tracking relaxed for a mic in a loud room",
        values: &[("latency", E("Live")), ("retune", F(25.0)), ("humanize", F(20.0)), ("tracking", F(60.0))],
    },
    FactoryPreset {
        folder: "Natural",
        name: "Solo Instrument",
        description: "Gentle correction for violin, sax or a fretless lead",
        values: &[("latency", E("High Quality")), ("retune", F(40.0)), ("humanize", F(30.0)), ("expression", F(30.0))],
    },
    // Effects
    FactoryPreset {
        folder: "Effects",
        name: "Hard Tune",
        description: "Instant note changes, every wobble flattened: the unmistakable tuned sound",
        values: &[("retune", F(0.0)), ("preserve", B(false))],
    },
    FactoryPreset {
        folder: "Effects",
        name: "Classic Hard Tune",
        description: "The older algorithm at full speed, with its characteristic flip between notes",
        values: &[("algorithm", E("Classic")), ("retune", F(0.0)), ("preserve", B(false)), ("tracking", F(25.0))],
    },
    FactoryPreset {
        folder: "Effects",
        name: "Hard Tune, Vibrato Kept",
        description: "Steps between notes, but the singer's own vibrato survives",
        values: &[("retune", F(0.0)), ("preserve", B(true))],
    },
    FactoryPreset {
        folder: "Effects",
        name: "Exaggerated Vibrato",
        description: "Hard tuning with the natural vibrato pushed further",
        values: &[("retune", F(0.0)), ("preserve", B(true)), ("vib_amount", F(70.0))],
    },
    FactoryPreset {
        folder: "Effects",
        name: "Synth Vibrato",
        description: "Flat notes with an even, generated vibrato that blooms on long notes",
        values: &[
            ("retune", F(0.0)),
            ("preserve", B(false)),
            ("vfx_on", B(true)),
            ("vfx_rate", F(6.0)),
            ("vfx_delay", F(250.0)),
            ("vfx_attack", F(400.0)),
            ("vfx_variation", F(4.0)),
            ("vfx_pitch", F(35.0)),
            ("vfx_amp", F(0.8)),
            ("vfx_timbre", F(3.0)),
        ],
    },
    FactoryPreset {
        folder: "Effects",
        name: "Trill",
        description: "A fast square-wave flip a semitone wide",
        values: &[("retune", F(0.0)), ("preserve", B(false)), ("vfx_on", B(true)), ("vfx_shape", E("Square")), ("vfx_rate", F(7.5)), ("vfx_delay", F(120.0)), ("vfx_attack", F(60.0)), ("vfx_pitch", F(100.0)), ("vfx_amp", F(0.0)), ("vfx_timbre", F(0.0))],
    },
    FactoryPreset {
        folder: "Effects",
        name: "Little Voice",
        description: "A fourth up with brighter formants: small and cartoonish",
        values: &[("retune", F(10.0)), ("transpose", F(5.0)), ("formant", F(4.0))],
    },
    FactoryPreset {
        folder: "Effects",
        name: "Giant",
        description: "A fourth down with deep formants",
        values: &[("retune", F(10.0)), ("transpose", F(-5.0)), ("formant", F(-5.0))],
    },
    FactoryPreset {
        folder: "Effects",
        name: "Octave Down Double",
        description: "An octave lower with the formants kept: for doubling on a second track",
        values: &[("latency", E("High Quality")), ("retune", F(15.0)), ("transpose", F(-12.0))],
    },
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn factory_presets_are_valid() {
        let params = crate::params::VocalPitchRTParams::default();
        craft_gui::presets::validate_factory(&params, FACTORY).unwrap();
    }

    #[test]
    fn excluded_ids_exist() {
        use nice_plug::prelude::Params;
        let params = crate::params::VocalPitchRTParams::default();
        let ids: Vec<String> = params.param_map().into_iter().map(|(id, _, _)| id).collect();
        for id in NOT_IN_PRESETS {
            assert!(ids.iter().any(|i| i == id), "{id}");
        }
    }
}
