//! Factory presets for V-Master 410. Parameters that aren't listed load at their defaults.
//!
//! Mastering presets follow the console's usual practice: Modern or Original at Recovery 3 to
//! 5, Ratio 30-40 and Mix 40-50, with the side-chain high-pass between 120 and 200 Hz.

use craft_gui::presets::{FactoryPreset, Val::*};
use craft_gui::suite::PluginId;

pub const PLUGIN: PluginId = PluginId::new(&breakers_kit::SUITE, "V-Master 410");

/// Monitoring and engine states that presets never store or change.
pub const NOT_IN_PRESETS: &[&str] = &["bypass", "live", "monitor", "meter_src", "ppm_hold"];

/// A preset's values: plain ids first, then after `;` the per-side ids that go to both sides
/// (`"lim_ratio"` sets `a_lim_ratio` and `b_lim_ratio`).
macro_rules! values {
    ($($id:literal => $v:expr),* $(,)? ; $($sid:literal => $sv:expr),* $(,)?) => {
        &[$(($id, $v),)* $((concat!("a_", $sid), $sv), (concat!("b_", $sid), $sv),)*]
    };
}

pub static FACTORY: &[FactoryPreset] = &[
    FactoryPreset { folder: "", name: "Clean Console", description: "Every module on at unity: the console's path with nothing dialed in", values: values!("in_on" => B(true), "tone_on" => B(true), "lim_on" => B(true), "flt_on" => B(true); "lim_ratio" => F(1.0)) },
    FactoryPreset {
        folder: "Mastering",
        name: "Gentle Glue",
        description: "Original curve, slow recovery, half wet: holds a mix together without squashing it",
        values: values!("lim_on" => B(true), "lim_type" => E("Original"), "sc_on" => B(true); "lim_rec" => F(4.0), "lim_ratio" => F(35.0), "lim_mix" => F(45.0), "sc_hp_on" => B(true), "sc_hp" => F(150.0)),
    },
    FactoryPreset {
        folder: "Mastering",
        name: "Modern Master",
        description: "Modern curve with a touch of weight and air and a 40 Hz clean-up",
        values: values!("tone_on" => B(true), "lim_on" => B(true), "flt_on" => B(true), "lim_type" => E("Modern"), "sc_on" => B(true); "t1_freq" => F(2.0), "t1_gain" => F(1.0), "t4_freq" => F(3.0), "t4_gain" => F(1.5), "lim_rec" => F(3.0), "lim_ratio" => F(40.0), "lim_mix" => F(50.0), "sc_hp_on" => B(true), "sc_hp" => F(140.0), "flt_hp" => F(1.0)),
    },
    FactoryPreset {
        folder: "Mastering",
        name: "Upbeat Master",
        description: "Recovery 3 keeps up with busy, fast songs",
        values: values!("lim_on" => B(true), "lim_type" => E("Modern"), "sc_on" => B(true); "lim_rec" => F(3.0), "lim_ratio" => F(38.0), "lim_mix" => F(45.0), "sc_hp_on" => B(true), "sc_hp" => F(180.0)),
    },
    FactoryPreset {
        folder: "Mastering",
        name: "Ballad Master",
        description: "Recovery 5 breathes with slower songs",
        values: values!("lim_on" => B(true), "lim_type" => E("Modern"), "sc_on" => B(true); "lim_rec" => F(5.0), "lim_ratio" => F(32.0), "lim_mix" => F(50.0), "sc_hp_on" => B(true), "sc_hp" => F(120.0)),
    },
    FactoryPreset {
        folder: "Mastering",
        name: "Dense and Forward",
        description: "The hard Limit knee at full mix: dense and forward (transients still poke through)",
        values: values!("lim_on" => B(true), "lim_type" => E("Limit"), "sc_on" => B(true); "lim_rec" => F(2.0), "lim_ratio" => F(70.0), "lim_makeup" => F(1.0), "sc_hp_on" => B(true), "sc_hp" => F(100.0)),
    },
    FactoryPreset {
        folder: "Mastering",
        name: "Vinyl Transfer",
        description: "Tamed lows and highs for a lacquer-friendly cut, gently held together",
        values: values!("in_on" => B(true), "lim_on" => B(true), "flt_on" => B(true), "lim_type" => E("Original"); "in_tape" => E("IEC>NAB 15"), "lim_rec" => F(4.0), "lim_ratio" => F(25.0), "lim_mix" => F(60.0), "flt_hp" => F(1.0), "flt_lp" => F(3.0)),
    },
    FactoryPreset { folder: "Tone", name: "Air and Weight", description: "Low and high shelves lifted: fuller and more open", values: values!("tone_on" => B(true); "t1_freq" => F(1.0), "t1_gain" => F(2.0), "t4_freq" => F(4.0), "t4_gain" => F(2.5)) },
    FactoryPreset {
        folder: "Tone",
        name: "Mid Presence",
        description: "The presence bell forward and a little low-mid cloud cleared",
        values: values!("tone_on" => B(true), "flt_on" => B(true); "t2_freq" => F(1.0), "t2_shape" => E("Blunt"), "t2_gain" => F(-1.5), "flt_pres" => F(4.0), "flt_pres_gain" => F(2.0)),
    },
    FactoryPreset { folder: "Tone", name: "De-Mud", description: "A medium cut where boxiness lives", values: values!("tone_on" => B(true); "t2_freq" => F(2.0), "t2_gain" => F(-2.5)) },
    FactoryPreset { folder: "Tone", name: "Tape Color 15 ips", description: "The tape equalizer's brighter, fuller curve as an effect", values: values!("in_on" => B(true); "in_tape" => E("NAB>IEC 15")) },
    FactoryPreset {
        folder: "Stereo",
        name: "Wider Image",
        description: "Spreader up and the sides' top end lifted in M/S",
        values: values!("tone_on" => B(true), "tone_mode" => E("M/S"), "tone_link" => B(false), "spread" => F(2.5), "b_t4_freq" => F(3.0), "b_t4_gain" => F(2.0);),
    },
    FactoryPreset {
        folder: "Stereo",
        name: "Mono Bass",
        description: "The sides high-passed at 110 Hz in M/S: lows stay centered",
        values: values!("flt_on" => B(true), "flt_mode" => E("M/S"), "flt_link" => B(false), "b_flt_hp" => F(4.0);),
    },
    FactoryPreset { folder: "Stereo", name: "Phase Rescue", description: "One side turned 90 degrees against the other, for out-of-phase recordings", values: values!("in_on" => B(true), "phase" => E("L+90");) },
    FactoryPreset {
        folder: "Mixing",
        name: "Drum Bus Grit",
        description: "The diode curve driven hard and blended in, with some snap on top",
        values: values!("lim_on" => B(true), "flt_on" => B(true), "lim_type" => E("Original"), "lim_mode" => E("Duo"); "lim_rec" => F(2.0), "lim_ratio" => F(80.0), "lim_mix" => F(40.0), "lim_makeup" => F(1.0), "flt_pres" => F(5.0), "flt_pres_gain" => F(1.5)),
    },
    FactoryPreset {
        folder: "Mixing",
        name: "Vocal Leveler",
        description: "Modern curve on a vocal, deaf to the low end and less touchy to sibilance",
        values: values!("lim_on" => B(true), "lim_type" => E("Modern"), "sc_on" => B(true); "lim_rec" => F(4.0), "lim_ratio" => F(45.0), "sc_hp_on" => B(true), "sc_hp" => F(120.0), "sc_bell_on" => B(true), "sc_bell" => F(6000.0), "sc_bell_gain" => F(-8.0)),
    },
    FactoryPreset {
        folder: "Mixing",
        name: "Bass Smoother",
        description: "Slow diode leveling with some low-mid body and the fizz rolled off",
        values: values!("tone_on" => B(true), "lim_on" => B(true), "flt_on" => B(true), "lim_type" => E("Original"); "t1_freq" => F(3.0), "t1_shape" => E("Medium"), "t1_gain" => F(1.5), "lim_rec" => F(5.0), "lim_ratio" => F(50.0), "flt_lp" => F(1.0)),
    },
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn factory_presets_are_valid() {
        let params = crate::params::VMaster410Params::default();
        craft_gui::presets::validate_factory(&params, FACTORY).unwrap();
    }
}
