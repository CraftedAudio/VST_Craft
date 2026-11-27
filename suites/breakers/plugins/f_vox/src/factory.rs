//! Factory presets for F-Vox. Parameters that aren't listed load at their defaults.
//!
//! Comp sets the amount (the further down, the firmer the ratio and the louder the result);
//! Gain is the ceiling the limiter holds. A gate value sits just above the noise floor between
//! phrases on the Energy meter, so these are starting points for typical home and studio
//! recordings peaking around -10 dBFS.

use craft_gui::presets::{FactoryPreset, Val::*};
use craft_gui::suite::PluginId;

pub const PLUGIN: PluginId = PluginId::new(&breakers_kit::SUITE, "F-Vox");

/// Monitoring states that presets never store or change.
pub const NOT_IN_PRESETS: &[&str] = &["bypass"];

pub static FACTORY: &[FactoryPreset] = &[
    // Vocals
    FactoryPreset { folder: "Vocals", name: "Lead Vocal", description: "Even, present lead vocal: moderate compression, light gate", values: &[
        ("gate", F(-55.0)), ("comp", F(-14.0)), ("gain", F(-4.0))] },
    FactoryPreset { folder: "Vocals", name: "Gentle Lead", description: "Light leveling for an open, dynamic performance", values: &[
        ("gate", F(-60.0)), ("comp", F(-8.0)), ("gain", F(-3.0))] },
    FactoryPreset { folder: "Vocals", name: "Upfront Pop", description: "Firm, dense and loud: the vocal sits on top of a busy mix", values: &[
        ("gate", F(-50.0)), ("comp", F(-22.0)), ("gain", F(-6.0))] },
    FactoryPreset { folder: "Vocals", name: "Rock Shout", description: "Heavy compression that holds a screaming vocal in place", values: &[
        ("gate", F(-45.0)), ("comp", F(-26.0)), ("gain", F(-6.0))] },
    FactoryPreset { folder: "Vocals", name: "Rap", description: "Tight and consistent, with the gate cleaning up between lines", values: &[
        ("gate", F(-42.0)), ("comp", F(-20.0)), ("gain", F(-5.0))] },
    FactoryPreset { folder: "Vocals", name: "Backing Vocals", description: "Flattened and tucked away, so a stack blends", values: &[
        ("gate", F(-50.0)), ("comp", F(-24.0)), ("gain", F(-12.0))] },
    FactoryPreset { folder: "Vocals", name: "Whisper", description: "Brings up breathy, quiet singing; no gate so the air stays", values: &[
        ("comp", F(-28.0)), ("gain", F(-8.0))] },
    // Speech
    FactoryPreset { folder: "Speech", name: "Podcast Voice", description: "Consistent spoken level, room noise lowered between sentences", values: &[
        ("gate", F(-48.0)), ("comp", F(-18.0)), ("gain", F(-3.0))] },
    FactoryPreset { folder: "Speech", name: "Broadcast", description: "Dense, loud announcer sound held at -1 dB", values: &[
        ("gate", F(-45.0)), ("comp", F(-26.0)), ("gain", F(-1.0))] },
    FactoryPreset { folder: "Speech", name: "Voice-Over Natural", description: "Gentle control for narration", values: &[
        ("gate", F(-55.0)), ("comp", F(-10.0)), ("gain", F(-3.0))] },
    // Live
    FactoryPreset { folder: "Live", name: "Live Lead", description: "Stage vocal: the gate keeps bleed down between phrases", values: &[
        ("gate", F(-36.0)), ("comp", F(-16.0)), ("gain", F(-6.0))] },
    // Instruments
    FactoryPreset { folder: "Instruments", name: "Acoustic Guitar", description: "Smooth strumming, no gate", values: &[
        ("comp", F(-12.0)), ("gain", F(-4.0))] },
    FactoryPreset { folder: "Instruments", name: "Bass DI", description: "Even notes from a direct bass", values: &[
        ("gate", F(-60.0)), ("comp", F(-18.0)), ("gain", F(-4.0))] },
    FactoryPreset { folder: "Instruments", name: "Brass Section", description: "Controls the peaks of a horn section", values: &[
        ("comp", F(-14.0)), ("gain", F(-3.0))] },
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn factory_presets_are_valid() {
        let params = crate::params::FVoxParams::default();
        craft_gui::presets::validate_factory(&params, FACTORY).unwrap();
    }
}
