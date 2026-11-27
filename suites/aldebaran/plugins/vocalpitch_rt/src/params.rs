//! VocalPitch RT parameters. Parameter IDs are stored in projects and presets: never change one
//! after release.

use aldebaran_dsp::correct::Algorithm;
use aldebaran_dsp::detect::VocalRange;
use aldebaran_dsp::notes::{Override, Scale};
use aldebaran_dsp::tuner::LatencyMode;
use aldebaran_dsp::vibrato::{Shape, Threshold};
use nice_plug::prelude::*;
use std::sync::Arc;

/// The keyboard: MIDI notes `FIRST_NOTE` .. `FIRST_NOTE + KEYS`.
pub const FIRST_NOTE: i32 = 24;
pub const KEYS: usize = 78;

#[derive(Enum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum RangeParam {
    Soprano,
    #[name = "Alto/Tenor"]
    AltoTenor,
    #[name = "Baritone/Bass"]
    BaritoneBass,
    #[name = "High/Mid Instrument"]
    Instrument,
    #[name = "Bass Instrument"]
    BassInstrument,
}

impl RangeParam {
    pub fn range(self) -> VocalRange {
        match self {
            RangeParam::Soprano => VocalRange::Soprano,
            RangeParam::AltoTenor => VocalRange::AltoTenor,
            RangeParam::BaritoneBass => VocalRange::BaritoneBass,
            RangeParam::Instrument => VocalRange::Instrument,
            RangeParam::BassInstrument => VocalRange::BassInstrument,
        }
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

impl KeyParam {
    pub fn pitch_class(self) -> u8 {
        self.to_index() as u8
    }
}

#[derive(Enum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScaleParam {
    Chromatic,
    Major,
    Minor,
    #[name = "Harmonic Minor"]
    HarmonicMinor,
    #[name = "Melodic Minor"]
    MelodicMinor,
    #[name = "Blues"]
    Blues,
    #[name = "Pentatonic Major"]
    PentatonicMajor,
    #[name = "Pentatonic Minor"]
    PentatonicMinor,
    Diminished,
    #[name = "Whole Tone"]
    WholeTone,
    Dorian,
    Phrygian,
    Lydian,
    Mixolydian,
    Locrian,
}

impl ScaleParam {
    pub fn scale(self) -> Scale {
        Scale::ALL[self.to_index()]
    }
}

#[derive(Enum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum LatencyParam {
    Live,
    #[name = "Low Latency"]
    Low,
    #[name = "High Quality"]
    High,
}

impl LatencyParam {
    pub fn mode(self) -> LatencyMode {
        match self {
            LatencyParam::Live => LatencyMode::Live,
            LatencyParam::Low => LatencyMode::Low,
            LatencyParam::High => LatencyMode::High,
        }
    }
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
pub enum ThresholdParam {
    Narrow,
    Wide,
}

impl ThresholdParam {
    pub fn threshold(self) -> Threshold {
        match self {
            ThresholdParam::Narrow => Threshold::Narrow,
            ThresholdParam::Wide => Threshold::Wide,
        }
    }
}

#[derive(Enum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum ShapeParam {
    Sine,
    Square,
    Saw,
    Triangle,
}

impl ShapeParam {
    pub fn shape(self) -> Shape {
        match self {
            ShapeParam::Sine => Shape::Sine,
            ShapeParam::Square => Shape::Square,
            ShapeParam::Saw => Shape::Saw,
            ShapeParam::Triangle => Shape::Triangle,
        }
    }
}

/// One keyboard note's edit: 0 = as the scale says, 1 = included, 2 = removed, 3 = bypassed.
#[derive(Params)]
pub struct NoteParams {
    #[id = "note"]
    pub state: IntParam,
}

impl NoteParams {
    pub fn get(&self) -> Override {
        Override::from_index(self.state.value())
    }
}

#[derive(Params)]
pub struct VocalPitchRTParams {
    #[id = "range"]
    pub range: EnumParam<RangeParam>,
    #[id = "key"]
    pub key: EnumParam<KeyParam>,
    #[id = "scale"]
    pub scale: EnumParam<ScaleParam>,
    #[id = "latency"]
    pub latency: EnumParam<LatencyParam>,
    #[id = "algorithm"]
    pub algorithm: EnumParam<AlgorithmParam>,

    #[id = "retune"]
    pub retune: FloatParam,
    #[id = "humanize"]
    pub humanize: FloatParam,
    #[id = "expression"]
    pub expression: FloatParam,

    #[id = "transpose"]
    pub transpose: IntParam,
    #[id = "formant"]
    pub formant: FloatParam,
    #[id = "link"]
    pub link: BoolParam,

    #[id = "preserve"]
    pub preserve: BoolParam,
    #[id = "vib_amount"]
    pub vib_amount: FloatParam,
    #[id = "vib_threshold"]
    pub vib_threshold: EnumParam<ThresholdParam>,

    #[id = "vfx_on"]
    pub vfx_on: BoolParam,
    #[id = "vfx_rate"]
    pub vfx_rate: FloatParam,
    #[id = "vfx_shape"]
    pub vfx_shape: EnumParam<ShapeParam>,
    #[id = "vfx_delay"]
    pub vfx_delay: FloatParam,
    #[id = "vfx_attack"]
    pub vfx_attack: FloatParam,
    #[id = "vfx_variation"]
    pub vfx_variation: FloatParam,
    #[id = "vfx_pitch"]
    pub vfx_pitch: FloatParam,
    #[id = "vfx_amp"]
    pub vfx_amp: FloatParam,
    #[id = "vfx_timbre"]
    pub vfx_timbre: FloatParam,

