//! Factory presets for B-Comp. Parameters that aren't listed load at their defaults.
//!
//! The settings follow common published starting points: 3-4:1 with medium attack for vocal
//! leveling, slower attacks so kick and snare transients survive, 2:1 with slow attack for bus
//! glue, heavy ratios blended in for parallel ("New York") compression, tempo-locked releases
//! for pumping. Set the threshold to your material first.

use craft_gui::presets::{FactoryPreset, Val::*};
use craft_gui::suite::PluginId;

pub const PLUGIN: PluginId = PluginId::new(&breakers_kit::SUITE, "B-Comp");

/// Monitoring states that presets never store or change.
pub const NOT_IN_PRESETS: &[&str] = &["bypass"];

// Note value indices (see `craft_dsp::tempo::NOTES`)
const N16: f32 = 6.0;
const N8: f32 = 9.0;
const N4: f32 = 12.0;

pub static FACTORY: &[FactoryPreset] = &[
    // Vocals
    FactoryPreset {
        folder: "Vocals",
        name: "Vocal Leveler",
        description: "Even, transparent vocal control",
        values: &[("threshold", F(-20.0)), ("ratio", F(3.0)), ("attack", F(10.0)), ("release", F(120.0)), ("punch", F(0.0)), ("analog", E("2"))],
    },
    FactoryPreset {
        folder: "Vocals",
        name: "Pop Vocal Upfront",
        description: "Firm 4:1 control that keeps the voice on top of a dense mix",
        values: &[("threshold", F(-24.0)), ("ratio", F(4.0)), ("attack", F(5.0)), ("release", F(80.0)), ("punch", F(2.0)), ("analog", E("2"))],
    },
    FactoryPreset {
        folder: "Vocals",
        name: "Rap Vocal",
        description: "Fast and assertive, consonants still bite",
        values: &[("threshold", F(-22.0)), ("ratio", F(5.0)), ("attack", F(3.0)), ("release", F(60.0)), ("punch", F(4.0)), ("analog", E("3"))],
    },
    FactoryPreset {
        folder: "Vocals",
        name: "Gentle Vocal",
        description: "Light 2:1 smoothing for ballads and acoustic sets",
        values: &[("threshold", F(-14.0)), ("ratio", F(2.0)), ("attack", F(20.0)), ("release", F(200.0)), ("punch", F(0.0)), ("analog", E("1"))],
    },
    // Drums
    FactoryPreset {
        folder: "Drums",
        name: "Kick Punch",
        description: "Slow attack and Punch keep the beater's click",
        values: &[("threshold", F(-18.0)), ("ratio", F(4.0)), ("attack", F(20.0)), ("release", F(80.0)), ("punch", F(10.0)), ("analog", E("3"))],
    },
    FactoryPreset {
        folder: "Drums",
        name: "Snare Crack",
        description: "Fattens the body while the crack comes through",
        values: &[("threshold", F(-20.0)), ("ratio", F(5.0)), ("attack", F(15.0)), ("release", F(60.0)), ("punch", F(12.0)), ("analog", E("3"))],
    },
    FactoryPreset {
        folder: "Drums",
        name: "Drum Bus Glue",
        description: "2:1, slow attack, release locked to eighth notes",
        values: &[("threshold", F(-16.0)), ("ratio", F(2.0)), ("attack", F(30.0)), ("sync", E("Host")), ("release_note", F(N8)), ("analog", E("3"))],
    },
    FactoryPreset {
        folder: "Drums",
        name: "Parallel Smash",
        description: "Heavy compression blended under the dry kit (New York style)",
        values: &[("threshold", F(-36.0)), ("ratio", F(20.0)), ("attack", F(0.5)), ("release", F(50.0)), ("punch", F(0.0)), ("mix", F(40.0)), ("analog", E("4"))],
    },
    FactoryPreset {
        folder: "Drums",
        name: "Room Crush",
        description: "Brings room mics up and makes them explode",
        values: &[("threshold", F(-40.0)), ("ratio", F(30.0)), ("attack", F(0.5)), ("release", F(120.0)), ("mix", F(50.0)), ("analog", E("4"))],
    },
    FactoryPreset {
        folder: "Drums",
        name: "Pumping Drums",
        description: "Fast attack with an eighth-note release that breathes in time",
        values: &[("threshold", F(-30.0)), ("ratio", F(10.0)), ("attack", F(2.0)), ("sync", E("Host")), ("release_note", F(N8)), ("punch", F(0.0)), ("analog", E("3"))],
    },
    // Bass
    FactoryPreset {
        folder: "Bass",
        name: "Bass Even",
        description: "Steady notes and a solid low end",
        values: &[("threshold", F(-22.0)), ("ratio", F(4.0)), ("attack", F(15.0)), ("release", F(150.0)), ("analog", E("2"))],
    },
    FactoryPreset {
        folder: "Bass",
        name: "Fat Parallel Bass",
        description: "Saturated compression blended for weight",
        values: &[("threshold", F(-30.0)), ("ratio", F(8.0)), ("attack", F(3.0)), ("release", F(100.0)), ("mix", F(50.0)), ("analog", E("4"))],
    },
    // Instruments
    FactoryPreset {
        folder: "Instruments",
        name: "Acoustic Guitar",
        description: "Smooths strumming without killing the pick",
        values: &[("threshold", F(-18.0)), ("ratio", F(3.0)), ("attack", F(10.0)), ("release", F(120.0)), ("punch", F(4.0)), ("analog", E("1"))],
    },
    FactoryPreset {
        folder: "Instruments",
        name: "Guitar Sustain",
        description: "Long sustain for clean electric leads",
        values: &[("threshold", F(-28.0)), ("ratio", F(6.0)), ("attack", F(5.0)), ("release", F(250.0)), ("analog", E("2"))],
    },
    FactoryPreset {
        folder: "Instruments",
        name: "Piano Gentle",
        description: "Light control that keeps the dynamics musical",
        values: &[("threshold", F(-16.0)), ("ratio", F(2.0)), ("attack", F(25.0)), ("release", F(200.0)), ("analog", E("1"))],
    },
    FactoryPreset {
        folder: "Instruments",
        name: "Synth Bass Lock",
        description: "Pins a synth bass to a constant level",
        values: &[("threshold", F(-26.0)), ("ratio", F(8.0)), ("attack", F(1.0)), ("release", F(60.0)), ("analog", E("3"))],
    },
    // Bus and mastering
    FactoryPreset {
        folder: "Bus & Master",
        name: "Mix Bus Glue",
        description: "2:1, 30 ms attack, a dB or two of reduction",
        values: &[("threshold", F(-12.0)), ("ratio", F(2.0)), ("attack", F(30.0)), ("release", F(300.0)), ("punch", F(2.0)), ("analog", E("2"))],
    },
    FactoryPreset {
        folder: "Bus & Master",
        name: "Mastering Touch",
        description: "Very gentle 1.5:1 with the limiter catching peaks",
        values: &[("threshold", F(-8.0)), ("ratio", F(1.5)), ("attack", F(30.0)), ("release", F(200.0)), ("limiter", B(true)), ("analog", E("1"))],
    },
    FactoryPreset {
        folder: "Bus & Master",
        name: "Master Loud",
        description: "More density and level, limited at the ceiling",
        values: &[("threshold", F(-14.0)), ("ratio", F(3.0)), ("attack", F(10.0)), ("release", F(80.0)), ("limiter", B(true)), ("output", F(4.0)), ("analog", E("2"))],
    },
    FactoryPreset {
        folder: "Bus & Master",
        name: "Vocal Bus Smooth",
        description: "Glues stacked vocals and backing parts",
        values: &[("threshold", F(-18.0)), ("ratio", F(2.5)), ("attack", F(15.0)), ("release", F(150.0)), ("analog", E("2"))],
    },
    // Creative
    FactoryPreset {
        folder: "Creative",
        name: "Quarter Note Pump",
        description: "Rhythmic pumping locked to quarter notes",
        values: &[("threshold", F(-34.0)), ("ratio", F(12.0)), ("attack", F(1.0)), ("sync", E("Host")), ("release_note", F(N4)), ("punch", F(0.0))],
    },
    FactoryPreset {
        folder: "Creative",
        name: "Transient Shaper",
        description: "Heavy compression with full Punch: more attack, less sustain",
        values: &[("threshold", F(-30.0)), ("ratio", F(10.0)), ("attack", F(0.5)), ("release", F(40.0)), ("punch", F(30.0))],
    },
    FactoryPreset {
        folder: "Creative",
        name: "Lo-Fi Squash",
        description: "Everything flattened and driven",
        values: &[("threshold", F(-40.0)), ("ratio", F(50.0)), ("attack", F(0.5)), ("sync", E("Host")), ("release_note", F(N16)), ("analog", E("4")), ("output", F(-6.0))],
    },
    FactoryPreset {
        folder: "Creative",
        name: "Brickwall Level",
        description: "Fast, high ratio and the limiter: nothing gets past",
        values: &[("threshold", F(-6.0)), ("ratio", F(50.0)), ("attack", F(0.5)), ("release", F(50.0)), ("limiter", B(true))],
    },
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn factory_presets_are_valid() {
        let params = crate::params::BCompParams::default();
        craft_gui::presets::validate_factory(&params, FACTORY).unwrap();
    }
}
