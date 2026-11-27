//! Presets. A user preset stores the session layout: the global settings and, track by track in
//! view order, each track's role, group and settings with its regions, sync markers, bypassed
//! and ignored stretches (not the tracks' names or captured audio). Loading one applies it to
//! the tracks in their current order, so it suits a session laid out the same way.
//!
//! Factory presets are starting points for the sound: they set the global and sync tracks'
//! tightness, pitch and TimeWarp settings and leave everything else alone.

use crate::model::{Algorithm, Globals, PitchMode, Role, TrackState};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

pub const EXTENSION: &str = "sstack";

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct PresetFile {
    pub plugin: String,
    pub version: String,
    pub name: String,
    pub globals: Globals,
    pub tracks: Vec<TrackState>,
}

impl PresetFile {
    /// A preset of the session as it is. `tracks` in view order.
    pub fn capture(name: &str, globals: &Globals, tracks: &[TrackState]) -> Self {
        let tracks = tracks
            .iter()
            .map(|t| {
                let mut t = t.clone();
                t.uid = 0;
                t.name.clear();
                t.name_edited = false;
                t.capture_id.clear();
                t.capture_start = 0.0;
                t
            })
            .collect();
        Self { plugin: "S-Stack".into(), version: env!("CARGO_PKG_VERSION").into(), name: name.into(), globals: globals.clone(), tracks }
    }

    pub fn load(path: &Path) -> Result<Self, String> {
        let text = std::fs::read_to_string(path).map_err(|e| e.to_string())?;
        serde_json::from_str(&text).map_err(|e| format!("not an S-Stack preset ({e})"))
    }

    pub fn save(&self, path: &Path) -> Result<(), String> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        }
        let text = serde_json::to_string_pretty(self).map_err(|e| e.to_string())?;
        std::fs::write(path, text).map_err(|e| e.to_string())
    }

    /// Applies the preset to the session's tracks (in view order): each keeps its identity,
    /// name and capture.
    pub fn apply(&self, globals: &mut Globals, tracks: &mut [TrackState]) {
        let keep = (globals.list_open, globals.grid);
        *globals = self.globals.clone();
        (globals.list_open, globals.grid) = keep;
        globals.preset = self.name.clone();
        for (t, p) in tracks.iter_mut().zip(&self.tracks) {
            let (uid, name, edited, capture, id, start, order) = (t.uid, t.name.clone(), t.name_edited, t.capture, t.capture_id.clone(), t.capture_start, t.order);
            *t = p.clone();
            (t.uid, t.name, t.name_edited, t.capture, t.capture_id, t.capture_start, t.order) = (uid, name, edited, capture, id, start, order);
            t.normalize();
        }
    }
}

/// A factory preset: the global time and pitch tightness, and what sync tracks get.
pub struct Factory {
    pub name: &'static str,
    pub description: &'static str,
    pub time: f32,
    pub pitch: Option<f32>,
    pub warp: Algorithm,
    pub mode: PitchMode,
}

pub const FACTORY: &[Factory] = &[
    Factory { name: "Init", description: "Everything fully in sync, time and pitch", time: 100.0, pitch: Some(100.0), warp: Algorithm::A, mode: PitchMode::Absolute },
    Factory { name: "Tight Doubles", description: "Doubles locked to the lead in time and pitch", time: 100.0, pitch: Some(100.0), warp: Algorithm::A, mode: PitchMode::IgnoreVibrato },
    Factory { name: "Natural Doubles", description: "Doubles mostly in sync, with some of their own timing and pitch left", time: 75.0, pitch: Some(60.0), warp: Algorithm::A, mode: PitchMode::IgnoreVibrato },
    Factory { name: "Loose Doubles", description: "Only the worst timing fixed; pitch left alone", time: 50.0, pitch: None, warp: Algorithm::A, mode: PitchMode::Absolute },
    Factory { name: "Harmony Stack", description: "Harmonies on time with their own reference, tuned to it gently", time: 100.0, pitch: Some(70.0), warp: Algorithm::A, mode: PitchMode::IgnoreVibrato },
    Factory { name: "Backing Vocals", description: "Backing vocals tightened to the lead's rhythm, pitch untouched", time: 85.0, pitch: None, warp: Algorithm::A, mode: PitchMode::Absolute },
    Factory { name: "Breathy Voices", description: "TimeWarp B for airy and raspy takes", time: 100.0, pitch: Some(80.0), warp: Algorithm::B, mode: PitchMode::IgnoreVibrato },
    Factory { name: "Dialogue Replacement", description: "Re-recorded dialogue to the original's timing, pitch untouched", time: 100.0, pitch: None, warp: Algorithm::A, mode: PitchMode::Absolute },
];

