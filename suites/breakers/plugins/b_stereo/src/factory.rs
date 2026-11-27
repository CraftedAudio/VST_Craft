//! Factory presets for B-Stereo. Parameters that aren't listed load at their defaults (no
//! effect on the stereo, L/R input, normal polarity).
//!
//! Following the manual's advice: Width around 1.2 with a little Shuffling for moderate
//! enhancement; Shuffle around 1.6 at 650 Hz for the sharpest imaging and 2.0 to 2.5 for the
//! most spaciousness; a higher shuffle frequency for close-set speakers and a lower one for
//! spaced microphones. Wider settings come with some gain reduction to leave headroom.

use craft_gui::presets::{FactoryPreset, Val::*};
use craft_gui::suite::PluginId;

pub const PLUGIN: PluginId = PluginId::new(&breakers_kit::SUITE, "B-Stereo");

/// Monitoring states that presets never store or change.
pub const NOT_IN_PRESETS: &[&str] = &["bypass", "meter_ms"];

pub static FACTORY: &[FactoryPreset] = &[
    FactoryPreset { folder: "Utility", name: "Full Reset", description: "Every control at the setting that leaves the stereo unchanged", values: &[] },
    // Mastering
    FactoryPreset { folder: "Mastering", name: "Moderate Enhance", description: "Width 1.2 and a little shuffling: a gentle lift for most mixes", values: &[
        ("width", F(1.2)), ("shuffle", F(1.3)), ("freq", F(650.0)), ("gain", F(-1.5))] },
    FactoryPreset { folder: "Mastering", name: "Sharp Imaging", description: "Shuffle 1.6 at 650 Hz: bass and treble images of matching width", values: &[
        ("shuffle", F(1.6)), ("freq", F(650.0)), ("gain", F(-1.0))] },
    FactoryPreset { folder: "Mastering", name: "Spacious", description: "Shuffle 2.2 at 650 Hz: sound from beyond the speakers", values: &[
        ("width", F(1.1)), ("shuffle", F(2.2)), ("freq", F(650.0)), ("gain", F(-2.0))] },
    FactoryPreset { folder: "Mastering", name: "Wide Master", description: "A wider stage and bass, with headroom for a limiter after", values: &[
        ("width", F(1.4)), ("shuffle", F(2.0)), ("freq", F(650.0)), ("gain", F(-3.0))] },
    FactoryPreset { folder: "Mastering", name: "Safe Headroom", description: "-6 dB of gain: run a limiter afterwards to restore the level and catch new peaks", values: &[
        ("gain", F(-6.0))] },
    // Correction
    FactoryPreset { folder: "Correction", name: "Re-centre Left-Heavy Mix", description: "Rotates a mix leaning left back to the middle without changing its balance", values: &[
        ("rotation", F(6.0))] },
    FactoryPreset { folder: "Correction", name: "Re-centre Right-Heavy Mix", description: "Rotates a mix leaning right back to the middle without changing its balance", values: &[
        ("rotation", F(-6.0))] },
    FactoryPreset { folder: "Correction", name: "Fix Polarity", description: "Inverts the right input: for a source whose channels are out of phase", values: &[
        ("invert_2", B(true))] },
    FactoryPreset { folder: "Correction", name: "Swap Channels", description: "Puts reversed left and right the right way round", values: &[
        ("swap", B(true))] },
    FactoryPreset { folder: "Correction", name: "Quieter Left Side", description: "Asymmetry lowers the left-side sounds and keeps the centre in place", values: &[
        ("asymmetry", F(20.0))] },
    FactoryPreset { folder: "Correction", name: "Quieter Right Side", description: "Asymmetry lowers the right-side sounds and keeps the centre in place", values: &[
        ("asymmetry", F(-20.0))] },
    // M/S
    FactoryPreset { folder: "M-S", name: "M-S Mic Decode", description: "Decodes M (left input) and S (right input) to left and right", values: &[
        ("ms_input", B(true))] },
    FactoryPreset { folder: "M-S", name: "M-S Mic Decode Wide", description: "Decodes an M/S pair with a wider stage", values: &[
        ("ms_input", B(true)), ("width", F(1.3)), ("gain", F(-1.5))] },
    FactoryPreset { folder: "M-S", name: "M-S Mic Decode Narrow", description: "Decodes an M/S pair with a narrower stage and a firmer centre", values: &[
        ("ms_input", B(true)), ("width", F(0.7))] },
    // Mixing
    FactoryPreset { folder: "Mixing", name: "Rotate Left 20", description: "Turns a stereo source to the left, keeping its width (a true stereo pan)", values: &[
        ("rotation", F(-20.0))] },
    FactoryPreset { folder: "Mixing", name: "Rotate Right 20", description: "Turns a stereo source to the right, keeping its width (a true stereo pan)", values: &[
        ("rotation", F(20.0))] },
    FactoryPreset { folder: "Mixing", name: "Balance Left", description: "Asymmetry and Rotation together: a balance control acting after Width", values: &[
        ("asymmetry", F(-24.0)), ("rotation", F(-12.0))] },
    FactoryPreset { folder: "Mixing", name: "Narrow Overheads", description: "Width 0.6: tightens wide drum overheads or a stereo room", values: &[
        ("width", F(0.6))] },
    FactoryPreset { folder: "Mixing", name: "Mono", description: "Width 0: folds the source to mono", values: &[
        ("width", F(0.0))] },
    FactoryPreset { folder: "Mixing", name: "Wider Reverb Return", description: "Spreads a reverb return beyond the speakers", values: &[
        ("width", F(1.6)), ("shuffle", F(1.8)), ("freq", F(650.0)), ("gain", F(-2.5))] },
    // Playback systems and microphones
    FactoryPreset { folder: "Systems", name: "Close Speakers", description: "A higher shuffle frequency for one-box and laptop speakers", values: &[
        ("shuffle", F(1.8)), ("freq", F(1100.0)), ("gain", F(-1.0))] },
    FactoryPreset { folder: "Systems", name: "Spaced Pair", description: "A lower shuffle frequency for mics spaced 20 to 30 cm apart", values: &[
        ("shuffle", F(1.6)), ("freq", F(400.0)), ("gain", F(-1.0))] },
    // Special effects
    FactoryPreset { folder: "Special FX", name: "Super Wide", description: "Width 2 and maximum-strength shuffling: far beyond the speakers (check mono)", values: &[
        ("width", F(2.0)), ("shuffle", F(2.5)), ("freq", F(650.0)), ("gain", F(-5.0))] },
    FactoryPreset { folder: "Special FX", name: "Antiphase Edges", description: "Rotated hard: the far side comes back in antiphase for an unnatural, outside-the-speakers effect", values: &[
        ("rotation", F(45.0)), ("width", F(1.5)), ("gain", F(-3.0))] },
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn factory_presets_are_valid() {
        let params = crate::params::BStereoParams::default();
        craft_gui::presets::validate_factory(&params, FACTORY).unwrap();
    }
}
