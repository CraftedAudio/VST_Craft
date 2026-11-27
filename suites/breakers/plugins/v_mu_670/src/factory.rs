//! Factory presets for V-Mu 670. Parameters that aren't listed load at their defaults.
//!
//! The way these limiters are usually run: a few dB of reduction from the Threshold with the
//! Input near unity (-14), time constants 1-2 for drums and vocals, 3-4 for buses, the
//! automatic positions 5-6 for program material, and Lat/Vert to control the center (lateral)
//! and the sides (vertical) separately.

use craft_gui::presets::{FactoryPreset, Val::*};
use craft_gui::suite::PluginId;

pub const PLUGIN: PluginId = PluginId::new(&breakers_kit::SUITE, "V-Mu 670");

/// Monitoring states that presets never store or change.
pub const NOT_IN_PRESETS: &[&str] = &["bypass"];

pub static FACTORY: &[FactoryPreset] = &[
    FactoryPreset { folder: "Vocals", name: "Silky Vocal", description: "Smooth tube leveling", values: &[("link", E("Linked")), ("thr_l", F(4.5)), ("tc_l", F(2.0)), ("in_l", F(-12.0)), ("out_l", F(3.0))] },
    FactoryPreset { folder: "Vocals", name: "Vocal Thick", description: "More reduction and tube color", values: &[("link", E("Linked")), ("thr_l", F(6.0)), ("tc_l", F(1.0)), ("in_l", F(-10.0)), ("out_l", F(5.0))] },
    FactoryPreset { folder: "Drums", name: "Drum Bus Tube", description: "Fast time constant for punchy glue", values: &[("link", E("Linked")), ("thr_l", F(5.0)), ("tc_l", F(1.0)), ("in_l", F(-12.0)), ("out_l", F(3.5))] },
    FactoryPreset { folder: "Drums", name: "Overheads Sheen", description: "Gentle control and tube sheen", values: &[("link", E("Linked")), ("thr_l", F(3.5)), ("tc_l", F(2.0)), ("in_l", F(-13.0)), ("out_l", F(1.5))] },
    FactoryPreset { folder: "Bass", name: "Bass Warmth", description: "Even bass with tube harmonics", values: &[("link", E("Linked")), ("thr_l", F(5.5)), ("tc_l", F(2.0)), ("in_l", F(-10.0)), ("out_l", F(3.0))] },
    FactoryPreset { folder: "Bus", name: "Mix Bus Glue", description: "A couple of dB with a slow time constant", values: &[("link", E("Linked")), ("thr_l", F(3.0)), ("tc_l", F(3.0)), ("in_l", F(-14.0)), ("out_l", F(1.5))] },
    FactoryPreset { folder: "Bus", name: "Program Auto (5)", description: "Automatic release for whole mixes", values: &[("link", E("Linked")), ("thr_l", F(3.5)), ("tc_l", F(5.0)), ("in_l", F(-14.0)), ("out_l", F(2.0))] },
    FactoryPreset { folder: "Bus", name: "Program Auto (6)", description: "The slowest automatic release: transparent leveling", values: &[("link", E("Linked")), ("thr_l", F(4.0)), ("tc_l", F(6.0)), ("in_l", F(-14.0)), ("out_l", F(2.5))] },
    FactoryPreset { folder: "Mastering", name: "Lat/Vert Center Hold", description: "Controls the center, leaves the sides open", values: &[("link", E("Lat/Vert")), ("thr_l", F(3.5)), ("tc_l", F(3.0)), ("thr_r", F(0.0)), ("in_l", F(-14.0)), ("in_r", F(-14.0)), ("out_l", F(1.5))] },
    FactoryPreset { folder: "Mastering", name: "Lat/Vert Side Tame", description: "Calms wide, peaky sides", values: &[("link", E("Lat/Vert")), ("thr_l", F(2.0)), ("tc_l", F(4.0)), ("thr_r", F(4.5)), ("tc_r", F(2.0)), ("in_l", F(-14.0)), ("in_r", F(-14.0)), ("out_r", F(1.0))] },
    FactoryPreset { folder: "Special", name: "Dual Mono Drums", description: "Independent channels for two different sources", values: &[("link", E("Left/Right")), ("thr_l", F(5.0)), ("tc_l", F(1.0)), ("thr_r", F(5.0)), ("tc_r", F(2.0))] },
    FactoryPreset { folder: "Special", name: "Tube Color Only", description: "Compression off: just the tubes and transformers, driven", values: &[("on", B(false)), ("in_l", F(-6.0)), ("in_r", F(-6.0)), ("out_l", F(-8.0)), ("out_r", F(-8.0)), ("link", E("Left/Right"))] },
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn factory_presets_are_valid() {
        let params = crate::params::VMu670Params::default();
        craft_gui::presets::validate_factory(&params, FACTORY).unwrap();
    }
}
