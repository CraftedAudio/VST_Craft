//! Factory presets for S-Vocals. Parameters that aren't listed load at their defaults: every
//! fader at 0 and the green colors (Sub, Bite, Push, Tight, Slap, Stereo), the house setup.
//!
//! Presets never store the input sensitivity or the balance: those belong to the track, set
//! once with the sensitivity light, and stay put while you try presets.

use craft_gui::presets::{FactoryPreset, Val::*};
use craft_gui::suite::PluginId;

pub const PLUGIN: PluginId = PluginId::new(&breakers_kit::SUITE, "S-Vocals");

/// Track-level and monitoring states that presets never store or change.
pub const NOT_IN_PRESETS: &[&str] = &["bypass", "sens", "balance"];

pub static FACTORY: &[FactoryPreset] = &[
    // Starting points
    FactoryPreset { folder: "Starting Points", name: "House Setup", description: "Every fader at zero with the green colors: the chain as designed", values: &[] },
    FactoryPreset { folder: "Starting Points", name: "Clean Slate", description: "All colors clear: only the fixed high-pass and de-esser remain. Build up from here", values: &[
        ("bass_color", E("Clear")), ("treble_color", E("Clear")), ("comp_color", E("Clear")), ("reverb_color", E("Clear")), ("delay_color", E("Clear")), ("pitch_color", E("Clear"))] },
    FactoryPreset { folder: "Starting Points", name: "Dry Lead", description: "EQ and compression only, no effects: for when the effects live on sends", values: &[
        ("reverb_color", E("Clear")), ("delay_color", E("Clear")), ("pitch_color", E("Clear")), ("treble", F(2.0))] },
    // Pop
    FactoryPreset { folder: "Pop", name: "Radio Lead", description: "Bright and forward: presence lift, firm compression, a short room and a quick slap", values: &[
        ("bass", F(-1.5)), ("treble", F(3.5)), ("compress", F(3.0)), ("reverb", F(-1.0)), ("delay", F(-2.0)), ("pitch", F(-3.0))] },
    FactoryPreset { folder: "Pop", name: "Glossy Air", description: "Air on top, smooth leveling, eighth-note echoes and a wide double", values: &[
        ("treble", F(4.0)), ("treble_color", E("Roof")), ("compress", F(2.0)), ("reverb_color", E("Large")), ("reverb", F(-2.0)), ("delay_color", E("Eighth")), ("delay", F(-1.0)), ("pitch_color", E("Wide")), ("pitch", F(-1.0))] },
    FactoryPreset { folder: "Pop", name: "Big Chorus", description: "A lead that fills the chorus: Wall compression, chamber, quarter-note throws and the spreader", values: &[
        ("bass", F(1.0)), ("bass_color", E("Lower")), ("treble", F(3.0)), ("treble_color", E("Top")), ("compress", F(2.0)), ("comp_color", E("Wall")), ("reverb_color", E("Chamber")), ("reverb", F(1.0)), ("delay_color", E("Quarter")), ("delay", F(0.0)), ("pitch_color", E("Spreader")), ("pitch", F(1.0))] },
    FactoryPreset { folder: "Pop", name: "Intimate Verse", description: "Close and warm: a little body, gentle compression, a touch of room and no echo", values: &[
        ("bass", F(2.0)), ("bass_color", E("Lower")), ("treble", F(1.0)), ("compress", F(-2.0)), ("reverb", F(-3.0)), ("delay_color", E("Clear")), ("pitch", F(-5.0))] },
    // Rock
    FactoryPreset { folder: "Rock", name: "Rock Lead", description: "Spank compression for bite and grit, upper-mid push, a slap and a tight room", values: &[
        ("bass", F(-2.0)), ("bass_color", E("Upper")), ("treble", F(3.0)), ("compress", F(4.0)), ("comp_color", E("Spank")), ("reverb", F(-2.0)), ("delay", F(1.0)), ("pitch", F(-4.0))] },
    FactoryPreset { folder: "Rock", name: "Arena Scream", description: "Wall compression holds a shouted vocal in place; large hall and quarter-note echoes", values: &[
        ("bass", F(-1.0)), ("treble", F(2.0)), ("treble_color", E("Top")), ("compress", F(5.0)), ("comp_color", E("Wall")), ("reverb_color", E("Large")), ("reverb", F(0.0)), ("delay_color", E("Quarter")), ("delay", F(-1.0)), ("pitch_color", E("Wide")), ("pitch", F(-2.0))] },
    FactoryPreset { folder: "Rock", name: "Rockabilly Slap", description: "A loud single slapback and a small room, nothing else", values: &[
        ("treble", F(2.0)), ("compress", F(2.0)), ("comp_color", E("Spank")), ("reverb", F(-4.0)), ("delay", F(4.0)), ("delay_color", E("Slap")), ("pitch_color", E("Clear"))] },
    // Hip-hop and R&B
    FactoryPreset { folder: "Hip-Hop & R&B", name: "Upfront Rap", description: "Dense and dry: Wall compression, low-end weight and just a hint of slap", values: &[
        ("bass", F(2.0)), ("treble", F(2.5)), ("compress", F(4.0)), ("comp_color", E("Wall")), ("reverb", F(-6.0)), ("delay", F(-4.0)), ("pitch", F(-6.0))] },
    FactoryPreset { folder: "Hip-Hop & R&B", name: "Silky R&B", description: "Smooth top end, Push compression, a chamber and eighth-note echoes in the background", values: &[
        ("bass", F(1.0)), ("treble", F(3.0)), ("treble_color", E("Roof")), ("compress", F(1.0)), ("reverb_color", E("Chamber")), ("reverb", F(-1.0)), ("delay_color", E("Eighth")), ("delay", F(-3.0)), ("pitch_color", E("Wide")), ("pitch", F(-2.0))] },
    FactoryPreset { folder: "Hip-Hop & R&B", name: "Ad-Libs", description: "Thin, wide and wet: tucks ad-libs around the lead", values: &[
        ("bass", F(-4.0)), ("bass_color", E("Lower")), ("treble", F(2.0)), ("compress", F(3.0)), ("reverb_color", E("Large")), ("reverb", F(2.0)), ("delay_color", E("Quarter")), ("delay", F(1.0)), ("pitch_color", E("Spreader")), ("pitch", F(2.0))] },
    // Ballad
    FactoryPreset { folder: "Ballad", name: "Ballad Hall", description: "A long hall and quarter-note echoes behind a gently leveled vocal", values: &[
        ("bass", F(1.0)), ("treble", F(2.0)), ("treble_color", E("Roof")), ("compress", F(-1.0)), ("reverb_color", E("Large")), ("reverb", F(2.0)), ("delay_color", E("Quarter")), ("delay", F(-1.0)), ("pitch", F(-4.0))] },
    FactoryPreset { folder: "Ballad", name: "Chamber Croon", description: "Warm low mids, a chamber and a touch of doubling for a classic crooner", values: &[
        ("bass", F(3.0)), ("bass_color", E("Lower")), ("treble", F(-1.0)), ("compress", F(0.0)), ("reverb_color", E("Chamber")), ("reverb", F(1.0)), ("delay_color", E("Clear")), ("pitch", F(-3.0))] },
    // Backing vocals
    FactoryPreset { folder: "Backing Vocals", name: "Stacked Backs", description: "Less low end, more compression and a wide double: sits behind the lead", values: &[
        ("bass", F(-4.0)), ("treble", F(1.0)), ("treble_color", E("Top")), ("compress", F(4.0)), ("reverb_color", E("Chamber")), ("reverb", F(1.0)), ("delay_color", E("Clear")), ("pitch_color", E("Wide")), ("pitch", F(2.0))] },
    FactoryPreset { folder: "Backing Vocals", name: "Distant Oohs", description: "Dark and far away: treble down, a big hall and the spreader", values: &[
        ("bass", F(-3.0)), ("treble", F(-3.0)), ("treble_color", E("Top")), ("compress", F(2.0)), ("reverb_color", E("Large")), ("reverb", F(4.0)), ("delay_color", E("Eighth")), ("delay", F(-2.0)), ("pitch_color", E("Spreader")), ("pitch", F(1.0))] },
    // Spoken word
    FactoryPreset { folder: "Spoken Word", name: "Podcast Voice", description: "Body, clarity and steady compression; no effects", values: &[
        ("bass", F(2.0)), ("treble", F(2.0)), ("compress", F(3.0)), ("reverb_color", E("Clear")), ("delay_color", E("Clear")), ("pitch_color", E("Clear"))] },
    FactoryPreset { folder: "Spoken Word", name: "Voice-Over", description: "Wall compression for a dense, even read, low-end weight and presence", values: &[
        ("bass", F(3.0)), ("treble", F(2.5)), ("compress", F(3.0)), ("comp_color", E("Wall")), ("reverb_color", E("Clear")), ("delay_color", E("Clear")), ("pitch_color", E("Clear"))] },
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn factory_presets_are_valid() {
        let params = crate::params::SVocalsParams::default();
        craft_gui::presets::validate_factory(&params, FACTORY).unwrap();
    }
}
