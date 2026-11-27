//! S-Space parameters. Parameter IDs and enum variant names are stored in projects and presets:
//! never change one after release.
//!
//! Each processor's IDs carry its prefix: `tape_`, `throw_`, `slap_`, `crowd_` for the delays
//! and `plate_`, `room_`, `hall_`, `space_` for the reverbs (A to D).

use breakers_dsp::space::{DECAY_MAX, DECAY_MIN, MAX_DELAY_MS, MAX_OFFSET, MAX_PREDELAY_MS, OFF_DB};
use craft_dsp::tempo::{note_index, NOTES};
use nice_plug::prelude::*;
use std::sync::Arc;

fn db_text(v: f32) -> String {
    if v <= OFF_DB + 0.05 { "-inf".to_owned() } else { format!("{v:.1}") }
}

fn db_parse(s: &str) -> Option<f32> {
    let s = s.trim().trim_end_matches("dB").trim();
    if s.eq_ignore_ascii_case("-inf") || s.eq_ignore_ascii_case("inf") { Some(OFF_DB) } else { s.parse().ok() }
}

/// A level from -inf (the bottom) up to `max` dB.
fn level(name: String, default: f32, max: f32) -> FloatParam {
    FloatParam::new(name, default, FloatRange::Skewed { min: OFF_DB, max, factor: FloatRange::skew_factor(1.2) })
        .with_smoother(SmoothingStyle::Linear(20.0))
        .with_step_size(0.01)
        .with_unit(" dB")
        .with_value_to_string(Arc::new(db_text))
        .with_string_to_value(Arc::new(db_parse))
}

fn gain(name: &str) -> FloatParam {
    FloatParam::new(name, 0.0, FloatRange::Linear { min: -12.0, max: 12.0 })
        .with_smoother(SmoothingStyle::Linear(20.0))
        .with_step_size(0.1)
        .with_unit(" dB")
}

fn hz(name: String, default: f32, min: f32, max: f32) -> FloatParam {
    FloatParam::new(name, default, FloatRange::Skewed { min, max, factor: FloatRange::skew_factor(-2.0) })
        .with_smoother(SmoothingStyle::Logarithmic(20.0))
        .with_value_to_string(formatters::v2s_f32_hz_then_khz(1))
        .with_string_to_value(formatters::s2v_f32_hz_then_khz())
}

fn percent(name: String, default: f32, max: f32) -> FloatParam {
    FloatParam::new(name, default, FloatRange::Linear { min: 0.0, max })
        .with_smoother(SmoothingStyle::Linear(20.0))
        .with_step_size(0.1)
        .with_unit(" %")
}

fn ms(name: String, default: f32, min: f32, max: f32) -> FloatParam {
    FloatParam::new(name, default, FloatRange::Skewed { min, max, factor: FloatRange::skew_factor(-2.0) })
        .with_smoother(SmoothingStyle::Linear(30.0))
        .with_step_size(0.1)
        .with_unit(" ms")
}

fn note(name: String, default: &str) -> IntParam {
    IntParam::new(name, note_index(default).unwrap() as i32, IntRange::Linear { min: 0, max: NOTES.len() as i32 - 1 })
        .with_value_to_string(Arc::new(|v| NOTES[v.clamp(0, NOTES.len() as i32 - 1) as usize].0.to_owned()))
        .with_string_to_value(Arc::new(|s| note_index(s).map(|i| i as i32)))
}

fn multiplier(name: String, default: f32) -> FloatParam {
    FloatParam::new(name, default, FloatRange::Skewed { min: 0.25, max: 4.0, factor: FloatRange::skew_factor(-1.0) })
        .with_smoother(SmoothingStyle::Linear(30.0))
        .with_step_size(0.05)
        .with_value_to_string(Arc::new(|v| format!("x{v:.2}")))
        .with_string_to_value(Arc::new(|s| s.trim().trim_start_matches(['x', 'X']).parse().ok()))
}

/// The fader strip every processor has.
#[derive(Params)]
pub struct StripParams {
    /// -inf to +10 dB.
    #[id = "fader"]
    pub fader: FloatParam,
    #[id = "hp"]
    pub hp: FloatParam,
    #[id = "lp"]
    pub lp: FloatParam,
    #[id = "solo"]
    pub solo: BoolParam,
    #[id = "mute"]
    pub mute: BoolParam,
    /// 0 (off) to 100: four depth zones, the rate rising through each.
    #[id = "mod"]
    pub modulation: FloatParam,
}

