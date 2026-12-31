//! Factory presets for Fuller. Parameters that aren't listed load at their defaults.

use craft_gui::presets::{FactoryPreset, Val::*};
use craft_gui::suite::PluginId;

pub const PLUGIN: PluginId = PluginId::new(&birchsound_kit::SUITE, "Fuller");

/// Monitoring states that presets never store or change.
pub const NOT_IN_PRESETS: &[&str] = &["bypass", "delta", "freeze", "sc_listen"];

macro_rules! preset {
    ($folder:literal, $name:literal, $desc:literal, [$($id:literal => $v:expr),* $(,)?]) => {
        FactoryPreset { folder: $folder, name: $name, description: $desc, values: &[$(($id, $v)),*] }
    };
}

pub static FACTORY: &[FactoryPreset] = &[
    preset!("", "Init", "The starting point: even tone, everything else at its default", []),
    // Vocals
    preset!("Vocals", "Warm and Present", "A fuller chest and a clear top, with less in between", [
        "amount" => F(6.0), "level_1" => F(2.0), "level_2" => F(-1.5), "freq_2" => F(450.0), "level_3" => F(1.5), "level_4" => F(3.0), "low_cut" => F(75.0),
    ]),
    preset!("Vocals", "Steady Spoken Word", "Evens out a voice that moves around the microphone", [
        "amount" => F(6.5), "attack" => F(5.0), "release" => F(5.0), "level_3" => F(1.0), "noise_guard" => F(70.0), "low_cut" => F(80.0), "auto_gain" => B(true),
    ]),
    preset!("Vocals", "Up Front Vocal", "Squashed and close, for a voice that has to sit on top", [
        "amount" => F(8.5), "attack" => F(3.0), "release" => F(3.5), "level_2" => F(-1.5), "level_3" => F(2.5), "level_4" => F(3.0), "noise_guard" => F(60.0), "low_cut" => F(90.0), "auto_gain" => B(true),
    ]),
    preset!("Vocals", "Air Without Edge", "Opens the top and holds the harsh range back", [
        "amount" => F(5.5), "level_3" => F(-3.0), "freq_3" => F(3200.0), "level_4" => F(4.0), "freq_4" => F(12_000.0), "attack" => F(2.5),
    ]),
    // Instruments
    preset!("Instruments", "Woody Acoustic", "Body and strings in balance, without the boom", [
        "amount" => F(5.5), "level_1" => F(-2.0), "freq_1" => F(160.0), "level_2" => F(1.0), "level_4" => F(2.5), "protect_trans" => F(30.0),
    ]),
    preset!("Instruments", "Thicker Electric Guitar", "Fills out thin guitars and calms the bite", [
        "amount" => F(6.0), "level_2" => F(3.0), "freq_2" => F(320.0), "level_3" => F(-2.0), "freq_3" => F(3500.0), "range_low" => F(90.0),
    ]),
    preset!("Instruments", "Even Bass", "Every note with the same weight, and enough mids to hear it", [
        "amount" => F(6.5), "attack" => F(5.0), "release" => F(5.5), "level_1" => F(1.5), "freq_1" => F(80.0), "level_3" => F(1.0), "max_boost" => F(6.0),
    ]),
    preset!("Instruments", "Open Piano", "Clears the middle of a piano, at the finer resolution", [
        "amount" => F(5.0), "quality" => E("High"), "level_2" => F(-2.0), "freq_2" => F(380.0), "level_4" => F(2.5), "attack" => F(5.0), "release" => F(6.0),
    ]),
    preset!("Instruments", "Wide Synth Glow", "Warm in the middle, bright at the sides", [
        "amount" => F(6.0), "stereo_mode" => E("M/S Split"), "level_1" => F(2.0), "level_4" => F(-0.5), "level_b_1" => F(-3.0), "level_b_4" => F(4.5),
    ]),
    // Drums
    preset!("Drums", "Punchy Drum Bus", "Weight and snap; the hits themselves stay untouched", [
        "amount" => F(6.0), "protect_trans" => F(80.0), "level_1" => F(2.5), "freq_1" => F(70.0), "level_2" => F(-2.5), "level_4" => F(2.0), "attack" => F(5.0),
    ]),
    preset!("Drums", "Parallel Drum Squash", "Hard squash mixed under the dry drums", [
        "amount" => F(10.0), "attack" => F(2.0), "release" => F(3.0), "level_1" => F(1.5), "level_4" => F(2.0), "auto_gain" => B(true), "mix" => F(35.0),
    ]),
    preset!("Drums", "Silky Overheads", "Smooth cymbals; the drums below 400 Hz are left alone", [
        "amount" => F(6.0), "range_low" => F(400.0), "level_3" => F(-2.0), "level_4" => F(1.5), "protect_trans" => F(50.0), "attack" => F(5.0), "release" => F(6.0),
    ]),
    // Mix and master
    preset!("Mix", "Mix Bus Lift", "Gentle warmth and air, never more than 2 dB", [
        "amount" => F(4.5), "quality" => E("High"), "level_1" => F(1.5), "freq_1" => F(90.0), "level_4" => F(2.0), "freq_4" => F(11_000.0), "attack" => F(6.0), "release" => F(6.5), "max_boost" => F(2.0), "max_cut" => F(2.0),
    ]),
    preset!("Mix", "Master Balance", "Slow and small corrections for a finished mix", [
        "amount" => F(3.0), "quality" => E("High"), "attack" => F(7.0), "release" => F(8.0), "max_boost" => F(1.5), "max_cut" => F(1.5), "auto_gain" => B(true),
    ]),
    preset!("Mix", "Edges Only", "Works on the lows and highs and leaves the middle as it is", [
        "amount" => F(5.0), "range_exclude" => B(true), "range_low" => F(180.0), "range_high" => F(5000.0), "level_1" => F(1.0), "level_4" => F(1.5), "max_boost" => F(3.0), "max_cut" => F(4.0),
    ]),
    // Sound design
    preset!("Creative", "Flattened", "Everything at the same loudness: dense, bright and close", [
        "amount" => F(10.0), "attack" => F(0.5), "release" => F(0.5), "level_4" => F(3.0), "noise_guard" => F(10.0), "auto_gain" => B(true),
    ]),
    preset!("Creative", "Telephone Pull", "Gathers everything into the middle", [
        "amount" => F(8.0), "level_1" => F(-10.0), "level_2" => F(4.0), "freq_2" => F(900.0), "level_3" => F(6.0), "freq_3" => F(1600.0), "level_4" => F(-10.0), "low_cut" => F(250.0), "high_cut" => F(4500.0), "auto_gain" => B(true),
    ]),
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn factory_presets_are_valid() {
        let params = crate::params::FullerParams::default();
        craft_gui::presets::validate_factory(&params, FACTORY).unwrap();
    }
}
