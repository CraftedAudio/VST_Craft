//! SoundSculptor's host parameters. IDs are stored in projects and presets: never change one
//! after release. Each module's IDs start with its key (`filter_`, `verb_`, ...).
//!
//! Per module: On, and per band (`_1` low, `_2` mid, `_3` high) the Mix, each lane's control
//! (`v1`, `v2`: the offset of its wave) and each lane's palette wave (`w1`, `w2`). Then the
//! module's settings. The drawn waves, timing, envelopes and the chain itself are in the patch.

use audiocrew_dsp::sculpt::fx::{basic, comp::CompSet, crush::CrushSet, drive::DriveSet, echo::EchoSet, filter::FilterSet, flow::FlowSet, noise::NoiseSet, pitch::PitchSet, reverb::ReverbSet, time::TimeSet};
use audiocrew_dsp::sculpt::patch::{Kind, Patch};
use audiocrew_dsp::sculpt::Controls;
use craft_dsp::units;
use nice_plug::prelude::*;
use std::sync::{Arc, RwLock};

pub const BAND_NAMES: [&str; 3] = ["Low", "Mid", "High"];

// ----- Menus (stored by name in presets) -----

#[derive(Enum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum TimeRange {
    #[name = "Linked"]
    Linked,
    #[name = "1 Bar"]
    Bar1,
    #[name = "2 Bars"]
    Bar2,
    #[name = "4 Bars"]
    Bar4,
    #[name = "8 Bars"]
    Bar8,
    #[name = "2.5 ms"]
    Ms2,
    #[name = "10 ms"]
    Ms10,
    #[name = "20 ms"]
    Ms20,
}

#[derive(Enum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum PitchMode {
    Complex,
    Vocals,
    Drums,
    Vintage,
}

#[derive(Enum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum Grain {
    Short,
    Medium,
    Long,
}

#[derive(Enum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum DriveStyle {
    #[name = "Soft Clip"]
    SoftClip,
    #[name = "Smooth Clip"]
    SmoothClip,
    #[name = "Hard Clip"]
    HardClip,
    #[name = "Soft Square"]
    SoftSquare,
    #[name = "Hard Square"]
    HardSquare,
    #[name = "Soft Rectify"]
    SoftRectify,
    #[name = "Hard Rectify"]
    HardRectify,
    #[name = "Skew Fold"]
    SkewFold,
    #[name = "Sine Fold"]
    SineFold,
    #[name = "Triangle Fold"]
    TriangleFold,
    #[name = "Saw Fold"]
    SawFold,
    #[name = "Extreme Fold"]
    ExtremeFold,
}

#[derive(Enum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum FilterShape {
    #[name = "Low-pass"]
    LowPass,
    #[name = "High-pass"]
    HighPass,
    #[name = "Band-pass"]
    BandPass,
    Notch,
    Peak,
}

#[derive(Enum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum Flavor {
    Clean,
    Warm,
}

#[derive(Enum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum Slope {
    #[name = "6 dB"]
    Db6,
    #[name = "12 dB"]
    Db12,
    #[name = "24 dB"]
    Db24,
}

#[derive(Enum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum FlowType {
    Off,
    Flanger,
    Phaser,
}

#[derive(Enum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum Polarity {
    #[name = "+"]
    Plus,
    #[name = "-"]
    Minus,
}

#[derive(Enum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stages {
    #[name = "4"]
    S4,
    #[name = "8"]
    S8,
    #[name = "12"]
    S12,
    #[name = "16"]
    S16,
}

#[derive(Enum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum PanLaw {
    #[name = "Balance 3 dB"]
    Bal3,
    #[name = "Balance 4.5 dB"]
    Bal45,
    #[name = "Balance 6 dB"]
    Bal6,
    #[name = "Balance 0 dB"]
    Bal0,
    #[name = "Combined"]
    Combined,
}

