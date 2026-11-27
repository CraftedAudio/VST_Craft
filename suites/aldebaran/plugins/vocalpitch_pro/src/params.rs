//! VocalPitch Pro parameters. Parameter IDs are stored in projects and presets: never change one
//! after release.

use crate::graph_doc::{GraphDoc, Prefs};
use aldebaran_dsp::correct::Algorithm;
use aldebaran_dsp::detect::VocalRange;
use aldebaran_dsp::harmony::{EqShape, IntervalMode, PanMode};
use aldebaran_dsp::notes::{NoteState, Override, Scale};
use aldebaran_dsp::vibrato::Shape;
use nice_plug::prelude::*;
use std::sync::{Arc, RwLock};

/// The keyboard: MIDI notes `FIRST_NOTE` .. `FIRST_NOTE + KEYS`.
pub const FIRST_NOTE: i32 = 24;
pub const KEYS: usize = 78;
pub const SCALES: usize = 15;
pub const HARMONY_VOICES: usize = 4;

#[derive(Enum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum ModeParam {
    Auto,
    Graph,
}

#[derive(Enum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum AlgorithmParam {
    Modern,
    Classic,
}

impl AlgorithmParam {
    pub fn algorithm(self) -> Algorithm {
        match self {
            AlgorithmParam::Modern => Algorithm::Modern,
            AlgorithmParam::Classic => Algorithm::Classic,
        }
    }
}

#[derive(Enum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum InputParam {
    Soprano,
    #[name = "Alto/Tenor"]
    AltoTenor,
    #[name = "Low Male"]
    LowMale,
    Instrument,
    #[name = "Bass Instrument"]
    BassInstrument,
}

impl InputParam {
    pub fn range(self) -> VocalRange {
        VocalRange::ALL[self.to_index()]
    }
}

#[derive(Enum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeyParam {
    C,
    #[name = "C#/Db"]
    Cs,
    D,
    #[name = "D#/Eb"]
    Ds,
    E,
    F,
    #[name = "F#/Gb"]
    Fs,
    G,
    #[name = "G#/Ab"]
    Gs,
    A,
    #[name = "A#/Bb"]
    As,
    B,
}

/// The modern scales, in menu order.
#[derive(Enum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScaleParam {
    Chromatic,
    Major,
    Minor,
    #[name = "Harmonic Minor"]
    HarmonicMinor,
    #[name = "Melodic Minor"]
    MelodicMinor,
    Dorian,
    Phrygian,
    Lydian,
    Mixolydian,
    Locrian,
    #[name = "Major Pentatonic"]
    MajorPentatonic,
    #[name = "Minor Pentatonic"]
    MinorPentatonic,
    Blues,
    #[name = "Whole Tone"]
    WholeTone,
    Diminished,
}

impl ScaleParam {
    pub fn scale(self) -> Scale {
        match self {
            ScaleParam::Chromatic => Scale::Chromatic,
            ScaleParam::Major => Scale::Major,
            ScaleParam::Minor => Scale::Minor,
            ScaleParam::HarmonicMinor => Scale::HarmonicMinor,
            ScaleParam::MelodicMinor => Scale::MelodicMinor,
            ScaleParam::Dorian => Scale::Dorian,
            ScaleParam::Phrygian => Scale::Phrygian,
            ScaleParam::Lydian => Scale::Lydian,
            ScaleParam::Mixolydian => Scale::Mixolydian,
            ScaleParam::Locrian => Scale::Locrian,
            ScaleParam::MajorPentatonic => Scale::PentatonicMajor,
            ScaleParam::MinorPentatonic => Scale::PentatonicMinor,
            ScaleParam::Blues => Scale::Blues,
            ScaleParam::WholeTone => Scale::WholeTone,
            ScaleParam::Diminished => Scale::Diminished,
        }
    }

    /// Major, Minor and Chromatic: the scales the Harmony Player works with.
    pub fn harmony_ok(self) -> bool {
        matches!(self, ScaleParam::Chromatic | ScaleParam::Major | ScaleParam::Minor)
    }
}

