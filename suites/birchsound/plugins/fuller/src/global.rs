//! Settings shared by every Fuller in the host, kept in
//! `Documents/birchsound/Fuller/Settings.json`. The audio thread reads them without locks.

use serde::{Deserialize, Serialize};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::LazyLock;

#[derive(Debug, Serialize, Deserialize)]
#[serde(default)]
struct Stored {
    tooltips: bool,
    high_on_render: bool,
    low_latency_everywhere: bool,
}

impl Default for Stored {
    fn default() -> Self {
        Self { tooltips: true, high_on_render: false, low_latency_everywhere: false }
    }
}

pub struct Global {
    pub tooltips: AtomicBool,
    pub high_on_render: AtomicBool,
    pub low_latency_everywhere: AtomicBool,
}

pub static GLOBAL: LazyLock<Global> = LazyLock::new(|| {
    let s: Stored = file().and_then(|f| std::fs::read_to_string(f).ok()).and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default();
    let b = AtomicBool::new;
    Global {
        tooltips: b(s.tooltips),
        high_on_render: b(s.high_on_render),
        low_latency_everywhere: b(s.low_latency_everywhere),
    }
});

fn file() -> Option<std::path::PathBuf> {
    crate::factory::PLUGIN.dir().map(|d| d.join("Settings.json"))
}

pub fn on(b: &AtomicBool) -> bool {
    b.load(Ordering::Relaxed)
}

impl Global {
    pub fn save(&self) {
        let s = Stored {
            tooltips: on(&self.tooltips),
            high_on_render: on(&self.high_on_render),
            low_latency_everywhere: on(&self.low_latency_everywhere),
        };
        if let (Some(f), Ok(text)) = (file(), serde_json::to_string_pretty(&s)) {
            if let Some(dir) = f.parent() {
                let _ = std::fs::create_dir_all(dir);
            }
            let _ = std::fs::write(f, text);
        }
    }
}
