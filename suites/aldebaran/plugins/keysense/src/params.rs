//! KeySense parameters. Parameter IDs are stored in projects and presets: never change one
//! after release.

use aldebaran_kit::keybus::{BusScale, KeyMessage};
use nice_plug::prelude::*;
use serde::{Deserialize, Serialize};
use std::sync::{Arc, RwLock};

/// The Manual mode's key and scale: the 12 major keys, the 12 minor keys and Chromatic.
#[derive(Enum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeyScale {
    #[name = "C Major"]
    CMaj,
    #[name = "Db Major"]
    DbMaj,
    #[name = "D Major"]
    DMaj,
    #[name = "Eb Major"]
    EbMaj,
    #[name = "E Major"]
    EMaj,
    #[name = "F Major"]
    FMaj,
    #[name = "F# Major"]
    FsMaj,
    #[name = "G Major"]
    GMaj,
    #[name = "Ab Major"]
    AbMaj,
    #[name = "A Major"]
    AMaj,
    #[name = "Bb Major"]
    BbMaj,
    #[name = "B Major"]
    BMaj,
    #[name = "C Minor"]
    CMin,
    #[name = "C# Minor"]
    CsMin,
    #[name = "D Minor"]
    DMin,
    #[name = "Eb Minor"]
    EbMin,
    #[name = "E Minor"]
    EMin,
    #[name = "F Minor"]
    FMin,
    #[name = "F# Minor"]
    FsMin,
    #[name = "G Minor"]
    GMin,
    #[name = "G# Minor"]
    GsMin,
    #[name = "A Minor"]
    AMin,
    #[name = "Bb Minor"]
    BbMin,
    #[name = "B Minor"]
    BMin,
    Chromatic,
}

impl KeyScale {
    /// The key for a root and scale.
    pub fn of(root: u8, minor: bool) -> Self {
        Self::from_index(minor as usize * 12 + root as usize % 12)
    }

    /// Root (pitch class) and scale.
    pub fn parts(self) -> (u8, BusScale) {
        let i = self.to_index();
        match i {
            0..=11 => (i as u8, BusScale::Major),
            12..=23 => ((i - 12) as u8, BusScale::Minor),
            _ => (0, BusScale::Chromatic),
        }
    }

    pub fn name(self) -> &'static str {
        Self::variants()[self.to_index()]
    }
}

/// Where the key shown (and sent) comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum Mode {
    /// Analyzes the incoming audio while the transport plays.
    #[default]
    Listen,
    /// Analyzes an audio file.
    File,
    /// The key chosen from the list (the Key / Scale parameter).
    Manual,
}

/// A detection result.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Detected {
    pub root: u8,
    pub minor: bool,
    /// A4 (Hz).
    pub a4: f32,
    /// Tempo (BPM), once found.
    pub bpm: Option<f32>,
    /// How well the key fits (0..1) and how far it's ahead of its relative key.
    pub fit: f32,
    pub relative_margin: f32,
    /// The pitch-class profile heard (C first, largest 1).
    pub chroma: [f32; 12],
}

impl Detected {
    pub fn from_song(k: &craft_tune::songkey::SongKey, bpm: Option<f32>) -> Self {
        Self { root: k.root, minor: k.minor, a4: k.a4, bpm, fit: k.fit, relative_margin: k.relative_margin, chroma: k.chroma }
    }

    pub fn detune_cents(&self) -> f32 {
        1200.0 * (self.a4 / 440.0).log2()
    }
}

/// What the instance has detected and how it's showing it, saved with the project.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Session {
    pub mode: Mode,
    /// The last Listen and File results.
    pub listen: Option<Detected>,
    pub file: Option<Detected>,
    /// The analyzed file's name.
    pub file_name: Option<String>,
    /// The relative key is shown instead of the detected one (Relative Key Swap).
    pub swapped: bool,
    /// The tempo is shown halved (-1) or doubled (+1).
    pub tempo_scale: i8,
}

