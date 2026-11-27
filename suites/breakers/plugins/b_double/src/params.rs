//! B-Double parameters. Parameter IDs and enum variant names are stored in projects and presets:
//! never change one after release.

use breakers_dsp::doubler::{
    DoublerSettings, Range as DspRange, Routing as DspRouting, ShelfSettings, VoiceSettings, DELAY_MAX_MS, DEPTH_MAX, DETUNE_MAX, FREQ_MAX, FREQ_MIN, GAIN_MIN_DB, MASTER_MIN_DB, PAN_MAX, RATE_MAX, RATE_MIN,
    SHELF_MAX_DB, SHELF_MIN_DB, VOICES,
};
use nice_plug::prelude::*;
use std::sync::Arc;

/// Which input a voice takes from a stereo source.
#[derive(Enum, Debug, Clone, Copy, PartialEq)]
pub enum Routing {
    #[name = "L+R"]
    Both,
    #[name = "L"]
    Left,
    #[name = "R"]
    Right,
}

#[derive(Enum, Debug, Clone, Copy, PartialEq)]
pub enum Range {
    #[name = "20 Hz"]
    Hz20,
    #[name = "80 Hz"]
    Hz80,
}

fn parse_number(s: &str, unit: &str) -> Option<f32> {
    s.trim().trim_end_matches(unit).trim().trim_start_matches('+').parse().ok()
}

fn level(name: &str, default: f32, min: f32) -> FloatParam {
    FloatParam::new(name, default, FloatRange::Skewed { min, max: 0.0, factor: FloatRange::skew_factor(1.0) })
        .with_step_size(0.1)
        .with_value_to_string(Arc::new(|v| format!("{v:.1} dB")))
        .with_string_to_value(Arc::new(|s| parse_number(s, "dB")))
}

fn pan(name: &str, default: f32) -> FloatParam {
    FloatParam::new(name, default, FloatRange::Linear { min: -PAN_MAX, max: PAN_MAX })
        .with_step_size(0.5)
        .with_value_to_string(Arc::new(|v| {
            if v.abs() < 0.25 {
                "C".to_owned()
            } else if v < 0.0 {
                format!("{:.1} L", -v)
            } else {
                format!("{v:.1} R")
            }
        }))
        .with_string_to_value(Arc::new(|s| {
            let t = s.trim().to_ascii_uppercase();
            if t == "C" {
                Some(0.0)
            } else if let Some(v) = t.strip_suffix('L') {
                v.trim().parse::<f32>().ok().map(|v| -v)
            } else if let Some(v) = t.strip_suffix('R') {
                v.trim().parse().ok()
            } else {
                t.parse().ok()
            }
        }))
}

fn freq(name: &str, default: f32) -> FloatParam {
    FloatParam::new(name, default, FloatRange::Skewed { min: FREQ_MIN, max: FREQ_MAX, factor: FloatRange::skew_factor(-2.0) })
        .with_step_size(1.0)
        .with_value_to_string(Arc::new(|v| format!("{v:.0} Hz")))
        .with_string_to_value(Arc::new(|s| {
            let t = s.trim().to_ascii_lowercase();
            let t = t.trim_end_matches("hz").trim();
            match t.strip_suffix('k') {
                Some(k) => k.trim().parse::<f32>().ok().map(|v| v * 1000.0),
                None => t.parse().ok(),
            }
        }))
}

fn shelf_gain(name: &str) -> FloatParam {
    // Most of the travel covers the boosts and gentle cuts; the last stretch drops to a cut filter
    FloatParam::new(name, 0.0, FloatRange::Skewed { min: SHELF_MIN_DB, max: SHELF_MAX_DB, factor: FloatRange::skew_factor(1.0) })
        .with_step_size(0.1)
        .with_value_to_string(Arc::new(|v| format!("{v:+.1} dB")))
        .with_string_to_value(Arc::new(|s| parse_number(s, "dB")))
}

/// The controls of one voice.
#[derive(Params)]
pub struct VoiceParams {
    #[id = "on"]
    pub on: BoolParam,
    #[id = "gain"]
    pub gain: FloatParam,
    #[id = "pan"]
    pub pan: FloatParam,
    #[id = "delay"]
    pub delay: FloatParam,
    #[id = "fdbk"]
    pub feedback: FloatParam,
    #[id = "oct"]
    pub octave: BoolParam,
    #[id = "detune"]
    pub detune: FloatParam,
    #[id = "depth"]
    pub depth: FloatParam,
    #[id = "rate"]
    pub rate: FloatParam,
    #[id = "route"]
    pub routing: EnumParam<Routing>,
}