#[derive(Enum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum EchoNote {
    #[name = "1/64"]
    N64,
    #[name = "1/32T"]
    N32T,
    #[name = "1/64D"]
    N64D,
    #[name = "1/32"]
    N32,
    #[name = "1/16T"]
    N16T,
    #[name = "1/32D"]
    N32D,
    #[name = "1/16"]
    N16,
    #[name = "1/8T"]
    N8T,
    #[name = "1/16D"]
    N16D,
    #[name = "1/8"]
    N8,
    #[name = "1/4T"]
    N4T,
    #[name = "1/8D"]
    N8D,
    #[name = "1/4"]
    N4,
    #[name = "1/2T"]
    N2T,
    #[name = "1/4D"]
    N4D,
    #[name = "1/2"]
    N2,
    #[name = "1/1T"]
    N1T,
    #[name = "1/2D"]
    N2D,
    #[name = "1/1"]
    N1,
    #[name = "1/1D"]
    N1D,
    #[name = "2/1"]
    N21,
}

// ----- Formatting helpers -----

fn pct(name: impl Into<String>, default: f32, min: f32, max: f32) -> FloatParam {
    FloatParam::new(name, default, FloatRange::Linear { min, max })
        .with_step_size(0.1)
        .with_value_to_string(Arc::new(|v| format!("{v:.0} %")))
        .with_string_to_value(Arc::new(audiocrew_kit::parse_pct))
}

fn db(name: impl Into<String>, default: f32, min: f32, max: f32) -> FloatParam {
    FloatParam::new(name, default, FloatRange::Linear { min, max })
        .with_step_size(0.1)
        .with_smoother(SmoothingStyle::Linear(20.0))
        .with_value_to_string(Arc::new(|v| format!("{v:+.1} dB")))
        .with_string_to_value(Arc::new(|s| units::parse_db(s).map(|v| v as f32)))
}

fn ms(name: impl Into<String>, default: f32, min: f32, max: f32, factor: f32) -> FloatParam {
    FloatParam::new(name, default, FloatRange::Skewed { min, max, factor })
        .with_value_to_string(Arc::new(|v| if v < 10.0 { format!("{v:.2} ms") } else if v < 1000.0 { format!("{v:.0} ms") } else { format!("{:.2} s", v / 1000.0) }))
        .with_string_to_value(Arc::new(|s| {
            let t = s.trim().to_ascii_lowercase();
            if let Some(x) = t.strip_suffix("ms") {
                x.trim().parse().ok()
            } else if let Some(x) = t.strip_suffix('s') {
                x.trim().parse::<f32>().ok().map(|v| v * 1000.0)
            } else {
                t.parse().ok()
            }
        }))
}

fn hz(name: impl Into<String>, default: f32, min: f32, max: f32) -> FloatParam {
    FloatParam::new(name, default, FloatRange::Skewed { min, max, factor: FloatRange::skew_factor(-2.0) })
        .with_value_to_string(Arc::new(|v| units::format_freq(v as f64)))
        .with_string_to_value(Arc::new(|s| units::parse_freq(s).map(|v| v as f32)))
}

fn semis(name: impl Into<String>, range: f32) -> FloatParam {
    FloatParam::new(name, 0.0, FloatRange::Linear { min: -range, max: range })
        .with_step_size(0.1)
        .with_value_to_string(Arc::new(|v| format!("{v:+.1} st")))
        .with_string_to_value(Arc::new(|s| s.trim().trim_end_matches("st").trim().parse().ok()))
}

// ----- Per band -----

#[derive(Params)]
pub struct BandParams {
    #[id = "mix"]
    pub mix: FloatParam,
    /// Lane 1's control: moves the whole wave up or down.
    #[id = "v1"]
    pub v1: FloatParam,
    #[id = "v2"]
    pub v2: FloatParam,
    /// The palette wave loaded into lane 1 (0 = none).
    #[id = "w1"]
    pub w1: IntParam,
    #[id = "w2"]
    pub w2: IntParam,
}

