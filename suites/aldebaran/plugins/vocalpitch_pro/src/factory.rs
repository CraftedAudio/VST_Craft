//! Factory presets for VocalPitch Pro. Parameters that aren't listed load at their defaults.
//!
//! Presets hold the sound: correction, vibrato, formant, transpose, mix and the Harmony Player.
//! What belongs to the song or the session (mode, input type, key, scale, scale and keyboard
//! edits, detune, MIDI functions, voice triggers) stays as it is when a preset loads.

use craft_gui::presets::{FactoryPreset, Val::*};
use craft_gui::suite::PluginId;

pub const PLUGIN: PluginId = PluginId::new(&aldebaran_kit::SUITE, "VocalPitch Pro");

/// Settings that presets never store or change.
pub const NOT_IN_PRESETS: &[&str] = &[
    "bypass", "mode", "input_type", "key", "scale", "detune", "midi_notes", "midi_learn", "midi_octaves", "kb_edit", "kb_latch", "low_latency", "hv_trigger_1", "hv_trigger_2",
    "hv_trigger_3", "hv_trigger_4", "deg_1", "deg_2", "deg_3", "deg_4", "deg_5", "deg_6", "deg_7", "deg_8", "deg_9", "deg_10", "deg_11", "deg_12",
    "deg_13", "deg_14", "deg_15", "deg_16", "deg_17", "deg_18", "deg_19", "deg_20", "deg_21", "deg_22", "deg_23", "deg_24", "deg_25", "deg_26",
    "deg_27", "deg_28", "deg_29", "deg_30", "deg_31", "deg_32", "deg_33", "deg_34", "deg_35", "deg_36", "deg_37", "deg_38", "deg_39", "deg_40",
    "deg_41", "deg_42", "deg_43", "deg_44", "deg_45", "deg_46", "deg_47", "deg_48", "deg_49", "deg_50", "deg_51", "deg_52", "deg_53", "deg_54",
    "deg_55", "deg_56", "deg_57", "deg_58", "deg_59", "deg_60", "deg_61", "deg_62", "deg_63", "deg_64", "deg_65", "deg_66", "deg_67", "deg_68",
    "deg_69", "deg_70", "deg_71", "deg_72", "deg_73", "deg_74", "deg_75", "deg_76", "deg_77", "deg_78", "deg_79", "deg_80", "deg_81", "deg_82",
    "deg_83", "deg_84", "deg_85", "deg_86", "deg_87", "deg_88", "deg_89", "deg_90", "deg_91", "deg_92", "deg_93", "deg_94", "deg_95", "deg_96",
    "deg_97", "deg_98", "deg_99", "deg_100", "deg_101", "deg_102", "deg_103", "deg_104", "deg_105", "deg_106", "deg_107", "deg_108", "deg_109", "deg_110",
    "deg_111", "deg_112", "deg_113", "deg_114", "deg_115", "deg_116", "deg_117", "deg_118", "deg_119", "deg_120", "deg_121", "deg_122", "deg_123", "deg_124",
    "deg_125", "deg_126", "deg_127", "deg_128", "deg_129", "deg_130", "deg_131", "deg_132", "deg_133", "deg_134", "deg_135", "deg_136", "deg_137", "deg_138",
    "deg_139", "deg_140", "deg_141", "deg_142", "deg_143", "deg_144", "deg_145", "deg_146", "deg_147", "deg_148", "deg_149", "deg_150", "deg_151", "deg_152",
    "deg_153", "deg_154", "deg_155", "deg_156", "deg_157", "deg_158", "deg_159", "deg_160", "deg_161", "deg_162", "deg_163", "deg_164", "deg_165", "deg_166",
    "deg_167", "deg_168", "deg_169", "deg_170", "deg_171", "deg_172", "deg_173", "deg_174", "deg_175", "deg_176", "deg_177", "deg_178", "deg_179", "deg_180",
    "note_1", "note_2", "note_3", "note_4", "note_5", "note_6", "note_7", "note_8", "note_9", "note_10", "note_11", "note_12", "note_13", "note_14",
    "note_15", "note_16", "note_17", "note_18", "note_19", "note_20", "note_21", "note_22", "note_23", "note_24", "note_25", "note_26", "note_27", "note_28",
    "note_29", "note_30", "note_31", "note_32", "note_33", "note_34", "note_35", "note_36", "note_37", "note_38", "note_39", "note_40", "note_41", "note_42",
    "note_43", "note_44", "note_45", "note_46", "note_47", "note_48", "note_49", "note_50", "note_51", "note_52", "note_53", "note_54", "note_55", "note_56",
    "note_57", "note_58", "note_59", "note_60", "note_61", "note_62", "note_63", "note_64", "note_65", "note_66", "note_67", "note_68", "note_69", "note_70",
    "note_71", "note_72", "note_73", "note_74", "note_75", "note_76", "note_77", "note_78",
];

