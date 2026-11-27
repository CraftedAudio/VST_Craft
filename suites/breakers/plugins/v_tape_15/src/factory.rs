//! Factory presets for V-Tape 15. Parameters that aren't listed load at their defaults.
//!
//! Following the usual tape practice: 15 ips for bright sources (vocals, acoustic guitars,
//! cymbals), 7.5 ips for low-end weight (bass, kick), Flux for more or less saturation, the
//! record level driving the tape with the playback level compensating, and the classic
//! slapback times of the two speeds (133 and 266 ms).

use craft_gui::presets::{FactoryPreset, Val::*};
use craft_gui::suite::PluginId;

pub const PLUGIN: PluginId = PluginId::new(&breakers_kit::SUITE, "V-Tape 15");

/// Monitoring and meter settings that presets never store or change.
pub const NOT_IN_PRESETS: &[&str] = &["bypass", "meter", "vu_cal"];

pub static FACTORY: &[FactoryPreset] = &[
    FactoryPreset { folder: "Tracks", name: "Clean 15 ips", description: "Subtle tape glue and top-end polish", values: &[("speed", E("15 ips")), ("bias", E("Over")), ("flux", F(185.0)), ("wow", F(30.0))] },
    FactoryPreset { folder: "Tracks", name: "Warm 7.5 ips", description: "Rounder lows, softer top", values: &[("speed", E("7.5 ips")), ("bias", E("Over")), ("flux", F(250.0)), ("wow", F(50.0))] },
    FactoryPreset { folder: "Tracks", name: "Vocal Tape", description: "15 ips keeps the air; a touch of saturation", values: &[("speed", E("15 ips")), ("bias", E("Over")), ("flux", F(250.0)), ("record", F(2.0)), ("playback", F(-2.0)), ("wow", F(25.0))] },
    FactoryPreset { folder: "Tracks", name: "Fat Bass", description: "7.5 ips head bump and drive", values: &[("speed", E("7.5 ips")), ("bias", E("Nominal")), ("flux", F(370.0)), ("record", F(4.0)), ("playback", F(-4.0)), ("wow", F(40.0))] },
    FactoryPreset { folder: "Drums", name: "Drum Smash", description: "Hot to tape: rounded transients and density", values: &[("speed", E("15 ips")), ("bias", E("Nominal")), ("flux", F(520.0)), ("record", F(6.0)), ("playback", F(-6.0)), ("wow", F(20.0))] },
    FactoryPreset { folder: "Drums", name: "Kick & Bass Weight", description: "Low speed bump for the low end", values: &[("speed", E("7.5 ips")), ("bias", E("Over")), ("flux", F(320.0)), ("record", F(3.0)), ("playback", F(-3.0))] },
    FactoryPreset { folder: "Mix", name: "Master Tape", description: "Mix bus print: gentle saturation, low wow", values: &[("speed", E("15 ips")), ("bias", E("Over")), ("flux", F(200.0)), ("wow", F(15.0)), ("noise", F(-30.0))] },
    FactoryPreset { folder: "Mix", name: "Worn Cassette Vibe", description: "Plenty of wobble, hiss and saturation", values: &[("speed", E("7.5 ips")), ("bias", E("Nominal")), ("flux", F(640.0)), ("wow", F(100.0)), ("noise", F(-6.0))] },
    FactoryPreset { folder: "Delay", name: "Slap 15 ips", description: "The classic 133 ms tape slap", values: &[("delay_type", E("Slap")), ("delay_time", F(133.0)), ("delay_level", F(40.0)), ("lowpass", F(5000.0))] },
    FactoryPreset { folder: "Delay", name: "Slap 7.5 ips", description: "The longer 266 ms slap", values: &[("delay_type", E("Slap")), ("delay_time", F(266.0)), ("delay_level", F(35.0)), ("lowpass", F(3500.0)), ("speed", E("7.5 ips"))] },
    FactoryPreset { folder: "Delay", name: "Tape Echo Feedback", description: "Repeating, darkening echoes", values: &[("delay_type", E("Feedback")), ("delay_time", F(330.0)), ("delay_level", F(55.0)), ("lowpass", F(2500.0)), ("wow", F(70.0))] },
    FactoryPreset { folder: "Delay", name: "Rockabilly Vocal", description: "Slap and drive for vintage vocals", values: &[("delay_type", E("Slap")), ("delay_time", F(110.0)), ("delay_level", F(45.0)), ("lowpass", F(4000.0)), ("flux", F(320.0)), ("record", F(3.0)), ("playback", F(-3.0))] },
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn factory_presets_are_valid() {
        let params = crate::params::VTape15Params::default();
        craft_gui::presets::validate_factory(&params, FACTORY).unwrap();
    }
}