impl BandParams {
    fn new(kind: Kind, band: usize) -> Self {
        let lanes = kind.lanes();
        let bn = BAND_NAMES[band];
        let mk = kind.name();
        let lane_param = |i: usize| {
            let name = lanes.get(i).map_or("Unused", |l| l.name);
            let p = FloatParam::new(format!("{mk} {name} {bn}"), 0.0, FloatRange::Linear { min: -1.0, max: 1.0 })
                .with_step_size(0.001)
                .with_value_to_string(Arc::new(|v| format!("{:+.1} %", v * 100.0)))
                .with_string_to_value(Arc::new(|s| audiocrew_kit::parse_pct(s).map(|v| v / 100.0)));
            if i < lanes.len() {
                p
            } else {
                p.hide()
            }
        };
        let wave_param = |i: usize| {
            let name = lanes.get(i).map_or("Unused", |l| l.name);
            let p = IntParam::new(format!("{mk} {name} {bn} Wave"), 0, IntRange::Linear { min: 0, max: 9 })
                .with_value_to_string(Arc::new(|v| if v == 0 { "Own".into() } else { format!("Palette {v}") }))
                .with_string_to_value(Arc::new(|s| {
                    let t = s.trim().to_ascii_lowercase();
                    if t == "own" {
                        Some(0)
                    } else {
                        t.trim_start_matches("palette").trim().parse().ok()
                    }
                }));
            if i < lanes.len() {
                p
            } else {
                p.hide()
            }
        };
        Self {
            mix: pct(format!("{mk} Mix {bn}"), 100.0, 0.0, 100.0),
            v1: lane_param(0),
            v2: lane_param(1),
            w1: wave_param(0),
            w2: wave_param(1),
        }
    }

    pub fn shift(&self, lane: usize) -> &FloatParam {
        if lane == 0 {
            &self.v1
        } else {
            &self.v2
        }
    }

    pub fn wave(&self, lane: usize) -> &IntParam {
        if lane == 0 {
            &self.w1
        } else {
            &self.w2
        }
    }
}

#[derive(Params)]
pub struct ModuleParams {
    #[id = "on"]
    pub on: BoolParam,
    #[nested(array, group = "Band")]
    pub bands: [BandParams; 3],
}

impl ModuleParams {
    fn new(kind: Kind) -> Self {
        Self { on: BoolParam::new(format!("{} On", kind.name()), true), bands: std::array::from_fn(|b| BandParams::new(kind, b)) }
    }
}

// ----- Settings per module -----

#[derive(Params)]
pub struct TimeParams {
    #[id = "range"]
    pub range: EnumParam<TimeRange>,
    #[id = "steps"]
    pub smooth: BoolParam,
}

#[derive(Params)]
pub struct PitchParams {
    #[id = "mode"]
    pub mode: EnumParam<PitchMode>,
    #[id = "grain"]
    pub grain: EnumParam<Grain>,
    #[id = "vgrain"]
    pub vintage_grain: FloatParam,
    #[id = "flink"]
    pub formant_link: BoolParam,
    #[id = "density"]
    pub density: FloatParam,
}

#[derive(Params)]
pub struct DriveParams {
    #[id = "style"]
    pub style: EnumParam<DriveStyle>,
    #[id = "input"]
    pub input: FloatParam,
    #[id = "output"]
    pub output: FloatParam,
    #[id = "grip"]
    pub grip: FloatParam,
    #[id = "push"]
    pub push: FloatParam,
    #[id = "accent"]
    pub accent: FloatParam,
    #[id = "tone"]
    pub tone: FloatParam,
}

#[derive(Params)]
pub struct NoiseParams {
    #[id = "trim"]
    pub trim: FloatParam,
    #[id = "hp"]
    pub hp: FloatParam,
    #[id = "lp"]
    pub lp: FloatParam,
    #[id = "mono"]
    pub mono: BoolParam,
    #[id = "only"]
    pub only: BoolParam,
}

