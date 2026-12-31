//! Settings shared by every Smoother in the host, kept in
//! `Documents/birchsound/Smoother/Settings.json`. The audio thread reads them without locks.

use serde::{Deserialize, Serialize};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::LazyLock;

#[derive(Debug, Serialize, Deserialize)]
#[serde(default)]
struct Stored {
    tooltips: bool,
    ultra_on_render: bool,
    low_latency_everywhere: bool,
    listen_on_drag: bool,
    listen_delta: bool,
    frequency_at_cursor: bool,
}

impl Default for Stored {
    fn default() -> Self {
        Self { tooltips: true, ultra_on_render: false, low_latency_everywhere: false, listen_on_drag: false, listen_delta: true, frequency_at_cursor: false }
    }
}

pub struct Global {
    pub tooltips: AtomicBool,
    pub ultra_on_render: AtomicBool,
    pub low_latency_everywhere: AtomicBool,
    pub listen_on_drag: AtomicBool,
    pub listen_delta: AtomicBool,
    pub frequency_at_cursor: AtomicBool,
}

pub static GLOBAL: LazyLock<Global> = LazyLock::new(|| {
    let s: Stored = file().and_then(|f| std::fs::read_to_string(f).ok()).and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default();
    let b = AtomicBool::new;
    Global {
        tooltips: b(s.tooltips),
        ultra_on_render: b(s.ultra_on_render),
        low_latency_everywhere: b(s.low_latency_everywhere),
        listen_on_drag: b(s.listen_on_drag),
        listen_delta: b(s.listen_delta),
        frequency_at_cursor: b(s.frequency_at_cursor),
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
            ultra_on_render: on(&self.ultra_on_render),
            low_latency_everywhere: on(&self.low_latency_everywhere),
            listen_on_drag: on(&self.listen_on_drag),
            listen_delta: on(&self.listen_delta),
            frequency_at_cursor: on(&self.frequency_at_cursor),
        };
        if let (Some(f), Ok(text)) = (file(), serde_json::to_string_pretty(&s)) {
            if let Some(dir) = f.parent() {
                let _ = std::fs::create_dir_all(dir);
            }
            let _ = std::fs::write(f, text);
        }
    }
}