#[derive(Enum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum KbEditParam {
    Remove,
    Bypass,
}

#[derive(Enum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum VibShapeParam {
    Off,
    Sine,
    Sawtooth,
    Square,
}

impl VibShapeParam {
    pub fn shape(self) -> Option<Shape> {
        match self {
            VibShapeParam::Off => None,
            VibShapeParam::Sine => Some(Shape::Sine),
            VibShapeParam::Sawtooth => Some(Shape::Saw),
            VibShapeParam::Square => Some(Shape::Square),
        }
    }
}

#[derive(Enum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum IntervalModeParam {
    #[name = "Scale Interval"]
    Scale,
    #[name = "Fixed Interval"]
    Fixed,
}

impl IntervalModeParam {
    pub fn mode(self) -> IntervalMode {
        match self {
            IntervalModeParam::Scale => IntervalMode::Scale,
            IntervalModeParam::Fixed => IntervalMode::Fixed,
        }
    }
}

#[derive(Enum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum PanModeParam {
    #[name = "L / R"]
    Pan,
    Width,
}

impl PanModeParam {
    pub fn mode(self) -> PanMode {
        match self {
            PanModeParam::Pan => PanMode::Pan,
            PanModeParam::Width => PanMode::Width,
        }
    }
}

#[derive(Enum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum EqShapeParam {
    #[name = "High Pass"]
    HighPass,
    #[name = "Band"]
    Band,
    #[name = "Low Pass"]
    LowPass,
}

impl EqShapeParam {
    pub fn shape(self) -> EqShape {
        match self {
            EqShapeParam::HighPass => EqShape::HighPass,
            EqShapeParam::Band => EqShape::Band,
            EqShapeParam::LowPass => EqShape::LowPass,
        }
    }
}

#[derive(Enum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum SlopeParam {
    #[name = "6 dB"]
    S6,
    #[name = "12 dB"]
    S12,
    #[name = "18 dB"]
    S18,
    #[name = "24 dB"]
    S24,
}

impl SlopeParam {
    pub fn db(self) -> u32 {
        6 * (self.to_index() as u32 + 1)
    }
}

/// One scale degree's edit (per scale): 0 on, 1 bypassed, 2 removed.
#[derive(Params)]
pub struct DegreeParams {
    #[id = "deg"]
    pub state: IntParam,
}

impl DegreeParams {
    pub fn get(&self) -> NoteState {
        match self.state.value() {
            1 => NoteState::Bypassed,
            2 => NoteState::Removed,
            _ => NoteState::Included,
        }
    }
}

/// One keyboard key's edit: 0 = as the scale says, 1 = on, 2 = removed, 3 = bypassed.
#[derive(Params)]
pub struct NoteParams {
    #[id = "note"]
    pub state: IntParam,
}

#[derive(Params)]
pub struct HarmVoiceParams {
    #[id = "hv_solo"]
    pub solo: BoolParam,
    #[id = "hv_interval"]
    pub interval: IntParam,
    #[id = "hv_latch"]
    pub latch: BoolParam,
    #[id = "hv_formant"]
    pub formant: FloatParam,
    #[id = "hv_pan"]
    pub pan: FloatParam,
    #[id = "hv_width"]
    pub width: FloatParam,
    #[id = "hv_level"]
    pub level: FloatParam,
    #[id = "hv_trigger"]
    pub trigger: BoolParam,
}

#[derive(Params)]
pub struct VocalPitchProParams {
    // Global
    #[id = "mode"]
    pub mode: EnumParam<ModeParam>,
    #[id = "algorithm"]
    pub algorithm: EnumParam<AlgorithmParam>,
    #[id = "harmony"]
    pub harmony: BoolParam,
    #[id = "input_type"]
    pub input_type: EnumParam<InputParam>,
    #[id = "key"]
    pub key: EnumParam<KeyParam>,
    #[id = "scale"]
    pub scale: EnumParam<ScaleParam>,
    #[id = "tracking"]
    pub tracking: FloatParam,
    #[id = "formant_on"]
    pub formant_on: BoolParam,
    #[id = "throat"]
    pub throat: FloatParam,
    #[id = "transpose"]
    pub transpose: IntParam,
    #[id = "conform"]
    pub conform: BoolParam,
    #[id = "detune"]
    pub detune: FloatParam,
    #[id = "mix"]
    pub mix: FloatParam,
    #[id = "low_latency"]
    pub low_latency: BoolParam,
    #[id = "bypass"]
    pub bypass: BoolParam,

