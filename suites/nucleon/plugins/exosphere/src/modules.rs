//! Parameter sets of the modules and their conversion into DSP settings.

use crate::params::*;
use nice_plug::prelude::*;
use nucleon_dsp as dsp;
use std::sync::Arc;

// ------------------------------------------------------------------------------------------
// Equalizer
// ------------------------------------------------------------------------------------------

#[derive(Enum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum EqShapeParam {
    #[id = "bell"]
    Bell,
    #[id = "propq"]
    #[name = "Proportional Q"]
    ProportionalQ,
    #[id = "bandshelf"]
    #[name = "Band Shelf"]
    BandShelf,
    #[id = "ls"]
    #[name = "Low Shelf"]
    LowShelf,
    #[id = "ls_gentle"]
    #[name = "Low Shelf Gentle"]
    LowShelfGentle,
    #[id = "ls_vintage"]
    #[name = "Low Shelf Vintage"]
    LowShelfVintage,
    #[id = "ls_res"]
    #[name = "Low Shelf Resonant"]
    LowShelfResonant,
    #[id = "hs"]
    #[name = "High Shelf"]
    HighShelf,
    #[id = "hs_gentle"]
    #[name = "High Shelf Gentle"]
    HighShelfGentle,
    #[id = "hs_vintage"]
    #[name = "High Shelf Vintage"]
    HighShelfVintage,
    #[id = "hs_res"]
    #[name = "High Shelf Resonant"]
    HighShelfResonant,
    #[id = "lc"]
    #[name = "Low Cut"]
    LowCut,
    #[id = "lc_res"]
    #[name = "Low Cut Resonant"]
    LowCutResonant,
    #[id = "lc_brick"]
    #[name = "Low Cut Brickwall"]
    LowCutBrickwall,
    #[id = "hc"]
    #[name = "High Cut"]
    HighCut,
    #[id = "hc_res"]
    #[name = "High Cut Resonant"]
    HighCutResonant,
    #[id = "hc_brick"]
    #[name = "High Cut Brickwall"]
    HighCutBrickwall,
    #[id = "s_bell"]
    #[name = "Surgical Bell"]
    SurgicalBell,
    #[id = "s_ls"]
    #[name = "Surgical Low Shelf"]
    SurgicalLowShelf,
    #[id = "s_hs"]
    #[name = "Surgical High Shelf"]
    SurgicalHighShelf,
    #[id = "s_lc"]
    #[name = "Surgical Low Cut"]
    SurgicalLowCut,
    #[id = "s_hc"]
    #[name = "Surgical High Cut"]
    SurgicalHighCut,
}

impl EqShapeParam {
    pub fn shape(self) -> dsp::eq::EqShape {
        use dsp::eq::EqShape as S;
        [
            S::Bell,
            S::ProportionalQ,
            S::BandShelf,
            S::LowShelf,
            S::LowShelfGentle,
            S::LowShelfVintage,
            S::LowShelfResonant,
            S::HighShelf,
            S::HighShelfGentle,
            S::HighShelfVintage,
            S::HighShelfResonant,
            S::LowCut,
            S::LowCutResonant,
            S::LowCutBrickwall,
            S::HighCut,
            S::HighCutResonant,
            S::HighCutBrickwall,
            S::SurgicalBell,
            S::SurgicalLowShelf,
            S::SurgicalHighShelf,
            S::SurgicalLowCut,
            S::SurgicalHighCut,
        ][self.to_index()]
    }

    pub fn name(self) -> &'static str {
        Self::variants()[self.to_index()]
    }
}

#[derive(Enum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum SlopeParam {
    #[id = "6"]
    #[name = "6 dB/oct"]
    S6,
    #[id = "12"]
    #[name = "12 dB/oct"]
    S12,
    #[id = "18"]
    #[name = "18 dB/oct"]
    S18,
    #[id = "24"]
    #[name = "24 dB/oct"]
    S24,
    #[id = "36"]
    #[name = "36 dB/oct"]
    S36,
    #[id = "48"]
    #[name = "48 dB/oct"]
    S48,
}

impl SlopeParam {
    pub fn db(self) -> f32 {
        [6.0, 12.0, 18.0, 24.0, 36.0, 48.0][self.to_index()]
    }
}

#[derive(Params)]
pub struct EqBandParams {
    #[id = "on"]
    pub on: BoolParam,
    #[id = "shape"]
    pub shape: EnumParam<EqShapeParam>,
    #[id = "freq"]
    pub freq: FloatParam,
    #[id = "gain"]
    pub gain: FloatParam,
    #[id = "q"]
    pub q: FloatParam,
    #[id = "slope"]
    pub slope: EnumParam<SlopeParam>,
    #[id = "phase"]
    pub phase: FloatParam,
}

/// Default frequencies of the eight bands (spread over the spectrum).
pub const EQ_DEFAULT_FREQS: [f32; 8] = [40.0, 100.0, 250.0, 600.0, 1500.0, 3500.0, 8000.0, 15_000.0];

impl EqBandParams {
    fn new(module: &str, band: usize, lane: usize) -> Self {
        let n = |what: &str| format!("{module} Band {} {what}{}", band + 1, lane_suffix(lane));
        Self {
            on: switch(n("On"), false),
            shape: EnumParam::new(n("Shape"), EqShapeParam::Bell),
            freq: freq(n("Frequency"), EQ_DEFAULT_FREQS[band], 20.0, 20_000.0),
            gain: db(n("Gain"), 0.0, -30.0, 15.0),
            q: q(n("Q"), 0.71),
            slope: EnumParam::new(n("Slope"), SlopeParam::S12),
            phase: pct(n("Phase"), 0.0, 100.0),
        }
    }

    pub fn band(&self) -> dsp::eq::EqBand {
        dsp::eq::EqBand {
            on: self.on.value(),
            shape: self.shape.value().shape(),
            freq: self.freq.value(),
            gain: self.gain.value(),
            q: self.q.value(),
            slope: self.slope.value().db(),
            phase: self.phase.value() / 100.0,
        }
    }
}

#[derive(Params)]
pub struct EqLane {
    #[nested(array, group = "Band")]
    pub bands: [EqBandParams; 8],
}

#[derive(Params)]
pub struct EqParams {
    #[id = "on"]
    pub on: BoolParam,
    #[id = "solo"]
    pub solo: BoolParam,
    #[id = "delta"]
    pub delta: BoolParam,
    #[nested(group = "Channels")]
    pub lanes_hdr: LaneParams,
    #[id = "digital"]
    pub digital: BoolParam,
    #[id = "amount"]
    pub amount: FloatParam,
    #[id = "softsat"]
    pub soft_saturation: BoolParam,
    #[nested(array, group = "Channel")]
    pub lanes: [EqLane; 2],
}

impl EqParams {
    pub fn new(module: &str) -> Self {
        Self {
            on: switch(format!("{module} On"), true),
            solo: monitor(format!("{module} Solo")),
            delta: monitor(format!("{module} Delta")),
            lanes_hdr: LaneParams::new(module),
            digital: switch(format!("{module} Digital (Linear Phase)"), false),
            amount: pct(format!("{module} Amount"), 100.0, 200.0),
            soft_saturation: switch(format!("{module} Soft Saturation"), false),
            lanes: std::array::from_fn(|lane| EqLane { bands: std::array::from_fn(|b| EqBandParams::new(module, b, lane)) }),
        }
    }

    pub fn settings(&self, kind: ModuleKind, audition: Option<(f32, f32)>) -> dsp::eq::EqSettings {
        dsp::eq::EqSettings {
            mode: self.lanes_hdr.mode_for(kind),
            digital: self.digital.value(),
            amount: self.amount.value() / 100.0,
            lanes: std::array::from_fn(|l| std::array::from_fn(|b| self.lanes[l].bands[b].band())),
            lane_on: self.lanes_hdr.lane_on(),
            solo_lane: self.lanes_hdr.lane_solo.value().lane(),
            solo: audition,
            soft_saturation: self.soft_saturation.value(),
        }
    }
}

// ------------------------------------------------------------------------------------------
// Dynamic EQ
// ------------------------------------------------------------------------------------------

#[derive(Enum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum DynShapeParam {
    #[id = "bell"]
    Bell,
    #[id = "propq"]
    #[name = "Proportional Q"]
    ProportionalQ,
    #[id = "bandshelf"]
    #[name = "Band Shelf"]
    BandShelf,
    #[id = "gentle_low"]
    #[name = "Gentle Low Shelf"]
    GentleLow,
    #[id = "gentle_high"]
    #[name = "Gentle High Shelf"]
    GentleHigh,
}

impl DynShapeParam {
    pub fn shape(self) -> dsp::dyneq::DynShape {
        use dsp::dyneq::DynShape as S;
        [S::Bell, S::ProportionalQ, S::BandShelf, S::GentleLow, S::GentleHigh][self.to_index()]
    }
}

#[derive(Params)]
pub struct DynNodeParams {
    #[id = "on"]
    pub on: BoolParam,
    #[id = "shape"]
    pub shape: EnumParam<DynShapeParam>,
    #[id = "freq"]
    pub freq: FloatParam,
    #[id = "gain"]
    pub gain: FloatParam,
    #[id = "q"]
    pub q: FloatParam,
    #[id = "thr"]
    pub threshold: FloatParam,
    #[id = "up"]
    pub up: BoolParam,
    #[id = "autoscale"]
    pub auto_scale: BoolParam,
    #[id = "attack"]
    pub attack: FloatParam,
    #[id = "release"]
    pub release: FloatParam,
    #[id = "offset"]
    pub offset: FloatParam,
}

pub const DYN_DEFAULT_FREQS: [f32; 6] = [80.0, 250.0, 800.0, 2500.0, 6000.0, 12_000.0];

impl DynNodeParams {
    fn new(node: usize, lane: usize) -> Self {
        let n = |what: &str| format!("Dyn EQ Node {} {what}{}", node + 1, lane_suffix(lane));
        Self {
            on: switch(n("On"), false),
            shape: EnumParam::new(n("Shape"), DynShapeParam::Bell),
            freq: freq(n("Frequency"), DYN_DEFAULT_FREQS[node], 20.0, 20_000.0),
            gain: db(n("Gain"), -6.0, -30.0, 15.0),
            q: q(n("Q"), 1.0),
            threshold: level(n("Threshold"), -24.0, -60.0, 0.0),
            up: switch(n("Up"), false),
            auto_scale: switch(n("Auto Scale"), true),
            attack: ms(n("Attack"), 10.0, 0.5, 200.0),
            release: ms(n("Release"), 120.0, 5.0, 2000.0),
            offset: db(n("Offset"), 0.0, -15.0, 15.0),
        }
    }