pub static FACTORY: &[FactoryPreset] = &[
    // Natural
    FactoryPreset { folder: "Natural", name: "Default", description: "Quick, clean correction to the key and scale", values: &[("retune", F(20.0))] },
    FactoryPreset {
        folder: "Natural",
        name: "Transparent",
        description: "Slow, gentle correction that keeps the performance intact",
        values: &[("retune", F(55.0)), ("humanize", F(35.0)), ("expression", F(25.0))],
    },
    FactoryPreset {
        folder: "Natural",
        name: "Pop Vocal",
        description: "In tune on short notes, relaxed on long ones",
        values: &[("retune", F(25.0)), ("humanize", F(40.0)), ("expression", F(15.0))],
    },
    FactoryPreset {
        folder: "Natural",
        name: "Wide Vibrato Singer",
        description: "Keeps a wide vibrato on one note instead of flipping between two",
        values: &[("retune", F(30.0)), ("humanize", F(30.0)), ("ignore_vibrato", B(true))],
    },
    FactoryPreset {
        folder: "Natural",
        name: "Tight Stacks",
        description: "Doubles and backing vocals locked together, with a little less vibrato",
        values: &[("retune", F(10.0)), ("natural_vibrato", F(-40.0))],
    },
    FactoryPreset {
        folder: "Natural",
        name: "Expressive Lead",
        description: "Corrects notes near the target and lets bends and scoops pass",
        values: &[("retune", F(20.0)), ("expression", F(55.0)), ("humanize", F(20.0))],
    },
    FactoryPreset {
        folder: "Natural",
        name: "Stage Monitor",
        description: "For live use, tracking relaxed for a mic in a loud room (turn on Use Low Latency in Quick Settings)",
        values: &[("retune", F(25.0)), ("tracking", F(60.0))],
    },
    // Effects
    FactoryPreset { folder: "Effects", name: "Hard Tune", description: "Instant note changes, every wobble flattened", values: &[("retune", F(0.0))] },
    FactoryPreset {
        folder: "Effects",
        name: "Classic Hard Tune",
        description: "The older algorithm at full speed, brighter, with its flip between notes",
        values: &[("algorithm", E("Classic")), ("retune", F(0.0)), ("tracking", F(25.0))],
    },
    FactoryPreset {
        folder: "Effects",
        name: "Hard Tune, Vibrato Back",
        description: "Flat notes with the singer's own vibrato added back on top",
        values: &[("retune", F(0.0)), ("natural_vibrato", F(80.0))],
    },
    FactoryPreset {
        folder: "Effects",
        name: "Synth Vibrato",
        description: "Hard tuning with an even, created vibrato that blooms into long notes",
        values: &[("retune", F(0.0)), ("vib_shape", E("Sine")), ("vib_rate", F(6.0)), ("vib_delay", F(250.0)), ("vib_onset", F(400.0)), ("vib_pitch", F(35.0)), ("vib_amp", F(0.8)), ("vib_variation", F(20.0))],
    },
    FactoryPreset {
        folder: "Effects",
        name: "Square Trill",
        description: "A fast square-wave flip a semitone wide",
        values: &[("retune", F(0.0)), ("vib_shape", E("Square")), ("vib_rate", F(7.5)), ("vib_delay", F(100.0)), ("vib_onset", F(50.0)), ("vib_pitch", F(100.0))],
    },
    FactoryPreset { folder: "Effects", name: "Chipmunk", description: "Up a fifth with the formants following", values: &[("retune", F(10.0)), ("transpose", F(7.0)), ("formant_on", B(false))] },
    FactoryPreset { folder: "Effects", name: "Giant", description: "Down a fourth with a long throat", values: &[("retune", F(10.0)), ("transpose", F(-5.0)), ("throat", F(135.0))] },
    FactoryPreset {
        folder: "Effects",
        name: "Chorus Blend",
        description: "Corrected and natural voices together, like a quick double",
        values: &[("retune", F(0.0)), ("mix", F(55.0))],
    },
    // Harmony Player
    FactoryPreset {
        folder: "Harmony",
        name: "HP Thirds Above",
        description: "One harmony a third above in the key, panned a little right",
        values: &[("harmony", B(true)), ("hv_interval_1", F(2.0)), ("hv_pan_1", F(30.0)), ("hv_level_1", F(-6.0)), ("hv_interval_2", F(4.0)), ("hv_level_2", F(-60.0))],
    },
    FactoryPreset {
        folder: "Harmony",
        name: "HP Triad Stack",
        description: "A third and a fifth above, spread left and right",
        values: &[("harmony", B(true)), ("hv_interval_1", F(2.0)), ("hv_pan_1", F(-45.0)), ("hv_interval_2", F(4.0)), ("hv_pan_2", F(45.0)), ("hp_naturalize", F(50.0))],
    },
    FactoryPreset {
        folder: "Harmony",
        name: "HP Octave Doubles",
        description: "An octave below and a fifth above, kept natural",
        values: &[("harmony", B(true)), ("hp_interval_mode", E("Fixed Interval")), ("hv_interval_1", F(-12.0)), ("hv_interval_2", F(7.0)), ("hp_naturalize", F(80.0)), ("hv_formant_1", F(108.0))],
    },
    FactoryPreset {
        folder: "Harmony",
        name: "HP Wide Choir",
        description: "Four voices in width mode with timing and pitch variation",
        values: &[
            ("harmony", B(true)),
            ("hp_pan_mode", E("Width")),
            ("hv_width_1", F(60.0)),
            ("hv_width_2", F(80.0)),
            ("hv_width_3", F(50.0)),
            ("hv_width_4", F(70.0)),
            ("hp_pitch_var", F(12.0)),
            ("hp_timing_var", F(25.0)),
            ("hp_width", F(150.0)),
            ("hp_eq_on", B(true)),
        ],
    },
    FactoryPreset {
        folder: "Harmony",
        name: "HP Gated Stabs",
        description: "Harmonies with short attack and release, for triggering by hand",
        values: &[("harmony", B(true)), ("hv_latch_1", B(false)), ("hv_latch_2", B(false)), ("hv_latch_3", B(false)), ("hv_latch_4", B(false)), ("hp_attack", F(5.0)), ("hp_release", F(80.0))],
    },
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn factory_presets_are_valid() {
        let params = crate::params::VocalPitchProParams::default();
        craft_gui::presets::validate_factory(&params, FACTORY).unwrap();
    }

    #[test]
    fn excluded_ids_exist() {
        use nice_plug::prelude::Params;
        let params = crate::params::VocalPitchProParams::default();
        let ids: Vec<String> = params.param_map().into_iter().map(|(id, _, _)| id).collect();
        for id in NOT_IN_PRESETS {
            assert!(ids.iter().any(|i| i == id), "{id}");
        }
    }
}
