//! Factory presets for B-Max2. Parameters that aren't listed load at their defaults.
//!
//! Mastering: set the threshold for about 4-6 dB of reduction on the peaks; the ceiling
//! follows the delivery (-0.3 dB for CD, about -1 dB for streaming and lossy codecs, which can
//! overshoot). Requantizing follows the manual's recommendations: type1 Normal for general use,
//! type2 Ultra for the lowest noise, type1 Ultra for final production masters, Moderate where
//! the result may be edited again.

use craft_gui::presets::{FactoryPreset, Val::*};
use craft_gui::suite::PluginId;

pub const PLUGIN: PluginId = PluginId::new(&breakers_kit::SUITE, "B-Max2");

/// Monitoring states that presets never store or change.
pub const NOT_IN_PRESETS: &[&str] = &["bypass"];

pub static FACTORY: &[FactoryPreset] = &[
    // Mastering
    FactoryPreset { folder: "Mastering", name: "CD Master", description: "4 dB of peak limiting, -0.3 dB ceiling, 16 bit type1 Normal", values: &[
        ("threshold", F(-4.0)), ("ceiling", F(-0.3)), ("quantize", E("16 bit")), ("dither", E("Type 1")), ("shaping", E("Normal"))] },
    FactoryPreset { folder: "Mastering", name: "Gentle Master", description: "Light peak control, 24 bit", values: &[
        ("threshold", F(-2.0)), ("ceiling", F(-0.3)), ("quantize", E("24 bit")), ("dither", E("Type 1")), ("shaping", E("Normal"))] },
    FactoryPreset { folder: "Mastering", name: "Loud Master", description: "8 dB of limiting for competitive level", values: &[
        ("threshold", F(-8.0)), ("ceiling", F(-0.1)), ("quantize", E("16 bit")), ("dither", E("Type 1")), ("shaping", E("Normal"))] },
    FactoryPreset { folder: "Mastering", name: "Streaming Master", description: "-1 dB ceiling to leave room for codec overshoot, 24 bit", values: &[
        ("threshold", F(-4.0)), ("ceiling", F(-1.0)), ("quantize", E("24 bit")), ("dither", E("Type 1")), ("shaping", E("Normal"))] },
    FactoryPreset { folder: "Mastering", name: "Production Master", description: "Final 16 bit master, highest resolution: type1 Ultra", values: &[
        ("threshold", F(-4.0)), ("ceiling", F(-0.3)), ("quantize", E("16 bit")), ("dither", E("Type 1")), ("shaping", E("Ultra"))] },
    // Requantizing
    FactoryPreset { folder: "Requantize", name: "16 bit Lowest Noise", description: "Type2 Ultra, no limiting", values: &[
        ("quantize", E("16 bit")), ("dither", E("Type 2")), ("shaping", E("Ultra"))] },
    FactoryPreset { folder: "Requantize", name: "16 bit For Editing", description: "Type1 Moderate: safest when the file will be edited or processed again", values: &[
        ("quantize", E("16 bit")), ("dither", E("Type 1")), ("shaping", E("Moderate"))] },
    FactoryPreset { folder: "Requantize", name: "20 bit Archive", description: "Type1 Normal at 20 bits", values: &[
        ("quantize", E("20 bit")), ("dither", E("Type 1")), ("shaping", E("Normal"))] },
    FactoryPreset { folder: "Requantize", name: "Brickwall Only", description: "24 bit, no dither or shaping: just the limiter", values: &[
        ("threshold", F(-3.0)), ("ceiling", F(-0.3)), ("quantize", E("24 bit")), ("dither", E("Off")), ("shaping", E("Off"))] },
    // Effects
    FactoryPreset { folder: "Effects", name: "Pumping", description: "Fixed slow release with heavy limiting: the vintage pumping effect", values: &[
        ("threshold", F(-14.0)), ("ceiling", F(-0.3)), ("arc", B(false)), ("release", F(300.0))] },
    FactoryPreset { folder: "Effects", name: "Crushed", description: "Very fast fixed release: dense, distorted drums", values: &[
        ("threshold", F(-12.0)), ("ceiling", F(-0.3)), ("arc", B(false)), ("release", F(0.5))] },
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn factory_presets_are_valid() {
        let params = crate::params::BMax2Params::default();
        craft_gui::presets::validate_factory(&params, FACTORY).unwrap();
    }
}