#[derive(Params)]
pub struct ReverbParams {
    #[id = "predelay"]
    pub predelay: FloatParam,
    #[id = "decay"]
    pub decay: FloatParam,
    #[id = "gated"]
    pub gated: BoolParam,
    #[id = "width"]
    pub width: FloatParam,
    #[id = "size"]
    pub size: FloatParam,
    #[id = "clear"]
    pub clear: BoolParam,
    #[id = "dry"]
    pub dry: FloatParam,
    #[id = "wet"]
    pub wet: FloatParam,
}

#[derive(Params)]
pub struct FilterParams {
    #[id = "shape"]
    pub shape: EnumParam<FilterShape>,
    #[id = "flavor"]
    pub flavor: EnumParam<Flavor>,
    #[id = "slope"]
    pub slope: EnumParam<Slope>,
    #[id = "stereo"]
    pub stereo: FloatParam,
    #[id = "dist"]
    pub dist: FloatParam,
    #[id = "safe"]
    pub safe: BoolParam,
    #[id = "hard"]
    pub hard: BoolParam,
}

#[derive(Params)]
pub struct FlowParams {
    #[id = "type"]
    pub kind: EnumParam<FlowType>,
    #[id = "polarity"]
    pub polarity: EnumParam<Polarity>,
    #[id = "stages"]
    pub stages: EnumParam<Stages>,
    #[id = "stereo"]
    pub stereo: FloatParam,
}

#[derive(Params)]
pub struct CrushParams {
    #[id = "push"]
    pub push: FloatParam,
    #[id = "dither"]
    pub dither: FloatParam,
    #[id = "jitter"]
    pub jitter: FloatParam,
    #[id = "prefilter"]
    pub prefilter: BoolParam,
    #[id = "treble"]
    pub treble: FloatParam,
}

#[derive(Params)]
pub struct VolumeParams {
    #[id = "trim"]
    pub trim: FloatParam,
}

#[derive(Params)]
pub struct PanParams {
    #[id = "law"]
    pub law: EnumParam<PanLaw>,
    #[id = "haas"]
    pub haas: FloatParam,
    #[id = "range"]
    pub range: FloatParam,
}

#[derive(Params)]
pub struct WidthParams {
    #[id = "gain"]
    pub gain: FloatParam,
}

#[derive(Params)]
pub struct EchoParams {
    #[id = "sync"]
    pub sync: BoolParam,
    #[id = "note"]
    pub note: EnumParam<EchoNote>,
    #[id = "time"]
    pub time: FloatParam,
    #[id = "pingpong"]
    pub ping_pong: BoolParam,
    #[id = "lowcut"]
    pub low_cut: FloatParam,
    #[id = "highcut"]
    pub high_cut: FloatParam,
    #[id = "dry"]
    pub dry: FloatParam,
    #[id = "wet"]
    pub wet: FloatParam,
}

#[derive(Params)]
pub struct CompBandParams {
    #[id = "thr"]
    pub threshold: FloatParam,
    #[id = "ratio"]
    pub ratio: FloatParam,
    #[id = "attack"]
    pub attack: FloatParam,
    #[id = "hold"]
    pub hold: FloatParam,
    #[id = "release"]
    pub release: FloatParam,
    #[id = "adaptive"]
    pub adaptive: BoolParam,
    #[id = "makeup"]
    pub makeup: FloatParam,
    #[id = "automakeup"]
    pub auto_makeup: BoolParam,
}

