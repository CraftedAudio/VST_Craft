//! Factory presets for Cellar. Parameters that aren't listed load at their defaults.

use craft_gui::presets::{FactoryPreset, Val::*};
use craft_gui::suite::PluginId;

pub const PLUGIN: PluginId = PluginId::new(&fantastic_kit::SUITE, "Cellar");

/// Monitoring states that presets never store or change.
pub const NOT_IN_PRESETS: &[&str] = &["bypass", "freeze"];

/// Kept while loading presets when Lock Mix is on.
pub const LOCKED_BY_LOCK_MIX: &[&str] = &["mix"];

pub static FACTORY: &[FactoryPreset] = &[
    FactoryPreset {
        folder: "Rooms",
        name: "Vocal Ambience",
        description: "A short, close ambience that adds air without washing out a vocal",
        values: &[("space", F(0.08)), ("distance", F(15.0)), ("predelay", F(10.0)), ("mix", F(20.0))],
    },
    FactoryPreset {
        folder: "Rooms",
        name: "Drum Room",
        description: "A lively small room for drums, with pronounced reflections",
        values: &[("space", F(0.22)), ("character", F(50.0)), ("thickness", F(65.0)), ("brightness", F(60.0)), ("mix", F(25.0))],
    },
    FactoryPreset {
        folder: "Rooms",
        name: "Studio Live Room",
        description: "A natural medium room",
        values: &[("space", F(0.34)), ("distance", F(40.0)), ("brightness", F(45.0)), ("mix", F(25.0))],
    },
    FactoryPreset {
        folder: "Halls",
        name: "Concert Hall",
        description: "A warm, realistic hall with darker, shorter highs",
        values: &[
            ("space", F(0.68)), ("brightness", F(40.0)), ("distance", F(50.0)), ("predelay", F(20.0)), ("mix", F(30.0)),
            ("dused_1", B(true)), ("dshape_1", E("Low Shelf")), ("dfreq_1", F(250.0)), ("drate_1", F(0.4)),
        ],
    },
    FactoryPreset {
        folder: "Halls",
        name: "Vocal Hall",
        description: "A long hall moved away from the vocal with predelay and ducking",
        values: &[
            ("space", F(0.6)), ("predelay", F(60.0)), ("ducking", F(40.0)), ("brightness", F(55.0)), ("mix", F(25.0)),
            ("pused_1", B(true)), ("pshape_1", E("Low Cut")), ("pfreq_1", F(200.0)),
        ],
    },
    FactoryPreset {
        folder: "Halls",
        name: "Cathedral",
        description: "A huge, slowly decaying space",
        values: &[("space", F(0.97)), ("distance", F(70.0)), ("brightness", F(35.0)), ("mix", F(35.0))],
    },
    FactoryPreset {
        folder: "Vintage",
        name: "Shimmer Hall",
        description: "Early digital character with lush modulation",
        values: &[("style", E("Vintage")), ("space", F(0.75)), ("character", F(75.0)), ("brightness", F(65.0)), ("mix", F(30.0))],
    },
    FactoryPreset {
        folder: "Vintage",
        name: "Chorus Wash",
        description: "Over-modulated, chorus-like tail for synths and pads",
        values: &[("style", E("Vintage")), ("space", F(0.6)), ("character", F(100.0)), ("width", F(130.0)), ("mix", F(40.0))],
    },
    FactoryPreset {
        folder: "Plates",
        name: "Bright Vocal Plate",
        description: "Fast, dense and slightly metallic",
        values: &[
            ("style", E("Plate")), ("space", F(0.45)), ("brightness", F(70.0)), ("predelay", F(25.0)), ("mix", F(25.0)),
            ("pused_1", B(true)), ("pshape_1", E("Low Cut")), ("pfreq_1", F(250.0)),
        ],
    },
    FactoryPreset {
        folder: "Plates",
        name: "Snare Plate",
        description: "A short plate, gated to stay out of the way",
        values: &[("style", E("Plate")), ("space", F(0.35)), ("gate", B(true)), ("gate_time", F(180.0)), ("mix", F(30.0))],
    },
    FactoryPreset {
        folder: "Creative",
        name: "Gated Drums",
        description: "The classic big gated reverb on drums",
        values: &[("space", F(0.7)), ("thickness", F(85.0)), ("gate", B(true)), ("gate_time", F(250.0)), ("mix", F(40.0))],
    },
    FactoryPreset {
        folder: "Creative",
        name: "Dark Tunnel",
        description: "Long lows, quickly dying highs",
        values: &[
            ("space", F(0.85)), ("brightness", F(15.0)),
            ("dused_1", B(true)), ("dshape_1", E("High Shelf")), ("dfreq_1", F(2000.0)), ("drate_1", F(-1.5)),
            ("dused_2", B(true)), ("dshape_2", E("Low Shelf")), ("dfreq_2", F(200.0)), ("drate_2", F(1.0)),
        ],
    },
    // Space positions: 0.0 Ambience 0.2 s, 0.11 Small Room 0.35 s, 0.22 Room 0.6 s, 0.33 Studio
    // 0.9 s, 0.44 Chamber 1.3 s, 0.56 Small Hall 1.8 s, 0.67 Hall 2.6 s, 0.78 Large Hall 3.6 s,
    // 0.89 Church 5.5 s, 1.0 Cathedral 10 s. Vocal plates around 1.2-1.8 s with 20-40 ms
    // predelay and a filtered return; drum rooms 0.4-0.8 s (common reverb guides).
    FactoryPreset {
        folder: "Vocals",
        name: "Pop Vocal Plate",
        description: "The classic vocal plate: about 1.5 s, 30 ms predelay, return filtered at 250 Hz and 9 kHz",
        values: &[
            ("style", E("Plate")), ("space", F(0.5)), ("predelay", F(30.0)), ("brightness", F(55.0)), ("mix", F(20.0)),
            ("pused_1", B(true)), ("pshape_1", E("Low Cut")), ("pfreq_1", F(250.0)),
            ("pused_2", B(true)), ("pshape_2", E("High Cut")), ("pfreq_2", F(9000.0)),
        ],
    },
    FactoryPreset {
        folder: "Vocals",
        name: "Ballad Vocal Hall",
        description: "A lush hall for slow songs, kept clear with predelay and ducking",
        values: &[
            ("space", F(0.7)), ("predelay", F(50.0)), ("brightness", F(45.0)), ("ducking", F(30.0)), ("mix", F(22.0)),
            ("pused_1", B(true)), ("pshape_1", E("Low Cut")), ("pfreq_1", F(200.0)),
        ],
    },
    FactoryPreset {
        folder: "Vocals",
        name: "Rap Vocal Room",
        description: "A short, tight room that adds space without washing out the words",
        values: &[("space", F(0.25)), ("predelay", F(15.0)), ("distance", F(20.0)), ("mix", F(12.0))],
    },
    FactoryPreset {
        folder: "Vocals",
        name: "Vintage Vocal Chamber",
        description: "Early digital chamber character with a little shimmer",
        values: &[("style", E("Vintage")), ("space", F(0.44)), ("predelay", F(25.0)), ("character", F(45.0)), ("mix", F(20.0))],
    },
    FactoryPreset {
        folder: "Vocals",
        name: "Backing Vocal Wash",
        description: "Wide, distant hall that blends stacked harmonies",
        values: &[("space", F(0.7)), ("distance", F(70.0)), ("width", F(130.0)), ("mix", F(35.0))],
    },
    FactoryPreset {
        folder: "Vocals",
        name: "Spoken Word Ambience",
        description: "Just enough room to sound natural on dialogue and podcasts",
        values: &[("space", F(0.05)), ("distance", F(10.0)), ("mix", F(10.0))],
    },
    FactoryPreset {
        folder: "Drums",
        name: "Tight Snare Room",
        description: "Short room (about 0.55 s) that puts the snare in a controlled space",
        values: &[("space", F(0.2)), ("predelay", F(8.0)), ("mix", F(20.0))],
    },
    FactoryPreset {
        folder: "Drums",
        name: "Snare Plate Medium",
        description: "Plate on snare that clears before the next hit",
        values: &[
            ("style", E("Plate")), ("space", F(0.38)), ("predelay", F(10.0)), ("brightness", F(60.0)), ("mix", F(25.0)),
            ("pused_1", B(true)), ("pshape_1", E("Low Cut")), ("pfreq_1", F(200.0)),
        ],
    },
    FactoryPreset {
        folder: "Drums",
        name: "Big 80s Snare",
        description: "Large, dense hall cut off by the gate",
        values: &[("space", F(0.75)), ("thickness", F(80.0)), ("gate", B(true)), ("gate_time", F(300.0)), ("mix", F(40.0))],
    },
    FactoryPreset {
        folder: "Drums",
        name: "Drum Bus Glue Room",
        description: "Low-level ambience that ties a kit together, low end filtered out",
        values: &[
            ("space", F(0.15)), ("distance", F(50.0)), ("mix", F(12.0)),
            ("pused_1", B(true)), ("pshape_1", E("Low Cut")), ("pfreq_1", F(150.0)),
        ],
    },
    FactoryPreset {
        folder: "Instruments",
        name: "Acoustic Guitar Room",
        description: "Natural studio room for acoustic guitar",
        values: &[("space", F(0.3)), ("brightness", F(55.0)), ("mix", F(18.0))],
    },
    FactoryPreset {
        folder: "Instruments",
        name: "Electric Guitar Plate",
        description: "Bright plate that sits behind a guitar",
        values: &[("style", E("Plate")), ("space", F(0.4)), ("predelay", F(20.0)), ("mix", F(18.0))],
    },
    FactoryPreset {
        folder: "Instruments",
        name: "Piano Hall",
        description: "A warm concert hall for piano",
        values: &[("space", F(0.65)), ("distance", F(45.0)), ("brightness", F(45.0)), ("mix", F(22.0))],
    },
    FactoryPreset {
        folder: "Instruments",
        name: "Strings Concert Hall",
        description: "Large hall with a distant seat for strings and orchestral parts",
        values: &[("space", F(0.78)), ("distance", F(60.0)), ("predelay", F(25.0)), ("brightness", F(42.0)), ("mix", F(30.0))],
    },
    FactoryPreset {
        folder: "Instruments",
        name: "Brass Studio",
        description: "Studio room that keeps brass punchy",
        values: &[("space", F(0.33)), ("distance", F(35.0)), ("mix", F(18.0))],
    },
    FactoryPreset {
        folder: "Instruments",
        name: "Synth Pad Shimmer",
        description: "Long, wide, modulated tail for pads",
        values: &[("style", E("Vintage")), ("space", F(0.9)), ("character", F(70.0)), ("width", F(140.0)), ("mix", F(40.0))],
    },
    FactoryPreset {
        folder: "Send (100% Wet)",
        name: "Send - Vocal Plate",
        description: "For an aux send: 100% wet vocal plate with a filtered return",
        values: &[
            ("style", E("Plate")), ("space", F(0.5)), ("predelay", F(30.0)), ("mix", F(100.0)),
            ("pused_1", B(true)), ("pshape_1", E("Low Cut")), ("pfreq_1", F(250.0)),
            ("pused_2", B(true)), ("pshape_2", E("High Cut")), ("pfreq_2", F(9000.0)),
        ],
    },
    FactoryPreset {
        folder: "Send (100% Wet)",
        name: "Send - Short Room",
        description: "For an aux send: 100% wet short room for drums and percussion",
        values: &[("space", F(0.2)), ("predelay", F(5.0)), ("mix", F(100.0)), ("pused_1", B(true)), ("pshape_1", E("Low Cut")), ("pfreq_1", F(150.0))],
    },
    FactoryPreset {
        folder: "Send (100% Wet)",
        name: "Send - Medium Hall",
        description: "For an aux send: 100% wet all-purpose hall",
        values: &[("space", F(0.65)), ("predelay", F(20.0)), ("mix", F(100.0)), ("pused_1", B(true)), ("pshape_1", E("Low Cut")), ("pfreq_1", F(200.0))],
    },
    FactoryPreset {
        folder: "Send (100% Wet)",
        name: "Send - Dark Cathedral",
        description: "For an aux send: 100% wet huge space with quickly fading highs",
        values: &[
            ("space", F(0.95)), ("distance", F(60.0)), ("brightness", F(30.0)), ("mix", F(100.0)),
            ("dused_1", B(true)), ("dshape_1", E("High Shelf")), ("dfreq_1", F(4000.0)), ("drate_1", F(-1.0)),
        ],
    },
    FactoryPreset {
        folder: "Mixing",
        name: "Mix Glue Ambience",
        description: "A barely-there room on the mix bus or a group for cohesion",
        values: &[("space", F(0.1)), ("distance", F(40.0)), ("mix", F(6.0)), ("pused_1", B(true)), ("pshape_1", E("Low Cut")), ("pfreq_1", F(300.0))],
    },
    FactoryPreset {
        folder: "Mixing",
        name: "Clean Low End Hall",
        description: "Decay Rate EQ shortens the lows so the hall never muddies the bass",
        values: &[
            ("space", F(0.65)), ("mix", F(22.0)),
            ("dused_1", B(true)), ("dshape_1", E("Low Shelf")), ("dfreq_1", F(250.0)), ("drate_1", F(-1.0)),
        ],
    },];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn factory_presets_reference_real_parameters() {
        let params = crate::params::CellarParams::default();
        craft_gui::presets::validate_factory(&params, FACTORY).unwrap();
    }
}
