//! Factory presets for B-Max3. Parameters that aren't listed load at their defaults (which
//! are the Basic profile), so a preset built on another profile lists only what that profile
//! changes; a test checks they agree with the profiles.
//!
//! Mastering: set the threshold for about 4-6 dB of reduction on the peaks; the ceiling
//! follows the delivery (-0.3 dB for CD, about -1 dB for streaming and lossy codecs, which can
//! overshoot). Requantizing follows the usual recommendations: type1 Normal for general use,
//! type2 Ultra for the lowest noise, type1 Ultra for final production masters.

use craft_gui::presets::{FactoryPreset, Val::*};
use craft_gui::suite::PluginId;

pub const PLUGIN: PluginId = PluginId::new(&breakers_kit::SUITE, "B-Max3");

/// Monitoring states that presets never store or change.
pub const NOT_IN_PRESETS: &[&str] = &["bypass"];

pub static FACTORY: &[FactoryPreset] = &[
    // Mastering
    FactoryPreset { folder: "Mastering", name: "CD Master", description: "Basic profile, 4 dB of limiting, -0.3 dB ceiling, 16 bit type1 Normal", values: &[
        ("threshold", F(-4.0)), ("ceiling", F(-0.3)), ("quantize", E("16 bit")), ("dither", E("Type 1")), ("shaping", E("Normal"))] },
    FactoryPreset { folder: "Mastering", name: "Gentle Master", description: "Transparent profile, light peak control, 24 bit", values: &[
        ("threshold", F(-2.0)), ("ceiling", F(-0.3)),
        ("profile", E("Transparent")), ("separation", F(60.0)), ("b1_rel", F(150.0)), ("b2_rel", F(80.0)), ("b3_rel", F(40.0)), ("b4_rel", F(20.0)), ("b5_rel", F(12.0))] },
    FactoryPreset { folder: "Mastering", name: "Loud Master", description: "Punchy profile, 8 dB of limiting for competitive level", values: &[
        ("threshold", F(-8.0)), ("ceiling", F(-0.1)), ("quantize", E("16 bit")),
        ("profile", E("Punchy")), ("xover1", F(60.0)), ("xover2", F(250.0)), ("xover3", F(2000.0)), ("xover4", F(8000.0)),
        ("b1_prio", F(3.0)), ("b5_prio", F(1.0)), ("b1_rel", F(40.0)), ("b2_rel", F(20.0)), ("b3_rel", F(10.0)), ("b4_rel", F(6.0)), ("b5_rel", F(4.0)), ("behavior", E("Aggressive"))] },
    FactoryPreset { folder: "Mastering", name: "Streaming Master", description: "Transparent profile, -1 dB ceiling to leave room for codec overshoot, 24 bit", values: &[
        ("threshold", F(-4.0)), ("ceiling", F(-1.0)),
        ("profile", E("Transparent")), ("separation", F(60.0)), ("b1_rel", F(150.0)), ("b2_rel", F(80.0)), ("b3_rel", F(40.0)), ("b4_rel", F(20.0)), ("b5_rel", F(12.0))] },
    FactoryPreset { folder: "Mastering", name: "Production Master", description: "Final 16 bit master, highest resolution: type1 Ultra", values: &[
        ("threshold", F(-4.0)), ("ceiling", F(-0.3)), ("quantize", E("16 bit")), ("dither", E("Type 1")), ("shaping", E("Ultra"))] },
    // Styles
    FactoryPreset { folder: "Styles", name: "Rock", description: "Clear profile: guitars and cymbals stay open while the low end gives way", values: &[
        ("threshold", F(-6.0)), ("ceiling", F(-0.3)),
        ("profile", E("Clear")), ("b1_prio", F(-2.0)), ("b2_prio", F(-1.0)), ("b4_prio", F(2.0)), ("b5_prio", F(3.0)),
        ("b1_rel", F(60.0)), ("b2_rel", F(30.0)), ("b3_rel", F(15.0)), ("b4_rel", F(8.0)), ("b5_rel", F(5.0)), ("behavior", E("Scaled"))] },
    FactoryPreset { folder: "Styles", name: "Hip-Hop", description: "Low Focus profile: a solid kick and bass with heavy limiting", values: &[
        ("threshold", F(-7.0)), ("ceiling", F(-0.3)),
        ("profile", E("Low Focus")), ("xover1", F(90.0)), ("xover2", F(300.0)),
        ("b1_prio", F(4.0)), ("b2_prio", F(2.0)), ("b4_prio", F(-1.0)), ("b5_prio", F(-2.0)), ("b1_rel", F(100.0)), ("b2_rel", F(50.0)), ("behavior", E("Warm"))] },
    FactoryPreset { folder: "Styles", name: "Electronic", description: "Punchy profile: quick, aggressive release for the most level", values: &[
        ("threshold", F(-9.0)), ("ceiling", F(-0.3)),
        ("profile", E("Punchy")), ("xover1", F(60.0)), ("xover2", F(250.0)), ("xover3", F(2000.0)), ("xover4", F(8000.0)),
        ("b1_prio", F(3.0)), ("b5_prio", F(1.0)), ("b1_rel", F(40.0)), ("b2_rel", F(20.0)), ("b3_rel", F(10.0)), ("b4_rel", F(6.0)), ("b5_rel", F(4.0)), ("behavior", E("Aggressive"))] },
    FactoryPreset { folder: "Styles", name: "Acoustic", description: "Smooth profile: slow, even release that keeps the natural dynamics", values: &[
        ("threshold", F(-3.0)), ("ceiling", F(-0.3)),
        ("profile", E("Smooth")), ("separation", F(40.0)), ("b1_rel", F(200.0)), ("b2_rel", F(100.0)), ("b3_rel", F(50.0)), ("b4_rel", F(25.0)), ("b5_rel", F(15.0)), ("behavior", E("Manual"))] },
    FactoryPreset { folder: "Styles", name: "Warm and Full", description: "Warm profile: the lows are spared, the top gives way", values: &[
        ("threshold", F(-5.0)), ("ceiling", F(-0.3)),
        ("profile", E("Warm")), ("xover1", F(100.0)), ("xover2", F(400.0)), ("xover3", F(1500.0)), ("xover4", F(6000.0)), ("separation", F(80.0)),
        ("b1_prio", F(2.0)), ("b2_prio", F(1.0)), ("b4_prio", F(-1.0)), ("b5_prio", F(-2.0)),
        ("b1_rel", F(120.0)), ("b2_rel", F(60.0)), ("b3_rel", F(30.0)), ("b4_rel", F(15.0)), ("b5_rel", F(10.0)), ("behavior", E("Warm"))] },
    FactoryPreset { folder: "Styles", name: "Wide-band", description: "Single Band profile: all bands move together", values: &[
        ("threshold", F(-4.0)), ("ceiling", F(-0.3)),
        ("profile", E("Single Band")), ("separation", F(0.0)), ("b1_rel", F(60.0)), ("b2_rel", F(60.0)), ("b3_rel", F(60.0)), ("b4_rel", F(60.0)), ("b5_rel", F(60.0))] },
    // Corrective EQ while limiting (gain and priority raised together keep the peaks too)
    FactoryPreset { folder: "Tone", name: "Bass Lift", description: "+2 dB in band 1, its peaks kept by matching priority", values: &[
        ("threshold", F(-4.0)), ("ceiling", F(-0.3)), ("b1_gain", F(2.0)), ("b1_prio", F(2.0))] },
    FactoryPreset { folder: "Tone", name: "Air Lift", description: "+2 dB in band 5, its peaks kept by matching priority", values: &[
        ("threshold", F(-4.0)), ("ceiling", F(-0.3)), ("b5_gain", F(2.0)), ("b5_prio", F(2.0))] },
    FactoryPreset { folder: "Tone", name: "Soften Upper Mids", description: "-2 dB in band 4 and lower priority there", values: &[
        ("threshold", F(-4.0)), ("ceiling", F(-0.3)), ("b4_gain", F(-2.0)), ("b4_prio", F(-2.0))] },
    FactoryPreset { folder: "Tone", name: "Clean Low Mids", description: "-1.5 dB in band 2 to clear mud", values: &[
        ("threshold", F(-4.0)), ("ceiling", F(-0.3)), ("b2_gain", F(-1.5))] },
    // Requantizing
    FactoryPreset { folder: "Requantize", name: "16 bit Lowest Noise", description: "Type2 Ultra, no limiting", values: &[
        ("quantize", E("16 bit")), ("dither", E("Type 2")), ("shaping", E("Ultra"))] },
    FactoryPreset { folder: "Requantize", name: "16 bit For Editing", description: "Type1 Moderate: safest when the file will be edited or processed again", values: &[
        ("quantize", E("16 bit")), ("dither", E("Type 1")), ("shaping", E("Moderate"))] },
];

