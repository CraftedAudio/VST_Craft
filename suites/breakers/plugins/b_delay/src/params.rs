//! B-Delay parameters. Parameter IDs are stored in projects and presets: never change one
//! after release.

use nice_plug::prelude::*;
use std::sync::Arc;

/// How the delay time is set.
#[derive(Enum, Debug, Clone, Copy, PartialEq)]
pub enum SyncMode {
    /// Note values at the host tempo.
    Host,
    /// Note values at the manual BPM.
    #[name = "BPM"]
    Bpm,
    /// Milliseconds.
    #[name = "MS"]
    Ms,
}

impl SyncMode {
    pub fn synced(self) -> bool {
        self != SyncMode::Ms
    }
}

/// Analog character.
#[derive(Enum, Debug, Clone, Copy, PartialEq)]
pub enum Analog {
    Off,
    #[name = "1"]
    One,
    #[name = "2"]
    Two,
    #[name = "3"]
    Three,
    #[name = "4"]
    Four,
}

/// Note values for synced delay times and modulation rates (shared with other plugins).
pub use craft_dsp::tempo::NOTES;

pub const DEFAULT_NOTE: i32 = 11; // 1/8D
pub const MAX_DELAY_MS: f32 = 3500.0;
pub const MIN_DELAY_MS: f32 = 1.0;
pub const FILTER_MIN: f32 = 20.0;
pub const FILTER_MAX: f32 = 20_000.0;

/// Milliseconds for a note value at a tempo, within the delay range.
pub fn note_ms(index: i32, bpm: f32) -> f32 {
    craft_dsp::tempo::note_ms(index, bpm).clamp(MIN_DELAY_MS, MAX_DELAY_MS)
}

pub use craft_dsp::tempo::nearest_note;

fn note_param(name: &str, default: i32) -> IntParam {
    IntParam::new(name, default, IntRange::Linear { min: 0, max: NOTES.len() as i32 - 1 })
        .with_value_to_string(Arc::new(|v| NOTES[v.clamp(0, NOTES.len() as i32 - 1) as usize].0.to_owned()))
        .with_string_to_value(Arc::new(|s| {
            let s = s.trim().to_ascii_uppercase();
            NOTES.iter().position(|(n, _)| n.eq_ignore_ascii_case(&s)).map(|i| i as i32)
        }))
}

fn freq_param(name: &str, default: f32, off_at_max: bool) -> FloatParam {
    FloatParam::new(name, default, FloatRange::Skewed { min: FILTER_MIN, max: FILTER_MAX, factor: FloatRange::skew_factor(-2.0) })
        .with_value_to_string(Arc::new(move |v| {
            let off = if off_at_max { v >= FILTER_MAX * 0.999 } else { v <= FILTER_MIN * 1.001 };
            if off {
                "Off".to_owned()
            } else {
                craft_dsp::units::format_freq(v as f64)
            }
        }))
        .with_string_to_value(Arc::new(move |s| {
            if s.trim().eq_ignore_ascii_case("off") {
                Some(if off_at_max { FILTER_MAX } else { FILTER_MIN })
            } else {
                craft_dsp::units::parse_freq(s).map(|f| f as f32)
            }
        }))
}

#[derive(Params)]
pub struct BDelayParams {
    #[id = "time_ms"]
    pub time_ms: FloatParam,
    #[id = "time_note"]
    pub time_note: IntParam,
    #[id = "sync"]
    pub sync: EnumParam<SyncMode>,
    #[id = "bpm"]
    pub bpm: FloatParam,
    #[id = "feedback"]
    pub feedback: FloatParam,
    #[id = "depth"]
    pub depth: FloatParam,
    #[id = "rate_hz"]
    pub rate_hz: FloatParam,
    #[id = "rate_note"]
    pub rate_note: IntParam,
    #[id = "ping_pong"]
    pub ping_pong: BoolParam,
    #[id = "phase_l"]
    pub phase_l: BoolParam,
    #[id = "phase_r"]
    pub phase_r: BoolParam,
    #[id = "hp"]
    pub hp: FloatParam,
    #[id = "lp"]
    pub lp: FloatParam,
    #[id = "mix"]
    pub mix: FloatParam,
    #[id = "analog"]
    pub analog: EnumParam<Analog>,
    #[id = "lofi"]
    pub lofi: BoolParam,
    #[id = "output"]
    pub output: FloatParam,
    #[id = "bypass"]
    pub bypass: BoolParam,

