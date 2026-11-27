//! EraVerb parameters. Parameter IDs are stored in projects and presets: never change one after
//! release. They follow the spec's preset key names (`Mix`, `PreDelay`, `Decay`, ...), so preset
//! files read naturally when shared.

use folkvang_dsp::vintage::color::Color;
use nice_plug::prelude::*;
use std::sync::{Arc, RwLock};

/// The reverb modes, in the order of `folkvang_dsp::vintage::modes::MODES`. Never reorder:
/// projects store the index.
#[derive(Enum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    #[id = "concert_hall"]
    #[name = "Concert Hall"]
    ConcertHall,
    #[id = "bright_hall"]
    #[name = "Bright Hall"]
    BrightHall,
    #[id = "plate"]
    #[name = "Plate"]
    Plate,
    #[id = "room"]
    #[name = "Room"]
    Room,
    #[id = "chamber"]
    #[name = "Chamber"]
    Chamber,
    #[id = "scatter_space"]
    #[name = "Scatter Space"]
    ScatterSpace,
    #[id = "swirl_space"]
    #[name = "Swirl Space"]
    SwirlSpace,
    #[id = "ambience"]
    #[name = "Ambience"]
    Ambience,
    #[id = "cloister"]
    #[name = "Cloister"]
    Cloister,
    #[id = "grit_hall"]
    #[name = "Grit Hall"]
    GritHall,
    #[id = "grit_plate"]
    #[name = "Grit Plate"]
    GritPlate,
    #[id = "silk_plate"]
    #[name = "Silk Plate"]
    SilkPlate,
    #[id = "silk_room"]
    #[name = "Silk Room"]
    SilkRoom,
    #[id = "silk_space"]
    #[name = "Silk Space"]
    SilkSpace,
    #[id = "nonlinear"]
    #[name = "Nonlinear"]
    Nonlinear,
    #[id = "warp_hall"]
    #[name = "Warp Hall"]
    WarpHall,
    #[id = "warp_chamber"]
    #[name = "Warp Chamber"]
    WarpChamber,
    #[id = "warp_clear"]
    #[name = "Warp Clear"]
    WarpClear,
    #[id = "cathedral"]
    #[name = "Cathedral"]
    Cathedral,
    #[id = "grand_room"]
    #[name = "Grand Room"]
    GrandRoom,
    #[id = "classic_chamber"]
    #[name = "Classic Chamber"]
    ClassicChamber,
    #[id = "classic_hall"]
    #[name = "Classic Hall"]
    ClassicHall,
}

/// The era coloration.
#[derive(Enum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum Era {
    #[id = "1970s"]
    #[name = "1970s"]
    Seventies,
    #[id = "1980s"]
    #[name = "1980s"]
    Eighties,
    #[id = "now"]
    #[name = "Now"]
    Now,
}

impl Era {
    pub fn color(self) -> Color {
        match self {
            Era::Seventies => Color::Seventies,
            Era::Eighties => Color::Eighties,
            Era::Now => Color::Now,
        }
    }

    pub fn theme(self) -> folkvang_kit::theme::Era {
        match self {
            Era::Seventies => folkvang_kit::theme::Era::Seventies,
            Era::Eighties => folkvang_kit::theme::Era::Eighties,
            Era::Now => folkvang_kit::theme::Era::Now,
        }
    }
}

#[derive(Params)]
pub struct EraVerbParams {
    #[id = "Mix"]
    pub mix: FloatParam,
    #[id = "PreDelay"]
    pub predelay: FloatParam,
    #[id = "Decay"]
    pub decay: FloatParam,
    #[id = "Size"]
    pub size: FloatParam,
    #[id = "Attack"]
    pub attack: FloatParam,
    #[id = "EarlyDiffusion"]
    pub early: FloatParam,
    #[id = "LateDiffusion"]
    pub late: FloatParam,
    #[id = "BassMult"]
    pub bass_mult: FloatParam,
    #[id = "BassXover"]
    pub bass_xover: FloatParam,
    #[id = "HighShelf"]
    pub high_shelf: FloatParam,
    #[id = "HighFreq"]
    pub high_freq: FloatParam,
    #[id = "ModRate"]
    pub mod_rate: FloatParam,
    #[id = "ModDepth"]
    pub mod_depth: FloatParam,
    #[id = "HighCut"]
    pub high_cut: FloatParam,
    #[id = "LowCut"]
    pub low_cut: FloatParam,
    #[id = "ColorMode"]
    pub color: EnumParam<Era>,
    #[id = "ReverbMode"]
    pub mode: EnumParam<Mode>,
    #[id = "Ducking"]
    pub ducking: FloatParam,
    #[id = "DuckRelease"]
    pub duck_release: FloatParam,
    /// Level of the reverb signal (the dry signal is not affected).
    #[id = "Output"]
    pub output: FloatParam,
    #[id = "Bypass"]
    pub bypass: BoolParam,

    /// The editor window's size in this instance, saved with the project.
    #[persist = "editor-size"]
    pub window: craft_gui::window::Remembered,
    /// The editor theme ("era", "light" or "dark"); empty until chosen, then the last theme
    /// chosen in any instance is used.
    #[persist = "theme"]
    pub theme: Arc<RwLock<String>>,
}

fn percent(name: &str, default: f32) -> FloatParam {
    FloatParam::new(name, default, FloatRange::Linear { min: 0.0, max: 100.0 })
        .with_smoother(SmoothingStyle::Linear(30.0))
        .with_unit(" %")
        .with_value_to_string(Arc::new(|v| format!("{v:.1}")))
        .with_string_to_value(Arc::new(|s| s.trim().trim_end_matches('%').trim().parse().ok()))
}

