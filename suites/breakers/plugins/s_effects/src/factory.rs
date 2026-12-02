//! Factory presets for S-Effects. Parameters that aren't listed load at their defaults: every
//! fader at 0, the green colors (Top, Drive, Room, Slap, Quarter, Tape Phase), Direct on, the
//! long delay's send off and no ducking: the house setup.
//!
//! Presets never store the input sensitivity or the balance: those belong to the track, set
//! once with the sensitivity light, and stay put while you try presets.

use craft_gui::presets::{FactoryPreset, Val::*};
use craft_gui::suite::PluginId;

pub const PLUGIN: PluginId = PluginId::new(&breakers_kit::SUITE, "S-Effects");

/// Track-level and monitoring states that presets never store or change.
pub const NOT_IN_PRESETS: &[&str] = &["bypass", "sens", "balance"];

pub static FACTORY: &[FactoryPreset] = &[
    // Starting points
    FactoryPreset { folder: "Starting Points", name: "House Setup", description: "Every fader at zero with the green colors, Direct on: the unit as designed. The long delay waits for a throw", values: &[] },
    FactoryPreset { folder: "Starting Points", name: "Clean Slate", description: "Everything clear, Direct on: the signal passes untouched. Build up from here", values: &[
        ("eq_color", E("Clear")), ("dist_color", E("Clear")), ("reverb_color", E("Clear")), ("short_color", E("Clear")), ("long_color", E("Clear")), ("pitch_color", E("Clear"))] },
    FactoryPreset { folder: "Starting Points", name: "Aux Return", description: "For an effects return: Direct off, clean, with every effect fed, the long delay included", values: &[
        ("direct", B(false)), ("dist_color", E("Clear")), ("long_send", E("Hold")), ("long_delay", F(-3.0)), ("pitch", F(-3.0))] },
    // Throws
    FactoryPreset { folder: "Throws", name: "Quarter Throws", description: "A dry-ish vocal with a short room; hold Throw (or automate it) to send words to the quarter-note echo", values: &[
        ("dist_color", E("Clear")), ("reverb", F(-3.0)), ("short_color", E("Clear")), ("long_color", E("Quarter")), ("long_delay", F(2.0)), ("pitch_color", E("Clear"))] },
    FactoryPreset { folder: "Throws", name: "Half-Note Throws", description: "Long, dark half-note repeats for the last word of a line, into a hall", values: &[
        ("dist_color", E("Clear")), ("reverb_color", E("Hall")), ("reverb", F(-2.0)), ("short_color", E("Clear")), ("long_color", E("Half")), ("long_delay", F(3.0)), ("pitch_color", E("Clear"))] },
    FactoryPreset { folder: "Throws", name: "Ducked Delays", description: "Eighth-note echoes and a held quarter-note delay that duck under the vocal and bloom in the gaps", values: &[
        ("dist_color", E("Clear")), ("reverb_color", E("Hall")), ("reverb", F(-2.0)), ("short_color", E("Eighth")), ("short_delay", F(1.0)), ("long_send", E("Hold")), ("long_delay", F(0.0)), ("pitch_color", E("Clear")), ("duck", F(60.0))] },
    // Lo-fi
    FactoryPreset { folder: "Lo-Fi", name: "Phone Call", description: "A thin telephone band with a little crunch and a small room", values: &[
        ("eq_color", E("Telephone")), ("eq", F(8.0)), ("dist_color", E("Crunch")), ("distortion", F(-3.0)), ("reverb", F(-6.0)), ("short_delay", F(-4.0)), ("pitch_color", E("Clear"))] },
    FactoryPreset { folder: "Lo-Fi", name: "AM Radio", description: "The boxy, low telephone band and warm drive, no space at all", values: &[
        ("eq_color", E("Telephone")), ("eq", F(-8.0)), ("distortion", F(2.0)), ("reverb_color", E("Clear")), ("short_color", E("Clear")), ("pitch_color", E("Clear"))] },
    FactoryPreset { folder: "Lo-Fi", name: "Megaphone", description: "The phone band pushed all the way with hard crunch and a slap", values: &[
        ("eq_color", E("Telephone")), ("eq", F(10.0)), ("dist_color", E("Crunch")), ("distortion", F(3.0)), ("reverb", F(-4.0)), ("short_delay", F(-2.0)), ("pitch_color", E("Clear"))] },
    // Filters
    FactoryPreset { folder: "Filters", name: "Filtered Intro", description: "High-passed and thin, with a hall and held quarter-note echoes: sweep EQ back to 0 for the drop", values: &[
        ("eq_color", E("Filter")), ("eq", F(6.0)), ("dist_color", E("Clear")), ("reverb_color", E("Hall")), ("reverb", F(-2.0)), ("short_color", E("Clear")), ("long_send", E("Hold")), ("long_delay", F(-3.0)), ("pitch_color", E("Clear"))] },
    FactoryPreset { folder: "Filters", name: "Underwater", description: "Low-passed and muffled, chorused, in a big hall", values: &[
        ("eq_color", E("Filter")), ("eq", F(-6.0)), ("dist_color", E("Clear")), ("reverb_color", E("Hall")), ("reverb", F(1.0)), ("short_color", E("Clear")), ("pitch_color", E("Chorus")), ("pitch", F(1.0))] },
    // Grit
    FactoryPreset { folder: "Grit", name: "Gritty Lead", description: "Driven harder, a bright top, a loud slap and a short room", values: &[
        ("eq", F(3.0)), ("distortion", F(4.0)), ("reverb", F(-3.0)), ("short_delay", F(2.0)), ("pitch_color", E("Clear"))] },
    FactoryPreset { folder: "Grit", name: "Psychedelic Vocal", description: "Fuzz through a narrow band, tape phasing and eighth-note echoes", values: &[
        ("eq_color", E("Telephone")), ("eq", F(4.0)), ("dist_color", E("Fuzz")), ("distortion", F(-2.0)), ("reverb", F(-3.0)), ("short_color", E("Eighth")), ("short_delay", F(-2.0)), ("pitch", F(2.0))] },
    // Space
    FactoryPreset { folder: "Space", name: "Slapback Room", description: "A loud single slap and a small room: instant record sound", values: &[
        ("dist_color", E("Clear")), ("reverb", F(-2.0)), ("short_delay", F(3.0)), ("pitch_color", E("Clear"))] },
    FactoryPreset { folder: "Space", name: "Dotted Groove", description: "Dotted-eighth ping-pong locked to the tempo over a short room", values: &[
        ("dist_color", E("Clear")), ("reverb", F(-4.0)), ("short_color", E("Dot Eighth")), ("short_delay", F(2.0)), ("pitch_color", E("Clear"))] },
    FactoryPreset { folder: "Space", name: "Big Hall Wash", description: "For a return: a loud hall, held half-note echoes and chorus, no direct signal", values: &[
        ("direct", B(false)), ("dist_color", E("Clear")), ("reverb_color", E("Hall")), ("reverb", F(2.0)), ("short_color", E("Clear")), ("long_color", E("Half")), ("long_send", E("Hold")), ("long_delay", F(-2.0)), ("pitch_color", E("Chorus")), ("pitch", F(-4.0))] },
    FactoryPreset { folder: "Space", name: "Canyon Shout", description: "A huge, distant canyon with whole-note echoes behind it", values: &[
        ("dist_color", E("Clear")), ("reverb_color", E("Canyon")), ("reverb", F(1.0)), ("short_color", E("Clear")), ("long_color", E("Whole")), ("long_send", E("Hold")), ("long_delay", F(-4.0)), ("pitch_color", E("Clear"))] },
    // Modulation
    FactoryPreset { folder: "Modulation", name: "Tape Flange", description: "Two tape machines drifting against each other: slow, deep phasing and nothing else", values: &[
        ("dist_color", E("Clear")), ("reverb_color", E("Clear")), ("short_color", E("Clear")), ("pitch", F(4.0))] },
    FactoryPreset { folder: "Modulation", name: "Wide Chorus", description: "A lush chorus spread left and right over a short room", values: &[
        ("dist_color", E("Clear")), ("reverb", F(-3.0)), ("short_color", E("Clear")), ("pitch_color", E("Chorus")), ("pitch", F(2.0))] },
    FactoryPreset { folder: "Modulation", name: "Wide Double", description: "A detuned double on each side to widen a mono part", values: &[
        ("dist_color", E("Clear")), ("reverb", F(-5.0)), ("short_color", E("Clear")), ("pitch_color", E("Wide")), ("pitch", F(2.0))] },
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn factory_presets_are_valid() {
        let params = crate::params::SEffectsParams::default();
        craft_gui::presets::validate_factory(&params, FACTORY).unwrap();
    }
}