    // Auto mode
    #[id = "retune"]
    pub retune: FloatParam,
    #[id = "expression"]
    pub expression: FloatParam,
    #[id = "humanize"]
    pub humanize: FloatParam,
    #[id = "natural_vibrato"]
    pub natural_vibrato: FloatParam,
    #[id = "ignore_vibrato"]
    pub ignore_vibrato: BoolParam,
    #[id = "kb_edit"]
    pub kb_edit: EnumParam<KbEditParam>,
    #[id = "kb_latch"]
    pub kb_latch: BoolParam,

    // Created vibrato
    #[id = "vib_shape"]
    pub vib_shape: EnumParam<VibShapeParam>,
    #[id = "vib_rate"]
    pub vib_rate: FloatParam,
    #[id = "vib_delay"]
    pub vib_delay: FloatParam,
    #[id = "vib_onset"]
    pub vib_onset: FloatParam,
    #[id = "vib_variation"]
    pub vib_variation: FloatParam,
    #[id = "vib_pitch"]
    pub vib_pitch: FloatParam,
    #[id = "vib_amp"]
    pub vib_amp: FloatParam,
    #[id = "vib_formant"]
    pub vib_formant: FloatParam,

    // Scale controls (each scale keeps its own) and the keyboard
    #[nested(array, group = "Scale Edits")]
    pub degrees: [DegreeParams; SCALES * 12],
    #[nested(array, group = "Keyboard")]
    pub notes: [NoteParams; KEYS],

    // MIDI
    #[id = "midi_notes"]
    pub midi_notes: BoolParam,
    #[id = "midi_learn"]
    pub midi_learn: BoolParam,
    #[id = "midi_octaves"]
    pub midi_octaves: BoolParam,

    // Harmony Player
    #[id = "hp_interval_mode"]
    pub hp_interval_mode: EnumParam<IntervalModeParam>,
    #[id = "hp_pan_mode"]
    pub hp_pan_mode: EnumParam<PanModeParam>,
    #[id = "hp_naturalize"]
    pub hp_naturalize: FloatParam,
    #[id = "hp_transition"]
    pub hp_transition: FloatParam,
    #[id = "hp_pitch_var"]
    pub hp_pitch_var: FloatParam,
    #[id = "hp_timing_var"]
    pub hp_timing_var: FloatParam,
    #[id = "hp_mute_input"]
    pub hp_mute_input: BoolParam,
    #[id = "hp_solo_input"]
    pub hp_solo_input: BoolParam,
    #[nested(array, group = "Harmony Voice")]
    pub voices: [HarmVoiceParams; HARMONY_VOICES],
    #[id = "hp_all_latch"]
    pub hp_all_latch: BoolParam,
    #[id = "hp_env_on"]
    pub hp_env_on: BoolParam,
    #[id = "hp_attack"]
    pub hp_attack: FloatParam,
    #[id = "hp_release"]
    pub hp_release: FloatParam,
    #[id = "hp_eq_on"]
    pub hp_eq_on: BoolParam,
    #[id = "hp_eq_shape"]
    pub hp_eq_shape: EnumParam<EqShapeParam>,
    #[id = "hp_eq_freq"]
    pub hp_eq_freq: FloatParam,
    #[id = "hp_eq_slope"]
    pub hp_eq_slope: EnumParam<SlopeParam>,
    #[id = "hp_eq_q"]
    pub hp_eq_q: FloatParam,
    #[id = "hp_eq_level"]
    pub hp_eq_level: FloatParam,
    #[id = "hp_gate_on"]
    pub hp_gate_on: BoolParam,
    #[id = "hp_gate_ext"]
    pub hp_gate_ext: BoolParam,
    #[id = "hp_gate_threshold"]
    pub hp_gate_threshold: FloatParam,
    #[id = "hp_width"]
    pub hp_width: FloatParam,