impl StripParams {
    fn new(name: &str, fader: f32, modulation: f32) -> Self {
        Self {
            fader: level(format!("{name} Fader"), fader, 10.0),
            hp: hz(format!("{name} HP"), 20.0, 20.0, 2000.0),
            lp: hz(format!("{name} LP"), 20_000.0, 1000.0, 20_000.0),
            solo: BoolParam::new(format!("{name} Solo"), false),
            mute: BoolParam::new(format!("{name} Mute"), false),
            modulation: FloatParam::new(format!("{name} Mod"), modulation, FloatRange::Linear { min: 0.0, max: 100.0 })
                .with_smoother(SmoothingStyle::Linear(30.0))
                .with_step_size(0.1),
        }
    }
}

/// Where a delay goes: reverbs A to D (each with a send level) and the mix (Out, with a level).
#[derive(Params)]
pub struct RouteParams {
    #[id = "to_a"]
    pub to_a: BoolParam,
    #[id = "to_b"]
    pub to_b: BoolParam,
    #[id = "to_c"]
    pub to_c: BoolParam,
    #[id = "to_d"]
    pub to_d: BoolParam,
    #[id = "to_out"]
    pub to_out: BoolParam,
    #[id = "send_a"]
    pub send_a: FloatParam,
    #[id = "send_b"]
    pub send_b: FloatParam,
    #[id = "send_c"]
    pub send_c: FloatParam,
    #[id = "send_d"]
    pub send_d: FloatParam,
    #[id = "out_lvl"]
    pub out_level: FloatParam,
}

impl RouteParams {
    fn new(name: &str) -> Self {
        let send = |r: &str| level(format!("{name} to {r}"), 0.0, 6.0);
        Self {
            to_a: BoolParam::new(format!("{name} to Plate"), false),
            to_b: BoolParam::new(format!("{name} to Room"), false),
            to_c: BoolParam::new(format!("{name} to Hall"), false),
            to_d: BoolParam::new(format!("{name} to Space"), false),
            to_out: BoolParam::new(format!("{name} to Out"), true),
            send_a: send("Plate Level"),
            send_b: send("Room Level"),
            send_c: send("Hall Level"),
            send_d: send("Space Level"),
            out_level: level(format!("{name} Out Level"), 0.0, 6.0),
        }
    }

    pub fn to(&self) -> [&BoolParam; 4] {
        [&self.to_a, &self.to_b, &self.to_c, &self.to_d]
    }

    pub fn sends(&self) -> [&FloatParam; 4] {
        [&self.send_a, &self.send_b, &self.send_c, &self.send_d]
    }
}

/// Tape and Throw: two taps with their own time, sync and feedback, and the offset.
#[derive(Params)]
pub struct EchoParams {
    #[id = "t1"]
    pub t1: FloatParam,
    #[id = "t2"]
    pub t2: FloatParam,
    #[id = "sync1"]
    pub sync1: BoolParam,
    #[id = "sync2"]
    pub sync2: BoolParam,
    #[id = "note1"]
    pub note1: IntParam,
    #[id = "note2"]
    pub note2: IntParam,
    #[id = "fb1"]
    pub fb1: FloatParam,
    #[id = "fb2"]
    pub fb2: FloatParam,
    #[id = "offset"]
    pub offset: FloatParam,
}

impl EchoParams {
    #[allow(clippy::too_many_arguments)]
    fn new(name: &str, t: [f32; 2], sync: bool, notes: [&str; 2], fb: f32) -> Self {
        Self {
            t1: ms(format!("{name} Tap 1 Time"), t[0], 1.0, MAX_DELAY_MS),
            t2: ms(format!("{name} Tap 2 Time"), t[1], 1.0, MAX_DELAY_MS),
            sync1: BoolParam::new(format!("{name} Tap 1 Sync"), sync),
            sync2: BoolParam::new(format!("{name} Tap 2 Sync"), sync),
            note1: note(format!("{name} Tap 1 Note"), notes[0]),
            note2: note(format!("{name} Tap 2 Note"), notes[1]),
            fb1: percent(format!("{name} Tap 1 Feedback"), fb, 100.0),
            fb2: percent(format!("{name} Tap 2 Feedback"), fb, 100.0),
            offset: percent(format!("{name} Offset"), 0.0, MAX_OFFSET * 100.0),
        }
    }
}

