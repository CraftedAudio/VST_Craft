//! Factory presets for C-Strip 4000E. Parameters that aren't listed load at their defaults.
//!
//! Classic console-channel moves: high-pass everything that doesn't need low end, the gate to
//! clean up drum mics, 4:1 with the fast attack off for leveling, the limiter (ratio at the
//! top) for peak control, and the EQ in the side chain for de-essing.

use craft_gui::presets::{FactoryPreset, Val::*};
use craft_gui::suite::PluginId;

pub const PLUGIN: PluginId = PluginId::new(&breakers_kit::SUITE, "C-Strip 4000E");

/// Monitoring states that presets never store or change.
pub const NOT_IN_PRESETS: &[&str] = &["bypass", "meter"];

pub static FACTORY: &[FactoryPreset] = &[
    FactoryPreset { folder: "Drums", name: "Kick", description: "Gate the bleed, weight at 60, click at 4k, scoop the box", values: &[
        ("hpf", F(30.0)), ("lf_gain", F(5.0)), ("lf_freq", F(60.0)), ("lmf_gain", F(-5.0)), ("lmf_freq", F(350.0)), ("lmf_q", F(1.5)), ("hmf_gain", F(4.0)), ("hmf_freq", F(4000.0)), ("hmf_q", F(1.2)),
        ("exp_thr", F(-12.0)), ("exp_range", F(25.0)), ("gate", B(true)), ("exp_fast", B(true)), ("exp_rel", F(0.2)), ("ratio", F(4.0)), ("comp_thr", F(-6.0)), ("comp_rel", F(0.2))] },
    FactoryPreset { folder: "Drums", name: "Snare", description: "Body and crack, gated, firm compression", values: &[
        ("hpf", F(80.0)), ("lmf_gain", F(3.0)), ("lmf_freq", F(220.0)), ("lmf_q", F(1.0)), ("hmf_gain", F(4.0)), ("hmf_freq", F(5000.0)), ("hmf_q", F(1.0)), ("hf_gain", F(3.0)), ("hf_freq", F(10_000.0)),
        ("exp_thr", F(-10.0)), ("exp_range", F(18.0)), ("gate", B(true)), ("exp_fast", B(true)), ("exp_rel", F(0.15)), ("ratio", F(5.0)), ("comp_thr", F(-8.0)), ("comp_rel", F(0.15))] },
    FactoryPreset { folder: "Drums", name: "Toms", description: "Gated toms with attack and body", values: &[
        ("hpf", F(60.0)), ("lf_gain", F(3.0)), ("lf_freq", F(100.0)), ("lmf_gain", F(-4.0)), ("lmf_freq", F(500.0)), ("hmf_gain", F(3.0)), ("hmf_freq", F(3500.0)),
        ("exp_thr", F(-14.0)), ("exp_range", F(30.0)), ("gate", B(true)), ("exp_rel", F(0.4))] },
    FactoryPreset { folder: "Drums", name: "Overheads", description: "Cleared low end, air, light peak control", values: &[
        ("hpf", F(150.0)), ("lmf_gain", F(-2.5)), ("lmf_freq", F(400.0)), ("hf_gain", F(3.0)), ("hf_freq", F(12_000.0)), ("ratio", F(2.0)), ("comp_thr", F(-4.0)), ("comp_rel", F(0.3))] },
    FactoryPreset { folder: "Drums", name: "Room Crush", description: "Limiter and fast attack: squashed, exciting rooms", values: &[
        ("hpf", F(60.0)), ("hf_gain", F(4.0)), ("hf_freq", F(8000.0)), ("ratio", F(21.0)), ("comp_thr", F(-18.0)), ("comp_fast", B(true)), ("comp_rel", F(0.1)), ("output", F(-4.0))] },
    FactoryPreset { folder: "Vocals", name: "Lead Vocal", description: "Cleared lows, presence, air, steady compression", values: &[
        ("hpf", F(90.0)), ("lmf_gain", F(-2.5)), ("lmf_freq", F(300.0)), ("lmf_q", F(1.0)), ("hmf_gain", F(2.5)), ("hmf_freq", F(3000.0)), ("hmf_q", F(0.8)), ("hf_gain", F(3.0)), ("hf_freq", F(12_000.0)),
        ("ratio", F(4.0)), ("comp_thr", F(-8.0)), ("comp_rel", F(0.3))] },
    FactoryPreset { folder: "Vocals", name: "De-Ess (EQ in Side Chain)", description: "Compressor keyed by a 6.5 kHz boost: it reacts to esses", values: &[
        ("hpf", F(80.0)), ("hmf_gain", F(15.0)), ("hmf_freq", F(6500.0)), ("hmf_q", F(2.0)), ("eq_dyn_sc", B(true)), ("ratio", F(8.0)), ("comp_thr", F(-6.0)), ("comp_fast", B(true)), ("comp_rel", F(0.1))] },
    FactoryPreset { folder: "Vocals", name: "Backing Vocals", description: "Thinner and brighter to sit behind the lead", values: &[
        ("hpf", F(150.0)), ("lmf_gain", F(-3.0)), ("lmf_freq", F(400.0)), ("hf_gain", F(4.0)), ("hf_freq", F(10_000.0)), ("ratio", F(6.0)), ("comp_thr", F(-10.0)), ("comp_rel", F(0.2))] },
    FactoryPreset { folder: "Vocals", name: "Voice-Over", description: "Close, even, intelligible", values: &[
        ("hpf", F(70.0)), ("lf_gain", F(2.0)), ("lf_freq", F(120.0)), ("lmf_gain", F(-2.0)), ("lmf_freq", F(250.0)), ("hmf_gain", F(2.0)), ("hmf_freq", F(2500.0)),
        ("ratio", F(3.0)), ("comp_thr", F(-10.0)), ("comp_rel", F(0.4)), ("exp_thr", F(-26.0)), ("exp_range", F(10.0))] },
    FactoryPreset { folder: "Bass", name: "Bass Guitar", description: "Weight, growl, steady level", values: &[
        ("hpf", F(35.0)), ("lf_gain", F(3.0)), ("lf_freq", F(80.0)), ("lmf_gain", F(-3.0)), ("lmf_freq", F(250.0)), ("hmf_gain", F(3.0)), ("hmf_freq", F(1200.0)), ("ratio", F(4.0)), ("comp_thr", F(-8.0)), ("comp_rel", F(0.3))] },
    FactoryPreset { folder: "Guitars", name: "Electric Guitar", description: "Tight lows, bite, tamed fizz", values: &[
        ("hpf", F(90.0)), ("lpf", F(12_000.0)), ("lmf_gain", F(-3.0)), ("lmf_freq", F(350.0)), ("hmf_gain", F(3.0)), ("hmf_freq", F(2500.0)), ("hmf_q", F(1.4))] },
    FactoryPreset { folder: "Guitars", name: "Acoustic Guitar", description: "Less boom, more sparkle", values: &[
        ("hpf", F(100.0)), ("lmf_gain", F(-3.0)), ("lmf_freq", F(220.0)), ("hf_gain", F(4.0)), ("hf_freq", F(10_000.0)), ("hf_bell", B(false)), ("ratio", F(3.0)), ("comp_thr", F(-6.0)), ("comp_rel", F(0.3))] },
    FactoryPreset { folder: "Keys", name: "Piano", description: "Clarity without losing body", values: &[
        ("hpf", F(40.0)), ("lmf_gain", F(-2.0)), ("lmf_freq", F(300.0)), ("hmf_gain", F(2.0)), ("hmf_freq", F(3500.0)), ("hf_gain", F(2.0)), ("hf_freq", F(10_000.0)), ("ratio", F(2.0)), ("comp_thr", F(-4.0))] },
    FactoryPreset { folder: "Keys", name: "Synth Pad", description: "Out of the way of vocals and bass", values: &[
        ("hpf", F(200.0)), ("lmf_gain", F(-2.0)), ("lmf_freq", F(500.0)), ("hmf_gain", F(-3.0)), ("hmf_freq", F(3000.0)), ("hmf_q", F(0.8))] },
    FactoryPreset { folder: "Special", name: "Filters Before Dynamics", description: "Split: the high-pass keeps lows from driving the compressor", values: &[
        ("hpf", F(120.0)), ("split", B(true)), ("ratio", F(4.0)), ("comp_thr", F(-8.0)), ("comp_rel", F(0.3))] },
    FactoryPreset { folder: "Special", name: "Console Color", description: "Flat EQ and dynamics: just the channel's analogue stage", values: &[("analog", B(true)), ("input", F(6.0)), ("output", F(-6.0))] },
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn factory_presets_are_valid() {
        let params = crate::params::CStrip4000EParams::default();
        craft_gui::presets::validate_factory(&params, FACTORY).unwrap();
    }
}
