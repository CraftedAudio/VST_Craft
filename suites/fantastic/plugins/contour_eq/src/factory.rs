//! Factory presets for Contour EQ. Parameters that aren't listed load at their defaults.
//!
//! Frequencies follow common mixing references (published instrument EQ charts): high-pass to clear rumble, mud around 200-500 Hz,
//! boxiness around 300-600 Hz, presence at 2-5 kHz and air above 10 kHz. Dynamic bands use the
//! automatic threshold so they adapt to the input level; they're meant as starting points.

use craft_gui::presets::{FactoryPreset, Val::*};
use craft_gui::suite::PluginId;

pub const PLUGIN: PluginId = PluginId::new(&fantastic_kit::SUITE, "Contour EQ");

/// Monitoring states that presets never store or change.
pub const NOT_IN_PRESETS: &[&str] = &["bypass", "spec_delta", "spec_listen"];

pub static FACTORY: &[FactoryPreset] = &[
    // ---- Basics ----
    FactoryPreset {
        folder: "Basics",
        name: "Low Cut 80 Hz",
        description: "Clears rumble below 80 Hz",
        values: &[("used_1", B(true)), ("shape_1", E("Low Cut")), ("freq_1", F(80.0)), ("slope_1", E("24 dB/oct"))],
    },
    FactoryPreset {
        folder: "Basics",
        name: "Rumble and Hiss Cleanup",
        description: "Gentle cuts at both extremes of the spectrum",
        values: &[
            ("used_1", B(true)), ("shape_1", E("Low Cut")), ("freq_1", F(30.0)), ("slope_1", E("24 dB/oct")),
            ("used_2", B(true)), ("shape_2", E("High Cut")), ("freq_2", F(18000.0)), ("slope_2", E("12 dB/oct")),
        ],
    },
    FactoryPreset {
        folder: "Basics",
        name: "High Cut 12 kHz",
        description: "Softens harsh or noisy top end",
        values: &[("used_1", B(true)), ("shape_1", E("High Cut")), ("freq_1", F(12000.0)), ("slope_1", E("12 dB/oct"))],
    },
    // ---- Drums ----
    FactoryPreset {
        folder: "Drums",
        name: "Kick Punch",
        description: "More thump and click, less cardboard",
        values: &[
            ("used_1", B(true)), ("freq_1", F(60.0)), ("gain_1", F(3.0)), ("q_1", F(1.2)),
            ("used_2", B(true)), ("freq_2", F(400.0)), ("gain_2", F(-3.0)), ("q_2", F(1.5)),
            ("used_3", B(true)), ("freq_3", F(4000.0)), ("gain_3", F(2.0)),
        ],
    },
    FactoryPreset {
        folder: "Drums",
        name: "Kick Modern Click",
        description: "Tight sub, scooped box, pronounced beater for dense mixes",
        values: &[
            ("used_1", B(true)), ("shape_1", E("Low Cut")), ("freq_1", F(30.0)), ("slope_1", E("24 dB/oct")),
            ("used_2", B(true)), ("freq_2", F(55.0)), ("gain_2", F(3.0)), ("q_2", F(1.4)),
            ("used_3", B(true)), ("freq_3", F(350.0)), ("gain_3", F(-4.0)), ("q_3", F(1.8)),
            ("used_4", B(true)), ("freq_4", F(3500.0)), ("gain_4", F(3.0)), ("q_4", F(1.2)),
            ("used_5", B(true)), ("shape_5", E("High Shelf")), ("freq_5", F(10000.0)), ("gain_5", F(-2.0)),
        ],
    },
    FactoryPreset {
        folder: "Drums",
        name: "Kick Round and Warm",
        description: "Vintage-style kick: body up, top end softened",
        values: &[
            ("used_1", B(true)), ("freq_1", F(80.0)), ("gain_1", F(2.0)), ("q_1", F(1.0)),
            ("used_2", B(true)), ("freq_2", F(250.0)), ("gain_2", F(-2.0)), ("q_2", F(1.2)),
            ("used_3", B(true)), ("shape_3", E("High Cut")), ("freq_3", F(8000.0)), ("slope_3", E("12 dB/oct")),
        ],
    },
    FactoryPreset {
        folder: "Drums",
        name: "Snare Body and Crack",
        description: "Fuller body at 200 Hz, less box, more crack and sizzle",
        values: &[
            ("used_1", B(true)), ("shape_1", E("Low Cut")), ("freq_1", F(80.0)), ("slope_1", E("18 dB/oct")),
            ("used_2", B(true)), ("freq_2", F(200.0)), ("gain_2", F(2.5)), ("q_2", F(1.2)),
            ("used_3", B(true)), ("freq_3", F(500.0)), ("gain_3", F(-3.0)), ("q_3", F(2.0)),
            ("used_4", B(true)), ("freq_4", F(2500.0)), ("gain_4", F(2.0)), ("q_4", F(1.2)),
            ("used_5", B(true)), ("shape_5", E("High Shelf")), ("freq_5", F(10000.0)), ("gain_5", F(2.0)),
        ],
    },
    FactoryPreset {
        folder: "Drums",
        name: "Toms Cleanup",
        description: "Less boxiness, more stick attack",
        values: &[
            ("used_1", B(true)), ("shape_1", E("Low Cut")), ("freq_1", F(60.0)), ("slope_1", E("18 dB/oct")),
            ("used_2", B(true)), ("freq_2", F(350.0)), ("gain_2", F(-4.0)), ("q_2", F(1.6)),
            ("used_3", B(true)), ("freq_3", F(4000.0)), ("gain_3", F(3.0)), ("q_3", F(1.0)),
        ],
    },
    FactoryPreset {
        folder: "Drums",
        name: "Overheads Air",
        description: "Cymbal-focused overheads: low end out, sheen in",
        values: &[
            ("used_1", B(true)), ("shape_1", E("Low Cut")), ("freq_1", F(200.0)), ("slope_1", E("18 dB/oct")),
            ("used_2", B(true)), ("freq_2", F(800.0)), ("gain_2", F(-1.5)), ("q_2", F(1.0)),
            ("used_3", B(true)), ("shape_3", E("High Shelf")), ("freq_3", F(12000.0)), ("gain_3", F(2.5)),
        ],
    },
    FactoryPreset {
        folder: "Drums",
        name: "Hi-Hat Cleanup",
        description: "Removes low bleed and tames clang",
        values: &[
            ("used_1", B(true)), ("shape_1", E("Low Cut")), ("freq_1", F(300.0)), ("slope_1", E("24 dB/oct")),
            ("used_2", B(true)), ("freq_2", F(3500.0)), ("gain_2", F(-1.5)), ("q_2", F(1.5)),
            ("used_3", B(true)), ("shape_3", E("High Shelf")), ("freq_3", F(12000.0)), ("gain_3", F(1.5)),
        ],
    },
    FactoryPreset {
        folder: "Drums",
        name: "Room Mics Darken",
        description: "Pushes room mics back: less boxiness and cymbal wash",
        values: &[
            ("used_1", B(true)), ("shape_1", E("Low Cut")), ("freq_1", F(60.0)), ("slope_1", E("12 dB/oct")),
            ("used_2", B(true)), ("freq_2", F(400.0)), ("gain_2", F(-3.0)), ("q_2", F(1.0)),
            ("used_3", B(true)), ("shape_3", E("High Shelf")), ("freq_3", F(6000.0)), ("gain_3", F(-3.0)),
        ],
    },
    FactoryPreset {
        folder: "Drums",
        name: "Drum Bus Polish",
        description: "Weight, less low-mid mud and a bit of top",
        values: &[
            ("used_1", B(true)), ("shape_1", E("Low Cut")), ("freq_1", F(25.0)), ("slope_1", E("24 dB/oct")),
            ("used_2", B(true)), ("freq_2", F(60.0)), ("gain_2", F(1.5)), ("q_2", F(0.9)),
            ("used_3", B(true)), ("freq_3", F(400.0)), ("gain_3", F(-1.5)), ("q_3", F(1.0)),
            ("used_4", B(true)), ("shape_4", E("High Shelf")), ("freq_4", F(10000.0)), ("gain_4", F(1.5)),
        ],
    },
    // ---- Bass ----
    FactoryPreset {
        folder: "Bass",
        name: "Bass DI Definition",
        description: "Solid low end, less mud, more note definition",
        values: &[
            ("used_1", B(true)), ("shape_1", E("Low Cut")), ("freq_1", F(35.0)), ("slope_1", E("24 dB/oct")),
            ("used_2", B(true)), ("freq_2", F(80.0)), ("gain_2", F(2.0)), ("q_2", F(1.0)),
            ("used_3", B(true)), ("freq_3", F(250.0)), ("gain_3", F(-3.0)), ("q_3", F(1.4)),
            ("used_4", B(true)), ("freq_4", F(800.0)), ("gain_4", F(2.0)), ("q_4", F(1.2)),
            ("used_5", B(true)), ("shape_5", E("High Cut")), ("freq_5", F(5000.0)), ("slope_5", E("12 dB/oct")),
        ],
    },
    FactoryPreset {
        folder: "Bass",
        name: "Bass Growl",
        description: "Brings out the bite at 1.2 kHz so the bass reads on small speakers",
        values: &[
            ("used_1", B(true)), ("freq_1", F(100.0)), ("gain_1", F(1.5)), ("q_1", F(1.0)),
            ("used_2", B(true)), ("freq_2", F(500.0)), ("gain_2", F(-2.0)), ("q_2", F(1.2)),
            ("used_3", B(true)), ("freq_3", F(1200.0)), ("gain_3", F(3.0)), ("q_3", F(1.0)),
        ],
    },
    FactoryPreset {
        folder: "Bass",
        name: "808 Sub Focus",
        description: "Cleans infrasonics and low mids around a strong sub",
        values: &[
            ("used_1", B(true)), ("shape_1", E("Low Cut")), ("freq_1", F(25.0)), ("slope_1", E("24 dB/oct")),
            ("used_2", B(true)), ("freq_2", F(55.0)), ("gain_2", F(2.0)), ("q_2", F(1.2)),
            ("used_3", B(true)), ("freq_3", F(300.0)), ("gain_3", F(-4.0)), ("q_3", F(1.0)),
        ],
    },
    // ---- Guitars ----
    FactoryPreset {
        folder: "Guitars",
        name: "Acoustic Guitar Clarity",
        description: "Less boom and box, more sparkle",
        values: &[
            ("used_1", B(true)), ("shape_1", E("Low Cut")), ("freq_1", F(90.0)), ("slope_1", E("18 dB/oct")),
            ("used_2", B(true)), ("freq_2", F(200.0)), ("gain_2", F(-3.0)), ("q_2", F(1.2)),
            ("used_3", B(true)), ("freq_3", F(1000.0)), ("gain_3", F(-1.0)), ("q_3", F(1.0)),
            ("used_4", B(true)), ("freq_4", F(5000.0)), ("gain_4", F(2.0)), ("q_4", F(1.0)),
            ("used_5", B(true)), ("shape_5", E("High Shelf")), ("freq_5", F(12000.0)), ("gain_5", F(2.0)),
        ],
    },
    FactoryPreset {
        folder: "Guitars",
        name: "Electric Rhythm",
        description: "Rhythm guitar that leaves room for bass and vocals",
        values: &[
            ("used_1", B(true)), ("shape_1", E("Low Cut")), ("freq_1", F(100.0)), ("slope_1", E("18 dB/oct")),
            ("used_2", B(true)), ("freq_2", F(300.0)), ("gain_2", F(-2.0)), ("q_2", F(1.0)),
            ("used_3", B(true)), ("freq_3", F(3000.0)), ("gain_3", F(2.0)), ("q_3", F(1.0)),
            ("used_4", B(true)), ("shape_4", E("High Cut")), ("freq_4", F(10000.0)), ("slope_4", E("12 dB/oct")),
        ],
    },
    FactoryPreset {
        folder: "Guitars",
        name: "Electric Lead Presence",
        description: "Pushes a lead guitar forward in the upper mids",
        values: &[
            ("used_1", B(true)), ("shape_1", E("Low Cut")), ("freq_1", F(120.0)), ("slope_1", E("18 dB/oct")),
            ("used_2", B(true)), ("freq_2", F(800.0)), ("gain_2", F(-1.5)), ("q_2", F(1.0)),
            ("used_3", B(true)), ("freq_3", F(2500.0)), ("gain_3", F(3.0)), ("q_3", F(1.0)),
            ("used_4", B(true)), ("shape_4", E("High Cut")), ("freq_4", F(9000.0)), ("slope_4", E("12 dB/oct")),
        ],
    },
    // ---- Keys & Synths ----
    FactoryPreset {
        folder: "Keys & Synths",
        name: "Piano Bright and Clear",
        description: "Less low-mid mud, more shine",
        values: &[
            ("used_1", B(true)), ("shape_1", E("Low Cut")), ("freq_1", F(50.0)), ("slope_1", E("12 dB/oct")),
            ("used_2", B(true)), ("freq_2", F(300.0)), ("gain_2", F(-2.0)), ("q_2", F(1.0)),
            ("used_3", B(true)), ("shape_3", E("High Shelf")), ("freq_3", F(8000.0)), ("gain_3", F(2.0)),
        ],
    },
    FactoryPreset {
        folder: "Keys & Synths",
        name: "Pad Make Room",
        description: "Pads that sit behind vocals: low end out, a dip where the voice lives",
        values: &[
            ("used_1", B(true)), ("shape_1", E("Low Cut")), ("freq_1", F(200.0)), ("slope_1", E("18 dB/oct")),
            ("used_2", B(true)), ("freq_2", F(2000.0)), ("gain_2", F(-2.0)), ("q_2", F(0.7)),
            ("used_3", B(true)), ("shape_3", E("High Shelf")), ("freq_3", F(10000.0)), ("gain_3", F(-1.0)),
        ],
    },
    FactoryPreset {
        folder: "Keys & Synths",
        name: "Synth Lead Cut-Through",
        description: "Upper-mid focus for leads",
        values: &[
            ("used_1", B(true)), ("shape_1", E("Low Cut")), ("freq_1", F(150.0)), ("slope_1", E("18 dB/oct")),
            ("used_2", B(true)), ("freq_2", F(1500.0)), ("gain_2", F(2.0)), ("q_2", F(1.0)),
            ("used_3", B(true)), ("freq_3", F(4000.0)), ("gain_3", F(1.5)), ("q_3", F(1.0)),
        ],
    },
    FactoryPreset {
        folder: "Keys & Synths",
        name: "Rhodes and Organ Warmth",
        description: "Rounder lows, softer bark",
        values: &[
            ("used_1", B(true)), ("shape_1", E("Low Shelf")), ("freq_1", F(120.0)), ("gain_1", F(2.0)),
            ("used_2", B(true)), ("freq_2", F(2500.0)), ("gain_2", F(-1.5)), ("q_2", F(1.0)),
            ("used_3", B(true)), ("shape_3", E("High Cut")), ("freq_3", F(12000.0)), ("slope_3", E("12 dB/oct")),
            ("character", E("Subtle")),
        ],
    },
    // ---- Vocals ----
    FactoryPreset {
        folder: "Vocals",
        name: "Vocal Presence",
        description: "Low cut, less boxiness, more presence and air",
        values: &[
            ("used_1", B(true)), ("shape_1", E("Low Cut")), ("freq_1", F(90.0)), ("slope_1", E("18 dB/oct")),
            ("used_2", B(true)), ("freq_2", F(300.0)), ("gain_2", F(-2.5)), ("q_2", F(1.2)),
            ("used_3", B(true)), ("freq_3", F(3500.0)), ("gain_3", F(2.5)), ("q_3", F(0.8)),
            ("used_4", B(true)), ("shape_4", E("High Shelf")), ("freq_4", F(12000.0)), ("gain_4", F(2.0)),
        ],
    },
    FactoryPreset {
        folder: "Vocals",
        name: "Male Vocal",
        description: "Low cut at 80 Hz, less boom, presence at 3 kHz, air shelf",
        values: &[
            ("used_1", B(true)), ("shape_1", E("Low Cut")), ("freq_1", F(80.0)), ("slope_1", E("18 dB/oct")),
            ("used_2", B(true)), ("freq_2", F(200.0)), ("gain_2", F(-2.0)), ("q_2", F(1.2)),
            ("used_3", B(true)), ("freq_3", F(3000.0)), ("gain_3", F(2.0)), ("q_3", F(1.0)),
            ("used_4", B(true)), ("shape_4", E("High Shelf")), ("freq_4", F(10000.0)), ("gain_4", F(2.0)),
        ],
    },
    FactoryPreset {
        folder: "Vocals",
        name: "Female Vocal",
        description: "Low cut at 100 Hz, less mud, presence at 4.5 kHz, air shelf",
        values: &[
            ("used_1", B(true)), ("shape_1", E("Low Cut")), ("freq_1", F(100.0)), ("slope_1", E("18 dB/oct")),
            ("used_2", B(true)), ("freq_2", F(350.0)), ("gain_2", F(-2.0)), ("q_2", F(1.2)),
            ("used_3", B(true)), ("freq_3", F(4500.0)), ("gain_3", F(2.0)), ("q_3", F(1.0)),
            ("used_4", B(true)), ("shape_4", E("High Shelf")), ("freq_4", F(12000.0)), ("gain_4", F(2.5)),
        ],
    },
    FactoryPreset {
        folder: "Vocals",
        name: "Rap Vocal Upfront",
        description: "Upfront and clear, with dynamic sibilance control",
        values: &[
            ("used_1", B(true)), ("shape_1", E("Low Cut")), ("freq_1", F(90.0)), ("slope_1", E("18 dB/oct")),
            ("used_2", B(true)), ("freq_2", F(250.0)), ("gain_2", F(-2.5)), ("q_2", F(1.2)),
            ("used_3", B(true)), ("freq_3", F(2500.0)), ("gain_3", F(3.0)), ("q_3", F(1.0)),
            ("used_4", B(true)), ("freq_4", F(7000.0)), ("q_4", F(2.5)), ("dynrange_4", F(-6.0)),
        ],
    },
    FactoryPreset {
        folder: "Vocals",
        name: "Backing Vocals Tuck",
        description: "Thinner and set back so the lead stays in front",
        values: &[
            ("used_1", B(true)), ("shape_1", E("Low Cut")), ("freq_1", F(150.0)), ("slope_1", E("24 dB/oct")),
            ("used_2", B(true)), ("freq_2", F(3000.0)), ("gain_2", F(-2.0)), ("q_2", F(0.8)),
            ("used_3", B(true)), ("shape_3", E("High Shelf")), ("freq_3", F(10000.0)), ("gain_3", F(1.0)),
        ],
    },
    FactoryPreset {
        folder: "Vocals",
        name: "Podcast Voice",
        description: "Clear speech: low cut, warmth control, presence and dynamic de-essing",
        values: &[
            ("used_1", B(true)), ("shape_1", E("Low Cut")), ("freq_1", F(80.0)), ("slope_1", E("18 dB/oct")),
            ("used_2", B(true)), ("freq_2", F(200.0)), ("gain_2", F(-1.5)), ("q_2", F(1.0)),
            ("used_3", B(true)), ("freq_3", F(3000.0)), ("gain_3", F(2.0)), ("q_3", F(1.0)),
            ("used_4", B(true)), ("freq_4", F(6000.0)), ("q_4", F(2.0)), ("dynrange_4", F(-5.0)),
        ],
    },
    // ---- Strings & Brass ----
    FactoryPreset {
        folder: "Strings & Brass",
        name: "Strings Smooth",
        description: "Less rosin scratch, warmer body",
        values: &[
            ("used_1", B(true)), ("shape_1", E("Low Cut")), ("freq_1", F(60.0)), ("slope_1", E("12 dB/oct")),
            ("used_2", B(true)), ("freq_2", F(250.0)), ("gain_2", F(1.0)), ("q_2", F(0.8)),
            ("used_3", B(true)), ("freq_3", F(3500.0)), ("gain_3", F(-2.0)), ("q_3", F(1.2)),
            ("used_4", B(true)), ("shape_4", E("High Shelf")), ("freq_4", F(12000.0)), ("gain_4", F(1.0)),
        ],
    },
    FactoryPreset {
        folder: "Strings & Brass",
        name: "Brass Bite Control",
        description: "Keeps brass bright without the honk",
        values: &[
            ("used_1", B(true)), ("shape_1", E("Low Cut")), ("freq_1", F(80.0)), ("slope_1", E("12 dB/oct")),
            ("used_2", B(true)), ("freq_2", F(1000.0)), ("gain_2", F(-2.0)), ("q_2", F(1.0)),
            ("used_3", B(true)), ("freq_3", F(3000.0)), ("q_3", F(1.2)), ("dynrange_3", F(-4.0)),
        ],
    },
    // ---- Dynamic ----
    FactoryPreset {
        folder: "Dynamic",
        name: "Dynamic De-Ess",
        description: "A dynamic bell that only dips sibilance when it gets loud",
        values: &[("used_1", B(true)), ("freq_1", F(6500.0)), ("q_1", F(2.0)), ("dynrange_1", F(-6.0))],
    },
    FactoryPreset {
        folder: "Dynamic",
        name: "Vocal Harshness Tamer",
        description: "Dips the upper mids only when the singer pushes",
        values: &[("used_1", B(true)), ("freq_1", F(3000.0)), ("q_1", F(1.5)), ("dynrange_1", F(-4.0)), ("attack_1", F(30.0)), ("release_1", F(40.0))],
    },
    FactoryPreset {
        folder: "Dynamic",
        name: "Plosive Tamer",
        description: "A dynamic low shelf that catches P and B pops",
        values: &[
            ("used_1", B(true)), ("shape_1", E("Low Shelf")), ("freq_1", F(150.0)), ("dynrange_1", F(-9.0)),
            ("attack_1", F(10.0)), ("release_1", F(30.0)),
        ],
    },
    FactoryPreset {
        folder: "Dynamic",
        name: "Proximity Effect Fix",
        description: "Reduces low-mid build-up when the singer gets close to the mic",
        values: &[("used_1", B(true)), ("freq_1", F(220.0)), ("q_1", F(0.9)), ("dynrange_1", F(-5.0)), ("release_1", F(60.0))],
    },
    FactoryPreset {
        folder: "Dynamic",
        name: "Snare Ring Control",
        description: "Narrow dynamic notch on a typical ring frequency (sweep to taste)",
        values: &[
            ("used_1", B(true)), ("shape_1", E("Low Cut")), ("freq_1", F(100.0)), ("slope_1", E("18 dB/oct")),
            ("used_2", B(true)), ("freq_2", F(900.0)), ("q_2", F(5.0)), ("dynrange_2", F(-6.0)),
            ("used_3", B(true)), ("freq_3", F(5000.0)), ("gain_3", F(2.0)), ("q_3", F(1.0)),
        ],
    },
    FactoryPreset {
        folder: "Dynamic",
        name: "Bass Mud Control",
        description: "Holds the low mids steady only on the notes that bloom",
        values: &[("used_1", B(true)), ("freq_1", F(180.0)), ("q_1", F(1.2)), ("dynrange_1", F(-5.0)), ("attack_1", F(40.0)), ("release_1", F(60.0))],
    },
    FactoryPreset {
        folder: "Dynamic",
        name: "Acoustic Boom Control",
        description: "Stops the body resonance from booming on strong strums",
        values: &[
            ("used_1", B(true)), ("shape_1", E("Low Cut")), ("freq_1", F(70.0)), ("slope_1", E("18 dB/oct")),
            ("used_2", B(true)), ("freq_2", F(120.0)), ("q_2", F(1.5)), ("dynrange_2", F(-6.0)),
        ],
    },
    FactoryPreset {
        folder: "Dynamic",
        name: "Guitar Fizz Tamer",
        description: "Reduces distorted guitar fizz on loud chords only",
        values: &[
            ("used_1", B(true)), ("shape_1", E("Low Cut")), ("freq_1", F(90.0)), ("slope_1", E("18 dB/oct")),
            ("used_2", B(true)), ("freq_2", F(6000.0)), ("q_2", F(1.2)), ("dynrange_2", F(-5.0)),
            ("used_3", B(true)), ("shape_3", E("High Cut")), ("freq_3", F(12000.0)), ("slope_3", E("12 dB/oct")),
        ],
    },
    FactoryPreset {
        folder: "Dynamic",
        name: "Presence Lift on Loud",
        description: "Adds presence only when the part gets loud (upward dynamic boost)",
        values: &[("used_1", B(true)), ("freq_1", F(4000.0)), ("q_1", F(0.9)), ("dynrange_1", F(3.0))],
    },
    FactoryPreset {
        folder: "Dynamic",
        name: "Kick Ducks Bass (Side Chain)",
        description: "On the bass: route the kick to the side chain and the bass's low end dips on each hit",
        values: &[("used_1", B(true)), ("freq_1", F(60.0)), ("q_1", F(1.4)), ("dynrange_1", F(-6.0)), ("sc_1", B(true)), ("attack_1", F(10.0)), ("release_1", F(40.0))],
    },
    FactoryPreset {
        folder: "Dynamic",
        name: "Vocal Pocket (Side Chain)",
        description: "On a guitar or keys bus: route the vocal to the side chain to carve space while it sings",
        values: &[("used_1", B(true)), ("freq_1", F(2500.0)), ("q_1", F(0.8)), ("dynrange_1", F(-3.0)), ("sc_1", B(true)), ("release_1", F(70.0))],
    },
    // ---- Mix Bus ----
    FactoryPreset {
        folder: "Mix Bus",
        name: "Air and Weight",
        description: "Gentle shelves on both ends with subtle analog character",
        values: &[
            ("used_1", B(true)), ("shape_1", E("Low Shelf")), ("freq_1", F(80.0)), ("gain_1", F(1.5)),
            ("used_2", B(true)), ("shape_2", E("High Shelf")), ("freq_2", F(10000.0)), ("gain_2", F(2.0)),
            ("character", E("Subtle")),
        ],
    },
    FactoryPreset {
        folder: "Mix Bus",
        name: "Mud Cleanup",
        description: "Takes out low-mid buildup",
        values: &[("used_1", B(true)), ("freq_1", F(250.0)), ("gain_1", F(-3.0)), ("q_1", F(1.4))],
    },
    FactoryPreset {
        folder: "Mix Bus",
        name: "Smile Curve",
        description: "A gentle loudness-style curve: a little more lows and highs",
        values: &[
            ("used_1", B(true)), ("shape_1", E("Low Shelf")), ("freq_1", F(80.0)), ("gain_1", F(1.5)),
            ("used_2", B(true)), ("freq_2", F(1000.0)), ("gain_2", F(-1.0)), ("q_2", F(0.6)),
            ("used_3", B(true)), ("shape_3", E("High Shelf")), ("freq_3", F(10000.0)), ("gain_3", F(1.5)),
        ],
    },
    // ---- Mastering ----
    FactoryPreset {
        folder: "Mastering",
        name: "Gentle Master Polish",
        description: "Subsonic cut, a touch less low mid, a little air (all moves under 1.5 dB)",
        values: &[
            ("used_1", B(true)), ("shape_1", E("Low Cut")), ("freq_1", F(25.0)), ("slope_1", E("24 dB/oct")),
            ("used_2", B(true)), ("freq_2", F(250.0)), ("gain_2", F(-1.0)), ("q_2", F(0.8)),
            ("used_3", B(true)), ("shape_3", E("High Shelf")), ("freq_3", F(12000.0)), ("gain_3", F(1.5)),
        ],
    },
    FactoryPreset {
        folder: "Mastering",
        name: "Tighter Low End",
        description: "Cleans the subs and firms up the low end",
        values: &[
            ("used_1", B(true)), ("shape_1", E("Low Cut")), ("freq_1", F(30.0)), ("slope_1", E("24 dB/oct")),
            ("used_2", B(true)), ("freq_2", F(60.0)), ("gain_2", F(1.0)), ("q_2", F(0.8)),
            ("used_3", B(true)), ("freq_3", F(200.0)), ("gain_3", F(-1.0)), ("q_3", F(0.9)),
        ],
    },
    FactoryPreset {
        folder: "Mastering",
        name: "Mid-Side Width",
        description: "Brighter sides and a tight mono low end",
        values: &[
            ("used_1", B(true)), ("shape_1", E("High Shelf")), ("freq_1", F(8000.0)), ("gain_1", F(2.0)), ("place_1", E("Side")),
            ("used_2", B(true)), ("shape_2", E("Low Cut")), ("freq_2", F(120.0)), ("slope_2", E("12 dB/oct")), ("place_2", E("Side")),
        ],
    },
    FactoryPreset {
        folder: "Mastering",
        name: "Dynamic Harshness Control",
        description: "Softens 2.5-4 kHz only on the loudest passages",
        values: &[("used_1", B(true)), ("freq_1", F(3200.0)), ("q_1", F(1.0)), ("dynrange_1", F(-2.5)), ("attack_1", F(40.0)), ("release_1", F(60.0))],
    },
    FactoryPreset {
        folder: "Mastering",
        name: "Dynamic Low End Control",
        description: "Holds the bass steady when it swells, leaves quieter parts full",
        values: &[
            ("used_1", B(true)), ("shape_1", E("Low Cut")), ("freq_1", F(25.0)), ("slope_1", E("24 dB/oct")),
            ("used_2", B(true)), ("shape_2", E("Low Shelf")), ("freq_2", F(100.0)), ("dynrange_2", F(-3.0)), ("attack_2", F(50.0)), ("release_2", F(70.0)),
        ],
    },
    FactoryPreset {
        folder: "Mastering",
        name: "Bright and Open",
        description: "Air shelf with a slight upper-mid dip to keep it smooth",
        values: &[
            ("used_1", B(true)), ("freq_1", F(4000.0)), ("gain_1", F(-0.75)), ("q_1", F(1.2)),
            ("used_2", B(true)), ("shape_2", E("High Shelf")), ("freq_2", F(10000.0)), ("gain_2", F(2.0)),
        ],
    },
    // ---- Creative ----
    FactoryPreset {
        folder: "Creative",
        name: "Telephone",
        description: "Steep band-limiting with a nasal peak",
        values: &[
            ("used_1", B(true)), ("shape_1", E("Low Cut")), ("freq_1", F(500.0)), ("slope_1", E("48 dB/oct")),
            ("used_2", B(true)), ("shape_2", E("High Cut")), ("freq_2", F(3000.0)), ("slope_2", E("48 dB/oct")),
            ("used_3", B(true)), ("freq_3", F(1500.0)), ("gain_3", F(4.0)),
        ],
    },
    FactoryPreset {
        folder: "Creative",
        name: "Warm Tilt",
        description: "A darker overall tilt with warm saturation",
        values: &[("used_1", B(true)), ("shape_1", E("Flat Tilt")), ("freq_1", F(1000.0)), ("gain_1", F(-3.0)), ("character", E("Warm"))],
    },
    FactoryPreset {
        folder: "Creative",
        name: "Lo-Fi Radio",
        description: "Old AM radio band-limiting",
        values: &[
            ("used_1", B(true)), ("shape_1", E("Low Cut")), ("freq_1", F(300.0)), ("slope_1", E("24 dB/oct")),
            ("used_2", B(true)), ("shape_2", E("High Cut")), ("freq_2", F(4000.0)), ("slope_2", E("24 dB/oct")),
            ("used_3", B(true)), ("freq_3", F(1000.0)), ("gain_3", F(3.0)), ("q_3", F(0.8)),
            ("character", E("Warm")),
        ],
    },
    FactoryPreset {
        folder: "Creative",
        name: "Underwater",
        description: "Everything muffled behind a steep low pass",
        values: &[("used_1", B(true)), ("shape_1", E("High Cut")), ("freq_1", F(600.0)), ("slope_1", E("24 dB/oct"))],
    },
    // ---- Color (band saturation and M/S Blend) ----
    FactoryPreset {
        folder: "Color",
        name: "Tape Warm Lows",
        description: "A low shelf lift with tape saturation on the lows only",
        values: &[
            ("used_1", B(true)), ("shape_1", E("Low Shelf")), ("freq_1", F(120.0)), ("gain_1", F(2.5)),
            ("sattype_1", E("Tape")), ("satamt_1", F(45.0)),
        ],
    },
    FactoryPreset {
        folder: "Color",
        name: "Tube Vocal Presence",
        description: "Presence lift with a touch of tube warmth in the same region",
        values: &[
            ("used_1", B(true)), ("shape_1", E("Low Cut")), ("freq_1", F(90.0)), ("slope_1", E("18 dB/oct")),
            ("used_2", B(true)), ("freq_2", F(3000.0)), ("gain_2", F(2.0)), ("q_2", F(0.9)),
            ("sattype_2", E("Tube")), ("satamt_2", F(35.0)),
        ],
    },
    FactoryPreset {
        folder: "Color",
        name: "Wide Air Sheen",
        description: "Air on the sides, a lower and gentler lift in the mid, with a transformer sheen",
        values: &[
            ("used_1", B(true)), ("shape_1", E("High Shelf")), ("freq_1", F(6000.0)), ("gain_1", F(2.0)),
            ("place_1", E("M/S Blend")), ("msblend_1", F(40.0)), ("msfreq_1", F(0.5)), ("msgain_1", F(1.0)),
            ("sattype_1", E("Sheen")), ("satamt_1", F(30.0)),
        ],
    },
    // ---- Spectral ----
    FactoryPreset {
        folder: "Spectral",
        name: "Sidechain Vocal Pocket",
        description: "Carves mid-focused space in a mix or bus from a vocal side chain",
        values: &[
            ("spec_on", B(true)), ("spec_mode", E("Zero Latency")), ("spec_src", E("Side Chain")),
            ("spec_depth", F(45.0)), ("spec_sharp", F(30.0)),
            ("spec_lo", F(150.0)), ("spec_hi", F(10000.0)),
            ("spec_stmode", E("M/S")), ("spec_bal", F(-40.0)),
            ("spec_used_1", B(true)), ("spec_freq_1", F(2500.0)), ("spec_gain_1", F(4.0)),
            ("spec_q_1", F(0.8)), ("spec_place_1", E("Mid")),
            ("spec_used_2", B(true)), ("spec_shape_2", E("Low Shelf")),
            ("spec_freq_2", F(120.0)), ("spec_gain_2", F(-4.0)),
        ],
    },
    FactoryPreset {
        folder: "Spectral",
        name: "Sidechain Kick and Bass",
        description: "Fast low-end spectral ducking triggered by the kick side chain",
        values: &[
            ("spec_on", B(true)), ("spec_mode", E("Zero Latency")), ("spec_src", E("Side Chain")),
            ("spec_depth", F(65.0)), ("spec_sharp", F(20.0)),
            ("spec_lo", F(20.0)), ("spec_hi", F(250.0)),
            ("spec_att", F(2.0)), ("spec_rel", F(90.0)),
        ],
    },
    FactoryPreset {
        folder: "Spectral",
        name: "Linear Phase Spectral Carve",
        description: "Phase-coherent surgical carving from the side chain",
        values: &[
            ("spec_on", B(true)), ("spec_mode", E("Linear Phase")), ("spec_src", E("Side Chain")),
            ("spec_depth", F(50.0)), ("spec_sharp", F(70.0)),
            ("spec_lo", F(100.0)), ("spec_hi", F(14000.0)),
        ],
    },
    FactoryPreset {
        folder: "Spectral",
        name: "Harshness Tamer (Internal)",
        description: "Self-suppresses sharp upper-mid resonances without an external side chain",
        values: &[
            ("spec_on", B(true)), ("spec_mode", E("Zero Latency")), ("spec_src", E("Internal")),
            ("spec_depth", F(40.0)), ("spec_sharp", F(80.0)),
            ("spec_lo", F(1500.0)), ("spec_hi", F(12000.0)),
            ("spec_used_1", B(true)), ("spec_freq_1", F(3800.0)), ("spec_gain_1", F(4.5)),
            ("spec_q_1", F(1.0)),
        ],
    },
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn factory_presets_reference_real_parameters() {
        let params = crate::params::EqParams::default();
        craft_gui::presets::validate_factory(&params, FACTORY).unwrap();
    }
}