#[cfg(test)]
mod tests {
    use super::*;
    use crate::params::{BMax3Params, Profile};
    use breakers_dsp::multimax::BANDS;
    use craft_gui::presets::Val;
    use nice_plug::prelude::*;

    #[test]
    fn factory_presets_are_valid() {
        let params = BMax3Params::default();
        craft_gui::presets::validate_factory(&params, FACTORY).unwrap();
    }

    /// A preset's value for `id`, or the default.
    fn value(preset: &FactoryPreset, defaults: &BMax3Params, id: &str) -> f32 {
        match preset.values.iter().find(|(k, _)| *k == id) {
            Some((_, F(v))) => *v,
            Some(_) => panic!("{id} isn't a number"),
            None => {
                let map = defaults.param_map();
                let (_, ptr, _) = map.iter().find(|(k, _, _)| k == id).expect("param exists");
                unsafe { ptr.unmodulated_plain_value() }
            }
        }
    }

    /// Presets that name a profile carry exactly its settings.
    #[test]
    fn presets_match_their_profiles() {
        let defaults = BMax3Params::default();
        for preset in FACTORY {
            let Some((_, Val::E(name))) = preset.values.iter().find(|(k, _)| *k == "profile") else { continue };
            let profile = Profile::ALL.into_iter().find(|p| p.name() == *name).expect("known profile");
            let d = profile.data();
            let check = |id: &str, want: f32| {
                let got = value(preset, &defaults, id);
                assert!((got - want).abs() < 1e-3, "{}: {id} is {got}, the {name} profile has {want}", preset.name);
            };
            for k in 0..4 {
                check(&format!("xover{}", k + 1), d.crossovers[k]);
            }
            check("separation", d.separation);
            for k in 0..BANDS {
                check(&format!("b{}_prio", k + 1), d.priority[k]);
                check(&format!("b{}_rel", k + 1), d.release[k]);
            }
            let behavior = preset.values.iter().find(|(k, _)| *k == "behavior").map(|(_, v)| match v {
                Val::E(n) => *n,
                _ => panic!("behavior"),
            });
            let expected = match d.behavior {
                crate::params::BehaviorType::Arc => "ARC",
                crate::params::BehaviorType::Warm => "Warm",
                crate::params::BehaviorType::Scaled => "Scaled",
                crate::params::BehaviorType::Aggressive => "Aggressive",
                crate::params::BehaviorType::Manual => "Manual",
            };
            assert_eq!(behavior.unwrap_or("ARC"), expected, "{}", preset.name);
        }
    }
}
