//! Factory presets for S-Channel. Parameters that aren't listed load at their defaults (every
//! module off, every section flat).
//!
//! `side "id" => value` sets a per-side parameter on both sides (`a_id` and `b_id`), so presets
//! start linked; `"id" => value` sets a module or master parameter. [`FOCUS`] lists, for each
//! preset, the controls to reach for first (Focus mode rings them).

use craft_gui::presets::{FactoryPreset, Val::*};
use craft_gui::suite::PluginId;

pub const PLUGIN: PluginId = PluginId::new(&breakers_kit::SUITE, "S-Channel");

/// Monitoring states that presets never store or change.
pub const NOT_IN_PRESETS: &[&str] = &["bypass", "monitor", "a_ds1_listen", "a_ds2_listen", "b_ds1_listen", "b_ds2_listen", "a_comp_listen", "b_comp_listen"];

macro_rules! vals {
    (@acc [$($out:tt)*]) => { &[$($out)*] };
    (@acc [$($out:tt)*] side $id:literal => $v:expr, $($rest:tt)*) => {
        vals!(@acc [$($out)* (concat!("a_", $id), $v), (concat!("b_", $id), $v),] $($rest)*)
    };
    (@acc [$($out:tt)*] $id:literal => $v:expr, $($rest:tt)*) => { vals!(@acc [$($out)* ($id, $v),] $($rest)*) };
    ($($t:tt)*) => { vals!(@acc [] $($t)*) };
}

/// Module orders used below (see `breakers_dsp::session::order_from_index`).
const ORDER_GATE_FIRST: f32 = 24.0; // Gate, Pre, DS, EQ, Comp
const ORDER_EQ_LAST: f32 = 1.0; // Pre, Gate, DS, Comp, EQ