    pub fn node(&self) -> dsp::dyneq::DynNode {
        dsp::dyneq::DynNode {
            on: self.on.value(),
            shape: self.shape.value().shape(),
            freq: self.freq.value(),
            gain: self.gain.value(),
            q: self.q.value(),
            threshold: self.threshold.value(),
            direction: if self.up.value() { dsp::dyneq::DynDirection::Up } else { dsp::dyneq::DynDirection::Down },
            auto_scale: self.auto_scale.value(),
            attack_ms: self.attack.value(),
            release_ms: self.release.value(),
            offset: self.offset.value(),
        }
    }
}

#[derive(Params)]
pub struct DynLane {
    #[nested(array, group = "Node")]
    pub nodes: [DynNodeParams; 6],
}

#[derive(Params)]
pub struct DynEqParams {
    #[id = "on"]
    pub on: BoolParam,
    #[id = "solo"]
    pub solo: BoolParam,
    #[id = "delta"]
    pub delta: BoolParam,
    #[nested(group = "Channels")]
    pub lanes_hdr: LaneParams,
    #[id = "digital"]
    pub digital: BoolParam,
    #[nested(array, group = "Channel")]
    pub lanes: [DynLane; 2],
}

impl DynEqParams {
    pub fn new() -> Self {
        Self {
            on: switch("Dyn EQ On", true),
            solo: monitor("Dyn EQ Solo"),
            delta: monitor("Dyn EQ Delta"),
            lanes_hdr: LaneParams::new("Dyn EQ"),
            digital: switch("Dyn EQ Digital (Linear Phase)", false),
            lanes: std::array::from_fn(|lane| DynLane { nodes: std::array::from_fn(|n| DynNodeParams::new(n, lane)) }),
        }
    }

    pub fn settings(&self, audition: Option<(f32, f32)>) -> dsp::dyneq::DynEqSettings {
        dsp::dyneq::DynEqSettings {
            mode: self.lanes_hdr.mode_for(ModuleKind::DynamicEq),
            digital: self.digital.value(),
            lanes: std::array::from_fn(|l| std::array::from_fn(|n| self.lanes[l].nodes[n].node())),
            lane_on: self.lanes_hdr.lane_on(),
            solo_lane: self.lanes_hdr.lane_solo.value().lane(),
            solo: audition,
        }
    }
}

// ------------------------------------------------------------------------------------------
// Dynamics
// ------------------------------------------------------------------------------------------

#[derive(Enum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum DetectionParam {
    #[id = "peak"]
    Peak,
    #[id = "env"]
    #[name = "Envelope"]
    Envelope,
    #[id = "rms"]
    #[name = "RMS"]
    Rms,
}

#[derive(Enum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum DetFilterParam {
    #[id = "none"]
    None,
    #[id = "hp"]
    #[name = "High-Pass"]
    HighPass,
    #[id = "tilt"]
    Tilt,
}

#[derive(Params)]
pub struct DynBandParams {
    #[id = "on"]
    pub on: BoolParam,
    #[id = "cthr"]
    pub comp_threshold: FloatParam,
    #[id = "cratio"]
    pub comp_ratio: FloatParam,
    #[id = "catt"]
    pub comp_attack: FloatParam,
    #[id = "crel"]
    pub comp_release: FloatParam,
    #[id = "cknee"]
    pub comp_knee: FloatParam,
    #[id = "lthr"]
    pub limit_threshold: FloatParam,
    #[id = "lratio"]
    pub limit_ratio: FloatParam,
    #[id = "latt"]
    pub limit_attack: FloatParam,
    #[id = "lrel"]
    pub limit_release: FloatParam,
    #[id = "lknee"]
    pub limit_knee: FloatParam,
    #[id = "parallel"]
    pub parallel: FloatParam,
    #[id = "gain"]
    pub gain: FloatParam,
}

impl DynBandParams {
    fn new(band: usize, lane: usize) -> Self {
        let n = |what: &str| format!("Dynamics Band {} {what}{}", band + 1, lane_suffix(lane));
        Self {
            on: switch(n("On"), true),
            comp_threshold: level(n("Comp Threshold"), 0.0, -60.0, 0.0),
            comp_ratio: ratio(n("Comp Ratio"), 2.0, 0.1, 30.0),
            comp_attack: ms(n("Comp Attack"), 20.0, 0.1, 500.0),
            comp_release: ms(n("Comp Release"), 150.0, 5.0, 3000.0),
            comp_knee: FloatParam::new(n("Comp Knee"), 6.0, FloatRange::Linear { min: 0.0, max: 24.0 }).with_unit(" dB").with_value_to_string(formatters::v2s_f32_rounded(1)),
            limit_threshold: level(n("Limit Threshold"), 0.0, -60.0, 0.0),
            limit_ratio: ratio(n("Limit Ratio"), 10.0, 0.4, 30.0),
            limit_attack: ms(n("Limit Attack"), 2.0, 0.1, 100.0),
            limit_release: ms(n("Limit Release"), 80.0, 5.0, 2000.0),
            limit_knee: FloatParam::new(n("Limit Knee"), 0.0, FloatRange::Linear { min: 0.0, max: 24.0 }).with_unit(" dB").with_value_to_string(formatters::v2s_f32_rounded(1)),
            parallel: pct(n("Parallel"), 0.0, 100.0),
            gain: db(n("Gain"), 0.0, -24.0, 24.0),
        }
    }

    pub fn band(&self) -> dsp::dynamics::DynBand {
        use dsp::dynamics::Stage;
        dsp::dynamics::DynBand {
            on: self.on.value(),
            comp: Stage {
                threshold: self.comp_threshold.value(),
                ratio: self.comp_ratio.value(),
                attack_ms: self.comp_attack.value(),
                release_ms: self.comp_release.value(),
                knee: self.comp_knee.value(),
            },
            limit: Stage {
                threshold: self.limit_threshold.value(),
                ratio: self.limit_ratio.value(),
                attack_ms: self.limit_attack.value(),
                release_ms: self.limit_release.value(),
                knee: self.limit_knee.value(),
            },
            parallel: self.parallel.value() / 100.0,
            gain: self.gain.value(),
        }
    }
}

#[derive(Params)]
pub struct DynamicsLane {
    #[nested(array, group = "Band")]
    pub bands: [DynBandParams; 4],
}

#[derive(Params)]
pub struct DynamicsParams {
    #[id = "on"]
    pub on: BoolParam,
    #[id = "solo"]
    pub solo: BoolParam,
    #[id = "delta"]
    pub delta: BoolParam,
    #[nested(group = "Channels")]
    pub lanes_hdr: LaneParams,
    #[nested(group = "Crossover")]
    pub xover: XoverParams,
    #[id = "detect"]
    pub detection: EnumParam<DetectionParam>,
    #[id = "dfilter"]
    pub filter: EnumParam<DetFilterParam>,
    #[id = "dfreq"]
    pub filter_freq: FloatParam,
    #[id = "dslope"]
    pub filter_slope: EnumParam<SlopeParam>,
    #[id = "dtilt"]
    pub tilt: FloatParam,
    #[id = "dsolo"]
    pub filter_solo: BoolParam,
    #[id = "lookahead"]
    pub lookahead: FloatParam,
    #[id = "autogain"]
    pub auto_gain: BoolParam,
    #[id = "adaptive"]
    pub adaptive: BoolParam,
    #[id = "global"]
    pub global_gain: FloatParam,
    #[nested(array, group = "Channel")]
    pub lanes: [DynamicsLane; 2],
}

impl DynamicsParams {
    pub fn new() -> Self {
        Self {
            on: switch("Dynamics On", true),
            solo: monitor("Dynamics Solo"),
            delta: monitor("Dynamics Delta"),
            lanes_hdr: LaneParams::new("Dynamics"),
            xover: XoverParams::new("Dynamics", [120.0, 1000.0, 6000.0]),
            detection: EnumParam::new("Dynamics Detection", DetectionParam::Peak),
            filter: EnumParam::new("Dynamics Detection Filter", DetFilterParam::None),
            filter_freq: freq("Dynamics Detection HP Freq", 80.0, 20.0, 1000.0),
            filter_slope: EnumParam::new("Dynamics Detection HP Slope", SlopeParam::S12),
            tilt: FloatParam::new("Dynamics Detection Tilt", 1.5, FloatRange::Linear { min: -3.0, max: 3.0 }).with_unit(" dB/oct").with_value_to_string(formatters::v2s_f32_rounded(1)),
            filter_solo: monitor("Dynamics Detection Solo"),
            lookahead: ms("Dynamics Look-Ahead", 0.0, 0.0, 10.0).with_value_to_string(Arc::new(|v| format!("{v:.1} ms"))),
            auto_gain: switch("Dynamics Auto Gain", false),
            adaptive: switch("Dynamics Adaptive Release", false),
            global_gain: db("Dynamics Global Gain", 0.0, -24.0, 24.0),
            lanes: std::array::from_fn(|lane| DynamicsLane { bands: std::array::from_fn(|b| DynBandParams::new(b, lane)) }),
        }
    }

    pub fn settings(&self) -> dsp::dynamics::DynamicsSettings {
        use dsp::dynamics::{Detection, DetectionFilter};
        dsp::dynamics::DynamicsSettings {
            mode: self.lanes_hdr.mode_for(ModuleKind::Dynamics),
            crossover: self.xover.settings(),
            lanes: std::array::from_fn(|l| std::array::from_fn(|b| self.lanes[l].bands[b].band())),
            lane_on: self.lanes_hdr.lane_on(),
            solo_lane: self.lanes_hdr.lane_solo.value().lane(),
            band_solo: self.xover.solo(),
            detection: match self.detection.value() {
                DetectionParam::Peak => Detection::Peak,
                DetectionParam::Envelope => Detection::Envelope,
                DetectionParam::Rms => Detection::Rms,
            },
            filter: match self.filter.value() {
                DetFilterParam::None => DetectionFilter::None,
                DetFilterParam::HighPass => DetectionFilter::HighPass { freq: self.filter_freq.value(), slope: self.filter_slope.value().db() },
                DetFilterParam::Tilt => DetectionFilter::Tilt { amount: self.tilt.value() },
            },
            filter_solo: self.filter_solo.value(),
            lookahead_ms: self.lookahead.value(),
            auto_gain: self.auto_gain.value(),
            adaptive_release: self.adaptive.value(),
            global_gain: self.global_gain.value(),
        }
    }
}