    #[id = "detune"]
    pub detune: FloatParam,
    #[id = "tracking"]
    pub tracking: FloatParam,

    #[id = "midi"]
    pub midi: BoolParam,
    #[id = "octave_sync"]
    pub octave_sync: BoolParam,
    #[nested(array, group = "Notes")]
    pub notes: [NoteParams; KEYS],

    #[id = "bypass"]
    pub bypass: BoolParam,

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

impl Default for VocalPitchRTParams {
    fn default() -> Self {
        Self {
            window: Default::default(),
            receive_key: Arc::new(std::sync::atomic::AtomicBool::new(true)),
            range: EnumParam::new("Vocal Range", RangeParam::AltoTenor),
            key: EnumParam::new("Key", KeyParam::C),
            scale: EnumParam::new("Scale", ScaleParam::Chromatic),
            latency: EnumParam::new("Latency Mode", LatencyParam::Low),
            algorithm: EnumParam::new("Algorithm", AlgorithmParam::Modern),

            retune: FloatParam::new("Retune Speed", 20.0, FloatRange::Skewed { min: 0.0, max: 400.0, factor: FloatRange::skew_factor(-1.4) })
                .with_step_size(1.0)
                .with_unit(" ms")
                .with_value_to_string(Arc::new(|v| format!("{v:.0}"))),
            humanize: percent("Humanize", 0.0),
            expression: percent("Expression", 0.0),

            transpose: IntParam::new("Transpose", 0, IntRange::Linear { min: -24, max: 24 }).with_unit(" st"),
            formant: FloatParam::new("Formant", 0.0, FloatRange::Linear { min: -12.0, max: 12.0 }).with_step_size(0.1).with_unit(" st"),
            link: BoolParam::new("Transpose/Formant Link", false),

            preserve: BoolParam::new("Preserve Vibrato", true),
            vib_amount: FloatParam::new("Vibrato Cut/Boost", 0.0, FloatRange::Linear { min: -100.0, max: 100.0 })
                .with_step_size(1.0)
                .with_unit(" %")
                .with_value_to_string(Arc::new(|v| if v > 0.5 { format!("+{v:.0}") } else { format!("{v:.0}") })),
            vib_threshold: EnumParam::new("Vibrato Threshold", ThresholdParam::Wide),

            vfx_on: BoolParam::new("Vibrato Generator", false),
            vfx_rate: FloatParam::new("Vibrato Rate", 5.5, FloatRange::Skewed { min: 0.5, max: 12.0, factor: FloatRange::skew_factor(-0.8) }).with_step_size(0.1).with_unit(" Hz"),
            vfx_shape: EnumParam::new("Vibrato Shape", ShapeParam::Sine),
            vfx_delay: ms("Vibrato Delay", 500.0, 3000.0),
            vfx_attack: ms("Vibrato Attack", 500.0, 3000.0),
            vfx_variation: ms("Vibrato Variation", 10.0, 100.0),
            vfx_pitch: FloatParam::new("Vibrato Pitch", 18.0, FloatRange::Skewed { min: 0.0, max: 200.0, factor: FloatRange::skew_factor(-1.0) })
                .with_step_size(1.0)
                .with_unit(" c")
                .with_value_to_string(Arc::new(|v| format!("{v:.0}"))),
            vfx_amp: FloatParam::new("Vibrato Amplitude", 0.3, FloatRange::Linear { min: 0.0, max: 6.0 }).with_step_size(0.1).with_unit(" dB"),
            vfx_timbre: FloatParam::new("Vibrato Timbre", 4.2, FloatRange::Linear { min: 0.0, max: 12.0 }).with_step_size(0.1).with_unit(" dB"),

            detune: FloatParam::new("Detune", 0.0, FloatRange::Linear { min: -100.0, max: 100.0 }).with_step_size(0.1).with_unit(" cents"),
            tracking: FloatParam::new("Pitch Tracking", 50.0, FloatRange::Linear { min: 0.0, max: 100.0 }).with_step_size(1.0).with_value_to_string(Arc::new(|v| format!("{v:.0}"))),

            midi: BoolParam::new("MIDI Targets", false),
            octave_sync: BoolParam::new("All Octaves", true).hide().non_automatable(),
            notes: std::array::from_fn(|i| NoteParams {
                state: IntParam::new(format!("Note {}", aldebaran_dsp::notes::note_name(FIRST_NOTE + i as i32)), 0, IntRange::Linear { min: 0, max: 3 }).hide().non_automatable(),
            }),

            bypass: BoolParam::new("Bypass", false),
        }
    }
}

impl VocalPitchRTParams {
    /// The keyboard edit of a MIDI note (notes off the keyboard follow the scale).
    pub fn note_override(&self, midi: i32) -> Override {
        let i = midi - FIRST_NOTE;
        if (0..KEYS as i32).contains(&i) {
            self.notes[i as usize].get()
        } else {
            Override::Scale
        }
    }
}