pub static FACTORY: &[FactoryPreset] = &[
    // Vocals
    FactoryPreset { folder: "Vocals", name: "Lead Vocal", description: "Expander first for headphone bleed, a 4:1 compressor with a slow attack, two de-essing bands and an open top", values: vals![
        "gate_on" => B(true), side "gate_mode" => E("Expander"), side "gate_thr" => F(-50.0), side "gate_floor" => F(-12.0), side "gate_rel" => F(250.0), "order" => F(ORDER_GATE_FIRST),
        "pre_on" => B(true), side "pre_hp_on" => B(true), side "pre_hp_freq" => F(80.0), side "pre_hp_slope" => E("18 dB/oct"), side "pre_sat_on" => B(true), side "pre_sat_type" => E("Even"), side "pre_sat" => F(20.0), side "pre_thump_on" => B(true),
        "ds_on" => B(true), side "ds1_thr" => F(-22.0), side "ds1_freq" => F(6500.0), side "ds2_freq" => F(3000.0), side "ds2_thr" => F(-8.0),
        "eq_on" => B(true), side "eq_hi_type" => F(0.0), side "eq_hi_gain" => F(3.0), side "eq_hi_freq" => F(10_000.0), side "eq_mid_gain" => F(1.5), side "eq_mid_freq" => F(2500.0),
        "comp_on" => B(true), side "comp_thr" => F(-22.0), side "comp_ratio" => F(4.0), side "comp_att" => F(25.0), side "comp_rel" => F(80.0),
    ] },
    FactoryPreset { folder: "Vocals", name: "Backing Vocals", description: "Thinner, darker and flatter, so a stack sits behind the lead", values: vals![
        "pre_on" => B(true), side "pre_hp_on" => B(true), side "pre_hp_freq" => F(160.0), side "pre_hp_slope" => E("12 dB/oct"),
        "ds_on" => B(true), side "ds1_thr" => F(-28.0), side "ds1_freq" => F(6000.0), side "ds2_on" => B(false),
        "eq_on" => B(true), side "eq_hi_gain" => F(-2.0), side "eq_hi_freq" => F(9000.0), side "eq_tone_gain" => F(-2.5), side "eq_tone_freq" => F(350.0),
        "comp_on" => B(true), side "comp_type" => E("OPT"), side "comp_thr" => F(-28.0), side "comp_ratio" => F(6.0), side "comp_att" => F(10.0), side "comp_rel" => F(300.0),
    ] },
    FactoryPreset { folder: "Vocals", name: "Rap Vocal", description: "Upfront and consistent: FET compression, a little grit and a tight gate", values: vals![
        "gate_on" => B(true), side "gate_thr" => F(-45.0), side "gate_floor" => F(-20.0), side "gate_rel" => F(120.0), "order" => F(ORDER_GATE_FIRST),
        "pre_on" => B(true), side "pre_hp_on" => B(true), side "pre_hp_freq" => F(100.0), side "pre_hp_slope" => E("18 dB/oct"), side "pre_sat_on" => B(true), side "pre_sat_type" => E("Odd"), side "pre_sat" => F(30.0),
        "ds_on" => B(true), side "ds1_thr" => F(-20.0), side "ds1_freq" => F(7000.0), side "ds2_on" => B(false),
        "eq_on" => B(true), side "eq_mid_gain" => F(2.5), side "eq_mid_freq" => F(3500.0), side "eq_hi_type" => F(0.0), side "eq_hi_gain" => F(2.0), side "eq_hi_freq" => F(12_000.0),
        "comp_on" => B(true), side "comp_type" => E("FET"), side "comp_thr" => F(-24.0), side "comp_ratio" => F(6.0), side "comp_att" => F(4.0), side "comp_rel" => F(90.0),
    ] },
    FactoryPreset { folder: "Vocals", name: "Podcast Voice", description: "Even spoken level, room noise lowered, gentle de-essing", values: vals![
        "gate_on" => B(true), side "gate_mode" => E("Expander"), side "gate_thr" => F(-48.0), side "gate_floor" => F(-15.0), "order" => F(ORDER_GATE_FIRST),
        "pre_on" => B(true), side "pre_hp_on" => B(true), side "pre_hp_freq" => F(90.0), side "pre_hp_slope" => E("18 dB/oct"),
        "ds_on" => B(true), side "ds1_thr" => F(-24.0), side "ds1_freq" => F(6000.0), side "ds2_on" => B(false),
        "eq_on" => B(true), side "eq_lo_gain" => F(-1.5), side "eq_lo_freq" => F(200.0), side "eq_mid_gain" => F(1.5), side "eq_mid_freq" => F(3000.0),
        "comp_on" => B(true), side "comp_type" => E("SOFT"), side "comp_thr" => F(-26.0), side "comp_ratio" => F(4.0), side "comp_att" => F(8.0), side "comp_rel" => F(250.0),
        "limit_on" => B(true), "limit" => F(-1.0),
    ] },
    // Drums
    FactoryPreset { folder: "Drums", name: "Kick Punch", description: "Low shelf, air and a beater tone; sub cleaned up at 30 Hz, Thump for body, slow-attack VCA in parallel", values: vals![
        "pre_on" => B(true), side "pre_hp_on" => B(true), side "pre_hp_freq" => F(30.0), side "pre_hp_slope" => E("18 dB/oct"), side "pre_thump_on" => B(true),
        "eq_on" => B(true), side "eq_lo_gain" => F(3.0), side "eq_lo_freq" => F(60.0), side "eq_hi_gain" => F(3.0), side "eq_hi_freq" => F(12_000.0), side "eq_tone_gain" => F(3.0), side "eq_tone_freq" => F(6000.0),
        "comp_on" => B(true), side "comp_thr" => F(-20.0), side "comp_ratio" => F(4.0), side "comp_att" => F(30.0), side "comp_rel" => F(120.0), side "comp_mix" => F(70.0),
    ] },
    FactoryPreset { folder: "Drums", name: "Snare Crack", description: "Gate with its side chain high-passed against kick bleed, crack and body from the EQ, FET snap", values: vals![
        "gate_on" => B(true), side "gate_thr" => F(-30.0), side "gate_floor" => F(-30.0), side "gate_rel" => F(180.0), "gate_filters" => B(true), side "gate_sc_hp" => F(150.0), "order" => F(ORDER_GATE_FIRST),
        "eq_on" => B(true), side "eq_tone_gain" => F(2.5), side "eq_tone_freq" => F(220.0), side "eq_mid_type" => F(1.0), side "eq_mid_gain" => F(3.0), side "eq_mid_freq" => F(4500.0), side "eq_hi_type" => F(0.0), side "eq_hi_gain" => F(2.0), side "eq_hi_freq" => F(10_000.0),
        "comp_on" => B(true), side "comp_type" => E("FET"), side "comp_thr" => F(-22.0), side "comp_ratio" => F(5.0), side "comp_att" => F(8.0), side "comp_rel" => F(100.0),
    ] },
    FactoryPreset { folder: "Drums", name: "Overheads M/S", description: "12 dB/oct high-pass, low mids in the middle, air on the sides, harshness pulled out around 3 kHz, clean VCA after the EQ", values: vals![
        "pre_on" => B(true), side "pre_hp_on" => B(true), side "pre_hp_freq" => F(120.0), side "pre_hp_slope" => E("12 dB/oct"),
        "eq_on" => B(true), "eq_mode" => E("M/S"), "eq_link" => B(false), "a_eq_tone_gain" => F(2.0), "a_eq_tone_freq" => F(350.0), "b_eq_tone_gain" => F(0.0), "b_eq_tone_freq" => F(350.0),
        "a_eq_hi_gain" => F(0.0), "a_eq_hi_freq" => F(10_000.0), "b_eq_hi_gain" => F(3.0), "b_eq_hi_freq" => F(10_000.0),
        side "eq_mid_type" => F(2.0), side "eq_mid_gain" => F(-3.0), side "eq_mid_freq" => F(3000.0), side "eq_mid_q" => F(2.5),
        "comp_on" => B(true), "comp_mode" => E("Duo"), side "comp_thr" => F(-18.0), side "comp_ratio" => F(3.0), side "comp_att" => F(20.0), side "comp_rel" => F(150.0),
    ] },
    FactoryPreset { folder: "Drums", name: "Drum Bus Smash", description: "FET at 20:1, slow attack, fast release, blended in at 40 % for parallel punch", values: vals![
        "eq_on" => B(true), side "eq_lo_gain" => F(1.5), side "eq_lo_freq" => F(70.0), side "eq_hi_gain" => F(1.5), side "eq_hi_freq" => F(10_000.0),
        "comp_on" => B(true), side "comp_type" => E("FET"), side "comp_thr" => F(-30.0), side "comp_ratio" => F(20.0), side "comp_att" => F(30.0), side "comp_rel" => F(60.0), side "comp_mix" => F(40.0), side "comp_out" => F(2.0),
    ] },
    FactoryPreset { folder: "Drums", name: "Room Crush", description: "Distorted and squashed room mics, clipped hard in the middle only", values: vals![
        "pre_on" => B(true), "pre_mode" => E("M/S"), "pre_link" => B(false), "a_pre_sat_on" => B(true), "a_pre_sat_type" => E("Heavy"), "a_pre_sat" => F(60.0), "b_pre_sat_on" => B(true), "b_pre_sat_type" => E("Even"), "b_pre_sat" => F(25.0),
        "comp_on" => B(true), side "comp_type" => E("FET"), side "comp_thr" => F(-36.0), side "comp_ratio" => F(RATIO_INF), side "comp_att" => F(2.0), side "comp_rel" => F(150.0),
    ] },
    // Bass
    FactoryPreset { folder: "Bass", name: "Bass DI", description: "Opto leveling, a touch of even harmonics, mud trimmed and the lows firmed up", values: vals![
        "pre_on" => B(true), side "pre_sat_on" => B(true), side "pre_sat_type" => E("Even"), side "pre_sat" => F(30.0), side "pre_lp_on" => B(true), side "pre_lp_freq" => F(7000.0),
        "eq_on" => B(true), side "eq_lo_gain" => F(2.0), side "eq_lo_freq" => F(80.0), side "eq_tone_gain" => F(-2.5), side "eq_tone_freq" => F(250.0), side "eq_mid_gain" => F(1.5), side "eq_mid_freq" => F(1200.0),
        "comp_on" => B(true), side "comp_type" => E("OPT"), side "comp_thr" => F(-24.0), side "comp_ratio" => F(4.0), side "comp_att" => F(15.0), side "comp_rel" => F(400.0),
    ] },
    FactoryPreset { folder: "Bass", name: "Bass Grit", description: "Heavy clipping for an edge that cuts through, with the low end kept clean by the compressor", values: vals![
        "pre_on" => B(true), side "pre_sat_on" => B(true), side "pre_sat_type" => E("Heavy"), side "pre_sat" => F(55.0), side "pre_hp_on" => B(true), side "pre_hp_freq" => F(35.0),
        "eq_on" => B(true), side "eq_mid_gain" => F(3.0), side "eq_mid_freq" => F(900.0), side "eq_hi_gain" => F(-3.0), side "eq_hi_freq" => F(6000.0),
        "comp_on" => B(true), side "comp_type" => E("VCA"), side "comp_thr" => F(-20.0), side "comp_ratio" => F(4.0), side "comp_att" => F(20.0), side "comp_rel" => F(200.0),
    ] },
    // Guitars and keys
    FactoryPreset { folder: "Instruments", name: "Acoustic Guitar", description: "Boom off, sparkle on, soft-knee leveling", values: vals![
        "pre_on" => B(true), side "pre_hp_on" => B(true), side "pre_hp_freq" => F(90.0),
        "eq_on" => B(true), side "eq_tone_gain" => F(-2.0), side "eq_tone_freq" => F(220.0), side "eq_hi_type" => F(0.0), side "eq_hi_gain" => F(2.5), side "eq_hi_freq" => F(9000.0),
        "comp_on" => B(true), side "comp_type" => E("SOFT"), side "comp_thr" => F(-20.0), side "comp_ratio" => F(3.0), side "comp_att" => F(15.0), side "comp_rel" => F(250.0),
    ] },
    FactoryPreset { folder: "Instruments", name: "Electric Rhythm", description: "Tightened lows, presence, and a harsh band tamed only when it gets loud", values: vals![
        "pre_on" => B(true), side "pre_hp_on" => B(true), side "pre_hp_freq" => F(100.0), side "pre_hp_slope" => E("18 dB/oct"), side "pre_lp_on" => B(true), side "pre_lp_freq" => F(9000.0),
        "ds_on" => B(true), side "ds1_shape" => E("Bell"), side "ds1_freq" => F(3000.0), side "ds1_thr" => F(-14.0), side "ds2_on" => B(false),
        "eq_on" => B(true), side "eq_mid_gain" => F(2.0), side "eq_mid_freq" => F(1800.0), side "eq_tone_gain" => F(-2.0), side "eq_tone_freq" => F(400.0),
        "comp_on" => B(true), side "comp_type" => E("FET"), side "comp_thr" => F(-16.0), side "comp_ratio" => F(3.0), side "comp_att" => F(20.0), side "comp_rel" => F(120.0),
    ] },
    FactoryPreset { folder: "Instruments", name: "Piano Wide M/S", description: "Low mids and presence moved to the sides, lows lowered in the middle: room for bass and vocal", values: vals![
        "eq_on" => B(true), "eq_mode" => E("M/S"), "eq_link" => B(false),
        "a_eq_lo_gain" => F(-2.0), "a_eq_lo_freq" => F(150.0), "b_eq_lo_gain" => F(0.0), "b_eq_lo_freq" => F(150.0),
        "a_eq_tone_gain" => F(0.0), "a_eq_tone_freq" => F(400.0), "b_eq_tone_gain" => F(2.5), "b_eq_tone_freq" => F(400.0),
        "a_eq_mid_gain" => F(0.0), "a_eq_mid_freq" => F(3000.0), "b_eq_mid_gain" => F(2.0), "b_eq_mid_freq" => F(3000.0),
        "comp_on" => B(true), side "comp_type" => E("OPT"), side "comp_thr" => F(-18.0), side "comp_ratio" => F(2.5), side "comp_att" => F(20.0), side "comp_rel" => F(500.0),
    ] },
    // Mix
    FactoryPreset { folder: "Bus", name: "Mix Bus Glue", description: "Soft-knee 2:1 with a slow attack, a whisper of air, the limiter as a safety at -0.3 dB", values: vals![
        "eq_on" => B(true), side "eq_hi_gain" => F(1.5), side "eq_hi_freq" => F(12_000.0), side "eq_lo_gain" => F(1.0), side "eq_lo_freq" => F(50.0),
        "comp_on" => B(true), side "comp_type" => E("SOFT"), side "comp_thr" => F(-14.0), side "comp_ratio" => F(2.0), side "comp_att" => F(30.0), side "comp_rel" => F(300.0), "order" => F(ORDER_EQ_LAST),
        "limit_on" => B(true), "limit" => F(-0.3),
    ] },
    FactoryPreset { folder: "Bus", name: "Loop Shaper M/S", description: "Slow-attack VCA on the middle for kick and snare attack, faster and longer on the sides for sustain", values: vals![
        "comp_on" => B(true), "comp_mode" => E("M/S"), "comp_link" => B(false),
        "a_comp_thr" => F(-20.0), "a_comp_ratio" => F(4.0), "a_comp_att" => F(40.0), "a_comp_rel" => F(120.0),
        "b_comp_thr" => F(-24.0), "b_comp_ratio" => F(4.0), "b_comp_att" => F(2.0), "b_comp_rel" => F(600.0),
    ] },
    // Utility
    FactoryPreset { folder: "Utility", name: "Clean Start", description: "Every module off and flat", values: &[] },
    FactoryPreset { folder: "Utility", name: "De-Esser", description: "Band 1 for sibilance, band 2 just cracking the nasal range when the voice gets loud", values: vals![
        "ds_on" => B(true), side "ds1_freq" => F(6500.0), side "ds1_thr" => F(-24.0), side "ds2_freq" => F(3000.0), side "ds2_thr" => F(-6.0),
    ] },
    FactoryPreset { folder: "Utility", name: "Noise Gate", description: "A gate with a separate close threshold and a floor, for noisy tracks", values: vals![
        "gate_on" => B(true), side "gate_thr" => F(-40.0), side "gate_close" => F(-46.0), side "gate_floor" => F(-40.0), side "gate_att" => F(0.5), side "gate_rel" => F(200.0),
    ] },
    // Effects
    FactoryPreset { folder: "Effects", name: "Telephone", description: "Steep resonant band-pass and heavy clipping", values: vals![
        "pre_on" => B(true), side "pre_hp_on" => B(true), side "pre_hp_freq" => F(450.0), side "pre_hp_slope" => E("24 dB/oct"), side "pre_hp_res" => F(2.0),
        side "pre_lp_on" => B(true), side "pre_lp_freq" => F(3000.0), side "pre_lp_slope" => E("24 dB/oct"), side "pre_lp_res" => F(2.0),
        side "pre_sat_on" => B(true), side "pre_sat_type" => E("Heavy"), side "pre_sat" => F(60.0),
    ] },
    FactoryPreset { folder: "Effects", name: "Fuzz Box", description: "Crush saturation into a darkened top and a squeezed level", values: vals![
        "pre_on" => B(true), side "pre_sat_on" => B(true), side "pre_sat_type" => E("Crush"), side "pre_sat" => F(50.0), side "pre_lp_on" => B(true), side "pre_lp_freq" => F(6000.0),
        "comp_on" => B(true), side "comp_type" => E("FET"), side "comp_thr" => F(-20.0), side "comp_ratio" => F(4.0), side "comp_att" => F(5.0), side "comp_rel" => F(100.0),
    ] },
];