// ------------------------------------------------------------------------------------------
// Harmonics
// ------------------------------------------------------------------------------------------

#[derive(Enum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum CharacterParam {
    #[id = "analog"]
    Analog,
    #[id = "retro"]
    Retro,
    #[id = "tape"]
    Tape,
    #[id = "tube"]
    Tube,
    #[id = "warm"]
    Warm,
    #[id = "triode"]
    Triode,
    #[id = "dual_triode"]
    #[name = "Dual Triode"]
    DualTriode,
}

impl CharacterParam {
    pub fn character(self) -> dsp::exciter::Character {
        use dsp::exciter::Character as C;
        [C::Analog, C::Retro, C::Tape, C::Tube, C::Warm, C::Triode, C::DualTriode][self.to_index()]
    }
}

#[derive(Params)]
pub struct HarmBandParams {
    #[id = "on"]
    pub on: BoolParam,
    #[id = "char"]
    pub character: EnumParam<CharacterParam>,
    #[id = "amount"]
    pub amount: FloatParam,
    #[id = "mix"]
    pub mix: FloatParam,
}

#[derive(Params)]
pub struct HarmLane {
    #[nested(array, group = "Band")]
    pub bands: [HarmBandParams; 4],
}

#[derive(Params)]
pub struct HarmonicsParams {
    #[id = "on"]
    pub on: BoolParam,
    #[id = "solo"]
    pub solo: BoolParam,
    #[id = "delta"]
    pub delta: BoolParam,
    #[nested(group = "Channels")]
    pub lanes_hdr: LaneParams,
    #[nested(group = "Crossover")]
    pub xover: XoverParams,
    #[id = "os"]
    pub oversampling: BoolParam,
    #[id = "postfreq"]
    pub post_freq: FloatParam,
    #[id = "postgain"]
    pub post_gain: FloatParam,
    #[nested(array, group = "Channel")]
    pub lanes: [HarmLane; 2],
}

impl HarmonicsParams {
    pub fn new() -> Self {
        Self {
            on: switch("Harmonics On", true),
            solo: monitor("Harmonics Solo"),
            delta: monitor("Harmonics Delta"),
            lanes_hdr: LaneParams::new("Harmonics"),
            xover: XoverParams::new("Harmonics", [150.0, 1500.0, 7000.0]),
            oversampling: switch("Harmonics Oversampling", true),
            post_freq: freq("Harmonics Post Filter Freq", 8000.0, 1000.0, 20_000.0),
            post_gain: FloatParam::new("Harmonics Post Filter Gain", 0.0, FloatRange::Linear { min: -24.0, max: 0.0 }).with_value_to_string(Arc::new(|v| format!("{v:.1} dB"))),
            lanes: std::array::from_fn(|lane| HarmLane {
                bands: std::array::from_fn(|b| {
                    let n = |what: &str| format!("Harmonics Band {} {what}{}", b + 1, lane_suffix(lane));
                    HarmBandParams {
                        on: switch(n("On"), true),
                        character: EnumParam::new(n("Mode"), CharacterParam::Analog),
                        amount: pct(n("Amount"), 0.0, 100.0),
                        mix: pct(n("Mix"), 100.0, 100.0),
                    }
                }),
            }),
        }
    }

    pub fn settings(&self) -> dsp::exciter::ExciterSettings {
        dsp::exciter::ExciterSettings {
            mode: self.lanes_hdr.mode_for(ModuleKind::Harmonics),
            crossover: self.xover.settings(),
            lanes: std::array::from_fn(|l| {
                std::array::from_fn(|b| {
                    let p = &self.lanes[l].bands[b];
                    dsp::exciter::ExciterBand { on: p.on.value(), character: p.character.value().character(), amount: p.amount.value() / 100.0, mix: p.mix.value() / 100.0 }
                })
            }),
            lane_on: self.lanes_hdr.lane_on(),
            solo_lane: self.lanes_hdr.lane_solo.value().lane(),
            band_solo: self.xover.solo(),
            oversampling: self.oversampling.value(),
            post_freq: self.post_freq.value(),
            post_gain: self.post_gain.value(),
        }
    }
}

// ------------------------------------------------------------------------------------------
// Stereo Width
// ------------------------------------------------------------------------------------------

#[derive(Enum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum StereoizeParam {
    #[id = "1"]
    #[name = "I"]
    One,
    #[id = "2"]
    #[name = "II"]
    Two,
}

#[derive(Params)]
pub struct WidthBandParams {
    #[id = "on"]
    pub on: BoolParam,
    #[id = "width"]
    pub width: FloatParam,
}

#[derive(Params)]
pub struct WidthLane {
    #[nested(array, group = "Band")]
    pub bands: [WidthBandParams; 4],
}

#[derive(Params)]
pub struct WidthParams {
    #[id = "on"]
    pub on: BoolParam,
    #[id = "solo"]
    pub solo: BoolParam,
    #[id = "delta"]
    pub delta: BoolParam,
    #[nested(group = "Channels")]
    pub lanes_hdr: LaneParams,
    #[nested(group = "Crossover")]
    pub xover: XoverParams,
    #[id = "amount"]
    pub amount: FloatParam,
    #[id = "stz"]
    pub stereoize: BoolParam,
    #[id = "stzamt"]
    pub stereoize_amount: FloatParam,
    #[id = "stzmode"]
    pub stereoize_mode: EnumParam<StereoizeParam>,
    #[id = "rec"]
    pub recover: BoolParam,
    #[id = "recgain"]
    pub recover_gain: FloatParam,
    #[id = "recsolo"]
    pub recover_solo: BoolParam,
    #[id = "antiphase"]
    pub prevent_antiphase: BoolParam,
    #[nested(array, group = "Channel")]
    pub lanes: [WidthLane; 2],
}

impl WidthParams {
    pub fn new() -> Self {
        Self {
            on: switch("Width On", true),
            solo: monitor("Width Solo"),
            delta: monitor("Width Delta"),
            lanes_hdr: LaneParams::new("Width"),
            xover: XoverParams::new("Width", [150.0, 1500.0, 7000.0]),
            amount: pct("Width Amount", 100.0, 100.0),
            stereoize: switch("Width Stereoize", false),
            stereoize_amount: pct("Width Stereoize Amount", 30.0, 100.0),
            stereoize_mode: EnumParam::new("Width Stereoize Mode", StereoizeParam::Two),
            recover: switch("Width Recover Sides", false),
            recover_gain: db("Width Recover Gain", 0.0, -12.0, 12.0),
            recover_solo: monitor("Width Recover Solo"),
            prevent_antiphase: switch("Width Prevent Antiphase", false),
            lanes: std::array::from_fn(|lane| WidthLane {
                bands: std::array::from_fn(|b| WidthBandParams {
                    on: switch(format!("Width Band {} On{}", b + 1, lane_suffix(lane)), true),
                    width: bipolar(format!("Width Band {} Width{}", b + 1, lane_suffix(lane)), 0.0, 100.0),
                }),
            }),
        }
    }

    pub fn settings(&self) -> dsp::imager::ImagerSettings {
        dsp::imager::ImagerSettings {
            mode: self.lanes_hdr.mode_for(ModuleKind::StereoWidth),
            crossover: self.xover.settings(),
            width: std::array::from_fn(|l| std::array::from_fn(|b| self.lanes[l].bands[b].width.value())),
            band_on: std::array::from_fn(|l| std::array::from_fn(|b| self.lanes[l].bands[b].on.value())),
            lane_on: self.lanes_hdr.lane_on(),
            solo_lane: self.lanes_hdr.lane_solo.value().lane(),
            band_solo: self.xover.solo(),
            amount: self.amount.value() / 100.0,
            stereoize: self.stereoize.value(),
            stereoize_amount: self.stereoize_amount.value() / 100.0,
            stereoize_mode: if self.stereoize_mode.value() == StereoizeParam::One { dsp::imager::StereoizeMode::One } else { dsp::imager::StereoizeMode::Two },
            recover: self.recover.value(),
            recover_gain: self.recover_gain.value(),
            recover_solo: self.recover_solo.value(),
            prevent_antiphase: self.prevent_antiphase.value(),
        }
    }
}

// ------------------------------------------------------------------------------------------
// Microdynamics
// ------------------------------------------------------------------------------------------

#[derive(Enum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum NoteParam {
    #[id = "1_64"]
    #[name = "1/64"]
    N64,
    #[id = "1_32"]
    #[name = "1/32"]
    N32,
    #[id = "1_16"]
    #[name = "1/16"]
    N16,
    #[id = "1_8"]
    #[name = "1/8"]
    N8,
    #[id = "1_4"]
    #[name = "1/4"]
    N4,
    #[id = "1_2"]
    #[name = "1/2"]
    N2,
}

impl NoteParam {
    /// Length in beats.
    pub fn beats(self) -> f32 {
        [1.0 / 16.0, 1.0 / 8.0, 0.25, 0.5, 1.0, 2.0][self.to_index()]
    }
}

#[derive(Params)]
pub struct MicroBandParams {
    #[id = "on"]
    pub on: BoolParam,
    #[id = "impact"]
    pub impact: FloatParam,
    #[id = "env"]
    pub envelope: FloatParam,
    #[id = "note"]
    pub note: EnumParam<NoteParam>,
}

#[derive(Params)]
pub struct MicroLane {
    #[nested(array, group = "Band")]
    pub bands: [MicroBandParams; 4],
}

#[derive(Params)]
pub struct MicroParams {
    #[id = "on"]
    pub on: BoolParam,
    #[id = "solo"]
    pub solo: BoolParam,
    #[id = "delta"]
    pub delta: BoolParam,
    #[nested(group = "Channels")]
    pub lanes_hdr: LaneParams,
    #[nested(group = "Crossover")]
    pub xover: XoverParams,
    #[id = "amount"]
    pub amount: FloatParam,
    #[id = "autogain"]
    pub auto_gain: BoolParam,
    #[id = "slink"]
    pub stereo_link: BoolParam,
    #[id = "sync"]
    pub sync: BoolParam,
    #[nested(array, group = "Channel")]
    pub lanes: [MicroLane; 2],
}

