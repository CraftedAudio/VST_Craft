//! Factory presets for Kiln. Parameters that aren't listed load at their defaults.

use craft_gui::presets::{FactoryPreset, Val::*};
use craft_gui::suite::PluginId;
use craft_mod::patch::*;

pub const PLUGIN: PluginId = PluginId::new(&fantastic_kit::SUITE, "Kiln");

/// Monitoring states that presets never store or change.
pub const NOT_IN_PRESETS: &[&str] = &["bypass"];

pub static FACTORY: &[FactoryPreset] = &[
    FactoryPreset {
        folder: "Mixing",
        name: "Gentle Tube Warmth",
        description: "A touch of tube color for anything",
        values: &[("style_1", E("Subtle Tube")), ("drive_1", F(35.0))],
    },
    FactoryPreset {
        folder: "Mixing",
        name: "Tape Glue",
        description: "Warm tape saturation that rounds off transients",
        values: &[("style_1", E("Warm Tape")), ("drive_1", F(40.0))],
    },
    FactoryPreset {
        folder: "Mixing",
        name: "Transformer Weight",
        description: "Lush transformer color with extra low end",
        values: &[("style_1", E("Lush Transformer")), ("drive_1", F(45.0)), ("bass_1", F(1.5))],
    },
    FactoryPreset {
        folder: "Mastering",
        name: "Mastering Tape (Mid/Side)",
        description: "Subtle tape on the mids only, sides left clean",
        values: &[
            ("channel_mode", E("Mid/Side")), ("style_1", E("Subtle Tape")), ("drive_1", F(30.0)), ("levelpan_1", F(-0.3)),
        ],
    },
    FactoryPreset {
        folder: "Mastering",
        name: "Low End Saturation",
        description: "Only the lows get warm tube harmonics",
        values: &[
            ("bands", F(2.0)), ("xfreq_1", F(150.0)),
            ("style_1", E("Warm Tube")), ("drive_1", F(50.0)),
            ("style_2", E("Subtle Tube")), ("drive_2", F(0.0)), ("on_2", B(false)),
        ],
    },
    FactoryPreset {
        folder: "Drums",
        name: "Drum Smash",
        description: "Heavy saturation with pumping compression",
        values: &[("style_1", E("Heavy Saturation")), ("drive_1", F(60.0)), ("dyn_1", F(60.0)), ("mix_1", F(70.0))],
    },
    FactoryPreset {
        folder: "Drums",
        name: "Gated Crunch",
        description: "Crunchy distortion with a gate on the tail",
        values: &[("style_1", E("Crunchy Amp")), ("drive_1", F(55.0)), ("dyn_1", F(-50.0))],
    },
    FactoryPreset {
        folder: "Bass",
        name: "Multiband Bass Grit",
        description: "Clean sub, saturated mids, crunchy top",
        values: &[
            ("bands", F(3.0)), ("xfreq_1", F(120.0)), ("xfreq_2", F(1200.0)),
            ("style_1", E("Subtle Tube")), ("drive_1", F(10.0)),
            ("style_2", E("Warm Tube")), ("drive_2", F(60.0)),
            ("style_3", E("British Amp")), ("drive_3", F(50.0)), ("level_3", F(-4.0)),
        ],
    },
    FactoryPreset {
        folder: "Guitar",
        name: "British Crunch",
        description: "Classic British amp crunch",
        values: &[("style_1", E("British Amp")), ("drive_1", F(55.0)), ("presence_1", F(2.0))],
    },
    FactoryPreset {
        folder: "Guitar",
        name: "Screaming Lead",
        description: "Saturated lead tone with a touch of feedback",
        values: &[("style_1", E("Screaming Lead")), ("drive_1", F(75.0)), ("fb_1", F(20.0)), ("fbfreq_1", F(1500.0))],
    },
    FactoryPreset {
        folder: "Creative",
        name: "Lo-Fi Radio",
        description: "Band-limited radio tube",
        values: &[("style_1", E("Radio Tube")), ("drive_1", F(60.0))],
    },
    FactoryPreset {
        folder: "Creative",
        name: "Bit Crusher",
        description: "Sample rate and bit depth reduction",
        values: &[("style_1", E("Destroy")), ("drive_1", F(60.0)), ("mix_1", F(80.0))],
    },
    FactoryPreset {
        folder: "Creative",
        name: "Octave Breakdown",
        description: "Down-pitched, aggressive distortion",
        values: &[("style_1", E("Breakdown")), ("drive_1", F(70.0)), ("drivepan_1", F(0.3))],
    },
    FactoryPreset {
        folder: "Creative",
        name: "Ringing Feedback",
        description: "Resonant feedback tuned to 440 Hz",
        values: &[("style_1", E("Foldback")), ("drive_1", F(40.0)), ("fb_1", F(70.0)), ("fbfreq_1", F(440.0))],
    },
    // Common saturation practice: tape on drums and buses, tube on vocals and bass, harder
    // clipping for grit, and heavy drive blended in parallel (drive high, mix 20-30%)
    FactoryPreset {
        folder: "Drums",
        name: "Parallel Tape Drums",
        description: "Tape driven hard and blended in at 25% for glue and weight",
        values: &[("style_1", E("Warm Tape")), ("drive_1", F(75.0)), ("mix_1", F(25.0))],
    },
    FactoryPreset {
        folder: "Drums",
        name: "Drum Bus Tape Glue",
        description: "Moderate tape saturation that rounds the transients a little",
        values: &[("style_1", E("Clean Tape")), ("drive_1", F(45.0)), ("mix_1", F(70.0)), ("bass_1", F(-1.0))],
    },
    FactoryPreset {
        folder: "Drums",
        name: "Snare Crack Saturation",
        description: "Saturation with extra presence for a cutting snare",
        values: &[("style_1", E("Heavy Saturation")), ("drive_1", F(40.0)), ("mix_1", F(50.0)), ("presence_1", F(2.0))],
    },
    FactoryPreset {
        folder: "Drums",
        name: "Kick Grit (High Band)",
        description: "Distorts only the kick's beater, leaves the sub clean",
        values: &[
            ("bands", F(2.0)), ("xfreq_1", F(150.0)),
            ("style_1", E("Subtle Tube")), ("drive_1", F(0.0)), ("on_1", B(false)),
            ("style_2", E("Crunchy Amp")), ("drive_2", F(45.0)), ("mix_2", F(60.0)),
        ],
    },
    FactoryPreset {
        folder: "Drums",
        name: "Room Mic Destroyer",
        description: "Crushed and saturated room mics for an explosive kit",
        values: &[("style_1", E("Heavy Saturation")), ("drive_1", F(80.0)), ("dyn_1", F(70.0)), ("mix_1", F(60.0))],
    },
    FactoryPreset {
        folder: "Bass",
        name: "Bass Tube Warmth",
        description: "Even harmonics that help the bass read on small speakers",
        values: &[("style_1", E("Warm Tube")), ("drive_1", F(45.0))],
    },
    FactoryPreset {
        folder: "Bass",
        name: "Bass Amp Growl",
        description: "Clean lows below 150 Hz, amp growl above",
        values: &[
            ("bands", F(2.0)), ("xfreq_1", F(150.0)),
            ("style_1", E("Subtle Tube")), ("drive_1", F(10.0)),
            ("style_2", E("British Amp")), ("drive_2", F(55.0)), ("level_2", F(-2.0)),
        ],
    },
    FactoryPreset {
        folder: "Bass",
        name: "808 Distortion",
        description: "Keeps the sub solid and saturates the upper harmonics so the 808 cuts through",
        values: &[
            ("bands", F(2.0)), ("xfreq_1", F(100.0)),
            ("style_1", E("Subtle Tube")), ("drive_1", F(15.0)),
            ("style_2", E("Heavy Saturation")), ("drive_2", F(60.0)), ("mix_2", F(80.0)),
        ],
    },
    FactoryPreset {
        folder: "Vocals",
        name: "Vocal Tube Warmth",
        description: "Clean tube color without dulling consonants",
        values: &[("style_1", E("Clean Tube")), ("drive_1", F(30.0))],
    },
    FactoryPreset {
        folder: "Vocals",
        name: "Vocal Presence Exciter",
        description: "Saturates only above 4 kHz for sheen and presence",
        values: &[
            ("bands", F(2.0)), ("xfreq_1", F(4000.0)),
            ("style_1", E("Subtle Tube")), ("drive_1", F(0.0)), ("on_1", B(false)),
            ("style_2", E("Warm Tube")), ("drive_2", F(50.0)), ("mix_2", F(40.0)),
        ],
    },
    FactoryPreset {
        folder: "Vocals",
        name: "Vocal Grit (Parallel)",
        description: "Amp grit mixed in at 25% for an edgier vocal",
        values: &[("style_1", E("Crunchy Amp")), ("drive_1", F(50.0)), ("mix_1", F(25.0))],
    },
    FactoryPreset {
        folder: "Guitar",
        name: "Clean Amp Sparkle",
        description: "Clean amp with a cabinet and a bit of treble",
        values: &[("style_1", E("Clean Amp")), ("drive_1", F(35.0)), ("treble_1", F(2.0))],
    },
    FactoryPreset {
        folder: "Guitar",
        name: "American Crunch",
        description: "Scooped American amp crunch",
        values: &[("style_1", E("American Amp")), ("drive_1", F(55.0))],
    },
    FactoryPreset {
        folder: "Guitar",
        name: "Smooth Lead",
        description: "Saturated, singing lead tone",
        values: &[("style_1", E("Smooth Lead")), ("drive_1", F(70.0)), ("mid_1", F(2.0))],
    },
    FactoryPreset {
        folder: "Guitar",
        name: "Acoustic Warmth",
        description: "Subtle tape on acoustic guitar",
        values: &[("style_1", E("Subtle Tape")), ("drive_1", F(35.0))],
    },
    FactoryPreset {
        folder: "Keys & Synths",
        name: "Rhodes Tube Drive",
        description: "Driven electric piano bark",
        values: &[("style_1", E("Juicy Tube")), ("drive_1", F(45.0))],
    },
    FactoryPreset {
        folder: "Keys & Synths",
        name: "Synth Fuzz",
        description: "Thick foldback fuzz for synth leads",
        values: &[("style_1", E("Foldback")), ("drive_1", F(55.0)), ("mix_1", F(70.0))],
    },
    FactoryPreset {
        folder: "Keys & Synths",
        name: "Lo-Fi Keys",
        description: "Mild bit crushing for a sampled, dusty feel",
        values: &[("style_1", E("Destroy")), ("drive_1", F(30.0)), ("mix_1", F(60.0)), ("treble_1", F(-3.0))],
    },
    FactoryPreset {
        folder: "Mastering",
        name: "Mix Bus Tape",
        description: "Subtle tape on the mix bus for cohesion",
        values: &[("style_1", E("Subtle Tape")), ("drive_1", F(30.0))],
    },
    FactoryPreset {
        folder: "Mastering",
        name: "Master Transformer Glue",
        description: "Very gentle transformer color for the master",
        values: &[("style_1", E("Subtle Transformer")), ("drive_1", F(25.0)), ("hq", E("Good (8x)"))],
    },
    FactoryPreset {
        folder: "Mastering",
        name: "Multiband Master Warmth",
        description: "Different subtle flavors per band: transformer lows, tube mids, tape highs",
        values: &[
            ("bands", F(3.0)), ("xfreq_1", F(150.0)), ("xfreq_2", F(4000.0)),
            ("style_1", E("Subtle Transformer")), ("drive_1", F(30.0)),
            ("style_2", E("Subtle Tube")), ("drive_2", F(25.0)),
            ("style_3", E("Subtle Tape")), ("drive_3", F(20.0)),
            ("hq", E("Good (8x)")),
        ],
    },
    FactoryPreset {
        folder: "Mastering",
        name: "High Band Exciter",
        description: "Saturated top end blended in for air and detail",
        values: &[
            ("bands", F(2.0)), ("xfreq_1", F(6000.0)),
            ("style_1", E("Subtle Tube")), ("drive_1", F(0.0)), ("on_1", B(false)),
            ("style_2", E("Warm Tube")), ("drive_2", F(40.0)), ("mix_2", F(45.0)),
            ("hq", E("Good (8x)")),
        ],
    },
    // Modulated (their sources and slots come from `factory_state`)
    FactoryPreset { folder: "Modulated", name: "Tremolo Drive", description: "A synced XLFO pulses the drive in eighth notes", values: &[("style_1", E("Warm Tube")), ("drive_1", F(40.0))] },
    FactoryPreset { folder: "Modulated", name: "Dynamic Drive", description: "An envelope follower drives harder as the input gets louder", values: &[("style_1", E("Crunchy Amp")), ("drive_1", F(20.0)), ("mix_1", F(80.0))] },
    FactoryPreset { folder: "Modulated", name: "Feedback Wah", description: "An XLFO sweeps the ringing frequency of the feedback", values: &[("style_1", E("Smooth Lead")), ("drive_1", F(45.0)), ("fb_1", F(55.0)), ("fbfreq_1", F(800.0))] },
    FactoryPreset {
        folder: "Modulated",
        name: "Sweeping Crossover",
        description: "A slow XLFO moves the split between a clean low band and a fuzzy high band",
        values: &[("bands", F(2.0)), ("xfreq_1", F(800.0)), ("style_1", E("Subtle Tube")), ("drive_1", F(10.0)), ("style_2", E("Foldback")), ("drive_2", F(55.0)), ("mix_2", F(70.0))],
    },
    FactoryPreset {
        folder: "Modulated",
        name: "Kick-Triggered Grit",
        description: "An envelope generator on the low band's input adds grit to the highs on every kick",
        values: &[("bands", F(2.0)), ("xfreq_1", F(150.0)), ("style_1", E("Subtle Tube")), ("drive_1", F(5.0)), ("style_2", E("Heavy Saturation")), ("drive_2", F(15.0)), ("mix_2", F(70.0))],
    },
    FactoryPreset { folder: "Modulated", name: "XY Grit Control", description: "XY controller: X is the drive, Y the mix", values: &[("style_1", E("British Amp")), ("drive_1", F(20.0)), ("mix_1", F(40.0))] },
    FactoryPreset { folder: "Modulated", name: "Mod Wheel Drive", description: "The MIDI mod wheel adds drive (send MIDI to the plugin)", values: &[("style_1", E("Juicy Tube")), ("drive_1", F(15.0))] },
    FactoryPreset { folder: "Modulated", name: "Random Crush", description: "A random step sequence changes the bit crushing every sixteenth", values: &[("style_1", E("Destroy")), ("drive_1", F(40.0)), ("mix_1", F(70.0))] },
];

