//! B-Bender parameters. Parameter IDs and enum variant names are stored in projects and presets:
//! never change one after release.

use nice_plug::prelude::*;
use std::sync::atomic::AtomicBool;
use std::sync::Arc;

/// Modulation slots per control.
pub const MOD_SLOTS: usize = 4;
/// Sequencer steps per modulator.
pub const STEPS: usize = 16;
/// Points in a drawn LFO shape.
pub const DRAW_POINTS: usize = 32;
/// LFO/sequencer modulators (M1 and M2).
pub const LFOS: usize = 2;
/// Pitch and Formant reach this many semitones each way.
pub const SHIFT_MAX: f32 = 12.0;
/// Flatten's note range: C2 to B3 (middle C = C3).
pub const FLAT_MIN: i32 = 48;
pub const FLAT_MAX: i32 = 71;

pub const NOTE_NAMES: [&str; 12] = ["C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B"];

/// "C3" for MIDI 60.
pub fn note_name(midi: i32) -> String {
    format!("{}{}", NOTE_NAMES[midi.rem_euclid(12) as usize], midi.div_euclid(12) - 2)
}

/// Parses "C3", "F#2", "Bb2" (middle C = C3).
pub fn parse_note(s: &str) -> Option<i32> {
    let s = s.trim();
    let mut chars = s.chars();
    let base = match chars.next()?.to_ascii_uppercase() {
        'C' => 0,
        'D' => 2,
        'E' => 4,
        'F' => 5,
        'G' => 7,
        'A' => 9,
        'B' => 11,
        _ => return None,
    };
    let rest: String = chars.collect();
    let (accidental, octave) = if let Some(r) = rest.strip_prefix('#') {
        (1, r)
    } else if let Some(r) = rest.strip_prefix('b') {
        (-1, r)
    } else {
        (0, rest.as_str())
    };
    let octave: i32 = octave.trim().parse().ok()?;
    Some(base + accidental + (octave + 2) * 12)
}

/// Synced rates, in quarter notes: a cycle (LFO) or a step (sequencer), 1/64 to 8 bars.
pub const SYNC_NOTES: &[(&str, f32)] = &[
    ("1/64", 1.0 / 16.0),
    ("1/32T", 1.0 / 12.0),
    ("1/32", 1.0 / 8.0),
    ("1/16T", 1.0 / 6.0),
    ("1/16", 1.0 / 4.0),
    ("1/8T", 1.0 / 3.0),
    ("1/16D", 3.0 / 8.0),
    ("1/8", 1.0 / 2.0),
    ("1/4T", 2.0 / 3.0),
    ("1/8D", 3.0 / 4.0),
    ("1/4", 1.0),
    ("1/2T", 4.0 / 3.0),
    ("1/4D", 1.5),
    ("1/2", 2.0),
    ("1/2D", 3.0),
    ("1 Bar", 4.0),
    ("2 Bars", 8.0),
    ("4 Bars", 16.0),
    ("8 Bars", 32.0),
];

/// What drives a modulation slot.
#[derive(Enum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum ModSource {
    None,
    M1,
    M2,
    #[name = "AM"]
    Am,
    #[name = "PT"]
    Pt,
}

impl ModSource {
    pub const BAR: [ModSource; 4] = [ModSource::M1, ModSource::M2, ModSource::Am, ModSource::Pt];

    pub fn label(self) -> &'static str {
        match self {
            ModSource::None => "",
            ModSource::M1 => "M1",
            ModSource::M2 => "M2",
            ModSource::Am => "AM",
            ModSource::Pt => "PT",
        }
    }
}

/// The modulatable controls: everything except Smooth and PT Offset.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Dest {
    Pitch,
    Formant,
    Mix,
    M1Rate,
    M1Phase,
    M1Warp,
    M1Level,
    M2Rate,
    M2Phase,
    M2Warp,
    M2Level,
    AmAttack,
    AmRelease,
    AmLevel,
    PtLevel,
}

pub const DEST_COUNT: usize = 15;
pub const DESTS: [Dest; DEST_COUNT] = [
    Dest::Pitch,
    Dest::Formant,
    Dest::Mix,
    Dest::M1Rate,
    Dest::M1Phase,
    Dest::M1Warp,
    Dest::M1Level,
    Dest::M2Rate,
    Dest::M2Phase,
    Dest::M2Warp,
    Dest::M2Level,
    Dest::AmAttack,
    Dest::AmRelease,
    Dest::AmLevel,
    Dest::PtLevel,
];

