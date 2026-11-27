//! V-Tape 37 parameters. Parameter IDs and enum variant names are stored in projects and presets:
//! never change one after release.

use breakers_dsp::fourtrack::MAX_DELAY_MS;
use nice_plug::prelude::*;
use std::sync::Arc;

#[derive(Enum, Debug, Clone, Copy, PartialEq)]
pub enum Formula {
    #[name = "F62"]
    F62,
    #[name = "F67"]
    F67,
    #[name = "F72"]
    F72,
}

#[derive(Enum, Debug, Clone, Copy, PartialEq)]
pub enum Speed {
    #[name = "7.5 ips"]
    Low,
    #[name = "15 ips"]
    High,
}

#[derive(Enum, Debug, Clone, Copy, PartialEq)]
pub enum Bias {
    #[name = "Nominal"]
    Nominal,
    #[name = "+3 dB"]
    Plus3,
    #[name = "+5 dB"]
    Plus5,
}

/// Which modeled playback tracks the channels use (a mono machine offers 2 and 3).
#[derive(Enum, Debug, Clone, Copy, PartialEq)]
pub enum Tracks {
    #[name = "2"]
    Two,
    #[name = "2+3"]
    TwoThree,
    #[name = "3"]
    Three,
}

#[derive(Enum, Debug, Clone, Copy, PartialEq)]
pub enum DelayType {
    Slap,
    Feedback,
    #[name = "Ping-Pong"]
    PingPong,
}

#[derive(Enum, Debug, Clone, Copy, PartialEq)]
pub enum DelayMode {
    Insert,
    #[name = "Send/Return"]
    SendReturn,
}

#[derive(Enum, Debug, Clone, Copy, PartialEq)]
pub enum MeterSource {
    #[name = "In"]
    Input,
    #[name = "Out"]
    Output,
}

/// Synced delay times, straight and triplet, from 1/64T to 1/1.
#[derive(Enum, Debug, Clone, Copy, PartialEq)]
pub enum Note {
    #[name = "1/64T"]
    N64T,
    #[name = "1/64"]
    N64,
    #[name = "1/32T"]
    N32T,
    #[name = "1/32"]
    N32,
    #[name = "1/16T"]
    N16T,
    #[name = "1/16"]
    N16,
    #[name = "1/8T"]
    N8T,
    #[name = "1/8"]
    N8,
    #[name = "1/4T"]
    N4T,
    #[name = "1/4"]
    N4,
    #[name = "1/2T"]
    N2T,
    #[name = "1/2"]
    N2,
    #[name = "1/1T"]
    N1T,
    #[name = "1/1"]
    N1,
}

impl Note {
    /// Length in quarter notes.
    pub fn beats(self) -> f32 {
        let straight = 4.0 / (1u32 << (6 - (self as u32) / 2)) as f32;
        if self as u32 % 2 == 0 {
            straight * 2.0 / 3.0
        } else {
            straight
        }
    }

    /// Milliseconds at `bpm`, limited to the longest delay.
    pub fn ms(self, bpm: f32) -> f32 {
        (self.beats() * 60_000.0 / bpm.max(1.0)).min(MAX_DELAY_MS)
    }
}

/// Noise at the minimum is off.
pub const NOISE_OFF: f32 = -25.0;
/// The delay filters' ends are off.
pub const HP_OFF: f32 = 16.0;
pub const LP_OFF: f32 = 21_357.0;

fn level(name: &str, default: f32) -> FloatParam {
    FloatParam::new(name, default, FloatRange::Linear { min: -18.0, max: 18.0 }).with_smoother(SmoothingStyle::Linear(20.0)).with_step_size(0.1).with_unit(" dB")
}

/// -50..+50 around the modeled machine; `off` shows Off at -50.
fn wobble(name: &str, off: bool) -> FloatParam {
    FloatParam::new(name, 0.0, FloatRange::Linear { min: -50.0, max: 50.0 })
        .with_smoother(SmoothingStyle::Linear(30.0))
        .with_step_size(1.0)
        .with_value_to_string(Arc::new(move |v| if off && v <= -49.5 { "Off".into() } else { format!("{v:+.0}") }))
        .with_string_to_value(Arc::new(|s| if s.trim().eq_ignore_ascii_case("off") { Some(-50.0) } else { s.trim().trim_start_matches('+').parse().ok() }))
}