const RATIO_INF: f32 = breakers_dsp::session::RATIO_INF;

/// The controls each factory preset expects you to reach for first.
pub static FOCUS: &[(&str, &[&str])] = &[
    ("Lead Vocal", &["a_comp_thr", "a_comp_type", "a_ds1_thr", "a_pre_sat", "a_eq_hi_gain", "a_gate_thr"]),
    ("Backing Vocals", &["a_comp_thr", "a_eq_tone_gain", "a_pre_hp_freq", "a_ds1_thr"]),
    ("Rap Vocal", &["a_comp_thr", "a_pre_sat", "a_gate_thr", "a_eq_mid_gain"]),
    ("Podcast Voice", &["a_comp_thr", "a_gate_thr", "a_ds1_thr", "limit"]),
    ("Kick Punch", &["a_eq_lo_gain", "a_eq_tone_gain", "a_comp_att", "a_comp_mix", "a_pre_hp_freq"]),
    ("Snare Crack", &["a_gate_thr", "a_gate_sc_hp", "a_eq_mid_gain", "a_comp_thr"]),
    ("Overheads M/S", &["b_eq_hi_gain", "a_eq_tone_gain", "a_eq_mid_gain", "a_comp_att", "a_comp_rel"]),
    ("Drum Bus Smash", &["a_comp_thr", "a_comp_mix", "a_comp_att", "a_comp_rel"]),
    ("Room Crush", &["a_pre_sat", "b_pre_sat", "a_comp_thr"]),
    ("Bass DI", &["a_comp_thr", "a_pre_sat", "a_eq_lo_gain", "a_eq_tone_gain"]),
    ("Bass Grit", &["a_pre_sat", "a_eq_mid_gain", "a_comp_thr"]),
    ("Acoustic Guitar", &["a_eq_tone_gain", "a_eq_hi_gain", "a_comp_thr"]),
    ("Electric Rhythm", &["a_ds1_thr", "a_ds1_freq", "a_eq_mid_gain", "a_comp_thr"]),
    ("Piano Wide M/S", &["b_eq_tone_gain", "b_eq_mid_gain", "a_eq_lo_gain", "a_comp_thr"]),
    ("Mix Bus Glue", &["a_comp_thr", "a_comp_att", "a_eq_hi_gain", "limit"]),
    ("Loop Shaper M/S", &["a_comp_att", "b_comp_att", "b_comp_rel", "a_comp_thr", "b_comp_thr"]),
    ("De-Esser", &["a_ds1_thr", "a_ds1_freq", "a_ds2_thr"]),
    ("Noise Gate", &["a_gate_thr", "a_gate_close", "a_gate_floor", "a_gate_rel"]),
    ("Telephone", &["a_pre_hp_freq", "a_pre_lp_freq", "a_pre_sat"]),
    ("Fuzz Box", &["a_pre_sat", "a_pre_lp_freq", "a_comp_thr"]),
];

#[cfg(test)]
mod tests {
    use super::*;
    use nice_plug::prelude::Params;

    #[test]
    fn factory_presets_are_valid() {
        let params = crate::params::SChannelParams::default();
        craft_gui::presets::validate_factory(&params, FACTORY).unwrap();
    }

    #[test]
    fn focus_lists_name_real_presets_and_parameters() {
        let params = crate::params::SChannelParams::default();
        let ids: Vec<String> = params.param_map().into_iter().map(|(id, _, _)| id).collect();
        for (preset, focus) in FOCUS {
            assert!(FACTORY.iter().any(|f| f.name == *preset), "{preset}");
            for id in *focus {
                assert!(ids.iter().any(|i| i == id), "{preset}: {id}");
            }
        }
    }
}