impl CompBandParams {
    fn new(band: usize) -> Self {
        let bn = BAND_NAMES[band];
        Self {
            threshold: db(format!("Compressor Threshold {bn}"), -18.0, -60.0, 0.0),
            ratio: FloatParam::new(format!("Compressor Ratio {bn}"), 2.0, FloatRange::Skewed { min: 1.0, max: 100.0, factor: FloatRange::skew_factor(-2.2) })
                .with_value_to_string(Arc::new(|v| if v < 10.0 { format!("{v:.2}:1") } else { format!("{v:.0}:1") }))
                .with_string_to_value(Arc::new(|s| s.trim().trim_end_matches(":1").trim().parse().ok())),
            attack: ms(format!("Compressor Attack {bn}"), 10.0, 0.01, 200.0, FloatRange::skew_factor(-2.0)),
            hold: ms(format!("Compressor Hold {bn}"), 0.0, 0.0, 500.0, FloatRange::skew_factor(-1.5)),
            release: ms(format!("Compressor Release {bn}"), 150.0, 50.0, 2000.0, FloatRange::skew_factor(-1.2)),
            adaptive: BoolParam::new(format!("Compressor Adaptive Release {bn}"), false),
            makeup: db(format!("Compressor Makeup {bn}"), 0.0, -12.0, 24.0),
            auto_makeup: BoolParam::new(format!("Compressor Auto Makeup {bn}"), true),
        }
    }
}

#[derive(Params)]
pub struct CompParams {
    #[nested(array, group = "Band")]
    pub bands: [CompBandParams; 3],
}

#[derive(Params)]
pub struct SculptParams {
    /// The editor window's size in this instance, saved with the project.
    #[persist = "editor-size"]
    pub window: craft_gui::window::Remembered,
    #[persist = "patch"]
    pub patch: Arc<RwLock<Patch>>,

    #[id = "mastermix"]
    pub master_mix: FloatParam,
    #[id = "bypass"]
    pub bypass: BoolParam,

    #[nested(id_prefix = "time", group = "Time")]
    pub time: ModuleParams,
    #[nested(id_prefix = "pitch", group = "Pitch")]
    pub pitch: ModuleParams,
    #[nested(id_prefix = "drive", group = "Drive")]
    pub drive: ModuleParams,
    #[nested(id_prefix = "noise", group = "Noise")]
    pub noise: ModuleParams,
    #[nested(id_prefix = "verb", group = "Reverb")]
    pub reverb: ModuleParams,
    #[nested(id_prefix = "filter", group = "Filter")]
    pub filter: ModuleParams,
    #[nested(id_prefix = "flow", group = "Flow")]
    pub flow: ModuleParams,
    #[nested(id_prefix = "crush", group = "Crush")]
    pub crush: ModuleParams,
    #[nested(id_prefix = "vol", group = "Volume")]
    pub volume: ModuleParams,
    #[nested(id_prefix = "pan", group = "Pan")]
    pub pan: ModuleParams,
    #[nested(id_prefix = "width", group = "Width")]
    pub width: ModuleParams,
    #[nested(id_prefix = "echo", group = "Echo")]
    pub echo: ModuleParams,
    #[nested(id_prefix = "comp", group = "Compressor")]
    pub comp: ModuleParams,
    #[nested(id_prefix = "scope", group = "Scope")]
    pub scope: ModuleParams,

    #[nested(id_prefix = "time", group = "Time")]
    pub time_set: TimeParams,
    #[nested(id_prefix = "pitch", group = "Pitch")]
    pub pitch_set: PitchParams,
    #[nested(id_prefix = "drive", group = "Drive")]
    pub drive_set: DriveParams,
    #[nested(id_prefix = "noise", group = "Noise")]
    pub noise_set: NoiseParams,
    #[nested(id_prefix = "verb", group = "Reverb")]
    pub reverb_set: ReverbParams,
    #[nested(id_prefix = "filter", group = "Filter")]
    pub filter_set: FilterParams,
    #[nested(id_prefix = "flow", group = "Flow")]
    pub flow_set: FlowParams,
    #[nested(id_prefix = "crush", group = "Crush")]
    pub crush_set: CrushParams,
    #[nested(id_prefix = "vol", group = "Volume")]
    pub volume_set: VolumeParams,
    #[nested(id_prefix = "pan", group = "Pan")]
    pub pan_set: PanParams,
    #[nested(id_prefix = "width", group = "Width")]
    pub width_set: WidthParams,
    #[nested(id_prefix = "echo", group = "Echo")]
    pub echo_set: EchoParams,
    #[nested(id_prefix = "comp", group = "Compressor")]
    pub comp_set: CompParams,
}

