//! Factory presets for V-PEQ 1A. Parameters that aren't listed load at their defaults.
//!
//! The classic moves for this kind of equalizer: boosting and attenuating the same low
//! frequency at once (a deep, tight low end with the mud dipped out above it), broad high
//! boosts at 10-16 kHz for air, a narrower 3-5 kHz boost for presence, and the high shelf cut
//! to tame or darken.

use craft_gui::presets::{FactoryPreset, Val::*};
use craft_gui::suite::PluginId;

pub const PLUGIN: PluginId = PluginId::new(&breakers_kit::SUITE, "V-PEQ 1A");

/// Monitoring states that presets never store or change.
pub const NOT_IN_PRESETS: &[&str] = &["bypass"];

pub static FACTORY: &[FactoryPreset] = &[
    FactoryPreset { folder: "Drums", name: "Kick Low End Trick", description: "Boost and cut at 60: deep thump, less boom", values: &[("low_freq", E("60")), ("low_boost", F(5.0)), ("low_atten", F(3.0))] },
    FactoryPreset { folder: "Drums", name: "Snare Crack", description: "Body at 100 and crack at 5k", values: &[("low_freq", E("100")), ("low_boost", F(2.0)), ("high_freq", E("5")), ("high_boost", F(4.0)), ("bandwidth", F(3.0))] },
    FactoryPreset { folder: "Drums", name: "Overheads Air", description: "Open top, less low clutter", values: &[("high_freq", E("16")), ("high_boost", F(4.0)), ("bandwidth", F(8.0)), ("low_freq", E("100")), ("low_atten", F(3.0))] },
    FactoryPreset { folder: "Drums", name: "Drum Bus Thump", description: "The low end trick on the whole kit", values: &[("low_freq", E("60")), ("low_boost", F(4.0)), ("low_atten", F(4.0)), ("high_freq", E("10")), ("high_boost", F(2.0)), ("bandwidth", F(7.0))] },
    FactoryPreset { folder: "Bass", name: "Bass Weight", description: "More bottom, kept tight", values: &[("low_freq", E("60")), ("low_boost", F(4.0)), ("low_atten", F(2.0))] },
    FactoryPreset { folder: "Bass", name: "Bass Guitar Punch", description: "Weight plus a little string attack", values: &[("low_freq", E("60")), ("low_boost", F(3.0)), ("low_atten", F(2.0)), ("high_freq", E("3")), ("high_boost", F(2.0)), ("bandwidth", F(4.0))] },
    FactoryPreset { folder: "Vocals", name: "Vocal Air", description: "Broad 12k lift", values: &[("high_freq", E("12")), ("high_boost", F(4.0)), ("bandwidth", F(7.0)), ("low_freq", E("100")), ("low_atten", F(2.0))] },
    FactoryPreset { folder: "Vocals", name: "Vocal Presence", description: "Forward without harshness", values: &[("high_freq", E("5")), ("high_boost", F(3.0)), ("bandwidth", F(5.0)), ("high_atten", F(1.5)), ("atten_sel", E("20"))] },
    FactoryPreset { folder: "Instruments", name: "Acoustic Sparkle", description: "Shine on top, less boom", values: &[("high_freq", E("10")), ("high_boost", F(3.0)), ("bandwidth", F(6.0)), ("low_freq", E("100")), ("low_atten", F(2.0))] },
    FactoryPreset { folder: "Instruments", name: "Piano Body", description: "Warmth and clarity", values: &[("low_freq", E("100")), ("low_boost", F(2.0)), ("high_freq", E("4")), ("high_boost", F(2.0)), ("bandwidth", F(6.0))] },
    FactoryPreset { folder: "Instruments", name: "Guitar De-Mud", description: "Clears the low mids", values: &[("low_freq", E("100")), ("low_atten", F(3.0)), ("high_freq", E("3")), ("high_boost", F(1.5)), ("bandwidth", F(5.0))] },
    FactoryPreset { folder: "Mastering", name: "Master Polish", description: "A little weight, a little air", values: &[("low_freq", E("30")), ("low_boost", F(2.0)), ("low_atten", F(1.0)), ("high_freq", E("10")), ("high_boost", F(2.0)), ("bandwidth", F(8.0)), ("high_atten", F(1.0)), ("atten_sel", E("20"))] },
    FactoryPreset { folder: "Mastering", name: "Dark Vintage", description: "Rolled-off top for an older sound", values: &[("high_atten", F(5.0)), ("atten_sel", E("10")), ("low_freq", E("60")), ("low_boost", F(1.5))] },
    FactoryPreset { folder: "Mastering", name: "Tube Only", description: "EQ out: just the tubes and transformers", values: &[("eq_in", B(false))] },
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn factory_presets_are_valid() {
        let params = crate::params::VPEQ1AParams::default();
        craft_gui::presets::validate_factory(&params, FACTORY).unwrap();
    }
}