impl MicroParams {
    pub fn new() -> Self {
        Self {
            on: switch("Micro On", true),
            solo: monitor("Micro Solo"),
            delta: monitor("Micro Delta"),
            lanes_hdr: LaneParams::new("Micro"),
            xover: XoverParams::new("Micro", [150.0, 1500.0, 7000.0]),
            amount: pct("Micro Amount", 100.0, 100.0),
            auto_gain: switch("Micro Auto Gain", true),
            stereo_link: switch("Micro Stereo Link", false),
            sync: switch("Micro Tempo Sync", false),
            lanes: std::array::from_fn(|lane| MicroLane {
                bands: std::array::from_fn(|b| {
                    let n = |what: &str| format!("Micro Band {} {what}{}", b + 1, lane_suffix(lane));
                    MicroBandParams {
                        on: switch(n("On"), true),
                        impact: bipolar(n("Impact"), 0.0, 100.0),
                        envelope: ms(n("Envelope"), 80.0, 5.0, 1000.0),
                        note: EnumParam::new(n("Envelope Sync"), NoteParam::N16),
                    }
                }),
            }),
        }
    }

    pub fn settings(&self, tempo: f64) -> dsp::impact::ImpactSettings {
        let sync = self.sync.value();
        dsp::impact::ImpactSettings {
            mode: self.lanes_hdr.mode_for(ModuleKind::Microdynamics),
            crossover: self.xover.settings(),
            lanes: std::array::from_fn(|l| {
                std::array::from_fn(|b| {
                    let p = &self.lanes[l].bands[b];
                    let env = if sync { (p.note.value().beats() as f64 * 60_000.0 / tempo.max(20.0)) as f32 } else { p.envelope.value() };
                    dsp::impact::ImpactBand { on: p.on.value(), impact: p.impact.value(), envelope_ms: env }
                })
            }),
            lane_on: self.lanes_hdr.lane_on(),
            solo_lane: self.lanes_hdr.lane_solo.value().lane(),
            band_solo: self.xover.solo(),
            amount: self.amount.value() / 100.0,
            auto_gain: self.auto_gain.value(),
            stereo_link: self.stereo_link.value(),
        }
    }
}

// ------------------------------------------------------------------------------------------
// Maximizer
// ------------------------------------------------------------------------------------------

#[derive(Enum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum MaxModeParam {
    #[id = "lowlat"]
    #[name = "Low Latency"]
    LowLatency,
    #[id = "a1"]
    #[name = "Adaptive I"]
    Adaptive1,
    #[id = "a2"]
    #[name = "Adaptive II"]
    Adaptive2,
    #[id = "a3"]
    #[name = "Adaptive III"]
    Adaptive3,
    #[id = "spectral"]
    Spectral,
    #[id = "multi"]
    Multiband,
}

#[derive(Enum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum Style3Param {
    #[id = "clipping"]
    Clipping,
    #[id = "crisp"]
    Crisp,
    #[id = "balanced"]
    Balanced,
    #[id = "pumping"]
    Pumping,
}

#[derive(Enum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum SpectralStyleParam {
    #[id = "classic"]
    Classic,
    #[id = "modern"]
    Modern,
    #[id = "transient"]
    Transient,
}

#[derive(Enum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum SoftClipParam {
    #[id = "light"]
    Light,
    #[id = "moderate"]
    Moderate,
    #[id = "heavy"]
    Heavy,
}

#[derive(Params)]
pub struct MaximizerParams {
    #[id = "on"]
    pub on: BoolParam,
    #[id = "solo"]
    pub solo: BoolParam,
    #[id = "delta"]
    pub delta: BoolParam,
    #[id = "mode"]
    pub mode: EnumParam<MaxModeParam>,
    #[id = "style3"]
    pub style3: EnumParam<Style3Param>,
    #[id = "style4"]
    pub style4: EnumParam<SpectralStyleParam>,
    #[id = "gain"]
    pub gain: FloatParam,
    #[id = "ceiling"]
    pub ceiling: FloatParam,
    #[id = "link"]
    pub link: BoolParam,
    #[id = "tp"]
    pub true_peak: BoolParam,
    #[id = "char"]
    pub character: FloatParam,
    #[id = "upward"]
    pub upward: FloatParam,
    #[id = "clip"]
    pub soft_clip: BoolParam,
    #[id = "clipamt"]
    pub soft_clip_amount: FloatParam,
    #[id = "clipmode"]
    pub soft_clip_mode: EnumParam<SoftClipParam>,
    #[id = "te"]
    pub transient: BoolParam,
    #[id = "teamt"]
    pub transient_amount: FloatParam,
    #[id = "indt"]
    pub independence_transient: FloatParam,
    #[id = "inds"]
    pub independence_sustain: FloatParam,
    #[id = "indlink"]
    pub independence_link: BoolParam,
    #[id = "target"]
    pub target_lufs: FloatParam,
}

impl MaximizerParams {
    pub fn new() -> Self {
        Self {
            on: switch("Maximizer On", true),
            solo: monitor("Maximizer Solo"),
            delta: monitor("Maximizer Delta"),
            mode: EnumParam::new("Maximizer Mode", MaxModeParam::Adaptive2),
            style3: EnumParam::new("Maximizer Adaptive III Style", Style3Param::Balanced),
            style4: EnumParam::new("Maximizer Spectral Style", SpectralStyleParam::Modern),
            gain: db("Maximizer Gain", 0.0, 0.0, 30.0),
            ceiling: level("Maximizer Output Level", -0.3, -20.0, 0.0),
            link: switch("Maximizer Gain/Output Link", false),
            true_peak: switch("Maximizer True Peak", true),
            character: FloatParam::new("Maximizer Character", 3.0, FloatRange::Linear { min: 0.0, max: 10.0 }).with_step_size(0.01).with_value_to_string(formatters::v2s_f32_rounded(2)),
            upward: FloatParam::new("Maximizer Upward Compress", 0.0, FloatRange::Linear { min: 0.0, max: 12.0 }).with_step_size(0.1).with_value_to_string(Arc::new(|v| format!("{v:.1} dB"))),
            soft_clip: switch("Maximizer Soft Clip", false),
            soft_clip_amount: pct("Maximizer Soft Clip Amount", 50.0, 100.0),
            soft_clip_mode: EnumParam::new("Maximizer Soft Clip Mode", SoftClipParam::Light),
            transient: switch("Maximizer Transient Emphasis", false),
            transient_amount: pct("Maximizer Transient Amount", 30.0, 100.0),
            independence_transient: pct("Maximizer Stereo Independence Transient", 0.0, 100.0),
            independence_sustain: pct("Maximizer Stereo Independence Sustain", 0.0, 100.0),
            independence_link: switch("Maximizer Stereo Independence Link", true),
            target_lufs: FloatParam::new("Maximizer Target LUFS", -11.0, FloatRange::Linear { min: -30.0, max: -5.0 }).with_step_size(0.1).with_value_to_string(Arc::new(|v| format!("{v:.1} LUFS"))),
        }
    }

    pub fn max_mode(&self) -> dsp::maximizer::MaxMode {
        use dsp::maximizer::{MaxMode, SpectralStyle, Style3};
        match self.mode.value() {
            MaxModeParam::LowLatency => MaxMode::LowLatency,
            MaxModeParam::Adaptive1 => MaxMode::Adaptive1,
            MaxModeParam::Adaptive2 => MaxMode::Adaptive2,
            MaxModeParam::Adaptive3 => MaxMode::Adaptive3(match self.style3.value() {
                Style3Param::Clipping => Style3::Clipping,
                Style3Param::Crisp => Style3::Crisp,
                Style3Param::Balanced => Style3::Balanced,
                Style3Param::Pumping => Style3::Pumping,
            }),
            MaxModeParam::Spectral => MaxMode::Spectral(match self.style4.value() {
                SpectralStyleParam::Classic => SpectralStyle::Classic,
                SpectralStyleParam::Modern => SpectralStyle::Modern,
                SpectralStyleParam::Transient => SpectralStyle::Transient,
            }),
            MaxModeParam::Multiband => MaxMode::Multiband,
        }
    }

    pub fn settings(&self, gain_offset: f32) -> dsp::maximizer::MaximizerSettings {
        use dsp::maximizer::SoftClipMode;
        dsp::maximizer::MaximizerSettings {
            mode: self.max_mode(),
            gain: self.gain.value() + gain_offset,
            ceiling: self.ceiling.value(),
            true_peak: self.true_peak.value(),
            character: self.character.value(),
            upward: self.upward.value(),
            soft_clip: self.soft_clip.value(),
            soft_clip_amount: self.soft_clip_amount.value() / 100.0,
            soft_clip_mode: match self.soft_clip_mode.value() {
                SoftClipParam::Light => SoftClipMode::Light,
                SoftClipParam::Moderate => SoftClipMode::Moderate,
                SoftClipParam::Heavy => SoftClipMode::Heavy,
            },
            transient_emphasis: self.transient.value(),
            transient_amount: self.transient_amount.value() / 100.0,
            independence_transient: self.independence_transient.value() / 100.0,
            independence_sustain: self.independence_sustain.value() / 100.0,
            delta: self.delta.value(),
        }
    }
}

// ------------------------------------------------------------------------------------------
// Bass Shaper
// ------------------------------------------------------------------------------------------

#[derive(Params)]
pub struct BassParams {
    #[id = "on"]
    pub on: BoolParam,
    #[id = "solo"]
    pub solo: BoolParam,
    #[id = "delta"]
    pub delta: BoolParam,
    #[id = "basssolo"]
    pub bass_solo: BoolParam,
    #[id = "cutoff"]
    pub cutoff: FloatParam,
    #[id = "balon"]
    pub balance_on: BoolParam,
    #[id = "balance"]
    pub balance: FloatParam,
    #[id = "punchon"]
    pub punch_on: BoolParam,
    #[id = "punch"]
    pub punch: FloatParam,
    #[id = "suson"]
    pub sustain_on: BoolParam,
    #[id = "susthr"]
    pub sustain_threshold: FloatParam,
    #[id = "suschar"]
    pub sustain_character: FloatParam,
    #[id = "susamt"]
    pub sustain_amount: FloatParam,
    #[id = "peakon"]
    pub peak_on: BoolParam,
    #[id = "peakthr"]
    pub peak_threshold: FloatParam,
    #[id = "peakchar"]
    pub peak_character: FloatParam,
}