impl Dest {
    pub fn index(self) -> usize {
        self as usize
    }

    /// Pitch and Formant are modulated in semitones; the rest in their normalized range.
    pub fn in_semitones(self) -> bool {
        matches!(self, Dest::Pitch | Dest::Formant)
    }

    /// The control a modulator's settings dest belongs to: (modulator index, which).
    pub fn lfo(i: usize) -> [Dest; 4] {
        if i == 0 {
            [Dest::M1Rate, Dest::M1Phase, Dest::M1Warp, Dest::M1Level]
        } else {
            [Dest::M2Rate, Dest::M2Phase, Dest::M2Warp, Dest::M2Level]
        }
    }
}

/// A modulatable control's range, shared by its parameter and the engine (which modulates in
/// the normalized range).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Span {
    pub min: f32,
    pub max: f32,
    /// Skew: normalized = linear share ^ factor (1 = linear).
    pub factor: f32,
}

impl Span {
    pub const SHIFT: Span = Span { min: -SHIFT_MAX, max: SHIFT_MAX, factor: 1.0 };
    pub const MIX: Span = Span { min: 0.0, max: 100.0, factor: 1.0 };
    /// 2^-1.6: the middle of the knob is about 1.6 Hz.
    pub const RATE: Span = Span { min: 0.06, max: 30.0, factor: 0.329_877 };
    pub const PHASE: Span = Span { min: 0.0, max: 360.0, factor: 1.0 };
    pub const WARP: Span = Span { min: 0.01, max: 100.0, factor: 0.25 };
    pub const LEVEL: Span = Span { min: 0.0, max: 1.0, factor: 1.0 };
    pub const LEVEL2: Span = Span { min: 0.0, max: 2.0, factor: 1.0 };
    pub const TIME: Span = Span { min: 0.1, max: 1000.0, factor: 0.25 };

    pub fn of(d: Dest) -> Span {
        match d {
            Dest::Pitch | Dest::Formant => Self::SHIFT,
            Dest::Mix => Self::MIX,
            Dest::M1Rate | Dest::M2Rate => Self::RATE,
            Dest::M1Phase | Dest::M2Phase => Self::PHASE,
            Dest::M1Warp | Dest::M2Warp => Self::WARP,
            Dest::M1Level | Dest::M2Level => Self::LEVEL,
            Dest::AmAttack | Dest::AmRelease => Self::TIME,
            Dest::AmLevel | Dest::PtLevel => Self::LEVEL2,
        }
    }

    pub fn range(self) -> FloatRange {
        if self.factor == 1.0 {
            FloatRange::Linear { min: self.min, max: self.max }
        } else {
            FloatRange::Skewed { min: self.min, max: self.max, factor: self.factor }
        }
    }

    pub fn plain(self, norm: f32) -> f32 {
        self.min + (self.max - self.min) * norm.clamp(0.0, 1.0).powf(1.0 / self.factor)
    }

    pub fn norm(self, plain: f32) -> f32 {
        ((plain - self.min) / (self.max - self.min)).clamp(0.0, 1.0).powf(self.factor)
    }
}

impl Dest {
    /// The control's default position (normalized).
    pub fn default_norm(self) -> f32 {
        let plain = match self {
            Dest::Pitch | Dest::Formant | Dest::M1Phase | Dest::M2Phase => 0.0,
            Dest::Mix => 100.0,
            Dest::M1Rate | Dest::M2Rate | Dest::M1Warp | Dest::M2Warp | Dest::M1Level | Dest::M2Level | Dest::AmLevel | Dest::PtLevel => 1.0,
            Dest::AmAttack => 10.0,
            Dest::AmRelease => 150.0,
        };
        Span::of(self).norm(plain)
    }
}

#[derive(Enum, Debug, Clone, Copy, PartialEq)]
pub enum LfoKind {
    #[name = "LFO"]
    Lfo,
    #[name = "SEQ"]
    Seq,
}

/// The LFO's shape: one from the library, a drawn one, or none (erased).
#[derive(Enum, Debug, Clone, Copy, PartialEq)]
pub enum LfoShape {
    None,
    Sine,
    Triangle,
    #[name = "Saw Up"]
    SawUp,
    #[name = "Saw Down"]
    SawDown,
    Square,
    Pulse,
    Stairs,
    Bounce,
    #[name = "Ramp Hold"]
    RampHold,
    #[name = "Random"]
    SampleHold,
    #[name = "Smooth Random"]
    SmoothRandom,
    Drawn,
}

