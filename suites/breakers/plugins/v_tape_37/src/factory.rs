//! Factory presets for V-Tape 37. Parameters that aren't listed load at their defaults (formula
//! F72, 15 ips, nominal bias, Input -9 dB and Output +9 dB, no delay).
//!
//! Input and Output are kept opposite (as Level Link would) unless a preset means to change the
//! level. Delay levels are in percent of the direct signal (50 % = -6 dB).

use craft_gui::presets::{FactoryPreset, Val::*};
use craft_gui::suite::PluginId;

pub const PLUGIN: PluginId = PluginId::new(&breakers_kit::SUITE, "V-Tape 37");

/// Monitoring and quality states that presets never store or change.
pub const NOT_IN_PRESETS: &[&str] = &["bypass", "hq", "meter", "vu_cal"];

pub static FACTORY: &[FactoryPreset] = &[
    FactoryPreset { folder: "", name: "Clean Transfer", description: "The flattest machine: F72, 15 ips, nominal bias, levels for modern mixes", values: &[] },
    FactoryPreset { folder: "", name: "Classic Levels", description: "Input and Output at 0: tape hit the way it was in its day", values: &[("input", F(0.0)), ("output", F(0.0))] },
    FactoryPreset { folder: "Mix", name: "Warm Glue Bus", description: "F67 with a little over-bias: gentle compression and a softer top for a bus", values: &[("formula", E("F67")), ("bias", E("+3 dB")), ("input", F(-4.0)), ("output", F(4.0))] },
    FactoryPreset { folder: "Mix", name: "Grainy Sixties", description: "The early formula at 7.5 ips with some tube saturation", values: &[("formula", E("F62")), ("speed", E("7.5 ips")), ("input", F(-2.0)), ("output", F(2.0)), ("sat", F(6.0))] },
    FactoryPreset { folder: "Mix", name: "Tape Compressed Drums", description: "Drums driven into the tape: rounded transients, no pumping", values: &[("formula", E("F67")), ("speed", E("7.5 ips")), ("input", F(6.0)), ("output", F(-6.0))] },
    FactoryPreset { folder: "Instruments", name: "Smooth Acoustic", description: "Takes the edge off strummed guitar without dulling it", values: &[("bias", E("+3 dB")), ("input", F(-3.0)), ("output", F(3.0))] },
    FactoryPreset { folder: "Instruments", name: "Creamy Electric", description: "A clean electric guitar turned mildly, creamily distorted", values: &[("formula", E("F62")), ("sat", F(12.0)), ("input", F(0.0)), ("output", F(-2.0))] },
    FactoryPreset { folder: "Instruments", name: "Sixties Kick", description: "A kick shaped by the slow tape's head bump and the early formula", values: &[("formula", E("F62")), ("speed", E("7.5 ips")), ("input", F(4.0)), ("output", F(-4.0)), ("sat", F(4.0))] },
    FactoryPreset { folder: "Instruments", name: "Bass Weight", description: "7.5 ips for a firmer low end on bass", values: &[("formula", E("F67")), ("speed", E("7.5 ips")), ("input", F(-2.0)), ("output", F(2.0))] },
    FactoryPreset { folder: "Instruments", name: "Vocal Sheen", description: "15 ips on one track: a subtle sheen and density for vocals", values: &[("tracks", E("2")), ("input", F(-6.0)), ("output", F(6.0))] },
    FactoryPreset { folder: "Delay", name: "Rockabilly Slap", description: "A short, bright-cut slap at -6 dB", values: &[("delay_level_l", F(50.0)), ("delay_level_r", F(50.0)), ("delay_time_l", F(110.0)), ("delay_time_r", F(110.0)), ("delay_hp", F(200.0)), ("delay_lp", F(4000.0))] },
    FactoryPreset { folder: "Delay", name: "Head Distance Slap", description: "The slap of the record-to-playback distance at 7.5 ips", values: &[("delay_level_l", F(35.0)), ("delay_level_r", F(35.0)), ("delay_lp", F(6000.0))] },
    FactoryPreset { folder: "Delay", name: "Tape Echo", description: "Repeats that darken as they go round", values: &[("delay_type", E("Feedback")), ("delay_level_l", F(45.0)), ("delay_level_r", F(45.0)), ("delay_time_l", F(375.0)), ("delay_time_r", F(375.0)), ("delay_hp", F(150.0)), ("delay_lp", F(3500.0))] },
    FactoryPreset { folder: "Delay", name: "Ping-Pong Eighths", description: "Eighth-note repeats bouncing between the sides", values: &[("delay_type", E("Ping-Pong")), ("delay_sync", B(true)), ("delay_note_l", E("1/8")), ("delay_note_r", E("1/8")), ("delay_level_l", F(40.0)), ("delay_level_r", F(40.0)), ("delay_lp", F(5000.0))] },
    FactoryPreset { folder: "Delay", name: "Echo Return", description: "Only the repeats, for an aux return", values: &[("delay_type", E("Feedback")), ("delay_mode", E("Send/Return")), ("delay_level_l", F(40.0)), ("delay_level_r", F(40.0)), ("delay_time_l", F(250.0)), ("delay_time_r", F(260.0)), ("delay_hp", F(300.0)), ("delay_lp", F(4000.0))] },
    FactoryPreset { folder: "Delay", name: "Runaway Loop", description: "Feedback high enough to build up on its own: ride the level", values: &[("delay_type", E("Feedback")), ("delay_level_l", F(85.0)), ("delay_level_r", F(85.0)), ("delay_time_l", F(420.0)), ("delay_time_r", F(420.0)), ("delay_hp", F(120.0)), ("delay_lp", F(2500.0)), ("sat", F(4.0))] },
    FactoryPreset { folder: "Special", name: "Worn Machine", description: "A tired transport on the early formula, hiss included", values: &[("formula", E("F62")), ("speed", E("7.5 ips")), ("wow_depth", F(40.0)), ("flutter_depth", F(30.0)), ("noise", F(0.0))] },
    FactoryPreset { folder: "Special", name: "Seasick", description: "Deep, slow wow", values: &[("wow_depth", F(50.0)), ("wow_rate", F(-20.0)), ("flutter_depth", F(20.0))] },
    FactoryPreset { folder: "Special", name: "Lo-Fi Demo", description: "Hissy, wobbly and saturated", values: &[("formula", E("F62")), ("speed", E("7.5 ips")), ("bias", E("+5 dB")), ("noise", F(6.0)), ("wow_depth", F(20.0)), ("sat", F(10.0)), ("input", F(0.0)), ("output", F(0.0))] },
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn factory_presets_are_valid() {
        let params = crate::params::VTape37Params::default();
        craft_gui::presets::validate_factory(&params, FACTORY).unwrap();
    }
}