impl BassParams {
    pub fn new() -> Self {
        Self {
            on: switch("Bass On", true),
            solo: monitor("Bass Solo"),
            delta: monitor("Bass Delta"),
            bass_solo: monitor("Bass Band Solo"),
            cutoff: freq("Bass Cutoff", 120.0, 30.0, 400.0),
            balance_on: switch("Bass Balance On", true),
            balance: db("Bass Balance", 0.0, -12.0, 12.0),
            punch_on: switch("Bass Punch On", true),
            punch: db("Bass Punch", 0.0, -6.0, 12.0),
            sustain_on: switch("Bass Sustain On", false),
            sustain_threshold: level("Bass Sustain Threshold", -24.0, -48.0, 0.0),
            sustain_character: pct("Bass Sustain Character", 100.0, 100.0),
            sustain_amount: pct("Bass Sustain Amount", 0.0, 100.0),
            peak_on: switch("Bass Peak Control On", false),
            peak_threshold: level("Bass Peak Threshold", -6.0, -36.0, 0.0),
            peak_character: pct("Bass Peak Character", 100.0, 100.0),
        }
    }

    pub fn settings(&self) -> dsp::bass::BassSettings {
        dsp::bass::BassSettings {
            cutoff: self.cutoff.value(),
            balance_on: self.balance_on.value(),
            balance: self.balance.value(),
            punch_on: self.punch_on.value(),
            punch: self.punch.value(),
            sustain_on: self.sustain_on.value(),
            sustain_threshold: self.sustain_threshold.value(),
            sustain_character: self.sustain_character.value() / 100.0,
            sustain_amount: self.sustain_amount.value() / 100.0,
            peak_on: self.peak_on.value(),
            peak_threshold: self.peak_threshold.value(),
            peak_character: self.peak_character.value() / 100.0,
            delta: self.delta.value(),
            bass_solo: self.bass_solo.value(),
        }
    }
}

// ------------------------------------------------------------------------------------------
// Clarifier
// ------------------------------------------------------------------------------------------

#[derive(Params)]
pub struct ClarityLane {
    #[id = "amount"]
    pub amount: FloatParam,
    #[id = "tilt"]
    pub tilt: FloatParam,
    #[id = "attack"]
    pub attack: FloatParam,
    #[id = "release"]
    pub release: FloatParam,
}

#[derive(Params)]
pub struct ClarityParams {
    #[id = "on"]
    pub on: BoolParam,
    #[id = "solo"]
    pub solo: BoolParam,
    #[id = "delta"]
    pub delta: BoolParam,
    #[nested(group = "Channels")]
    pub lanes_hdr: LaneParams,
    #[id = "lo"]
    pub region_lo: FloatParam,
    #[id = "hi"]
    pub region_hi: FloatParam,
    #[nested(array, group = "Channel")]
    pub lanes: [ClarityLane; 2],
}

impl ClarityParams {
    pub fn new() -> Self {
        Self {
            on: switch("Clarifier On", true),
            solo: monitor("Clarifier Solo"),
            delta: monitor("Clarifier Delta"),
            lanes_hdr: LaneParams::new("Clarifier"),
            region_lo: freq("Clarifier Region Low", 300.0, 300.0, 20_000.0),
            region_hi: freq("Clarifier Region High", 20_000.0, 300.0, 20_000.0),
            lanes: std::array::from_fn(|l| ClarityLane {
                amount: pct(format!("Clarifier Amount{}", lane_suffix(l)), 0.0, 100.0),
                tilt: FloatParam::new(format!("Clarifier Tilt{}", lane_suffix(l)), 0.0, FloatRange::Linear { min: -3.0, max: 3.0 })
                    .with_step_size(0.01)
                    .with_value_to_string(Arc::new(|v| format!("{v:+.2} dB/oct"))),
                attack: ms(format!("Clarifier Attack{}", lane_suffix(l)), 30.0, 1.0, 500.0),
                release: ms(format!("Clarifier Release{}", lane_suffix(l)), 300.0, 10.0, 3000.0),
            }),
        }
    }

    pub fn settings(&self) -> dsp::clarity::ClaritySettings {
        dsp::clarity::ClaritySettings {
            mode: self.lanes_hdr.mode_for(ModuleKind::Clarifier),
            amount: std::array::from_fn(|l| self.lanes[l].amount.value() / 100.0),
            tilt: std::array::from_fn(|l| self.lanes[l].tilt.value()),
            attack_ms: std::array::from_fn(|l| self.lanes[l].attack.value()),
            release_ms: std::array::from_fn(|l| self.lanes[l].release.value()),
            region: (self.region_lo.value(), self.region_hi.value()),
            lane_on: self.lanes_hdr.lane_on(),
            solo_lane: self.lanes_hdr.lane_solo.value().lane(),
        }
    }
}

// ------------------------------------------------------------------------------------------
// Low Contrast
// ------------------------------------------------------------------------------------------

#[derive(Enum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum FocusModeParam {
    #[id = "punchy"]
    Punchy,
    #[id = "smooth"]
    Smooth,
}

#[derive(Params)]
pub struct LowContrastLane {
    #[id = "mode"]
    pub focus: EnumParam<FocusModeParam>,
    #[id = "contrast"]
    pub contrast: FloatParam,
    #[id = "gain"]
    pub gain: FloatParam,
}

#[derive(Params)]
pub struct LowContrastParams {
    #[id = "on"]
    pub on: BoolParam,
    #[id = "solo"]
    pub solo: BoolParam,
    #[id = "delta"]
    pub delta: BoolParam,
    #[nested(group = "Channels")]
    pub lanes_hdr: LaneParams,
    #[id = "lo"]
    pub region_lo: FloatParam,
    #[id = "hi"]
    pub region_hi: FloatParam,
    #[id = "regsolo"]
    pub region_solo: BoolParam,
    #[nested(array, group = "Channel")]
    pub lanes: [LowContrastLane; 2],
}

impl LowContrastParams {
    pub fn new() -> Self {
        Self {
            on: switch("Low Contrast On", true),
            solo: monitor("Low Contrast Solo"),
            delta: monitor("Low Contrast Delta"),
            lanes_hdr: LaneParams::new("Low Contrast"),
            region_lo: freq("Low Contrast Region Low", 20.0, 20.0, 300.0),
            region_hi: freq("Low Contrast Region High", 300.0, 20.0, 300.0),
            region_solo: monitor("Low Contrast Region Solo"),
            lanes: std::array::from_fn(|l| LowContrastLane {
                focus: EnumParam::new(format!("Low Contrast Mode{}", lane_suffix(l)), FocusModeParam::Punchy),
                contrast: bipolar(format!("Low Contrast Contrast{}", lane_suffix(l)), 0.0, 100.0),
                gain: db(format!("Low Contrast Gain{}", lane_suffix(l)), 0.0, -12.0, 12.0),
            }),
        }
    }

    pub fn settings(&self) -> dsp::lowfocus::LowFocusSettings {
        use dsp::lowfocus::FocusMode;
        dsp::lowfocus::LowFocusSettings {
            mode: self.lanes_hdr.mode_for(ModuleKind::LowContrast),
            focus: std::array::from_fn(|l| if self.lanes[l].focus.value() == FocusModeParam::Punchy { FocusMode::Punchy } else { FocusMode::Smooth }),
            contrast: std::array::from_fn(|l| self.lanes[l].contrast.value()),
            gain: std::array::from_fn(|l| self.lanes[l].gain.value()),
            region: (self.region_lo.value(), self.region_hi.value()),
            region_solo: self.region_solo.value(),
            lane_on: self.lanes_hdr.lane_on(),
            solo_lane: self.lanes_hdr.lane_solo.value().lane(),
        }
    }
}

// ------------------------------------------------------------------------------------------
// Mix Rebalance
// ------------------------------------------------------------------------------------------

#[derive(Enum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum FocusParam {
    #[id = "vocals"]
    Vocals,
    #[id = "bass"]
    Bass,
    #[id = "drums"]
    Drums,
}

impl FocusParam {
    pub fn stem(self) -> dsp::separation::Stem {
        match self {
            FocusParam::Vocals => dsp::separation::Stem::Vocals,
            FocusParam::Bass => dsp::separation::Stem::Bass,
            FocusParam::Drums => dsp::separation::Stem::Drums,
        }
    }
}

#[derive(Params)]
pub struct RebalanceParams {
    #[id = "on"]
    pub on: BoolParam,
    #[id = "solo"]
    pub solo: BoolParam,
    #[id = "delta"]
    pub delta: BoolParam,
    #[id = "focus"]
    pub focus: EnumParam<FocusParam>,
    #[id = "gain"]
    pub gain: FloatParam,
}

impl RebalanceParams {
    pub fn new() -> Self {
        Self {
            on: switch("Rebalance On", true),
            solo: monitor("Rebalance Solo"),
            delta: monitor("Rebalance Delta"),
            focus: EnumParam::new("Rebalance Focus", FocusParam::Vocals),
            gain: db("Rebalance Gain", 0.0, -12.0, 12.0),
        }
    }

    pub fn mode(&self) -> dsp::separation::SeparatorMode {
        dsp::separation::SeparatorMode::Rebalance { focus: self.focus.value().stem(), gain: self.gain.value() }
    }
}

// ------------------------------------------------------------------------------------------
// Match EQ
// ------------------------------------------------------------------------------------------

#[derive(Params)]
pub struct MatchLaneParams {
    #[id = "amount"]
    pub amount: FloatParam,
    #[id = "smooth"]
    pub smoothing: FloatParam,
    #[id = "lowcut"]
    pub low_cut: FloatParam,
    #[id = "highcut"]
    pub high_cut: FloatParam,
}

#[derive(Params)]
pub struct MatchEqParams {
    #[id = "on"]
    pub on: BoolParam,
    #[id = "solo"]
    pub solo: BoolParam,
    #[id = "delta"]
    pub delta: BoolParam,
    #[nested(group = "Channels")]
    pub lanes_hdr: LaneParams,
    #[nested(array, group = "Channel")]
    pub lanes: [MatchLaneParams; 2],
}

