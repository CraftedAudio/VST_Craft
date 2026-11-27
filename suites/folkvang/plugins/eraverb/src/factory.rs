//! Factory presets for EraVerb, in folders by mode family. Parameters that aren't listed load
//! at their defaults.

use craft_gui::presets::{FactoryPreset, Val::*};
use craft_gui::suite::PluginId;

pub const PLUGIN: PluginId = PluginId::new(&folkvang_kit::SUITE, "EraVerb");

/// Monitoring states that presets never store or change.
pub const NOT_IN_PRESETS: &[&str] = &["Bypass"];

macro_rules! preset {
    ($folder:literal, $name:literal, $desc:literal, [$($id:literal => $v:expr),* $(,)?]) => {
        FactoryPreset { folder: $folder, name: $name, description: $desc, values: &[$(($id, $v)),*] }
    };
}

pub static FACTORY: &[FactoryPreset] = &[
    preset!("", "Init", "Every control at its default: a medium Concert Hall", []),
    // Halls
    preset!("Halls", "Big Concert Hall", "A large, lush hall for strings, keys and pads", [
        "ReverbMode" => E("Concert Hall"), "Decay" => F(3.2), "Size" => F(70.0), "PreDelay" => F(30.0), "Attack" => F(40.0),
        "EarlyDiffusion" => F(80.0), "LateDiffusion" => F(80.0), "BassMult" => F(1.2), "BassXover" => F(400.0),
        "HighShelf" => F(-6.0), "HighFreq" => F(5000.0), "ModRate" => F(0.6), "ModDepth" => F(45.0), "HighCut" => F(11000.0),
        "LowCut" => F(40.0), "Mix" => F(35.0),
    ]),
    preset!("Halls", "Velvet Seventies Hall", "A warm, band-limited hall with slow chorusing", [
        "ReverbMode" => E("Concert Hall"), "ColorMode" => E("1970s"), "Decay" => F(2.6), "Size" => F(60.0), "PreDelay" => F(25.0),
        "HighShelf" => F(-9.0), "HighFreq" => F(4500.0), "ModDepth" => F(55.0), "Mix" => F(30.0),
    ]),
    preset!("Halls", "Bright Vocal Hall", "An open hall that ducks under the vocal and blooms in the gaps", [
        "ReverbMode" => E("Bright Hall"), "Decay" => F(2.2), "PreDelay" => F(60.0), "Size" => F(55.0), "HighCut" => F(14000.0),
        "LowCut" => F(150.0), "Ducking" => F(35.0), "DuckRelease" => F(300.0), "Mix" => F(25.0),
    ]),
    preset!("Halls", "Neon Hall", "A big, shimmering 80s hall with deep modulation", [
        "ReverbMode" => E("Bright Hall"), "ColorMode" => E("1980s"), "Decay" => F(3.5), "Size" => F(75.0), "ModDepth" => F(70.0),
        "Mix" => F(35.0),
    ]),
    preset!("Halls", "Cloister Stone", "Discrete stone reflections into a dense, grainy tail", [
        "ReverbMode" => E("Cloister"), "ColorMode" => E("1970s"), "Decay" => F(2.8), "Size" => F(60.0), "Mix" => F(30.0),
    ]),
    preset!("Halls", "Grit Hall Snare", "A short, gritty hall that thickens snares and claps", [
        "ReverbMode" => E("Grit Hall"), "ColorMode" => E("1980s"), "Decay" => F(1.6), "Size" => F(45.0), "PreDelay" => F(10.0),
        "Attack" => F(20.0), "LowCut" => F(120.0), "Mix" => F(25.0),
    ]),
    preset!("Halls", "Tape Haze Hall", "A drifting hall with wow, flutter and soft saturation", [
        "ReverbMode" => E("Warp Hall"), "Decay" => F(4.5), "Size" => F(70.0), "ModRate" => F(0.4), "ModDepth" => F(60.0),
        "Mix" => F(35.0),
    ]),
    preset!("Halls", "Endless Cathedral", "A huge, clear space with a natural high end rolloff", [
        "ReverbMode" => E("Cathedral"), "Decay" => F(12.0), "Size" => F(85.0), "PreDelay" => F(40.0), "Attack" => F(60.0),
        "HighShelf" => F(-8.0), "HighFreq" => F(3500.0), "Mix" => F(40.0),
    ]),
    preset!("Halls", "Revised Hall", "The reworked hall with even modulation and its aperture lift", [
        "ReverbMode" => E("Classic Hall"), "ColorMode" => E("1980s"), "Decay" => F(2.4), "Size" => F(55.0), "Mix" => F(30.0),
    ]),
    preset!("Halls", "Pad Wash", "Slow attack and a long tail: turns any part into a pad", [
        "ReverbMode" => E("Concert Hall"), "Decay" => F(9.0), "Size" => F(90.0), "Attack" => F(80.0), "ModDepth" => F(60.0),
        "Mix" => F(45.0),
    ]),
    // Plates
    preset!("Plates", "Classic Vocal Plate", "A bright, dense plate with pre-delay to keep the vocal clear", [
        "ReverbMode" => E("Plate"), "Decay" => F(1.8), "PreDelay" => F(40.0), "Size" => F(45.0), "LowCut" => F(150.0),
        "HighCut" => F(12000.0), "Mix" => F(25.0),
    ]),
    preset!("Plates", "Snare Plate", "A short 80s plate with a fast attack", [
        "ReverbMode" => E("Plate"), "ColorMode" => E("1980s"), "Decay" => F(1.3), "Size" => F(35.0), "PreDelay" => F(5.0),
        "Attack" => F(10.0), "Mix" => F(25.0),
    ]),
    preset!("Plates", "Seventies Plate", "A plate through early converters: darker and grainier", [
        "ReverbMode" => E("Plate"), "ColorMode" => E("1970s"), "Decay" => F(2.2), "Size" => F(50.0), "Mix" => F(30.0),
    ]),
    preset!("Plates", "Silk Vocal Plate", "The smoothest plate, ducked under the vocal", [
        "ReverbMode" => E("Silk Plate"), "Decay" => F(2.4), "PreDelay" => F(50.0), "Ducking" => F(30.0), "Mix" => F(22.0),
    ]),
    preset!("Plates", "Gritty Plate", "Dense, wide and metallic, with fixed-point grain", [
        "ReverbMode" => E("Grit Plate"), "ColorMode" => E("1980s"), "Decay" => F(1.9), "Size" => F(40.0), "Mix" => F(28.0),
    ]),
    preset!("Plates", "Long Silk Plate", "A long, lush plate for ballads and solo instruments", [
        "ReverbMode" => E("Silk Plate"), "Decay" => F(6.0), "Size" => F(70.0), "ModDepth" => F(55.0), "Mix" => F(35.0),
    ]),
    // Rooms
    preset!("Rooms", "Drum Room", "A tight room that puts a kit in a space", [
        "ReverbMode" => E("Room"), "Decay" => F(0.8), "Size" => F(35.0), "PreDelay" => F(5.0), "Attack" => F(15.0),
        "LowCut" => F(60.0), "Mix" => F(25.0),
    ]),
    preset!("Rooms", "Dark Studio Room", "A dark, dampened 80s room", [
        "ReverbMode" => E("Room"), "ColorMode" => E("1980s"), "Decay" => F(1.1), "Size" => F(45.0), "HighShelf" => F(-12.0),
        "Mix" => F(25.0),
    ]),
    preset!("Rooms", "Clear Room", "A transparent room that adds space without color", [
        "ReverbMode" => E("Silk Room"), "Decay" => F(1.4), "Size" => F(50.0), "Mix" => F(25.0),
    ]),
    preset!("Rooms", "Grand Drum Room", "A room simulator with strong early reflections", [
        "ReverbMode" => E("Grand Room"), "ColorMode" => E("1980s"), "Decay" => F(1.2), "Size" => F(30.0), "Mix" => F(30.0),
    ]),
    preset!("Rooms", "Grand Hall Room", "The room simulator opened up to hall size", [
        "ReverbMode" => E("Grand Room"), "Decay" => F(3.0), "Size" => F(85.0), "Mix" => F(30.0),
    ]),
    // Chambers
    preset!("Chambers", "Vocal Chamber", "A dense, neutral chamber for vocals", [
        "ReverbMode" => E("Chamber"), "Decay" => F(1.6), "PreDelay" => F(30.0), "Size" => F(45.0), "Mix" => F(25.0),
    ]),
    preset!("Chambers", "Old Echo Chamber", "A late-70s chamber with the aperture lift", [
        "ReverbMode" => E("Classic Chamber"), "ColorMode" => E("1970s"), "Decay" => F(1.8), "Size" => F(50.0), "Mix" => F(30.0),
    ]),
    preset!("Chambers", "Short Chamber", "A very short chamber: density without a tail", [
        "ReverbMode" => E("Classic Chamber"), "Decay" => F(0.5), "Size" => F(25.0), "Mix" => F(25.0),
    ]),
    preset!("Chambers", "Tape Chamber", "A chamber on a worn tape loop", [
        "ReverbMode" => E("Warp Chamber"), "Decay" => F(2.0), "ModDepth" => F(55.0), "Mix" => F(30.0),
    ]),
    preset!("Chambers", "Clear Space", "Chaotic motion on a colorless network", [
        "ReverbMode" => E("Warp Clear"), "Decay" => F(2.5), "Mix" => F(25.0),
    ]),
    // Spaces
    preset!("Spaces", "Scatter Field", "A deep, wide space that swells in slowly", [
        "ReverbMode" => E("Scatter Space"), "Decay" => F(8.0), "Size" => F(80.0), "Attack" => F(70.0), "Mix" => F(40.0),
    ]),
    preset!("Spaces", "Swirl Cloud", "A huge swirling cloud with 80s modulation", [
        "ReverbMode" => E("Swirl Space"), "ColorMode" => E("1980s"), "Decay" => F(10.0), "Size" => F(90.0), "ModDepth" => F(70.0),
        "Mix" => F(45.0),
    ]),
    preset!("Spaces", "Small Silk Space", "A tight, smooth space with no pitch wobble", [
        "ReverbMode" => E("Silk Space"), "Decay" => F(1.5), "Size" => F(25.0), "Mix" => F(25.0),
    ]),
    preset!("Spaces", "Infinite Wash", "Near-endless decay for drones and ambient beds", [
        "ReverbMode" => E("Scatter Space"), "Decay" => F(40.0), "Size" => F(100.0), "Attack" => F(85.0), "HighShelf" => F(-10.0),
        "Mix" => F(50.0),
    ]),
    // Ambience
    preset!("Ambience", "Felt Ambience", "Felt more than heard: adds air and size", [
        "ReverbMode" => E("Ambience"), "Decay" => F(0.6), "Size" => F(40.0), "Attack" => F(30.0), "Mix" => F(20.0),
    ]),
    preset!("Ambience", "Wide Ambience", "Wandering reflections that widen a mix", [
        "ReverbMode" => E("Ambience"), "ColorMode" => E("1980s"), "Decay" => F(1.0), "Size" => F(70.0), "Attack" => F(50.0),
        "Mix" => F(25.0),
    ]),
    preset!("Ambience", "Dialog Space", "A small, filtered space for dialog and voice-over", [
        "ReverbMode" => E("Ambience"), "Decay" => F(0.4), "Size" => F(25.0), "Attack" => F(20.0), "HighCut" => F(8000.0),
        "LowCut" => F(150.0), "Mix" => F(15.0),
    ]),
    // Nonlinear
    preset!("Nonlinear", "Gated Snare", "The classic gated sound: a dense burst that stops dead", [
        "ReverbMode" => E("Nonlinear"), "ColorMode" => E("1980s"), "Size" => F(60.0), "Attack" => F(50.0), "PreDelay" => F(0.0),
        "Mix" => F(35.0),
    ]),
    preset!("Nonlinear", "Reverse Swell", "A rising burst that pulls into each hit", [
        "ReverbMode" => E("Nonlinear"), "Size" => F(85.0), "Attack" => F(100.0), "Mix" => F(50.0),
    ]),
    preset!("Nonlinear", "Truncated Room", "A decaying burst cut short", [
        "ReverbMode" => E("Nonlinear"), "Size" => F(65.0), "Attack" => F(15.0), "Mix" => F(30.0),
    ]),
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn factory_presets_are_valid() {
        let params = crate::params::EraVerbParams::default();
        craft_gui::presets::validate_factory(&params, FACTORY).unwrap();
    }

    #[test]
    fn every_mode_family_has_presets() {
        for (family, _) in folkvang_dsp::vintage::modes::FAMILIES {
            assert!(FACTORY.iter().any(|f| f.folder == family), "{family}");
        }
    }
}
