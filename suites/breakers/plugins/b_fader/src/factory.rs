//! Factory presets for B-Fader. Parameters that aren't listed load at their defaults (target
//! -21 dBFS, a +/-6 dB range around an idle of 0, slow attack, studio mode).
//!
//! Following the manual's workflow: the Target suits the vocal's level, the range limits how far
//! the rider may move (wider for uneven takes, narrower for a light touch), the idle sits in the
//! middle so the fader doesn't jump between words, and Live mode raises Spill above the stage
//! noise.

use craft_gui::presets::{FactoryPreset, Val::*};
use craft_gui::suite::PluginId;

pub const PLUGIN: PluginId = PluginId::new(&breakers_kit::SUITE, "B-Fader");

/// Monitoring states and the fader itself, which presets never store or change.
pub const NOT_IN_PRESETS: &[&str] = &["bypass", "rider", "automation"];

pub static FACTORY: &[FactoryPreset] = &[
    FactoryPreset { folder: "Utility", name: "Default", description: "Target -21 dBFS, +/-6 dB of riding, slow attack", values: &[] },
    // Vocals
    FactoryPreset { folder: "Vocals", name: "Lead Vocal", description: "A steady lead vocal: +/-6 dB of riding with the slow attack", values: &[
        ("target", F(-20.0))] },
    FactoryPreset { folder: "Vocals", name: "Gentle Lead", description: "A light touch: +/-3 dB, for a vocal that is already well compressed", values: &[
        ("target", F(-20.0)), ("range_min", F(-3.0)), ("range_max", F(3.0))] },
    FactoryPreset { folder: "Vocals", name: "Uneven Take", description: "A wide range for a performance with big level changes between lines", values: &[
        ("target", F(-21.0)), ("range_min", F(-10.0)), ("range_max", F(10.0))] },
    FactoryPreset { folder: "Vocals", name: "Rap", description: "Fast attack for quick, punchy delivery", values: &[
        ("target", F(-18.0)), ("attack", E("Fast")), ("range_min", F(-6.0)), ("range_max", F(6.0)), ("vocal_sens", F(-2.0))] },
    FactoryPreset { folder: "Vocals", name: "Ballad", description: "Slow and smooth, lifting the soft lines more than it pulls down the loud ones", values: &[
        ("target", F(-22.0)), ("range_min", F(-4.0)), ("range_max", F(8.0)), ("idle", F(1.0)), ("vocal_sens", F(3.0))] },
    FactoryPreset { folder: "Vocals", name: "Backing Vocals", description: "Keeps a backing group level and a little behind the lead", values: &[
        ("target", F(-25.0)), ("range_min", F(-5.0)), ("range_max", F(5.0))] },
    FactoryPreset { folder: "Vocals", name: "Breathy Vocal", description: "More sensitive detection for quiet, airy singing", values: &[
        ("target", F(-24.0)), ("vocal_sens", F(6.0)), ("range_min", F(-4.0)), ("range_max", F(8.0))] },
    // Mix-aware
    FactoryPreset { folder: "Follow the Music", name: "Follow the Band", description: "The vocal rises dB for dB with the band when it builds (connect the music bus to the side chain)", values: &[
        ("target", F(-21.0)), ("music_sens", F(0.0)), ("range_min", F(-6.0)), ("range_max", F(9.0))] },
    FactoryPreset { folder: "Follow the Music", name: "Strong Follow", description: "The vocal rises more than the music does, to stay on top of dense builds", values: &[
        ("target", F(-21.0)), ("music_sens", F(8.0)), ("range_min", F(-6.0)), ("range_max", F(10.0))] },
    FactoryPreset { folder: "Follow the Music", name: "Light Follow", description: "The vocal follows the music only a little: about a third of each rise", values: &[
        ("target", F(-21.0)), ("music_sens", F(-8.0)), ("range_min", F(-6.0)), ("range_max", F(8.0))] },
    // Dialog
    FactoryPreset { folder: "Dialog", name: "Podcast Voice", description: "Even speech level across speakers and distances", values: &[
        ("target", F(-20.0)), ("range_min", F(-8.0)), ("range_max", F(8.0)), ("attack", E("Fast"))] },
    FactoryPreset { folder: "Dialog", name: "Voice-Over", description: "A narrow range for a controlled booth read", values: &[
        ("target", F(-19.0)), ("range_min", F(-4.0)), ("range_max", F(4.0))] },
    FactoryPreset { folder: "Dialog", name: "Interview", description: "A wide range for a guest who leans away from the microphone", values: &[
        ("target", F(-21.0)), ("range_min", F(-8.0)), ("range_max", F(12.0)), ("attack", E("Fast")), ("vocal_sens", F(2.0))] },
    FactoryPreset { folder: "Dialog", name: "Audiobook", description: "Slow, subtle leveling that stays out of the way of the performance", values: &[
        ("target", F(-22.0)), ("range_min", F(-3.0)), ("range_max", F(4.0))] },
    FactoryPreset { folder: "Dialog", name: "Dialog Under Music", description: "Speech that keeps above a music bed (connect the music to the side chain)", values: &[
        ("target", F(-21.0)), ("music_sens", F(4.0)), ("range_min", F(-6.0)), ("range_max", F(10.0)), ("attack", E("Fast"))] },
    // Live
    FactoryPreset { folder: "Live", name: "Live Lead", description: "Live mode with Spill set above typical stage noise", values: &[
        ("live", B(true)), ("spill", F(-36.0)), ("target", F(-18.0)), ("range_min", F(-6.0)), ("range_max", F(6.0))] },
    FactoryPreset { folder: "Live", name: "Loud Stage", description: "Live mode for a loud band: a high Spill and a narrow range", values: &[
        ("live", B(true)), ("spill", F(-26.0)), ("target", F(-16.0)), ("range_min", F(-4.0)), ("range_max", F(4.0)), ("vocal_sens", F(-3.0))] },
    FactoryPreset { folder: "Live", name: "Live Speech", description: "Live mode for a lectern or conference microphone", values: &[
        ("live", B(true)), ("spill", F(-40.0)), ("target", F(-20.0)), ("range_min", F(-6.0)), ("range_max", F(10.0)), ("attack", E("Fast"))] },
    FactoryPreset { folder: "Live", name: "Live Broadcast", description: "Live mode for a presenter: steady level, quick to react", values: &[
        ("live", B(true)), ("spill", F(-42.0)), ("target", F(-19.0)), ("range_min", F(-6.0)), ("range_max", F(6.0)), ("attack", E("Fast"))] },
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn factory_presets_are_valid() {
        let params = crate::params::BFaderParams::default();
        craft_gui::presets::validate_factory(&params, FACTORY).unwrap();
    }
}
