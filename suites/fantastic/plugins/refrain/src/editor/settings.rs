//! Global editor settings shared by all instances (such as a locked Mix: new instances pick up
//! the last choice). Stored next to the presets.

use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct GlobalSettings {
    pub lock_mix: bool,
}

fn path() -> Option<PathBuf> {
    craft_gui::presets::plugin_dir(crate::factory::PLUGIN).map(|d| d.join("settings.json"))
}

pub fn load() -> GlobalSettings {
    path()
        .and_then(|p| std::fs::read_to_string(p).ok())
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

pub fn save(settings: &GlobalSettings) {
    if let Some(p) = path() {
        if let Some(dir) = p.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        if let Ok(json) = serde_json::to_string_pretty(settings) {
            let _ = std::fs::write(p, json);
        }
    }
}
