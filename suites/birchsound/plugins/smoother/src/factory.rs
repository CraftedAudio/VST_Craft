//! Factory presets for Smoother. Parameters that aren't listed load at their defaults.

use craft_gui::presets::{FactoryPreset, Val::*};
use craft_gui::suite::PluginId;

pub const PLUGIN: PluginId = PluginId::new(&birchsound_kit::SUITE, "Smoother");

/// Monitoring states that presets never store or change.
pub const NOT_IN_PRESETS: &[&str] = &["bypass", "delta", "freeze", "sc_listen"];

macro_rules! preset {
    ($folder:literal, $name:literal, $desc:literal, [$($id:literal => $v:expr),* $(,)?]) => {
        FactoryPreset { folder: $folder, name: $name, description: $desc, values: &[$(($id, $v)),*] }
    };
}

pub static FACTORY: &[FactoryPreset] = &[
    preset!("", "Init", "The starting point: everything at its default", []),
    // Vocals
    preset!("Vocals", "Lead Vocal Polish", "Evens out harsh notes between 2 and 8 kHz and leaves the lows alone", [
        "depth" => F(5.0), "detail" => F(5.5), "attack" => F(4.5), "release" => F(3.0), "protect_harm" => F(35.0),
        "used_1" => B(true), "shape_1" => E("Low Cut"), "freq_1" => F(180.0), "slope_1" => E("12 dB/oct"),
        "used_2" => B(true), "shape_2" => E("Bell"), "freq_2" => F(3800.0), "depth_2" => F(3.5), "q_2" => F(0.7),
    ]),
    preset!("Vocals", "Sibilance Softener", "Works only above 4.5 kHz, quickly: a de-esser that follows the voice", [
        "depth" => F(6.5), "detail" => F(3.0), "attack" => F(1.5), "release" => F(2.0), "max_cut" => F(10.0),
        "used_1" => B(true), "shape_1" => E("Low Cut"), "freq_1" => F(4500.0), "slope_1" => E("36 dB/oct"),
    ]),
    preset!("Vocals", "Boxy Room Vocal", "Clears the boxy build-up between 200 and 800 Hz", [
        "depth" => F(6.0), "detail" => F(3.5), "attack" => F(6.0), "release" => F(5.0),
        "used_1" => B(true), "shape_1" => E("Band Pass"), "freq_1" => F(400.0), "q_1" => F(0.8), "depth_1" => F(3.0),
    ]),
    preset!("Vocals", "Ringing Note Catcher", "Narrow cuts that spare the harmonics and catch only what rings", [
        "depth" => F(7.0), "detail" => F(9.0), "attack" => F(4.0), "release" => F(4.0), "protect_harm" => F(100.0),
    ]),
    // Guitars and keys
    preset!("Instruments", "Acoustic Guitar Boom", "Holds the body resonance down while the strings stay bright", [
        "depth" => F(6.0), "detail" => F(6.0), "attack" => F(5.0), "release" => F(5.0), "attack_low" => F(2.0), "max_cut" => F(9.0),
        "used_1" => B(true), "shape_1" => E("High Cut"), "freq_1" => F(420.0), "slope_1" => E("24 dB/oct"),
    ]),
    preset!("Instruments", "Electric Guitar Fizz", "Takes the whistle and fizz out of driven guitars", [
        "depth" => F(6.0), "detail" => F(7.0), "attack" => F(5.0), "release" => F(4.0),
        "used_1" => B(true), "shape_1" => E("Low Cut"), "freq_1" => F(1800.0), "slope_1" => E("12 dB/oct"),
        "used_2" => B(true), "shape_2" => E("High Shelf"), "freq_2" => F(5000.0), "depth_2" => F(3.0),
    ]),
    preset!("Instruments", "Piano Honk", "Relaxes the hard middle of a close-miked piano", [
        "depth" => F(4.5), "detail" => F(5.0), "attack" => F(6.5), "release" => F(5.0), "protect_trans" => F(40.0),
        "used_1" => B(true), "shape_1" => E("Bell"), "freq_1" => F(1100.0), "depth_1" => F(5.0), "q_1" => F(0.8),
        "used_2" => B(true), "shape_2" => E("Low Cut"), "freq_2" => F(200.0), "slope_2" => E("12 dB/oct"),
    ]),
    preset!("Instruments", "Bass Note Leveler", "Brings uneven bass notes closer together", [
        "depth" => F(5.0), "detail" => F(4.5), "attack" => F(6.0), "release" => F(5.0), "attack_low" => F(1.5), "max_cut" => F(8.0),
        "used_1" => B(true), "shape_1" => E("High Cut"), "freq_1" => F(350.0), "slope_1" => E("24 dB/oct"),
    ]),
    preset!("Instruments", "Strings Silk", "Smooths bowed strings without dulling them", [
        "depth" => F(4.5), "detail" => F(6.5), "attack" => F(5.5), "release" => F(5.0), "protect_harm" => F(30.0),
        "used_1" => B(true), "shape_1" => E("Tilt"), "freq_1" => F(1500.0), "depth_1" => F(6.0),
    ]),
    // Drums
    preset!("Drums", "Overhead Cymbals", "Narrow, stable cuts for ringing cymbals", [
        "depth" => F(6.0), "detail" => F(8.0), "attack" => F(6.0), "release" => F(6.0), "protect_trans" => F(50.0),
        "stereo_mode" => E("M/S"),
        "used_1" => B(true), "shape_1" => E("Low Cut"), "freq_1" => F(1500.0), "slope_1" => E("12 dB/oct"),
    ]),
    preset!("Drums", "Snare Ring", "Shortens the ring after the hit; the hit itself passes", [
        "depth" => F(8.0), "detail" => F(8.5), "attack" => F(3.0), "release" => F(4.0), "protect_trans" => F(90.0),
        "used_1" => B(true), "shape_1" => E("Band Pass"), "freq_1" => F(700.0), "q_1" => F(0.6),
    ]),
    preset!("Drums", "Drum Room Tamer", "Hard mode on a room mic: thick and controlled", [
        "mode" => E("Hard"), "depth" => F(4.5), "detail" => F(4.0), "attack" => F(4.0), "release" => F(3.5), "mix" => F(75.0), "auto_gain" => B(true),
    ]),
    // Mix and master
    preset!("Mix", "Mix Bus Glaze", "Gentle and wide, for a mix that is almost there", [
        "depth" => F(3.0), "detail" => F(3.0), "attack" => F(6.0), "release" => F(5.0), "max_cut" => F(3.0), "stereo_mode" => E("M/S"),
    ]),
    preset!("Mix", "Master De-Harsh", "Linear phase, at most 2 dB, only in the upper mids", [
        "depth" => F(4.0), "detail" => F(4.0), "attack" => F(5.5), "release" => F(5.0), "max_cut" => F(2.0),
        "stereo_mode" => E("M/S"), "linear_phase" => B(true), "quality" => E("High"),
        "used_1" => B(true), "shape_1" => E("Band Pass"), "freq_1" => F(3500.0), "q_1" => F(0.6),
    ]),
    preset!("Mix", "Low End Control", "Limits build-ups below 250 Hz to 4 dB and leaves the rest alone", [
        "depth" => F(5.5), "detail" => F(3.5), "attack" => F(7.0), "release" => F(6.0),
        "used_1" => B(true), "shape_1" => E("High Cut"), "freq_1" => F(250.0), "slope_1" => E("24 dB/oct"), "maxcut_1" => F(4.0),
    ]),
    preset!("Mix", "Make Room for the Vocal", "Send the vocal to the side chain: the music steps back where it sings", [
        "sidechain" => B(true), "depth" => F(5.0), "detail" => F(3.0), "attack" => F(4.0), "release" => F(4.5), "max_cut" => F(6.0),
        "stereo_mode" => E("M/S"), "focus" => F(-60.0),
        "used_1" => B(true), "shape_1" => E("Low Cut"), "freq_1" => F(250.0), "slope_1" => E("12 dB/oct"),
    ]),
    // Sound design
    preset!("Creative", "Hollowed Out", "Hard mode at full depth: strips the tones and leaves the breath", [
        "mode" => E("Hard"), "depth" => F(10.0), "detail" => F(8.0), "attack" => F(1.0), "release" => F(1.0), "auto_gain" => B(true),
    ]),
    preset!("Creative", "Slow Fog", "Deep, slow cuts that drift behind the sound", [
        "mode" => E("Hard"), "depth" => F(8.0), "detail" => F(3.0), "attack" => F(8.0), "release" => F(9.0), "auto_gain" => B(true),
    ]),
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn factory_presets_are_valid() {
        let params = crate::params::SmootherParams::default();
        craft_gui::presets::validate_factory(&params, FACTORY).unwrap();
    }
}