impl MatchEqParams {
    pub fn new() -> Self {
        Self {
            on: switch("Match EQ On", true),
            solo: monitor("Match EQ Solo"),
            delta: monitor("Match EQ Delta"),
            lanes_hdr: LaneParams::new("Match EQ"),
            lanes: std::array::from_fn(|l| MatchLaneParams {
                amount: pct(format!("Match EQ Amount{}", lane_suffix(l)), 50.0, 100.0),
                smoothing: pct(format!("Match EQ Smoothing{}", lane_suffix(l)), 30.0, 100.0),
                low_cut: freq(format!("Match EQ Low Cutoff{}", lane_suffix(l)), 20.0, 20.0, 20_000.0),
                high_cut: freq(format!("Match EQ High Cutoff{}", lane_suffix(l)), 20_000.0, 20.0, 20_000.0),
            }),
        }
    }

    pub fn lane(&self, l: usize) -> dsp::matcheq::MatchLane {
        let p = &self.lanes[l];
        dsp::matcheq::MatchLane { amount: p.amount.value() / 100.0, smoothing: p.smoothing.value() / 100.0, low_cut: p.low_cut.value(), high_cut: p.high_cut.value() }
    }

    pub fn settings(&self, capture: Option<dsp::matcheq::Snapshot>) -> dsp::matcheq::MatchSettings {
        dsp::matcheq::MatchSettings {
            mode: self.lanes_hdr.mode_for(ModuleKind::MatchEq),
            lanes: [self.lane(0), self.lane(1)],
            lane_on: self.lanes_hdr.lane_on(),
            solo_lane: self.lanes_hdr.lane_solo.value().lane(),
            capture,
        }
    }
}

// ------------------------------------------------------------------------------------------
// Resonance Tamer
// ------------------------------------------------------------------------------------------

#[derive(Enum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum IntensityParam {
    #[id = "low"]
    Low,
    #[id = "medium"]
    Medium,
    #[id = "high"]
    High,
}

#[derive(Params)]
pub struct ResonanceLane {
    #[id = "intensity"]
    pub intensity: EnumParam<IntensityParam>,
    #[id = "amount"]
    pub amount: FloatParam,
    #[id = "tone"]
    pub tone: FloatParam,
    #[id = "attack"]
    pub attack: FloatParam,
    #[id = "release"]
    pub release: FloatParam,
}

#[derive(Params)]
pub struct ResonanceParams {
    #[id = "on"]
    pub on: BoolParam,
    #[id = "solo"]
    pub solo: BoolParam,
    #[id = "delta"]
    pub delta: BoolParam,
    #[nested(group = "Channels")]
    pub lanes_hdr: LaneParams,
    #[id = "lo"]
    pub region_lo: FloatParam,
    #[id = "hi"]
    pub region_hi: FloatParam,
    #[id = "regsolo"]
    pub region_solo: BoolParam,
    #[nested(array, group = "Channel")]
    pub lanes: [ResonanceLane; 2],
}

impl ResonanceParams {
    pub fn new() -> Self {
        Self {
            on: switch("Resonance On", true),
            solo: monitor("Resonance Solo"),
            delta: monitor("Resonance Delta"),
            lanes_hdr: LaneParams::new("Resonance"),
            region_lo: freq("Resonance Region Low", 20.0, 20.0, 20_000.0),
            region_hi: freq("Resonance Region High", 20_000.0, 20.0, 20_000.0),
            region_solo: monitor("Resonance Region Solo"),
            lanes: std::array::from_fn(|l| ResonanceLane {
                intensity: EnumParam::new(format!("Resonance Mode{}", lane_suffix(l)), IntensityParam::Medium),
                amount: pct(format!("Resonance Amount{}", lane_suffix(l)), 50.0, 100.0),
                tone: bipolar(format!("Resonance Tone{}", lane_suffix(l)), 0.0, 100.0),
                attack: ms(format!("Resonance Attack{}", lane_suffix(l)), 10.0, 0.5, 200.0),
                release: ms(format!("Resonance Release{}", lane_suffix(l)), 120.0, 5.0, 2000.0),
            }),
        }
    }

    pub fn settings(&self) -> dsp::shaper::ShaperSettings {
        use dsp::shaper::Intensity;
        dsp::shaper::ShaperSettings {
            mode: self.lanes_hdr.mode_for(ModuleKind::ResonanceTamer),
            intensity: std::array::from_fn(|l| match self.lanes[l].intensity.value() {
                IntensityParam::Low => Intensity::Low,
                IntensityParam::Medium => Intensity::Medium,
                IntensityParam::High => Intensity::High,
            }),
            amount: std::array::from_fn(|l| self.lanes[l].amount.value() / 100.0),
            tone: std::array::from_fn(|l| self.lanes[l].tone.value()),
            attack_ms: std::array::from_fn(|l| self.lanes[l].attack.value()),
            release_ms: std::array::from_fn(|l| self.lanes[l].release.value()),
            region: (self.region_lo.value(), self.region_hi.value()),
            region_solo: self.region_solo.value(),
            lane_on: self.lanes_hdr.lane_on(),
            solo_lane: self.lanes_hdr.lane_solo.value().lane(),
        }
    }
}

// ------------------------------------------------------------------------------------------
// Tonal Balancer
// ------------------------------------------------------------------------------------------

#[derive(Enum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum TargetParam {
    #[id = "allpurpose"]
    #[name = "All-Purpose"]
    AllPurpose,
    #[id = "pop"]
    Pop,
    #[id = "hiphop"]
    #[name = "Hip-Hop"]
    HipHop,
    #[id = "electronic"]
    Electronic,
    #[id = "rock"]
    Rock,
    #[id = "acoustic"]
    Acoustic,
    #[id = "orchestral"]
    Orchestral,
    #[id = "jazz"]
    Jazz,
    #[id = "rnb"]
    #[name = "R&B"]
    RnB,
    #[id = "country"]
    Country,
    #[id = "cinematic"]
    Cinematic,
    #[id = "navigator"]
    Navigator,
}

#[derive(Enum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum BalanceModeParam {
    #[id = "shape"]
    Shape,
    #[id = "cut"]
    Cut,
}

#[derive(Params)]
pub struct TonalLane {
    #[id = "mode"]
    pub mode: EnumParam<BalanceModeParam>,
    #[id = "amount"]
    pub amount: FloatParam,
    #[id = "speed"]
    pub speed: FloatParam,
    #[id = "smooth"]
    pub smoothing: FloatParam,
    #[id = "sens"]
    pub sensitivity: FloatParam,
    #[id = "tame"]
    pub tame: BoolParam,
    #[id = "low"]
    pub low: FloatParam,
    #[id = "mid"]
    pub mid: FloatParam,
    #[id = "high"]
    pub high: FloatParam,
}

#[derive(Params)]
pub struct TonalParams {
    #[id = "on"]
    pub on: BoolParam,
    #[id = "solo"]
    pub solo: BoolParam,
    #[id = "delta"]
    pub delta: BoolParam,
    #[nested(group = "Channels")]
    pub lanes_hdr: LaneParams,
    #[id = "target"]
    pub target: EnumParam<TargetParam>,
    #[nested(array, group = "Channel")]
    pub lanes: [TonalLane; 2],
}

impl TonalParams {
    pub fn new() -> Self {
        Self {
            on: switch("Tonal On", true),
            solo: monitor("Tonal Solo"),
            delta: monitor("Tonal Delta"),
            lanes_hdr: LaneParams::new("Tonal"),
            target: EnumParam::new("Tonal Target", TargetParam::AllPurpose),
            lanes: std::array::from_fn(|l| {
                let n = |what: &str| format!("Tonal {what}{}", lane_suffix(l));
                TonalLane {
                    mode: EnumParam::new(n("Mode"), BalanceModeParam::Shape),
                    amount: pct(n("Amount"), 50.0, 100.0),
                    speed: pct(n("Speed"), 50.0, 100.0),
                    smoothing: pct(n("Smoothing"), 50.0, 100.0),
                    sensitivity: pct(n("Sensitivity"), 50.0, 100.0),
                    tame: switch(n("Tame Transients"), false),
                    low: pct(n("Low Amount"), 100.0, 100.0),
                    mid: pct(n("Mid Amount"), 100.0, 100.0),
                    high: pct(n("High Amount"), 100.0, 100.0),
                }
            }),
        }
    }

    pub fn settings(&self, target: [f32; 31]) -> dsp::stabilizer::StabilizerSettings {
        use dsp::stabilizer::{BalanceMode, StabilizerLane};
        dsp::stabilizer::StabilizerSettings {
            mode: self.lanes_hdr.mode_for(ModuleKind::TonalBalancer),
            lanes: std::array::from_fn(|l| {
                let p = &self.lanes[l];
                StabilizerLane {
                    mode: if p.mode.value() == BalanceModeParam::Shape { BalanceMode::Shape } else { BalanceMode::Cut },
                    amount: p.amount.value() / 100.0,
                    speed: p.speed.value(),
                    smoothing: p.smoothing.value(),
                    sensitivity: p.sensitivity.value(),
                    tame_transients: p.tame.value(),
                    low: p.low.value() / 100.0,
                    mid: p.mid.value() / 100.0,
                    high: p.high.value() / 100.0,
                }
            }),
            target,
            lane_on: self.lanes_hdr.lane_on(),
            solo_lane: self.lanes_hdr.lane_solo.value().lane(),
        }
    }
}

// ------------------------------------------------------------------------------------------
// Source EQ
// ------------------------------------------------------------------------------------------

#[derive(Enum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum StemShapeParam {
    #[id = "bell"]
    Bell,
    #[id = "ls"]
    #[name = "Low Shelf"]
    LowShelf,
    #[id = "hs"]
    #[name = "High Shelf"]
    HighShelf,
    #[id = "lc"]
    #[name = "Low Cut"]
    LowCut,
    #[id = "hc"]
    #[name = "High Cut"]
    HighCut,
}

#[derive(Params)]
pub struct StemNodeParams {
    #[id = "on"]
    pub on: BoolParam,
    #[id = "shape"]
    pub shape: EnumParam<StemShapeParam>,
    #[id = "freq"]
    pub freq: FloatParam,
    #[id = "gain"]
    pub gain: FloatParam,
    #[id = "q"]
    pub q: FloatParam,
}

