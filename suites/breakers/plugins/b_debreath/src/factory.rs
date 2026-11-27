//! Factory presets for B-DeBreath. Parameters that aren't listed load at their defaults.
//!
//! An energy threshold around -30 dB suits most vocals; loud signals and heavy breaths need
//! -25 to -20 dB. Reducing breaths by 20-40 dB is often enough, and keeps a following
//! compressor from pulling them up.

use craft_gui::presets::{FactoryPreset, Val::*};
use craft_gui::suite::PluginId;

pub const PLUGIN: PluginId = PluginId::new(&breakers_kit::SUITE, "B-DeBreath");

/// Monitoring states that presets never store or change.
pub const NOT_IN_PRESETS: &[&str] = &["bypass", "monitor"];

pub static FACTORY: &[FactoryPreset] = &[
    FactoryPreset {
        folder: "Singing",
        name: "Remove Breaths",
        description: "Full removal with room tone filling the gaps",
        values: &[("breath_thr", F(50.0)), ("energy_thr", F(-30.0)), ("fade_out", F(5.0)), ("fade_in", F(5.0)), ("reduction", F(-80.0)), ("room_tone", B(true))],
    },
    FactoryPreset {
        folder: "Singing",
        name: "Natural Reduce",
        description: "Breaths 20 dB down with gentle fades: still human, much cleaner",
        values: &[("breath_thr", F(50.0)), ("energy_thr", F(-30.0)), ("fade_out", F(10.0)), ("fade_in", F(15.0)), ("reduction", F(-20.0)), ("room_tone", B(false))],
    },
    FactoryPreset {
        folder: "Singing",
        name: "Before Compression",
        description: "30 dB down so the vocal compressor doesn't bring the breaths up",
        values: &[("breath_thr", F(50.0)), ("energy_thr", F(-30.0)), ("fade_out", F(8.0)), ("fade_in", F(10.0)), ("reduction", F(-30.0)), ("room_tone", B(false))],
    },
    FactoryPreset {
        folder: "Singing",
        name: "Loud Vocal",
        description: "Energy threshold raised for hot, compressed recordings",
        values: &[("breath_thr", F(50.0)), ("energy_thr", F(-22.0)), ("fade_out", F(5.0)), ("fade_in", F(5.0)), ("reduction", F(-80.0)), ("room_tone", B(true))],
    },
    FactoryPreset {
        folder: "Singing",
        name: "Heavy Breather",
        description: "Catches loud, long inhales",
        values: &[("breath_thr", F(45.0)), ("energy_thr", F(-20.0)), ("fade_out", F(8.0)), ("fade_in", F(8.0)), ("reduction", F(-40.0)), ("room_tone", B(true))],
    },
    FactoryPreset {
        folder: "Singing",
        name: "Only Obvious Breaths",
        description: "Strict detection: only clear, quiet breaths are touched",
        values: &[("breath_thr", F(65.0)), ("energy_thr", F(-36.0)), ("fade_out", F(5.0)), ("fade_in", F(8.0)), ("reduction", F(-80.0)), ("room_tone", B(true))],
    },
    FactoryPreset {
        folder: "Singing",
        name: "Rap Vocal",
        description: "Fast fades for tight, rhythmic delivery",
        values: &[("breath_thr", F(50.0)), ("energy_thr", F(-26.0)), ("fade_out", F(2.0)), ("fade_in", F(3.0)), ("reduction", F(-80.0)), ("room_tone", B(true))],
    },
    FactoryPreset {
        folder: "Speech",
        name: "Podcast",
        description: "Breaths softened, not removed, for natural speech",
        values: &[("breath_thr", F(50.0)), ("energy_thr", F(-30.0)), ("fade_out", F(15.0)), ("fade_in", F(25.0)), ("reduction", F(-18.0)), ("room_tone", B(true))],
    },
    FactoryPreset {
        folder: "Speech",
        name: "Audiobook",
        description: "Clean narration: breaths removed with smooth fades and room tone",
        values: &[("breath_thr", F(50.0)), ("energy_thr", F(-32.0)), ("fade_out", F(10.0)), ("fade_in", F(20.0)), ("reduction", F(-80.0)), ("room_tone", B(true))],
    },
    FactoryPreset {
        folder: "Speech",
        name: "Voice-Over",
        description: "Tight removal for commercial reads",
        values: &[("breath_thr", F(48.0)), ("energy_thr", F(-28.0)), ("fade_out", F(5.0)), ("fade_in", F(10.0)), ("reduction", F(-80.0)), ("room_tone", B(true))],
    },
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn factory_presets_are_valid() {
        let params = crate::params::BDeBreathParams::default();
        craft_gui::presets::validate_factory(&params, FACTORY).unwrap();
    }
}
