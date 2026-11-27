//! Factory presets for C-Opto 2A. Parameters that aren't listed load at their defaults.
//!
//! Typical use of this kind of leveler: Peak Reduction between about 30 and 50 for a few dB of
//! smooth reduction, Gain to make the level back up, Limit for firmer control, HiFreq away from
//! flat to keep lows from pumping (or to tame bright sources).

use craft_gui::presets::{FactoryPreset, Val::*};
use craft_gui::suite::PluginId;

pub const PLUGIN: PluginId = PluginId::new(&breakers_kit::SUITE, "C-Opto 2A");

/// Monitoring states that presets never store or change.
pub const NOT_IN_PRESETS: &[&str] = &["bypass", "meter"];

pub static FACTORY: &[FactoryPreset] = &[
    FactoryPreset { folder: "Vocals", name: "Smooth Lead Vocal", description: "The classic: gentle, even leveling", values: &[("peak_red", F(45.0)), ("gain", F(42.0)), ("mode", E("Comp")), ("hi_freq", F(100.0))] },
    FactoryPreset { folder: "Vocals", name: "Upfront Vocal", description: "Harder leveling that keeps the voice in your face", values: &[("peak_red", F(55.0)), ("gain", F(48.0)), ("mode", E("Limiter")), ("hi_freq", F(100.0))] },
    FactoryPreset { folder: "Vocals", name: "Breathy Ballad", description: "Light touch for intimate vocals", values: &[("peak_red", F(35.0)), ("gain", F(37.0)), ("mode", E("Comp")), ("hi_freq", F(80.0))] },
    FactoryPreset { folder: "Vocals", name: "Sibilant Singer", description: "HiFreq turned down so bright esses push the compression", values: &[("peak_red", F(45.0)), ("gain", F(42.0)), ("mode", E("Comp")), ("hi_freq", F(30.0))] },
    FactoryPreset { folder: "Bass", name: "Bass Leveler", description: "Steady notes, no pumping", values: &[("peak_red", F(52.0)), ("gain", F(45.0)), ("mode", E("Comp")), ("hi_freq", F(60.0))] },
    FactoryPreset { folder: "Bass", name: "Bass Limit", description: "Pinned in place for dense mixes", values: &[("peak_red", F(60.0)), ("gain", F(50.0)), ("mode", E("Limiter")), ("hi_freq", F(50.0))] },
    FactoryPreset { folder: "Instruments", name: "Acoustic Guitar", description: "Smooths strumming, keeps it natural", values: &[("peak_red", F(40.0)), ("gain", F(39.0)), ("mode", E("Comp")), ("hi_freq", F(90.0))] },
    FactoryPreset { folder: "Instruments", name: "Clean Electric", description: "Even dynamics with a little tube warmth", values: &[("peak_red", F(42.0)), ("gain", F(41.0)), ("mode", E("Comp")), ("hi_freq", F(100.0))] },
    FactoryPreset { folder: "Instruments", name: "Strings & Pads", description: "Slow, glassy leveling", values: &[("peak_red", F(38.0)), ("gain", F(38.0)), ("mode", E("Comp")), ("hi_freq", F(100.0))] },
    FactoryPreset { folder: "Drums", name: "Room Glue", description: "Opto smoothness on room mics", values: &[("peak_red", F(58.0)), ("gain", F(50.0)), ("mode", E("Limiter")), ("hi_freq", F(70.0))] },
    FactoryPreset { folder: "Bus", name: "Mix Bus Kiss", description: "Barely moving the needle: a bit of glue and tone", values: &[("peak_red", F(25.0)), ("gain", F(34.0)), ("mode", E("Comp")), ("hi_freq", F(60.0))] },
    FactoryPreset { folder: "Bus", name: "Vocal Bus", description: "Ties stacked vocals together", values: &[("peak_red", F(40.0)), ("gain", F(39.0)), ("mode", E("Comp")), ("hi_freq", F(90.0))] },
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn factory_presets_are_valid() {
        let params = crate::params::COpto2AParams::default();
        craft_gui::presets::validate_factory(&params, FACTORY).unwrap();
    }
}