    /// Graph mode's tracked pitch, objects and time edits (saved with the project).
    #[persist = "graph"]
    pub graph: Arc<RwLock<GraphDoc>>,
    /// The notes Learn Scale has collected (bit per MIDI note).
    #[persist = "learned"]
    pub learned: Arc<RwLock<[u64; 2]>>,
    /// Graph mode and display preferences.
    #[persist = "prefs"]
    pub prefs: Arc<RwLock<Prefs>>,

    /// The editor window's size in this instance, saved with the project.
    #[persist = "editor-size"]
    pub window: craft_gui::window::Remembered,

    /// Takes keys sent from KeySense (saved with the project).
    #[persist = "receive-key"]
    pub receive_key: Arc<std::sync::atomic::AtomicBool>,
}

fn percent(name: &str, default: f32) -> FloatParam {
    FloatParam::new(name, default, FloatRange::Linear { min: 0.0, max: 100.0 }).with_step_size(1.0).with_value_to_string(Arc::new(|v| format!("{v:.0}")))
}

fn ms(name: &str, default: f32, max: f32) -> FloatParam {
    FloatParam::new(name, default, FloatRange::Skewed { min: 0.0, max, factor: FloatRange::skew_factor(-1.2) }).with_step_size(1.0).with_unit(" ms").with_value_to_string(Arc::new(|v| format!("{v:.0}")))
}

fn signed(name: &str, default: f32, min: f32, max: f32, unit: &'static str) -> FloatParam {
    FloatParam::new(name, default, FloatRange::Linear { min, max })
        .with_step_size(1.0)
        .with_unit(unit)
        .with_value_to_string(Arc::new(|v| if v > 0.5 { format!("+{v:.0}") } else { format!("{v:.0}") }))
}

fn hidden_int(name: String, max: i32) -> IntParam {
    IntParam::new(name, 0, IntRange::Linear { min: 0, max }).hide().non_automatable()
}

