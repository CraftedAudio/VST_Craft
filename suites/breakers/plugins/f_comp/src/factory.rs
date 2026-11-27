//! Factory presets for F-Comp. Parameters that aren't listed load at their defaults.
//!
//! Presets set the release mode, behavior, character and the four timing and amount controls;
//! the threshold is a starting point for material peaking around -6 dBFS (adjust it for the
//! reduction you want), and the output gain stays at 0 dB except where a preset is meant to
//! drive the limiter. Opto releases quickly above 3 dB of reduction and ever more slowly below
//! it; Electro the other way around.

use craft_gui::presets::{FactoryPreset, Val::*};
use craft_gui::suite::PluginId;

pub const PLUGIN: PluginId = PluginId::new(&breakers_kit::SUITE, "F-Comp");

/// Monitoring states that presets never store or change.
pub const NOT_IN_PRESETS: &[&str] = &["bypass"];

pub static FACTORY: &[FactoryPreset] = &[
    // Mastering
    FactoryPreset { folder: "Mastering", name: "Glue Opto", description: "Low ratio, medium attack, slow release: holds the average level and lets transients through", values: &[
        ("thresh", F(-14.0)), ("ratio", F(1.4)), ("attack", F(30.0)), ("release", F(400.0)), ("arc", B(true)), ("behavior", E("Opto")), ("character", E("Smooth"))] },
    FactoryPreset { folder: "Mastering", name: "Breathing Opto", description: "A touch firmer and quicker: open, with a gentle bloom on the release", values: &[
        ("thresh", F(-14.0)), ("ratio", F(1.6)), ("attack", F(25.0)), ("release", F(220.0)), ("arc", B(true)), ("behavior", E("Opto")), ("character", E("Smooth"))] },
    FactoryPreset { folder: "Mastering", name: "Dense Opto", description: "2:1 leveling for a whole mix; dig in with the threshold and the low end fills out", values: &[
        ("thresh", F(-18.0)), ("ratio", F(2.0)), ("attack", F(20.0)), ("release", F(200.0)), ("arc", B(true)), ("behavior", E("Opto")), ("character", E("Warm"))] },
    FactoryPreset { folder: "Mastering", name: "Forward Electro", description: "Small reductions recover quickly: an upfront, louder mix with little audible action", values: &[
        ("thresh", F(-12.0)), ("ratio", F(1.8)), ("attack", F(12.0)), ("release", F(200.0)), ("arc", B(true)), ("behavior", E("Electro")), ("character", E("Smooth"))] },
    FactoryPreset { folder: "Mastering", name: "Peak Trimmer", description: "Quicker still: shaves the tops off peaks, close to a broadcast sound", values: &[
        ("thresh", F(-10.0)), ("ratio", F(2.5)), ("attack", F(5.0)), ("release", F(90.0)), ("arc", B(true)), ("behavior", E("Electro")), ("character", E("Smooth"))] },
    FactoryPreset { folder: "Mastering", name: "Wide Range Leveler", description: "A very low ratio from a deep threshold: quiet passages come up, loud ones are held back a little", values: &[
        ("thresh", F(-40.0)), ("ratio", F(1.15)), ("attack", F(8.0)), ("release", F(120.0)), ("arc", B(false)), ("behavior", E("Opto")), ("character", E("Smooth"))] },
    // Loudness
    FactoryPreset { folder: "Loudness", name: "Slammer", description: "Instant attack, near brick-wall ratio: crushes transients, raise the gain into the limiter", values: &[
        ("thresh", F(-20.0)), ("ratio", F(20.0)), ("attack", F(0.5)), ("release", F(60.0)), ("arc", B(false)), ("behavior", E("Electro")), ("character", E("Warm")), ("gain", F(8.0))] },
    FactoryPreset { folder: "Loudness", name: "Hard Leveler", description: "Fast, firm limiting with a medium release, 3 to 6 dB at a time: an announcer's limiter", values: &[
        ("thresh", F(-16.0)), ("ratio", F(10.0)), ("attack", F(1.0)), ("release", F(250.0)), ("arc", B(false)), ("behavior", E("Opto")), ("character", E("Warm"))] },
    FactoryPreset { folder: "Loudness", name: "Soft Leveler", description: "The same idea, much gentler: steady control without overshoot and a clean low end", values: &[
        ("thresh", F(-16.0)), ("ratio", F(4.0)), ("attack", F(3.0)), ("release", F(300.0)), ("arc", B(true)), ("behavior", E("Opto")), ("character", E("Smooth"))] },
    // Vocals
    FactoryPreset { folder: "Vocals", name: "Sung Vocal", description: "Moderate control for singing; from 1.5:1 for a gentle hand to 5:1 for an invisible fader ride", values: &[
        ("thresh", F(-20.0)), ("ratio", F(3.0)), ("attack", F(6.0)), ("release", F(150.0)), ("arc", B(true)), ("behavior", E("Electro")), ("character", E("Warm"))] },
    FactoryPreset { folder: "Vocals", name: "Announcer", description: "Firmer for speech: set the threshold for 5 to 10 dB of reduction", values: &[
        ("thresh", F(-24.0)), ("ratio", F(6.0)), ("attack", F(4.0)), ("release", F(140.0)), ("arc", B(true)), ("behavior", E("Electro")), ("character", E("Warm"))] },
    // Instruments
    FactoryPreset { folder: "Instruments", name: "Guitar Pick", description: "An attack long enough for the pick to come through, a release that resets for the next chord", values: &[
        ("thresh", F(-20.0)), ("ratio", F(3.5)), ("attack", F(20.0)), ("release", F(80.0)), ("arc", B(true)), ("behavior", E("Electro")), ("character", E("Warm"))] },
    FactoryPreset { folder: "Instruments", name: "Bass Even", description: "Timing for low notes; manual release so the gain never follows the waveform", values: &[
        ("thresh", F(-20.0)), ("ratio", F(4.0)), ("attack", F(25.0)), ("release", F(300.0)), ("arc", B(false)), ("behavior", E("Opto")), ("character", E("Smooth"))] },
    FactoryPreset { folder: "Instruments", name: "Bite", description: "High ratio, very fast attack and release: an obvious, slamming effect for 3 to 6 dB", values: &[
        ("thresh", F(-18.0)), ("ratio", F(8.0)), ("attack", F(0.8)), ("release", F(50.0)), ("arc", B(false)), ("behavior", E("Electro")), ("character", E("Warm"))] },
    // Drums
    FactoryPreset { folder: "Drums", name: "Drum Bus", description: "For a kick and snare group or the overheads; the attack sets how much hit comes through", values: &[
        ("thresh", F(-18.0)), ("ratio", F(4.0)), ("attack", F(10.0)), ("release", F(120.0)), ("arc", B(true)), ("behavior", E("Opto")), ("character", E("Warm"))] },
    FactoryPreset { folder: "Drums", name: "Punch Bounce", description: "A long attack lets hits jump out, a short release pumps along: set the release to the tempo", values: &[
        ("thresh", F(-16.0)), ("ratio", F(5.0)), ("attack", F(40.0)), ("release", F(100.0)), ("arc", B(false)), ("behavior", E("Electro")), ("character", E("Warm"))] },
    FactoryPreset { folder: "Drums", name: "Room Squeeze", description: "Deep, fast and obvious for room mics: pull the threshold down for more", values: &[
        ("thresh", F(-28.0)), ("ratio", F(10.0)), ("attack", F(1.5)), ("release", F(180.0)), ("arc", B(false)), ("behavior", E("Opto")), ("character", E("Warm"))] },
    // Pumping
    FactoryPreset { folder: "Pumping", name: "Pulse", description: "An audible, rhythmic pump: drag the threshold down and the gain up on percussive material", values: &[
        ("thresh", F(-26.0)), ("ratio", F(6.0)), ("attack", F(3.0)), ("release", F(220.0)), ("arc", B(false)), ("behavior", E("Opto")), ("character", E("Warm")), ("gain", F(6.0))] },
    FactoryPreset { folder: "Pumping", name: "Pulse Funk", description: "A quicker pump: compress deep and tune the release to the groove", values: &[
        ("thresh", F(-28.0)), ("ratio", F(8.0)), ("attack", F(2.0)), ("release", F(140.0)), ("arc", B(false)), ("behavior", E("Electro")), ("character", E("Warm")), ("gain", F(6.0))] },
    FactoryPreset { folder: "Pumping", name: "Seasick", description: "Over the top on purpose: big swings on the reduction meter, push the gain into the limiter", values: &[
        ("thresh", F(-36.0)), ("ratio", F(20.0)), ("attack", F(1.0)), ("release", F(600.0)), ("arc", B(false)), ("behavior", E("Opto")), ("character", E("Warm")), ("gain", F(12.0))] },
    // Expansion
    FactoryPreset { folder: "Expansion", name: "Fill the Dips", description: "Restores an over-compressed, pumping track: set the attack to the length of the dip and the release to its recovery", values: &[
        ("thresh", F(-20.0)), ("ratio", F(0.8)), ("attack", F(30.0)), ("release", F(250.0)), ("arc", B(false)), ("behavior", E("Opto")), ("character", E("Smooth"))] },
    FactoryPreset { folder: "Expansion", name: "Transient Lift", description: "Instant attack and a long release: snap and sustain come back to keys and guitar stacks", values: &[
        ("thresh", F(-24.0)), ("ratio", F(0.65)), ("attack", F(0.5)), ("release", F(500.0)), ("arc", B(false)), ("behavior", E("Opto")), ("character", E("Smooth"))] },
    FactoryPreset { folder: "Expansion", name: "Gentle Restore", description: "Mild expansion of the average level that leaves the transients mostly alone", values: &[
        ("thresh", F(-24.0)), ("ratio", F(0.85)), ("attack", F(15.0)), ("release", F(350.0)), ("arc", B(false)), ("behavior", E("Opto")), ("character", E("Smooth"))] },
    FactoryPreset { folder: "Expansion", name: "Hard Restore", description: "Follows almost every move of the input and widens it; push the gain to drive the limiter", values: &[
        ("thresh", F(-14.0)), ("ratio", F(0.5)), ("attack", F(1.0)), ("release", F(60.0)), ("arc", B(false)), ("behavior", E("Electro")), ("character", E("Warm")), ("gain", F(4.0))] },
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn factory_presets_are_valid() {
        let params = crate::params::FCompParams::default();
        craft_gui::presets::validate_factory(&params, FACTORY).unwrap();
    }
}
