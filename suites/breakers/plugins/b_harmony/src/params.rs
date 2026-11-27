//! B-Harmony parameters. Parameter IDs are stored in projects and presets: never change one
//! after release.
//!
//! The eight fixed harmonies share one parameter set ([`VoiceParams`], IDs suffixed `_1` to
//! `_8`); the Notes panel (harmonies played from MIDI or generated notes) has its own copy
//! with the `note_` prefix.

use crate::music::{note_name, parse_note, CHORD_MAPS, NOTE_NAMES, ONE_BAR, SCALES, SYNC_NOTES};
use nice_plug::prelude::*;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::sync::{Arc, RwLock};

pub const VOICES: usize = 8;
pub const LEVEL_OFF: f32 = -60.0;
/// Tolerance Cents at the maximum is off.
pub const CENTS_OFF: f32 = 201.0;
/// The scale index after the presets: the custom (edited) scale.
pub const CUSTOM_SCALE: i32 = SCALES.len() as i32;

#[derive(Enum, Debug, Clone, Copy, PartialEq)]
pub enum FilterType {
    #[name = "LPF"]
    LowPass,
    #[name = "HPF"]
    HighPass,
    #[name = "BPF"]
    BandPass,
}

#[derive(Enum, Debug, Clone, Copy, PartialEq)]
pub enum Correction {
    Natural,
    Hard,
    Notes,
    Off,
}

#[derive(Enum, Debug, Clone, Copy, PartialEq)]
pub enum Rule {
    Legal,
    Up,
    Down,
}

/// Modulation slots per control.
pub const MOD_SLOTS: usize = 4;
/// Sequencer steps per modulator.
pub const STEPS: usize = 16;
/// Points in a drawn LFO shape.
pub const DRAW_POINTS: usize = 32;
/// LFO/sequencer modulators.
pub const LFOS: usize = 4;

/// What drives a modulation slot.
#[derive(Enum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum ModSource {
    None,
    M1,
    M2,
    M3,
    M4,
    A1,
    A2,
    #[name = "AM"]
    Am,
    #[name = "PT"]
    Pt,
    #[name = "SP"]
    Sp,
    Velocity,
    Keyboard,
    PitchWheel,
    ModWheel,
    AfterTouch,
}

impl ModSource {
    /// The modulators on the modulator bar (the MIDI sources are only in the slot menu).
    pub const BAR: [ModSource; 9] = [ModSource::M1, ModSource::M2, ModSource::M3, ModSource::M4, ModSource::A1, ModSource::A2, ModSource::Am, ModSource::Pt, ModSource::Sp];
    pub const MIDI: [ModSource; 5] = [ModSource::Velocity, ModSource::Keyboard, ModSource::PitchWheel, ModSource::ModWheel, ModSource::AfterTouch];

    pub fn label(self) -> &'static str {
        match self {
            ModSource::None => "",
            ModSource::M1 => "M1",
            ModSource::M2 => "M2",
            ModSource::M3 => "M3",
            ModSource::M4 => "M4",
            ModSource::A1 => "A1",
            ModSource::A2 => "A2",
            ModSource::Am => "AM",
            ModSource::Pt => "PT",
            ModSource::Sp => "SP",
            ModSource::Velocity => "VEL",
            ModSource::Keyboard => "KEY",
            ModSource::PitchWheel => "PW",
            ModSource::ModWheel => "MW",
            ModSource::AfterTouch => "AT",
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            ModSource::None => "None",
            ModSource::Velocity => "Velocity",
            ModSource::Keyboard => "Keyboard",
            ModSource::PitchWheel => "PitchWheel",
            ModSource::ModWheel => "ModWheel",
            ModSource::AfterTouch => "AfterTouch",
            other => other.label(),
        }
    }
}

/// The modulatable harmony controls.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Dest {
    Pitch,
    Formant,
    Delay,
    Feedback,
    Cutoff,
    Pan,
    Level,
}