impl Default for SculptParams {
    fn default() -> Self {
        let mk = ModuleParams::new;
        Self {
            window: Default::default(),
            patch: Arc::new(RwLock::new(Patch::default())),
            master_mix: pct("Master Mix", 100.0, 0.0, 100.0),
            bypass: BoolParam::new("Bypass", false),
            time: mk(Kind::Time),
            pitch: mk(Kind::Pitch),
            drive: mk(Kind::Drive),
            noise: mk(Kind::Noise),
            reverb: mk(Kind::Reverb),
            filter: mk(Kind::Filter),
            flow: mk(Kind::Flow),
            crush: mk(Kind::Crush),
            volume: mk(Kind::Volume),
            pan: mk(Kind::Pan),
            width: mk(Kind::Width),
            echo: mk(Kind::Echo),
            comp: mk(Kind::Comp),
            scope: mk(Kind::Scope),
            time_set: TimeParams { range: EnumParam::new("Time Range", TimeRange::Linked), smooth: BoolParam::new("Time Smooth Steps", true) },
            pitch_set: PitchParams {
                mode: EnumParam::new("Pitch Mode", PitchMode::Complex),
                grain: EnumParam::new("Pitch Grain Size", Grain::Short),
                vintage_grain: ms("Pitch Vintage Grain", 40.0, 5.0, 120.0, FloatRange::skew_factor(-1.0)),
                formant_link: BoolParam::new("Pitch Formant Link", false),
                density: pct("Pitch Density", 70.0, 0.0, 100.0),
            },
            drive_set: DriveParams {
                style: EnumParam::new("Drive Style", DriveStyle::SoftClip),
                input: db("Drive Input", 0.0, -12.0, 36.0),
                output: db("Drive Output", 0.0, -36.0, 12.0),
                grip: pct("Drive Grip", 0.0, 0.0, 100.0),
                push: pct("Drive Push", 0.0, -100.0, 100.0),
                accent: pct("Drive Accent", 0.0, -100.0, 100.0),
                tone: pct("Drive Tone", 0.0, -100.0, 100.0),
            },
            noise_set: NoiseParams {
                trim: db("Noise Trim", 0.0, -48.0, 12.0),
                hp: hz("Noise High-pass", 120.0, 20.0, 20000.0),
                lp: hz("Noise Low-pass", 20000.0, 20.0, 20000.0),
                mono: BoolParam::new("Noise Mono", false),
                only: BoolParam::new("Noise Only", false),
            },
            reverb_set: ReverbParams {
                predelay: ms("Reverb Pre-Delay", 0.0, 0.0, 500.0, FloatRange::skew_factor(-1.0)),
                decay: pct("Reverb Decay", 100.0, 5.0, 100.0),
                gated: BoolParam::new("Reverb Gated", false),
                width: pct("Reverb Width", 100.0, 0.0, 200.0),
                size: pct("Reverb Size", 100.0, 50.0, 200.0),
                clear: BoolParam::new("Reverb Clear Tails", false),
                dry: pct("Reverb Dry", 100.0, 0.0, 100.0).with_smoother(SmoothingStyle::Linear(20.0)),
                wet: pct("Reverb Wet", 35.0, 0.0, 100.0).with_smoother(SmoothingStyle::Linear(20.0)),
            },
            filter_set: FilterParams {
                shape: EnumParam::new("Filter Type", FilterShape::LowPass),
                flavor: EnumParam::new("Filter Flavor", Flavor::Clean),
                slope: EnumParam::new("Filter Slope", Slope::Db12),
                stereo: semis("Filter Stereo", 60.0),
                dist: pct("Filter Dist", 30.0, 0.0, 100.0),
                safe: BoolParam::new("Filter Safe Res", true),
                hard: BoolParam::new("Filter Hard Dist", false),
            },
            flow_set: FlowParams {
                kind: EnumParam::new("Flow Type", FlowType::Flanger),
                polarity: EnumParam::new("Flow Mode", Polarity::Plus),
                stages: EnumParam::new("Flow Stages", Stages::S8),
                stereo: semis("Flow Stereo", 60.0),
            },
            crush_set: CrushParams {
                push: pct("Crush Push", 0.0, -100.0, 100.0),
                dither: pct("Crush Dither", 0.0, 0.0, 100.0),
                jitter: pct("Crush Jitter", 0.0, 0.0, 100.0),
                prefilter: BoolParam::new("Crush Pre-Filter", true),
                treble: pct("Crush Treble", 100.0, 0.0, 100.0),
            },
            volume_set: VolumeParams { trim: db("Volume Trim", 0.0, -24.0, 24.0) },
            pan_set: PanParams {
                law: EnumParam::new("Pan Law", PanLaw::Bal3),
                haas: pct("Pan Haas", 0.0, 0.0, 100.0),
                range: ms("Pan Haas Range", 2.0, 0.0, 40.0, FloatRange::skew_factor(-1.5)),
            },
            width_set: WidthParams { gain: db("Width Gain", 0.0, -12.0, 12.0) },
            echo_set: EchoParams {
                sync: BoolParam::new("Echo Sync", true),
                note: EnumParam::new("Echo Note", EchoNote::N8D),
                time: ms("Echo Time", 375.0, 1.0, 2000.0, FloatRange::skew_factor(-1.5)),
                ping_pong: BoolParam::new("Echo Ping-Pong", true),
                low_cut: hz("Echo Low Cut", 120.0, 20.0, 2000.0),
                high_cut: hz("Echo High Cut", 8000.0, 1000.0, 20000.0),
                dry: pct("Echo Dry", 100.0, 0.0, 100.0).with_smoother(SmoothingStyle::Linear(20.0)),
                wet: pct("Echo Wet", 50.0, 0.0, 100.0).with_smoother(SmoothingStyle::Linear(20.0)),
            },
            comp_set: CompParams { bands: std::array::from_fn(CompBandParams::new) },
        }
    }
}

