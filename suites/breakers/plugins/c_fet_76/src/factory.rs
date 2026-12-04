//! Factory presets for C-FET 76. Parameters that aren't listed load at their defaults.
//!
//! Classic ways to use this kind of FET limiter: drive the Input for the amount of reduction
//! and trim with the Output; fast release and medium attack for vocal attitude, slower attack
//! to let drum transients through, All mode for smashed parallel drums and rooms, Comp Off to
//! use the amplifiers just for color.

use craft_gui::presets::{FactoryPreset, Val::*};
use craft_gui::suite::PluginId;

pub const PLUGIN: PluginId = PluginId::new(&breakers_kit::SUITE, "C-FET 76");

/// Monitoring states that presets never store or change.
pub const NOT_IN_PRESETS: &[&str] = &["bypass", "meter"];

pub static FACTORY: &[FactoryPreset] = &[
    FactoryPreset { folder: "Vocals", name: "Vocal Attitude", description: "Fast release, upfront and edgy", values: &[("input", F(-26.5)), ("output", F(-15.5)), ("attack", F(3.0)), ("release", F(7.0)), ("ratio", E("4:1"))] },
    FactoryPreset { folder: "Vocals", name: "Vocal Smooth", description: "Gentler release for ballads", values: &[("input", F(-30.5)), ("output", F(-13.5)), ("attack", F(3.0)), ("release", F(5.0)), ("ratio", E("4:1"))] },
    FactoryPreset { folder: "Vocals", name: "Rap Vocal", description: "Tight and consistent", values: &[("input", F(-25.0)), ("output", F(-16.5)), ("attack", F(5.0)), ("release", F(6.0)), ("ratio", E("8:1"))] },
    FactoryPreset { folder: "Vocals", name: "Early Revision Vocal", description: "The earlier unit's extra color and grit", values: &[("input", F(-28.0)), ("output", F(-14.5)), ("attack", F(3.0)), ("release", F(6.0)), ("ratio", E("4:1")), ("revision", E("Bluey"))] },
    FactoryPreset { folder: "Drums", name: "Snare Smack", description: "Slow attack lets the crack through, fast release adds body", values: &[("input", F(-22.5)), ("output", F(-19.5)), ("attack", F(1.5)), ("release", F(7.0)), ("ratio", E("8:1"))] },
    FactoryPreset { folder: "Drums", name: "Kick Punch", description: "Shapes the kick's attack and thump", values: &[("input", F(-26.5)), ("output", F(-16.0)), ("attack", F(2.0)), ("release", F(6.0)), ("ratio", E("4:1"))] },
    FactoryPreset { folder: "Drums", name: "Room Nuke", description: "All buttons in: explosive room mics", values: &[("input", F(-14.0)), ("output", F(-19.5)), ("attack", F(6.0)), ("release", F(7.0)), ("ratio", E("All"))] },
    FactoryPreset { folder: "Drums", name: "Parallel Smash", description: "All mode for blending under the dry kit", values: &[("input", F(-12.0)), ("output", F(-19.5)), ("attack", F(7.0)), ("release", F(7.0)), ("ratio", E("All"))] },
    FactoryPreset { folder: "Drums", name: "Overheads Tame", description: "Catches cymbal peaks without dulling them", values: &[("input", F(-28.0)), ("output", F(-16.5)), ("attack", F(5.0)), ("release", F(5.0)), ("ratio", E("12:1"))] },
    FactoryPreset { folder: "Bass", name: "Bass Grip", description: "Even, solid bass", values: &[("input", F(-27.0)), ("output", F(-16.5)), ("attack", F(3.0)), ("release", F(5.0)), ("ratio", E("4:1"))] },
    FactoryPreset { folder: "Bass", name: "Bass Limit", description: "No peak gets out", values: &[("input", F(-21.0)), ("output", F(-22.0)), ("attack", F(4.0)), ("release", F(6.0)), ("ratio", E("20:1"))] },
    FactoryPreset { folder: "Guitars", name: "Guitar Bite", description: "Adds snap to rhythm guitars", values: &[("input", F(-26.5)), ("output", F(-17.5)), ("attack", F(4.0)), ("release", F(6.0)), ("ratio", E("8:1"))] },
    FactoryPreset { folder: "Guitars", name: "Acoustic Peak Catch", description: "Controls strum peaks only", values: &[("input", F(-28.5)), ("output", F(-16.5)), ("attack", F(6.0)), ("release", F(4.0)), ("ratio", E("12:1"))] },
    FactoryPreset { folder: "Keys", name: "Piano Control", description: "Gentle peak control", values: &[("input", F(-33.0)), ("output", F(-12.5)), ("attack", F(4.0)), ("release", F(4.0)), ("ratio", E("4:1"))] },
    FactoryPreset { folder: "Special", name: "Brickwall 20", description: "Fast 20:1 peak limiting", values: &[("input", F(-20.0)), ("output", F(-20.0)), ("attack", F(7.0)), ("release", F(5.0)), ("ratio", E("20:1"))] },
    FactoryPreset { folder: "Special", name: "Amp Color Only", description: "Comp Off: just the amplifiers' color, driven", values: &[("input", F(-20.0)), ("output", F(-28.0)), ("comp_off", B(true))] },
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn factory_presets_are_valid() {
        let params = crate::params::CFET76Params::default();
        craft_gui::presets::validate_factory(&params, FACTORY).unwrap();
    }
}
