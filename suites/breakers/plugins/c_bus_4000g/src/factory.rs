//! Factory presets for C-Bus 4000G. Parameters that aren't listed load at their defaults.
//!
//! The classic bus compressor moves: slow attack and Auto release at 2:1 or 4:1 for mix glue,
//! fast attack and release at 10:1 for smashed drums, and the external side chain for ducking.
//! Thresholds assume a mix around 0 dBu (-18 dBFS average); set it by the meter for 2-4 dB of
//! reduction on a mix, more on drums.

use craft_gui::presets::{FactoryPreset, Val::*};
use craft_gui::suite::PluginId;

pub const PLUGIN: PluginId = PluginId::new(&breakers_kit::SUITE, "C-Bus 4000G");

/// Monitoring and transport states that presets never store or change.
pub const NOT_IN_PRESETS: &[&str] = &["bypass", "fade"];

pub static FACTORY: &[FactoryPreset] = &[
    // Mix bus
    FactoryPreset { folder: "Mix Bus", name: "Mix Glue", description: "4:1, 10 ms attack, Auto release: the classic setting", values: &[
        ("ratio", E("4:1")), ("attack", E("10 ms")), ("release", E("Auto")), ("threshold", F(2.0)), ("makeup", F(2.0))] },
    FactoryPreset { folder: "Mix Bus", name: "Gentle Glue", description: "2:1 with the slowest attack: transients through, the body held together", values: &[
        ("ratio", E("2:1")), ("attack", E("30 ms")), ("release", E("Auto")), ("threshold", F(0.0)), ("makeup", F(1.5))] },
    FactoryPreset { folder: "Mix Bus", name: "Punchy Mix", description: "4:1, 30 ms attack, 0.1 s release: lets the kick and snare punch through", values: &[
        ("ratio", E("4:1")), ("attack", E("30 ms")), ("release", E("0.1 s")), ("threshold", F(1.0)), ("makeup", F(2.5))] },
    FactoryPreset { folder: "Mix Bus", name: "Master Leveler", description: "2:1, 3 ms attack, 1.2 s release: slow, steady leveling", values: &[
        ("ratio", E("2:1")), ("attack", E("3 ms")), ("release", E("1.2 s")), ("threshold", F(-2.0)), ("makeup", F(2.0))] },
    // Drums
    FactoryPreset { folder: "Drums", name: "Drum Bus Glue", description: "4:1, 3 ms attack, Auto release", values: &[
        ("ratio", E("4:1")), ("attack", E("3 ms")), ("release", E("Auto")), ("threshold", F(-2.0)), ("makeup", F(4.0))] },
    FactoryPreset { folder: "Drums", name: "Drum Smash", description: "10:1, fastest attack and release: room mics and parallel crush", values: &[
        ("ratio", E("10:1")), ("attack", E("0.1 ms")), ("release", E("0.1 s")), ("threshold", F(-10.0)), ("makeup", F(10.0))] },
    FactoryPreset { folder: "Drums", name: "Drum Punch", description: "10:1, 30 ms attack, 0.1 s release: exaggerated attack, pumping tails", values: &[
        ("ratio", E("10:1")), ("attack", E("30 ms")), ("release", E("0.1 s")), ("threshold", F(-6.0)), ("makeup", F(6.0))] },
    // Groups
    FactoryPreset { folder: "Groups", name: "Vocal Group", description: "4:1, 1 ms attack, 0.3 s release: stacked vocals held together", values: &[
        ("ratio", E("4:1")), ("attack", E("1 ms")), ("release", E("0.3 s")), ("threshold", F(-3.0)), ("makeup", F(3.0))] },
    FactoryPreset { folder: "Groups", name: "Keys and Guitars", description: "2:1, 10 ms attack, 0.6 s release", values: &[
        ("ratio", E("2:1")), ("attack", E("10 ms")), ("release", E("0.6 s")), ("threshold", F(-4.0)), ("makeup", F(2.0))] },
    // Side chain
    FactoryPreset { folder: "Side Chain", name: "Kick Ducking", description: "The external side chain (the kick) pumps the bus: 10:1, fast attack, 0.3 s release", values: &[
        ("ext_sc", B(true)), ("ratio", E("10:1")), ("attack", E("0.1 ms")), ("release", E("0.3 s")), ("threshold", F(-8.0)), ("makeup", F(0.0))] },
    FactoryPreset { folder: "Side Chain", name: "Voice Over Ducking", description: "Music dips under the external side chain (the voice), Auto release", values: &[
        ("ext_sc", B(true)), ("ratio", E("4:1")), ("attack", E("3 ms")), ("release", E("Auto")), ("threshold", F(-6.0)), ("makeup", F(0.0))] },
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn factory_presets_are_valid() {
        let params = crate::params::CBus4000GParams::default();
        craft_gui::presets::validate_factory(&params, FACTORY).unwrap();
    }
}
