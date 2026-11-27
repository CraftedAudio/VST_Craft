//! Factory presets for F-Channel. Parameters that aren't listed load at their defaults.
//!
//! Band types are indices into each band's list: band 1 Bell / Low Shelf / Low Res Shelf /
//! High Pass, band 2 Bell / Low Shelf / Low Res Shelf, band 3 Bell / High Shelf / High Res
//! Shelf, band 4 Bell / High Shelf / High Res Shelf / Low Pass. Thresholds assume tracks
//! peaking around -10 dBFS; set the compressor threshold to the material first.

use craft_gui::presets::{FactoryPreset, Val::*};
use craft_gui::suite::PluginId;

pub const PLUGIN: PluginId = PluginId::new(&breakers_kit::SUITE, "F-Channel");

/// Monitoring states that presets never store or change.
pub const NOT_IN_PRESETS: &[&str] = &["bypass", "gsc_listen", "csc_listen"];

pub static FACTORY: &[FactoryPreset] = &[
    // Vocals
    FactoryPreset { folder: "Vocals", name: "Male Vocal", description: "Low cut, a little chest, presence and air; gentle expander; 3:1 with ARC", values: &[
        ("on_1", B(true)), ("type_1", F(3.0)), ("freq_1", F(90.0)),
        ("gain_2", F(1.5)), ("freq_2", F(180.0)), ("q_2", F(1.0)),
        ("gain_3", F(2.0)), ("freq_3", F(3200.0)), ("q_3", F(1.2)),
        ("type_4", F(1.0)), ("gain_4", F(2.5)), ("freq_4", F(10_000.0)),
        ("gate_thr", F(-50.0)), ("gate_floor", F(-15.0)),
        ("comp_thr", F(-22.0)), ("comp_ratio", F(3.0)), ("comp_att", F(8.0))] },
    FactoryPreset { folder: "Vocals", name: "Female Vocal", description: "Low cut higher, boxiness down, airy top; smooth compression", values: &[
        ("on_1", B(true)), ("type_1", F(3.0)), ("freq_1", F(120.0)),
        ("gain_2", F(-2.5)), ("freq_2", F(400.0)), ("q_2", F(1.4)),
        ("gain_3", F(1.5)), ("freq_3", F(4500.0)), ("q_3", F(1.0)),
        ("type_4", F(2.0)), ("gain_4", F(3.0)), ("freq_4", F(12_000.0)),
        ("gate_thr", F(-50.0)), ("gate_floor", F(-15.0)),
        ("comp_thr", F(-20.0)), ("comp_ratio", F(2.5)), ("comp_att", F(12.0))] },
    FactoryPreset { folder: "Vocals", name: "Upfront Vox", description: "The vocal compressor driven hard, with a de-essing side chain dip", values: &[
        ("on_1", B(true)), ("type_1", F(3.0)), ("freq_1", F(100.0)),
        ("gain_3", F(2.0)), ("freq_3", F(2800.0)),
        ("comp_mode", E("Vox")), ("comp_thr", F(-26.0)), ("comp_att", F(4.0)),
        ("csc_on", B(true)), ("csc_type", E("BRF")), ("csc_freq", F(6500.0)), ("csc_bw", F(1.2))] },
    FactoryPreset { folder: "Vocals", name: "De-Esser", description: "Compression keyed by a band-pass on the sibilance only", values: &[
        ("comp_thr", F(-34.0)), ("comp_ratio", F(6.0)), ("comp_att", F(1.0)), ("comp_arc", B(false)), ("comp_rel", F(60.0)),
        ("csc_on", B(true)), ("csc_type", E("BPF")), ("csc_freq", F(7000.0)), ("csc_bw", F(1.0))] },
    FactoryPreset { folder: "Vocals", name: "Podcast Voice", description: "Clean, warm and level speech; expander keeps the room down", values: &[
        ("on_1", B(true)), ("type_1", F(3.0)), ("freq_1", F(80.0)),
        ("type_2", F(1.0)), ("gain_2", F(1.5)), ("freq_2", F(150.0)),
        ("gain_3", F(-2.0)), ("freq_3", F(2500.0)), ("q_3", F(2.0)),
        ("gate_thr", F(-45.0)), ("gate_floor", F(-20.0)), ("gate_rel", F(300.0)),
        ("comp_mode", E("Vox")), ("comp_thr", F(-22.0)), ("out", F(3.0))] },
    // Drums
    FactoryPreset { folder: "Drums", name: "Kick", description: "Sub weight, mud cut, beater click; gated tight", values: &[
        ("type_1", F(2.0)), ("on_1", B(true)), ("gain_1", F(4.0)), ("freq_1", F(55.0)), ("q_1", F(0.9)),
        ("gain_2", F(-5.0)), ("freq_2", F(350.0)), ("q_2", F(1.6)),
        ("gain_3", F(3.0)), ("freq_3", F(3500.0)), ("q_3", F(1.4)),
        ("gate_mode", E("Gate")), ("gate_thr", F(-30.0)), ("gate_rel", F(120.0)),
        ("comp_thr", F(-16.0)), ("comp_ratio", F(4.0)), ("comp_att", F(20.0)), ("comp_arc", B(false)), ("comp_rel", F(80.0))] },
    FactoryPreset { folder: "Drums", name: "Snare", description: "Body and crack; the gate is keyed by a high-pass so the kick can't open it", values: &[
        ("on_1", B(true)), ("type_1", F(3.0)), ("freq_1", F(80.0)),
        ("gain_2", F(2.5)), ("freq_2", F(200.0)), ("q_2", F(1.2)),
        ("gain_3", F(-3.0)), ("freq_3", F(900.0)), ("q_3", F(2.0)),
        ("gain_4", F(3.0)), ("freq_4", F(6000.0)), ("q_4", F(1.0)), ("type_4", F(0.0)),
        ("gate_mode", E("Gate")), ("gate_thr", F(-28.0)), ("gate_rel", F(150.0)),
        ("gsc_on", B(true)), ("gsc_type", E("HPF")), ("gsc_freq", F(150.0)),
        ("comp_thr", F(-18.0)), ("comp_ratio", F(3.0)), ("comp_att", F(12.0))] },
    FactoryPreset { folder: "Drums", name: "Toms", description: "Full toms, ring controlled, gated between hits", values: &[
        ("gain_2", F(3.0)), ("freq_2", F(110.0)), ("q_2", F(1.0)),
        ("gain_3", F(-4.0)), ("freq_3", F(600.0)), ("q_3", F(1.8)),
        ("gate_mode", E("Gate")), ("gate_thr", F(-30.0)), ("gate_floor", F(-30.0)), ("gate_rel", F(350.0)),
        ("comp_thr", F(-16.0)), ("comp_ratio", F(3.0)), ("comp_att", F(25.0))] },
    FactoryPreset { folder: "Drums", name: "Overheads", description: "Low cut and a resonant air shelf; gentle glue", values: &[
        ("on_1", B(true)), ("type_1", F(3.0)), ("freq_1", F(180.0)),
        ("type_4", F(2.0)), ("gain_4", F(2.5)), ("freq_4", F(11_000.0)),
        ("comp_thr", F(-14.0)), ("comp_ratio", F(2.0)), ("comp_att", F(30.0))] },
    FactoryPreset { folder: "Drums", name: "Room Crush", description: "Smashed room mics: high ratio, fast attack", values: &[
        ("on_1", B(true)), ("type_1", F(3.0)), ("freq_1", F(100.0)),
        ("gain_3", F(3.0)), ("freq_3", F(2000.0)), ("q_3", F(0.8)),
        ("comp_thr", F(-34.0)), ("comp_ratio", F(12.0)), ("comp_att", F(1.0)), ("out", F(6.0))] },
    // Instruments
    FactoryPreset { folder: "Instruments", name: "Acoustic Guitar", description: "Boom down, sparkle up, smooth leveling", values: &[
        ("on_1", B(true)), ("type_1", F(3.0)), ("freq_1", F(90.0)),
        ("gain_2", F(-3.0)), ("freq_2", F(220.0)), ("q_2", F(1.4)),
        ("type_4", F(1.0)), ("gain_4", F(3.0)), ("freq_4", F(9000.0)),
        ("comp_thr", F(-18.0)), ("comp_ratio", F(2.5)), ("comp_att", F(20.0))] },
    FactoryPreset { folder: "Instruments", name: "Electric Rhythm", description: "Tightened low end and a midrange focus", values: &[
        ("on_1", B(true)), ("type_1", F(3.0)), ("freq_1", F(100.0)),
        ("gain_3", F(2.0)), ("freq_3", F(1600.0)), ("q_3", F(1.0)),
        ("on_4", B(true)), ("type_4", F(3.0)), ("freq_4", F(9000.0)),
        ("comp_thr", F(-14.0)), ("comp_ratio", F(2.0)), ("comp_att", F(25.0))] },
    FactoryPreset { folder: "Instruments", name: "Bass DI", description: "Solid low end, growl at 800 Hz, even notes", values: &[
        ("on_1", B(true)), ("type_1", F(3.0)), ("freq_1", F(35.0)),
        ("type_2", F(1.0)), ("gain_2", F(2.0)), ("freq_2", F(90.0)),
        ("gain_3", F(2.0)), ("freq_3", F(800.0)), ("q_3", F(1.2)),
        ("comp_thr", F(-20.0)), ("comp_ratio", F(4.0)), ("comp_att", F(15.0))] },
    FactoryPreset { folder: "Instruments", name: "Piano", description: "Clear and open: low-mid dip, gentle air", values: &[
        ("gain_2", F(-2.0)), ("freq_2", F(300.0)), ("q_2", F(1.0)),
        ("type_4", F(1.0)), ("gain_4", F(1.5)), ("freq_4", F(8000.0)),
        ("comp_thr", F(-14.0)), ("comp_ratio", F(1.8)), ("comp_att", F(30.0))] },
    // Utility
    FactoryPreset { folder: "Utility", name: "Ducking", description: "Ducks under the external side chain (a voice-over over music)", values: &[
        ("comp_thr", F(-30.0)), ("comp_ratio", F(4.0)), ("comp_att", F(5.0)), ("comp_arc", B(false)), ("comp_rel", F(400.0)),
        ("csc_src", E("External"))] },
    FactoryPreset { folder: "Utility", name: "Noise Gate", description: "A clean gate only: the EQ and compressor are off", values: &[
        ("eq_on", B(false)), ("comp_on", B(false)),
        ("gate_mode", E("Gate")), ("gate_thr", F(-40.0)), ("gate_rel", F(200.0))] },
    FactoryPreset { folder: "Utility", name: "EQ After Dynamics", description: "Compress first, then shape: the EQ no longer drives the compressor", values: &[
        ("order", E("Dyn > EQ")), ("comp_thr", F(-18.0)), ("comp_ratio", F(3.0))] },
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn factory_presets_are_valid() {
        let params = crate::params::FChannelParams::default();
        craft_gui::presets::validate_factory(&params, FACTORY).unwrap();
    }
}
