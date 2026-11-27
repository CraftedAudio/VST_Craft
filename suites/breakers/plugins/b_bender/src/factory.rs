//! Factory presets for B-Bender. Parameters that aren't listed load at their defaults: no
//! shift, Mix 100 %, Live, M1 a 1 Hz sine LFO, M2 an 8-step sequencer, nothing modulated.
//!
//! Modulation slot IDs are `<control>_src_<slot>` and `<control>_amt_<slot>` (depth in percent;
//! on Pitch and Formant 100 % is 12 semitones per unit, so a sequencer step of +7 is a fifth).
//! Sequencer steps are `m1_step_<n>` / `m2_step_<n>`.

use craft_gui::presets::{FactoryPreset, Val::*};
use craft_gui::suite::PluginId;

/// A whole-number value (steps, notes and note values).
#[allow(non_snake_case)]
const fn I(v: i32) -> craft_gui::presets::Val {
    F(v as f32)
}

pub const PLUGIN: PluginId = PluginId::new(&breakers_kit::SUITE, "B-Bender");

/// Monitoring states that presets never store or change.
pub const NOT_IN_PRESETS: &[&str] = &["bypass", "quality"];

pub static FACTORY: &[FactoryPreset] = &[
    FactoryPreset { folder: "", name: "Full Reset", description: "No shift, fully wet, nothing modulated", values: &[] },
    // Character
    FactoryPreset { folder: "Character", name: "Giant", description: "Down a fifth with a much larger throat: a huge, slow voice", values: &[
        ("pitch", F(-7.0)), ("formant", F(-5.0))] },
    FactoryPreset { folder: "Character", name: "Chipmunk", description: "Pitch and formants up a fifth together: the classic sped-up voice", values: &[
        ("pitch", F(7.0)), ("formant", F(7.0))] },
    FactoryPreset { folder: "Character", name: "Child Voice", description: "Up a fourth with smaller formants: a younger singer", values: &[
        ("pitch", F(5.0)), ("formant", F(4.0))] },
    FactoryPreset { folder: "Character", name: "Deeper Same Notes", description: "Formants down three semitones: a bigger, looser voice singing the same notes", values: &[
        ("formant", F(-3.0))] },
    FactoryPreset { folder: "Character", name: "Tighter Same Notes", description: "Formants up two semitones: a tighter, brighter voice singing the same notes", values: &[
        ("formant", F(2.0))] },
    // Doubles
    FactoryPreset { folder: "Doubles", name: "Octave Down Twin", description: "An octave below, blended with the original", values: &[
        ("pitch", F(-12.0)), ("mix", F(50.0))] },
    FactoryPreset { folder: "Doubles", name: "Octave Up Twin", description: "An octave above, kept in the background", values: &[
        ("pitch", F(12.0)), ("mix", F(40.0))] },
    FactoryPreset { folder: "Doubles", name: "Fifth Harmony", description: "A parallel fifth above the voice", values: &[
        ("pitch", F(7.0)), ("mix", F(50.0))] },
    // Robot
    FactoryPreset { folder: "Robot", name: "Robot C3", description: "Flatten on C3: every word on one note", values: &[
        ("flatten", B(true)), ("flat_note", I(60))] },
    FactoryPreset { folder: "Robot", name: "Monotone Low", description: "Flatten on A2 with slightly deeper formants: a flat, droning machine", values: &[
        ("flatten", B(true)), ("flat_note", I(57)), ("formant", F(-2.0))] },
    FactoryPreset { folder: "Robot", name: "Robot Melody", description: "Flatten plus a 16-step sequence on Pitch: the voice sings a melody of its own", values: &[
        ("flatten", B(true)), ("flat_note", I(55)),
        ("m2_type", E("SEQ")), ("m2_steps", I(16)), ("m2_sync", B(true)), ("m2_note", I(7)), ("m2_smooth", F(2.0)),
        ("m2_step_1", I(0)), ("m2_step_2", I(0)), ("m2_step_3", I(7)), ("m2_step_4", I(0)), ("m2_step_5", I(3)), ("m2_step_6", I(0)), ("m2_step_7", I(10)), ("m2_step_8", I(7)),
        ("m2_step_9", I(0)), ("m2_step_10", I(0)), ("m2_step_11", I(5)), ("m2_step_12", I(3)), ("m2_step_13", I(0)), ("m2_step_14", I(-2)), ("m2_step_15", I(0)), ("m2_step_16", I(3)),
        ("pitch_src_1", E("M2")), ("pitch_amt_1", F(100.0))] },
    // Modulation
    FactoryPreset { folder: "Modulation", name: "Vibrato", description: "A 5.5 Hz sine on Pitch: added vibrato, about half a semitone each way", values: &[
        ("m1_rate", F(5.5)), ("pitch_src_1", E("M1")), ("pitch_amt_1", F(4.0))] },
    FactoryPreset { folder: "Modulation", name: "Warble", description: "Smooth random movement on Pitch and Formant: an unsteady, wobbling voice", values: &[
        ("m1_shape", E("Smooth Random")), ("m1_rate", F(3.0)), ("m1_smooth", F(40.0)),
        ("pitch_src_1", E("M1")), ("pitch_amt_1", F(8.0)), ("formant_src_1", E("M1")), ("formant_amt_1", F(20.0))] },
    FactoryPreset { folder: "Modulation", name: "Octave Gate", description: "Jumps an octave up and back on every eighth note, synced to the host", values: &[
        ("m2_type", E("SEQ")), ("m2_steps", I(2)), ("m2_sync", B(true)), ("m2_note", I(7)), ("m2_step_1", I(0)), ("m2_step_2", I(12)), ("m2_smooth", F(3.0)),
        ("pitch_src_1", E("M2")), ("pitch_amt_1", F(100.0))] },
    FactoryPreset { folder: "Modulation", name: "Arp Up", description: "A major arpeggio in sixteenth notes on top of the voice", values: &[
        ("m2_type", E("SEQ")), ("m2_steps", I(8)), ("m2_sync", B(true)), ("m2_note", I(4)), ("m2_smooth", F(2.0)),
        ("m2_step_1", I(0)), ("m2_step_2", I(4)), ("m2_step_3", I(7)), ("m2_step_4", I(12)), ("m2_step_5", I(16)), ("m2_step_6", I(12)), ("m2_step_7", I(7)), ("m2_step_8", I(4)),
        ("pitch_src_1", E("M2")), ("pitch_amt_1", F(100.0)), ("mix", F(70.0))] },
    FactoryPreset { folder: "Modulation", name: "Talking Formant", description: "A slow triangle sweeps the formants: the voice seems to change size as it sings", values: &[
        ("m1_shape", E("Triangle")), ("m1_rate", F(0.5)), ("formant_src_1", E("M1")), ("formant_amt_1", F(60.0))] },
    FactoryPreset { folder: "Modulation", name: "Dynamic Formant", description: "AM on Formant: louder phrases come out smaller and brighter", values: &[
        ("am_attack", F(15.0)), ("am_release", F(200.0)), ("formant", F(-3.0)), ("formant_src_1", E("AM")), ("formant_amt_1", F(60.0))] },
    FactoryPreset { folder: "Modulation", name: "Pitch-Tracked Formant", description: "PT on Formant: higher notes get larger formants, so the voice keeps its weight up high", values: &[
        ("pt_smooth", F(60.0)), ("formant_src_1", E("PT")), ("formant_amt_1", F(-40.0))] },
    FactoryPreset { folder: "Modulation", name: "Wobble Voice", description: "An octave down with the formants pulsing in eighth notes", values: &[
        ("pitch", F(-12.0)), ("m1_shape", E("Square")), ("m1_sync", B(true)), ("m1_note", I(7)), ("m1_smooth", F(15.0)),
        ("formant_src_1", E("M1")), ("formant_amt_1", F(40.0))] },
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn factory_presets_are_valid() {
        let params = crate::params::BBenderParams::default();
        craft_gui::presets::validate_factory(&params, FACTORY).unwrap();
    }
}
