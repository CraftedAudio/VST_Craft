//! Suite identity: who makes a plugin and where its files live.
//!
//! Every suite defines one [`Suite`] in its kit crate (for example `fantastic_kit::SUITE`), and
//! every plugin a [`PluginId`] naming its suite. Presets, settings and other files go to
//! `Documents/<Suite::folder>/<plugin>`, so suites never mix their files.

use std::path::PathBuf;

/// A plugin suite (brand).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Suite {
    /// Display name, e.g. "Breakers Audio".
    pub name: &'static str,
    /// The vendor string reported to hosts.
    pub vendor: &'static str,
    pub url: &'static str,
    pub email: &'static str,
    /// Folder under the user's Documents folder for presets and settings.
    pub folder: &'static str,
    /// Reverse-domain prefix for CLAP plugin IDs, e.g. "com.breakersaudio".
    pub clap_prefix: &'static str,
}

/// Identifies one plugin within a suite.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PluginId {
    pub suite: &'static Suite,
    /// The plugin's display name (also its folder name).
    pub name: &'static str,
}

impl PluginId {
    pub const fn new(suite: &'static Suite, name: &'static str) -> Self {
        Self { suite, name }
    }

    /// `Documents/<suite folder>/<plugin>`, the root for everything the plugin stores. Uses the
    /// real Documents folder, so relocated or synced Documents folders are respected.
    pub fn dir(&self) -> Option<PathBuf> {
        dirs::document_dir().map(|d| d.join(self.suite.folder).join(self.name))
    }
}
