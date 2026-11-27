//! Factory presets for Refrain. Parameters that aren't listed load at their defaults, and a
//! preset without a modulation patch clears the modulation.

use craft_gui::presets::{FactoryPreset, Val::*};
use craft_gui::suite::PluginId;
use craft_mod::patch::*;

pub const PLUGIN: PluginId = PluginId::new(&fantastic_kit::SUITE, "Refrain");

/// Monitoring states that presets never store or change.
pub const NOT_IN_PRESETS: &[&str] = &["bypass"];

/// Kept while loading presets when Lock Mix is on.
pub const LOCKED_BY_LOCK_MIX: &[&str] = &["mix"];

pub static FACTORY: &[FactoryPreset] = &[
    // Basics
    FactoryPreset { folder: "Basics", name: "Clean Quarter", description: "A clean quarter-note echo", values: &[("sync", E("1/4")), ("feedback", F(35.0)), ("mix", F(25.0))] },
    FactoryPreset { folder: "Basics", name: "Dotted Eighth", description: "The classic dotted eighth for guitars and leads", values: &[("sync", E("1/8")), ("offset", F(150.0)), ("feedback", F(40.0)), ("mix", F(28.0))] },
    FactoryPreset {
        folder: "Basics",
        name: "Slapback",
        description: "A short single slap for vocals and rockabilly guitar",
        values: &[("time", F(95.0)), ("feedback", F(5.0)), ("mix", F(30.0)), ("fused_1", B(true)), ("ftype_1", E("High Pass")), ("fstyle_1", E("Clean")), ("ffreq_1", F(180.0))],
    },
    FactoryPreset {
        folder: "Basics",
        name: "Wide Doubler",
        description: "Short, different times on each side for width",
        values: &[("time", F(14.0)), ("time_pan", F(0.45)), ("feedback", F(0.0)), ("mix", F(35.0)), ("pitch_on", B(true)), ("pitch", F(0.12)), ("pitch_mirror", B(true)), ("pitch_route", E("After Feedback"))],
    },
    FactoryPreset {
        folder: "Basics",
        name: "Long Dark Repeats",
        description: "Long feedback with repeats that get darker each time",
        values: &[
            ("sync", E("1/4")),
            ("feedback", F(70.0)),
            ("mix", F(25.0)),
            ("fused_1", B(true)),
            ("ftype_1", E("Low Pass")),
            ("fstyle_1", E("Gentle")),
            ("ffreq_1", F(2600.0)),
            ("fused_2", B(true)),
            ("ftype_2", E("High Pass")),
            ("fstyle_2", E("Clean")),
            ("ffreq_2", F(250.0)),
        ],
    },
    FactoryPreset { folder: "Basics", name: "Send 100% Wet", description: "Quarter notes, wet only for a send track", values: &[("sync", E("1/4")), ("feedback", F(40.0)), ("mix", F(100.0))] },
    // Ping pong
    FactoryPreset { folder: "Ping Pong", name: "Ping Pong Eighths", description: "Eighth notes bouncing from left to right", values: &[("sync", E("1/8")), ("ping_pong", E("Start Left")), ("feedback", F(55.0)), ("mix", F(28.0))] },
    FactoryPreset {
        folder: "Ping Pong",
        name: "Dotted Ping Pong",
        description: "Dotted eighths bouncing, slightly darkened",
        values: &[("sync", E("1/8")), ("offset", F(150.0)), ("ping_pong", E("Start Right")), ("feedback", F(50.0)), ("mix", F(26.0)), ("fused_1", B(true)), ("ftype_1", E("Low Pass")), ("ffreq_1", F(5000.0))],
    },
    FactoryPreset { folder: "Ping Pong", name: "Cross Feedback Weave", description: "Different times per side woven together by cross feedback", values: &[("sync", E("1/4")), ("time_pan", F(0.1667)), ("cross", F(60.0)), ("feedback", F(55.0)), ("mix", F(30.0))] },
    FactoryPreset { folder: "Ping Pong", name: "Inverted Bounce", description: "Ping pong with one side's feedback inverted for a phasey stereo image", values: &[("sync", E("1/8")), ("ping_pong", E("Start Left")), ("invert_r", B(true)), ("feedback", F(60.0)), ("mix", F(28.0))] },
    // Tape
    FactoryPreset {
        folder: "Tape",
        name: "Worn Tape Echo",
        description: "A tired tape echo with wow, flutter and age",
        values: &[("time", F(320.0)), ("feedback", F(55.0)), ("wow", F(35.0)), ("age", F(55.0)), ("drive_on", B(true)), ("drive", F(25.0)), ("mix", F(30.0))],
    },
    FactoryPreset {
        folder: "Tape",
        name: "Runaway Tape",
        description: "Feedback over 100%: the repeats grow into the saturation (ride the feedback)",
        values: &[("time", F(280.0)), ("feedback", F(108.0)), ("age", F(40.0)), ("wow", F(20.0)), ("drive_on", B(true)), ("drive", F(30.0)), ("fused_1", B(true)), ("ftype_1", E("Band Pass")), ("fstyle_1", E("Warm")), ("ffreq_1", F(1200.0)), ("fq_1", F(0.5)), ("mix", F(30.0))],
    },
    FactoryPreset { folder: "Tape", name: "Space Echo Chamber", description: "Three taps like a multi-head tape echo", values: &[("time", F(450.0)), ("feedback", F(45.0)), ("age", F(35.0)), ("wow", F(15.0)), ("tused_1", B(true)), ("tfactor_1", F(0.33)), ("tlevel_1", F(-4.0)), ("tused_2", B(true)), ("tfactor_2", F(0.66)), ("tlevel_2", F(-4.0)), ("mix", F(28.0))] },
    FactoryPreset { folder: "Tape", name: "Flutter Chorus Delay", description: "Short tape delay with lots of wow for a chorus-like shimmer", values: &[("time", F(30.0)), ("feedback", F(15.0)), ("wow", F(70.0)), ("mix", F(40.0))] },
    // Rhythmic
    FactoryPreset { folder: "Rhythmic", name: "Gallop Taps", description: "Taps at half and three quarters of a bar", values: &[("sync", E("1 Bar")), ("feedback", F(25.0)), ("tused_1", B(true)), ("tfactor_1", F(0.5)), ("tlevel_1", F(-3.0)), ("tused_2", B(true)), ("tfactor_2", F(0.75)), ("tlevel_2", F(-3.0)), ("mix", F(30.0))] },
    FactoryPreset {
        folder: "Rhythmic",
        name: "Triplet Spread",
        description: "Triplet taps spread across the stereo field",
        values: &[("sync", E("1/2")), ("feedback", F(20.0)), ("tused_1", B(true)), ("tfactor_1", F(0.3333)), ("tlevel_1", F(-4.0)), ("tpan_1", F(-0.8)), ("tused_2", B(true)), ("tfactor_2", F(0.6667)), ("tlevel_2", F(-4.0)), ("tpan_2", F(0.8)), ("mix", F(30.0))],
    },
    FactoryPreset {
        folder: "Rhythmic",
        name: "Multi-Tap Fade In",
        description: "Taps that build up to the main repeat",
        values: &[
            ("sync", E("1 Bar")),
            ("feedback", F(10.0)),
            ("tused_1", B(true)),
            ("tfactor_1", F(0.25)),
            ("tlevel_1", F(-18.0)),
            ("tused_2", B(true)),
            ("tfactor_2", F(0.5)),
            ("tlevel_2", F(-12.0)),
            ("tused_3", B(true)),
            ("tfactor_3", F(0.75)),
            ("tlevel_3", F(-6.0)),
            ("mix", F(30.0)),
        ],
    },
    FactoryPreset { folder: "Rhythmic", name: "Gated Echo", description: "Dynamics gates the input so only clear hits are echoed", values: &[("sync", E("1/8")), ("feedback", F(45.0)), ("dyn_on", B(true)), ("dynamics", F(-55.0)), ("mix", F(30.0))] },
    FactoryPreset { folder: "Rhythmic", name: "Pumping Repeats", description: "Pumping compression on the delay's input", values: &[("sync", E("1/4")), ("feedback", F(50.0)), ("dyn_on", B(true)), ("dynamics", F(70.0)), ("mix", F(30.0))] },
    // Filtered
    FactoryPreset {
        folder: "Filtered",
        name: "Telephone Echo",
        description: "Band-limited repeats",
        values: &[("sync", E("1/8")), ("offset", F(150.0)), ("feedback", F(45.0)), ("fused_1", B(true)), ("ftype_1", E("Band Pass")), ("fstyle_1", E("Raw")), ("ffreq_1", F(1400.0)), ("fq_1", F(1.2)), ("fslope_1", E("12 dB/oct")), ("mix", F(30.0))],
    },
    FactoryPreset {
        folder: "Filtered",
        name: "Resonant Ladder Echo",
        description: "A resonant ladder low pass in the feedback",
        values: &[("sync", E("1/8")), ("feedback", F(60.0)), ("fused_1", B(true)), ("ftype_1", E("Low Pass")), ("fstyle_1", E("Ladder")), ("ffreq_1", F(900.0)), ("fq_1", F(4.0)), ("fslope_1", E("24 dB/oct")), ("mix", F(30.0))],
    },
    FactoryPreset {
        folder: "Filtered",
        name: "Split Filter Stereo",
        description: "Per Channel routing: low pass on the left, high pass on the right",
        values: &[
            ("sync", E("1/4")),
            ("feedback", F(55.0)),
            ("cross", F(35.0)),
            ("routing", E("Per Channel")),
            ("fused_1", B(true)),
            ("ftype_1", E("Low Pass")),
            ("fstyle_1", E("Warm")),
            ("ffreq_1", F(1200.0)),
            ("fused_2", B(true)),
            ("ftype_2", E("High Pass")),
            ("fstyle_2", E("Warm")),
            ("ffreq_2", F(1500.0)),
            ("mix", F(30.0)),
        ],
    },
    FactoryPreset {
        folder: "Filtered",
        name: "Acid Feedback",
        description: "Screaming acid filter in the loop, for synths",
        values: &[("sync", E("1/16")), ("offset", F(150.0)), ("feedback", F(75.0)), ("fused_1", B(true)), ("ftype_1", E("Low Pass")), ("fstyle_1", E("Acid")), ("ffreq_1", F(700.0)), ("fq_1", F(8.0)), ("fslope_1", E("24 dB/oct")), ("drive_on", B(true)), ("drive", F(35.0)), ("mix", F(28.0))],
    },
    // Modulated (with modulation patches)
    FactoryPreset { folder: "Modulated", name: "Chorus Echo", description: "A slow XLFO on the time gives a chorus-like wobble in Tape mode", values: &[("time", F(380.0)), ("feedback", F(40.0)), ("mix", F(30.0))] },
    FactoryPreset {
        folder: "Modulated",
        name: "Sweeping Repeats",
        description: "A synced XLFO sweeps a resonant low pass over two bars",
        values: &[("sync", E("1/8")), ("offset", F(150.0)), ("feedback", F(60.0)), ("fused_1", B(true)), ("ftype_1", E("Low Pass")), ("fstyle_1", E("Smooth")), ("ffreq_1", F(1200.0)), ("fq_1", F(3.0)), ("fslope_1", E("24 dB/oct")), ("mix", F(30.0))],
    },
    FactoryPreset { folder: "Modulated", name: "Breathing Diffusion", description: "An envelope follower in Transient mode diffuses the repeats after each hit", values: &[("sync", E("1/4")), ("feedback", F(55.0)), ("diffuse_on", B(true)), ("diffuse", F(10.0)), ("mix", F(30.0))] },
    FactoryPreset { folder: "Modulated", name: "Auto-Pan Echo", description: "An XLFO pans the repeats around", values: &[("sync", E("1/8")), ("feedback", F(50.0)), ("mix", F(30.0))] },
    FactoryPreset { folder: "Modulated", name: "XY Space Control", description: "XY controller: X is the feedback, Y the diffusion", values: &[("sync", E("1/4")), ("feedback", F(30.0)), ("diffuse_on", B(true)), ("diffuse", F(0.0)), ("mix", F(35.0))] },
    FactoryPreset { folder: "Modulated", name: "Stutter Freeze", description: "A synced XLFO freezes and releases the delay every half bar", values: &[("sync", E("1/16")), ("feedback", F(30.0)), ("mix", F(40.0))] },
    FactoryPreset { folder: "Modulated", name: "Arpeggiated Pitch", description: "A snapping XLFO steps the pitch of the repeats through a chord", values: &[("sync", E("1/8")), ("feedback", F(35.0)), ("pitch_on", B(true)), ("pitch", F(0.0)), ("pitch_route", E("After Feedback")), ("mix", F(30.0))] },
    FactoryPreset { folder: "Modulated", name: "Velocity Feedback", description: "MIDI velocity sets how long the repeats last (send MIDI to the plugin)", values: &[("sync", E("1/8")), ("feedback", F(20.0)), ("mix", F(30.0))] },
    // Pitch
    FactoryPreset { folder: "Pitch", name: "Shimmer Octave", description: "An octave up in the feedback, diffused into a shimmering tail", values: &[("time", F(220.0)), ("feedback", F(60.0)), ("pitch_on", B(true)), ("pitch", F(12.0)), ("diffuse_on", B(true)), ("diffuse", F(70.0)), ("fused_1", B(true)), ("ftype_1", E("High Pass")), ("fstyle_1", E("Clean")), ("ffreq_1", F(300.0)), ("mix", F(35.0))] },
    FactoryPreset { folder: "Pitch", name: "Falling Repeats", description: "Each repeat a whole tone lower", values: &[("sync", E("1/8")), ("feedback", F(65.0)), ("pitch_on", B(true)), ("pitch", F(-2.0)), ("mix", F(30.0))] },
    FactoryPreset { folder: "Pitch", name: "Mirror Detune", description: "Small opposite shifts left and right: a chorus delay", values: &[("time", F(60.0)), ("feedback", F(25.0)), ("pitch_on", B(true)), ("pitch", F(0.15)), ("pitch_mirror", B(true)), ("mix", F(40.0))] },
    // Lo-Fi & Ambient
    FactoryPreset { folder: "Lo-Fi & Ambient", name: "Bitcrushed Echo", description: "Repeats that crumble a little more each time", values: &[("sync", E("1/8")), ("offset", F(150.0)), ("feedback", F(55.0)), ("lofi_on", B(true)), ("lofi", F(35.0)), ("mix", F(30.0))] },
    FactoryPreset { folder: "Lo-Fi & Ambient", name: "Cassette Memory", description: "Lo-fi, aged tape and wow for a faded memory", values: &[("time", F(520.0)), ("feedback", F(55.0)), ("lofi_on", B(true)), ("lofi", F(15.0)), ("age", F(70.0)), ("wow", F(45.0)), ("mix", F(35.0))] },
    FactoryPreset { folder: "Lo-Fi & Ambient", name: "Ambient Wash", description: "Heavy diffusion and long feedback: delay turned reverb", values: &[("time", F(650.0)), ("time_pan", F(0.2)), ("feedback", F(78.0)), ("cross", F(30.0)), ("diffuse_on", B(true)), ("diffuse", F(85.0)), ("duck", F(40.0)), ("mix", F(40.0))] },
    FactoryPreset { folder: "Lo-Fi & Ambient", name: "Ducked Vocal Echo", description: "Repeats stay out of the way while the vocal sings", values: &[("sync", E("1/4")), ("feedback", F(45.0)), ("duck", F(70.0)), ("duck_release", F(300.0)), ("fused_1", B(true)), ("ftype_1", E("High Pass")), ("fstyle_1", E("Clean")), ("ffreq_1", F(250.0)), ("fused_2", B(true)), ("ftype_2", E("Low Pass")), ("fstyle_2", E("Gentle")), ("ffreq_2", F(6000.0)), ("mix", F(30.0))] },
];