impl LfoShape {
    /// The display name.
    pub fn name(self) -> &'static str {
        Self::variants()[self.to_index()]
    }

    /// The shapes in the factory library.
    pub const LIBRARY: [LfoShape; 11] = [
        LfoShape::Sine,
        LfoShape::Triangle,
        LfoShape::SawUp,
        LfoShape::SawDown,
        LfoShape::Square,
        LfoShape::Pulse,
        LfoShape::Stairs,
        LfoShape::Bounce,
        LfoShape::RampHold,
        LfoShape::SampleHold,
        LfoShape::SmoothRandom,
    ];
}

/// When an LFO or sequencer starts its cycle again.
#[derive(Enum, Debug, Clone, Copy, PartialEq)]
pub enum Trigger {
    /// Runs on its own (or follows the host's song position when synced).
    Free,
    /// Starts again whenever the voice starts after a pause.
    Retrigger,
}

#[derive(Enum, Debug, Clone, Copy, PartialEq)]
pub enum Quality {
    /// No latency.
    #[name = "Live"]
    Live,
    /// Look-ahead for cleaner shifts (reported to the host).
    #[name = "HQ"]
    Hq,
}

/// One modulation slot of a control.
#[derive(Params)]
pub struct SlotParams {
    #[id = "src"]
    pub src: EnumParam<ModSource>,
    #[id = "amt"]
    pub amt: FloatParam,
}

impl Default for SlotParams {
    fn default() -> Self {
        Self {
            src: EnumParam::new("Mod Source", ModSource::None).hide(),
            amt: FloatParam::new("Mod Depth", 0.0, FloatRange::Linear { min: -100.0, max: 100.0 }).with_step_size(0.1).with_unit(" %").hide(),
        }
    }
}

/// The modulation slots of one control.
#[derive(Params, Default)]
pub struct DestMods {
    #[nested(array, group = "Mod Slot")]
    pub slots: [SlotParams; MOD_SLOTS],
}

/// One sequencer step (semitones at 100 % depth on Pitch).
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

/// One point of a drawn LFO shape.
#[derive(Params)]
pub struct PointParams {
    #[id = "pt"]
    pub point: FloatParam,
}

impl Default for PointParams {
    fn default() -> Self {
        Self { point: FloatParam::new("Point", 0.0, FloatRange::Linear { min: -1.0, max: 1.0 }).with_step_size(0.001).hide() }
    }
}

fn ms(name: &str, default: f32, min: f32, max: f32) -> FloatParam {
    FloatParam::new(name, default, Span { min, max, factor: Span::TIME.factor }.range())
        .with_step_size(0.1)
        .with_value_to_string(Arc::new(|v| if v < 10.0 { format!("{v:.1} ms") } else { format!("{v:.0} ms") }))
        .with_string_to_value(Arc::new(|s| s.trim().trim_end_matches("ms").trim().parse().ok()))
}

fn level(name: &str, default: f32, span: Span) -> FloatParam {
    FloatParam::new(name, default, span.range()).with_step_size(0.01)
}

/// An LFO/sequencer modulator (M1 or M2).
#[derive(Params)]
pub struct LfoParams {
    #[id = "type"]
    pub kind: EnumParam<LfoKind>,
    #[id = "shape"]
    pub shape: EnumParam<LfoShape>,
    #[id = "trigger"]
    pub trigger: EnumParam<Trigger>,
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
    #[nested(array, group = "Points")]
    pub points: [PointParams; DRAW_POINTS],
}