#[derive(Params)]
pub struct StemParams {
    #[id = "on"]
    pub on: BoolParam,
    #[id = "solo"]
    pub solo: BoolParam,
    #[id = "gain"]
    pub gain: FloatParam,
    #[nested(array, group = "Node")]
    pub nodes: [StemNodeParams; 4],
}

pub const STEM_NAMES: [&str; 4] = ["Vocals", "Bass", "Drums", "Other"];

#[derive(Params)]
pub struct SourceEqParams {
    #[id = "on"]
    pub on: BoolParam,
    #[id = "solo"]
    pub solo: BoolParam,
    #[id = "delta"]
    pub delta: BoolParam,
    #[nested(array, group = "Source")]
    pub stems: [StemParams; 4],
}

impl SourceEqParams {
    pub fn new() -> Self {
        Self {
            on: switch("Source EQ On", true),
            solo: monitor("Source EQ Solo"),
            delta: monitor("Source EQ Delta"),
            stems: std::array::from_fn(|s| {
                let stem = STEM_NAMES[s];
                StemParams {
                    on: switch(format!("Source EQ {stem} On"), true),
                    solo: monitor(format!("Source EQ {stem} Solo")),
                    gain: db(format!("Source EQ {stem} Gain"), 0.0, -24.0, 12.0),
                    nodes: std::array::from_fn(|n| {
                        let name = |what: &str| format!("Source EQ {stem} Node {} {what}", n + 1);
                        StemNodeParams {
                            on: switch(name("On"), false),
                            shape: EnumParam::new(name("Shape"), StemShapeParam::Bell),
                            freq: freq(name("Frequency"), [100.0, 500.0, 2500.0, 8000.0][n], 20.0, 20_000.0),
                            gain: db(name("Gain"), 0.0, -18.0, 18.0),
                            q: q(name("Q"), 0.71),
                        }
                    }),
                }
            }),
        }
    }

    pub fn mode(&self) -> dsp::separation::SeparatorMode {
        use dsp::separation::{StemNode, StemSettings};
        dsp::separation::SeparatorMode::SourceEq(std::array::from_fn(|s| {
            let p = &self.stems[s];
            StemSettings {
                on: p.on.value(),
                solo: p.solo.value(),
                gain: p.gain.value(),
                nodes: std::array::from_fn(|n| {
                    let q = &p.nodes[n];
                    StemNode { on: q.on.value(), shape: q.shape.value().to_index() as u8, freq: q.freq.value(), gain: q.gain.value(), q: q.q.value() }
                }),
            }
        }))
    }
}

// ------------------------------------------------------------------------------------------
// Peak Restore
// ------------------------------------------------------------------------------------------

#[derive(Params)]
pub struct RestoreParams {
    #[id = "on"]
    pub on: BoolParam,
    #[id = "solo"]
    pub solo: BoolParam,
    #[id = "delta"]
    pub delta: BoolParam,
    #[id = "amount"]
    pub amount: FloatParam,
    #[id = "input"]
    pub input: FloatParam,
    #[id = "output"]
    pub output: FloatParam,
    #[id = "thr"]
    pub threshold: FloatParam,
}

impl RestoreParams {
    pub fn new() -> Self {
        Self {
            on: switch("Restore On", true),
            solo: monitor("Restore Solo"),
            delta: monitor("Restore Delta"),
            amount: pct("Restore Amount", 100.0, 200.0),
            input: db("Restore Input Gain", 0.0, -12.0, 12.0),
            output: db("Restore Output Gain", 0.0, -24.0, 12.0),
            threshold: level("Restore Threshold", -1.0, -24.0, 0.0),
        }
    }

    pub fn settings(&self) -> dsp::peak_restore::PeakRestoreSettings {
        dsp::peak_restore::PeakRestoreSettings { amount: self.amount.value() / 100.0, input_gain: self.input.value(), output_gain: self.output.value(), threshold: self.threshold.value() }
    }
}

// ------------------------------------------------------------------------------------------
// Retro Compressor
// ------------------------------------------------------------------------------------------

#[derive(Enum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum CompCharacterParam {
    #[id = "sharp"]
    Sharp,
    #[id = "balanced"]
    Balanced,
    #[id = "smooth"]
    Smooth,
}

#[derive(Params)]
pub struct RetroCompLaneParams {
    #[id = "char"]
    pub character: EnumParam<CompCharacterParam>,
    #[id = "thr"]
    pub threshold: FloatParam,
    #[id = "ratio"]
    pub ratio: FloatParam,
    #[id = "attack"]
    pub attack: FloatParam,
    #[id = "release"]
    pub release: FloatParam,
    #[id = "gain"]
    pub gain: FloatParam,
    #[id = "autogain"]
    pub auto_gain: BoolParam,
}

#[derive(Params)]
pub struct RetroCompParams {
    #[id = "on"]
    pub on: BoolParam,
    #[id = "solo"]
    pub solo: BoolParam,
    #[id = "delta"]
    pub delta: BoolParam,
    #[nested(group = "Channels")]
    pub lanes_hdr: LaneParams,
    #[id = "hpon"]
    pub hp_on: BoolParam,
    #[id = "hpfreq"]
    pub hp_freq: FloatParam,
    #[id = "bellon"]
    pub bell_on: BoolParam,
    #[id = "bellfreq"]
    pub bell_freq: FloatParam,
    #[id = "bellgain"]
    pub bell_gain: FloatParam,
    #[id = "bellq"]
    pub bell_q: FloatParam,
    #[id = "shelfon"]
    pub shelf_on: BoolParam,
    #[id = "shelffreq"]
    pub shelf_freq: FloatParam,
    #[id = "shelfgain"]
    pub shelf_gain: FloatParam,
    #[id = "fsolo"]
    pub filter_solo: BoolParam,
    #[nested(array, group = "Channel")]
    pub lanes: [RetroCompLaneParams; 2],
}

impl RetroCompParams {
    pub fn new() -> Self {
        Self {
            on: switch("Retro Comp On", true),
            solo: monitor("Retro Comp Solo"),
            delta: monitor("Retro Comp Delta"),
            lanes_hdr: LaneParams::new("Retro Comp"),
            hp_on: switch("Retro Comp Detector HP On", false),
            hp_freq: freq("Retro Comp Detector HP Freq", 80.0, 20.0, 1000.0),
            bell_on: switch("Retro Comp Detector Bell On", false),
            bell_freq: freq("Retro Comp Detector Bell Freq", 3000.0, 100.0, 15_000.0),
            bell_gain: db("Retro Comp Detector Bell Gain", 6.0, -12.0, 12.0),
            bell_q: q("Retro Comp Detector Bell Q", 0.8),
            shelf_on: switch("Retro Comp Detector Shelf On", false),
            shelf_freq: freq("Retro Comp Detector Shelf Freq", 6000.0, 1000.0, 16_000.0),
            shelf_gain: db("Retro Comp Detector Shelf Gain", 6.0, -12.0, 12.0),
            filter_solo: monitor("Retro Comp Detector Solo"),
            lanes: std::array::from_fn(|l| {
                let n = |what: &str| format!("Retro Comp {what}{}", lane_suffix(l));
                RetroCompLaneParams {
                    character: EnumParam::new(n("Mode"), CompCharacterParam::Balanced),
                    threshold: level(n("Threshold"), 0.0, -40.0, 0.0),
                    ratio: ratio(n("Ratio"), 2.0, 1.0, 20.0),
                    attack: ms(n("Attack"), 10.0, 0.1, 100.0),
                    release: ms(n("Release"), 150.0, 20.0, 3000.0),
                    gain: db(n("Gain"), 0.0, -12.0, 24.0),
                    auto_gain: switch(n("Auto Gain"), false),
                }
            }),
        }
    }

    pub fn settings(&self) -> dsp::retro::RetroCompSettings {
        use dsp::retro::{CompCharacter, DetectorFilter, RetroCompLane};
        dsp::retro::RetroCompSettings {
            mode: self.lanes_hdr.mode_for(ModuleKind::RetroCompressor),
            lanes: std::array::from_fn(|l| {
                let p = &self.lanes[l];
                RetroCompLane {
                    character: match p.character.value() {
                        CompCharacterParam::Sharp => CompCharacter::Sharp,
                        CompCharacterParam::Balanced => CompCharacter::Balanced,
                        CompCharacterParam::Smooth => CompCharacter::Smooth,
                    },
                    threshold: p.threshold.value(),
                    ratio: p.ratio.value(),
                    attack_ms: p.attack.value(),
                    release_ms: p.release.value(),
                    gain: p.gain.value(),
                    auto_gain: p.auto_gain.value(),
                }
            }),
            filter: DetectorFilter {
                hp_on: self.hp_on.value(),
                hp_freq: self.hp_freq.value(),
                bell_on: self.bell_on.value(),
                bell_freq: self.bell_freq.value(),
                bell_gain: self.bell_gain.value(),
                bell_q: self.bell_q.value(),
                shelf_on: self.shelf_on.value(),
                shelf_freq: self.shelf_freq.value(),
                shelf_gain: self.shelf_gain.value(),
            },
            filter_solo: self.filter_solo.value(),
            lane_on: self.lanes_hdr.lane_on(),
            solo_lane: self.lanes_hdr.lane_solo.value().lane(),
        }
    }
}

// ------------------------------------------------------------------------------------------
// Retro EQ
// ------------------------------------------------------------------------------------------

macro_rules! freq_enum {
    ($name:ident { $($variant:ident = $id:literal, $label:literal),* $(,)? }) => {
        #[derive(Enum, Debug, Clone, Copy, PartialEq, Eq)]
        pub enum $name {
            $(
                #[id = $id]
                #[name = $label]
                $variant,
            )*
        }
    };
}