pub const DESTS: [Dest; 7] = [Dest::Pitch, Dest::Formant, Dest::Delay, Dest::Feedback, Dest::Cutoff, Dest::Pan, Dest::Level];

#[derive(Enum, Debug, Clone, Copy, PartialEq)]
pub enum LfoKind {
    #[name = "LFO"]
    Lfo,
    #[name = "SEQ"]
    Seq,
}

#[derive(Enum, Debug, Clone, Copy, PartialEq)]
pub enum LfoShape {
    Sine,
    Triangle,
    #[name = "Saw Up"]
    SawUp,
    #[name = "Saw Down"]
    SawDown,
    Square,
    Pulse,
    #[name = "Random"]
    SampleHold,
    #[name = "Smooth Random"]
    SmoothRandom,
    #[name = "Drawn"]
    Custom,
}

#[derive(Enum, Debug, Clone, Copy, PartialEq)]
pub enum Trigger {
    Synced,
    Retrigger,
    Legato,
    Poly,
    Free,
}

#[derive(Enum, Debug, Clone, Copy, PartialEq)]
pub enum PlayMode {
    #[name = "One Shot"]
    OneShot,
    Loop,
    Seesaw,
    Hold,
}

#[derive(Enum, Debug, Clone, Copy, PartialEq)]
pub enum SpreadMode {
    Inward,
    Outward,
    Random,
}

#[derive(Enum, Debug, Clone, Copy, PartialEq)]
pub enum SpreadTrigger {
    Retrigger,
    Poly,
}

fn mod_source(name: &str) -> EnumParam<ModSource> {
    EnumParam::new(name, ModSource::None).hide()
}

fn mod_depth(name: &str) -> FloatParam {
    FloatParam::new(name, 0.0, FloatRange::Linear { min: -100.0, max: 100.0 }).with_step_size(0.1).with_unit("%").hide()
}

/// One modulation slot of every modulatable control of a harmony.
#[derive(Params)]
pub struct ModSlotParams {
    #[id = "pitch_src"]
    pub pitch_src: EnumParam<ModSource>,
    #[id = "pitch_amt"]
    pub pitch_amt: FloatParam,
    #[id = "formant_src"]
    pub formant_src: EnumParam<ModSource>,
    #[id = "formant_amt"]
    pub formant_amt: FloatParam,
    #[id = "delay_src"]
    pub delay_src: EnumParam<ModSource>,
    #[id = "delay_amt"]
    pub delay_amt: FloatParam,
    #[id = "feedback_src"]
    pub feedback_src: EnumParam<ModSource>,
    #[id = "feedback_amt"]
    pub feedback_amt: FloatParam,
    #[id = "cutoff_src"]
    pub cutoff_src: EnumParam<ModSource>,
    #[id = "cutoff_amt"]
    pub cutoff_amt: FloatParam,
    #[id = "pan_src"]
    pub pan_src: EnumParam<ModSource>,
    #[id = "pan_amt"]
    pub pan_amt: FloatParam,
    #[id = "level_src"]
    pub level_src: EnumParam<ModSource>,
    #[id = "level_amt"]
    pub level_amt: FloatParam,
}

impl Default for ModSlotParams {
    fn default() -> Self {
        Self {
            pitch_src: mod_source("Pitch Mod"),
            pitch_amt: mod_depth("Pitch Mod Depth"),
            formant_src: mod_source("Formant Mod"),
            formant_amt: mod_depth("Formant Mod Depth"),
            delay_src: mod_source("Delay Mod"),
            delay_amt: mod_depth("Delay Mod Depth"),
            feedback_src: mod_source("Feedback Mod"),
            feedback_amt: mod_depth("Feedback Mod Depth"),
            cutoff_src: mod_source("Filter Mod"),
            cutoff_amt: mod_depth("Filter Mod Depth"),
            pan_src: mod_source("Pan Mod"),
            pan_amt: mod_depth("Pan Mod Depth"),
            level_src: mod_source("Level Mod"),
            level_amt: mod_depth("Level Mod Depth"),
        }
    }
}