/// Repeat level in percent of the direct signal (50 % = -6 dB).
fn delay_level(name: &str) -> FloatParam {
    FloatParam::new(name, 0.0, FloatRange::Skewed { min: 0.0, max: 100.0, factor: FloatRange::skew_factor(-1.0) })
        .with_smoother(SmoothingStyle::Linear(20.0))
        .with_step_size(0.1)
        .with_value_to_string(Arc::new(|v| if v < 1.0 { "Off".into() } else { format!("{v:.0} % ({:.1} dB)", 20.0 * (v / 100.0).log10()) }))
        .with_string_to_value(Arc::new(|s| {
            let t = s.trim();
            if t.eq_ignore_ascii_case("off") {
                Some(0.0)
            } else if let Some(db) = t.strip_suffix("dB") {
                db.trim().parse::<f32>().ok().map(|db| 100.0 * 10f32.powf(db.min(0.0) / 20.0))
            } else {
                t.trim_end_matches('%').trim().parse().ok()
            }
        }))
}

fn delay_time(name: &str) -> FloatParam {
    FloatParam::new(name, 184.0, FloatRange::Skewed { min: 1.0, max: MAX_DELAY_MS, factor: FloatRange::skew_factor(-2.0) })
        .with_step_size(1.0)
        .with_unit(" ms")
}

fn filter_freq(name: &str, default: f32, off: f32) -> FloatParam {
    FloatParam::new(name, default, FloatRange::Skewed { min: HP_OFF, max: LP_OFF, factor: FloatRange::skew_factor(-2.2) })
        .with_smoother(SmoothingStyle::Logarithmic(30.0))
        .with_value_to_string(Arc::new(move |v| if (v - off).abs() < 0.5 { "Off".into() } else { craft_dsp::units::format_freq(v as f64) }))
        .with_string_to_value(Arc::new(move |s| if s.trim().eq_ignore_ascii_case("off") { Some(off) } else { craft_dsp::units::parse_freq(s).map(|f| f as f32) }))
}

#[derive(Params)]
pub struct VTape37Params {
    /// The level the signal hits the tape at.
    #[id = "input"]
    pub input: FloatParam,
    #[id = "output"]
    pub output: FloatParam,
    /// Input and output move in opposite directions (editor gestures only).
    #[id = "level_link"]
    pub level_link: BoolParam,

    #[id = "formula"]
    pub formula: EnumParam<Formula>,
    #[id = "speed"]
    pub speed: EnumParam<Speed>,
    #[id = "bias"]
    pub bias: EnumParam<Bias>,
    #[id = "tracks"]
    pub tracks: EnumParam<Tracks>,

    #[id = "wow_depth"]
    pub wow_depth: FloatParam,
    #[id = "wow_rate"]
    pub wow_rate: FloatParam,
    #[id = "flutter_depth"]
    pub flutter_depth: FloatParam,
    #[id = "flutter_rate"]
    pub flutter_rate: FloatParam,
    #[id = "noise"]
    pub noise: FloatParam,
    #[id = "sat"]
    pub sat: FloatParam,

    #[id = "delay_type"]
    pub delay_type: EnumParam<DelayType>,
    #[id = "delay_mode"]
    pub delay_mode: EnumParam<DelayMode>,
    #[id = "delay_level_l"]
    pub delay_level_l: FloatParam,
    #[id = "delay_level_r"]
    pub delay_level_r: FloatParam,
    #[id = "delay_time_l"]
    pub delay_time_l: FloatParam,
    #[id = "delay_time_r"]
    pub delay_time_r: FloatParam,
    /// Left and right delay controls move together, keeping their offset (editor gestures only).
    #[id = "delay_link"]
    pub delay_link: BoolParam,
    #[id = "delay_sync"]
    pub delay_sync: BoolParam,
    #[id = "delay_note_l"]
    pub delay_note_l: EnumParam<Note>,
    #[id = "delay_note_r"]
    pub delay_note_r: EnumParam<Note>,
    #[id = "delay_hp"]
    pub delay_hp: FloatParam,
    #[id = "delay_lp"]
    pub delay_lp: FloatParam,