/// Slap tape speeds; each loads its own EQ curve.
#[derive(Enum, Debug, Clone, Copy, PartialEq)]
pub enum Vso {
    #[name = "7.5 ips"]
    Ips7,
    #[name = "15 ips"]
    Ips15,
    #[name = "30 ips"]
    Ips30,
}

/// Plate, Room, Hall and Space.
#[derive(Params)]
pub struct VerbParams {
    #[id = "pre"]
    pub predelay: FloatParam,
    #[id = "time"]
    pub time: FloatParam,
    #[id = "rtlow"]
    pub rt_low: FloatParam,
    #[id = "rthigh"]
    pub rt_high: FloatParam,
}

impl VerbParams {
    fn new(name: &str, predelay: f32, time: f32, rt_low: f32, rt_high: f32) -> Self {
        Self {
            predelay: ms(format!("{name} Pre-Delay"), predelay, 0.0, MAX_PREDELAY_MS).with_step_size(0.1),
            time: FloatParam::new(format!("{name} Reverb Time"), time, FloatRange::Skewed { min: 0.1, max: 20.0, factor: FloatRange::skew_factor(-2.0) })
                .with_smoother(SmoothingStyle::Linear(30.0))
                .with_step_size(0.01)
                .with_unit(" s"),
            rt_low: multiplier(format!("{name} RT Low"), rt_low),
            rt_high: multiplier(format!("{name} RT High"), rt_high),
        }
    }
}

#[derive(Params)]
pub struct SSpaceParams {
    /// -12 to +12 dB.
    #[id = "input"]
    pub input: FloatParam,
    #[id = "output"]
    pub output: FloatParam,
    /// Wet/dry, 0 (dry) to 100 % (wet).
    #[id = "mix"]
    pub mix: FloatParam,
    /// Keeps the Mix when loading presets.
    #[id = "mix_lock"]
    pub mix_lock: BoolParam,

    #[nested(id_prefix = "tape", group = "Tape")]
    pub tape: StripParams,
    #[nested(id_prefix = "throw", group = "Throw")]
    pub throw: StripParams,
    #[nested(id_prefix = "slap", group = "Slap")]
    pub slap: StripParams,
    #[nested(id_prefix = "crowd", group = "Crowd")]
    pub crowd: StripParams,
    #[nested(id_prefix = "plate", group = "Plate")]
    pub plate: StripParams,
    #[nested(id_prefix = "room", group = "Room")]
    pub room: StripParams,
    #[nested(id_prefix = "hall", group = "Hall")]
    pub hall: StripParams,
    #[nested(id_prefix = "space", group = "Space")]
    pub space: StripParams,

    #[nested(id_prefix = "tape", group = "Tape")]
    pub tape_route: RouteParams,
    #[nested(id_prefix = "throw", group = "Throw")]
    pub throw_route: RouteParams,
    #[nested(id_prefix = "slap", group = "Slap")]
    pub slap_route: RouteParams,
    #[nested(id_prefix = "crowd", group = "Crowd")]
    pub crowd_route: RouteParams,

    #[nested(id_prefix = "tape", group = "Tape")]
    pub tape_echo: EchoParams,
    #[nested(id_prefix = "throw", group = "Throw")]
    pub throw_echo: EchoParams,
    /// Throw: the input opens only while Trigger is held.
    #[id = "throw_trig_on"]
    pub throw_trig_on: BoolParam,
    #[id = "throw_trigger"]
    pub throw_trigger: BoolParam,

    #[id = "slap_time"]
    pub slap_time: FloatParam,
    #[id = "slap_vso"]
    pub slap_vso: EnumParam<Vso>,
    #[id = "slap_sync"]
    pub slap_sync: BoolParam,
    #[id = "slap_note"]
    pub slap_note: IntParam,
    #[id = "slap_fb"]
    pub slap_fb: FloatParam,

    /// Crowd: 0 (Tight) to 100 (Wide).
    #[id = "crowd_width"]
    pub crowd_width: FloatParam,

