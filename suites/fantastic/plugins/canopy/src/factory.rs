//! Factory presets for Canopy. Parameters that aren't listed load at their defaults.
//!
//! Targets follow common mastering guidance: streaming platforms normalize to about -14 LUFS
//! (Apple Music -16), a -1 dBTP true peak ceiling leaves room for lossy encoding, EBU R128 is
//! -23 LUFS with -1 dBTP and ATSC A/85 is -24 LKFS with -2 dBTP. Gain settings are starting
//! points: raise or lower the gain while watching the loudness meter.

use craft_gui::presets::{FactoryPreset, Val::*};
use craft_gui::suite::PluginId;

pub const PLUGIN: PluginId = PluginId::new(&fantastic_kit::SUITE, "Canopy");

/// Monitoring states that presets never store or change.
pub const NOT_IN_PRESETS: &[&str] = &["bypass", "audition", "unity_gain"];

/// Kept as they are while loading presets when "Lock Output" is on (as in the manual).
pub const LOCKED_BY_OUTPUT_LOCK: &[&str] = &[
    "gain",
    "output",
    "dc_filter",
    "true_peak",
    "oversampling",
    "dither",
    "shaping",
];

pub static FACTORY: &[FactoryPreset] = &[
    // ---- Mastering targets ----
    FactoryPreset {
        folder: "Mastering",
        name: "Streaming Master",
        description: "Clean and loud with true peak safety at -1 dBTP",
        values: &[
            ("style", E("Modern")), ("output", F(-1.0)), ("true_peak", B(true)),
            ("oversampling", E("4x")), ("lookahead", F(1.0)), ("release", F(300.0)),
        ],
    },
    FactoryPreset {
        folder: "Mastering",
        name: "Spotify and YouTube (-14 LUFS)",
        description: "Moderate limiting aimed at the -14 LUFS normalization target, -1 dBTP",
        values: &[
            ("style", E("Modern")), ("gain", F(4.0)), ("output", F(-1.0)), ("true_peak", B(true)),
            ("oversampling", E("4x")), ("lookahead", F(1.5)), ("release", F(300.0)),
        ],
    },
    FactoryPreset {
        folder: "Mastering",
        name: "Apple Music (-16 LUFS)",
        description: "Lighter limiting for Apple Music's -16 LUFS target, -1 dBTP",
        values: &[
            ("style", E("Transparent")), ("gain", F(2.5)), ("output", F(-1.0)), ("true_peak", B(true)),
            ("oversampling", E("4x")), ("lookahead", F(2.0)), ("release", F(400.0)),
        ],
    },
    FactoryPreset {
        folder: "Mastering",
        name: "CD Master (16-bit)",
        description: "Transparent limiting with dither for 16-bit delivery",
        values: &[
            ("style", E("Transparent")), ("output", F(-0.1)), ("true_peak", B(true)),
            ("oversampling", E("4x")), ("dither", E("16 bits")), ("shaping", E("Optimized")),
        ],
    },
    FactoryPreset {
        folder: "Mastering",
        name: "Broadcast EBU R128",
        description: "Gentle and safe, ceiling at -1 dBTP; aim for -23 LUFS integrated",
        values: &[
            ("style", E("Safe")), ("output", F(-1.0)), ("true_peak", B(true)),
            ("oversampling", E("4x")), ("release", F(500.0)),
        ],
    },
    FactoryPreset {
        folder: "Mastering",
        name: "Broadcast ATSC A/85",
        description: "US broadcast: -2 dBTP ceiling; aim for -24 LKFS integrated",
        values: &[
            ("style", E("Safe")), ("output", F(-2.0)), ("true_peak", B(true)),
            ("oversampling", E("4x")), ("release", F(500.0)),
        ],
    },
    FactoryPreset {
        folder: "Mastering",
        name: "Podcast (-16 LUFS)",
        description: "Spoken word for podcast platforms: -16 LUFS, -1 dBTP",
        values: &[
            ("style", E("Safe")), ("gain", F(4.0)), ("output", F(-1.0)), ("true_peak", B(true)),
            ("oversampling", E("2x")), ("lookahead", F(3.0)), ("release", F(300.0)),
        ],
    },
    FactoryPreset {
        folder: "Mastering",
        name: "Vinyl Pre-Master",
        description: "Light peak control that keeps plenty of dynamics for cutting",
        values: &[
            ("style", E("Transparent")), ("gain", F(1.0)), ("output", F(-1.0)),
            ("oversampling", E("4x")), ("lookahead", F(3.0)), ("release", F(500.0)),
        ],
    },
    // ---- Genres ----
    FactoryPreset {
        folder: "Genres",
        name: "EDM Loud",
        description: "Aggressive near-clipping limiting for maximum loudness",
        values: &[
            ("style", E("Aggressive")), ("lookahead", F(0.2)), ("attack", F(5.0)), ("release", F(80.0)),
            ("link_transient", F(50.0)), ("oversampling", E("8x")),
        ],
    },
    FactoryPreset {
        folder: "Genres",
        name: "Club Master",
        description: "Dance music for club systems (around -8 LUFS); true peak safe",
        values: &[
            ("style", E("Aggressive")), ("gain", F(9.0)), ("output", F(-0.5)), ("true_peak", B(true)),
            ("lookahead", F(0.5)), ("attack", F(5.0)), ("release", F(100.0)), ("oversampling", E("8x")),
        ],
    },
    FactoryPreset {
        folder: "Genres",
        name: "Pop Master",
        description: "Loud, clean and modern",
        values: &[
            ("style", E("Modern")), ("gain", F(7.0)), ("output", F(-1.0)), ("true_peak", B(true)),
            ("lookahead", F(1.0)), ("release", F(250.0)), ("oversampling", E("4x")),
        ],
    },
    FactoryPreset {
        folder: "Genres",
        name: "Hip-Hop Master",
        description: "Punchy limiting that keeps drums hitting",
        values: &[
            ("style", E("Punchy")), ("gain", F(8.0)), ("output", F(-1.0)), ("true_peak", B(true)),
            ("lookahead", F(2.0)), ("attack", F(10.0)), ("release", F(120.0)), ("oversampling", E("4x")),
        ],
    },
    FactoryPreset {
        folder: "Genres",
        name: "Rock Punch",
        description: "Keeps drums punchy by enhancing transients before limiting",
        values: &[("style", E("Dynamic")), ("lookahead", F(1.5)), ("attack", F(20.0)), ("release", F(200.0))],
    },
    FactoryPreset {
        folder: "Genres",
        name: "Rock Master",
        description: "All-round limiting for dense guitars and drums",
        values: &[
            ("style", E("Allround")), ("gain", F(7.0)), ("output", F(-1.0)), ("true_peak", B(true)),
            ("lookahead", F(1.5)), ("release", F(200.0)), ("oversampling", E("4x")),
        ],
    },
    FactoryPreset {
        folder: "Genres",
        name: "Acoustic Gentle",
        description: "Distortion-free limiting for delicate material",
        values: &[("style", E("Safe")), ("lookahead", F(3.0)), ("attack", F(50.0)), ("release", F(800.0))],
    },
    FactoryPreset {
        folder: "Genres",
        name: "Jazz and Acoustic Master",
        description: "Transparent, low gain reduction to keep the natural dynamics",
        values: &[
            ("style", E("Transparent")), ("gain", F(3.0)), ("output", F(-1.0)), ("true_peak", B(true)),
            ("lookahead", F(3.0)), ("release", F(500.0)), ("oversampling", E("4x")),
        ],
    },
    FactoryPreset {
        folder: "Genres",
        name: "Classical and Film Master",
        description: "Only catches the occasional peak; long, invisible release",
        values: &[
            ("style", E("Safe")), ("gain", F(1.5)), ("output", F(-1.0)), ("true_peak", B(true)),
            ("lookahead", F(4.0)), ("release", F(1000.0)), ("oversampling", E("4x")),
        ],
    },
    // ---- Tracks & Buses ----
    FactoryPreset {
        folder: "Tracks",
        name: "Vocal Leveler",
        description: "Punchy limiting that brings a vocal forward",
        values: &[("style", E("Punchy")), ("lookahead", F(2.0)), ("attack", F(10.0)), ("release", F(150.0))],
    },
    FactoryPreset {
        folder: "Tracks",
        name: "Vocal Peak Limiter",
        description: "Catches stray vocal peaks after the compressor",
        values: &[("style", E("Punchy")), ("gain", F(3.0)), ("output", F(-3.0)), ("lookahead", F(1.0)), ("attack", F(5.0)), ("release", F(80.0))],
    },
    FactoryPreset {
        folder: "Tracks",
        name: "Drum Bus Squash",
        description: "Glue and pump for drum buses",
        values: &[
            ("style", E("Bus")), ("lookahead", F(0.5)), ("attack", F(5.0)), ("release", F(120.0)),
            ("link_release", F(100.0)),
        ],
    },
    FactoryPreset {
        folder: "Tracks",
        name: "Drum Peak Control",
        description: "Shaves the sharpest drum transients for more headroom",
        values: &[("style", E("Bus")), ("gain", F(4.0)), ("output", F(-2.0)), ("lookahead", F(0.3)), ("release", F(60.0))],
    },
    FactoryPreset {
        folder: "Tracks",
        name: "Bass Ceiling",
        description: "Holds bass peaks at a fixed ceiling with a slow release",
        values: &[("style", E("Allround")), ("gain", F(4.0)), ("output", F(-3.0)), ("lookahead", F(2.0)), ("attack", F(20.0)), ("release", F(300.0))],
    },
    FactoryPreset {
        folder: "Tracks",
        name: "Stem Safety Limiter",
        description: "Transparent safety net for stems and exports, -1 dBTP",
        values: &[("style", E("Safe")), ("output", F(-1.0)), ("true_peak", B(true)), ("oversampling", E("4x"))],
    },
    FactoryPreset {
        folder: "Tracks",
        name: "Mix Bus Headroom Check",
        description: "Leaves the mix untouched up to -3 dBFS so it reaches mastering with headroom",
        values: &[("style", E("Transparent")), ("output", F(-3.0)), ("true_peak", B(true))],
    },
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn factory_presets_reference_real_parameters() {
        let params = crate::params::CanopyParams::default();
        craft_gui::presets::validate_factory(&params, FACTORY).unwrap();
    }
}
