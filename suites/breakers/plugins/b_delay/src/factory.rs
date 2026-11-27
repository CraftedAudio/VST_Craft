//! Factory presets for B-Delay. Parameters that aren't listed load at their defaults.
//!
//! The settings follow common published starting points: slapback at 80-140 ms, doubling at
//! 20-40 ms, dotted eighths for rhythmic guitar echoes, dark and filtered repeats so echoes sit
//! behind the source, short modulated delays for chorus and flanging.

use craft_gui::presets::{FactoryPreset, Val::*};
use craft_gui::suite::PluginId;

pub const PLUGIN: PluginId = PluginId::new(&breakers_kit::SUITE, "B-Delay");

/// Monitoring states that presets never store or change.
pub const NOT_IN_PRESETS: &[&str] = &["bypass"];

// Note value indices (see `params::NOTES`)
const N16: f32 = 6.0;
const N8T: f32 = 7.0;
const N8: f32 = 9.0;
const N8D: f32 = 11.0;
const N4: f32 = 12.0;
const N4D: f32 = 14.0;
const N2: f32 = 15.0;

pub static FACTORY: &[FactoryPreset] = &[
    // Slapback and doubling
    FactoryPreset {
        folder: "Slapback",
        name: "Classic Slapback",
        description: "A single 110 ms repeat for vocals and guitars",
        values: &[("sync", E("MS")), ("time_ms", F(110.0)), ("feedback", F(5.0)), ("mix", F(30.0)), ("lp", F(6000.0)), ("analog", E("2"))],
    },
    FactoryPreset {
        folder: "Slapback",
        name: "Rockabilly Slap",
        description: "Darker, slightly longer slap with a second faint repeat",
        values: &[("sync", E("MS")), ("time_ms", F(130.0)), ("feedback", F(12.0)), ("mix", F(35.0)), ("hp", F(150.0)), ("lp", F(4500.0)), ("analog", E("3"))],
    },
    FactoryPreset {
        folder: "Slapback",
        name: "Tight Double",
        description: "28 ms with a little movement: a quick double-tracking effect",
        values: &[("sync", E("MS")), ("time_ms", F(28.0)), ("feedback", F(0.0)), ("mix", F(35.0)), ("depth", F(8.0)), ("rate_hz", F(0.6))],
    },
    FactoryPreset {
        folder: "Slapback",
        name: "Snare Slap",
        description: "Short bright slap to make a snare bigger",
        values: &[("sync", E("MS")), ("time_ms", F(75.0)), ("feedback", F(0.0)), ("mix", F(25.0)), ("hp", F(300.0)), ("lp", F(7000.0))],
    },
    // Tempo synced
    FactoryPreset {
        folder: "Rhythmic",
        name: "Quarter Note Echo",
        description: "Classic quarter note repeats, filtered to sit behind the source",
        values: &[("sync", E("Host")), ("time_note", F(N4)), ("feedback", F(35.0)), ("mix", F(25.0)), ("hp", F(120.0)), ("lp", F(8000.0))],
    },
    FactoryPreset {
        folder: "Rhythmic",
        name: "Dotted Eighth Guitar",
        description: "The rhythmic dotted eighth echo for picked guitar parts",
        values: &[("sync", E("Host")), ("time_note", F(N8D)), ("feedback", F(45.0)), ("mix", F(35.0)), ("hp", F(200.0)), ("lp", F(7000.0))],
    },
    FactoryPreset {
        folder: "Rhythmic",
        name: "Eighth Note Trail",
        description: "Subtle eighth note repeats that fill gaps",
        values: &[("sync", E("Host")), ("time_note", F(N8)), ("feedback", F(30.0)), ("mix", F(22.0)), ("lp", F(6500.0))],
    },
    FactoryPreset {
        folder: "Rhythmic",
        name: "Triplet Bounce",
        description: "Eighth note triplets for a swung feel",
        values: &[("sync", E("Host")), ("time_note", F(N8T)), ("feedback", F(40.0)), ("mix", F(25.0)), ("lp", F(7500.0))],
    },
    FactoryPreset {
        folder: "Rhythmic",
        name: "Half Note Throw",
        description: "Long dark repeats for the ends of phrases",
        values: &[("sync", E("Host")), ("time_note", F(N2)), ("feedback", F(55.0)), ("mix", F(30.0)), ("hp", F(250.0)), ("lp", F(5000.0))],
    },
    FactoryPreset {
        folder: "Rhythmic",
        name: "Vocal Throw (Send)",
        description: "Fully wet quarter notes for an aux send; automate the send for throws",
        values: &[("sync", E("Host")), ("time_note", F(N4)), ("feedback", F(25.0)), ("mix", F(100.0)), ("hp", F(300.0)), ("lp", F(6000.0))],
    },
    // Ping pong
    FactoryPreset {
        folder: "Ping Pong",
        name: "Ping Pong Eighths",
        description: "Eighth notes bouncing left and right",
        values: &[("sync", E("Host")), ("time_note", F(N8)), ("ping_pong", B(true)), ("feedback", F(45.0)), ("mix", F(30.0)), ("lp", F(8000.0))],
    },
    FactoryPreset {
        folder: "Ping Pong",
        name: "Wide Dotted Ping Pong",
        description: "Dotted eighths across the stereo field",
        values: &[("sync", E("Host")), ("time_note", F(N8D)), ("ping_pong", B(true)), ("feedback", F(50.0)), ("mix", F(35.0)), ("hp", F(180.0)), ("lp", F(6500.0))],
    },
    FactoryPreset {
        folder: "Ping Pong",
        name: "Ping Pong Sixteenths",
        description: "Fast bouncing sixteenths for synths and percussion",
        values: &[("sync", E("Host")), ("time_note", F(N16)), ("ping_pong", B(true)), ("feedback", F(35.0)), ("mix", F(20.0))],
    },
    // Tape and vintage
    FactoryPreset {
        folder: "Tape & Vintage",
        name: "Tape Echo",
        description: "Warm repeats with gentle wow and a dark top",
        values: &[("sync", E("MS")), ("time_ms", F(330.0)), ("feedback", F(55.0)), ("mix", F(30.0)), ("depth", F(6.0)), ("rate_hz", F(0.8)), ("hp", F(120.0)), ("lp", F(4200.0)), ("analog", E("3"))],
    },
    FactoryPreset {
        folder: "Tape & Vintage",
        name: "Worn Tape",
        description: "A tired machine: more wobble, more noise, darker repeats",
        values: &[("sync", E("MS")), ("time_ms", F(420.0)), ("feedback", F(65.0)), ("mix", F(32.0)), ("depth", F(12.0)), ("rate_hz", F(1.2)), ("lp", F(3200.0)), ("analog", E("4"))],
    },
    FactoryPreset {
        folder: "Tape & Vintage",
        name: "Early Digital",
        description: "Band-limited repeats of an early digital delay",
        values: &[("sync", E("Host")), ("time_note", F(N4)), ("feedback", F(45.0)), ("mix", F(30.0)), ("lofi", B(true)), ("analog", E("1"))],
    },
    FactoryPreset {
        folder: "Tape & Vintage",
        name: "Telephone Echo",
        description: "Narrow, gritty repeats",
        values: &[("sync", E("Host")), ("time_note", F(N8)), ("feedback", F(40.0)), ("mix", F(35.0)), ("hp", F(700.0)), ("lp", F(2800.0)), ("lofi", B(true))],
    },
    FactoryPreset {
        folder: "Tape & Vintage",
        name: "Dub Build-Up",
        description: "Feedback above 100 %: the repeats grow. Ride the feedback knob",
        values: &[("sync", E("Host")), ("time_note", F(N4D)), ("feedback", F(105.0)), ("mix", F(35.0)), ("hp", F(300.0)), ("lp", F(2500.0)), ("analog", E("3")), ("output", F(-6.0))],
    },
    // Modulation
    FactoryPreset {
        folder: "Modulation",
        name: "Flanger",
        description: "Short delay swept slowly with feedback",
        values: &[("sync", E("MS")), ("time_ms", F(3.0)), ("feedback", F(70.0)), ("depth", F(70.0)), ("rate_hz", F(0.25)), ("mix", F(50.0)), ("analog", E("1"))],
    },
    FactoryPreset {
        folder: "Modulation",
        name: "Jet Flange",
        description: "Very short, deep and slow",
        values: &[("sync", E("MS")), ("time_ms", F(1.5)), ("feedback", F(85.0)), ("depth", F(90.0)), ("rate_hz", F(0.1)), ("mix", F(50.0))],
    },
    FactoryPreset {
        folder: "Modulation",
        name: "Chorus",
        description: "Doubled, gently detuned voice",
        values: &[("sync", E("MS")), ("time_ms", F(18.0)), ("feedback", F(0.0)), ("depth", F(35.0)), ("rate_hz", F(0.9)), ("mix", F(45.0))],
    },
    FactoryPreset {
        folder: "Modulation",
        name: "Vibrato",
        description: "Pitch wobble only (fully wet)",
        values: &[("sync", E("MS")), ("time_ms", F(6.0)), ("feedback", F(0.0)), ("depth", F(40.0)), ("rate_hz", F(5.5)), ("mix", F(100.0))],
    },
    // Creative
    FactoryPreset {
        folder: "Creative",
        name: "Infinite Loop",
        description: "100 % feedback: repeats hold forever",
        values: &[("sync", E("Host")), ("time_note", F(N2)), ("feedback", F(100.0)), ("mix", F(40.0)), ("hp", F(100.0)), ("lp", F(8000.0))],
    },
    FactoryPreset {
        folder: "Creative",
        name: "Metallic Comb",
        description: "A resonant 4 ms comb filter",
        values: &[("sync", E("MS")), ("time_ms", F(4.0)), ("feedback", F(90.0)), ("mix", F(50.0))],
    },
    FactoryPreset {
        folder: "Creative",
        name: "FM Grit",
        description: "Audio-rate modulation of a short delay",
        values: &[("sync", E("MS")), ("time_ms", F(8.0)), ("feedback", F(20.0)), ("depth", F(30.0)), ("rate_hz", F(220.0)), ("mix", F(40.0))],
    },
    FactoryPreset {
        folder: "Creative",
        name: "Band Pass Echo",
        description: "Mid-only dotted eighths that stay out of the way",
        values: &[("sync", E("Host")), ("time_note", F(N8D)), ("feedback", F(50.0)), ("mix", F(35.0)), ("hp", F(500.0)), ("lp", F(2500.0))],
    },
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn factory_presets_are_valid() {
        let params = crate::params::BDelayParams::default();
        craft_gui::presets::validate_factory(&params, FACTORY).unwrap();
    }
}