/// Defaults of one voice: on, gain, pan, delay, detune and the input it takes from a stereo source.
struct Defaults(bool, f32, f32, f32, f32, Routing);

impl VoiceParams {
    fn new(n: usize, d: Defaults) -> Self {
        let name = |what: &str| format!("Voice {n} {what}");
        Self {
            on: BoolParam::new(name("On"), d.0),
            gain: level(&name("Gain"), d.1, GAIN_MIN_DB),
            pan: pan(&name("Pan"), d.2),
            delay: FloatParam::new(name("Delay"), d.3, FloatRange::Skewed { min: 0.0, max: DELAY_MAX_MS, factor: FloatRange::skew_factor(-0.5) })
                .with_step_size(0.1)
                .with_value_to_string(Arc::new(|v| format!("{v:.1} ms")))
                .with_string_to_value(Arc::new(|s| parse_number(s, "ms"))),
            feedback: FloatParam::new(name("Feedback"), 0.0, FloatRange::Linear { min: 0.0, max: 100.0 })
                .with_step_size(1.0)
                .with_value_to_string(Arc::new(|v| format!("{v:.0} %")))
                .with_string_to_value(Arc::new(|s| parse_number(s, "%"))),
            octave: BoolParam::new(name("Octave"), false).with_value_to_string(Arc::new(|v| if v { "Down".to_owned() } else { "Off".to_owned() })),
            detune: FloatParam::new(name("Detune"), d.4, FloatRange::Linear { min: -DETUNE_MAX, max: DETUNE_MAX })
                .with_step_size(1.0)
                .with_value_to_string(Arc::new(|v| format!("{v:+.0} ct")))
                .with_string_to_value(Arc::new(|s| parse_number(s, "ct"))),
            depth: FloatParam::new(name("Mod Depth"), 0.0, FloatRange::Linear { min: -DEPTH_MAX, max: DEPTH_MAX })
                .with_step_size(1.0)
                .with_value_to_string(Arc::new(|v| format!("{v:+.0} ct")))
                .with_string_to_value(Arc::new(|s| parse_number(s, "ct"))),
            rate: FloatParam::new(name("Mod Rate"), 1.0, FloatRange::Skewed { min: RATE_MIN, max: RATE_MAX, factor: FloatRange::skew_factor(-2.2) })
                .with_step_size(0.01)
                .with_value_to_string(Arc::new(|v| if v < 10.0 { format!("{v:.2} Hz") } else { format!("{v:.1} Hz") }))
                .with_string_to_value(Arc::new(|s| parse_number(s, "Hz"))),
            routing: EnumParam::new(name("Input"), d.5),
        }
    }

    fn settings(&self) -> VoiceSettings {
        VoiceSettings {
            on: self.on.value(),
            gain_db: self.gain.value(),
            pan: self.pan.value(),
            delay_ms: self.delay.value(),
            feedback: self.feedback.value() / 100.0,
            octave: self.octave.value(),
            detune: self.detune.value(),
            depth: self.depth.value(),
            rate_hz: self.rate.value(),
            routing: match self.routing.value() {
                Routing::Both => DspRouting::Both,
                Routing::Left => DspRouting::Left,
                Routing::Right => DspRouting::Right,
            },
        }
    }
}

#[derive(Params)]
pub struct BDoubleParams {
    #[nested(id_prefix = "v1", group = "Voice 1")]
    pub v1: VoiceParams,
    #[nested(id_prefix = "v2", group = "Voice 2")]
    pub v2: VoiceParams,
    #[nested(id_prefix = "v3", group = "Voice 3")]
    pub v3: VoiceParams,
    #[nested(id_prefix = "v4", group = "Voice 4")]
    pub v4: VoiceParams,
    #[nested(id_prefix = "v5", group = "Voice 5")]
    pub v5: VoiceParams,
    #[nested(id_prefix = "v6", group = "Voice 6")]
    pub v6: VoiceParams,

