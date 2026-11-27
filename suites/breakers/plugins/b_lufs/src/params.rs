//! B-LUFS parameters. Parameter IDs are stored in projects and presets: never change one
//! after release.

use breakers_dsp::loudness::{self as meter, MeterSettings, ST_MAX_RANGE, ST_MIN_RANGE, TARGET_RANGE, TP_MAX_RANGE};
use nice_plug::prelude::*;
use serde::{Deserialize, Serialize};
use std::sync::{Arc, RwLock};

#[derive(Enum, Debug, Clone, Copy, PartialEq)]
pub enum Method {
    #[name = "EBU"]
    Ebu,
    #[name = "LM1"]
    Lm1,
    #[name = "DIAL"]
    Dial,
}

impl Method {
    pub fn meter(self) -> meter::Method {
        match self {
            Method::Ebu => meter::Method::Ebu,
            Method::Lm1 => meter::Method::Lm1,
            Method::Dial => meter::Method::Dial,
        }
    }
}

/// Which channels are measured (the editor offers the ones the track's layout has).
#[derive(Enum, Debug, Clone, Copy, PartialEq)]
pub enum ChannelSel {
    All,
    #[name = "L+R"]
    LeftRight,
    Left,
    Right,
    Center,
    #[name = "LFE"]
    Lfe,
    #[name = "Ls+Rs"]
    Surrounds,
}

impl ChannelSel {
    pub const ALL: [ChannelSel; 7] = [ChannelSel::All, ChannelSel::LeftRight, ChannelSel::Left, ChannelSel::Right, ChannelSel::Center, ChannelSel::Lfe, ChannelSel::Surrounds];

    pub fn meter(self) -> meter::Channels {
        match self {
            ChannelSel::All => meter::Channels::All,
            ChannelSel::LeftRight => meter::Channels::LeftRight,
            ChannelSel::Left => meter::Channels::Left,
            ChannelSel::Right => meter::Channels::Right,
            ChannelSel::Center => meter::Channels::Center,
            ChannelSel::Lfe => meter::Channels::Lfe,
            ChannelSel::Surrounds => meter::Channels::Surrounds,
        }
    }

    /// The name shown for a layout: "All" is the layout's own name.
    pub fn label(self, layout: usize) -> &'static str {
        match (self, layout) {
            (ChannelSel::All, 1) => "Mono",
            (ChannelSel::All, 2) => "Stereo",
            (ChannelSel::All, 5) => "5.0",
            (ChannelSel::All, 6) => "5.1",
            (ChannelSel::All, _) => "All",
            (ChannelSel::LeftRight, _) => "L+R",
            (ChannelSel::Left, _) => "Left",
            (ChannelSel::Right, _) => "Right",
            (ChannelSel::Center, _) => "Center",
            (ChannelSel::Lfe, _) => "LFE",
            (ChannelSel::Surrounds, _) => "Ls+Rs",
        }
    }
}

#[derive(Enum, Debug, Clone, Copy, PartialEq)]
pub enum WeightingSel {
    #[name = "ITU-R BS.1770"]
    K,
    #[name = "Leq(A)"]
    A,
    #[name = "Leq(B)"]
    B,
    #[name = "Leq(C)"]
    C,
    #[name = "Leq(M)"]
    M,
    #[name = "None"]
    Flat,
}

impl WeightingSel {
    pub fn meter(self) -> meter::Weighting {
        match self {
            WeightingSel::K => meter::Weighting::K,
            WeightingSel::A => meter::Weighting::A,
            WeightingSel::B => meter::Weighting::B,
            WeightingSel::C => meter::Weighting::C,
            WeightingSel::M => meter::Weighting::M,
            WeightingSel::Flat => meter::Weighting::Flat,
        }
    }
}

/// The Short Term window in LM1 and DIAL modes.
#[derive(Enum, Debug, Clone, Copy, PartialEq)]
pub enum ShortTime {
    #[name = "400 ms"]
    Ms400,
    #[name = "1 sec"]
    S1,
    #[name = "2 sec"]
    S2,
    #[name = "3 sec"]
    S3,
    #[name = "10 sec"]
    S10,
    #[name = "30 sec"]
    S30,
    #[name = "1 min"]
    M1,
    #[name = "2 min"]
    M2,
}