impl Factory {
    pub fn apply(&self, globals: &mut Globals, tracks: &mut [TrackState]) {
        globals.time_on = true;
        globals.time = 100.0;
        globals.pitch_on = true;
        globals.pitch = 100.0;
        globals.preset = self.name.into();
        for t in tracks.iter_mut().filter(|t| t.role == Role::Sync) {
            t.time_on = true;
            t.time = self.time;
            t.pitch_on = self.pitch.is_some();
            t.pitch = self.pitch.unwrap_or(100.0);
            t.warp = self.warp;
            t.pitch_mode = self.mode;
        }
    }
}

/// User presets on disk: (name, path), sorted by name.
pub fn user_presets() -> Vec<(String, PathBuf)> {
    let Some(dir) = crate::settings::presets_dir() else { return Vec::new() };
    let mut v: Vec<(String, PathBuf)> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|x| x == EXTENSION))
        .filter_map(|p| Some((p.file_stem()?.to_str()?.to_owned(), p)))
        .collect();
    v.sort_by(|a, b| a.0.to_lowercase().cmp(&b.0.to_lowercase()));
    v
}

/// A file name for a preset name (characters Windows refuses are replaced).
pub fn file_for(name: &str) -> Option<PathBuf> {
    let clean: String = name.chars().map(|c| if "<>:\"/\\|?*".contains(c) || c.is_control() { '_' } else { c }).collect();
    let clean = clean.trim().trim_end_matches('.').to_owned();
    if clean.is_empty() {
        return None;
    }
    crate::settings::presets_dir().map(|d| d.join(format!("{clean}.{EXTENSION}")))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Span;

    #[test]
    fn a_preset_moves_settings_not_identity() {
        let mut src = vec![TrackState { role: Role::Ref, group: 1, ..Default::default() }, TrackState { time: 40.0, group: 1, ..Default::default() }];
        src[1].bypass.push(Span::new(1.0, 2.0));
        let p = PresetFile::capture("Mine", &Globals { time: 70.0, ..Default::default() }, &src);
        let mut g = Globals::default();
        let mut dst = vec![TrackState { uid: 5, name: "Lead".into(), capture_id: "abc".into(), ..Default::default() }, TrackState { uid: 6, ..Default::default() }];
        p.apply(&mut g, &mut dst);
        assert_eq!(g.time, 70.0);
        assert_eq!(g.preset, "Mine");
        assert_eq!((dst[0].uid, dst[0].name.as_str(), dst[0].capture_id.as_str()), (5, "Lead", "abc"));
        assert!(dst[0].is_ref());
        assert_eq!(dst[1].time, 40.0);
        assert_eq!(dst[1].bypass.len(), 1);
    }

    #[test]
    fn factory_presets_touch_sync_tracks_only() {
        let mut g = Globals::default();
        let mut t = vec![TrackState { role: Role::Ref, group: 1, time: 33.0, ..Default::default() }, TrackState::default()];
        FACTORY[3].apply(&mut g, &mut t);
        assert_eq!(t[0].time, 33.0);
        assert_eq!(t[1].time, 50.0);
        assert!(!t[1].pitch_on);
    }
}
