//! B-Pitch parameters. Parameter IDs are stored in projects and presets: never change one after
//! release.
//!
//! Only the global settings are parameters. Each note's correction (Speed, Note Transition,
//! Ratio, vibrato) belongs to the note and is saved in the document; the scale is saved in
//! [`breakers_pitch::ScaleStore`] so other instances can send one in.

use crate::doc::TuneDoc;
use breakers_pitch::ScaleStore;
use nice_plug::prelude::*;
use serde::{Deserialize, Serialize};
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, RwLock};

/// How times are shown on the ruler.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum TimeDisplay {
    #[default]
    MinSec,
    BarsBeats,
    Samples,
}

/// Editor preferences (saved per instance).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Prefs {
    /// The view follows the playhead.
    pub follow: bool,
    pub time: TimeDisplay,
    /// The overview shows only what's in view (Field of View) instead of the whole track.
    pub field_of_view: bool,
    /// Clicking a piano key plays it.
    pub key_tone: bool,
}

impl Default for Prefs {
    fn default() -> Self {
        Self { follow: true, time: TimeDisplay::MinSec, field_of_view: false, key_tone: true }
    }
}

#[derive(Params)]
pub struct BPitchParams {
    /// Reference pitch (Hz). Set it before scanning: the scan is measured against it.
    #[id = "reference"]
    pub reference: FloatParam,
    /// Global pitch shift (semitones) on everything scanned.
    #[id = "shift"]
    pub shift: IntParam,
    #[id = "formant"]
    pub formant: BoolParam,
    /// MIDI notes held during playback set the target.
    #[id = "receive_midi"]
    pub receive_midi: BoolParam,
    #[id = "receive_key"]
    pub receive_key: BoolParam,
    #[id = "bypass"]
    pub bypass: BoolParam,

    #[persist = "doc"]
    pub doc: Arc<RwLock<TuneDoc>>,
    #[persist = "scale"]
    pub scale: ScaleStore,
    #[persist = "prefs"]
    pub prefs: Arc<RwLock<Prefs>>,
    #[persist = "group-octaves"]
    pub group_octaves: Arc<AtomicBool>,
    /// The editor window's size in this instance, saved with the project.
    #[persist = "editor-size"]
    pub window: craft_gui::window::Remembered,
}

impl Default for BPitchParams {
    fn default() -> Self {
        Self {
            reference: FloatParam::new("Reference Pitch", 440.0, FloatRange::Linear { min: 220.0, max: 880.0 }).with_step_size(0.1).with_unit(" Hz").non_automatable(),
            shift: IntParam::new("Global Pitch Shift", 0, IntRange::Linear { min: -12, max: 12 }).with_unit(" st"),
            formant: BoolParam::new("Formant Correction", true).with_value_to_string(Arc::new(|v| if v { "Corrected".into() } else { "Non-Corrected".into() })),
            receive_midi: BoolParam::new("Receive MIDI", false),
            receive_key: BoolParam::new("Receive Key", true),
            bypass: BoolParam::new("Bypass", false),
            doc: Arc::new(RwLock::new(TuneDoc::default())),
            scale: ScaleStore::new(),
            prefs: Arc::new(RwLock::new(Prefs::default())),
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
        let p = BPitchParams::default();
        assert_eq!(p.reference.value(), 440.0);
        assert_eq!(p.shift.value(), 0);
        assert!(p.formant.value());
        let d = p.doc.read().unwrap();
        // The initial correction: Speed 15 ms, Note Transition 120 ms, Ratio 100 %
        assert_eq!((d.new_params.speed_ms, d.new_params.transition_ms, d.new_params.ratio), (15.0, 120.0, 1.0));
        assert!(!d.new_seg.vibrato);
    }
}
