//! KeySense has no factory presets (it detects rather than sets a sound); this names the
//! plugin for its Documents folder and its saved default settings.

use craft_gui::suite::PluginId;

pub const PLUGIN: PluginId = PluginId::new(&aldebaran_kit::SUITE, "KeySense");

/// What "Save All Settings As Default" leaves out: everything but Include Tuning.
pub const NOT_IN_PRESETS: &[&str] = &["bypass", "key", "send"];