    #[nested(id_prefix = "plate", group = "Plate")]
    pub plate_verb: VerbParams,
    #[nested(id_prefix = "room", group = "Room")]
    pub room_verb: VerbParams,
    #[nested(id_prefix = "hall", group = "Hall")]
    pub hall_verb: VerbParams,
    #[nested(id_prefix = "space", group = "Space")]
    pub space_verb: VerbParams,
    /// Space: cuts the tail short, up to a gated reverb.
    #[id = "space_decay"]
    pub space_decay: FloatParam,

    #[id = "bypass"]
    pub bypass: BoolParam,

    /// The editor window's size in this instance, saved with the project.
    #[persist = "editor-size"]
    pub window: craft_gui::window::Remembered,
}

impl SSpaceParams {
    /// Tape, Throw, Slap, Crowd, then Plate, Room, Hall, Space.
    pub fn strips(&self) -> [&StripParams; 8] {
        [&self.tape, &self.throw, &self.slap, &self.crowd, &self.plate, &self.room, &self.hall, &self.space]
    }

    pub fn routes(&self) -> [&RouteParams; 4] {
        [&self.tape_route, &self.throw_route, &self.slap_route, &self.crowd_route]
    }

    pub fn verbs(&self) -> [&VerbParams; 4] {
        [&self.plate_verb, &self.room_verb, &self.hall_verb, &self.space_verb]
    }
}

impl Default for SSpaceParams {
    fn default() -> Self {
        Self {
            window: Default::default(),
            input: gain("Input"),
            output: gain("Output"),
            mix: percent("Mix".to_owned(), 30.0, 100.0),
            mix_lock: BoolParam::new("Mix Lock", false),
            tape: StripParams::new("Tape", -12.0, 0.0),
            throw: StripParams::new("Throw", OFF_DB, 0.0),
            slap: StripParams::new("Slap", OFF_DB, 0.0),
            crowd: StripParams::new("Crowd", OFF_DB, 0.0),
            plate: StripParams::new("Plate", -12.0, 0.0),
            room: StripParams::new("Room", OFF_DB, 0.0),
            hall: StripParams::new("Hall", OFF_DB, 0.0),
            space: StripParams::new("Space", OFF_DB, 0.0),
            tape_route: RouteParams::new("Tape"),
            throw_route: RouteParams::new("Throw"),
            slap_route: RouteParams::new("Slap"),
            crowd_route: RouteParams::new("Crowd"),
            tape_echo: EchoParams::new("Tape", [500.0, 375.0], true, ["1/4", "1/8D"], 25.0),
            throw_echo: EchoParams::new("Throw", [500.0, 1000.0], true, ["1/4", "1/2"], 35.0),
            throw_trig_on: BoolParam::new("Throw Trigger On", false),
            throw_trigger: BoolParam::new("Throw Trigger", false),
            slap_time: ms("Slap Time".to_owned(), 166.7, 1.0, MAX_DELAY_MS),
            slap_vso: EnumParam::new("Slap VSO", Vso::Ips15),
            slap_sync: BoolParam::new("Slap Sync", false),
            slap_note: note("Slap Note".to_owned(), "1/16"),
            slap_fb: percent("Slap Feedback".to_owned(), 15.0, 100.0),
            crowd_width: FloatParam::new("Crowd Width", 50.0, FloatRange::Linear { min: 0.0, max: 100.0 })
                .with_smoother(SmoothingStyle::Linear(50.0))
                .with_step_size(0.1),
            plate_verb: VerbParams::new("Plate", 10.0, 1.8, 1.0, 0.6),
            room_verb: VerbParams::new("Room", 5.0, 0.9, 1.2, 0.7),
            hall_verb: VerbParams::new("Hall", 30.0, 2.8, 1.3, 0.5),
            space_verb: VerbParams::new("Space", 20.0, 2.0, 1.0, 0.8),
            space_decay: FloatParam::new("Space Decay", DECAY_MIN, FloatRange::Skewed { min: DECAY_MIN, max: DECAY_MAX, factor: FloatRange::skew_factor(-1.0) })
                .with_smoother(SmoothingStyle::Linear(30.0))
                .with_step_size(0.01),
            bypass: BoolParam::new("Bypass", false),
        }
    }
}
