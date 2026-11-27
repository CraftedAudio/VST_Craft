//! Factory presets for B-Pitch. Parameters that aren't listed load at their defaults.
//!
//! B-Pitch's corrections belong to the notes in the document, so presets only hold the global
//! settings; the correction styles for notes are in the Correction section's Styles menu
//! ([`STYLES`]).

use craft_gui::presets::{FactoryPreset, Val::*};
use craft_gui::suite::PluginId;
use craft_tune::segment::{NoteParams, SegParams, SynthShape};

pub const PLUGIN: PluginId = PluginId::new(&breakers_kit::SUITE, "B-Pitch");

/// Setup and monitoring states that presets never store or change.
pub const NOT_IN_PRESETS: &[&str] = &["bypass", "reference", "receive_key", "receive_midi"];

pub static FACTORY: &[FactoryPreset] = &[
    FactoryPreset { folder: "", name: "Default", description: "Formant corrected, no global shift", values: &[] },
    FactoryPreset { folder: "", name: "Non-Corrected Formants", description: "Shifts like a tape speed change (for effects)", values: &[("formant", B(false))] },
    FactoryPreset { folder: "Transpose", name: "Down a Whole Step", description: "Everything scanned two semitones lower", values: &[("shift", F(-2.0))] },
    FactoryPreset { folder: "Transpose", name: "Up a Whole Step", description: "Everything scanned two semitones higher", values: &[("shift", F(2.0))] },
    FactoryPreset { folder: "Transpose", name: "Octave Down", description: "Everything scanned an octave lower", values: &[("shift", F(-12.0))] },
];

/// A correction style for the selected notes.
pub struct Style {
    pub name: &'static str,
    pub description: &'static str,
    pub params: NoteParams,
    pub seg: Option<SegParams>,
}

const fn np(speed_ms: f32, transition_ms: f32, ratio: f32) -> NoteParams {
    NoteParams {
        speed_ms,
        transition_ms,
        ratio,
        natural_on: false,
        natural_amount: 1.0,
        natural_attack_ms: 0.0,
        synth_on: false,
        synth_shape: SynthShape::Sine,
        synth_predelay_ms: 0.0,
        synth_rate_hz: 5.0,
        synth_depth_cents: 0.0,
        synth_attack_ms: 0.0,
    }
}

pub static STYLES: &[Style] = &[
    Style { name: "Default", description: "The initial correction: Speed 15 ms, Note Transition 120 ms, Ratio 100 %", params: np(15.0, 120.0, 1.0), seg: None },
    Style { name: "Natural", description: "Notes settle in tune; glides and drift come through", params: np(45.0, 200.0, 1.0), seg: None },
    Style { name: "Gentle", description: "Partial, slow correction for a good take", params: np(80.0, 260.0, 0.7), seg: None },
    Style { name: "Tight", description: "Firm modern correction", params: np(5.0, 70.0, 1.0), seg: None },
    Style { name: "Hard Tune", description: "Instant correction and note-to-note jumps", params: np(0.1, 0.1, 1.0), seg: None },
    Style { name: "Vibrato Singer", description: "Vibrato segmentation on and the natural vibrato kept", params: NoteParams { natural_on: true, natural_amount: 1.0, ..np(15.0, 120.0, 1.0) }, seg: Some(SegParams { tolerance_ms: 60.0, vibrato: true }) },
    Style {
        name: "Synthetic Vibrato",
        description: "A steady sine vibrato a moment into each note",
        params: NoteParams { synth_on: true, synth_predelay_ms: 250.0, synth_rate_hz: 5.5, synth_depth_cents: 50.0, synth_attack_ms: 300.0, ..np(5.0, 80.0, 1.0) },
        seg: None,
    },
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn factory_presets_are_valid() {
        let params = crate::params::BPitchParams::default();
        craft_gui::presets::validate_factory(&params, FACTORY).unwrap();
    }

    #[test]
    fn the_default_style_is_the_initial_correction() {
        assert_eq!(STYLES[0].params, NoteParams::default());
    }
}
