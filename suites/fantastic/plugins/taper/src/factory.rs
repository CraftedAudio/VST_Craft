//! Factory presets for Taper. Parameters that aren't listed load at their defaults.
//!
//! Settings follow common compression references (Audio Sorcerer, Mastering The Mix, Home Studio
//! Recordings and others): vocals around 2-4:1 with 10-40 ms attack, drums with slower attacks
//! to keep transients, bass with faster attack and longer release, and bus glue at 2-4:1 with
//! 10-30 ms attack aiming for 2-4 dB of gain reduction. Thresholds assume tracks peaking around
//! -10 to -6 dBFS; adjust the threshold to your material first.

use craft_gui::presets::{FactoryPreset, Val::*};
use craft_gui::suite::PluginId;

pub const PLUGIN: PluginId = PluginId::new(&fantastic_kit::SUITE, "Taper");

/// Monitoring states that presets never store or change.
pub const NOT_IN_PRESETS: &[&str] = &["bypass", "audition_trig", "sc_audition"];

pub static FACTORY: &[FactoryPreset] = &[
    // ---- Vocals ----
    FactoryPreset {
        folder: "Vocals",
        name: "Vocal Leveler",
        description: "Automatic ratio and knee; just adjust the threshold",
        values: &[("style", E("Vocal")), ("thresh", F(-24.0)), ("attack", F(5.0)), ("release", F(120.0)), ("auto_gain", B(true))],
    },
    FactoryPreset {
        folder: "Vocals",
        name: "Gentle Opto Vocal",
        description: "Slow, smooth opto leveling with a touch of tube",
        values: &[
            ("style", E("Opto")), ("thresh", F(-22.0)), ("ratio", F(3.0)), ("attack", F(15.0)), ("release", F(300.0)),
            ("auto_gain", B(true)), ("character", E("Tube")), ("drive", F(25.0)),
        ],
    },
    FactoryPreset {
        folder: "Vocals",
        name: "Pop Vocal Upfront",
        description: "4:1 with a medium attack that keeps consonants, for a consistent, forward vocal",
        values: &[("style", E("Versatile")), ("thresh", F(-22.0)), ("ratio", F(4.0)), ("knee", F(6.0)), ("attack", F(8.0)), ("release", F(80.0)), ("auto_gain", B(true))],
    },
    FactoryPreset {
        folder: "Vocals",
        name: "Rap Vocal Control",
        description: "Firm and quick so every word lands at the same level",
        values: &[("style", E("Punch")), ("thresh", F(-24.0)), ("ratio", F(5.0)), ("knee", F(6.0)), ("attack", F(3.0)), ("release", F(60.0)), ("auto_gain", B(true))],
    },
    FactoryPreset {
        folder: "Vocals",
        name: "Ballad Vocal Smooth",
        description: "Low ratio, slow opto release for intimate vocals",
        values: &[("style", E("Opto")), ("thresh", F(-20.0)), ("ratio", F(2.5)), ("attack", F(20.0)), ("release", F(400.0)), ("auto_gain", B(true))],
    },
    FactoryPreset {
        folder: "Vocals",
        name: "Vintage Vocal (Vari-Mu)",
        description: "Tube compression with warm color",
        values: &[
            ("style", E("Vari-Mu")), ("thresh", F(-22.0)), ("ratio", F(4.0)), ("attack", F(15.0)), ("release", F(250.0)),
            ("character", E("Tube")), ("drive", F(20.0)), ("auto_gain", B(true)),
        ],
    },
    FactoryPreset {
        folder: "Vocals",
        name: "Aggressive Rock Vocal",
        description: "Fast, high-ratio feedback compression with grit",
        values: &[
            ("style", E("Classic")), ("thresh", F(-28.0)), ("ratio", F(8.0)), ("attack", F(1.0)), ("release", F(50.0)),
            ("character", E("Diode")), ("drive", F(20.0)), ("auto_gain", B(true)),
        ],
    },
    FactoryPreset {
        folder: "Vocals",
        name: "Backing Vocals Tight",
        description: "Holds stacked backing vocals at one level",
        values: &[("style", E("Versatile")), ("thresh", F(-26.0)), ("ratio", F(6.0)), ("attack", F(5.0)), ("release", F(100.0)), ("auto_gain", B(true))],
    },
    FactoryPreset {
        folder: "Vocals",
        name: "Vocal Peak Catcher",
        description: "Only touches the loudest syllables; use before a leveling compressor",
        values: &[("style", E("Clean")), ("thresh", F(-10.0)), ("ratio", F(10.0)), ("knee", F(3.0)), ("attack", F(0.5)), ("release", F(40.0))],
    },
    FactoryPreset {
        folder: "Vocals",
        name: "Podcast Voice",
        description: "Smooth speech leveling that ignores low-frequency thumps",
        values: &[
            ("style", E("Vocal")), ("thresh", F(-26.0)), ("attack", F(10.0)), ("release", F(150.0)), ("auto_gain", B(true)),
            ("used_1", B(true)), ("shape_1", E("Low Cut")), ("freq_1", F(100.0)), ("slope_1", F(12.0)),
        ],
    },
    // ---- Drums ----
    FactoryPreset {
        folder: "Drums",
        name: "Kick Punch",
        description: "30 ms attack lets the beater through, then the body is held in",
        values: &[("style", E("Punch")), ("thresh", F(-20.0)), ("ratio", F(4.0)), ("attack", F(30.0)), ("release", F(100.0)), ("auto_gain", B(true))],
    },
    FactoryPreset {
        folder: "Drums",
        name: "Kick Tight",
        description: "Faster attack and shorter sustain for busy grooves",
        values: &[("style", E("Clean")), ("thresh", F(-20.0)), ("ratio", F(5.0)), ("attack", F(4.0)), ("release", F(100.0)), ("auto_gain", B(true))],
    },
    FactoryPreset {
        folder: "Drums",
        name: "Snare Crack",
        description: "Emphasizes the crack: medium attack, quick release",
        values: &[("style", E("Punch")), ("thresh", F(-22.0)), ("ratio", F(4.0)), ("attack", F(10.0)), ("release", F(80.0)), ("auto_gain", B(true))],
    },
    FactoryPreset {
        folder: "Drums",
        name: "Snare Fat",
        description: "Fast feedback compression that brings up the body",
        values: &[("style", E("Classic")), ("thresh", F(-24.0)), ("ratio", F(4.0)), ("attack", F(3.0)), ("release", F(150.0)), ("auto_gain", B(true))],
    },
    FactoryPreset {
        folder: "Drums",
        name: "Toms Sustain",
        description: "Brings out the tom decay",
        values: &[("style", E("Smooth")), ("thresh", F(-24.0)), ("ratio", F(3.0)), ("attack", F(15.0)), ("release", F(200.0)), ("auto_gain", B(true))],
    },
    FactoryPreset {
        folder: "Drums",
        name: "Overheads Gentle",
        description: "Light, slow compression that keeps cymbals natural",
        values: &[("style", E("Smooth")), ("thresh", F(-18.0)), ("ratio", F(2.0)), ("knee", F(12.0)), ("attack", F(30.0)), ("release", F(150.0)), ("auto_gain", B(true))],
    },
    FactoryPreset {
        folder: "Drums",
        name: "Room Mic Crush",
        description: "Heavily squashed room mics for size and excitement",
        values: &[
            ("style", E("Punch")), ("thresh", F(-35.0)), ("ratio", F(20.0)), ("attack", F(1.0)), ("release", F(150.0)),
            ("character", E("Diode")), ("drive", F(30.0)), ("auto_gain", B(true)),
        ],
    },
    FactoryPreset {
        folder: "Drums",
        name: "Drum Bus Glue",
        description: "Bus compression that ignores the kick's low end",
        values: &[
            ("style", E("Bus")), ("thresh", F(-18.0)), ("ratio", F(2.0)), ("attack", F(30.0)), ("release", F(150.0)),
            ("auto_release", B(true)), ("knee", F(12.0)), ("auto_gain", B(true)),
            ("used_1", B(true)), ("shape_1", E("Low Cut")), ("freq_1", F(80.0)), ("slope_1", F(12.0)),
        ],
    },
    FactoryPreset {
        folder: "Drums",
        name: "Drum Bus Punch",
        description: "4:1 bus compression with a slow attack for extra smack",
        values: &[
            ("style", E("Bus")), ("thresh", F(-20.0)), ("ratio", F(4.0)), ("attack", F(30.0)), ("release", F(100.0)), ("auto_gain", B(true)),
            ("used_1", B(true)), ("shape_1", E("Low Cut")), ("freq_1", F(100.0)), ("slope_1", F(12.0)),
        ],
    },
    FactoryPreset {
        folder: "Drums",
        name: "Parallel Smash",
        description: "Heavy, saturated compression blended under the dry signal",
        values: &[
            ("style", E("Punch")), ("thresh", F(-36.0)), ("ratio", F(10.0)), ("attack", F(1.0)), ("release", F(80.0)),
            ("wet_gain", F(-6.0)), ("dry_gain", F(0.0)), ("character", E("Diode")), ("drive", F(40.0)),
        ],
    },
    FactoryPreset {
        folder: "Drums",
        name: "New York Parallel",
        description: "Classic parallel drum compression: hard squash mixed under the dry kit",
        values: &[
            ("style", E("Punch")), ("thresh", F(-30.0)), ("ratio", F(8.0)), ("attack", F(2.0)), ("release", F(100.0)),
            ("wet_gain", F(-8.0)), ("dry_gain", F(0.0)),
        ],
    },
    // ---- Bass ----
    FactoryPreset {
        folder: "Bass",
        name: "Bass Control",
        description: "Classic feedback compression with tube warmth",
        values: &[
            ("style", E("Classic")), ("thresh", F(-20.0)), ("ratio", F(4.0)), ("attack", F(20.0)), ("release", F(120.0)),
            ("character", E("Tube")), ("drive", F(30.0)),
        ],
    },
    FactoryPreset {
        folder: "Bass",
        name: "Bass DI Even",
        description: "Opto smoothing for steady notes",
        values: &[("style", E("Opto")), ("thresh", F(-22.0)), ("ratio", F(4.0)), ("attack", F(10.0)), ("release", F(300.0)), ("auto_gain", B(true))],
    },
    FactoryPreset {
        folder: "Bass",
        name: "Bass Pick Attack",
        description: "Lets the pick or finger attack through, evens the sustain",
        values: &[("style", E("Punch")), ("thresh", F(-22.0)), ("ratio", F(4.0)), ("attack", F(25.0)), ("release", F(120.0)), ("auto_gain", B(true))],
    },
    FactoryPreset {
        folder: "Bass",
        name: "Slap Bass Tamer",
        description: "Catches the slap and pop peaks quickly",
        values: &[("style", E("Clean")), ("thresh", F(-16.0)), ("ratio", F(8.0)), ("knee", F(3.0)), ("attack", F(0.5)), ("release", F(80.0)), ("auto_gain", B(true))],
    },
    FactoryPreset {
        folder: "Bass",
        name: "808 Glue",
        description: "Slow attack keeps the 808 click, gentle hold on the tail",
        values: &[("style", E("Clean")), ("thresh", F(-18.0)), ("ratio", F(3.0)), ("attack", F(30.0)), ("release", F(200.0)), ("auto_gain", B(true))],
    },
    // ---- Guitars ----
    FactoryPreset {
        folder: "Guitars",
        name: "Acoustic Guitar Even",
        description: "Smooth opto leveling for strummed or picked acoustic",
        values: &[("style", E("Opto")), ("thresh", F(-22.0)), ("ratio", F(3.0)), ("attack", F(10.0)), ("release", F(150.0)), ("auto_gain", B(true))],
    },
    FactoryPreset {
        folder: "Guitars",
        name: "Electric Sustain",
        description: "Longer sustain for clean leads and arpeggios",
        values: &[("style", E("Classic")), ("thresh", F(-26.0)), ("ratio", F(4.0)), ("attack", F(20.0)), ("release", F(200.0)), ("auto_gain", B(true))],
    },
    FactoryPreset {
        folder: "Guitars",
        name: "Funk Guitar Snap",
        description: "Snappy, even clean-guitar rhythm parts",
        values: &[("style", E("Punch")), ("thresh", F(-24.0)), ("ratio", F(5.0)), ("attack", F(3.0)), ("release", F(60.0)), ("auto_gain", B(true))],
    },
    // ---- Keys ----
    FactoryPreset {
        folder: "Keys",
        name: "Piano Natural",
        description: "Soft-knee, low-ratio control that keeps the playing dynamic",
        values: &[("style", E("Smooth")), ("thresh", F(-20.0)), ("ratio", F(2.0)), ("knee", F(18.0)), ("attack", F(20.0)), ("release", F(200.0)), ("auto_gain", B(true))],
    },
    FactoryPreset {
        folder: "Keys",
        name: "Synth Pad Glue",
        description: "Slow and gentle, evens out pad swells",
        values: &[("style", E("Smooth")), ("thresh", F(-20.0)), ("ratio", F(2.0)), ("attack", F(50.0)), ("release", F(400.0)), ("auto_gain", B(true))],
    },
    // ---- Mix Bus ----
    FactoryPreset {
        folder: "Mix Bus",
        name: "Mix Bus Glue",
        description: "Low ratio, slow and smooth",
        values: &[
            ("style", E("Smooth")), ("thresh", F(-16.0)), ("ratio", F(1.5)), ("attack", F(30.0)), ("release", F(200.0)),
            ("auto_release", B(true)), ("knee", F(18.0)), ("auto_gain", B(true)),
        ],
    },
    FactoryPreset {
        folder: "Mix Bus",
        name: "Console Bus 4:1",
        description: "The classic console bus setting: 4:1, 30 ms attack, auto release, a couple of dB of reduction",
        values: &[
            ("style", E("Bus")), ("thresh", F(-14.0)), ("ratio", F(4.0)), ("knee", F(6.0)), ("attack", F(30.0)), ("release", F(150.0)),
            ("auto_release", B(true)), ("auto_gain", B(true)),
        ],
    },
    FactoryPreset {
        folder: "Mix Bus",
        name: "Gentle 2-Bus",
        description: "2:1 with a slow release, for 1-2 dB of glue",
        values: &[("style", E("Bus")), ("thresh", F(-12.0)), ("ratio", F(2.0)), ("knee", F(12.0)), ("attack", F(30.0)), ("release", F(300.0)), ("auto_gain", B(true))],
    },
    FactoryPreset {
        folder: "Mix Bus",
        name: "Instrument Bus Glue",
        description: "Ties guitars, keys or backing vocals together on a group bus",
        values: &[("style", E("Bus")), ("thresh", F(-18.0)), ("ratio", F(2.0)), ("knee", F(12.0)), ("attack", F(20.0)), ("release", F(150.0)), ("auto_release", B(true)), ("auto_gain", B(true))],
    },
    // ---- Mastering ----
    FactoryPreset {
        folder: "Mastering",
        name: "Transparent Master",
        description: "Catches peaks transparently with lookahead and oversampling",
        values: &[
            ("style", E("Mastering")), ("thresh", F(-10.0)), ("ratio", F(1.5)), ("attack", F(10.0)), ("release", F(250.0)),
            ("auto_release", B(true)), ("max_lookahead", E("5 ms")), ("lookahead", F(2.0)), ("oversampling", E("4x")),
        ],
    },
    FactoryPreset {
        folder: "Mastering",
        name: "Mastering Glue",
        description: "Very low ratio and wide knee: 1-2 dB of density",
        values: &[("style", E("Mastering")), ("thresh", F(-14.0)), ("ratio", F(1.3)), ("knee", F(24.0)), ("attack", F(30.0)), ("release", F(200.0)), ("auto_gain", B(true))],
    },
    FactoryPreset {
        folder: "Mastering",
        name: "Vari-Mu Master Warmth",
        description: "Tube-style mastering compression with gentle color",
        values: &[
            ("style", E("Vari-Mu")), ("thresh", F(-14.0)), ("ratio", F(1.5)), ("attack", F(30.0)), ("release", F(300.0)),
            ("character", E("Tube")), ("drive", F(15.0)), ("auto_gain", B(true)), ("oversampling", E("4x")),
        ],
    },
    FactoryPreset {
        folder: "Mastering",
        name: "Master (No Bass Pumping)",
        description: "A side chain low cut keeps the kick and bass from driving the compressor",
        values: &[
            ("style", E("Mastering")), ("thresh", F(-14.0)), ("ratio", F(2.0)), ("attack", F(20.0)), ("release", F(150.0)), ("auto_gain", B(true)),
            ("used_1", B(true)), ("shape_1", E("Low Cut")), ("freq_1", F(120.0)), ("slope_1", F(12.0)),
        ],
    },
    FactoryPreset {
        folder: "Mastering",
        name: "Mid Only Control",
        description: "Compresses the center only and leaves the stereo image alone",
        values: &[("style", E("Clean")), ("thresh", F(-16.0)), ("ratio", F(2.0)), ("link", F(200.0)), ("link_mode", E("Mid"))],
    },
    // ---- Side Chain ----
    FactoryPreset {
        folder: "Side Chain",
        name: "Kick Ducks Bass",
        description: "Route the kick to the side chain: the bass steps aside on every hit",
        values: &[("style", E("Clean")), ("sc_input", E("External")), ("thresh", F(-30.0)), ("ratio", F(6.0)), ("attack", F(1.0)), ("release", F(120.0))],
    },
    FactoryPreset {
        folder: "Side Chain",
        name: "Voice-Over Ducker",
        description: "Route the voice to the side chain: music dips smoothly under speech",
        values: &[("style", E("Smooth")), ("sc_input", E("External")), ("thresh", F(-30.0)), ("ratio", F(4.0)), ("range", F(10.0)), ("attack", F(10.0)), ("release", F(400.0))],
    },
    FactoryPreset {
        folder: "Side Chain",
        name: "Tempo Pump",
        description: "Ducks on every beat, synced to the host tempo",
        values: &[
            ("style", E("Pumping")), ("sc_input", E("Host Sync")), ("sync_rate", E("1/4")), ("sync_length", F(30.0)),
            ("thresh", F(-30.0)), ("ratio", F(100.0)), ("attack", F(1.0)), ("release", F(180.0)), ("range", F(18.0)),
        ],
    },
    FactoryPreset {
        folder: "Side Chain",
        name: "MIDI Pump",
        description: "Ducks on every incoming MIDI note",
        values: &[("style", E("Pumping")), ("sc_input", E("MIDI")), ("thresh", F(-30.0)), ("ratio", F(100.0)), ("attack", F(1.0)), ("release", F(160.0)), ("range", F(15.0))],
    },
    // ---- Creative ----
    FactoryPreset {
        folder: "Creative",
        name: "Upward Detail",
        description: "Brings up quiet details without touching the peaks",
        values: &[("style", E("Upward")), ("thresh", F(-30.0)), ("ratio", F(2.0)), ("range", F(10.0))],
    },
    FactoryPreset {
        folder: "Creative",
        name: "TTM Maximizer",
        description: "Three-band upward and downward compression; threshold acts as a target",
        values: &[("style", E("TTM")), ("thresh", F(-20.0)), ("ratio", F(4.0)), ("knee", F(12.0))],
    },
    FactoryPreset {
        folder: "Creative",
        name: "Lo-Fi Squash",
        description: "Brickwall squash with heavy diode drive",
        values: &[
            ("style", E("Classic")), ("thresh", F(-30.0)), ("ratio", F(100.0)), ("attack", F(0.1)), ("release", F(50.0)),
            ("character", E("Diode")), ("drive", F(70.0)), ("auto_gain", B(true)),
        ],
    },
    FactoryPreset {
        folder: "Creative",
        name: "Breathing Room",
        description: "Pumping release that makes ambience swell between hits",
        values: &[("style", E("Pumping")), ("thresh", F(-30.0)), ("ratio", F(10.0)), ("attack", F(2.0)), ("release", F(300.0)), ("auto_gain", B(true))],
    },
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn factory_presets_reference_real_parameters() {
        let params = crate::params::TaperParams::default();
        craft_gui::presets::validate_factory(&params, FACTORY).unwrap();
    }
}
