//! Factory presets for Crisper. Parameters that aren't listed load at their defaults.

use craft_gui::presets::{FactoryPreset, Val::*};
use craft_gui::suite::PluginId;

pub const PLUGIN: PluginId = PluginId::new(&birchsound_kit::SUITE, "Crisper");

/// Monitoring states that presets never store or change.
pub const NOT_IN_PRESETS: &[&str] = &["bypass", "delta"];

macro_rules! preset {
    ($folder:literal, $name:literal, $desc:literal, [$($id:literal => $v:expr),* $(,)?]) => {
        FactoryPreset { folder: $folder, name: $name, description: $desc, values: &[$(($id, $v)),*] }
    };
}

pub static FACTORY: &[FactoryPreset] = &[
    preset!("", "Init", "The starting point: everything at its default", []),
    // Vocals
    preset!("Vocals", "Mouth Click Remover", "Takes out small clicks and lip noise, and leaves the notes alone", [
        "depth" => F(8.0), "sensitivity" => F(7.0), "sharpness" => F(6.0), "decay" => F(1.5), "ignore_notes" => F(100.0), "window" => E("Short"), "linear_phase" => B(true),
        "lowcut_on" => B(true), "lowcut_freq" => F(900.0), "lowcut_slope" => E("24 dB/oct"),
    ]),
    preset!("Vocals", "Softer Consonants", "Rounds off hard T and K sounds", [
        "depth" => F(5.0), "sensitivity" => F(5.5), "sharpness" => F(3.0), "decay" => F(3.0), "ignore_notes" => F(60.0),
        "lowcut_on" => B(true), "lowcut_freq" => F(1500.0), "lowcut_slope" => E("12 dB/oct"),
    ]),
    preset!("Vocals", "Pop Catcher", "Holds back the low thump of P and B sounds", [
        "depth" => F(8.0), "sensitivity" => F(6.0), "sharpness" => F(2.5), "decay" => F(5.0), "decay_tilt" => F(-5.0), "window" => E("Long"),
        "highcut_on" => B(true), "highcut_freq" => F(180.0), "highcut_slope" => E("24 dB/oct"),
    ]),
    preset!("Vocals", "Clearer Words", "Lifts consonants so that words cut through", [
        "mode" => E("Boost"), "depth" => F(3.5), "sensitivity" => F(6.0), "sharpness" => F(3.0), "decay" => F(3.5), "clip_safe" => B(true),
        "lowcut_on" => B(true), "lowcut_freq" => F(2000.0), "lowcut_slope" => E("12 dB/oct"),
    ]),
    // Drums
    preset!("Drums", "Snare Crack", "More snap on top, with the body as it was", [
        "mode" => E("Boost"), "depth" => F(5.0), "sensitivity" => F(4.5), "sharpness" => F(2.0), "decay" => F(2.0), "clip_safe" => B(true),
        "on_1" => B(true), "shape_1" => E("Low Shelf"), "freq_1" => F(300.0), "depth_1" => F(-9.0),
        "on_3" => B(true), "freq_3" => F(4500.0), "depth_3" => F(3.0),
    ]),
    preset!("Drums", "Kick Beater", "Brings out the beater and leaves the boom", [
        "mode" => E("Boost"), "depth" => F(6.0), "sensitivity" => F(4.0), "sharpness" => F(3.0), "decay" => F(1.5), "clip_safe" => B(true),
        "lowcut_on" => B(true), "lowcut_freq" => F(1200.0), "lowcut_slope" => E("12 dB/oct"),
    ]),
    preset!("Drums", "Bigger Drum Bus", "Hits that open up and take their time to fall back", [
        "mode" => E("Boost"), "depth" => F(4.0), "sensitivity" => F(4.5), "sharpness" => F(1.5), "decay" => F(5.5), "decay_tilt" => F(-3.0), "clip_safe" => B(true),
    ]),
    preset!("Drums", "Tame the Sticks", "Moves drums back by softening the stick sound", [
        "depth" => F(4.5), "sensitivity" => F(5.0), "sharpness" => F(1.5), "decay" => F(3.5),
        "shape_3" => E("High Shelf"), "freq_3" => F(3000.0), "depth_3" => F(4.0),
    ]),
    preset!("Drums", "Snap Up, Click Down", "Raises the attack at 200 Hz and cuts the click above 7 kHz", [
        "mode" => E("Boost"), "depth" => F(5.0), "sensitivity" => F(4.5), "sharpness" => F(2.0), "decay" => F(2.5), "clip_safe" => B(true),
        "freq_1" => F(200.0), "depth_1" => F(3.0),
        "shape_3" => E("High Shelf"), "freq_3" => F(7000.0), "flip_3" => B(true),
    ]),
    // Instruments
    preset!("Instruments", "Acoustic Pick Softener", "Less pick, same strings", [
        "depth" => F(5.0), "sensitivity" => F(6.0), "sharpness" => F(5.0), "decay" => F(2.5), "ignore_notes" => F(50.0),
        "lowcut_on" => B(true), "lowcut_freq" => F(1500.0), "lowcut_slope" => E("12 dB/oct"),
    ]),
    preset!("Instruments", "Piano Hammers", "More touch on a dull piano", [
        "mode" => E("Boost"), "depth" => F(4.0), "sensitivity" => F(5.5), "sharpness" => F(7.0), "decay" => F(3.5), "window" => E("Long"), "clip_safe" => B(true),
        "shape_3" => E("High Shelf"), "freq_3" => F(2000.0), "depth_3" => F(4.0),
    ]),
    preset!("Instruments", "Mellow Keys", "Rounds off hard keys without dulling the notes", [
        "depth" => F(4.0), "sensitivity" => F(5.0), "sharpness" => F(7.0), "decay" => F(4.0), "window" => E("Long"),
    ]),
    preset!("Instruments", "Bass Fingers", "Finger and fret noise steps back", [
        "depth" => F(6.0), "sensitivity" => F(6.5), "sharpness" => F(4.0), "decay" => F(2.0),
        "lowcut_on" => B(true), "lowcut_freq" => F(700.0), "lowcut_slope" => E("24 dB/oct"),
    ]),
    // Mix and master
    preset!("Mix", "Mix Bus Life", "A little attack back into a flat mix", [
        "mode" => E("Boost"), "depth" => F(1.5), "sensitivity" => F(5.0), "sharpness" => F(3.0), "decay" => F(3.0), "quality" => E("High"), "clip_safe" => B(true),
    ]),
    preset!("Mix", "Ease the Peaks", "Shaves the sharpest hits before a limiter", [
        "depth" => F(2.0), "sensitivity" => F(3.5), "sharpness" => F(2.5), "decay" => F(2.0), "quality" => E("High"),
    ]),
    preset!("Mix", "Wide Sparkle", "Raises the attack of the sides only", [
        "mode" => E("Boost"), "depth" => F(3.0), "sensitivity" => F(5.5), "sharpness" => F(3.5), "decay" => F(3.0), "stereo_mode" => E("M/S"), "link" => F(0.0), "focus" => F(100.0), "clip_safe" => B(true),
        "lowcut_on" => B(true), "lowcut_freq" => F(1500.0), "lowcut_slope" => E("12 dB/oct"),
    ]),
    // Sound design
    preset!("Creative", "No Attack", "Everything fades in: hits turn into pads", [
        "depth" => F(10.0), "sensitivity" => F(8.0), "sharpness" => F(1.0), "decay" => F(7.5), "decay_tilt" => F(0.0),
    ]),
    preset!("Creative", "Splinters", "Narrow, long boosts that ring after every hit", [
        "mode" => E("Boost"), "depth" => F(8.0), "sensitivity" => F(7.0), "sharpness" => F(10.0), "decay" => F(7.5), "decay_tilt" => F(3.0), "window" => E("Long"), "auto_gain" => B(true), "clip_safe" => B(true),
    ]),
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn factory_presets_are_valid() {
        let params = crate::params::CrisperParams::default();
        craft_gui::presets::validate_factory(&params, FACTORY).unwrap();
    }
}