fn param(key: &str) -> Target {
    Target::Param(key.into())
}

fn patch(build: impl FnOnce(&mut Patch) -> Option<()>) -> Option<serde_json::Value> {
    let mut p = Patch::default();
    build(&mut p)?;
    serde_json::to_value(p).ok()
}

fn sweep() -> Vec<Step> {
    vec![Step { value: -1.0, curve: Curve::Sine, glide: 1.0, random: false }, Step { value: 1.0, curve: Curve::Sine, glide: 1.0, random: false }]
}

/// The modulation patches of the Modulated presets.
pub fn factory_state(name: &str) -> Option<serde_json::Value> {
    match name {
        "Tremolo Drive" => patch(|p| {
            let x = p.add_source(SourceKind::Xlfo(Xlfo { sync: Some(7), steps: sweep(), ..Xlfo::default() }))?;
            p.connect(x, 0, param("drive_1"), 0.3)?;
            Some(())
        }),
        "Dynamic Drive" => patch(|p| {
            let ef = p.add_source(SourceKind::Ef(Ef { attack: 0.01, release: 0.2, ..Ef::default() }))?;
            p.connect(ef, 0, param("drive_1"), 0.5)?;
            Some(())
        }),
        "Feedback Wah" => patch(|p| {
            let x = p.add_source(SourceKind::Xlfo(Xlfo { sync: Some(4), steps: sweep(), ..Xlfo::default() }))?;
            p.connect(x, 0, param("fbfreq_1"), 0.15)?;
            Some(())
        }),
        "Sweeping Crossover" => patch(|p| {
            let x = p.add_source(SourceKind::Xlfo(Xlfo { sync: Some(3), steps: sweep(), ..Xlfo::default() }))?;
            p.connect(x, 0, param("xfreq_1"), 0.15)?;
            Some(())
        }),
        "Kick-Triggered Grit" => patch(|p| {
            let eg = p.add_source(SourceKind::Eg(Eg { trigger: Trigger::Band(0), threshold_db: -24.0, attack: 0.002, decay: 0.15, sustain: 0.2, release: 0.15, ..Eg::default() }))?;
            p.connect(eg, 0, param("drive_2"), 0.5)?;
            Some(())
        }),
        "XY Grit Control" => patch(|p| {
            let xy = p.add_source(SourceKind::Xy(Xy { unipolar: true, ..Xy::default() }))?;
            p.connect(xy, 0, param("drive_1"), 0.6)?;
            p.connect(xy, 1, param("mix_1"), 0.6)?;
            Some(())
        }),
        "Mod Wheel Drive" => patch(|p| {
            let m = p.add_source(SourceKind::Midi(MidiSource { input: MidiInput::ModWheel, ..MidiSource::default() }))?;
            p.connect(m, 0, param("drive_1"), 0.6)?;
            Some(())
        }),
        "Random Crush" => patch(|p| {
            let steps = (0..4).map(|_| Step { value: 0.0, glide: 0.0, random: true, ..Step::default() }).collect();
            let x = p.add_source(SourceKind::Xlfo(Xlfo { sync: Some(6), steps, ..Xlfo::default() }))?;
            p.connect(x, 0, param("drive_1"), 0.35)?;
            Some(())
        }),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn factory_presets_reference_real_parameters() {
        let params = crate::params::KilnParams::default();
        craft_gui::presets::validate_factory(&params, FACTORY).unwrap();
    }

    #[test]
    fn modulated_presets_have_patches_aimed_at_real_targets() {
        for f in FACTORY.iter().filter(|f| f.folder == "Modulated") {
            let v = factory_state(f.name).unwrap_or_else(|| panic!("{} has no patch", f.name));
            let p: Patch = serde_json::from_value(v).unwrap();
            assert!(!p.slots.is_empty(), "{}", f.name);
            for s in &p.slots {
                if let Target::Param(k) = &s.target {
                    assert!(crate::targets::TARGETS.iter().any(|t| t.key == k), "{}: {k}", f.name);
                }
            }
        }
    }
}