impl ModSlotParams {
    /// The source and depth (percent) of this slot for a control.
    pub fn get(&self, d: Dest) -> (&EnumParam<ModSource>, &FloatParam) {
        match d {
            Dest::Pitch => (&self.pitch_src, &self.pitch_amt),
            Dest::Formant => (&self.formant_src, &self.formant_amt),
            Dest::Delay => (&self.delay_src, &self.delay_amt),
            Dest::Feedback => (&self.feedback_src, &self.feedback_amt),
            Dest::Cutoff => (&self.cutoff_src, &self.cutoff_amt),
            Dest::Pan => (&self.pan_src, &self.pan_amt),
            Dest::Level => (&self.level_src, &self.level_amt),
        }
    }
}

/// One sequencer step (semitones at 100 % depth on a pitch control).
#[derive(Params)]
pub struct StepParams {
    #[id = "step"]
    pub step: IntParam,
}

impl Default for StepParams {
    fn default() -> Self {
        Self { step: IntParam::new("Step", 0, IntRange::Linear { min: -24, max: 24 }).hide() }
    }
}

/// An LFO/sequencer modulator (M1 to M4).
#[derive(Params)]
pub struct LfoParams {
    #[id = "type"]
    pub kind: EnumParam<LfoKind>,
    #[id = "shape"]
    pub shape: EnumParam<LfoShape>,
    #[id = "trigger"]
    pub trigger: EnumParam<Trigger>,
    #[id = "mode"]
    pub mode: EnumParam<PlayMode>,
    #[id = "steps"]
    pub steps: IntParam,
    #[id = "rate"]
    pub rate: FloatParam,
    #[id = "sync"]
    pub sync: BoolParam,
    #[id = "note"]
    pub note: IntParam,
    #[id = "phase"]
    pub phase: FloatParam,
    #[id = "warp"]
    pub warp: FloatParam,
    #[id = "smooth"]
    pub smooth: FloatParam,
    #[id = "level"]
    pub level: FloatParam,
    #[nested(array, group = "Steps")]
    pub seq: [StepParams; STEPS],
}

impl Default for LfoParams {
    fn default() -> Self {
        Self {
            kind: EnumParam::new("Type", LfoKind::Lfo),
            shape: EnumParam::new("Shape", LfoShape::Sine),
            trigger: EnumParam::new("Trigger", Trigger::Free),
            mode: EnumParam::new("Mode", PlayMode::Loop),
            steps: IntParam::new("Steps", 8, IntRange::Linear { min: 2, max: STEPS as i32 }),
            rate: FloatParam::new("Rate", 2.0, FloatRange::Skewed { min: 0.06, max: 30.0, factor: FloatRange::skew_factor(-1.6) })
                .with_step_size(0.01)
                .with_unit(" Hz"),
            sync: BoolParam::new("Rate Sync", false),
            note: sync_note("Rate Note", 9, SYNC_NOTES.len() - 1),
            phase: FloatParam::new("Phase", 0.0, FloatRange::Linear { min: 0.0, max: 360.0 }).with_step_size(1.0).with_unit(" deg"),
            warp: FloatParam::new("Warp", 1.0, FloatRange::Skewed { min: 0.1, max: 100.0, factor: FloatRange::skew_factor(-2.0) }).with_step_size(0.01),
            smooth: ms("Smooth", 5.0, 1.0, 1000.0),
            level: FloatParam::new("Level", 1.0, FloatRange::Linear { min: 0.0, max: 1.0 }).with_step_size(0.01),
            seq: Default::default(),
        }
    }
}

fn curve(name: &str) -> FloatParam {
    FloatParam::new(name, 1.0, FloatRange::Skewed { min: 0.1, max: 10.0, factor: FloatRange::skew_factor(-1.6) }).with_step_size(0.01)
}