    #[id = "meter"]
    pub meter: EnumParam<MeterSource>,
    /// Headroom: how far below full scale 0 VU sits.
    #[id = "vu_cal"]
    pub vu_cal: FloatParam,
    /// Oversample the saturation 4x.
    #[id = "hq"]
    pub hq: BoolParam,
    #[id = "bypass"]
    pub bypass: BoolParam,

    /// The editor window's size in this instance, saved with the project.
    #[persist = "editor-size"]
    pub window: craft_gui::window::Remembered,
}

impl Default for VTape37Params {
    fn default() -> Self {
        Self {
            window: Default::default(),
            input: level("Input Level", -9.0),
            output: level("Output Level", 9.0),
            level_link: BoolParam::new("Level Link", true),
            formula: EnumParam::new("Tape Formula", Formula::F72),
            speed: EnumParam::new("Speed", Speed::High),
            bias: EnumParam::new("Bias", Bias::Nominal),
            tracks: EnumParam::new("Modeled Tracks", Tracks::TwoThree),
            wow_depth: wobble("Wow Depth", true),
            wow_rate: wobble("Wow Rate", false),
            flutter_depth: wobble("Flutter Depth", true),
            flutter_rate: wobble("Flutter Rate", false),
            noise: FloatParam::new("Noise Level", NOISE_OFF, FloatRange::Linear { min: NOISE_OFF, max: 24.0 })
                .with_step_size(0.1)
                .with_value_to_string(Arc::new(|v| if v <= NOISE_OFF + 0.05 { "Off".into() } else { format!("{v:+.1} dB") }))
                .with_string_to_value(Arc::new(|s| if s.trim().eq_ignore_ascii_case("off") { Some(NOISE_OFF) } else { craft_dsp::units::parse_db(s).map(|v| v as f32) })),
            sat: FloatParam::new("Saturation", 0.0, FloatRange::Linear { min: 0.0, max: 30.0 }).with_smoother(SmoothingStyle::Linear(30.0)).with_step_size(0.1),
            delay_type: EnumParam::new("Delay Type", DelayType::Slap),
            delay_mode: EnumParam::new("Delay Mode", DelayMode::Insert),
            delay_level_l: delay_level("Delay Level L"),
            delay_level_r: delay_level("Delay Level R"),
            delay_time_l: delay_time("Delay Time L"),
            delay_time_r: delay_time("Delay Time R"),
            delay_link: BoolParam::new("Delay Link", true),
            delay_sync: BoolParam::new("Delay Sync", false),
            delay_note_l: EnumParam::new("Delay Sync L", Note::N4),
            delay_note_r: EnumParam::new("Delay Sync R", Note::N4),
            delay_hp: filter_freq("Delay HP", HP_OFF, HP_OFF),
            delay_lp: filter_freq("Delay LP", LP_OFF, LP_OFF),
            meter: EnumParam::new("Meter", MeterSource::Input),
            vu_cal: FloatParam::new("VU Calibration", 18.0, FloatRange::Linear { min: 8.0, max: 24.0 }).with_step_size(0.1).with_unit(" dB"),
            hq: BoolParam::new("HQ", false),
            bypass: BoolParam::new("Bypass", false),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn note_lengths() {
        assert_eq!(Note::N4.beats(), 1.0);
        assert_eq!(Note::N1.beats(), 4.0);
        assert_eq!(Note::N64.beats(), 1.0 / 16.0);
        assert!((Note::N8T.beats() - 1.0 / 3.0).abs() < 1e-6);
        assert!((Note::N4.ms(120.0) - 500.0).abs() < 1e-3);
        assert_eq!(Note::N1.ms(60.0), MAX_DELAY_MS);
    }
}