impl LfoParams {
    fn new(name: &str, kind: LfoKind) -> Self {
        let n = |what: &str| format!("{name} {what}");
        Self {
            kind: EnumParam::new(n("Type"), kind),
            shape: EnumParam::new(n("Shape"), LfoShape::Sine),
            trigger: EnumParam::new(n("Trigger"), Trigger::Free),
            steps: IntParam::new(n("Steps"), 8, IntRange::Linear { min: 2, max: STEPS as i32 }),
            rate: FloatParam::new(n("Rate"), 1.0, Span::RATE.range())
                .with_step_size(0.01)
                .with_value_to_string(Arc::new(|v| if v < 10.0 { format!("{v:.2} Hz") } else { format!("{v:.1} Hz") }))
                .with_string_to_value(Arc::new(|s| s.trim().trim_end_matches("Hz").trim().parse().ok())),
            sync: BoolParam::new(n("Rate Sync"), false),
            note: IntParam::new(n("Rate Note"), 10, IntRange::Linear { min: 0, max: SYNC_NOTES.len() as i32 - 1 })
                .with_value_to_string(Arc::new(|v| SYNC_NOTES[v.clamp(0, SYNC_NOTES.len() as i32 - 1) as usize].0.to_owned()))
                .with_string_to_value(Arc::new(|s| SYNC_NOTES.iter().position(|(name, _)| name.eq_ignore_ascii_case(s.trim())).map(|i| i as i32))),
            phase: FloatParam::new(n("Phase"), 0.0, Span::PHASE.range()).with_step_size(1.0).with_unit(" deg"),
            warp: FloatParam::new(n("Warp"), 1.0, Span::WARP.range()).with_step_size(0.01),
            smooth: ms(&n("Smooth"), 5.0, 1.0, 1000.0),
            level: level(&n("Level"), 1.0, Span::LEVEL),
            seq: Default::default(),
            points: Default::default(),
        }
    }
}

#[derive(Params)]
pub struct BBenderParams {
    /// Pitch shift in semitones (cents in the hundredths).
    #[id = "pitch"]
    pub pitch: FloatParam,
    #[id = "formant"]
    pub formant: FloatParam,
    /// Pitch and Formant knobs move in cents rather than semitones.
    #[id = "fine"]
    pub fine: BoolParam,
    #[id = "flatten"]
    pub flatten: BoolParam,
    #[id = "flat_note"]
    pub flat_note: IntParam,
    #[id = "mix"]
    pub mix: FloatParam,
    #[id = "quality"]
    pub quality: EnumParam<Quality>,

    #[nested(id_prefix = "m1", group = "M1")]
    pub m1: LfoParams,
    #[nested(id_prefix = "m2", group = "M2")]
    pub m2: LfoParams,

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

    #[nested(id_prefix = "pitch", group = "Pitch Mod")]
    pub pitch_mod: DestMods,
    #[nested(id_prefix = "formant", group = "Formant Mod")]
    pub formant_mod: DestMods,
    #[nested(id_prefix = "mix", group = "Mix Mod")]
    pub mix_mod: DestMods,
    #[nested(id_prefix = "m1_rate", group = "M1 Rate Mod")]
    pub m1_rate_mod: DestMods,
    #[nested(id_prefix = "m1_phase", group = "M1 Phase Mod")]
    pub m1_phase_mod: DestMods,
    #[nested(id_prefix = "m1_warp", group = "M1 Warp Mod")]
    pub m1_warp_mod: DestMods,
    #[nested(id_prefix = "m1_level", group = "M1 Level Mod")]
    pub m1_level_mod: DestMods,
    #[nested(id_prefix = "m2_rate", group = "M2 Rate Mod")]
    pub m2_rate_mod: DestMods,
    #[nested(id_prefix = "m2_phase", group = "M2 Phase Mod")]
    pub m2_phase_mod: DestMods,
    #[nested(id_prefix = "m2_warp", group = "M2 Warp Mod")]
    pub m2_warp_mod: DestMods,
    #[nested(id_prefix = "m2_level", group = "M2 Level Mod")]
    pub m2_level_mod: DestMods,
    #[nested(id_prefix = "am_attack", group = "AM Attack Mod")]
    pub am_attack_mod: DestMods,
    #[nested(id_prefix = "am_release", group = "AM Release Mod")]
    pub am_release_mod: DestMods,
    #[nested(id_prefix = "am_level", group = "AM Level Mod")]
    pub am_level_mod: DestMods,
    #[nested(id_prefix = "pt_level", group = "PT Level Mod")]
    pub pt_level_mod: DestMods,

    #[id = "bypass"]
    pub bypass: BoolParam,

    /// Whether the modulator section is open (editor only).
    #[persist = "mods_open"]
    pub mods_open: Arc<AtomicBool>,

    /// The editor window's size in this instance, saved with the project.
    #[persist = "editor-size"]
    pub window: craft_gui::window::Remembered,
}

fn shift(name: &str) -> FloatParam {
    FloatParam::new(name, 0.0, Span::SHIFT.range())
        .with_step_size(0.01)
        .with_value_to_string(Arc::new(|v| format!("{:+.0} ct", v * 100.0)))
        .with_string_to_value(Arc::new(|s| {
            let t = s.trim().to_ascii_lowercase();
            if let Some(c) = t.strip_suffix("ct") {
                c.trim().trim_start_matches('+').parse::<f32>().ok().map(|c| c / 100.0)
            } else {
                t.trim_end_matches("st").trim().trim_start_matches('+').parse().ok()
            }
        }))
}