freq_enum!(LowFreqParam { F20 = "20", "20 Hz", F30 = "30", "30 Hz", F45 = "45", "45 Hz", F60 = "60", "60 Hz", F100 = "100", "100 Hz" });
freq_enum!(HighBoostFreqParam { F3k = "3k", "3 kHz", F4k = "4k", "4 kHz", F5k = "5k", "5 kHz", F8k = "8k", "8 kHz", F10k = "10k", "10 kHz", F12k = "12k", "12 kHz", F16k = "16k", "16 kHz" });
freq_enum!(HighCutFreqParam { F5k = "5k", "5 kHz", F10k = "10k", "10 kHz", F20k = "20k", "20 kHz" });
freq_enum!(LowMidFreqParam { F200 = "200", "200 Hz", F300 = "300", "300 Hz", F500 = "500", "500 Hz", F700 = "700", "700 Hz", F1k = "1k", "1 kHz" });
freq_enum!(MidFreqParam {
    F200 = "200", "200 Hz", F300 = "300", "300 Hz", F500 = "500", "500 Hz", F700 = "700", "700 Hz", F1k = "1k", "1 kHz", F1k5 = "1k5", "1.5 kHz",
    F2k = "2k", "2 kHz", F3k = "3k", "3 kHz", F4k = "4k", "4 kHz", F5k = "5k", "5 kHz", F7k = "7k", "7 kHz",
});
freq_enum!(HighMidFreqParam { F1k5 = "1k5", "1.5 kHz", F2k = "2k", "2 kHz", F3k = "3k", "3 kHz", F4k = "4k", "4 kHz", F5k = "5k", "5 kHz" });

#[derive(Params)]
pub struct RetroEqLaneParams {
    #[id = "lowf"]
    pub low_freq: EnumParam<LowFreqParam>,
    #[id = "lowboost"]
    pub low_boost: FloatParam,
    #[id = "lowcut"]
    pub low_cut: FloatParam,
    #[id = "hbf"]
    pub high_boost_freq: EnumParam<HighBoostFreqParam>,
    #[id = "hb"]
    pub high_boost: FloatParam,
    #[id = "hbw"]
    pub high_bandwidth: FloatParam,
    #[id = "hcf"]
    pub high_cut_freq: EnumParam<HighCutFreqParam>,
    #[id = "hc"]
    pub high_cut: FloatParam,
    #[id = "lmf"]
    pub low_mid_freq: EnumParam<LowMidFreqParam>,
    #[id = "lm"]
    pub low_mid: FloatParam,
    #[id = "mf"]
    pub mid_freq: EnumParam<MidFreqParam>,
    #[id = "mcut"]
    pub mid_cut: FloatParam,
    #[id = "hmf"]
    pub high_mid_freq: EnumParam<HighMidFreqParam>,
    #[id = "hm"]
    pub high_mid: FloatParam,
}

#[derive(Params)]
pub struct RetroEqParams {
    #[id = "on"]
    pub on: BoolParam,
    #[id = "solo"]
    pub solo: BoolParam,
    #[id = "delta"]
    pub delta: BoolParam,
    #[nested(group = "Channels")]
    pub lanes_hdr: LaneParams,
    #[nested(array, group = "Channel")]
    pub lanes: [RetroEqLaneParams; 2],
}

impl RetroEqParams {
    pub fn new() -> Self {
        Self {
            on: switch("Retro EQ On", true),
            solo: monitor("Retro EQ Solo"),
            delta: monitor("Retro EQ Delta"),
            lanes_hdr: LaneParams::new("Retro EQ"),
            lanes: std::array::from_fn(|l| {
                let n = |what: &str| format!("Retro EQ {what}{}", lane_suffix(l));
                RetroEqLaneParams {
                    low_freq: EnumParam::new(n("Low Frequency"), LowFreqParam::F30),
                    low_boost: knob10(n("Low Boost"), 0.0),
                    low_cut: knob10(n("Low Cut"), 0.0),
                    high_boost_freq: EnumParam::new(n("High Boost Frequency"), HighBoostFreqParam::F8k),
                    high_boost: knob10(n("High Boost"), 0.0),
                    high_bandwidth: knob10(n("High Bandwidth"), 5.0),
                    high_cut_freq: EnumParam::new(n("High Cut Frequency"), HighCutFreqParam::F20k),
                    high_cut: knob10(n("High Cut"), 0.0),
                    low_mid_freq: EnumParam::new(n("Low-Mid Frequency"), LowMidFreqParam::F300),
                    low_mid: knob10(n("Low-Mid Boost"), 0.0),
                    mid_freq: EnumParam::new(n("Mid Frequency"), MidFreqParam::F1k),
                    mid_cut: knob10(n("Mid Cut"), 0.0),
                    high_mid_freq: EnumParam::new(n("High-Mid Frequency"), HighMidFreqParam::F3k),
                    high_mid: knob10(n("High-Mid Boost"), 0.0),
                }
            }),
        }
    }

    pub fn lane(&self, l: usize) -> dsp::retro::RetroEqLane {
        let p = &self.lanes[l];
        dsp::retro::RetroEqLane {
            low_freq: p.low_freq.value().to_index(),
            low_boost: p.low_boost.value(),
            low_cut: p.low_cut.value(),
            high_boost_freq: p.high_boost_freq.value().to_index(),
            high_boost: p.high_boost.value(),
            high_bandwidth: p.high_bandwidth.value(),
            high_cut_freq: p.high_cut_freq.value().to_index(),
            high_cut: p.high_cut.value(),
            low_mid_freq: p.low_mid_freq.value().to_index(),
            low_mid: p.low_mid.value(),
            mid_freq: p.mid_freq.value().to_index(),
            mid_cut: p.mid_cut.value(),
            high_mid_freq: p.high_mid_freq.value().to_index(),
            high_mid: p.high_mid.value(),
        }
    }

    pub fn settings(&self) -> dsp::retro::RetroEqSettings {
        dsp::retro::RetroEqSettings {
            mode: self.lanes_hdr.mode_for(ModuleKind::RetroEq),
            lanes: [self.lane(0), self.lane(1)],
            lane_on: self.lanes_hdr.lane_on(),
            solo_lane: self.lanes_hdr.lane_solo.value().lane(),
        }
    }
}

// ------------------------------------------------------------------------------------------
// Retro Limiter and Tape
// ------------------------------------------------------------------------------------------

#[derive(Enum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum LimCharacterParam {
    #[id = "analog"]
    Analog,
    #[id = "tube"]
    Tube,
    #[id = "modern"]
    Modern,
}

#[derive(Params)]
pub struct RetroLimParams {
    #[id = "on"]
    pub on: BoolParam,
    #[id = "solo"]
    pub solo: BoolParam,
    #[id = "delta"]
    pub delta: BoolParam,
    #[id = "mode"]
    pub character: EnumParam<LimCharacterParam>,
    #[id = "thr"]
    pub threshold: FloatParam,
    #[id = "ceiling"]
    pub ceiling: FloatParam,
    #[id = "link"]
    pub link: BoolParam,
    #[id = "tp"]
    pub true_peak: BoolParam,
    #[id = "char"]
    pub speed: FloatParam,
}

impl RetroLimParams {
    pub fn new() -> Self {
        Self {
            on: switch("Retro Lim On", true),
            solo: monitor("Retro Lim Solo"),
            delta: monitor("Retro Lim Delta"),
            character: EnumParam::new("Retro Lim Mode", LimCharacterParam::Analog),
            threshold: level("Retro Lim Threshold", 0.0, -30.0, 0.0),
            ceiling: level("Retro Lim Ceiling", -0.3, -30.0, 0.0),
            link: switch("Retro Lim Link", false),
            true_peak: switch("Retro Lim True Peak", false),
            speed: FloatParam::new("Retro Lim Character", 5.0, FloatRange::Linear { min: 0.0, max: 10.0 }).with_step_size(0.01).with_value_to_string(formatters::v2s_f32_rounded(2)),
        }
    }

    pub fn settings(&self) -> dsp::retro::RetroLimiterSettings {
        use dsp::retro::LimiterCharacter;
        dsp::retro::RetroLimiterSettings {
            character: match self.character.value() {
                LimCharacterParam::Analog => LimiterCharacter::Analog,
                LimCharacterParam::Tube => LimiterCharacter::Tube,
                LimCharacterParam::Modern => LimiterCharacter::Modern,
            },
            threshold: self.threshold.value(),
            ceiling: self.ceiling.value(),
            true_peak: self.true_peak.value(),
            speed: self.speed.value(),
        }
    }
}

#[derive(Enum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum TapeSpeedParam {
    #[id = "7.5"]
    #[name = "7.5 ips"]
    Ips7,
    #[id = "15"]
    #[name = "15 ips"]
    Ips15,
    #[id = "30"]
    #[name = "30 ips"]
    Ips30,
}

#[derive(Params)]
pub struct RetroTapeParams {
    #[id = "on"]
    pub on: BoolParam,
    #[id = "solo"]
    pub solo: BoolParam,
    #[id = "delta"]
    pub delta: BoolParam,
    #[id = "speed"]
    pub speed: EnumParam<TapeSpeedParam>,
    #[id = "drive"]
    pub drive: FloatParam,
    #[id = "bias"]
    pub bias: FloatParam,
    #[id = "harm"]
    pub harmonics: FloatParam,
    #[id = "lowemph"]
    pub low_emphasis: FloatParam,
    #[id = "highemph"]
    pub high_emphasis: FloatParam,
}

impl RetroTapeParams {
    pub fn new() -> Self {
        Self {
            on: switch("Retro Tape On", true),
            solo: monitor("Retro Tape Solo"),
            delta: monitor("Retro Tape Delta"),
            speed: EnumParam::new("Retro Tape Speed", TapeSpeedParam::Ips15),
            drive: db("Retro Tape Input Drive", 0.0, -12.0, 18.0),
            bias: bipolar("Retro Tape Bias", 0.0, 100.0),
            harmonics: pct("Retro Tape Harmonics", 20.0, 100.0),
            low_emphasis: knob10("Retro Tape Low Emphasis", 3.0),
            high_emphasis: knob10("Retro Tape High Emphasis", 4.0),
        }
    }

    pub fn settings(&self) -> dsp::retro::RetroTapeSettings {
        use dsp::retro::TapeSpeed;
        dsp::retro::RetroTapeSettings {
            speed: match self.speed.value() {
                TapeSpeedParam::Ips7 => TapeSpeed::Ips7,
                TapeSpeedParam::Ips15 => TapeSpeed::Ips15,
                TapeSpeedParam::Ips30 => TapeSpeed::Ips30,
            },
            drive: self.drive.value(),
            bias: self.bias.value(),
            harmonics: self.harmonics.value(),
            low_emphasis: self.low_emphasis.value(),
            high_emphasis: self.high_emphasis.value(),
        }
    }
}
