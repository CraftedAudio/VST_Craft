//! Factory presets for Shush. Parameters that aren't listed load at their defaults.

use craft_gui::presets::{FactoryPreset, Val::*};
use craft_gui::suite::PluginId;

pub const PLUGIN: PluginId = PluginId::new(&fantastic_kit::SUITE, "Shush");

/// Monitoring states that presets never store or change.
pub const NOT_IN_PRESETS: &[&str] = &["bypass", "audition_trig", "audition_sc"];

pub static FACTORY: &[FactoryPreset] = &[
    FactoryPreset {
        folder: "Vocals",
        name: "Female Vocal",
        description: "Single Vocal detection for higher sibilance around 7-12 kHz",
        values: &[("thresh", F(-32.0)), ("range", F(6.0)), ("hp", F(7000.0)), ("lookahead", F(8.0))],
    },
    FactoryPreset {
        folder: "Vocals",
        name: "Male Vocal",
        description: "Single Vocal detection for sibilance around 5-9 kHz",
        values: &[("thresh", F(-32.0)), ("range", F(6.0)), ("hp", F(4800.0)), ("lp", F(11000.0)), ("lookahead", F(8.0))],
    },
    FactoryPreset {
        folder: "Vocals",
        name: "Even Sibilance",
        description: "Threshold at -inf: every sibilant is reduced by about the same amount",
        values: &[("thresh", F(-80.0)), ("range", F(5.0)), ("hp", F(6000.0)), ("lookahead", F(10.0))],
    },
    FactoryPreset {
        folder: "Vocals",
        name: "Gentle Split Band",
        description: "Only the highs dip on sibilance; body and presence stay intact",
        values: &[("thresh", F(-30.0)), ("range", F(4.0)), ("hp", F(6500.0)), ("processing", E("Split Band"))],
    },
    FactoryPreset {
        folder: "Vocals",
        name: "Harsh Vocal Rescue",
        description: "Deep reduction for very sibilant recordings",
        values: &[("thresh", F(-40.0)), ("range", F(12.0)), ("hp", F(5000.0)), ("lookahead", F(10.0))],
    },
    FactoryPreset {
        folder: "Mixing",
        name: "Backing Vocals (Side)",
        description: "De-esses only the stereo content, leaving a centered lead vocal untouched",
        values: &[("mode", E("Allround")), ("thresh", F(-34.0)), ("range", F(6.0)), ("link", F(200.0)), ("link_side", B(true)), ("processing", E("Split Band"))],
    },
    FactoryPreset {
        folder: "Mixing",
        name: "Cymbal Tamer",
        description: "Allround split band limiting of harsh cymbals and hi-hats",
        values: &[("mode", E("Allround")), ("thresh", F(-28.0)), ("range", F(6.0)), ("hp", F(8000.0)), ("processing", E("Split Band"))],
    },
    FactoryPreset {
        folder: "Mastering",
        name: "High Frequency Limiter",
        description: "Limits high frequency transients; follow with a high shelf boost to brighten",
        values: &[("mode", E("Allround")), ("thresh", F(-24.0)), ("range", F(4.0)), ("hp", F(9000.0)), ("processing", E("Split Band")), ("oversampling", E("2x"))],
    },
    FactoryPreset {
        folder: "Mastering",
        name: "Mid-Only De-Ess",
        description: "Processes only the mid signal, where the lead vocal usually sits",
        values: &[("thresh", F(-34.0)), ("range", F(4.0)), ("link", F(200.0)), ("processing", E("Split Band"))],
    },
    // Voice types: sibilance sits around 4-6.5 kHz for low voices, 5-7.5 kHz for tenors and
    // 6-9 kHz for higher voices (published de-essing guides; sweep with Audition Side Chain)
    FactoryPreset {
        folder: "Vocals",
        name: "Bass and Baritone Vocal",
        description: "Low male voice: trigger range 4.5-9 kHz",
        values: &[("thresh", F(-32.0)), ("range", F(6.0)), ("hp", F(4500.0)), ("lp", F(9000.0)), ("lookahead", F(8.0))],
    },
    FactoryPreset {
        folder: "Vocals",
        name: "Tenor Vocal",
        description: "Higher male voice: trigger range 5.5-10 kHz",
        values: &[("thresh", F(-32.0)), ("range", F(6.0)), ("hp", F(5500.0)), ("lp", F(10000.0)), ("lookahead", F(8.0))],
    },
    FactoryPreset {
        folder: "Vocals",
        name: "Alto Vocal",
        description: "Lower female voice: trigger range from 6 kHz",
        values: &[("thresh", F(-32.0)), ("range", F(6.0)), ("hp", F(6000.0)), ("lp", F(12000.0)), ("lookahead", F(8.0))],
    },
    FactoryPreset {
        folder: "Vocals",
        name: "Soprano Vocal",
        description: "High female voice: trigger range 7-14 kHz",
        values: &[("thresh", F(-32.0)), ("range", F(6.0)), ("hp", F(7000.0)), ("lp", F(14000.0)), ("lookahead", F(8.0))],
    },
    FactoryPreset {
        folder: "Vocals",
        name: "Rap Vocal Bright",
        description: "Fast, forward vocals with lots of top end: firmer and earlier",
        values: &[("thresh", F(-30.0)), ("range", F(8.0)), ("hp", F(6000.0)), ("lookahead", F(5.0))],
    },
    FactoryPreset {
        folder: "Vocals",
        name: "Breathy Close-Mic Vocal",
        description: "Intimate, close-miked vocals: gentle split band so the air stays",
        values: &[("thresh", F(-36.0)), ("range", F(4.0)), ("hp", F(6500.0)), ("processing", E("Split Band")), ("lookahead", F(10.0))],
    },
    FactoryPreset {
        folder: "Speech",
        name: "Podcast Speech",
        description: "Spoken word: smooth split band de-essing",
        values: &[("thresh", F(-32.0)), ("range", F(6.0)), ("hp", F(5000.0)), ("lp", F(10000.0)), ("processing", E("Split Band")), ("lookahead", F(8.0))],
    },
    FactoryPreset {
        folder: "Speech",
        name: "Voice-Over Broadcast",
        description: "Consistent, even reduction for announcers (threshold at -inf)",
        values: &[("thresh", F(-80.0)), ("range", F(4.0)), ("hp", F(5500.0)), ("lookahead", F(10.0))],
    },
    FactoryPreset {
        folder: "Instruments",
        name: "Hi-Hat Harshness",
        description: "Softens spitty hi-hats above 7 kHz",
        values: &[("mode", E("Allround")), ("thresh", F(-30.0)), ("range", F(5.0)), ("hp", F(7000.0)), ("processing", E("Split Band"))],
    },
    FactoryPreset {
        folder: "Instruments",
        name: "Overheads Cymbal Wash",
        description: "Tames crash build-up on overheads",
        values: &[("mode", E("Allround")), ("thresh", F(-30.0)), ("range", F(4.0)), ("hp", F(6000.0)), ("processing", E("Split Band"))],
    },
    FactoryPreset {
        folder: "Instruments",
        name: "Acoustic Guitar Pick Noise",
        description: "Reduces bright pick and string noise",
        values: &[("mode", E("Allround")), ("thresh", F(-32.0)), ("range", F(4.0)), ("hp", F(3000.0)), ("lp", F(7000.0)), ("processing", E("Split Band"))],
    },
    FactoryPreset {
        folder: "Instruments",
        name: "Distorted Guitar Fizz",
        description: "Takes the edge off fizzy amp tones",
        values: &[("mode", E("Allround")), ("thresh", F(-30.0)), ("range", F(4.0)), ("hp", F(5000.0)), ("lp", F(10000.0)), ("processing", E("Split Band"))],
    },
    FactoryPreset {
        folder: "Instruments",
        name: "Strings Rosin",
        description: "Smooths scratchy bowed strings",
        values: &[("mode", E("Allround")), ("thresh", F(-34.0)), ("range", F(3.0)), ("hp", F(3000.0)), ("lp", F(7000.0)), ("processing", E("Split Band"))],
    },
    FactoryPreset {
        folder: "Instruments",
        name: "Brass Harshness",
        description: "Tames bright brass blasts",
        values: &[("mode", E("Allround")), ("thresh", F(-32.0)), ("range", F(3.0)), ("hp", F(2500.0)), ("lp", F(6000.0)), ("processing", E("Split Band"))],
    },
    FactoryPreset {
        folder: "Mixing",
        name: "Mix Bus Gentle De-Ess",
        description: "Light sibilance control across the whole mix, mid signal only",
        values: &[("mode", E("Allround")), ("thresh", F(-30.0)), ("range", F(3.0)), ("hp", F(6000.0)), ("processing", E("Split Band")), ("link", F(200.0))],
    },];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn factory_presets_reference_real_parameters() {
        let params = crate::params::ShushParams::default();
        craft_gui::presets::validate_factory(&params, FACTORY).unwrap();
    }
}