impl ShortTime {
    pub fn seconds(self) -> f32 {
        match self {
            ShortTime::Ms400 => 0.4,
            ShortTime::S1 => 1.0,
            ShortTime::S2 => 2.0,
            ShortTime::S3 => 3.0,
            ShortTime::S10 => 10.0,
            ShortTime::S30 => 30.0,
            ShortTime::M1 => 60.0,
            ShortTime::M2 => 120.0,
        }
    }
}

#[derive(Enum, Debug, Clone, Copy, PartialEq)]
pub enum Slope {
    #[name = "12 dB/oct"]
    Steep,
    #[name = "6 dB/oct"]
    Gentle,
}

/// The Momentary bar's scale: absolute (LUFS, LKFS) or relative to the Target (LU), 18 or 9 LU
/// either side.
#[derive(Enum, Debug, Clone, Copy, PartialEq)]
pub enum MomentaryScale {
    #[name = "LKFS"]
    Lkfs,
    #[name = "LU 18 dB"]
    Lu18,
    #[name = "LUFS 18 dB"]
    Lufs18,
    #[name = "LU 9 dB"]
    Lu9,
    #[name = "LUFS 9 dB"]
    Lufs9,
}

impl MomentaryScale {
    /// The span of the bar (absolute, or relative to the Target) and whether it's relative.
    pub fn span(self) -> (f32, f32, bool) {
        match self {
            MomentaryScale::Lkfs | MomentaryScale::Lufs18 => (-54.0, -6.0, false),
            MomentaryScale::Lu18 => (-31.0, 17.0, true),
            MomentaryScale::Lu9 => (-18.0, 9.0, true),
            MomentaryScale::Lufs9 => (-41.0, -14.0, false),
        }
    }
}

/// Editor state saved with the project.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct View {
    /// The settings panel is open (otherwise the history graph takes its place).
    pub settings: bool,
    /// The history graph's span: index into [`HISTORY_SPANS`].
    pub span: usize,
}

impl Default for View {
    fn default() -> Self {
        Self { settings: true, span: 0 }
    }
}

/// History graph spans (minutes).
pub const HISTORY_SPANS: [u32; 3] = [1, 5, 15];

/// The value at the far end of a range that reads Off.
pub const ST_MAX_OFF: f32 = ST_MAX_RANGE.1 + 1.0;
pub const ST_MIN_OFF: f32 = ST_MIN_RANGE.0 - 1.0;
pub const TARGET_OFF: f32 = TARGET_RANGE.0 - 1.0;

#[derive(Params)]
pub struct BLUFSParams {
    #[id = "method"]
    pub method: EnumParam<Method>,
    #[id = "channels"]
    pub channels: EnumParam<ChannelSel>,
    #[id = "weighting"]
    pub weighting: EnumParam<WeightingSel>,
    #[id = "short_time"]
    pub short_time: EnumParam<ShortTime>,
    /// Short Term Max: Off at the top of the range.
    #[id = "st_max"]
    pub st_max: FloatParam,
    /// Short Term Min: Off at the bottom of the range.
    #[id = "st_min"]
    pub st_min: FloatParam,
    #[id = "tp_max"]
    pub tp_max: FloatParam,
    /// Target: Off at the bottom of the range.
    #[id = "target"]
    pub target: FloatParam,
    #[id = "lpf_on"]
    pub lpf_on: BoolParam,
    #[id = "lpf_freq"]
    pub lpf_freq: FloatParam,
    #[id = "lpf_slope"]
    pub lpf_slope: EnumParam<Slope>,
    #[id = "hpf_on"]
    pub hpf_on: BoolParam,
    #[id = "hpf_freq"]
    pub hpf_freq: FloatParam,
    #[id = "hpf_slope"]
    pub hpf_slope: EnumParam<Slope>,
    #[id = "mom_scale"]
    pub mom_scale: EnumParam<MomentaryScale>,
    /// Measurement Play (on) or Pause.
    #[id = "measure"]
    pub measure: BoolParam,
    /// Measure only while the host's transport is running.
    #[id = "follow"]
    pub follow: BoolParam,
    /// Not on the panel: steps to Over (+1) or Under (-1) while a Short Term warning is lit, so
    /// the host can record when they happened.
    #[id = "warning"]
    pub warning: IntParam,

    #[persist = "view"]
    pub view: Arc<RwLock<View>>,

    /// The editor window's size in this instance, saved with the project.
    #[persist = "editor-size"]
    pub window: craft_gui::window::Remembered,
}

