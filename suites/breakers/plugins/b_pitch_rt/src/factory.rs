//! Factory presets for B-Pitch RT. Parameters that aren't listed load at their defaults.
//!
//! Presets hold the correction's character. The song's setup (the scale, which isn't a
//! parameter, the reference pitch, the latency choice and the keyboard's function) stays as
//! it is when a preset loads.

use craft_gui::presets::{FactoryPreset, Val::*};
use craft_gui::suite::PluginId;

pub const PLUGIN: PluginId = PluginId::new(&breakers_kit::SUITE, "B-Pitch RT");

/// Setup and monitoring states that presets never store or change.
pub const NOT_IN_PRESETS: &[&str] = &["bypass", "reference", "quality", "key_mode", "tone_level", "receive_key"];

pub static FACTORY: &[FactoryPreset] = &[
    FactoryPreset { folder: "", name: "Default", description: "Moderate correction: Speed 15 ms, Note Transition 120 ms, vibrato kept", values: &[] },
    FactoryPreset {
        folder: "Natural",
        name: "Natural Vocal",
        description: "Pulls notes in while keeping glides and vibrato",
        values: &[("speed", F(25.0)), ("transition", F(140.0)), ("vibrato", B(true)), ("vib_depth", F(100.0))],
    },
    FactoryPreset {
        folder: "Natural",
        name: "Gentle Touch",
        description: "Light correction for a good singer: slow, partial, tolerant of small moves",
        values: &[("speed", F(60.0)), ("transition", F(220.0)), ("amount", F(80.0)), ("tol_cents", F(10.0))],
    },
    FactoryPreset {
        folder: "Natural",
        name: "Transparent Polish",
        description: "Only the worst notes are noticeably moved",
        values: &[("speed", F(110.0)), ("transition", F(260.0)), ("amount", F(60.0)), ("tol_cents", F(15.0)), ("tol_time", F(60.0))],
    },
    FactoryPreset {
        folder: "Natural",
        name: "Ballad",
        description: "Long notes settle in tune; slides and scoops pass through",
        values: &[("speed", F(40.0)), ("transition", F(320.0)), ("tol_time", F(80.0))],
    },
    FactoryPreset {
        folder: "Natural",
        name: "Tight Pop",
        description: "Firm, modern correction that still sounds sung",
        values: &[("speed", F(8.0)), ("transition", F(60.0)), ("vibrato", B(true)), ("vib_depth", F(90.0))],
    },
    FactoryPreset {
        folder: "Live",
        name: "Live Vocal",
        description: "Steady correction for the stage that ignores brief slips",
        values: &[("speed", F(15.0)), ("transition", F(100.0)), ("tol_cents", F(10.0)), ("tol_time", F(50.0))],
    },
    FactoryPreset {
        folder: "Live",
        name: "Unsteady Singer",
        description: "Wide tolerance so wavering notes don't jump between targets",
        values: &[("speed", F(20.0)), ("transition", F(150.0)), ("tol_cents", F(25.0)), ("tol_time", F(120.0))],
    },
    FactoryPreset {
        folder: "Live",
        name: "Backing Vocals",
        description: "Tight and even, for parts that sit behind the lead",
        values: &[("speed", F(6.0)), ("transition", F(50.0)), ("vib_depth", F(60.0))],
    },
    FactoryPreset {
        folder: "Effect",
        name: "Hard Tune",
        description: "The quantized effect: instant correction, note to note jumps",
        values: &[("speed", F(0.1)), ("transition", F(0.1)), ("link", B(true)), ("vibrato", B(false))],
    },
    FactoryPreset {
        folder: "Effect",
        name: "Hard Tune, Wide Vibrato",
        description: "Quantized, for a voice with a wide vibrato (vibrato on, depth flattened)",
        values: &[("speed", F(0.1)), ("transition", F(0.1)), ("link", B(true)), ("vibrato", B(true)), ("vib_depth", F(0.0))],
    },
    FactoryPreset {
        folder: "Effect",
        name: "Robot",
        description: "Hard tuning without formant correction",
        values: &[("speed", F(0.1)), ("transition", F(0.1)), ("vibrato", B(false)), ("formant", B(false))],
    },
    FactoryPreset {
        folder: "Effect",
        name: "Stepped Glides",
        description: "Notes snap in, but the moves between them glide a little",
        values: &[("speed", F(0.1)), ("transition", F(35.0)), ("vibrato", B(false))],
    },
    FactoryPreset {
        folder: "Effect",
        name: "Big Vibrato",
        description: "Correction with the singer's vibrato exaggerated",
        values: &[("speed", F(10.0)), ("transition", F(90.0)), ("vibrato", B(true)), ("vib_depth", F(170.0))],
    },
    FactoryPreset {
        folder: "Instrument",
        name: "Solo Instrument",
        description: "Quick note changes for a lead instrument",
        values: &[("speed", F(30.0)), ("transition", F(40.0)), ("vibrato", B(true))],
    },
    FactoryPreset {
        folder: "Instrument",
        name: "Fretless Bass",
        description: "Settles sustained notes, leaves slides alone",
        values: &[("speed", F(70.0)), ("transition", F(260.0)), ("formant", B(false)), ("tol_cents", F(20.0))],
    },
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn factory_presets_are_valid() {
        let params = crate::params::BPitchRTParams::default();
        craft_gui::presets::validate_factory(&params, FACTORY).unwrap();
    }

    #[test]
    fn presets_leave_the_setup_alone() {
        for p in FACTORY {
            assert!(p.values.iter().all(|(id, _)| !NOT_IN_PRESETS.contains(id)), "{}", p.name);
        }
    }
}