    /// The editor window's size in this instance, saved with the project.
    #[persist = "editor-size"]
    pub window: craft_gui::window::Remembered,
}

impl Default for BDelayParams {
    fn default() -> Self {
        Self {
            window: Default::default(),
            time_ms: FloatParam::new("Delay", 250.0, FloatRange::Skewed { min: MIN_DELAY_MS, max: MAX_DELAY_MS, factor: FloatRange::skew_factor(-1.6) })
                .with_step_size(0.1)
                .with_value_to_string(Arc::new(|v| if v < 100.0 { format!("{v:.1} ms") } else { format!("{v:.0} ms") }))
                .with_string_to_value(Arc::new(|s| s.trim().trim_end_matches("ms").trim().parse().ok())),
            time_note: note_param("Delay Note", DEFAULT_NOTE),
            sync: EnumParam::new("Sync", SyncMode::Host),
            bpm: FloatParam::new("BPM", 120.0, FloatRange::Linear { min: 40.0, max: 300.0 }).with_step_size(0.1),
            feedback: FloatParam::new("Feedback", 60.0, FloatRange::Linear { min: 0.0, max: 200.0 })
                .with_smoother(SmoothingStyle::Linear(30.0))
                .with_step_size(0.1)
                .with_unit("%"),
            depth: FloatParam::new("Depth", 0.0, FloatRange::Linear { min: 0.0, max: 100.0 }).with_smoother(SmoothingStyle::Linear(30.0)).with_step_size(0.1),
            rate_hz: FloatParam::new("Rate", 0.1, FloatRange::Skewed { min: 0.1, max: 6000.0, factor: FloatRange::skew_factor(-2.6) })
                .with_value_to_string(Arc::new(|v| if v < 10.0 { format!("{v:.2} Hz") } else { craft_dsp::units::format_freq(v as f64) }))
                .with_string_to_value(Arc::new(|s| craft_dsp::units::parse_freq(s).map(|f| f as f32))),
            rate_note: note_param("Rate Note", NOTES.len() as i32 - 1),
            ping_pong: BoolParam::new("Ping Pong", false),
            phase_l: BoolParam::new("Phase L", false),
            phase_r: BoolParam::new("Phase R", false),
            hp: freq_param("HiPass", FILTER_MIN, false),
            lp: freq_param("LoPass", FILTER_MAX, true),
            mix: FloatParam::new("Dry/Wet", 100.0, FloatRange::Linear { min: 0.0, max: 100.0 }).with_smoother(SmoothingStyle::Linear(20.0)).with_step_size(0.1),
            analog: EnumParam::new("Analog", Analog::Two),
            lofi: BoolParam::new("LoFi", false),
            output: FloatParam::new("Output", 0.0, FloatRange::Linear { min: -18.0, max: 18.0 })
                .with_smoother(SmoothingStyle::Linear(20.0))
                .with_step_size(0.1)
                .with_unit(" dB"),
            bypass: BoolParam::new("Bypass", false),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn note_conversions() {
        assert_eq!(NOTES[DEFAULT_NOTE as usize].0, "1/8D");
        assert!((note_ms(12, 120.0) - 500.0).abs() < 1e-3);
        assert_eq!(nearest_note(500.0, 120.0), 12);
        assert_eq!(nearest_note(380.0, 120.0), DEFAULT_NOTE);
        // Long notes at slow tempos stay within the delay range
        assert_eq!(note_ms(20, 40.0), MAX_DELAY_MS);
    }
}
