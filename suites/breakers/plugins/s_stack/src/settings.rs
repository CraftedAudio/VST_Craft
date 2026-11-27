//! User settings (the settings menu), shared by every session: stored in
//! `Documents/Breakers Audio/S-Stack/settings.json`.

use crate::model::Denoise;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

/// Timeline commands that have a keyboard shortcut.
#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug, Hash)]
pub enum Action {
    Ignore,
    Bypass,
    Marker,
    ZoomIn,
    ZoomOut,
    Split,
    Capture,
}

impl Action {
    pub const ALL: [Action; 7] = [Action::Ignore, Action::Bypass, Action::Marker, Action::ZoomIn, Action::ZoomOut, Action::Split, Action::Capture];

    pub fn label(self) -> &'static str {
        match self {
            Action::Ignore => "Ignore selection (REF tracks)",
            Action::Bypass => "Bypass selection (sync tracks)",
            Action::Marker => "Insert sync marker (sync tracks)",
            Action::ZoomIn => "Zoom in",
            Action::ZoomOut => "Zoom out",
            Action::Split => "Split region at the cursor",
            Action::Capture => "Capture on/off (selected track)",
        }
    }

    fn default_key(self) -> &'static str {
        match self {
            Action::Ignore => "I",
            Action::Bypass => "B",
            Action::Marker => "M",
            Action::ZoomIn => "T",
            Action::ZoomOut => "R",
            Action::Split => "E",
            Action::Capture => "C",
        }
    }
}

/// A key with modifiers. `key` is an egui key name.
#[derive(Serialize, Deserialize, Clone, PartialEq, Eq, Debug)]
pub struct Shortcut {
    pub key: String,
    #[serde(default)]
    pub ctrl: bool,
    #[serde(default)]
    pub shift: bool,
    #[serde(default)]
    pub alt: bool,
}

impl Shortcut {
    pub fn plain(key: &str) -> Self {
        Self { key: key.to_owned(), ctrl: false, shift: false, alt: false }
    }

    pub fn text(&self) -> String {
        let mut s = String::new();
        if self.ctrl {
            s.push_str("Ctrl+");
        }
        if self.alt {
            s.push_str("Alt+");
        }
        if self.shift {
            s.push_str("Shift+");
        }
        s.push_str(&self.key);
        s
    }

    pub fn matches(&self, key: egui::Key, m: egui::Modifiers) -> bool {
        key.name() == self.key && m.command == self.ctrl && m.shift == self.shift && m.alt == self.alt
    }
}

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum PlayheadMode {
    /// The view turns a page when the playhead runs off its right edge.
    #[default]
    Page,
    /// The view stays put.
    NoScrolling,
}

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum StereoMode {
    /// (L + R) / 2
    #[default]
    Average,
    Left,
    Right,
}

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum SoloMode {
    #[default]
    Latch,
    Exclusive,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(default)]
pub struct Settings {
    pub playhead: PlayheadMode,
    /// DeNoise for new REF tracks.
    pub denoise: Denoise,
    pub stereo: StereoMode,
    pub solo: SoloMode,
    pub tooltips: bool,
    pub overlap_warning: bool,
    /// Error notices the user chose not to see again (by key).
    pub hidden_errors: Vec<String>,
    pub shortcuts: Vec<(Action, Shortcut)>,
    pub wizard_done: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            playhead: PlayheadMode::Page,
            denoise: Denoise::Auto,
            stereo: StereoMode::Average,
            solo: SoloMode::Latch,
            tooltips: true,
            overlap_warning: true,
            hidden_errors: Vec::new(),
            shortcuts: Action::ALL.iter().map(|a| (*a, Shortcut::plain(a.default_key()))).collect(),
            wizard_done: false,
        }
    }
}

impl Settings {
    pub fn path() -> Option<PathBuf> {
        crate::PLUGIN.dir().map(|d| d.join("settings.json"))
    }

    pub fn load() -> Self {
        let mut s: Settings = Self::path().and_then(|p| std::fs::read_to_string(p).ok()).and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default();
        // Actions added in later versions get their default keys
        for a in Action::ALL {
            if !s.shortcuts.iter().any(|(x, _)| *x == a) {
                s.shortcuts.push((a, Shortcut::plain(a.default_key())));
            }
        }
        s
    }

    pub fn save(&self) {
        if let Some(p) = Self::path() {
            if let Some(dir) = p.parent() {
                let _ = std::fs::create_dir_all(dir);
            }
            if let Ok(text) = serde_json::to_string_pretty(self) {
                let _ = std::fs::write(p, text);
            }
        }
    }

    pub fn shortcut(&self, a: Action) -> Option<&Shortcut> {
        self.shortcuts.iter().find(|(x, _)| *x == a).map(|(_, s)| s)
    }

    pub fn reset_shortcuts(&mut self) {
        self.shortcuts = Settings::default().shortcuts;
    }
}

/// Where captured audio lives (tests point `S_STACK_CAPTURES` elsewhere).
pub fn captures_dir() -> Option<PathBuf> {
    if let Some(dir) = std::env::var_os("S_STACK_CAPTURES") {
        return Some(PathBuf::from(dir));
    }
    crate::PLUGIN.dir().map(|d| d.join("Captures"))
}

pub fn presets_dir() -> Option<PathBuf> {
    crate::PLUGIN.dir().map(|d| d.join("Presets"))
}