fn level(name: &str, default: f32) -> FloatParam {
    FloatParam::new(name, default, FloatRange::Linear { min: LEVEL_OFF, max: 6.0 })
        .with_smoother(SmoothingStyle::Linear(20.0))
        .with_step_size(0.1)
        .with_value_to_string(Arc::new(|v| if v <= LEVEL_OFF + 0.05 { "-Inf".into() } else { format!("{v:.1} dB") }))
        .with_string_to_value(Arc::new(|s| {
            let t = s.trim().to_ascii_lowercase();
            if t.contains("inf") { Some(LEVEL_OFF) } else { craft_dsp::units::parse_db(&t).map(|v| v as f32) }
        }))
}

pub fn level_gain(db: f32) -> f32 {
    if db <= LEVEL_OFF + 0.05 { 0.0 } else { 10f32.powf(db / 20.0) }
}

fn sync_note(name: &str, default: usize, max: usize) -> IntParam {
    IntParam::new(name, default as i32, IntRange::Linear { min: 0, max: max as i32 })
        .with_value_to_string(Arc::new(|v| SYNC_NOTES[v.clamp(0, SYNC_NOTES.len() as i32 - 1) as usize].0.to_owned()))
        .with_string_to_value(Arc::new(|s| SYNC_NOTES.iter().position(|(n, _)| n.eq_ignore_ascii_case(s.trim())).map(|i| i as i32)))
}

fn ms(name: &str, default: f32, min: f32, max: f32) -> FloatParam {
    FloatParam::new(name, default, FloatRange::Skewed { min, max, factor: FloatRange::skew_factor(-2.0) }).with_step_size(0.1).with_unit(" ms")
}

fn note_param(name: &str, default: i32, min: i32, max: i32) -> IntParam {
    IntParam::new(name, default, IntRange::Linear { min, max })
        .with_value_to_string(Arc::new(|v| note_name(v)))
        .with_string_to_value(Arc::new(|s| parse_note(s)))
}

/// One harmony's controls.
#[derive(Params)]
pub struct VoiceParams {
    /// The harmony exists (has a marker on the graph). Unused by the Notes panel.
    #[id = "active"]
    pub active: BoolParam,
    #[id = "on"]
    pub on: BoolParam,
    #[id = "solo"]
    pub solo: BoolParam,
    #[id = "pitch"]
    pub pitch: IntParam,
    #[id = "fine"]
    pub fine: FloatParam,
    /// Pitch correction to the key and scale.
    #[id = "correct"]
    pub correct: BoolParam,
    #[id = "flatten"]
    pub flatten: BoolParam,
    #[id = "flat_note"]
    pub flat_note: IntParam,
    #[id = "formant"]
    pub formant: FloatParam,
    #[id = "delay"]
    pub delay: FloatParam,
    #[id = "delay_sync"]
    pub delay_sync: BoolParam,
    #[id = "delay_note"]
    pub delay_note: IntParam,
    #[id = "feedback"]
    pub feedback: FloatParam,
    #[id = "filter"]
    pub filter: EnumParam<FilterType>,
    #[id = "cutoff"]
    pub cutoff: FloatParam,
    #[id = "pan"]
    pub pan: FloatParam,
    #[id = "level"]
    pub level: FloatParam,
    /// Modulation assignments (stored in snapshots).
    #[nested(array, group = "Modulation")]
    pub mods: [ModSlotParams; MOD_SLOTS],
}

