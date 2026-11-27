//! Factory presets for B-Reverb. Parameters that aren't listed load at their defaults.
//!
//! Based on common published starting points: halls around 2-3.5 s with 30-60 ms pre-delay
//! (longer pre-delay keeps vocals clear), rooms under about 1.2 s with strong early
//! reflections, plates dense and bright with no early reflections, low cuts on the tail to
//! avoid mud, and high frequencies decaying faster than the mids as in real spaces.
//! Presets are fully wet for use on an aux send unless the name says otherwise.

use craft_gui::presets::{FactoryPreset, Val::*};
use craft_gui::suite::PluginId;

pub const PLUGIN: PluginId = PluginId::new(&breakers_kit::SUITE, "B-Reverb");

/// Monitoring states that presets never store or change.
pub const NOT_IN_PRESETS: &[&str] = &["bypass"];

pub static FACTORY: &[FactoryPreset] = &[
    // Halls
    FactoryPreset {
        folder: "Halls",
        name: "Concert Hall",
        description: "A natural, even hall for orchestral and acoustic music",
        values: &[("time", F(2.4)), ("predelay", F(30.0)), ("er_select", F(7.0)), ("size", F(1.3)), ("buildup", F(0.04)), ("balance", F(70.0)), ("lf_ratio", F(1.2)), ("hf_ratio", F(0.7)), ("hs_freq", F(6000.0)), ("hs_gain", F(-9.0))],
    },
    FactoryPreset {
        folder: "Halls",
        name: "Large Hall",
        description: "Big and slow to build, for pads and ballads",
        values: &[("time", F(3.5)), ("predelay", F(40.0)), ("er_select", F(8.0)), ("size", F(1.6)), ("buildup", F(0.08)), ("balance", F(72.0)), ("hf_ratio", F(0.65)), ("hs_freq", F(5000.0)), ("hs_gain", F(-10.0))],
    },
    FactoryPreset {
        folder: "Halls",
        name: "Vocal Hall",
        description: "60 ms pre-delay keeps the words clear; low end cut to avoid mud",
        values: &[("time", F(2.2)), ("predelay", F(60.0)), ("er_select", F(6.0)), ("balance", F(75.0)), ("ls_on", B(true)), ("ls_freq", F(250.0)), ("ls_gain", F(-8.0)), ("hs_freq", F(5000.0)), ("hs_gain", F(-12.0)), ("hf_ratio", F(0.75))],
    },
    FactoryPreset {
        folder: "Halls",
        name: "Ducked Vocal Hall",
        description: "The hall steps back while the singer sings and blooms in the gaps",
        values: &[("time", F(2.6)), ("predelay", F(50.0)), ("er_select", F(6.0)), ("balance", F(75.0)), ("ls_on", B(true)), ("ls_freq", F(250.0)), ("ls_gain", F(-8.0)), ("hs_freq", F(5500.0)), ("hs_gain", F(-10.0)), ("dyn_on", B(true)), ("dyn_mode", E("Duck")), ("dyn_thresh", F(-34.0)), ("dyn_recovery", F(450.0))],
    },
    FactoryPreset {
        folder: "Halls",
        name: "Bright Hall",
        description: "An airy hall with long highs",
        values: &[("time", F(2.6)), ("predelay", F(25.0)), ("er_select", F(7.0)), ("hf_ratio", F(0.95)), ("hs_freq", F(10_000.0)), ("hs_gain", F(-3.0)), ("er_gain", F(-6.0))],
    },
    FactoryPreset {
        folder: "Halls",
        name: "Dark Hall",
        description: "Warm and distant, the highs fade fast",
        values: &[("time", F(3.0)), ("predelay", F(35.0)), ("er_select", F(8.0)), ("lf_ratio", F(1.4)), ("hf_ratio", F(0.5)), ("hs_freq", F(3000.0)), ("hs_gain", F(-18.0)), ("er_gain", F(-30.0))],
    },
    // Rooms
    FactoryPreset {
        folder: "Rooms",
        name: "Drum Room",
        description: "A punchy live room with strong early reflections",
        values: &[("time", F(0.8)), ("predelay", F(5.0)), ("er_select", F(4.0)), ("size", F(0.8)), ("buildup", F(0.005)), ("balance", F(55.0)), ("hs_freq", F(7000.0)), ("hs_gain", F(-6.0)), ("er_gain", F(-10.0))],
    },
    FactoryPreset {
        folder: "Rooms",
        name: "Small Room",
        description: "Tight and close, adds space without length",
        values: &[("time", F(0.5)), ("predelay", F(3.0)), ("er_select", F(3.0)), ("size", F(0.7)), ("buildup", F(0.003)), ("balance", F(50.0)), ("hs_freq", F(6000.0)), ("hs_gain", F(-8.0))],
    },
    FactoryPreset {
        folder: "Rooms",
        name: "Studio Live Room",
        description: "A medium wooden room",
        values: &[("time", F(1.1)), ("predelay", F(8.0)), ("er_select", F(5.0)), ("balance", F(60.0)), ("lf_ratio", F(1.1)), ("hf_ratio", F(0.8)), ("hs_freq", F(6500.0)), ("hs_gain", F(-7.0))],
    },
    FactoryPreset {
        folder: "Rooms",
        name: "Vocal Booth (Insert)",
        description: "A hint of room on the track itself (30 % wet)",
        values: &[("time", F(0.3)), ("predelay", F(0.0)), ("er_select", F(2.0)), ("size", F(0.6)), ("balance", F(45.0)), ("mix", F(30.0)), ("hs_freq", F(6000.0)), ("hs_gain", F(-6.0))],
    },
    FactoryPreset {
        folder: "Rooms",
        name: "Ambience",
        description: "Mostly early reflections: width and depth with almost no tail",
        values: &[("time", F(0.4)), ("predelay", F(0.0)), ("er_select", F(1.0)), ("size", F(0.9)), ("balance", F(30.0)), ("er_gain", F(-12.0))],
    },
    FactoryPreset {
        folder: "Rooms",
        name: "Glue Room (Insert)",
        description: "A short, low-level room to put a bus in one space (12 % wet)",
        values: &[("time", F(0.6)), ("predelay", F(4.0)), ("er_select", F(4.0)), ("balance", F(60.0)), ("mix", F(12.0)), ("ls_on", B(true)), ("ls_freq", F(200.0)), ("ls_gain", F(-12.0)), ("hs_freq", F(6000.0)), ("hs_gain", F(-8.0))],
    },
    // Plates
    FactoryPreset {
        folder: "Plates",
        name: "Vocal Plate",
        description: "The classic dense, bright vocal plate",
        values: &[("time", F(1.8)), ("predelay", F(20.0)), ("buildup", F(0.0)), ("balance", F(100.0)), ("hf_ratio", F(0.9)), ("ls_on", B(true)), ("ls_freq", F(200.0)), ("ls_gain", F(-10.0)), ("hs_freq", F(9000.0)), ("hs_gain", F(-4.0))],
    },
    FactoryPreset {
        folder: "Plates",
        name: "Snare Plate",
        description: "Short and splashy for snares and claps",
        values: &[("time", F(1.2)), ("predelay", F(10.0)), ("buildup", F(0.0)), ("balance", F(100.0)), ("hf_ratio", F(0.85)), ("ls_on", B(true)), ("ls_freq", F(300.0)), ("ls_gain", F(-12.0)), ("hs_freq", F(10_000.0)), ("hs_gain", F(-3.0))],
    },
    FactoryPreset {
        folder: "Plates",
        name: "Bright Plate",
        description: "Long and shimmering",
        values: &[("time", F(2.5)), ("predelay", F(15.0)), ("buildup", F(0.0)), ("balance", F(100.0)), ("hf_ratio", F(1.0)), ("hs_on", B(false))],
    },
    FactoryPreset {
        folder: "Plates",
        name: "Dark Plate",
        description: "A warm plate that stays behind the mix",
        values: &[("time", F(2.0)), ("predelay", F(20.0)), ("buildup", F(0.0)), ("balance", F(100.0)), ("hf_ratio", F(0.6)), ("hs_freq", F(4000.0)), ("hs_gain", F(-15.0))],
    },
    // Chambers and churches
    FactoryPreset {
        folder: "Chambers & Churches",
        name: "Echo Chamber",
        description: "A reflective concrete chamber",
        values: &[("time", F(1.6)), ("predelay", F(12.0)), ("er_select", F(6.0)), ("size", F(1.1)), ("balance", F(62.0)), ("hf_ratio", F(0.85)), ("er_gain", F(-8.0)), ("hs_freq", F(7000.0)), ("hs_gain", F(-6.0))],
    },
    FactoryPreset {
        folder: "Chambers & Churches",
        name: "Church",
        description: "Stone walls and a long, rich decay",
        values: &[("time", F(4.0)), ("predelay", F(45.0)), ("er_select", F(9.0)), ("size", F(1.6)), ("buildup", F(0.1)), ("lf_ratio", F(1.3)), ("hf_ratio", F(0.6)), ("hs_freq", F(4500.0)), ("hs_gain", F(-10.0))],
    },
    FactoryPreset {
        folder: "Chambers & Churches",
        name: "Cathedral",
        description: "Huge and slow: six seconds of stone",
        values: &[("time", F(6.0)), ("predelay", F(60.0)), ("er_select", F(9.0)), ("size", F(2.0)), ("buildup", F(0.2)), ("lf_ratio", F(1.4)), ("hf_ratio", F(0.55)), ("hs_freq", F(4000.0)), ("hs_gain", F(-12.0))],
    },
    // Nonlinear
    FactoryPreset {
        folder: "Nonlinear",
        name: "Gated Snare",
        description: "Full level, then cut off: the 80s gated drum sound",
        values: &[("time", F(0.6)), ("predelay", F(0.0)), ("x_time", F(85.0)), ("x_gain", F(-6.0)), ("buildup", F(0.005)), ("er_select", F(2.0)), ("lf_ratio", F(1.0)), ("hf_ratio", F(1.0)), ("balance", F(80.0)), ("hs_freq", F(8000.0)), ("hs_gain", F(-6.0))],
    },
    FactoryPreset {
        folder: "Nonlinear",
        name: "Reverse Swell",
        description: "The tail swells up instead of decaying",
        values: &[("time", F(1.5)), ("predelay", F(0.0)), ("reverse", B(true)), ("balance", F(100.0)), ("hs_freq", F(6000.0)), ("hs_gain", F(-8.0))],
    },
    FactoryPreset {
        folder: "Nonlinear",
        name: "Ghost Build",
        description: "A slow, haunting 1.2 s build-up",
        values: &[("time", F(3.5)), ("buildup", F(1.2)), ("size", F(2.0)), ("balance", F(85.0)), ("hf_ratio", F(0.7))],
    },
    FactoryPreset {
        folder: "Nonlinear",
        name: "Bloom",
        description: "The tail grows before it fades",
        values: &[("time", F(2.8)), ("x_time", F(35.0)), ("x_gain", F(6.0)), ("buildup", F(0.15)), ("balance", F(80.0)), ("output", F(-6.0))],
    },
    // Special
    FactoryPreset {
        folder: "Special",
        name: "Sparse Echoes",
        description: "Low density: a cloud of individual echoes",
        values: &[("time", F(2.5)), ("density", F(15.0)), ("balance", F(80.0))],
    },
    FactoryPreset {
        folder: "Special",
        name: "Vintage Digital",
        description: "A 12-bit box with a hot input",
        values: &[("time", F(2.0)), ("digital", E("12 bit")), ("drive", F(30.0)), ("analog", B(true)), ("hs_freq", F(7000.0)), ("hs_gain", F(-12.0))],
    },
    FactoryPreset {
        folder: "Special",
        name: "8-Bit Space",
        description: "Crunchy, quantized reverb",
        values: &[("time", F(1.8)), ("digital", E("8 bit")), ("balance", F(85.0))],
    },
    FactoryPreset {
        folder: "Special",
        name: "Filter Sweep Verb",
        description: "The tail opens up, then closes over its decay",
        values: &[("time", F(3.0)), ("tf_mode", E("Envelope")), ("rf_f1", F(300.0)), ("rf_f2", F(8000.0)), ("rf_q", F(3.0)), ("env_attack", F(15.0)), ("env_decay", F(55.0)), ("hs_on", B(false))],
    },
    FactoryPreset {
        folder: "Special",
        name: "Wobble Verb",
        description: "A resonant filter wobbling through the tail",
        values: &[("time", F(3.0)), ("tf_mode", E("LFO")), ("lfo_rate", F(1.5)), ("rf_f1", F(400.0)), ("rf_f2", F(5000.0)), ("rf_q", F(4.0)), ("rf_mix", F(80.0)), ("hs_on", B(false))],
    },
    FactoryPreset {
        folder: "Special",
        name: "Chorus Hall",
        description: "A hall with movement and a gentle detune",
        values: &[("time", F(2.6)), ("predelay", F(30.0)), ("er_select", F(7.0)), ("mod_on", B(true)), ("am_depth", F(30.0)), ("am_rate", F(25.0)), ("fm_mix", F(60.0))],
    },
    FactoryPreset {
        folder: "Special",
        name: "Echo Hall",
        description: "Tempo echoes feeding a hall",
        values: &[("time", F(2.4)), ("predelay", F(30.0)), ("ie_on", B(true)), ("ie_type", E("3Tap 8th")), ("ie_discrete", F(-20.0)), ("ie_diffused", F(-24.0))],
    },
    FactoryPreset {
        folder: "Special",
        name: "Deep Space",
        description: "Output echoes add depth behind a long tail",
        values: &[("time", F(5.0)), ("predelay", F(40.0)), ("er_select", F(10.0)), ("oe_on", B(true)), ("oe_amount", F(6.0)), ("oe_size", F(80.0)), ("oe_tone", F(5.0)), ("hf_ratio", F(0.6))],
    },
    FactoryPreset {
        folder: "Special",
        name: "De-Essed Bright Vocal",
        description: "A bright plate without sibilant spray",
        values: &[("time", F(2.0)), ("predelay", F(25.0)), ("balance", F(100.0)), ("hs_on", B(false)), ("hf_ratio", F(1.0)), ("dyn_on", B(true)), ("dyn_mode", E("DeEss")), ("dyn_thresh", F(-35.0)), ("dyn_range", F(-18.0))],
    },
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn factory_presets_are_valid() {
        let params = crate::params::BReverbParams::default();
        craft_gui::presets::validate_factory(&params, FACTORY).unwrap();
    }
}