impl BBenderParams {
    pub fn lfo(&self, i: usize) -> &LfoParams {
        if i == 0 { &self.m1 } else { &self.m2 }
    }

    pub fn mods(&self, d: Dest) -> &DestMods {
        match d {
            Dest::Pitch => &self.pitch_mod,
            Dest::Formant => &self.formant_mod,
            Dest::Mix => &self.mix_mod,
            Dest::M1Rate => &self.m1_rate_mod,
            Dest::M1Phase => &self.m1_phase_mod,
            Dest::M1Warp => &self.m1_warp_mod,
            Dest::M1Level => &self.m1_level_mod,
            Dest::M2Rate => &self.m2_rate_mod,
            Dest::M2Phase => &self.m2_phase_mod,
            Dest::M2Warp => &self.m2_warp_mod,
            Dest::M2Level => &self.m2_level_mod,
            Dest::AmAttack => &self.am_attack_mod,
            Dest::AmRelease => &self.am_release_mod,
            Dest::AmLevel => &self.am_level_mod,
            Dest::PtLevel => &self.pt_level_mod,
        }
    }

    /// The parameter a modulation destination moves.
    pub fn dest_param(&self, d: Dest) -> &FloatParam {
        match d {
            Dest::Pitch => &self.pitch,
            Dest::Formant => &self.formant,
            Dest::Mix => &self.mix,
            Dest::M1Rate => &self.m1.rate,
            Dest::M1Phase => &self.m1.phase,
            Dest::M1Warp => &self.m1.warp,
            Dest::M1Level => &self.m1.level,
            Dest::M2Rate => &self.m2.rate,
            Dest::M2Phase => &self.m2.phase,
            Dest::M2Warp => &self.m2.warp,
            Dest::M2Level => &self.m2.level,
            Dest::AmAttack => &self.am_attack,
            Dest::AmRelease => &self.am_release,
            Dest::AmLevel => &self.am_level,
            Dest::PtLevel => &self.pt_level,
        }
    }
}

impl Default for BBenderParams {
    fn default() -> Self {
        Self {
            window: Default::default(),
            pitch: shift("Pitch"),
            formant: shift("Formant"),
            fine: BoolParam::new("Fine", false),
            flatten: BoolParam::new("Flatten", false),
            flat_note: IntParam::new("Flatten Note", 60, IntRange::Linear { min: FLAT_MIN, max: FLAT_MAX })
                .with_value_to_string(Arc::new(note_name))
                .with_string_to_value(Arc::new(parse_note)),
            mix: FloatParam::new("Mix", 100.0, Span::MIX.range()).with_step_size(0.1).with_unit(" %"),
            quality: EnumParam::new("Quality", Quality::Live),
            m1: LfoParams::new("M1", LfoKind::Lfo),
            m2: LfoParams::new("M2", LfoKind::Seq),
            am_attack: ms("AM Attack", 10.0, Span::TIME.min, Span::TIME.max),
            am_release: ms("AM Release", 150.0, Span::TIME.min, Span::TIME.max),
            am_level: level("AM Level", 1.0, Span::LEVEL2),
            pt_smooth: ms("PT Smooth", 20.0, 1.0, 1000.0),
            pt_offset: FloatParam::new("PT Offset", 0.0, FloatRange::Linear { min: -1.0, max: 1.0 }).with_step_size(0.01),
            pt_level: level("PT Level", 1.0, Span::LEVEL2),
            pitch_mod: DestMods::default(),
            formant_mod: DestMods::default(),
            mix_mod: DestMods::default(),
            m1_rate_mod: DestMods::default(),
            m1_phase_mod: DestMods::default(),
            m1_warp_mod: DestMods::default(),
            m1_level_mod: DestMods::default(),
            m2_rate_mod: DestMods::default(),
            m2_phase_mod: DestMods::default(),
            m2_warp_mod: DestMods::default(),
            m2_level_mod: DestMods::default(),
            am_attack_mod: DestMods::default(),
            am_release_mod: DestMods::default(),
            am_level_mod: DestMods::default(),
            pt_level_mod: DestMods::default(),
            bypass: BoolParam::new("Bypass", false),
            mods_open: Arc::new(AtomicBool::new(true)),
        }
    }
}