impl Default for VoiceParams {
    fn default() -> Self {
        Self {
            active: BoolParam::new("Active", false),
            on: BoolParam::new("On", true),
            solo: BoolParam::new("Solo", false),
            pitch: IntParam::new("Pitch", 0, IntRange::Linear { min: -24, max: 24 })
                .with_value_to_string(Arc::new(|v| if v == 0 { "U".into() } else { format!("{v:+}") }))
                .with_string_to_value(Arc::new(|s| if s.trim().eq_ignore_ascii_case("u") { Some(0) } else { s.trim().trim_start_matches('+').parse().ok() })),
            fine: FloatParam::new("Fine", 0.0, FloatRange::Linear { min: -50.0, max: 50.0 }).with_step_size(1.0).with_unit(" ct"),
            correct: BoolParam::new("Correction", true),
            flatten: BoolParam::new("Flatten", false),
            flat_note: note_param("Flatten Note", 60, 36, 84),
            formant: FloatParam::new("Formant", 0.0, FloatRange::Linear { min: -12.0, max: 12.0 }).with_smoother(SmoothingStyle::Linear(30.0)).with_step_size(0.1).with_unit(" st"),
            delay: ms("Delay", 1.0, 1.0, 1000.0),
            delay_sync: BoolParam::new("Delay Sync", false),
            delay_note: sync_note("Delay Note", 7, ONE_BAR),
            feedback: FloatParam::new("Feedback", 0.0, FloatRange::Linear { min: 0.0, max: 100.0 }).with_step_size(0.1).with_unit("%"),
            filter: EnumParam::new("Filter Type", FilterType::LowPass),
            cutoff: FloatParam::new("Filter Cutoff", 20_000.0, FloatRange::Skewed { min: 20.0, max: 20_000.0, factor: FloatRange::skew_factor(-2.0) })
                .with_smoother(SmoothingStyle::Logarithmic(30.0))
                .with_value_to_string(Arc::new(|v| craft_dsp::units::format_freq(v as f64)))
                .with_string_to_value(Arc::new(|s| craft_dsp::units::parse_freq(s).map(|f| f as f32))),
            pan: FloatParam::new("Pan", 0.0, FloatRange::Linear { min: -100.0, max: 100.0 }).with_smoother(SmoothingStyle::Linear(30.0)).with_step_size(1.0),
            level: level("Level", 0.0),
            mods: Default::default(),
        }
    }
}

/// One step of the custom scale (relative to the key).
#[derive(Params)]
pub struct RuleParams {
    #[id = "rule"]
    pub rule: EnumParam<Rule>,
}

impl Default for RuleParams {
    fn default() -> Self {
        Self { rule: EnumParam::new("Scale Rule", Rule::Legal) }
    }
}

/// A stored harmony setup: normalized values by parameter ID.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Snapshot {
    pub values: BTreeMap<String, f32>,
}

/// Editor state saved with the project (not part of presets).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ViewSettings {
    /// Key and scale stay put when loading presets.
    pub lock: bool,
    pub show_global: bool,
    pub show_scale_editor: bool,
    /// Selected voice (0-7), or None for the Notes panel.
    pub selected: Option<usize>,
    /// The modulator section is open.
    #[serde(default = "yes")]
    pub show_mods: bool,
    /// The modulator shown in the modulator section (index into [`ModSource::BAR`]).
    #[serde(default)]
    pub mod_page: usize,
}

fn yes() -> bool {
    true
}

impl Default for ViewSettings {
    fn default() -> Self {
        // Locked by default: presets don't carry the song's key
        Self { lock: true, show_global: false, show_scale_editor: false, selected: None, show_mods: true, mod_page: 0 }
    }
}

#[derive(Params)]
pub struct BHarmonyParams {
    // Note mapping
    #[id = "key_on"]
    pub key_on: BoolParam,
    #[id = "key"]
    pub key: IntParam,
    #[id = "scale"]
    pub scale: IntParam,
    #[id = "chord_map"]
    pub chord_map: IntParam,
    #[nested(array, group = "Custom Scale")]
    pub rules: [RuleParams; 12],

    // Note generator
    #[id = "generate"]
    pub generate: BoolParam,
    #[id = "min_note"]
    pub min_note: IntParam,
    #[id = "tol_cents"]
    pub tol_cents: FloatParam,
    #[id = "tol_time"]
    pub tol_time: FloatParam,
    #[id = "tol_sync"]
    pub tol_sync: BoolParam,
    #[id = "tol_note"]
    pub tol_note: IntParam,

