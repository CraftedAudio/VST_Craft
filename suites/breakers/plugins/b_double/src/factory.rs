//! Factory presets for B-Double. Parameters that aren't listed load at their defaults: voices 1-4
//! on (the four-voice spread), voices 5 and 6 off, direct at unity, flat shelves.
//!
//! Following the guide's starting point: small detunes of a few cents either way, panned apart,
//! at -12 to -6 dB. Bigger detunes, modulation, the octave and feedback make the effects.

use craft_gui::presets::{FactoryPreset, Val::*};
use craft_gui::suite::PluginId;

pub const PLUGIN: PluginId = PluginId::new(&breakers_kit::SUITE, "B-Double");

/// Monitoring states and momentary buttons that presets never store or change.
pub const NOT_IN_PRESETS: &[&str] = &["bypass", "mod_reset"];

pub static FACTORY: &[FactoryPreset] = &[
    FactoryPreset { folder: "", name: "Four Voice Spread", description: "The four-voice starting point: two voices each side, a few cents apart", values: &[] },
    // Doubles
    FactoryPreset { folder: "Doubles", name: "Two Voice Basic", description: "One voice each side, 4 cents down and up: opens up a vocal or guitar", values: &[
        ("v1_detune", F(-4.0)), ("v1_delay", F(9.4)), ("v1_gain", F(-6.0)), ("v1_pan", F(45.0)),
        ("v2_detune", F(4.0)), ("v2_delay", F(23.7)), ("v2_gain", F(-6.0)), ("v2_pan", F(-45.0)),
        ("v3_on", B(false)), ("v4_on", B(false))] },
    FactoryPreset { folder: "Doubles", name: "Wide Open", description: "Two voices at -6 dB with a slow drift: as wide as a doubled take gets", values: &[
        ("v1_detune", F(-6.0)), ("v1_depth", F(3.0)), ("v1_rate", F(0.4)), ("v1_gain", F(-6.0)),
        ("v2_detune", F(6.0)), ("v2_depth", F(-3.0)), ("v2_rate", F(0.5)), ("v2_gain", F(-6.0)),
        ("v3_on", B(false)), ("v4_on", B(false))] },
    FactoryPreset { folder: "Doubles", name: "Subtle Thickener", description: "Four quiet voices close to the source: more body without obvious width", values: &[
        ("v1_gain", F(-15.0)), ("v1_pan", F(-20.0)), ("v1_detune", F(-3.0)),
        ("v2_gain", F(-18.0)), ("v2_pan", F(20.0)), ("v2_detune", F(3.0)),
        ("v3_gain", F(-15.0)), ("v3_pan", F(30.0)), ("v3_detune", F(2.0)),
        ("v4_gain", F(-18.0)), ("v4_pan", F(-30.0)), ("v4_detune", F(-2.0))] },
    FactoryPreset { folder: "Doubles", name: "Six Voice Choir", description: "All six voices spread across the stereo field: a section from one take", values: &[
        ("v1_detune", F(-9.0)), ("v1_delay", F(12.0)), ("v1_depth", F(4.0)), ("v1_rate", F(0.6)),
        ("v2_detune", F(7.0)), ("v2_delay", F(19.0)), ("v2_depth", F(-4.0)), ("v2_rate", F(0.7)),
        ("v3_detune", F(11.0)), ("v3_delay", F(26.0)), ("v3_pan", F(25.0)),
        ("v4_detune", F(-12.0)), ("v4_delay", F(33.0)), ("v4_pan", F(-25.0)),
        ("v5_on", B(true)), ("v5_detune", F(-5.0)), ("v5_delay", F(40.0)), ("v5_pan", F(-10.0)),
        ("v6_on", B(true)), ("v6_detune", F(5.0)), ("v6_delay", F(46.0)), ("v6_pan", F(10.0)),
        ("direct_gain", F(-2.0)), ("high_gain", F(-3.0)), ("high_freq", F(6000.0))] },
    FactoryPreset { folder: "Doubles", name: "Tight Aligned Double", description: "Align on, voices 0 to 3 ms from the source: thick without echo", values: &[
        ("align", B(true)),
        ("v1_delay", F(0.0)), ("v1_detune", F(-7.0)), ("v1_gain", F(-8.0)),
        ("v2_delay", F(2.0)), ("v2_detune", F(7.0)), ("v2_gain", F(-8.0)),
        ("v3_on", B(false)), ("v4_on", B(false))] },
    // Vocals
    FactoryPreset { folder: "Vocals", name: "Lead Vocal Width", description: "Voices behind the lead, low end trimmed so the center stays clear", values: &[
        ("v1_detune", F(-6.0)), ("v1_gain", F(-10.0)), ("v2_detune", F(6.0)), ("v2_gain", F(-12.0)),
        ("v3_detune", F(9.0)), ("v3_gain", F(-14.0)), ("v4_detune", F(-9.0)), ("v4_gain", F(-14.0)),
        ("low_gain", F(-12.0)), ("low_freq", F(250.0))] },
    FactoryPreset { folder: "Vocals", name: "Backing Vocal Stack", description: "Wider detunes and later voices: one backing part becomes a group", values: &[
        ("v1_detune", F(-12.0)), ("v1_delay", F(18.0)), ("v1_gain", F(-4.0)),
        ("v2_detune", F(14.0)), ("v2_delay", F(27.0)), ("v2_gain", F(-4.0)),
        ("v3_detune", F(8.0)), ("v3_delay", F(34.0)), ("v3_gain", F(-6.0)),
        ("v4_detune", F(-9.0)), ("v4_delay", F(41.0)), ("v4_gain", F(-6.0)),
        ("direct_gain", F(-3.0)), ("high_gain", F(-4.0)), ("high_freq", F(5000.0))] },
    FactoryPreset { folder: "Vocals", name: "Octave Under", description: "One voice an octave down in the middle: a deeper twin for chants and hooks", values: &[
        ("v1_oct", B(true)), ("v1_detune", F(0.0)), ("v1_pan", F(0.0)), ("v1_gain", F(-9.0)), ("v1_delay", F(8.0)),
        ("v2_on", B(false)), ("v3_on", B(false)), ("v4_on", B(false)), ("range", E("20 Hz")),
        ("high_gain", F(-6.0)), ("high_freq", F(3000.0))] },
    // Instruments
    FactoryPreset { folder: "Instruments", name: "Guitar Double Track", description: "Two wide voices with different timings: a single rhythm part sounds double-tracked", values: &[
        ("v1_detune", F(-8.0)), ("v1_delay", F(14.0)), ("v1_gain", F(-4.0)),
        ("v2_detune", F(8.0)), ("v2_delay", F(28.0)), ("v2_gain", F(-4.0)),
        ("v3_on", B(false)), ("v4_on", B(false)), ("low_gain", F(-6.0)), ("low_freq", F(150.0))] },
    FactoryPreset { folder: "Instruments", name: "Bass Widener", description: "The 20 Hz range for bass; voices keep the lows out so the bottom stays mono", values: &[
        ("range", E("20 Hz")), ("align", B(true)),
        ("v1_detune", F(-5.0)), ("v1_delay", F(4.0)), ("v1_gain", F(-8.0)),
        ("v2_detune", F(5.0)), ("v2_delay", F(7.0)), ("v2_gain", F(-8.0)),
        ("v3_on", B(false)), ("v4_on", B(false)), ("low_gain", F(-40.0)), ("low_freq", F(300.0))] },
    FactoryPreset { folder: "Instruments", name: "Keys Shimmer", description: "Slowly moving voices high in the spectrum: life for pads and electric pianos", values: &[
        ("v1_depth", F(8.0)), ("v1_rate", F(0.3)), ("v2_depth", F(-8.0)), ("v2_rate", F(0.35)),
        ("v3_depth", F(6.0)), ("v3_rate", F(0.45)), ("v4_depth", F(-6.0)), ("v4_rate", F(0.5)),
        ("low_gain", F(-18.0)), ("low_freq", F(400.0)), ("high_gain", F(3.0)), ("high_freq", F(4000.0))] },
    // Effects
    FactoryPreset { folder: "Effects", name: "Vintage Chorus", description: "Modulated voices close to the source: a classic rack chorus", values: &[
        ("align", B(true)),
        ("v1_delay", F(6.0)), ("v1_detune", F(0.0)), ("v1_depth", F(12.0)), ("v1_rate", F(0.8)),
        ("v2_delay", F(9.0)), ("v2_detune", F(0.0)), ("v2_depth", F(-12.0)), ("v2_rate", F(0.8)),
        ("v3_on", B(false)), ("v4_on", B(false))] },
    FactoryPreset { folder: "Effects", name: "Seasick", description: "Deep, slow, unsynced modulation: an out-of-tune, wobbly tape feel", values: &[
        ("v1_depth", F(45.0)), ("v1_rate", F(0.5)), ("v2_depth", F(-40.0)), ("v2_rate", F(0.43)),
        ("v3_depth", F(30.0)), ("v3_rate", F(0.7)), ("v4_depth", F(-35.0)), ("v4_rate", F(0.62))] },
    FactoryPreset { folder: "Effects", name: "Rising Spiral", description: "Feedback through a detuned voice: each repeat climbs a little higher", values: &[
        ("v1_detune", F(50.0)), ("v1_delay", F(90.0)), ("v1_fdbk", F(55.0)), ("v1_gain", F(-4.0)), ("v1_pan", F(-30.0)),
        ("v2_detune", F(-50.0)), ("v2_delay", F(75.0)), ("v2_fdbk", F(50.0)), ("v2_gain", F(-6.0)), ("v2_pan", F(30.0)),
        ("v3_on", B(false)), ("v4_on", B(false)), ("fb_hp", F(200.0))] },
    FactoryPreset { folder: "Effects", name: "Ring Mod Buzz", description: "Fast pitch modulation in the audio range: metallic, synthetic tones", values: &[
        ("v1_depth", F(150.0)), ("v1_rate", F(180.0)), ("v1_gain", F(-3.0)),
        ("v2_depth", F(-150.0)), ("v2_rate", F(240.0)), ("v2_gain", F(-3.0)),
        ("v3_on", B(false)), ("v4_on", B(false)), ("direct_gain", F(-6.0))] },
    FactoryPreset { folder: "Effects", name: "Octave Slapback", description: "An octave-down slap with a little feedback: big, dark and retro", values: &[
        ("v1_oct", B(true)), ("v1_delay", F(95.0)), ("v1_fdbk", F(20.0)), ("v1_pan", F(-20.0)), ("v1_gain", F(-6.0)),
        ("v2_delay", F(85.0)), ("v2_detune", F(0.0)), ("v2_fdbk", F(15.0)), ("v2_pan", F(20.0)), ("v2_gain", F(-9.0)),
        ("v3_on", B(false)), ("v4_on", B(false)), ("high_gain", F(-8.0)), ("high_freq", F(2500.0))] },
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn factory_presets_are_valid() {
        let params = crate::params::BDoubleParams::default();
        craft_gui::presets::validate_factory(&params, FACTORY).unwrap();
    }
}
