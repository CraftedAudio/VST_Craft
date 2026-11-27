//! Factory presets for G-TubeMini. Parameters that aren't listed load at their defaults.
//!
//! Drive isn't level-matched (more drive is louder), so the presets bring Out down as Drive goes
//! up, roughly matching the level at the reference level.

use craft_gui::presets::{FactoryPreset, Val::*};
use craft_gui::suite::PluginId;

pub const PLUGIN: PluginId = PluginId::new(&breakers_kit::SUITE, "G-TubeMini");

/// Monitoring states that presets never store or change.
pub const NOT_IN_PRESETS: &[&str] = &["bypass"];

pub static FACTORY: &[FactoryPreset] = &[
    FactoryPreset { folder: "", name: "A Little Life", description: "A touch of harmonic distortion to wake a track up", values: &[("drive", F(2.0)), ("out", F(-1.5))] },
    FactoryPreset { folder: "", name: "Sit In The Mix", description: "Mild saturation that helps a track settle among the others", values: &[("drive", F(3.5)), ("out", F(-3.0))] },
    FactoryPreset { folder: "", name: "Rich And Fat", description: "Plenty of saturation for a thick, full instrument", values: &[("drive", F(6.5)), ("out", F(-4.5))] },
    FactoryPreset { folder: "", name: "Ragged Amp", description: "Drive all the way up: a raw, distorted tube amp", values: &[("drive", F(10.0)), ("sensitivity", E("High")), ("out", F(-6.0))] },
    FactoryPreset { folder: "Vocals", name: "Vocal Warmth", description: "Gentle even harmonics for a closer vocal", values: &[("drive", F(3.0)), ("sensitivity", E("Soft")), ("out", F(-2.0))] },
    FactoryPreset { folder: "Vocals", name: "Vocal Grit", description: "Audible edge for rock and pop vocals", values: &[("drive", F(6.0)), ("out", F(-4.5))] },
    FactoryPreset { folder: "Drums", name: "Drum Glue", description: "Rounds off the peaks and thickens the shells", values: &[("drive", F(4.5)), ("out", F(-3.5))] },
    FactoryPreset { folder: "Drums", name: "Crunchy Snare", description: "A hot snare that crackles", values: &[("drive", F(8.0)), ("sensitivity", E("High")), ("out", F(-6.0))] },
    FactoryPreset { folder: "Bass", name: "Bass Body", description: "Harmonics that let the bass speak on small speakers", values: &[("drive", F(5.0)), ("out", F(-4.0))] },
    FactoryPreset { folder: "Keys", name: "Keys Bloom", description: "Warmth and bloom for pianos and pads", values: &[("drive", F(4.0)), ("sensitivity", E("Soft")), ("out", F(-2.5))] },
    FactoryPreset { folder: "Mix", name: "Separation (Light)", description: "A light setting: use different amounts on different tracks to separate them", values: &[("drive", F(1.0)), ("sensitivity", E("Soft"))] },
    FactoryPreset { folder: "Mix", name: "Separation (Medium)", description: "A medium setting for the same trick", values: &[("drive", F(2.5)), ("out", F(-2.0))] },
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn factory_presets_are_valid() {
        let params = crate::params::GTubeMiniParams::default();
        craft_gui::presets::validate_factory(&params, FACTORY).unwrap();
    }
}