    // Harmonies
    #[nested(array, group = "Harmony")]
    pub voices: [VoiceParams; VOICES],
    #[nested(id_prefix = "note", group = "Notes")]
    pub notes: VoiceParams,

    // ADSR 1 (note harmony level)
    #[id = "a1_attack"]
    pub a1_attack: FloatParam,
    #[id = "a1_decay"]
    pub a1_decay: FloatParam,
    #[id = "a1_sustain"]
    pub a1_sustain: FloatParam,
    #[id = "a1_release"]
    pub a1_release: FloatParam,
    #[id = "a1_a_curve"]
    pub a1_attack_curve: FloatParam,
    #[id = "a1_d_curve"]
    pub a1_decay_curve: FloatParam,
    #[id = "a1_r_curve"]
    pub a1_release_curve: FloatParam,

    // Modulators (not stored in snapshots)
    #[nested(id_prefix = "m1", group = "M1")]
    pub m1: LfoParams,
    #[nested(id_prefix = "m2", group = "M2")]
    pub m2: LfoParams,
    #[nested(id_prefix = "m3", group = "M3")]
    pub m3: LfoParams,
    #[nested(id_prefix = "m4", group = "M4")]
    pub m4: LfoParams,
    #[id = "a2_attack"]
    pub a2_attack: FloatParam,
    #[id = "a2_decay"]
    pub a2_decay: FloatParam,
    #[id = "a2_sustain"]
    pub a2_sustain: FloatParam,
    #[id = "a2_release"]
    pub a2_release: FloatParam,
    #[id = "a2_a_curve"]
    pub a2_attack_curve: FloatParam,
    #[id = "a2_d_curve"]
    pub a2_decay_curve: FloatParam,
    #[id = "a2_r_curve"]
    pub a2_release_curve: FloatParam,
    #[id = "am_attack"]
    pub am_attack: FloatParam,
    #[id = "am_release"]
    pub am_release: FloatParam,
    #[id = "am_level"]
    pub am_level: FloatParam,
    #[id = "pt_smooth"]
    pub pt_smooth: FloatParam,
    #[id = "pt_offset"]
    pub pt_offset: FloatParam,
    #[id = "pt_level"]
    pub pt_level: FloatParam,
    #[id = "sp_mode"]
    pub sp_mode: EnumParam<SpreadMode>,
    #[id = "sp_trigger"]
    pub sp_trigger: EnumParam<SpreadTrigger>,
    #[id = "sp_spread"]
    pub sp_spread: FloatParam,
    #[id = "sp_level"]
    pub sp_level: FloatParam,

    // Global
    #[id = "glide"]
    pub glide: FloatParam,
    #[id = "glide_sync"]
    pub glide_sync: BoolParam,
    #[id = "glide_note"]
    pub glide_note: IntParam,
    #[id = "correct_formant"]
    pub correct_formant: FloatParam,
    #[id = "g_pitch"]
    pub global_pitch: FloatParam,
    #[id = "g_formant"]
    pub global_formant: FloatParam,
    #[id = "spread"]
    pub spread: FloatParam,

    // Mixer
    #[id = "correction"]
    pub correction: EnumParam<Correction>,
    #[id = "source"]
    pub source: FloatParam,
    #[id = "harmony"]
    pub harmony: FloatParam,
    #[id = "output"]
    pub output: FloatParam,

    #[id = "snapshot"]
    pub snapshot: IntParam,
    #[id = "bypass"]
    pub bypass: BoolParam,

    #[persist = "snapshots"]
    pub snapshots: Arc<RwLock<Vec<Snapshot>>>,
    #[persist = "view"]
    pub view: Arc<RwLock<ViewSettings>>,
    /// Drawn LFO shapes (the Drawn shape of M1 to M4), -1..1.
    #[persist = "drawn"]
    pub drawn: Arc<RwLock<[[f32; DRAW_POINTS]; LFOS]>>,

    /// The editor window's size in this instance, saved with the project.
    #[persist = "editor-size"]
    pub window: craft_gui::window::Remembered,
}

