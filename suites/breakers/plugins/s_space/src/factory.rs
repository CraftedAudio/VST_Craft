//! Factory presets for S-Space. Parameters that aren't listed load at their defaults: Tape
//! (1/4 and 1/8D) and Plate at -12 dB, every other processor off, each delay routed to Out
//! only (so every reverb hears the dry input) and Mix at 30 %.
//!
//! The Aux presets are 100 % wet, for an effect send; the rest are for inserts.

use craft_gui::presets::{FactoryPreset, Val::*};
use craft_gui::suite::PluginId;

pub const PLUGIN: PluginId = PluginId::new(&breakers_kit::SUITE, "S-Space");

/// Monitoring states and the trigger, which presets never store or change.
pub const NOT_IN_PRESETS: &[&str] = &["bypass", "mix_lock", "throw_trigger"];

/// Kept when loading a preset while the Mix is locked.
pub const LOCKED_BY_MIX_LOCK: &[&str] = &["mix"];

/// Note values (indexes into `craft_dsp::tempo::NOTES`).
const N16: f32 = 6.0;
const N8: f32 = 9.0;
const N8D: f32 = 11.0;
const N4: f32 = 12.0;
const N4D: f32 = 14.0;
const N2: f32 = 15.0;

/// Off, at the bottom of a fader.
const OFF: f32 = -60.0;

