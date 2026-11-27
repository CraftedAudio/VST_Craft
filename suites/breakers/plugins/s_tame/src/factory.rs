//! Factory presets for S-Tame. Parameters that aren't listed load at their defaults (every
//! threshold at 0, so nothing is attenuated; frequencies centered; gains at 0 dB).
//!
//! Thresholds assume a vocal peaking around -10 to -6 dBFS; use the input gain (or the
//! thresholds) for quieter or hotter tracks.

use craft_gui::presets::{FactoryPreset, Val::*};
use craft_gui::suite::PluginId;

pub const PLUGIN: PluginId = PluginId::new(&breakers_kit::SUITE, "S-Tame");

/// Monitoring states that presets never store or change.
pub const NOT_IN_PRESETS: &[&str] = &["bypass", "boxy_listen", "harsh_listen", "ess_listen"];

pub static FACTORY: &[FactoryPreset] = &[
    // Starting points
    FactoryPreset { folder: "Starting Points", name: "Gentle Polish", description: "A light touch on all three bands: smooths a good vocal without changing its character", values: &[
        ("boxy_thresh", F(35.0)), ("harsh_thresh", F(35.0)), ("ess_thresh", F(45.0)), ("ess_freq", F(45.0))] },
    FactoryPreset { folder: "Starting Points", name: "Full Smooth", description: "All three bands working: a finished, comfortable vocal ready to push forward in the mix", values: &[
        ("boxy_thresh", F(55.0)), ("boxy_freq", F(40.0)), ("harsh_thresh", F(55.0)), ("harsh_freq", F(55.0)), ("ess_thresh", F(60.0)), ("ess_freq", F(45.0))] },
    // Single band
    FactoryPreset { folder: "Single Band", name: "De-Ess Only", description: "Just the sibilance, around 7 kHz", values: &[
        ("ess_thresh", F(60.0)), ("ess_freq", F(45.0))] },
    FactoryPreset { folder: "Single Band", name: "De-Box Only", description: "Just the cardboard: the 400-500 Hz build-up of a small room or a close mic", values: &[
        ("boxy_thresh", F(60.0)), ("boxy_freq", F(50.0))] },
    FactoryPreset { folder: "Single Band", name: "De-Harsh Only", description: "Just the edge: piercing notes around 2 kHz", values: &[
        ("harsh_thresh", F(60.0)), ("harsh_freq", F(55.0))] },
    // Voices
    FactoryPreset { folder: "Voices", name: "Female Pop Lead", description: "Higher harshness and sibilance, less box: a bright voice kept sweet", values: &[
        ("boxy_thresh", F(30.0)), ("boxy_freq", F(60.0)), ("harsh_thresh", F(55.0)), ("harsh_freq", F(75.0)), ("ess_thresh", F(60.0)), ("ess_freq", F(60.0))] },
    FactoryPreset { folder: "Voices", name: "Male Lead", description: "Lower box and harshness, sibilance around 5-6 kHz", values: &[
        ("boxy_thresh", F(50.0)), ("boxy_freq", F(30.0)), ("harsh_thresh", F(45.0)), ("harsh_freq", F(35.0)), ("ess_thresh", F(55.0)), ("ess_freq", F(30.0))] },
    FactoryPreset { folder: "Voices", name: "Rap Vocal", description: "Firm control of box and esses for a dense, upfront rap", values: &[
        ("boxy_thresh", F(55.0)), ("boxy_freq", F(35.0)), ("harsh_thresh", F(40.0)), ("ess_thresh", F(65.0)), ("ess_freq", F(40.0))] },
    FactoryPreset { folder: "Voices", name: "Belted Chorus", description: "Loud, strained notes: the harshness band does most of the work", values: &[
        ("boxy_thresh", F(35.0)), ("harsh_thresh", F(70.0)), ("harsh_freq", F(50.0)), ("ess_thresh", F(50.0))] },
    FactoryPreset { folder: "Voices", name: "Backing Stack", description: "Heavier on every band so the stack sits soft behind the lead", values: &[
        ("boxy_thresh", F(65.0)), ("harsh_thresh", F(65.0)), ("ess_thresh", F(75.0)), ("ess_freq", F(50.0))] },
    // Speech
    FactoryPreset { folder: "Speech", name: "Podcast Voice", description: "Takes the room box and hard esses out of a spoken voice", values: &[
        ("boxy_thresh", F(55.0)), ("boxy_freq", F(45.0)), ("harsh_thresh", F(35.0)), ("ess_thresh", F(55.0)), ("ess_freq", F(35.0))] },
    FactoryPreset { folder: "Speech", name: "Voice-Over", description: "Smooth and even for long reads", values: &[
        ("boxy_thresh", F(45.0)), ("harsh_thresh", F(45.0)), ("ess_thresh", F(50.0)), ("ess_freq", F(40.0))] },
    // Repair
    FactoryPreset { folder: "Repair", name: "Cheap Mic Rescue", description: "A budget condenser's honk and fizz: strong de-boxing and de-harshing", values: &[
        ("boxy_thresh", F(70.0)), ("boxy_freq", F(55.0)), ("harsh_thresh", F(70.0)), ("harsh_freq", F(65.0)), ("ess_thresh", F(55.0))] },
    FactoryPreset { folder: "Repair", name: "Lisp Fix", description: "Heavy, wide de-essing for very sharp sibilance", values: &[
        ("ess_thresh", F(85.0)), ("ess_freq", F(40.0))] },
    FactoryPreset { folder: "Repair", name: "Bright Sibilance", description: "Very high, airy esses around 10 kHz", values: &[
        ("ess_thresh", F(65.0)), ("ess_freq", F(85.0))] },
    // Instruments
    FactoryPreset { folder: "Instruments", name: "Acoustic Guitar", description: "Tames body boom and pick harshness on a close-miked acoustic", values: &[
        ("boxy_thresh", F(50.0)), ("boxy_freq", F(20.0)), ("harsh_thresh", F(40.0)), ("harsh_freq", F(45.0)), ("ess_thresh", F(30.0)), ("ess_freq", F(55.0))] },
    FactoryPreset { folder: "Instruments", name: "Bright Cymbals", description: "Softens harsh overheads and cymbal fizz", values: &[
        ("harsh_thresh", F(45.0)), ("harsh_freq", F(80.0)), ("ess_thresh", F(55.0)), ("ess_freq", F(70.0))] },
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn factory_presets_are_valid() {
        let params = crate::params::STameParams::default();
        craft_gui::presets::validate_factory(&params, FACTORY).unwrap();
    }
}
