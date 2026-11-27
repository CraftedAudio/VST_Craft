//! B-Pitch RT parameters. Parameter IDs are stored in projects and presets: never change one
//! after release.
//!
//! The scale (root, scale, note rules, tuning and range) isn't a parameter: it's saved with the
//! project in [`breakers_pitch::ScaleStore`], so other instances can send one in.

use breakers_pitch::ScaleStore;
use craft_tune::tuner::LatencyMode;
use nice_plug::params::persist::PersistentField;
use nice_plug::prelude::*;
use std::sync::atomic::{AtomicBool, AtomicI8, Ordering};
use std::sync::Arc;

#[derive(Enum, Debug, PartialEq, Eq, Clone, Copy)]
pub enum Quality {
    #[name = "Zero Latency"]
    Zero,
    #[name = "Low Latency"]
    Low,
    #[name = "High Quality"]
    High,
}

impl Quality {
    pub fn mode(self) -> LatencyMode {
        match self {
            Quality::Zero => LatencyMode::Live,
            Quality::Low => LatencyMode::Low,
            Quality::High => LatencyMode::High,
        }
    }
}

/// What notes from the keyboard or MIDI do.
#[derive(Enum, Debug, PartialEq, Eq, Clone, Copy)]
pub enum KeyMode {
    #[name = "Reference Tone"]
    Tone,
    #[name = "Target Pitch"]
    Target,
}

/// Parameters MIDI Learn can map a controller to, by index (stored in the project by ID).
pub const LEARNABLE: &[&str] = &["speed", "transition", "link", "tol_cents", "tol_time", "vibrato", "vib_depth", "correction", "amount", "formant", "reference", "tone_level"];

/// Which learnable parameter each MIDI controller moves (-1: none). Saved as (CC, parameter
/// ID) pairs; the audio thread reads it without locking. Clones share the same map.
#[derive(Clone)]
pub struct MidiMap {
    cc: Arc<[AtomicI8; 128]>,
}

impl Default for MidiMap {
    fn default() -> Self {
        Self { cc: Arc::new(std::array::from_fn(|_| AtomicI8::new(-1))) }
    }
}

impl MidiMap {
    pub fn get(&self, cc: u8) -> Option<usize> {
        let v = self.cc[cc as usize & 127].load(Ordering::Relaxed);
        (v >= 0).then_some(v as usize)
    }

    /// Maps `cc` to learnable parameter `index`, dropping any other controller on it.
    pub fn assign(&self, cc: u8, index: usize) {
        for c in self.cc.iter() {
            if c.load(Ordering::Relaxed) == index as i8 {
                c.store(-1, Ordering::Relaxed);
            }
        }
        self.cc[cc as usize & 127].store(index as i8, Ordering::Relaxed);
    }

    pub fn forget(&self, index: usize) {
        for c in self.cc.iter() {
            if c.load(Ordering::Relaxed) == index as i8 {
                c.store(-1, Ordering::Relaxed);
            }
        }
    }

    /// The controller mapped to parameter `index`.
    pub fn cc_for(&self, index: usize) -> Option<u8> {
        self.cc.iter().position(|c| c.load(Ordering::Relaxed) == index as i8).map(|c| c as u8)
    }
}

impl<'a> PersistentField<'a, Vec<(u8, String)>> for MidiMap {
    fn set(&self, new_value: Vec<(u8, String)>) {
        for c in self.cc.iter() {
            c.store(-1, Ordering::Relaxed);
        }
        for (cc, id) in new_value {
            if let Some(i) = LEARNABLE.iter().position(|l| *l == id) {
                self.cc[cc as usize & 127].store(i as i8, Ordering::Relaxed);
            }
        }
    }

    fn map<F, R>(&self, f: F) -> R
    where
        F: Fn(&Vec<(u8, String)>) -> R,
    {
        let list: Vec<(u8, String)> = self
            .cc
            .iter()
            .enumerate()
            .filter_map(|(cc, v)| {
                let i = v.load(Ordering::Relaxed);
                let id = if i >= 0 { LEARNABLE.get(i as usize) } else { None };
                id.map(|id| (cc as u8, id.to_string()))
            })
            .collect();
        f(&list)
    }
}

#[derive(Params)]
pub struct BPitchRTParams {
    #[id = "speed"]
    pub speed: FloatParam,
    #[id = "transition"]
    pub transition: FloatParam,
    #[id = "link"]
    pub link: BoolParam,
    #[id = "tol_cents"]
    pub tol_cents: FloatParam,
    #[id = "tol_time"]
    pub tol_time: FloatParam,
    #[id = "vibrato"]
    pub vibrato: BoolParam,
    #[id = "vib_depth"]
    pub vib_depth: FloatParam,
    #[id = "correction"]
    pub correction: BoolParam,
    #[id = "amount"]
    pub amount: FloatParam,
    #[id = "formant"]
    pub formant: BoolParam,
    /// Reference pitch offset from A = 440 Hz (cents; shown in Hz).
    #[id = "reference"]
    pub reference: FloatParam,
    #[id = "quality"]
    pub quality: EnumParam<Quality>,
    #[id = "key_mode"]
    pub key_mode: EnumParam<KeyMode>,
    #[id = "tone_level"]
    pub tone_level: FloatParam,
    #[id = "receive_key"]
    pub receive_key: BoolParam,
    #[id = "bypass"]
    pub bypass: BoolParam,