pub static FACTORY: &[FactoryPreset] = &[
    // Vocals
    FactoryPreset { folder: "Vocals", name: "Epic Lead Vocal", description: "Quarter and dotted-eighth tape echoes feeding a hall, with a plate on the dry voice", values: &[
        ("tape_fader", F(-14.0)), ("tape_hp", F(200.0)), ("tape_lp", F(6000.0)), ("tape_to_c", B(true)),
        ("plate_fader", F(-16.0)), ("plate_pre", F(20.0)),
        ("hall_fader", F(-12.0)), ("hall_time", F(2.8)), ("mix", F(30.0))] },
    FactoryPreset { folder: "Vocals", name: "Slap & Plate", description: "A 15 ips slap and a bright plate: the classic rock vocal", values: &[
        ("tape_fader", F(OFF)), ("slap_fader", F(-12.0)), ("slap_fb", F(10.0)),
        ("plate_fader", F(-13.0)), ("plate_time", F(1.6)), ("plate_pre", F(15.0)), ("mix", F(30.0))] },
    FactoryPreset { folder: "Vocals", name: "Throw on Cue", description: "Hold Trigger (or automate it) to throw a word into long echoes and a hall", values: &[
        ("tape_fader", F(OFF)), ("plate_fader", F(OFF)),
        ("throw_fader", F(-8.0)), ("throw_trig_on", B(true)), ("throw_note1", F(N4)), ("throw_note2", F(N4D)), ("throw_fb1", F(40.0)), ("throw_fb2", F(40.0)), ("throw_to_c", B(true)),
        ("hall_fader", F(-10.0)), ("hall_time", F(3.2)), ("mix", F(35.0))] },
    FactoryPreset { folder: "Vocals", name: "Ballad Hall", description: "A long, warm hall with a soft quarter-note echo running into it", values: &[
        ("tape_fader", F(-18.0)), ("tape_note1", F(N4)), ("tape_note2", F(N4)), ("tape_offset", F(8.0)), ("tape_to_c", B(true)), ("tape_to_out", B(false)),
        ("plate_fader", F(OFF)),
        ("hall_fader", F(-10.0)), ("hall_time", F(3.4)), ("hall_pre", F(40.0)), ("hall_rtlow", F(1.4)), ("mix", F(30.0))] },
    FactoryPreset { folder: "Vocals", name: "Rap Doubler", description: "Tight crowd taps and a short room: a thicker, wider voice that stays dry", values: &[
        ("tape_fader", F(OFF)), ("plate_fader", F(OFF)),
        ("crowd_fader", F(-12.0)), ("crowd_width", F(15.0)), ("crowd_hp", F(250.0)),
        ("room_fader", F(-18.0)), ("room_time", F(0.5)), ("mix", F(30.0))] },
    // Drums
    FactoryPreset { folder: "Drums", name: "Rock Snare", description: "Room and plate together: a big, bright snare", values: &[
        ("tape_fader", F(OFF)),
        ("room_fader", F(-10.0)), ("room_time", F(0.9)),
        ("plate_fader", F(-12.0)), ("plate_time", F(1.4)), ("plate_pre", F(0.0)), ("mix", F(35.0))] },
    FactoryPreset { folder: "Drums", name: "Gated Snare", description: "Space at full Decay: a dense tail that stops dead", values: &[
        ("tape_fader", F(OFF)), ("plate_fader", F(OFF)),
        ("space_fader", F(-6.0)), ("space_time", F(2.5)), ("space_decay", F(3.5)), ("space_pre", F(0.0)), ("space_rthigh", F(1.2)), ("mix", F(35.0))] },
    FactoryPreset { folder: "Drums", name: "Drum Room", description: "A short room with tight crowd taps feeding it, for space around a kit", values: &[
        ("tape_fader", F(OFF)), ("plate_fader", F(OFF)),
        ("crowd_fader", F(-16.0)), ("crowd_width", F(20.0)), ("crowd_to_b", B(true)),
        ("room_fader", F(-8.0)), ("room_time", F(0.7)), ("mix", F(30.0))] },
    // Guitars
    FactoryPreset { folder: "Guitars", name: "Lead Guitar Epic", description: "Dotted-quarter and eighth tape echoes into a hall, a crowd into the plate", values: &[
        ("tape_fader", F(-12.0)), ("tape_note1", F(N4D)), ("tape_note2", F(N8)), ("tape_fb1", F(30.0)), ("tape_fb2", F(30.0)), ("tape_offset", F(10.0)), ("tape_to_c", B(true)),
        ("crowd_fader", F(-18.0)), ("crowd_width", F(60.0)), ("crowd_to_a", B(true)), ("crowd_to_out", B(false)),
        ("plate_fader", F(-16.0)), ("hall_fader", F(-14.0)), ("mix", F(35.0))] },
    FactoryPreset { folder: "Guitars", name: "Rhythm Width", description: "Crowd taps and a short room spread a rhythm part across the stereo field", values: &[
        ("tape_fader", F(OFF)), ("plate_fader", F(OFF)),
        ("crowd_fader", F(-12.0)), ("crowd_width", F(30.0)),
        ("room_fader", F(-16.0)), ("room_time", F(0.6)), ("mix", F(30.0))] },
    FactoryPreset { folder: "Guitars", name: "Slapback 7.5", description: "A long, dark 7.5 ips slap into a small room", values: &[
        ("tape_fader", F(OFF)), ("plate_fader", F(OFF)),
        ("slap_fader", F(-8.0)), ("slap_vso", E("7.5 ips")), ("slap_time", F(333.3)), ("slap_fb", F(12.0)), ("slap_to_b", B(true)),
        ("room_fader", F(-18.0)), ("room_time", F(0.8)), ("mix", F(30.0))] },
    // Keys and synths
    FactoryPreset { folder: "Keys & Synths", name: "Pad Space", description: "A huge, modulated hall fed by wide crowd taps", values: &[
        ("tape_fader", F(OFF)), ("plate_fader", F(OFF)),
        ("crowd_fader", F(-14.0)), ("crowd_width", F(80.0)), ("crowd_to_c", B(true)),
        ("hall_fader", F(-8.0)), ("hall_time", F(6.0)), ("hall_mod", F(60.0)), ("mix", F(40.0))] },
    FactoryPreset { folder: "Keys & Synths", name: "Piano Hall", description: "A natural concert hall with soft highs", values: &[
        ("tape_fader", F(OFF)), ("plate_fader", F(OFF)),
        ("hall_fader", F(-10.0)), ("hall_time", F(2.4)), ("hall_pre", F(25.0)), ("hall_rthigh", F(0.45)), ("mix", F(25.0))] },
    // Special effects
    FactoryPreset { folder: "Special FX", name: "Dub Echo", description: "High-feedback, band-limited tape echoes warbling into a hall", values: &[
        ("tape_fader", F(-10.0)), ("tape_note1", F(N4D)), ("tape_note2", F(N8)), ("tape_fb1", F(65.0)), ("tape_fb2", F(65.0)), ("tape_hp", F(300.0)), ("tape_lp", F(3000.0)), ("tape_mod", F(40.0)), ("tape_to_c", B(true)),
        ("plate_fader", F(OFF)), ("hall_fader", F(-14.0)), ("mix", F(35.0))] },
    FactoryPreset { folder: "Special FX", name: "Infinite Wash", description: "A 20 second hall with a deep chorus, fed by wide crowd taps", values: &[
        ("tape_fader", F(OFF)), ("plate_fader", F(OFF)),
        ("crowd_fader", F(-12.0)), ("crowd_width", F(100.0)), ("crowd_to_c", B(true)), ("crowd_to_out", B(false)),
        ("hall_fader", F(-10.0)), ("hall_time", F(20.0)), ("hall_rtlow", F(1.5)), ("hall_mod", F(80.0)), ("mix", F(50.0))] },
    FactoryPreset { folder: "Special FX", name: "Every Delay Chained", description: "Each delay feeds its own reverb: Tape into Plate, Throw into Room, Slap into Hall, Crowd into Space", values: &[
        ("tape_fader", F(-14.0)), ("tape_to_a", B(true)), ("tape_to_out", B(false)),
        ("throw_fader", F(-14.0)), ("throw_note1", F(N8D)), ("throw_note2", F(N2)), ("throw_to_b", B(true)), ("throw_to_out", B(false)),
        ("slap_fader", F(-14.0)), ("slap_to_c", B(true)), ("slap_to_out", B(false)),
        ("crowd_fader", F(-14.0)), ("crowd_to_d", B(true)), ("crowd_to_out", B(false)),
        ("plate_fader", F(-12.0)), ("room_fader", F(-12.0)), ("hall_fader", F(-12.0)), ("space_fader", F(-12.0)), ("mix", F(35.0))] },
    // Mix bus
    FactoryPreset { folder: "Mix Bus", name: "Mix Ambience", description: "A touch of room and a filtered plate to glue a mix", values: &[
        ("tape_fader", F(OFF)),
        ("room_fader", F(-18.0)), ("room_time", F(0.5)),
        ("plate_fader", F(-22.0)), ("plate_time", F(1.2)), ("plate_hp", F(300.0)), ("mix", F(15.0))] },
    // Aux sends
    FactoryPreset { folder: "Aux (100% Wet)", name: "Aux Vocal Plate", description: "A send-ready plate, 100 % wet", values: &[
        ("tape_fader", F(OFF)),
        ("plate_fader", F(0.0)), ("plate_time", F(1.8)), ("plate_pre", F(20.0)), ("plate_hp", F(150.0)), ("mix", F(100.0))] },
    FactoryPreset { folder: "Aux (100% Wet)", name: "Aux Echo Hall", description: "Send-ready tape echoes into a hall, 100 % wet", values: &[
        ("tape_fader", F(-3.0)), ("tape_to_c", B(true)), ("tape_note1", F(N4)), ("tape_note2", F(N8D)),
        ("plate_fader", F(OFF)), ("hall_fader", F(-4.0)), ("mix", F(100.0))] },
    FactoryPreset { folder: "Aux (100% Wet)", name: "Aux Sixteenth Slap", description: "A tempo-synced sixteenth slap into a small room, 100 % wet", values: &[
        ("tape_fader", F(OFF)), ("plate_fader", F(OFF)),
        ("slap_fader", F(-2.0)), ("slap_sync", B(true)), ("slap_note", F(N16)), ("slap_to_b", B(true)),
        ("room_fader", F(-6.0)), ("room_time", F(0.6)), ("mix", F(100.0))] },
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn factory_presets_are_valid() {
        let params = crate::params::SSpaceParams::default();
        craft_gui::presets::validate_factory(&params, FACTORY).unwrap();
    }
}