fn hz(name: &str, default: f32, min: f32, max: f32) -> FloatParam {
    FloatParam::new(name, default, FloatRange::Skewed { min, max, factor: FloatRange::skew_factor(-2.0) })
        .with_smoother(SmoothingStyle::Logarithmic(30.0))
        .with_value_to_string(Arc::new(|v| craft_dsp::units::format_freq(v as f64)))
        .with_string_to_value(Arc::new(|s| craft_dsp::units::parse_freq(s).map(|v| v as f32)))
}

fn seconds_string(v: f32) -> String {
    if v < 10.0 {
        format!("{v:.2} s")
    } else {
        format!("{v:.1} s")
    }
}

fn parse_number(s: &str) -> Option<f32> {
    let t = s.trim().to_lowercase();
    let t = t.trim_end_matches(|c: char| c.is_alphabetic() || c.is_whitespace());
    t.parse().ok()
}

impl Default for EraVerbParams {
    fn default() -> Self {
        Self {
            window: Default::default(),
            theme: Arc::new(RwLock::new(String::new())),
            mix: percent("Mix", 50.0),
            predelay: FloatParam::new("PreDelay", 20.0, FloatRange::Skewed { min: 0.0, max: 500.0, factor: FloatRange::skew_factor(-1.5) })
                .with_smoother(SmoothingStyle::Linear(40.0))
                .with_value_to_string(Arc::new(|v| format!("{v:.1} ms")))
                .with_string_to_value(Arc::new(|s| {
                    let lower = s.trim().to_lowercase();
                    if lower.ends_with('s') && !lower.ends_with("ms") {
                        parse_number(&lower).map(|v| v * 1000.0)
                    } else {
                        parse_number(&lower)
                    }
                })),
            decay: FloatParam::new("Decay", 2.0, FloatRange::Skewed { min: 0.2, max: 70.0, factor: FloatRange::skew_factor(-2.2) })
                .with_smoother(SmoothingStyle::Logarithmic(50.0))
                .with_value_to_string(Arc::new(seconds_string))
                .with_string_to_value(Arc::new(|s| {
                    let lower = s.trim().to_lowercase();
                    if lower.ends_with("ms") {
                        parse_number(&lower).map(|v| v / 1000.0)
                    } else {
                        parse_number(&lower)
                    }
                })),
            size: percent("Size", 50.0),
            attack: percent("Attack", 50.0),
            early: percent("Early Diffusion", 70.0),
            late: percent("Late Diffusion", 70.0),
            bass_mult: FloatParam::new("Bass Mult", 1.0, FloatRange::Skewed { min: 0.25, max: 4.0, factor: 0.5 })
                .with_smoother(SmoothingStyle::Logarithmic(50.0))
                .with_value_to_string(Arc::new(|v| format!("{v:.2}x")))
                .with_string_to_value(Arc::new(|s| parse_number(s.trim().trim_end_matches(['x', 'X'])))),
            bass_xover: hz("Bass Xover", 500.0, 50.0, 1500.0),
            high_shelf: FloatParam::new("High Shelf", -6.0, FloatRange::Linear { min: -24.0, max: 0.0 })
                .with_smoother(SmoothingStyle::Linear(50.0))
                .with_step_size(0.1)
                .with_value_to_string(Arc::new(|v| format!("{v:.1} dB")))
                .with_string_to_value(Arc::new(|s| craft_dsp::units::parse_db(s).map(|v| v as f32))),
            high_freq: hz("High Freq", 4_000.0, 1_000.0, 20_000.0),
            mod_rate: FloatParam::new("Mod Rate", 0.8, FloatRange::Skewed { min: 0.01, max: 10.0, factor: FloatRange::skew_factor(-2.5) })
                .with_smoother(SmoothingStyle::Logarithmic(50.0))
                .with_value_to_string(Arc::new(|v| if v < 1.0 { format!("{v:.3} Hz") } else { format!("{v:.2} Hz") }))
                .with_string_to_value(Arc::new(parse_number)),
            mod_depth: percent("Mod Depth", 40.0),
            high_cut: hz("High Cut", 12_000.0, 200.0, 20_000.0),
            low_cut: hz("Low Cut", 20.0, 10.0, 2_000.0),
            color: EnumParam::new("Color", Era::Now),
            mode: EnumParam::new("Mode", Mode::ConcertHall),
            ducking: percent("Ducking", 0.0),
            duck_release: FloatParam::new("Duck Release", 250.0, FloatRange::Skewed { min: 20.0, max: 2000.0, factor: FloatRange::skew_factor(-1.5) })
                .with_smoother(SmoothingStyle::Linear(30.0))
                .with_value_to_string(Arc::new(|v| format!("{v:.0} ms")))
                .with_string_to_value(Arc::new(parse_number)),
            output: FloatParam::new("Output", 0.0, FloatRange::Linear { min: -24.0, max: 12.0 })
                .with_smoother(SmoothingStyle::Linear(30.0))
                .with_step_size(0.1)
                .with_value_to_string(Arc::new(|v| format!("{v:+.1} dB")))
                .with_string_to_value(Arc::new(|s| craft_dsp::units::parse_db(s).map(|v| v as f32))),
            bypass: BoolParam::new("Bypass", false).make_bypass(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use folkvang_dsp::vintage::modes::MODES;

    #[test]
    fn mode_names_match_the_engine() {
        assert_eq!(Mode::variants().len(), MODES.len());
        for (i, def) in MODES.iter().enumerate() {
            assert_eq!(Mode::variants()[i], def.name);
            assert_eq!(Mode::from_index(i).to_index(), i);
        }
    }
}
