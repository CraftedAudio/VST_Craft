//! Factory presets for G-Tube2. Parameters that aren't listed load at their defaults.
//!
//! How the box is usually run: Sensitivity set on the loudest part so the light sits in the
//! yellow, Beauty for warmth and size, Beast for grit, Bass Relief on full-range or bass-heavy
//! sources to keep the low end tight, the post shelf to tame the fizz that heavy Beast settings
//! add, and Mix for parallel saturation.

use craft_gui::presets::{FactoryPreset, Val::*};
use craft_gui::suite::PluginId;

pub const PLUGIN: PluginId = PluginId::new(&breakers_kit::SUITE, "G-Tube2");

/// Monitoring and quality settings that presets never store or change.
pub const NOT_IN_PRESETS: &[&str] = &["bypass", "upsample"];

pub static FACTORY: &[FactoryPreset] = &[
    FactoryPreset { folder: "", name: "Gentle Warmth", description: "A little Beauty and the transformer: subtle glow on anything", values: &[("beauty", F(3.0)), ("beast", F(1.0))] },
    FactoryPreset { folder: "", name: "Clean Through", description: "Everything off and the transformer out: start from a clean signal", values: &[("beauty", F(0.0)), ("beast", F(0.0)), ("transformer", B(false))] },
    FactoryPreset { folder: "Vocals", name: "Vocal Glow", description: "Even harmonics for a fuller, closer vocal", values: &[("beauty", F(5.0)), ("beast", F(0.5)), ("bass_relief", F(30.0)), ("tone_post", F(1.0))] },
    FactoryPreset { folder: "Vocals", name: "Vocal Edge", description: "Some Beast for a vocal that cuts through a dense mix", values: &[("beauty", F(3.0)), ("beast", F(4.5)), ("bass_relief", F(40.0)), ("tone_pre", F(1.5)), ("tone_post", F(-2.0))] },
    FactoryPreset { folder: "Vocals", name: "Telephone Grit", description: "Hard Type B drive with the lows and highs kept out", values: &[("beast", F(7.5)), ("tube_type", E("Type B")), ("bass_relief", F(100.0)), ("tone_post", F(-7.0)), ("sensitivity", F(4.0)), ("out", F(-2.0))] },
    FactoryPreset { folder: "Drums", name: "Drum Bus Thick", description: "Fattens and glues a drum bus without dulling it", values: &[("beauty", F(5.5)), ("beast", F(3.0)), ("bass_relief", F(50.0)), ("tone_post", F(1.5))] },
    FactoryPreset { folder: "Drums", name: "Snare Crack", description: "Odd harmonics bring the crack forward", values: &[("beauty", F(2.0)), ("beast", F(6.0)), ("tube_type", E("Type B")), ("bass_relief", F(35.0)), ("tone_post", F(-1.5))] },
    FactoryPreset { folder: "Drums", name: "Smashed Room", description: "Heavy parallel saturation for room mics", values: &[("beauty", F(6.0)), ("beast", F(8.5)), ("sensitivity", F(6.0)), ("mix", F(45.0)), ("tone_post", F(-2.0))] },
    FactoryPreset { folder: "Bass", name: "Bass Growl", description: "Grit on the harmonics while the fundamental stays clean", values: &[("beauty", F(4.0)), ("beast", F(6.5)), ("bass_relief", F(80.0)), ("tone_post", F(-2.5))] },
    FactoryPreset { folder: "Bass", name: "Round Bass", description: "Warmth and weight without fuzz", values: &[("beauty", F(6.0)), ("beast", F(0.0)), ("bass_relief", F(20.0)), ("tone_pre", F(-2.0))] },
    FactoryPreset { folder: "Guitars", name: "Crunch", description: "A pushed amp feel for clean DI guitars", values: &[("beauty", F(4.0)), ("beast", F(7.0)), ("bass_relief", F(45.0)), ("tone_pre", F(2.0)), ("tone_post", F(-4.0))] },
    FactoryPreset { folder: "Guitars", name: "Acoustic Sheen", description: "Gentle sparkle and body for acoustic guitars", values: &[("beauty", F(3.5)), ("beast", F(0.5)), ("bass_relief", F(60.0)), ("tone_post", F(2.0))] },
    FactoryPreset { folder: "Keys", name: "Electric Piano Bark", description: "Brings out the tine bark when played hard", values: &[("beauty", F(5.0)), ("beast", F(4.0)), ("bass_relief", F(30.0)), ("sensitivity", F(3.0))] },
    FactoryPreset { folder: "Keys", name: "Synth Fatten", description: "Thicker synth lines and pads", values: &[("beauty", F(6.5)), ("beast", F(2.5)), ("tube_type", E("Type B")), ("bass_relief", F(25.0))] },
    FactoryPreset { folder: "Mix Bus", name: "Mix Bus Glow", description: "A touch of tube color for the whole mix", values: &[("beauty", F(2.5)), ("beast", F(0.5)), ("bass_relief", F(50.0)), ("mix", F(70.0))] },
    FactoryPreset { folder: "Special", name: "The Beast", description: "Everything up: aggressive, fuzzy and loud", values: &[("beauty", F(8.0)), ("beast", F(10.0)), ("tube_type", E("Type B")), ("sensitivity", F(6.0)), ("tone_post", F(-3.0)), ("out", F(-3.0))] },
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn factory_presets_are_valid() {
        let params = crate::params::GTube2Params::default();
        craft_gui::presets::validate_factory(&params, FACTORY).unwrap();
    }
}
