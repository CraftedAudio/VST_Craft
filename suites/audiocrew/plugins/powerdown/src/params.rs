//! PowerDown parameters. IDs are stored in projects and presets: never change one after release.

use audiocrew_dsp::stop::Settings;
use nice_plug::prelude::*;
use std::sync::Arc;

/// Stop, Start and Backspin lengths, in the order of `stop::LENGTHS`. Never reorder.
#[derive(Enum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum Length {
    Instant,
    #[name = "1/32"]
    ThirtySecond,
    #[name = "1/16 T"]
    SixteenthTriplet,
    #[name = "1/16"]
    Sixteenth,
    #[name = "1/8 T"]
    EighthTriplet,
    #[name = "1/16 D"]
    SixteenthDotted,
    #[name = "1/8"]
    Eighth,
    #[name = "1/4 T"]
    QuarterTriplet,
    #[name = "1/8 D"]
    EighthDotted,
    #[name = "1/4"]
    Quarter,
    #[name = "1/2 T"]
    HalfTriplet,
    #[name = "1/4 D"]
    QuarterDotted,
    #[name = "1/2"]
    Half,
    #[name = "1/2 D"]
    HalfDotted,
    #[name = "1 Bar"]
    Bar1,
    #[name = "2 Bars"]
    Bar2,
    #[name = "4 Bars"]
    Bar4,
    #[name = "8 Bars"]
    Bar8,
}

#[derive(Enum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    Classic,
    Modern,
    Loop,
}

/// Modern mode's segments, in the order of `stop::SEGMENTS`.
#[derive(Enum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum Segment {
    #[name = "1/32"]
    ThirtySecond,
    #[name = "1/16"]
    Sixteenth,
    #[name = "1/8"]
    Eighth,
    #[name = "1/4"]
    Quarter,
    #[name = "1/2"]
    Half,
    #[name = "1 Bar"]
    Bar1,
    Auto,
}

/// Loop mode's slices, in the order of `stop::LOOPS`.
#[derive(Enum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum LoopLen {
    #[name = "1/32"]
    ThirtySecond,
    #[name = "1/16 T"]
    SixteenthTriplet,
    #[name = "1/16"]
    Sixteenth,
    #[name = "1/8 T"]
    EighthTriplet,
    #[name = "1/8"]
    Eighth,
    #[name = "1/4"]
    Quarter,
    #[name = "1/2"]
    Half,
    #[name = "1 Bar"]
    Bar1,
}

fn pct(name: &str, default: f32) -> FloatParam {
    FloatParam::new(name, default, FloatRange::Linear { min: 0.0, max: 100.0 })
        .with_step_size(0.1)
        .with_smoother(SmoothingStyle::Linear(20.0))
        .with_value_to_string(Arc::new(|v| format!("{v:.0} %")))
        .with_string_to_value(Arc::new(audiocrew_kit::parse_pct))
}

#[derive(Params)]
pub struct PowerParams {
    /// The editor window's size in this instance, saved with the project.
    #[persist = "editor-size"]
    pub window: craft_gui::window::Remembered,

    /// The playback speed control, 0..100 %. The Stop button and the spring-back move it.
    #[id = "pitch"]
    pub pitch: FloatParam,
    #[id = "lock"]
    pub lock: BoolParam,
    /// -100..100: negative sharper stops, positive more gradual.
    #[id = "shape"]
    pub shape: FloatParam,
    #[id = "mode"]
    pub mode: EnumParam<Mode>,
    #[id = "segment"]
    pub segment: EnumParam<Segment>,
    #[id = "loop"]
    pub loop_len: EnumParam<LoopLen>,
    #[id = "loop_free"]
    pub loop_free: BoolParam,
    #[id = "stop_len"]
    pub stop_len: EnumParam<Length>,
    #[id = "start_len"]
    pub start_len: EnumParam<Length>,
    /// Held: the audio spins backwards.
    #[id = "spin"]
    pub spin: BoolParam,
    #[id = "spin_len"]
    pub spin_len: EnumParam<Length>,
    #[id = "spin_speed"]
    pub spin_speed: FloatParam,
    #[id = "mix"]
    pub mix: FloatParam,
    #[id = "low_cut"]
    pub low_cut: FloatParam,
    #[id = "tape"]
    pub tape: FloatParam,
    #[id = "reserve"]
    pub reserve: BoolParam,
}

impl Default for PowerParams {
    fn default() -> Self {
        Self {
            window: Default::default(),
            pitch: FloatParam::new("Pitch", 100.0, FloatRange::Linear { min: 0.0, max: 100.0 })
                .with_step_size(0.01)
                .with_smoother(SmoothingStyle::Linear(8.0))
                .with_value_to_string(Arc::new(|v| format!("{v:.1} %")))
                .with_string_to_value(Arc::new(audiocrew_kit::parse_pct)),
            lock: BoolParam::new("Lock", false),
            shape: FloatParam::new("Shape", 0.0, FloatRange::Linear { min: -100.0, max: 100.0 })
                .with_step_size(1.0)
                .with_value_to_string(Arc::new(|v| if v.abs() < 0.5 { "Off".into() } else { format!("{v:+.0}") }))
                .with_string_to_value(Arc::new(|s| {
                    let t = s.trim();
                    if t.eq_ignore_ascii_case("off") {
                        Some(0.0)
                    } else {
                        t.trim_start_matches('+').parse().ok()
                    }
                })),
            mode: EnumParam::new("Mode", Mode::Classic),
            segment: EnumParam::new("Segment", Segment::Sixteenth),
            loop_len: EnumParam::new("Loop Length", LoopLen::Eighth),
            loop_free: BoolParam::new("Loop Free", false),
            stop_len: EnumParam::new("Stop Length", Length::Quarter),
            start_len: EnumParam::new("Start Length", Length::Instant),
            spin: BoolParam::new("Backspin", false),
            spin_len: EnumParam::new("Backspin Length", Length::Eighth),
            spin_speed: FloatParam::new("Backspin Speed", 2.0, FloatRange::Linear { min: 1.0, max: 4.0 })
                .with_step_size(0.01)
                .with_value_to_string(Arc::new(|v| format!("{v:.1}x")))
                .with_string_to_value(Arc::new(|s| s.trim().trim_end_matches(['x', 'X']).trim().parse().ok())),
            mix: pct("Mix", 100.0),
            low_cut: pct("Low Cut", 0.0),
            tape: pct("Tape", 0.0),
            reserve: BoolParam::new("Reserve Latency", false).non_automatable(),
        }
    }
}

impl PowerParams {
    /// The engine settings; `step` advances the smoothers (0 = current values).
    pub fn settings(&self, step: u32) -> Settings {
        let f = |p: &FloatParam| if step > 0 { p.smoothed.next_step(step) } else { p.value() };
        Settings {
            shape: self.shape.value() / 100.0,
            mode: self.mode.value().to_index() as u8,
            segment: self.segment.value().to_index(),
            loop_index: self.loop_len.value().to_index(),
            free: self.loop_free.value(),
            spin: self.spin.value(),
            spin_len: self.spin_len.value().to_index(),
            spin_speed: self.spin_speed.value(),
            mix: f(&self.mix) / 100.0,
            low_cut: f(&self.low_cut) / 100.0,
            tape: f(&self.tape) / 100.0,
            reserve: self.reserve.value(),
        }
    }
}