impl Session {
    /// The detection for the current mode (None in Manual mode).
    pub fn detected(&self) -> Option<Detected> {
        match self.mode {
            Mode::Listen => self.listen,
            Mode::File => self.file,
            Mode::Manual => None,
        }
    }

    /// The key and scale shown, and sent.
    pub fn key(&self, manual: KeyScale) -> Option<KeyScale> {
        match self.mode {
            Mode::Manual => Some(manual),
            _ => self.detected().map(|d| {
                let (root, minor) = if self.swapped { craft_tune::songkey::relative(d.root, d.minor) } else { (d.root, d.minor) };
                KeyScale::of(root, minor)
            }),
        }
    }

    /// The tempo shown (BPM).
    pub fn bpm(&self) -> Option<f32> {
        let bpm = self.detected()?.bpm?;
        Some(match self.tempo_scale {
            -1 => bpm / 2.0,
            1 => bpm * 2.0,
            _ => bpm,
        })
    }

    /// What Send to Tuners sends.
    pub fn message(&self, manual: KeyScale, include_tuning: bool) -> Option<KeyMessage> {
        let (root, scale) = self.key(manual)?.parts();
        let a4 = if include_tuning { self.detected().map(|d| d.a4) } else { None };
        Some(KeyMessage { root, scale, a4 })
    }
}

#[derive(Params)]
pub struct KeySenseParams {
    /// The Manual mode's key; choosing or automating it switches to Manual mode.
    #[id = "key"]
    pub key: EnumParam<KeyScale>,
    /// Send to Tuners, as a parameter so sends can be automated: every rise sends.
    #[id = "send"]
    pub send: BoolParam,
    /// Sends include the detected reference tuning.
    #[id = "tuning"]
    pub tuning: BoolParam,
    /// Stops the analysis (the audio always passes unchanged).
    #[id = "bypass"]
    pub bypass: BoolParam,

    #[persist = "session"]
    pub session: Arc<RwLock<Session>>,

    /// The editor window's size in this instance, saved with the project.
    #[persist = "editor-size"]
    pub window: craft_gui::window::Remembered,
}

impl Default for KeySenseParams {
    fn default() -> Self {
        Self {
            key: EnumParam::new("Key / Scale", KeyScale::Chromatic),
            send: BoolParam::new("Send to Tuners", false),
            tuning: BoolParam::new("Include Tuning", false),
            bypass: BoolParam::new("Bypass", false).make_bypass(),
            session: Arc::new(RwLock::new(Session::default())),
            window: Default::default(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_map_to_roots_and_scales() {
        assert_eq!(KeyScale::of(9, true).name(), "A Minor");
        assert_eq!(KeyScale::of(1, false).name(), "Db Major");
        assert_eq!(KeyScale::of(9, true).parts(), (9, BusScale::Minor));
        assert_eq!(KeyScale::Chromatic.parts().1, BusScale::Chromatic);
        assert_eq!(KeyScale::Chromatic.to_index(), 24);
    }

    #[test]
    fn the_session_shows_the_mode_s_key_swapped_or_not() {
        let d = Detected { root: 0, minor: false, a4: 442.0, bpm: Some(120.0), fit: 0.9, relative_margin: 0.1, chroma: [0.0; 12] };
        let mut s = Session { listen: Some(d), ..Default::default() };
        assert_eq!(s.key(KeyScale::Chromatic), Some(KeyScale::CMaj));
        s.swapped = true;
        assert_eq!(s.key(KeyScale::Chromatic), Some(KeyScale::AMin));
        s.tempo_scale = -1;
        assert_eq!(s.bpm(), Some(60.0));
        let m = s.message(KeyScale::Chromatic, true).unwrap();
        assert_eq!((m.root, m.scale, m.a4), (9, BusScale::Minor, Some(442.0)));
        s.mode = Mode::File;
        assert_eq!(s.key(KeyScale::Chromatic), None);
        s.mode = Mode::Manual;
        assert_eq!(s.message(KeyScale::EMin, true), Some(KeyMessage { root: 4, scale: BusScale::Minor, a4: None }));
    }
}
