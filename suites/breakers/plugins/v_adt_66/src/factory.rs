//! Factory presets for V-ADT 66. Parameters that aren't listed load at their defaults.
//!
//! The classic double sits 10-15 ms ahead of or behind the source with a few ms of random LFO;
//! flanging lives between 0 and 5 ms with a slow sweep, and phasing is the same with one path
//! inverted.

use craft_gui::presets::{FactoryPreset, Val::*};
use craft_gui::suite::PluginId;

pub const PLUGIN: PluginId = PluginId::new(&breakers_kit::SUITE, "V-ADT 66");

/// Monitoring states that presets never store or change.
pub const NOT_IN_PRESETS: &[&str] = &["bypass", "monitor"];

pub static FACTORY: &[FactoryPreset] = &[
    FactoryPreset { folder: "Doubles", name: "Classic Double Ahead", description: "The double 12 ms ahead, gently wandering, panned wide", values: &[("position", F(-12.0)), ("lfo_shape", E("Random")), ("lfo_range", F(4.0)), ("lfo_rate", F(0.5)), ("src_pan", F(-100.0)), ("adt_pan", F(100.0))] },
    FactoryPreset { folder: "Doubles", name: "Classic Double Behind", description: "The double 13 ms behind, gently wandering, panned wide", values: &[("position", F(13.0)), ("lfo_shape", E("Random")), ("lfo_range", F(4.0)), ("lfo_rate", F(0.5)), ("src_pan", F(-100.0)), ("adt_pan", F(100.0))] },
    FactoryPreset { folder: "Doubles", name: "Centered Double", description: "Both on top of each other: the distinctive, slightly unnatural sound", values: &[("position", F(14.0)), ("lfo_range", F(3.0)), ("src_pan", F(0.0)), ("adt_pan", F(0.0)), ("adt_level", F(-2.0))] },
    FactoryPreset { folder: "Doubles", name: "Three Takes", description: "Source in the middle, a double either side", values: &[("adt2", B(true)), ("position", F(12.0)), ("position2", F(-14.0)), ("lfo_range", F(4.0)), ("src_pan", F(0.0)), ("adt_pan", F(-100.0)), ("adt2_pan", F(100.0)), ("adt_level", F(-3.0)), ("adt2_level", F(-3.0))] },
    FactoryPreset { folder: "Doubles", name: "Driven Double", description: "Both machines pushed into tape saturation", values: &[("position", F(-11.0)), ("lfo_range", F(4.0)), ("src_drive", F(18.0)), ("adt_drive", F(22.0)), ("src_pan", F(-80.0)), ("adt_pan", F(80.0))] },
    FactoryPreset { folder: "Doubles", name: "Live Double", description: "Zero latency for the stage: the double plays 14 ms behind", values: &[("live", B(true)), ("position", F(14.0)), ("lfo_range", F(3.0)), ("src_pan", F(-70.0)), ("adt_pan", F(70.0))] },
    FactoryPreset { folder: "Delays", name: "Tape Slap", description: "A short tape slap behind the source", values: &[("position", F(38.0)), ("lfo_on", B(false)), ("adt_level", F(-5.0)), ("adt_drive", F(12.0)), ("src_pan", F(0.0)), ("adt_pan", F(0.0))] },
    FactoryPreset { folder: "Flanging", name: "Tape Flange", description: "A slow sweep between 0.5 and 4.5 ms, both in the center", values: &[("position", F(2.5)), ("lfo_shape", E("Sine")), ("lfo_range", F(2.0)), ("lfo_rate", F(0.12)), ("src_pan", F(0.0)), ("adt_pan", F(0.0))] },
    FactoryPreset { folder: "Flanging", name: "Synced Flange", description: "One sweep every four bars, locked to the song", values: &[("position", F(2.5)), ("lfo_shape", E("Triangle")), ("lfo_range", F(2.0)), ("lfo_sync", B(true)), ("lfo_bars", E("4")), ("src_pan", F(0.0)), ("adt_pan", F(0.0))] },
    FactoryPreset { folder: "Flanging", name: "Tape Phasing", description: "The double inverted: deep, ducking sweeps through zero", values: &[("position", F(1.5)), ("lfo_shape", E("Triangle")), ("lfo_range", F(1.0)), ("lfo_rate", F(0.15)), ("adt_phase", B(true)), ("src_pan", F(0.0)), ("adt_pan", F(0.0))] },
    FactoryPreset { folder: "Special", name: "Tape Vibrato", description: "The source muted and only the wobbling machine heard", values: &[("position", F(5.0)), ("lfo_shape", E("Sine")), ("lfo_range", F(1.0)), ("lfo_rate", F(5.0)), ("src_mute", B(true)), ("adt_pan", F(0.0))] },
    FactoryPreset { folder: "Special", name: "Hand Ridden", description: "No LFO: ride the Varispeed yourself, in Touch mode", values: &[("position", F(-12.0)), ("lfo_on", B(false)), ("vs_mode", E("Touch")), ("vs_range", F(8.0)), ("src_pan", F(-100.0)), ("adt_pan", F(100.0))] },
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn factory_presets_are_valid() {
        let params = crate::params::VAdt66Params::default();
        craft_gui::presets::validate_factory(&params, FACTORY).unwrap();
    }
}
