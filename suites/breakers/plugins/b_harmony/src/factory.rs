//! Factory presets for B-Harmony. Parameters that aren't listed load at their defaults.
//!
//! Set the key and scale of the song first (Lock keeps them when browsing presets). Fixed
//! harmonies use semitone offsets corrected to the scale, so "+4" becomes a major or minor
//! third depending on the note, as a singer would harmonize.

use craft_gui::presets::{FactoryPreset, Val::*};
use craft_gui::suite::PluginId;

pub const PLUGIN: PluginId = PluginId::new(&breakers_kit::SUITE, "B-Harmony");

/// Monitoring and recall states that presets never store or change.
pub const NOT_IN_PRESETS: &[&str] = &["bypass", "snapshot"];

pub static FACTORY: &[FactoryPreset] = &[
    // Fixed harmonies
    FactoryPreset { folder: "Harmonies", name: "3rd Above", description: "One diatonic third above the voice", values: &[("active_1", B(true)), ("pitch_1", F(4.0)), ("correct_1", B(true)), ("level_1", F(-4.0)), ("pan_1", F(-20.0))] },
    FactoryPreset { folder: "Harmonies", name: "3rd Below", description: "A diatonic third under the voice", values: &[("active_1", B(true)), ("pitch_1", F(-3.0)), ("correct_1", B(true)), ("level_1", F(-4.0)), ("pan_1", F(20.0))] },
    FactoryPreset { folder: "Harmonies", name: "3rd & 5th Above", description: "A full triad over the lead", values: &[
        ("active_1", B(true)), ("pitch_1", F(4.0)), ("pan_1", F(-40.0)), ("level_1", F(-5.0)),
        ("active_2", B(true)), ("pitch_2", F(7.0)), ("pan_2", F(40.0)), ("level_2", F(-6.0))] },
    FactoryPreset { folder: "Harmonies", name: "Octaves", description: "An octave below and above", values: &[
        ("active_1", B(true)), ("pitch_1", F(-12.0)), ("pan_1", F(-30.0)), ("level_1", F(-6.0)), ("correct_1", B(false)),
        ("active_2", B(true)), ("pitch_2", F(12.0)), ("pan_2", F(30.0)), ("level_2", F(-9.0)), ("correct_2", B(false))] },
    FactoryPreset { folder: "Harmonies", name: "Power Fifth", description: "A parallel fifth, uncorrected", values: &[("active_1", B(true)), ("pitch_1", F(7.0)), ("correct_1", B(false)), ("level_1", F(-6.0))] },
    FactoryPreset { folder: "Harmonies", name: "Wide Stack", description: "Four voices spread across the stereo field", values: &[
        ("active_1", B(true)), ("pitch_1", F(-12.0)), ("pan_1", F(-70.0)), ("level_1", F(-8.0)),
        ("active_2", B(true)), ("pitch_2", F(-5.0)), ("pan_2", F(-30.0)), ("level_2", F(-7.0)),
        ("active_3", B(true)), ("pitch_3", F(4.0)), ("pan_3", F(30.0)), ("level_3", F(-7.0)),
        ("active_4", B(true)), ("pitch_4", F(7.0)), ("pan_4", F(70.0)), ("level_4", F(-8.0))] },
    // Doubles
    FactoryPreset { folder: "Doubles", name: "Natural Double", description: "Two detuned, delayed unisons left and right", values: &[
        ("active_1", B(true)), ("pitch_1", F(0.0)), ("fine_1", F(-9.0)), ("delay_1", F(18.0)), ("pan_1", F(-70.0)), ("level_1", F(-6.0)), ("correct_1", B(false)),
        ("active_2", B(true)), ("pitch_2", F(0.0)), ("fine_2", F(8.0)), ("delay_2", F(27.0)), ("pan_2", F(70.0)), ("level_2", F(-6.0)), ("correct_2", B(false))] },
    FactoryPreset { folder: "Doubles", name: "Deep Double", description: "An octave down with lowered formants", values: &[("active_1", B(true)), ("pitch_1", F(-12.0)), ("formant_1", F(-3.0)), ("correct_1", B(false)), ("level_1", F(-6.0))] },
    FactoryPreset { folder: "Doubles", name: "Chipmunk", description: "An octave up without formant correction", values: &[("active_1", B(true)), ("pitch_1", F(12.0)), ("correct_1", B(false)), ("correct_formant", F(0.0)), ("level_1", F(-6.0))] },
    // Generated and MIDI
    FactoryPreset { folder: "Generated", name: "Auto Triads", description: "Generate Notes into 1-3-5 chords", values: &[("generate", B(true)), ("chord_map", F(13.0)), ("note_level", F(-6.0)), ("source", F(0.0))] },
    FactoryPreset { folder: "Generated", name: "Auto Choir", description: "A choir built under and over the voice", values: &[("generate", B(true)), ("chord_map", F(23.0)), ("note_level", F(-8.0)), ("note_delay", F(20.0))] },
    FactoryPreset { folder: "Generated", name: "Auto Gospel", description: "Rich gospel stacks from the melody", values: &[("generate", B(true)), ("chord_map", F(25.0)), ("note_level", F(-9.0))] },
    FactoryPreset { folder: "MIDI", name: "MIDI Harmony", description: "Play the harmony notes from a keyboard", values: &[("generate", B(false)), ("chord_map", F(0.0)), ("note_level", F(-3.0)), ("a1_attack", F(20.0)), ("a1_release", F(200.0))] },
    // Tuning and effects
    FactoryPreset { folder: "Tuning", name: "Natural Tune", description: "Gentle correction of the lead to the scale", values: &[("correction", E("Natural")), ("harmony", F(-60.0))] },
    FactoryPreset { folder: "Tuning", name: "Hard Tune", description: "Instant correction for the robotic effect", values: &[("correction", E("Hard")), ("harmony", F(-60.0))] },
    FactoryPreset { folder: "Effects", name: "Echo Harmony", description: "A third above that repeats", values: &[("active_1", B(true)), ("pitch_1", F(4.0)), ("delay_1", F(250.0)), ("feedback_1", F(40.0)), ("level_1", F(-6.0)), ("pan_1", F(-40.0))] },
    FactoryPreset { folder: "Effects", name: "Telephone Fifth", description: "A band-passed fifth like a distant radio", values: &[("active_1", B(true)), ("pitch_1", F(7.0)), ("filter_1", E("BPF")), ("cutoff_1", F(1500.0)), ("level_1", F(-3.0))] },
    // Modulation (slot IDs: <control>_src_<slot>_<harmony>, or note_<control>_src_<slot>)
    FactoryPreset { folder: "Modulation", name: "Vibrato Double", description: "A delayed unison with its own vibrato (M1 on pitch)", values: &[
        ("active_1", B(true)), ("correct_1", B(false)), ("delay_1", F(25.0)), ("pan_1", F(-60.0)), ("level_1", F(-6.0)),
        ("pitch_src_1_1", E("M1")), ("pitch_amt_1_1", F(0.8)), ("m1_rate", F(5.5)),
        ("active_2", B(true)), ("correct_2", B(false)), ("delay_2", F(35.0)), ("pan_2", F(60.0)), ("level_2", F(-6.0)),
        ("pitch_src_1_2", E("M2")), ("pitch_amt_1_2", F(0.7)), ("m2_rate", F(4.8))] },
    FactoryPreset { folder: "Modulation", name: "Spread Choir", description: "Generated chords, every note panned to its own place (SP on pan)", values: &[
        ("generate", B(true)), ("chord_map", F(23.0)), ("note_level", F(-8.0)), ("note_delay", F(15.0)),
        ("note_pan_src_1", E("SP")), ("note_pan_amt_1", F(100.0))] },
    FactoryPreset { folder: "Modulation", name: "Step Harmony", description: "A sequencer stepping the harmony through 1-3-5-8 in eighths", values: &[
        ("active_1", B(true)), ("correct_1", B(true)), ("level_1", F(-4.0)), ("pan_1", F(30.0)),
        ("pitch_src_1_1", E("M1")), ("pitch_amt_1_1", F(100.0)),
        ("m1_type", E("SEQ")), ("m1_steps", F(4.0)), ("m1_sync", B(true)), ("m1_note", F(7.0)), ("m1_trigger", E("Synced")),
        ("m1_step_1", F(0.0)), ("m1_step_2", F(4.0)), ("m1_step_3", F(7.0)), ("m1_step_4", F(12.0))] },
    FactoryPreset { folder: "Modulation", name: "Filter Sweep Fifth", description: "A fifth through a slowly swept band-pass (M1 on the filter)", values: &[
        ("active_1", B(true)), ("pitch_1", F(7.0)), ("filter_1", E("BPF")), ("cutoff_1", F(1200.0)), ("level_1", F(-3.0)),
        ("cutoff_src_1_1", E("M1")), ("cutoff_amt_1_1", F(30.0)), ("m1_rate", F(0.25)), ("m1_shape", E("Triangle"))] },
    FactoryPreset { folder: "Modulation", name: "Breathing Octaves", description: "Octaves that widen as the voice gets louder (AM on pan)", values: &[
        ("active_1", B(true)), ("pitch_1", F(-12.0)), ("correct_1", B(false)), ("pan_1", F(-20.0)), ("level_1", F(-7.0)),
        ("pan_src_1_1", E("AM")), ("pan_amt_1_1", F(-35.0)),
        ("active_2", B(true)), ("pitch_2", F(12.0)), ("correct_2", B(false)), ("pan_2", F(20.0)), ("level_2", F(-10.0)),
        ("pan_src_1_2", E("AM")), ("pan_amt_1_2", F(35.0))] },
    FactoryPreset { folder: "Modulation", name: "Swell Harmony", description: "MIDI harmonies that swell in on ADSR 2 through the filter", values: &[
        ("note_level", F(-4.0)), ("note_cutoff", F(800.0)), ("note_cutoff_src_1", E("A2")), ("note_cutoff_amt_1", F(45.0)),
        ("a2_attack", F(600.0)), ("a2_decay", F(800.0)), ("a2_sustain", F(0.6)), ("a1_attack", F(150.0)), ("a1_release", F(500.0))] },
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn factory_presets_are_valid() {
        let params = crate::params::BHarmonyParams::default();
        craft_gui::presets::validate_factory(&params, FACTORY).unwrap();
    }
}
