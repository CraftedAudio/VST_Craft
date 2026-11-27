//! Factory presets for Latch. Parameters that aren't listed load at their defaults.

use craft_gui::presets::{FactoryPreset, Val::*};
use craft_gui::suite::PluginId;

pub const PLUGIN: PluginId = PluginId::new(&fantastic_kit::SUITE, "Latch");

/// Monitoring states that presets never store or change.
pub const NOT_IN_PRESETS: &[&str] = &["bypass", "sc_audition"];

pub static FACTORY: &[FactoryPreset] = &[
    FactoryPreset {
        folder: "Drums",
        name: "Kick Gate",
        description: "Tight gate that cuts bleed between kick hits",
        values: &[("style", E("Classic")), ("thresh", F(-30.0)), ("ratio", F(100.0)), ("range", F(40.0)), ("attack", F(0.05)), ("hold", F(40.0)), ("release", F(80.0)), ("lookahead_on", B(true)), ("lookahead", F(1.0))],
    },
    FactoryPreset {
        folder: "Drums",
        name: "Snare Gate (Hi-Hat Filtered)",
        description: "Triggers on the snare body only, ignoring hi-hat bleed",
        values: &[
            ("style", E("Classic")), ("thresh", F(-28.0)), ("ratio", F(100.0)), ("range", F(30.0)), ("attack", F(0.1)), ("hold", F(60.0)), ("release", F(120.0)),
            ("expert", B(true)), ("sc_hp", F(150.0)), ("sc_lp", F(2500.0)), ("lookahead_on", B(true)),
        ],
    },
    FactoryPreset {
        folder: "Drums",
        name: "Tom Expander",
        description: "Gentle expansion that keeps tom resonance natural",
        values: &[("style", E("Clean")), ("thresh", F(-35.0)), ("ratio", F(3.0)), ("range", F(18.0)), ("attack", F(1.0)), ("hold", F(80.0)), ("release", F(300.0))],
    },
    FactoryPreset {
        folder: "Vocals",
        name: "Vocal Noise Reduction",
        description: "Quietly lowers room noise between phrases",
        values: &[("style", E("Vocal")), ("thresh", F(-45.0)), ("ratio", F(3.0)), ("range", F(15.0)), ("attack", F(5.0)), ("hold", F(50.0)), ("release", F(250.0))],
    },
    FactoryPreset {
        folder: "Vocals",
        name: "Podcast Gate",
        description: "Keeps spoken word clean without cutting breaths harshly",
        values: &[("style", E("Vocal")), ("thresh", F(-42.0)), ("ratio", F(5.0)), ("range", F(25.0)), ("attack", F(3.0)), ("hold", F(100.0)), ("release", F(400.0))],
    },
    FactoryPreset {
        folder: "Guitar",
        name: "Guitar Before Distortion",
        description: "Follows the guitar's natural decay to tame noise before an amp",
        values: &[("style", E("Guitar")), ("thresh", F(-50.0)), ("ratio", F(3.0)), ("range", F(30.0)), ("attack", F(0.5)), ("release", F(150.0))],
    },
    FactoryPreset {
        folder: "Mixing",
        name: "Upward Punch",
        description: "Upward expansion that adds life to transients",
        values: &[("style", E("Upward")), ("up_thresh", F(-18.0)), ("up_ratio", F(1.3)), ("range", F(6.0)), ("attack", F(2.0)), ("release", F(80.0))],
    },
    FactoryPreset {
        folder: "Mixing",
        name: "Stereo Expander (Side)",
        description: "Expands only the side signal for more stereo dynamics",
        values: &[
            ("style", E("Clean")), ("channel_mode", E("Mid/Side")), ("thresh", F(-40.0)), ("ratio", F(2.0)), ("range", F(8.0)),
            ("expert", B(true)), ("sc_mix_l", F(-1.0)), ("sc_mix_r", F(1.0)), ("sc_gain_l", F(-36.0)),
        ],
    },
    FactoryPreset {
        folder: "Ducking",
        name: "Voice-Over Ducking",
        description: "Route the voice to the side chain: the music dips while it speaks",
        values: &[
            ("style", E("Ducking")), ("thresh", F(-35.0)), ("ratio", F(100.0)), ("range", F(10.0)), ("attack", F(20.0)), ("hold", F(150.0)), ("release", F(600.0)),
            ("expert", B(true)), ("sc_ext", B(true)),
        ],
    },
    FactoryPreset {
        folder: "Ducking",
        name: "Sidechain Pump",
        description: "Classic dance pumping from a kick on the side chain",
        values: &[
            ("style", E("Ducking")), ("thresh", F(-25.0)), ("ratio", F(100.0)), ("range", F(18.0)), ("attack", F(1.0)), ("hold", F(20.0)), ("release", F(180.0)),
            ("expert", B(true)), ("sc_ext", B(true)), ("sc_lp", F(150.0)),
        ],
    },
    FactoryPreset {
        folder: "Creative",
        name: "Parallel Gate",
        description: "Gated drums blended with the untouched signal",
        values: &[("style", E("Classic")), ("thresh", F(-25.0)), ("ratio", F(100.0)), ("range", F(60.0)), ("hold", F(30.0)), ("release", F(60.0)), ("expert", B(true)), ("dry", F(-12.0))],
    },
    // Drum gate starting points from common gating guides: fast attacks (0-3 ms kick, 0-5 ms
    // snare), hold around 100 ms, short to moderate release, a moderate range rather than full
    // muting, and side chain filtering so other drums don't open the gate
    FactoryPreset {
        folder: "Drums",
        name: "Kick Gate (Snare Rejection)",
        description: "Side chain low pass at 200 Hz so snare and cymbals can't open the kick gate",
        values: &[
            ("style", E("Classic")), ("thresh", F(-30.0)), ("ratio", F(100.0)), ("range", F(30.0)), ("attack", F(0.5)),
            ("hold", F(100.0)), ("release", F(80.0)), ("expert", B(true)), ("sc_lp", F(200.0)), ("lookahead_on", B(true)), ("lookahead", F(1.0)),
        ],
    },
    FactoryPreset {
        folder: "Drums",
        name: "Snare Gate Natural",
        description: "Moderate range and a longer hold keep the snare's natural decay",
        values: &[("style", E("Classic")), ("thresh", F(-28.0)), ("ratio", F(100.0)), ("range", F(15.0)), ("attack", F(0.5)), ("hold", F(120.0)), ("release", F(150.0)), ("lookahead_on", B(true))],
    },
    FactoryPreset {
        folder: "Drums",
        name: "Snare Gate Tight",
        description: "Short and punchy, filtered so hi-hat spill can't trigger it",
        values: &[
            ("style", E("Classic")), ("thresh", F(-26.0)), ("ratio", F(100.0)), ("range", F(40.0)), ("attack", F(0.1)), ("hold", F(60.0)), ("release", F(60.0)),
            ("expert", B(true)), ("sc_hp", F(150.0)), ("sc_lp", F(3000.0)), ("lookahead_on", B(true)),
        ],
    },
    FactoryPreset {
        folder: "Drums",
        name: "Rack Tom Gate",
        description: "Opens on tom hits only and lets them ring out",
        values: &[
            ("style", E("Classic")), ("thresh", F(-30.0)), ("ratio", F(100.0)), ("range", F(18.0)), ("attack", F(0.5)), ("hold", F(150.0)), ("release", F(300.0)),
            ("expert", B(true)), ("sc_hp", F(70.0)), ("sc_lp", F(1200.0)), ("lookahead_on", B(true)),
        ],
    },
    FactoryPreset {
        folder: "Drums",
        name: "Floor Tom Gate",
        description: "Longer release for the floor tom's sustain",
        values: &[
            ("style", E("Classic")), ("thresh", F(-30.0)), ("ratio", F(100.0)), ("range", F(18.0)), ("attack", F(0.5)), ("hold", F(200.0)), ("release", F(400.0)),
            ("expert", B(true)), ("sc_hp", F(50.0)), ("sc_lp", F(600.0)), ("lookahead_on", B(true)),
        ],
    },
    FactoryPreset {
        folder: "Drums",
        name: "Hi-Hat Bleed Reducer",
        description: "Gentle expansion that triggers only on the hats' high frequencies",
        values: &[
            ("style", E("Clean")), ("thresh", F(-34.0)), ("ratio", F(3.0)), ("range", F(10.0)), ("attack", F(0.5)), ("hold", F(40.0)), ("release", F(100.0)),
            ("expert", B(true)), ("sc_hp", F(4000.0)),
        ],
    },
    FactoryPreset {
        folder: "Drums",
        name: "Gated Room Ambience",
        description: "The classic gated room: big ambience chopped off after each hit",
        values: &[("style", E("Classic")), ("thresh", F(-24.0)), ("ratio", F(100.0)), ("range", F(40.0)), ("attack", F(0.1)), ("hold", F(200.0)), ("release", F(50.0))],
    },
    FactoryPreset {
        folder: "Bass & Guitar",
        name: "Bass DI Noise Floor",
        description: "Lowers hum and hiss between bass notes without cutting the decay",
        values: &[("style", E("Clean")), ("thresh", F(-50.0)), ("ratio", F(3.0)), ("range", F(20.0)), ("attack", F(1.0)), ("hold", F(50.0)), ("release", F(200.0))],
    },
    FactoryPreset {
        folder: "Bass & Guitar",
        name: "Guitar Amp Hiss",
        description: "Follows the guitar's decay and lowers amp hiss between phrases",
        values: &[("style", E("Guitar")), ("thresh", F(-55.0)), ("ratio", F(5.0)), ("range", F(30.0)), ("attack", F(0.5)), ("release", F(200.0))],
    },
    FactoryPreset {
        folder: "Bass & Guitar",
        name: "Metal Rhythm Tight Gate",
        description: "Hard, fast gate for high-gain rhythm guitars and chugs",
        values: &[("style", E("Guitar")), ("thresh", F(-45.0)), ("ratio", F(100.0)), ("range", F(60.0)), ("attack", F(0.1)), ("hold", F(20.0)), ("release", F(30.0))],
    },
    FactoryPreset {
        folder: "Vocals",
        name: "Breath Reducer",
        description: "Lowers breaths a few dB rather than cutting them out",
        values: &[("style", E("Vocal")), ("thresh", F(-38.0)), ("ratio", F(2.0)), ("range", F(8.0)), ("attack", F(5.0)), ("hold", F(60.0)), ("release", F(200.0))],
    },
    FactoryPreset {
        folder: "Vocals",
        name: "Live Vocal Bleed",
        description: "Keeps stage bleed down between sung lines",
        values: &[("style", E("Vocal")), ("thresh", F(-36.0)), ("ratio", F(4.0)), ("range", F(12.0)), ("attack", F(3.0)), ("hold", F(150.0)), ("release", F(300.0))],
    },
    FactoryPreset {
        folder: "Vocals",
        name: "Interview Mic Bleed",
        description: "Two-person recordings: each mic dips while its talker is silent",
        values: &[("style", E("Vocal")), ("thresh", F(-40.0)), ("ratio", F(3.0)), ("range", F(10.0)), ("attack", F(5.0)), ("hold", F(200.0)), ("release", F(400.0))],
    },
    FactoryPreset {
        folder: "Mixing",
        name: "Mix Bus Expander",
        description: "Gentle downward expansion that restores some dynamics to a flat mix",
        values: &[("style", E("Clean")), ("thresh", F(-30.0)), ("ratio", F(1.5)), ("range", F(4.0)), ("attack", F(5.0)), ("release", F(300.0))],
    },
    FactoryPreset {
        folder: "Mixing",
        name: "Upward Drum Snap",
        description: "Upward expansion of the drum bus for extra transient snap",
        values: &[("style", E("Upward")), ("up_thresh", F(-20.0)), ("up_ratio", F(1.5)), ("range", F(6.0)), ("attack", F(1.0)), ("release", F(60.0))],
    },
    FactoryPreset {
        folder: "Creative",
        name: "MIDI Trance Gate",
        description: "Only MIDI notes open the gate: sequence rhythmic chops from a MIDI track",
        values: &[("style", E("Classic")), ("thresh", F(0.0)), ("ratio", F(100.0)), ("range", F(40.0)), ("attack", F(1.0)), ("hold", F(0.0)), ("release", F(20.0)), ("midi", B(true))],
    },
    FactoryPreset {
        folder: "Ducking",
        name: "Music Under Dialogue",
        description: "Gentle ducking for background music under narration (voice on the side chain)",
        values: &[
            ("style", E("Ducking")), ("thresh", F(-38.0)), ("ratio", F(100.0)), ("range", F(6.0)), ("attack", F(50.0)), ("hold", F(250.0)), ("release", F(800.0)),
            ("expert", B(true)), ("sc_ext", B(true)),
        ],
    },];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn factory_presets_reference_real_parameters() {
        let params = crate::params::LatchParams::default();
        craft_gui::presets::validate_factory(&params, FACTORY).unwrap();
    }
}
