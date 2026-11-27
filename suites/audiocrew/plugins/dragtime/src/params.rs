//! DragTime parameters. IDs are stored in projects and presets: never change one after release.

use audiocrew_dsp::drag::{self, Settings};
use craft_dsp::units;
use nice_plug::prelude::*;
use std::sync::Arc;

/// Loop lengths, in the order of `drag::LOOPS`. Never reorder: projects store the index.
#[derive(Enum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum LoopLen {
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
    #[name = "2 Bars"]
    Bar2,
    #[name = "4 Bars"]
    Bar4,
    #[name = "8 Bars"]
    Bar8,
}

/// Slowdown, in the order of `drag::MODES`.
#[derive(Enum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    #[name = "1.5x"]
    X15,
    #[name = "2x"]
    X2,
    #[name = "3x"]
    X3,
    #[name = "4x"]
    X4,
    #[name = "8x"]
    X8,
}

/// Fade lengths, in the order of `drag::FADES`.
#[derive(Enum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fade {
    Instant,
    Fast,
    #[name = "1/16"]
    F16,
    #[name = "1/8"]
    F8,
    #[name = "1/4"]
    F4,
    #[name = "1/2"]
    F2,
    #[name = "1 Bar"]
    Bar1,
    #[name = "2 Bars"]
    Bar2,
    #[name = "4 Bars"]
    Bar4,
    #[name = "8 Bars"]
    Bar8,
    #[name = "16 Bars"]
    Bar16,
}

#[derive(Enum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum Quantize {
    Off,
    Beat,
    Bar,
}

fn hz(name: &str, default: f32) -> FloatParam {
    FloatParam::new(name, default, FloatRange::Skewed { min: 20.0, max: 20000.0, factor: FloatRange::skew_factor(-2.0) })
        .with_value_to_string(Arc::new(|v| units::format_freq(v as f64)))
        .with_string_to_value(Arc::new(|s| units::parse_freq(s).map(|v| v as f32)))
}

fn pct(name: &str, default: f32) -> FloatParam {
    FloatParam::new(name, default, FloatRange::Linear { min: 0.0, max: 100.0 })
        .with_step_size(0.1)
        .with_smoother(SmoothingStyle::Linear(20.0))
        .with_value_to_string(Arc::new(|v| format!("{v:.0} %")))
        .with_string_to_value(Arc::new(audiocrew_kit::parse_pct))
}

#[derive(Params)]
pub struct DragParams {
    /// The editor window's size in this instance, saved with the project.
    #[persist = "editor-size"]
    pub window: craft_gui::window::Remembered,

    #[id = "power"]
    pub power: BoolParam,
    #[id = "loop"]
    pub loop_len: EnumParam<LoopLen>,
    #[id = "mode"]
    pub mode: EnumParam<Mode>,
    /// -100..100: anticlockwise Perc and FX, clockwise Sustain and Swell.
    #[id = "smooth"]
    pub smooth: FloatParam,
    #[id = "band_lo"]
    pub band_lo: FloatParam,
    #[id = "band_hi"]
    pub band_hi: FloatParam,
    #[id = "band_solo"]
    pub band_solo: BoolParam,
    #[id = "fade_in"]
    pub fade_in: EnumParam<Fade>,
    #[id = "fade_out"]
    pub fade_out: EnumParam<Fade>,
    #[id = "mix"]
    pub mix: FloatParam,
    #[id = "quantize"]
    pub quantize: EnumParam<Quantize>,
    #[id = "tape"]
    pub tape: FloatParam,
}

impl Default for DragParams {
    fn default() -> Self {
        Self {
            window: Default::default(),
            power: BoolParam::new("Power", true),
            loop_len: EnumParam::new("Loop", LoopLen::Bar1),
            mode: EnumParam::new("Mode", Mode::X2),
            smooth: FloatParam::new("Smooth", drag::smooth_value(4.4), FloatRange::Linear { min: -100.0, max: 100.0 })
                .with_step_size(0.01)
                .with_value_to_string(Arc::new(|v| {
                    let ms = drag::smooth_ms(v);
                    let label = drag::smooth_label(v);
                    if label == "Off" {
                        "Off".into()
                    } else if ms < 10.0 {
                        format!("{label} {ms:.1} ms")
                    } else {
                        format!("{label} {ms:.0} ms")
                    }
                }))
                .with_string_to_value(Arc::new(|s| {
                    let t = s.trim().to_ascii_lowercase();
                    if t == "off" {
                        return Some(0.0);
                    }
                    let neg = t.starts_with('-') || t.starts_with("perc") || t.starts_with("fx");
                    let num: String = t.chars().filter(|c| c.is_ascii_digit() || *c == '.').collect();
                    let ms: f32 = num.parse().ok()?;
                    let v = drag::smooth_value(ms.min(1000.0));
                    Some(if neg { -v } else { v })
                })),
            band_lo: hz("Band Low", 20.0),
            band_hi: hz("Band High", 20000.0),
            band_solo: BoolParam::new("Band Solo", false),
            fade_in: EnumParam::new("Fade In", Fade::Fast),
            fade_out: EnumParam::new("Fade Out", Fade::Fast),
            mix: pct("Mix", 100.0),
            quantize: EnumParam::new("Power Quantize", Quantize::Off),
            tape: pct("Tape", 0.0),
        }
    }
}

impl DragParams {
    /// The engine settings; `step` advances the smoothers (0 = current values).
    pub fn settings(&self, step: u32) -> Settings {
        let f = |p: &FloatParam| if step > 0 { p.smoothed.next_step(step) } else { p.value() };
        Settings {
            power: self.power.value(),
            loop_index: self.loop_len.value().to_index(),
            mode_index: self.mode.value().to_index(),
            smooth: self.smooth.value(),
            lo_hz: self.band_lo.value(),
            hi_hz: self.band_hi.value().max(self.band_lo.value() * 1.05),
            solo: self.band_solo.value(),
            fade_in: self.fade_in.value().to_index(),
            fade_out: self.fade_out.value().to_index(),
            mix: f(&self.mix) / 100.0,
            quantize: self.quantize.value().to_index() as u8,
            tape: f(&self.tape) / 100.0,
        }
    }
}
