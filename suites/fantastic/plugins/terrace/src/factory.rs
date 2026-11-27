//! Factory presets for Terrace. Parameters that aren't listed load at their defaults.
//!
//! Based on common multiband practice:
//! crossovers where they least split an instrument (around 120-200 Hz, 1-3 kHz, 5-8 kHz),
//! gentle ratios on mastering (1.2-2:1) with only a few dB of range, slower attacks on low
//! bands and faster ones on high bands. Band edges at 10 Hz and 30 kHz are open (no filter).

use craft_gui::presets::{FactoryPreset, Val::*};
use craft_gui::suite::PluginId;

pub const PLUGIN: PluginId = PluginId::new(&fantastic_kit::SUITE, "Terrace");

/// Monitoring states that presets never store or change.
pub const NOT_IN_PRESETS: &[&str] = &[
    "bypass", "solo_1", "solo_2", "solo_3", "solo_4", "solo_5", "solo_6", "audition_1",
    "audition_2", "audition_3", "audition_4", "audition_5", "audition_6",
];

pub static FACTORY: &[FactoryPreset] = &[
    // ---- Mastering ----
    FactoryPreset {
        folder: "Mastering",
        name: "Gentle Glue (4 Bands)",
        description: "Classic four-way split with light, slow compression on every band",
        values: &[
            ("used_1", B(true)), ("lo_1", F(10.0)), ("hi_1", F(120.0)), ("thresh_1", F(-24.0)), ("ratio_1", F(1.5)), ("range_1", F(-4.0)), ("release_1", F(60.0)),
            ("used_2", B(true)), ("lo_2", F(120.0)), ("hi_2", F(1000.0)), ("thresh_2", F(-24.0)), ("ratio_2", F(1.5)), ("range_2", F(-4.0)), ("release_2", F(60.0)),
            ("used_3", B(true)), ("lo_3", F(1000.0)), ("hi_3", F(6000.0)), ("thresh_3", F(-26.0)), ("ratio_3", F(1.5)), ("range_3", F(-4.0)), ("release_3", F(60.0)),
            ("used_4", B(true)), ("lo_4", F(6000.0)), ("hi_4", F(30000.0)), ("thresh_4", F(-30.0)), ("ratio_4", F(1.5)), ("range_4", F(-4.0)), ("release_4", F(60.0)),
        ],
    },
    FactoryPreset {
        folder: "Mastering",
        name: "3-Band Master Control",
        description: "Lows, mids and highs split at 200 Hz and 3 kHz, 2:1 with 3 dB of range each",
        values: &[
            ("used_1", B(true)), ("lo_1", F(10.0)), ("hi_1", F(200.0)), ("thresh_1", F(-22.0)), ("ratio_1", F(2.0)), ("range_1", F(-3.0)), ("attack_1", F(60.0)), ("release_1", F(60.0)),
            ("used_2", B(true)), ("lo_2", F(200.0)), ("hi_2", F(3000.0)), ("thresh_2", F(-24.0)), ("ratio_2", F(2.0)), ("range_2", F(-3.0)), ("attack_2", F(50.0)), ("release_2", F(50.0)),
            ("used_3", B(true)), ("lo_3", F(3000.0)), ("hi_3", F(30000.0)), ("thresh_3", F(-28.0)), ("ratio_3", F(2.0)), ("range_3", F(-3.0)), ("attack_3", F(40.0)), ("release_3", F(40.0)),
            ("lookahead_on", B(true)),
        ],
    },
    FactoryPreset {
        folder: "Mastering",
        name: "5-Band Mastering",
        description: "Finer control: sub, low-mid, mid, presence and air bands at gentle ratios",
        values: &[
            ("used_1", B(true)), ("lo_1", F(10.0)), ("hi_1", F(90.0)), ("thresh_1", F(-22.0)), ("ratio_1", F(1.6)), ("range_1", F(-3.0)), ("knee_1", F(24.0)), ("attack_1", F(65.0)), ("release_1", F(60.0)),
            ("used_2", B(true)), ("lo_2", F(90.0)), ("hi_2", F(400.0)), ("thresh_2", F(-24.0)), ("ratio_2", F(1.5)), ("range_2", F(-3.0)), ("attack_2", F(55.0)), ("release_2", F(55.0)),
            ("used_3", B(true)), ("lo_3", F(400.0)), ("hi_3", F(2500.0)), ("thresh_3", F(-26.0)), ("ratio_3", F(1.3)), ("range_3", F(-2.0)), ("attack_3", F(50.0)), ("release_3", F(50.0)),
            ("used_4", B(true)), ("lo_4", F(2500.0)), ("hi_4", F(8000.0)), ("thresh_4", F(-28.0)), ("ratio_4", F(1.5)), ("range_4", F(-3.0)), ("attack_4", F(40.0)), ("release_4", F(45.0)),
            ("used_5", B(true)), ("lo_5", F(8000.0)), ("hi_5", F(30000.0)), ("thresh_5", F(-30.0)), ("ratio_5", F(1.3)), ("range_5", F(-2.0)), ("attack_5", F(35.0)), ("release_5", F(40.0)),
            ("lookahead_on", B(true)),
        ],
    },
    FactoryPreset {
        folder: "Mastering",
        name: "Tame the Low End",
        description: "Controls a boomy low end, processing only the mid signal",
        values: &[
            ("used_1", B(true)), ("lo_1", F(30.0)), ("hi_1", F(140.0)), ("slope_lo_1", E("24 dB/oct")),
            ("thresh_1", F(-24.0)), ("ratio_1", F(3.0)), ("range_1", F(-6.0)), ("attack_1", F(40.0)),
            ("expert", B(true)), ("link_1", F(200.0)),
        ],
    },
    FactoryPreset {
        folder: "Mastering",
        name: "Harshness Control",
        description: "Smooths the 2.5-6 kHz region only when it gets aggressive",
        values: &[
            ("used_1", B(true)), ("lo_1", F(2500.0)), ("hi_1", F(6000.0)), ("slope_lo_1", E("24 dB/oct")), ("slope_hi_1", E("24 dB/oct")),
            ("thresh_1", F(-28.0)), ("ratio_1", F(3.0)), ("range_1", F(-3.0)), ("attack_1", F(30.0)), ("release_1", F(40.0)),
        ],
    },
    FactoryPreset {
        folder: "Mastering",
        name: "Air Lift",
        description: "Upward compression above 10 kHz brings up detail and sheen",
        values: &[("used_1", B(true)), ("lo_1", F(10000.0)), ("hi_1", F(30000.0)), ("thresh_1", F(-38.0)), ("ratio_1", F(2.0)), ("range_1", F(3.0)), ("release_1", F(60.0))],
    },
    FactoryPreset {
        folder: "Mastering",
        name: "Mono Low End",
        description: "Removes stereo content below 120 Hz using the band's mid/side pan",
        values: &[("used_1", B(true)), ("lo_1", F(10.0)), ("hi_1", F(120.0)), ("range_1", F(0.0)), ("pan_1", F(-1.0))],
    },
    FactoryPreset {
        folder: "Mastering",
        name: "Side Highs Enhancer",
        description: "Upward expansion of the side signal above 4 kHz for a wider, livelier top",
        values: &[
            ("used_1", B(true)), ("lo_1", F(4000.0)), ("hi_1", F(30000.0)), ("mode_1", E("Expand")), ("thresh_1", F(-36.0)),
            ("ratio_1", F(1.5)), ("range_1", F(3.0)), ("expert", B(true)), ("link_1", F(200.0)), ("linkside_1", B(true)),
        ],
    },
    // ---- Mix Bus ----
    FactoryPreset {
        folder: "Mix Bus",
        name: "Low-Mid Mud Control",
        description: "Keeps 200-500 Hz from building up when the arrangement gets dense",
        values: &[
            ("used_1", B(true)), ("lo_1", F(200.0)), ("hi_1", F(500.0)), ("thresh_1", F(-26.0)), ("ratio_1", F(2.0)),
            ("range_1", F(-4.0)), ("attack_1", F(50.0)), ("release_1", F(55.0)),
        ],
    },
    FactoryPreset {
        folder: "Mix Bus",
        name: "Low End Glue",
        description: "Kick and bass held together below 150 Hz",
        values: &[
            ("used_1", B(true)), ("lo_1", F(10.0)), ("hi_1", F(150.0)), ("slope_hi_1", E("24 dB/oct")), ("thresh_1", F(-22.0)),
            ("ratio_1", F(2.5)), ("range_1", F(-4.0)), ("attack_1", F(55.0)), ("release_1", F(50.0)),
        ],
    },
    FactoryPreset {
        folder: "Mix Bus",
        name: "Vocal Pocket (Side Chain)",
        description: "On the instrument bus: route the vocal to the side chain to clear 1.5-5 kHz while it sings",
        values: &[
            ("used_1", B(true)), ("lo_1", F(1500.0)), ("hi_1", F(5000.0)), ("thresh_1", F(-30.0)), ("ratio_1", F(3.0)),
            ("range_1", F(-4.0)), ("attack_1", F(30.0)), ("release_1", F(50.0)), ("expert", B(true)), ("scext_1", B(true)),
        ],
    },
    // ---- Drums ----
    FactoryPreset {
        folder: "Drums",
        name: "Drum Bus Multiband",
        description: "Slow low-band control for kick and toms, fast high-band control for cymbals",
        values: &[
            ("used_1", B(true)), ("lo_1", F(10.0)), ("hi_1", F(120.0)), ("thresh_1", F(-22.0)), ("ratio_1", F(3.0)), ("range_1", F(-4.0)), ("attack_1", F(60.0)), ("release_1", F(50.0)),
            ("used_2", B(true)), ("lo_2", F(120.0)), ("hi_2", F(5000.0)), ("thresh_2", F(-24.0)), ("ratio_2", F(2.0)), ("range_2", F(-3.0)), ("attack_2", F(50.0)), ("release_2", F(45.0)),
            ("used_3", B(true)), ("lo_3", F(5000.0)), ("hi_3", F(30000.0)), ("thresh_3", F(-28.0)), ("ratio_3", F(3.0)), ("range_3", F(-4.0)), ("attack_3", F(20.0)), ("release_3", F(35.0)),
        ],
    },
    FactoryPreset {
        folder: "Drums",
        name: "Snare Snap",
        description: "Upward expansion emphasizes snare hits",
        values: &[
            ("used_1", B(true)), ("lo_1", F(150.0)), ("hi_1", F(400.0)), ("mode_1", E("Expand")), ("thresh_1", F(-26.0)),
            ("ratio_1", F(2.0)), ("range_1", F(6.0)), ("attack_1", F(10.0)), ("release_1", F(35.0)),
        ],
    },
    FactoryPreset {
        folder: "Drums",
        name: "Low End Gate",
        description: "Downward expansion clears rumble between kick hits",
        values: &[
            ("used_1", B(true)), ("lo_1", F(20.0)), ("hi_1", F(150.0)), ("mode_1", E("Expand")), ("thresh_1", F(-36.0)),
            ("ratio_1", F(4.0)), ("range_1", F(-20.0)), ("attack_1", F(5.0)), ("release_1", F(40.0)),
        ],
    },
    FactoryPreset {
        folder: "Drums",
        name: "Cymbal Tamer",
        description: "Fast control of crashes and hats above 6 kHz",
        values: &[
            ("used_1", B(true)), ("lo_1", F(6000.0)), ("hi_1", F(16000.0)), ("thresh_1", F(-30.0)), ("ratio_1", F(4.0)),
            ("range_1", F(-6.0)), ("attack_1", F(10.0)), ("release_1", F(30.0)),
        ],
    },
    FactoryPreset {
        folder: "Drums",
        name: "Kick Tightener",
        description: "Holds the kick's low boom so it doesn't ring on",
        values: &[
            ("used_1", B(true)), ("lo_1", F(40.0)), ("hi_1", F(110.0)), ("thresh_1", F(-24.0)), ("ratio_1", F(4.0)),
            ("range_1", F(-6.0)), ("attack_1", F(40.0)), ("release_1", F(40.0)),
        ],
    },
    FactoryPreset {
        folder: "Drums",
        name: "Room Mic Excite",
        description: "Upward expansion of 2-8 kHz on room mics for more energy",
        values: &[
            ("used_1", B(true)), ("lo_1", F(2000.0)), ("hi_1", F(8000.0)), ("mode_1", E("Expand")), ("thresh_1", F(-30.0)),
            ("ratio_1", F(1.8)), ("range_1", F(5.0)), ("attack_1", F(15.0)), ("release_1", F(40.0)),
        ],
    },
    // ---- Bass ----
    FactoryPreset {
        folder: "Bass",
        name: "Bass Even Low End",
        description: "Keeps the fundamentals steady below 150 Hz, upper harmonics untouched",
        values: &[
            ("used_1", B(true)), ("lo_1", F(30.0)), ("hi_1", F(150.0)), ("thresh_1", F(-24.0)), ("ratio_1", F(4.0)),
            ("range_1", F(-6.0)), ("attack_1", F(40.0)), ("release_1", F(60.0)),
        ],
    },
    FactoryPreset {
        folder: "Bass",
        name: "Bass Growl Control",
        description: "Evens out the 600 Hz-2 kHz growl so fingering noise doesn't jump out",
        values: &[
            ("used_1", B(true)), ("lo_1", F(600.0)), ("hi_1", F(2000.0)), ("thresh_1", F(-28.0)), ("ratio_1", F(3.0)),
            ("range_1", F(-5.0)), ("attack_1", F(30.0)), ("release_1", F(40.0)),
        ],
    },
    FactoryPreset {
        folder: "Bass",
        name: "Kick Ducks Bass",
        description: "Route the kick to the side chain: the bass's low end ducks on each hit",
        values: &[
            ("used_1", B(true)), ("lo_1", F(30.0)), ("hi_1", F(160.0)), ("thresh_1", F(-30.0)), ("ratio_1", F(4.0)),
            ("range_1", F(-8.0)), ("attack_1", F(10.0)), ("release_1", F(40.0)), ("expert", B(true)), ("scext_1", B(true)),
        ],
    },
    // ---- Vocals ----
    FactoryPreset {
        folder: "Vocals",
        name: "De-Esser",
        description: "Fast compression of sibilance between 5 and 10 kHz",
        values: &[
            ("used_1", B(true)), ("lo_1", F(5000.0)), ("hi_1", F(10000.0)), ("slope_lo_1", E("24 dB/oct")), ("slope_hi_1", E("24 dB/oct")),
            ("thresh_1", F(-32.0)), ("ratio_1", F(4.0)), ("range_1", F(-8.0)), ("attack_1", F(10.0)), ("release_1", F(30.0)), ("knee_1", F(6.0)),
        ],
    },
    FactoryPreset {
        folder: "Vocals",
        name: "Vocal Mud Control",
        description: "Keeps 150-400 Hz in check on fuller notes",
        values: &[
            ("used_1", B(true)), ("lo_1", F(150.0)), ("hi_1", F(400.0)), ("thresh_1", F(-28.0)), ("ratio_1", F(3.0)),
            ("range_1", F(-4.0)), ("attack_1", F(40.0)), ("release_1", F(45.0)),
        ],
    },
    FactoryPreset {
        folder: "Vocals",
        name: "Vocal Harshness",
        description: "Softens a piercing 2-5 kHz on belted notes",
        values: &[
            ("used_1", B(true)), ("lo_1", F(2000.0)), ("hi_1", F(5000.0)), ("thresh_1", F(-30.0)), ("ratio_1", F(3.0)),
            ("range_1", F(-4.0)), ("attack_1", F(25.0)), ("release_1", F(35.0)),
        ],
    },
    FactoryPreset {
        folder: "Vocals",
        name: "Proximity Control",
        description: "Evens out low-mid swelling as the singer moves toward the mic",
        values: &[
            ("used_1", B(true)), ("lo_1", F(80.0)), ("hi_1", F(250.0)), ("thresh_1", F(-26.0)), ("ratio_1", F(3.0)),
            ("range_1", F(-6.0)), ("attack_1", F(45.0)), ("release_1", F(55.0)),
        ],
    },
    FactoryPreset {
        folder: "Vocals",
        name: "Air Lift",
        description: "Upward compression brings out breathy detail in the top end",
        values: &[
            ("used_1", B(true)), ("lo_1", F(8000.0)), ("hi_1", F(30000.0)), ("thresh_1", F(-40.0)), ("ratio_1", F(2.0)),
            ("range_1", F(4.0)), ("release_1", F(60.0)),
        ],
    },
    // ---- Guitars & Keys ----
    FactoryPreset {
        folder: "Guitars & Keys",
        name: "Acoustic Boom Control",
        description: "Holds the body boom at 80-250 Hz on strong strums",
        values: &[
            ("used_1", B(true)), ("lo_1", F(80.0)), ("hi_1", F(250.0)), ("thresh_1", F(-26.0)), ("ratio_1", F(3.0)),
            ("range_1", F(-6.0)), ("attack_1", F(35.0)), ("release_1", F(45.0)),
        ],
    },
    FactoryPreset {
        folder: "Guitars & Keys",
        name: "Distorted Guitar Fizz",
        description: "Reins in 4-9 kHz fizz on loud chords",
        values: &[
            ("used_1", B(true)), ("lo_1", F(4000.0)), ("hi_1", F(9000.0)), ("thresh_1", F(-30.0)), ("ratio_1", F(3.0)),
            ("range_1", F(-5.0)), ("attack_1", F(20.0)), ("release_1", F(35.0)),
        ],
    },
    FactoryPreset {
        folder: "Guitars & Keys",
        name: "Palm Mute Tightener",
        description: "Keeps low palm mutes from swamping the low end",
        values: &[
            ("used_1", B(true)), ("lo_1", F(80.0)), ("hi_1", F(250.0)), ("thresh_1", F(-24.0)), ("ratio_1", F(4.0)),
            ("range_1", F(-6.0)), ("attack_1", F(20.0)), ("release_1", F(35.0)),
        ],
    },
    FactoryPreset {
        folder: "Guitars & Keys",
        name: "Piano Low-Mid Control",
        description: "Smooths the 200-600 Hz build-up of a full piano",
        values: &[
            ("used_1", B(true)), ("lo_1", F(200.0)), ("hi_1", F(600.0)), ("thresh_1", F(-26.0)), ("ratio_1", F(2.5)),
            ("range_1", F(-4.0)), ("attack_1", F(45.0)), ("release_1", F(50.0)),
        ],
    },
    // ---- Creative ----
    FactoryPreset {
        folder: "Creative",
        name: "Low Band Pump",
        description: "Route a kick to the side chain: only the lows pump, the rest stays put",
        values: &[
            ("used_1", B(true)), ("lo_1", F(10.0)), ("hi_1", F(200.0)), ("thresh_1", F(-36.0)), ("ratio_1", F(10.0)),
            ("range_1", F(-12.0)), ("attack_1", F(5.0)), ("release_1", F(55.0)), ("expert", B(true)), ("scext_1", B(true)),
        ],
    },
    FactoryPreset {
        folder: "Creative",
        name: "Upward Detail (3 Bands)",
        description: "Upward compression on every band brings up quiet details",
        values: &[
            ("used_1", B(true)), ("lo_1", F(10.0)), ("hi_1", F(250.0)), ("thresh_1", F(-40.0)), ("ratio_1", F(2.0)), ("range_1", F(4.0)),
            ("used_2", B(true)), ("lo_2", F(250.0)), ("hi_2", F(4000.0)), ("thresh_2", F(-40.0)), ("ratio_2", F(2.0)), ("range_2", F(4.0)),
            ("used_3", B(true)), ("lo_3", F(4000.0)), ("hi_3", F(30000.0)), ("thresh_3", F(-42.0)), ("ratio_3", F(2.0)), ("range_3", F(4.0)),
        ],
    },
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn factory_presets_reference_real_parameters() {
        let params = crate::params::TerraceParams::default();
        craft_gui::presets::validate_factory(&params, FACTORY).unwrap();
    }
}