fn level(name: &str, default: f32, (min, max): (f32, f32), off: Option<f32>) -> FloatParam {
    let (lo, hi) = match off {
        Some(o) if o < min => (o, max),
        Some(o) => (min, o),
        None => (min, max),
    };
    FloatParam::new(name, default, FloatRange::Linear { min: lo, max: hi })
        .with_step_size(0.1)
        .with_value_to_string(Arc::new(move |v| if off.is_some_and(|o| (v - o).abs() < 0.05) { "Off".to_owned() } else { format!("{v:.1}") }))
        .with_string_to_value(Arc::new(move |s| {
            let s = s.trim();
            if s.eq_ignore_ascii_case("off") {
                off
            } else {
                s.trim_end_matches(|c: char| c.is_alphabetic() || c.is_whitespace()).parse().ok()
            }
        }))
}

fn freq(name: &str, default: f32, min: f32, max: f32) -> FloatParam {
    FloatParam::new(name, default, FloatRange::Skewed { min, max, factor: FloatRange::skew_factor(-1.0) })
        .with_unit(" Hz")
        .with_value_to_string(formatters::v2s_f32_hz_then_khz(1))
        .with_string_to_value(formatters::s2v_f32_hz_then_khz())
}

impl BLUFSParams {
    /// The meter settings. Warning limits come out in the weighting's units (Leq(M) reads in dB
    /// SPL).
    pub fn settings(&self) -> MeterSettings {
        let weighting = self.weighting.value().meter();
        let filter = |on: &BoolParam, f: &FloatParam, slope: &EnumParam<Slope>| on.value().then(|| (f.value(), slope.value() == Slope::Steep));
        MeterSettings {
            method: self.method.value().meter(),
            weighting,
            channels: self.channels.value().meter(),
            short_s: self.short_time.value().seconds(),
            hpf: filter(&self.hpf_on, &self.hpf_freq, &self.hpf_slope),
            lpf: filter(&self.lpf_on, &self.lpf_freq, &self.lpf_slope),
            st_max: self.st_max().map(|v| meter::st_max_in(v, weighting)),
            st_min: self.st_min().map(|v| meter::st_min_in(v, weighting)),
            tp_max: self.tp_max.value(),
        }
    }

    /// The settings with Off as `None` (on the LUFS scale).
    pub fn st_max(&self) -> Option<f32> {
        let v = self.st_max.value();
        (v < ST_MAX_OFF - 0.05).then_some(v)
    }

    pub fn st_min(&self) -> Option<f32> {
        let v = self.st_min.value();
        (v > ST_MIN_OFF + 0.05).then_some(v)
    }

    pub fn target(&self) -> Option<f32> {
        let v = self.target.value();
        (v > TARGET_OFF + 0.05).then_some(v)
    }
}

impl Default for BLUFSParams {
    fn default() -> Self {
        Self {
            window: Default::default(),
            method: EnumParam::new("Method", Method::Ebu),
            channels: EnumParam::new("Channel", ChannelSel::All),
            weighting: EnumParam::new("Weighting", WeightingSel::K),
            short_time: EnumParam::new("Short Time", ShortTime::S10),
            st_max: level("Short Term Max", -18.0, ST_MAX_RANGE, Some(ST_MAX_OFF)),
            st_min: level("Short Term Min", -31.0, ST_MIN_RANGE, Some(ST_MIN_OFF)),
            tp_max: level("True Peak Max", -2.0, TP_MAX_RANGE, None).with_unit(" dBTP"),
            target: level("Target", -24.0, TARGET_RANGE, Some(TARGET_OFF)),
            lpf_on: BoolParam::new("LPF", false),
            lpf_freq: freq("LPF Frequency", 10_000.0, 2000.0, 18_000.0),
            lpf_slope: EnumParam::new("LPF Slope", Slope::Steep),
            hpf_on: BoolParam::new("HPF", false),
            hpf_freq: freq("HPF Frequency", 120.0, 20.0, 2000.0),
            hpf_slope: EnumParam::new("HPF Slope", Slope::Steep),
            mom_scale: EnumParam::new("Momentary Scale", MomentaryScale::Lufs18),
            measure: BoolParam::new("Measure", true),
            follow: BoolParam::new("Follow Transport", true),
            warning: IntParam::new("Automation Warning", 0, IntRange::Linear { min: -1, max: 1 }).with_value_to_string(Arc::new(|v| match v {
                1 => "Over".to_owned(),
                -1 => "Under".to_owned(),
                _ => "OK".to_owned(),
            })),
            view: Arc::new(RwLock::new(View::default())),
        }
    }
}