impl Default for VocalPitchProParams {
    fn default() -> Self {
        let voice = |i: usize| {
            let (interval, pan) = [(2, -50.0), (4, 50.0), (-3, -25.0), (7, 25.0)][i];
            HarmVoiceParams {
                solo: BoolParam::new(format!("Voice {} Solo", i + 1), false),
                interval: IntParam::new(format!("Voice {} Interval", i + 1), interval, IntRange::Linear { min: -12, max: 12 }).with_value_to_string(Arc::new(|v| if v > 0 { format!("+{v}") } else { format!("{v}") })),
                latch: BoolParam::new(format!("Voice {} Latch", i + 1), true),
                formant: FloatParam::new(format!("Voice {} Formant", i + 1), 100.0, FloatRange::Linear { min: 50.0, max: 150.0 }).with_step_size(1.0).with_value_to_string(Arc::new(|v| format!("{v:.0}"))),
                pan: signed(&format!("Voice {} Pan", i + 1), pan, -100.0, 100.0, ""),
                width: percent(&format!("Voice {} Width", i + 1), 0.0),
                level: FloatParam::new(format!("Voice {} Level", i + 1), -6.0, FloatRange::Skewed { min: -60.0, max: 6.0, factor: FloatRange::skew_factor(1.2) }).with_step_size(0.1).with_unit(" dB"),
                trigger: BoolParam::new(format!("Voice {} Trigger", i + 1), false),
            }
        };
        Self {
            window: Default::default(),
            receive_key: Arc::new(std::sync::atomic::AtomicBool::new(true)),
            mode: EnumParam::new("Mode", ModeParam::Auto),
            algorithm: EnumParam::new("Algorithm", AlgorithmParam::Modern),
            harmony: BoolParam::new("Harmony Player", false),
            input_type: EnumParam::new("Input Type", InputParam::AltoTenor),
            key: EnumParam::new("Key", KeyParam::C),
            scale: EnumParam::new("Scale", ScaleParam::Chromatic),
            tracking: FloatParam::new("Tracking", 50.0, FloatRange::Linear { min: 0.0, max: 100.0 }).with_step_size(1.0).with_value_to_string(Arc::new(|v| format!("{v:.0}"))),
            formant_on: BoolParam::new("Formant Correction", true),
            throat: FloatParam::new("Throat Length", 100.0, FloatRange::Linear { min: 50.0, max: 150.0 }).with_step_size(1.0).with_value_to_string(Arc::new(|v| format!("{v:.0}"))),
            transpose: IntParam::new("Transpose", 0, IntRange::Linear { min: -12, max: 12 }).with_value_to_string(Arc::new(|v| if v > 0 { format!("+{v}") } else { format!("{v}") })),
            conform: BoolParam::new("Conform to Scale", false),
            detune: FloatParam::new("Detune", 0.0, FloatRange::Linear { min: -100.0, max: 100.0 }).with_step_size(0.1).with_unit(" cents"),
            mix: percent("Mix", 100.0),
            low_latency: BoolParam::new("Use Low Latency", false),
            bypass: BoolParam::new("Bypass", false),

            retune: FloatParam::new("Retune Speed", 20.0, FloatRange::Skewed { min: 0.0, max: 400.0, factor: FloatRange::skew_factor(-1.4) })
                .with_step_size(1.0)
                .with_unit(" ms")
                .with_value_to_string(Arc::new(|v| format!("{v:.0}"))),
            expression: percent("Expression", 0.0),
            humanize: percent("Humanize", 0.0),
            natural_vibrato: signed("Natural Vibrato", 0.0, -100.0, 100.0, ""),
            ignore_vibrato: BoolParam::new("Ignore Vibrato", false),
            kb_edit: EnumParam::new("Keyboard Edit", KbEditParam::Remove).hide().non_automatable(),
            kb_latch: BoolParam::new("Keyboard Latch", true).hide().non_automatable(),

            vib_shape: EnumParam::new("Vibrato Shape", VibShapeParam::Off),
            vib_rate: FloatParam::new("Vibrato Rate", 5.5, FloatRange::Skewed { min: 0.5, max: 12.0, factor: FloatRange::skew_factor(-0.8) }).with_step_size(0.1).with_unit(" Hz"),
            vib_delay: ms("Vibrato Delay", 500.0, 3000.0),
            vib_onset: ms("Vibrato Onset Rate", 400.0, 3000.0),
            vib_variation: percent("Vibrato Variation", 0.0),
            vib_pitch: FloatParam::new("Vibrato Pitch Amount", 25.0, FloatRange::Skewed { min: 0.0, max: 200.0, factor: FloatRange::skew_factor(-1.0) })
                .with_step_size(1.0)
                .with_unit(" c")
                .with_value_to_string(Arc::new(|v| format!("{v:.0}"))),
            vib_amp: FloatParam::new("Vibrato Amplitude Amount", 0.0, FloatRange::Linear { min: 0.0, max: 6.0 }).with_step_size(0.1).with_unit(" dB"),
            vib_formant: FloatParam::new("Vibrato Formant Amount", 0.0, FloatRange::Linear { min: 0.0, max: 3.0 }).with_step_size(0.05).with_unit(" st"),

            degrees: std::array::from_fn(|i| DegreeParams { state: hidden_int(format!("{} Degree {}", ScaleParam::variants()[i / 12], i % 12 + 1), 2) }),
            notes: std::array::from_fn(|i| NoteParams { state: hidden_int(format!("Key {}", aldebaran_dsp::notes::note_name(FIRST_NOTE + i as i32)), 3) }),

            midi_notes: BoolParam::new("MIDI To Notes", false),
            midi_learn: BoolParam::new("MIDI Learn Scale", false),
            midi_octaves: BoolParam::new("MIDI All Octaves", true),

            hp_interval_mode: EnumParam::new("Harmony Interval", IntervalModeParam::Scale),
            hp_pan_mode: EnumParam::new("Harmony Pan Mode", PanModeParam::Pan),
            hp_naturalize: percent("Naturalize", 60.0),
            hp_transition: ms("Transition Time", 60.0, 1000.0),
            hp_pitch_var: FloatParam::new("Pitch Variation", 6.0, FloatRange::Linear { min: 0.0, max: 50.0 }).with_step_size(1.0).with_unit(" c").with_value_to_string(Arc::new(|v| format!("{v:.0}"))),
            hp_timing_var: ms("Timing Variation", 12.0, 60.0),
            hp_mute_input: BoolParam::new("Mute Input", false),
            hp_solo_input: BoolParam::new("Solo Input", false),
            voices: std::array::from_fn(voice),
            hp_all_latch: BoolParam::new("Trigger All Latch", true),
            hp_env_on: BoolParam::new("Envelope", true),
            hp_attack: ms("Attack", 50.0, 2000.0),
            hp_release: ms("Release", 200.0, 2000.0),
            hp_eq_on: BoolParam::new("Harmony EQ", false),
            hp_eq_shape: EnumParam::new("EQ Shape", EqShapeParam::HighPass),
            hp_eq_freq: FloatParam::new("EQ Frequency", 150.0, FloatRange::Skewed { min: 20.0, max: 20_000.0, factor: FloatRange::skew_factor(-2.0) })
                .with_step_size(1.0)
                .with_unit(" Hz")
                .with_value_to_string(Arc::new(|v| if v >= 1000.0 { format!("{:.2}k", v / 1000.0) } else { format!("{v:.0}") })),
            hp_eq_slope: EnumParam::new("EQ Slope", SlopeParam::S12),
            hp_eq_q: FloatParam::new("EQ Q", 0.7, FloatRange::Skewed { min: 0.1, max: 10.0, factor: FloatRange::skew_factor(-1.5) }).with_step_size(0.01),
            hp_eq_level: FloatParam::new("EQ Level", 0.0, FloatRange::Linear { min: -18.0, max: 18.0 }).with_step_size(0.1).with_unit(" dB"),
            hp_gate_on: BoolParam::new("Gate", false),
            hp_gate_ext: BoolParam::new("Gate External Side Chain", false),
            hp_gate_threshold: FloatParam::new("Gate Threshold", -40.0, FloatRange::Linear { min: -80.0, max: 0.0 }).with_step_size(0.5).with_unit(" dB"),
            hp_width: FloatParam::new("Harmony Width", 100.0, FloatRange::Linear { min: 0.0, max: 200.0 }).with_step_size(1.0).with_unit(" %").with_value_to_string(Arc::new(|v| format!("{v:.0}"))),

            graph: Arc::new(RwLock::new(GraphDoc::default())),
            learned: Arc::new(RwLock::new([0; 2])),
            prefs: Arc::new(RwLock::new(Prefs::default())),
        }
    }
}

impl VocalPitchProParams {
    /// The keyboard edit of a MIDI note (notes off the keyboard follow the scale).
    pub fn key_override(&self, midi: i32) -> Override {
        let i = midi - FIRST_NOTE;
        if (0..KEYS as i32).contains(&i) {
            Override::from_index(self.notes[i as usize].state.value())
        } else {
            Override::Scale
        }
    }

    /// The selected scale's edit for pitch class `pc` (relative to C).
    pub fn degree(&self, pc: u8) -> NoteState {
        let key = self.key.value().to_index() as u8;
        let rel = (pc + 12 - key) % 12;
        self.degrees[self.scale.value().to_index() * 12 + rel as usize].get()
    }

    /// The degree parameter of the selected scale for an interval above the key.
    pub fn degree_param(&self, rel: usize) -> &IntParam {
        &self.degrees[self.scale.value().to_index() * 12 + rel].state
    }

    /// The throat length as a formant shift (semitones): longer is deeper.
    pub fn throat_semis(&self) -> f32 {
        -12.0 * (self.throat.value() / 100.0).log2()
    }
}