    #[id = "direct_on"]
    pub direct_on: BoolParam,
    #[id = "direct_gain"]
    pub direct_gain: FloatParam,
    #[id = "direct_pan"]
    pub direct_pan: FloatParam,
    /// Delay the direct signal to line up with the voices' inherent latency.
    #[id = "align"]
    pub align: BoolParam,
    /// The feedback paths' high-pass.
    #[id = "fb_hp"]
    pub fb_hp: FloatParam,
    #[id = "range"]
    pub range: EnumParam<Range>,
    /// Restarts every voice's modulation on its rising edge.
    #[id = "mod_reset"]
    pub mod_reset: BoolParam,

    #[id = "low_on"]
    pub low_on: BoolParam,
    #[id = "low_gain"]
    pub low_gain: FloatParam,
    #[id = "low_freq"]
    pub low_freq: FloatParam,
    #[id = "high_on"]
    pub high_on: BoolParam,
    #[id = "high_gain"]
    pub high_gain: FloatParam,
    #[id = "high_freq"]
    pub high_freq: FloatParam,

    #[id = "master"]
    pub master: FloatParam,
    #[id = "bypass"]
    pub bypass: BoolParam,

    /// The editor window's size in this instance, saved with the project.
    #[persist = "editor-size"]
    pub window: craft_gui::window::Remembered,
}

impl BDoubleParams {
    pub fn voices(&self) -> [&VoiceParams; VOICES] {
        [&self.v1, &self.v2, &self.v3, &self.v4, &self.v5, &self.v6]
    }

    pub fn settings(&self) -> DoublerSettings {
        DoublerSettings {
            voices: self.voices().map(VoiceParams::settings),
            direct_on: self.direct_on.value(),
            direct_gain_db: self.direct_gain.value(),
            direct_pan: self.direct_pan.value(),
            align: self.align.value(),
            feedback_hp: self.fb_hp.value(),
            range: match self.range.value() {
                Range::Hz20 => DspRange::Hz20,
                Range::Hz80 => DspRange::Hz80,
            },
            low: ShelfSettings { on: self.low_on.value(), gain_db: self.low_gain.value(), freq: self.low_freq.value() },
            high: ShelfSettings { on: self.high_on.value(), gain_db: self.high_gain.value(), freq: self.high_freq.value() },
            master_db: self.master.value(),
        }
    }
}

impl Default for BDoubleParams {
    fn default() -> Self {
        use Routing::*;
        Self {
            window: Default::default(),
            // Voices 1-4 follow the four-voice defaults; 5 and 6 start switched off
            v1: VoiceParams::new(1, Defaults(true, -6.0, -45.0, 9.4, -5.0, Left)),
            v2: VoiceParams::new(2, Defaults(true, -12.0, 45.0, 16.0, 5.0, Right)),
            v3: VoiceParams::new(3, Defaults(true, -6.0, 45.0, 23.7, 4.0, Right)),
            v4: VoiceParams::new(4, Defaults(true, -12.0, -45.0, 21.0, -4.0, Left)),
            v5: VoiceParams::new(5, Defaults(false, -12.0, -25.0, 30.0, -8.0, Left)),
            v6: VoiceParams::new(6, Defaults(false, -12.0, 25.0, 35.0, 8.0, Right)),
            direct_on: BoolParam::new("Direct", true),
            direct_gain: level("Direct Gain", 0.0, GAIN_MIN_DB),
            direct_pan: pan("Direct Pan", 0.0),
            align: BoolParam::new("Align Direct", false).with_value_to_string(Arc::new(|v| if v { "Yes".to_owned() } else { "No".to_owned() })),
            fb_hp: freq("Feedback High Pass", FREQ_MIN),
            range: EnumParam::new("Range", Range::Hz80),
            mod_reset: BoolParam::new("Mod Reset", false),
            low_on: BoolParam::new("Low Shelf", true),
            low_gain: shelf_gain("Low Shelf Gain"),
            low_freq: freq("Low Shelf Freq", 101.0),
            high_on: BoolParam::new("High Shelf", true),
            high_gain: shelf_gain("High Shelf Gain"),
            high_freq: freq("High Shelf Freq", 1306.0),
            master: FloatParam::new("Master", 0.0, FloatRange::Linear { min: MASTER_MIN_DB, max: 0.0 })
                .with_step_size(0.1)
                .with_value_to_string(Arc::new(|v| format!("{v:.1} dB")))
                .with_string_to_value(Arc::new(|s| parse_number(s, "dB"))),
            bypass: BoolParam::new("Bypass", false),
        }
    }
}
