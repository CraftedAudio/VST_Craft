//! The shape library: factory LFO shapes (the Shape choices) and sequencer patterns, and the
//! user's own shapes, saved in `Documents/Breakers Audio/B-Bender/Shapes.json`.

use crate::params::{DRAW_POINTS, STEPS};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

/// A factory sequencer pattern: its length and step values (semitones).
pub struct SeqPattern {
    pub name: &'static str,
    pub steps: usize,
    pub values: [i8; STEPS],
}

const fn pattern(name: &'static str, steps: usize, values: [i8; STEPS]) -> SeqPattern {
    SeqPattern { name, steps, values }
}

pub const FACTORY_SEQ: &[SeqPattern] = &[
    pattern("Octave Jump", 2, [0, 12, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]),
    pattern("Octave Drop", 2, [0, -12, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]),
    pattern("Fifths", 4, [0, 7, 12, 7, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]),
    pattern("Major Arp", 8, [0, 4, 7, 12, 16, 12, 7, 4, 0, 0, 0, 0, 0, 0, 0, 0]),
    pattern("Minor Arp", 8, [0, 3, 7, 12, 15, 12, 7, 3, 0, 0, 0, 0, 0, 0, 0, 0]),
    pattern("Trill", 2, [0, 2, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]),
    pattern("Staircase Up", 8, [0, 2, 4, 5, 7, 9, 11, 12, 0, 0, 0, 0, 0, 0, 0, 0]),
    pattern("Staircase Down", 8, [12, 11, 9, 7, 5, 4, 2, 0, 0, 0, 0, 0, 0, 0, 0, 0]),
    pattern("Robot Melody", 16, [0, 0, 7, 0, 3, 0, 10, 7, 0, 0, 5, 3, 0, -2, 0, 3]),
    pattern("Pentatonic", 16, [0, 3, 5, 7, 10, 12, 10, 7, 5, 3, 0, -2, -5, -2, 0, 0]),
    pattern("Stutter Down", 4, [0, -5, -7, -12, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]),
    pattern("Chromatic Climb", 12, [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 0, 0, 0, 0]),
];

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct UserLfo {
    pub name: String,
    pub points: Vec<f32>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct UserSeq {
    pub name: String,
    pub steps: usize,
    pub values: Vec<i32>,
}

/// The user's saved shapes.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct Library {
    #[serde(default)]
    pub lfo: Vec<UserLfo>,
    #[serde(default)]
    pub seq: Vec<UserSeq>,
}

impl Library {
    /// Where the library lives (`B_BENDER_SHAPES` overrides it, for tests).
    pub fn path() -> Option<PathBuf> {
        if let Some(p) = std::env::var_os("B_BENDER_SHAPES") {
            return Some(PathBuf::from(p));
        }
        craft_gui::presets::plugin_dir(crate::factory::PLUGIN).map(|d| d.join("Shapes.json"))
    }

    /// The saved library, or an empty one.
    pub fn load() -> Self {
        Self::path().and_then(|p| std::fs::read_to_string(p).ok()).and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default()
    }

    pub fn save(&self) -> Result<(), String> {
        let path = Self::path().ok_or("no Documents folder")?;
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        }
        let text = serde_json::to_string_pretty(self).map_err(|e| e.to_string())?;
        std::fs::write(path, text).map_err(|e| e.to_string())
    }

    pub fn add_lfo(&mut self, points: &[f32; DRAW_POINTS]) {
        let name = format!("User {}", self.lfo.len() + 1);
        self.lfo.push(UserLfo { name, points: points.to_vec() });
    }

    pub fn add_seq(&mut self, steps: usize, values: &[i32; STEPS]) {
        let name = format!("User {}", self.seq.len() + 1);
        self.seq.push(UserSeq { name, steps, values: values.to_vec() });
    }
}

impl UserLfo {
    pub fn points(&self) -> [f32; DRAW_POINTS] {
        std::array::from_fn(|k| self.points.get(k).copied().unwrap_or(0.0).clamp(-1.0, 1.0))
    }
}

impl UserSeq {
    pub fn values(&self) -> [i32; STEPS] {
        std::array::from_fn(|k| self.values.get(k).copied().unwrap_or(0).clamp(-24, 24))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn factory_patterns_fit_the_sequencer() {
        for p in FACTORY_SEQ {
            assert!((2..=STEPS).contains(&p.steps), "{}", p.name);
            assert!(p.values.iter().all(|v| (-24..=24).contains(v)), "{}", p.name);
        }
    }

    #[test]
    fn user_library_round_trips() {
        let dir = std::env::temp_dir().join(format!("b_bender_shapes_{}", std::process::id()));
        let path = dir.join("Shapes.json");
        std::env::set_var("B_BENDER_SHAPES", &path);
        let mut lib = Library::default();
        lib.add_lfo(&[0.5; DRAW_POINTS]);
        lib.add_seq(4, &[3; STEPS]);
        lib.save().unwrap();
        let back = Library::load();
        assert_eq!(back, lib);
        assert_eq!(back.seq[0].values()[0], 3);
        std::env::remove_var("B_BENDER_SHAPES");
        let _ = std::fs::remove_dir_all(dir);
    }
}