impl BHarmonyParams {
    pub fn lfo(&self, i: usize) -> &LfoParams {
        match i {
            0 => &self.m1,
            1 => &self.m2,
            2 => &self.m3,
            _ => &self.m4,
        }
    }
}

fn envelope(name: &str, default: f32) -> FloatParam {
    FloatParam::new(name, default, FloatRange::Skewed { min: 0.1, max: 10_000.0, factor: FloatRange::skew_factor(-2.6) }).with_step_size(0.1).with_unit(" ms")
}

impl Default for BHarmonyParams {
    fn default() -> Self {
        let mut notes = VoiceParams::default();
        notes.active = BoolParam::new("Active", true);
        Self {
            window: Default::default(),
            key_on: BoolParam::new("Key & Scale", true),
            key: IntParam::new("Key", 0, IntRange::Linear { min: 0, max: 11 })
                .with_value_to_string(Arc::new(|v| NOTE_NAMES[v.clamp(0, 11) as usize].to_owned()))
                .with_string_to_value(Arc::new(|s| NOTE_NAMES.iter().position(|n| n.eq_ignore_ascii_case(s.trim())).map(|i| i as i32))),
            scale: IntParam::new("Scale", 0, IntRange::Linear { min: 0, max: CUSTOM_SCALE })
                .with_value_to_string(Arc::new(|v| if v >= CUSTOM_SCALE { "Custom".into() } else { SCALES[v.max(0) as usize].0.to_owned() }))
                .with_string_to_value(Arc::new(|s| {
                    if s.trim().eq_ignore_ascii_case("custom") {
                        return Some(CUSTOM_SCALE);
                    }
                    SCALES.iter().position(|(n, _)| n.eq_ignore_ascii_case(s.trim())).map(|i| i as i32)
                })),
            chord_map: IntParam::new("Chords", 0, IntRange::Linear { min: 0, max: CHORD_MAPS.len() as i32 - 1 })
                .with_value_to_string(Arc::new(|v| CHORD_MAPS[v.clamp(0, CHORD_MAPS.len() as i32 - 1) as usize].0.to_owned()))
                .with_string_to_value(Arc::new(|s| CHORD_MAPS.iter().position(|(n, _)| n.eq_ignore_ascii_case(s.trim())).map(|i| i as i32))),
            rules: Default::default(),
            generate: BoolParam::new("Generate Notes", false),
            min_note: note_param("Min Note", 31, 24, 48),
            tol_cents: FloatParam::new("Tolerance Cents", 50.0, FloatRange::Linear { min: 50.0, max: CENTS_OFF })
                .with_step_size(1.0)
                .with_value_to_string(Arc::new(|v| if v >= CENTS_OFF - 0.5 { "Off".into() } else { format!("{v:.0}") }))
                .with_string_to_value(Arc::new(|s| if s.trim().eq_ignore_ascii_case("off") { Some(CENTS_OFF) } else { s.trim().parse().ok() })),
            tol_time: ms("Tolerance Time", 100.0, 1.0, 1000.0),
            tol_sync: BoolParam::new("Tolerance Sync", false),
            tol_note: sync_note("Tolerance Note", 11, SYNC_NOTES.len() - 1),
            voices: Default::default(),
            notes,
            a1_attack: envelope("ADSR1 Attack", 10.0),
            a1_decay: envelope("ADSR1 Decay", 200.0),
            a1_sustain: FloatParam::new("ADSR1 Sustain", 1.0, FloatRange::Linear { min: 0.0, max: 1.0 }).with_step_size(0.01),
            a1_release: envelope("ADSR1 Release", 250.0),
            a1_attack_curve: curve("ADSR1 Attack Curve"),
            a1_decay_curve: curve("ADSR1 Decay Curve"),
            a1_release_curve: curve("ADSR1 Release Curve"),
            m1: LfoParams::default(),
            m2: LfoParams::default(),
            m3: LfoParams::default(),
            m4: LfoParams::default(),
            a2_attack: envelope("ADSR2 Attack", 100.0),
            a2_decay: envelope("ADSR2 Decay", 400.0),
            a2_sustain: FloatParam::new("ADSR2 Sustain", 0.5, FloatRange::Linear { min: 0.0, max: 1.0 }).with_step_size(0.01),
            a2_release: envelope("ADSR2 Release", 400.0),
            a2_attack_curve: curve("ADSR2 Attack Curve"),
            a2_decay_curve: curve("ADSR2 Decay Curve"),
            a2_release_curve: curve("ADSR2 Release Curve"),
            am_attack: FloatParam::new("AM Attack", 10.0, FloatRange::Skewed { min: 0.1, max: 1000.0, factor: FloatRange::skew_factor(-2.4) }).with_step_size(0.1).with_unit(" ms"),
            am_release: FloatParam::new("AM Release", 150.0, FloatRange::Skewed { min: 0.1, max: 1000.0, factor: FloatRange::skew_factor(-2.4) }).with_step_size(0.1).with_unit(" ms"),
            am_level: FloatParam::new("AM Level", 1.0, FloatRange::Linear { min: 0.0, max: 2.0 }).with_step_size(0.01),
            pt_smooth: FloatParam::new("PT Smooth", 20.0, FloatRange::Skewed { min: 0.1, max: 1000.0, factor: FloatRange::skew_factor(-2.4) }).with_step_size(0.1).with_unit(" ms"),
            pt_offset: FloatParam::new("PT Offset", 0.0, FloatRange::Linear { min: -1.0, max: 1.0 }).with_step_size(0.01),
            pt_level: FloatParam::new("PT Level", 1.0, FloatRange::Linear { min: 0.0, max: 2.0 }).with_step_size(0.01),
            sp_mode: EnumParam::new("SP Mode", SpreadMode::Outward),
            sp_trigger: EnumParam::new("SP Trigger", SpreadTrigger::Poly),
            sp_spread: FloatParam::new("SP Spread", 100.0, FloatRange::Linear { min: 0.0, max: 100.0 }).with_step_size(0.1).with_unit("%"),
            sp_level: FloatParam::new("SP Level", 1.0, FloatRange::Linear { min: 0.0, max: 1.0 }).with_step_size(0.01),
            glide: ms("Glide", 20.0, 1.0, 1000.0),
            glide_sync: BoolParam::new("Glide Sync", false),
            glide_note: sync_note("Glide Note", 5, ONE_BAR),
            correct_formant: FloatParam::new("Correct Formant", 100.0, FloatRange::Linear { min: 0.0, max: 100.0 }).with_step_size(0.1).with_unit("%"),
            global_pitch: FloatParam::new("Global Pitch", 0.0, FloatRange::Linear { min: -12.0, max: 12.0 }).with_step_size(1.0).with_unit(" st"),
            global_formant: FloatParam::new("Global Formant", 0.0, FloatRange::Linear { min: -12.0, max: 12.0 }).with_step_size(0.1).with_unit(" st"),
            spread: FloatParam::new("Spread", 100.0, FloatRange::Linear { min: 0.0, max: 200.0 }).with_step_size(1.0).with_unit("%"),
            correction: EnumParam::new("Correct", Correction::Off),
            source: level("Source", 0.0),
            harmony: level("Harmony", 0.0),
            output: level("Output", 0.0),
            snapshot: IntParam::new("Snapshot", 0, IntRange::Linear { min: 0, max: 32 })
                .with_value_to_string(Arc::new(|v| if v == 0 { "None".into() } else { v.to_string() })),
            bypass: BoolParam::new("Bypass", false),
            snapshots: Arc::new(RwLock::new(Vec::new())),
            view: Arc::new(RwLock::new(ViewSettings::default())),
            drawn: Arc::new(RwLock::new([[0.0; DRAW_POINTS]; LFOS])),
        }
    }
}