fn xlfo(steps: Vec<Step>) -> Xlfo {
    Xlfo { steps, ..Xlfo::default() }
}

fn patch(build: impl FnOnce(&mut Patch) -> Option<()>) -> Option<serde_json::Value> {
    let mut p = Patch::default();
    build(&mut p)?;
    serde_json::to_value(p).ok()
}

fn param(key: &str) -> Target {
    Target::Param(key.into())
}

/// The modulation patches of the Modulated presets.
pub fn factory_state(name: &str) -> Option<serde_json::Value> {
    match name {
        "Chorus Echo" => patch(|p| {
            let x = p.add_source(SourceKind::Xlfo(Xlfo { rate_hz: 0.6, ..Xlfo::default() }))?;
            p.connect(x, 0, param("time"), 0.012)?;
            Some(())
        }),
        "Sweeping Repeats" => patch(|p| {
            let x = p.add_source(SourceKind::Xlfo(Xlfo { sync: Some(3), ..xlfo(vec![Step { value: -1.0, curve: Curve::Sine, glide: 1.0, random: false }, Step { value: 1.0, curve: Curve::Sine, glide: 1.0, random: false }]) }))?;
            p.connect(x, 0, param("ffreq_1"), 0.22)?;
            Some(())
        }),
        "Breathing Diffusion" => patch(|p| {
            let ef = p.add_source(SourceKind::Ef(Ef { attack: 0.002, release: 0.4, transient: true, ..Ef::default() }))?;
            p.connect(ef, 0, param("diffuse"), 0.8)?;
            Some(())
        }),
        "Auto-Pan Echo" => patch(|p| {
            let x = p.add_source(SourceKind::Xlfo(Xlfo { sync: Some(4), ..Xlfo::default() }))?;
            p.connect(x, 0, param("wet_pan"), 0.45)?;
            Some(())
        }),
        "XY Space Control" => patch(|p| {
            let xy = p.add_source(SourceKind::Xy(Xy { unipolar: true, ..Xy::default() }))?;
            p.connect(xy, 0, param("feedback"), 0.4)?;
            p.connect(xy, 1, param("diffuse"), 0.9)?;
            Some(())
        }),
        "Stutter Freeze" => patch(|p| {
            let x = p.add_source(SourceKind::Xlfo(Xlfo { sync: Some(5), ..xlfo(vec![Step { value: 1.0, glide: 0.0, ..Step::default() }, Step { value: -1.0, glide: 0.0, ..Step::default() }]) }))?;
            p.connect(x, 0, param("freeze"), 1.0)?;
            Some(())
        }),
        "Arpeggiated Pitch" => patch(|p| {
            let notes = [0.0, 4.0, 7.0, 12.0];
            let steps = notes.iter().map(|n| Step { value: n / 12.0, glide: 0.0, curve: Curve::Linear, random: false }).collect();
            let x = p.add_source(SourceKind::Xlfo(Xlfo { sync: Some(4), snap: true, ..xlfo(steps) }))?;
            p.connect(x, 0, param("pitch"), 1.0)?;
            Some(())
        }),
        "Velocity Feedback" => patch(|p| {
            let m = p.add_source(SourceKind::Midi(MidiSource::default()))?;
            p.connect(m, 0, param("feedback"), 0.3)?;
            Some(())
        }),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn factory_presets_are_valid() {
        let params = crate::params::RefrainParams::default();
        craft_gui::presets::validate_factory(&params, FACTORY).unwrap();
    }

    #[test]
    fn modulated_presets_have_patches_that_compile() {
        for f in FACTORY.iter().filter(|f| f.folder == "Modulated") {
            let v = factory_state(f.name).unwrap_or_else(|| panic!("{} has no patch", f.name));
            let p: Patch = serde_json::from_value(v).unwrap();
            let c = craft_mod::engine::compile(&p, &crate::targets::TARGETS);
            assert!(c.n_slots > 0, "{}", f.name);
            for s in &c.slots[..c.n_slots] {
                assert!(!matches!(s.target, craft_mod::engine::CTarget::None), "{}: a slot has an unknown target", f.name);
            }
        }
    }
}