impl SculptParams {
    pub fn module(&self, k: Kind) -> &ModuleParams {
        match k {
            Kind::Time => &self.time,
            Kind::Pitch => &self.pitch,
            Kind::Drive => &self.drive,
            Kind::Noise => &self.noise,
            Kind::Reverb => &self.reverb,
            Kind::Filter => &self.filter,
            Kind::Flow => &self.flow,
            Kind::Crush => &self.crush,
            Kind::Volume => &self.volume,
            Kind::Pan => &self.pan,
            Kind::Width => &self.width,
            Kind::Echo => &self.echo,
            Kind::Comp => &self.comp,
            Kind::Scope => &self.scope,
        }
    }

    pub fn reverb_settings(&self) -> ReverbSet {
        let r = &self.reverb_set;
        ReverbSet {
            predelay_ms: r.predelay.value(),
            decay: r.decay.value() / 100.0,
            gated: r.gated.value(),
            width: r.width.value() / 100.0,
            size: r.size.value() / 100.0,
            clear: r.clear.value(),
            dry: r.dry.value() / 100.0,
            wet: r.wet.value() / 100.0,
        }
    }

    /// The engine's controls. `step` advances the smoothers by that many samples (0 = read the
    /// current values without smoothing).
    pub fn controls(&self, step: u32) -> Controls {
        let f = |p: &FloatParam| if step > 0 { p.smoothed.next_step(step) } else { p.value() };
        let mut c = Controls { master_mix: self.master_mix.value() / 100.0, bypass: self.bypass.value(), ..Controls::default() };
        for k in Kind::ALL {
            let m = self.module(k);
            let i = k.index();
            c.on[i] = m.on.value();
            for b in 0..3 {
                let bp = &m.bands[b];
                c.mix[i][b] = bp.mix.value() / 100.0;
                c.shift[i][b] = [bp.v1.value(), bp.v2.value()];
                c.wave[i][b] = [bp.w1.value() as u8, bp.w2.value() as u8];
            }
        }
        let t = &self.time_set;
        c.time = TimeSet { range: t.range.value().to_index() as u8, smooth_steps: t.smooth.value() };
        let p = &self.pitch_set;
        c.pitch = PitchSet {
            mode: p.mode.value().to_index() as u8,
            grain: p.grain.value().to_index() as u8,
            vintage_ms: p.vintage_grain.value(),
            formant_link: p.formant_link.value(),
            density: p.density.value() / 100.0,
        };
        let d = &self.drive_set;
        c.drive = DriveSet {
            style: d.style.value().to_index() as u8,
            input_db: f(&d.input),
            output_db: f(&d.output),
            grip: d.grip.value() / 100.0,
            push: d.push.value() / 100.0,
            accent: d.accent.value() / 100.0,
            tone: d.tone.value() / 100.0,
        };
        let n = &self.noise_set;
        c.noise = NoiseSet { trim_db: f(&n.trim), hp_hz: n.hp.value(), lp_hz: n.lp.value(), mono: n.mono.value(), only: n.only.value() };
        let mut r = self.reverb_settings();
        r.dry = f(&self.reverb_set.dry) / 100.0;
        r.wet = f(&self.reverb_set.wet) / 100.0;
        c.reverb = r;
        let fl = &self.filter_set;
        c.filter = FilterSet {
            shape: fl.shape.value().to_index() as u8,
            warm: fl.flavor.value() == Flavor::Warm,
            slope: fl.slope.value().to_index() as u8,
            stereo: fl.stereo.value(),
            dist: fl.dist.value() / 100.0,
            safe: fl.safe.value(),
            hard: fl.hard.value(),
        };
        let fw = &self.flow_set;
        c.flow = FlowSet { kind: fw.kind.value().to_index() as u8, negative: fw.polarity.value() == Polarity::Minus, stages: fw.stages.value().to_index() as u8, stereo: fw.stereo.value() };
        let cr = &self.crush_set;
        c.crush = CrushSet { push: cr.push.value() / 100.0, dither: cr.dither.value() / 100.0, jitter: cr.jitter.value() / 100.0, prefilter: cr.prefilter.value(), treble: cr.treble.value() / 100.0 };
        c.volume = basic::VolumeSet { trim_db: f(&self.volume_set.trim) };
        let pn = &self.pan_set;
        c.pan = basic::PanSet { law: pn.law.value().to_index() as u8, haas: pn.haas.value() / 100.0, range_ms: pn.range.value() };
        c.width = basic::WidthSet { gain_db: f(&self.width_set.gain) };
        let e = &self.echo_set;
        c.echo = EchoSet {
            sync: e.sync.value(),
            note: e.note.value().to_index() as u8,
            time_ms: e.time.value(),
            ping_pong: e.ping_pong.value(),
            low_cut: e.low_cut.value(),
            high_cut: e.high_cut.value(),
            dry: f(&e.dry) / 100.0,
            wet: f(&e.wet) / 100.0,
        };
        for b in 0..3 {
            let cb = &self.comp_set.bands[b];
            c.comp[b] = CompSet {
                threshold_db: f(&cb.threshold),
                ratio: cb.ratio.value(),
                attack_ms: cb.attack.value(),
                hold_ms: cb.hold.value(),
                release_ms: cb.release.value(),
                adaptive: cb.adaptive.value(),
                makeup_db: f(&cb.makeup),
                auto_makeup: cb.auto_makeup.value(),
            };
        }
        c
    }
}