    #[persist = "scale"]
    pub scale: ScaleStore,
    #[persist = "midi-learn"]
    pub midi_map: MidiMap,
    /// Keyboard edits apply to every octave.
    #[persist = "group-octaves"]
    pub group_octaves: Arc<AtomicBool>,
    /// The editor window's size in this instance, saved with the project.
    #[persist = "editor-size"]
    pub window: craft_gui::window::Remembered,
}

fn ms(name: &str, default: f32) -> FloatParam {
    FloatParam::new(name, default, FloatRange::Skewed { min: 0.1, max: 800.0, factor: FloatRange::skew_factor(-2.2) })
        .with_step_size(0.1)
        .with_value_to_string(Arc::new(|v| if v < 10.0 { format!("{v:.1} ms") } else { format!("{v:.0} ms") }))
        .with_string_to_value(Arc::new(|s| s.trim().trim_end_matches("ms").trim().parse().ok()))
}

/// "Off" at zero.
fn off_or(unit: &'static str) -> Arc<dyn Fn(f32) -> String + Send + Sync> {
    Arc::new(move |v| if v < 0.5 { "Off".to_owned() } else { format!("{v:.0}{unit}") })
}

fn parse_off(unit: &'static str) -> Arc<dyn Fn(&str) -> Option<f32> + Send + Sync> {
    Arc::new(move |s| {
        let s = s.trim();
        if s.eq_ignore_ascii_case("off") {
            Some(0.0)
        } else {
            s.trim_end_matches(unit.trim()).trim().parse().ok()
        }
    })
}

pub fn reference_hz(cents: f32) -> f32 {
    440.0 * (cents / 1200.0).exp2()
}

impl Default for BPitchRTParams {
    fn default() -> Self {
        Self {
            speed: ms("Speed", 15.0),
            transition: ms("Note Transition", 120.0),
            link: BoolParam::new("Link", false),
            tol_cents: FloatParam::new("Tolerance Cents", 0.0, FloatRange::Linear { min: 0.0, max: 40.0 }).with_step_size(1.0).with_value_to_string(off_or(" ct")).with_string_to_value(parse_off(" ct")),
            tol_time: FloatParam::new("Tolerance Time", 0.0, FloatRange::Linear { min: 0.0, max: 300.0 }).with_step_size(1.0).with_value_to_string(off_or(" ms")).with_string_to_value(parse_off(" ms")),
            vibrato: BoolParam::new("Vibrato", true),
            vib_depth: FloatParam::new("Vibrato Depth", 100.0, FloatRange::Linear { min: 0.0, max: 200.0 }).with_step_size(1.0).with_unit(" %"),
            correction: BoolParam::new("Correction", true),
            amount: FloatParam::new("Correction %", 100.0, FloatRange::Linear { min: 1.0, max: 100.0 }).with_step_size(1.0).with_unit(" %"),
            formant: BoolParam::new("Formant Correction", true).with_value_to_string(Arc::new(|v| if v { "Corrected".into() } else { "Non-Corrected".into() })),
            reference: FloatParam::new("Reference Pitch", 0.0, FloatRange::Linear { min: -100.0, max: 100.0 })
                .with_step_size(0.1)
                .with_value_to_string(Arc::new(|c| format!("{:.2} Hz", reference_hz(c))))
                .with_string_to_value(Arc::new(|s| {
                    let hz: f32 = s.trim().trim_end_matches("Hz").trim().parse().ok()?;
                    Some((1200.0 * (hz / 440.0).log2()).clamp(-100.0, 100.0))
                })),
            quality: EnumParam::new("Quality", Quality::Zero),
            key_mode: EnumParam::new("Keyboard", KeyMode::Tone),
            tone_level: FloatParam::new("Tone Level", 0.0, FloatRange::Linear { min: -18.0, max: 18.0 }).with_step_size(0.1).with_unit(" dB"),
            receive_key: BoolParam::new("Receive Key", true),
            bypass: BoolParam::new("Bypass", false),
            scale: ScaleStore::new(),
            midi_map: MidiMap::default(),
            group_octaves: Arc::new(AtomicBool::new(true)),
            window: Default::default(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_follow_the_spec() {
        let p = BPitchRTParams::default();
        assert_eq!(p.speed.value(), 15.0);
        assert_eq!(p.transition.value(), 120.0);
        assert!(!p.link.value() && p.vibrato.value() && p.correction.value() && p.formant.value());
        assert_eq!(p.vib_depth.value(), 100.0);
        assert_eq!(p.amount.value(), 100.0);
        assert_eq!(p.tol_cents.to_string(), "Off");
        assert_eq!(p.reference.to_string(), "440.00 Hz");
        // The reference spans 415.3 to 466.16 Hz
        assert!((reference_hz(-100.0) - 415.3).abs() < 0.05 && (reference_hz(100.0) - 466.16).abs() < 0.05);
    }

    #[test]
    fn learned_controllers_round_trip() {
        let m = MidiMap::default();
        m.assign(74, 0);
        m.assign(75, 6);
        m.assign(76, 0);
        assert_eq!(m.get(74), None);
        let saved = m.map(|v| v.clone());
        assert_eq!(saved, vec![(75, "vib_depth".to_string()), (76, "speed".to_string())]);
        let n = MidiMap::default();
        n.set(saved);
        assert_eq!((n.get(76), n.cc_for(6)), (Some(0), Some(75)));
    }
}
