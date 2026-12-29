//! Plugin presets stored as JSON files in the user's Documents folder.
//!
//! Presets contain parameter values only (not GUI settings), keyed by stable parameter ID.
//! They are applied by setting parameters through the host, like regular edits, rather than
//! through a full state load. That never blocks the GUI thread (a state load waits for the audio
//! thread, which some hosts stop calling while the plugin is bypassed), keeps the changes
//! undoable in the host, and lets parameter smoothing avoid clicks.

use crate::suite::PluginId;
use crate::theme::{self, with_alpha};
use egui::{pos2, Align2, Rect, RichText, Ui};
use nice_plug::context::gui::GuiContext;
use nice_plug::prelude::*;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// Plugin state kept outside the parameters (such as a modulation patch) that presets, undo and
/// A/B carry along with the parameter values.
pub trait ExtraState: Send + Sync {
    fn capture(&self) -> serde_json::Value;
    /// `None` restores the defaults (a preset saved without extra state).
    fn restore(&self, value: Option<&serde_json::Value>);
    /// Changes whenever the state changes, so it's only captured when needed.
    fn version(&self) -> u64;
}

/// The extra state of a factory preset, by preset name.
pub type FactoryState = fn(&str) -> Option<serde_json::Value>;

pub const EXTENSION: &str = "fppreset";
/// The file format ID, shared by every suite (kept from the first suite for compatibility).
const FORMAT: &str = "FantasticPlugins preset";
const FORMAT_VERSION: u32 = 1;
pub const FACTORY_FOLDER: &str = "Factory";
pub const DEFAULT_NAME: &str = "Default Setting";

/// `Documents/<suite folder>/<plugin>`, the root for everything a plugin stores.
pub fn plugin_dir(plugin: PluginId) -> Option<PathBuf> {
    plugin.dir().or_else(|| dirs::home_dir().map(|h| h.join("Documents").join(plugin.suite.folder).join(plugin.name)))
}

pub fn presets_dir(plugin: PluginId) -> Option<PathBuf> {
    plugin_dir(plugin).map(|d| d.join("Presets"))
}

/// One stored parameter value. Enums also store their variant name, which survives reordering.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StoredValue {
    pub value: f32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PresetFile {
    pub format: String,
    pub version: u32,
    pub plugin: String,
    #[serde(default)]
    pub plugin_version: String,
    pub name: String,
    #[serde(default)]
    pub author: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub tags: Vec<String>,
    /// Parameter ID to value. Parameters missing here load at their defaults.
    pub params: BTreeMap<String, StoredValue>,
    /// State outside the parameters, for plugins that have some (see [`ExtraState`]).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub state: Option<serde_json::Value>,
}

impl PresetFile {
    pub fn new(plugin: &str, plugin_version: &str, name: &str) -> Self {
        Self {
            format: FORMAT.into(),
            version: FORMAT_VERSION,
            plugin: plugin.into(),
            plugin_version: plugin_version.into(),
            name: name.into(),
            author: String::new(),
            description: String::new(),
            tags: Vec::new(),
            params: BTreeMap::new(),
            state: None,
        }
    }

    pub fn load(path: &Path) -> Result<Self, String> {
        let text = std::fs::read_to_string(path).map_err(|e| e.to_string())?;
        let p: PresetFile = serde_json::from_str(&text).map_err(|e| format!("Not a valid preset: {e}"))?;
        if p.format != FORMAT {
            return Err("Not a FantasticPlugins preset".into());
        }
        Ok(p)
    }

    pub fn save(&self, path: &Path) -> Result<(), String> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        let text = serde_json::to_string_pretty(self).map_err(|e| e.to_string())?;
        std::fs::write(path, text).map_err(|e| e.to_string())
    }
}

/// Captures the current parameter values.
/// Parameters in `exclude` (monitoring states such as bypass) are left out.
pub fn capture(
    params: &dyn Params,
    plugin: &str,
    plugin_version: &str,
    name: &str,
    exclude: &[&str],
) -> PresetFile {
    let mut preset = PresetFile::new(plugin, plugin_version, name);
    for (id, ptr, _) in params.param_map() {
        if exclude.contains(&id.as_str()) {
            continue;
        }
        // SAFETY: The pointers come from the plugin's own live `Params` object
        let stored = unsafe {
            let norm = ptr.unmodulated_normalized_value();
            StoredValue {
                value: ptr.unmodulated_plain_value(),
                text: matches!(ptr, ParamPtr::EnumParam(_))
                    .then(|| ptr.normalized_value_to_string(norm, false)),
            }
        };
        preset.params.insert(id, stored);
    }
    preset
}

/// The normalized value each parameter should get from a preset (defaults for missing ones).
/// Parameters in `exclude` keep their current values.
fn targets(params: &dyn Params, preset: &PresetFile, exclude: &[&str]) -> Vec<(ParamPtr, f32)> {
    params
        .param_map()
        .into_iter()
        .filter(|(id, _, _)| !exclude.contains(&id.as_str()))
        .map(|(id, ptr, _)| {
            // SAFETY: See `capture()`
            let norm = unsafe {
                match preset.params.get(&id) {
                    Some(v) => match (&v.text, ptr) {
                        (Some(text), ParamPtr::EnumParam(_)) => ptr
                            .string_to_normalized_value(text)
                            .unwrap_or_else(|| ptr.preview_normalized(v.value)),
                        _ => ptr.preview_normalized(v.value),
                    },
                    None => ptr.default_normalized_value(),
                }
            };
            (ptr, norm)
        })
        .collect()
}

/// Applies a preset through the host, as one gesture per changed parameter.
pub fn apply(gui: &GuiContext, params: &dyn Params, preset: &PresetFile, exclude: &[&str]) {
    for (ptr, norm) in targets(params, preset, exclude) {
        // SAFETY: See `capture()`
        unsafe {
            if (ptr.unmodulated_normalized_value() - norm).abs() > 1e-7 {
                gui.raw_begin_set_parameter(ptr);
                gui.raw_set_parameter_normalized(ptr, norm);
                gui.raw_end_set_parameter(ptr);
            }
        }
    }
}

/// Applies a preset directly, before the plugin is connected to a host. Only call this from
/// `Plugin::default()`: the host overrides it if it restores a saved state.
pub fn apply_at_startup(params: &dyn Params, preset: &PresetFile, exclude: &[&str]) {
    for (ptr, norm) in targets(params, preset, exclude) {
        // SAFETY: Nothing else accesses the parameters while the plugin is being constructed
        unsafe {
            ptr._internal_set_normalized_value(norm);
            ptr._internal_update_smoother(48_000.0, true);
        }
    }
}

/// Loads the user's "Default Setting" preset into freshly constructed parameters, if it exists.
pub fn load_default_at_startup(params: &dyn Params, plugin: PluginId, exclude: &[&str]) {
    let Some(dir) = presets_dir(plugin) else { return };
    if let Ok(preset) = PresetFile::load(&dir.join(format!("{DEFAULT_NAME}.{EXTENSION}"))) {
        apply_at_startup(params, &preset, exclude);
    }
}

/// [`load_default_at_startup`] for plugins with extra state.
pub fn load_default_at_startup_with(params: &dyn Params, plugin: PluginId, exclude: &[&str], extra: &dyn ExtraState) {
    let Some(dir) = presets_dir(plugin) else { return };
    if let Ok(preset) = PresetFile::load(&dir.join(format!("{DEFAULT_NAME}.{EXTENSION}"))) {
        apply_at_startup(params, &preset, exclude);
        extra.restore(preset.state.as_ref());
    }
}

/// A factory preset value: plain number, switch, or enum variant name.
#[derive(Debug, Clone, Copy)]
pub enum Val {
    F(f32),
    B(bool),
    E(&'static str),
}

/// A built-in preset, written to the Factory folder on first use.
pub struct FactoryPreset {
    pub folder: &'static str,
    pub name: &'static str,
    pub description: &'static str,
    pub values: &'static [(&'static str, Val)],
}

/// Checks that every factory preset refers to existing parameters and valid enum names.
/// Meant for each plugin's unit tests.
pub fn validate_factory(params: &dyn Params, factory: &[FactoryPreset]) -> Result<(), String> {
    let map: BTreeMap<String, ParamPtr> = params
        .param_map()
        .into_iter()
        .map(|(id, p, _)| (id, p))
        .collect();
    for f in factory {
        for (id, v) in f.values {
            let p = map
                .get(*id)
                .ok_or_else(|| format!("{}: unknown parameter '{id}'", f.name))?;
            let is_enum = matches!(p, ParamPtr::EnumParam(_));
            match v {
                // SAFETY: The pointer comes from the live `params` object
                Val::E(name) => {
                    if !is_enum || unsafe { p.string_to_normalized_value(name) }.is_none() {
                        return Err(format!("{}: '{name}' is not a value of '{id}'", f.name));
                    }
                }
                _ if is_enum => return Err(format!("{}: enum '{id}' needs a name", f.name)),
                Val::F(x) => {
                    // Values outside the parameter's range would be silently clamped
                    // SAFETY: The pointer comes from the live `params` object
                    let back = unsafe { p.preview_plain(p.preview_normalized(*x)) };
                    if (back - x).abs() > 1e-3 * x.abs().max(1.0) {
                        return Err(format!("{}: {x} is outside the range of '{id}' (becomes {back})", f.name));
                    }
                }
                _ => {}
            }
        }
    }
    Ok(())
}

/// Records which factory set was last installed, so new factory presets get added on update.
const FACTORY_MARKER: &str = ".factory-set";

/// Identifies a factory set by its folders and names (FNV-1a hash plus the count).
fn factory_signature(factory: &[FactoryPreset]) -> String {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for f in factory {
        for b in f.folder.bytes().chain([b'/']).chain(f.name.bytes()).chain([0]) {
            hash = (hash ^ b as u64).wrapping_mul(0x0100_0000_01b3);
        }
    }
    format!("{}-{hash:016x}", factory.len())
}

/// Identifies the contents of a factory set (descriptions, values and extra state), so a plugin
/// update that retunes its factory presets can rewrite the copies already on disk.
fn factory_content_signature(factory: &[FactoryPreset], state: Option<FactoryState>) -> String {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    let mut feed = |bytes: &[u8]| {
        for &b in bytes.iter().chain([&0u8]) {
            hash = (hash ^ b as u64).wrapping_mul(0x0100_0000_01b3);
        }
    };
    for f in factory {
        feed(f.folder.as_bytes());
        feed(f.name.as_bytes());
        feed(f.description.as_bytes());
        for (id, v) in f.values {
            feed(id.as_bytes());
            let text = match v {
                Val::F(x) => format!("{:08x}", x.to_bits()),
                Val::B(b) => b.to_string(),
                Val::E(name) => (*name).to_string(),
            };
            feed(text.as_bytes());
        }
        if let Some(extra) = state.and_then(|get| get(f.name)) {
            feed(extra.to_string().as_bytes());
        }
    }
    format!("{hash:016x}")
}

/// Which factory preset files [`write_factory`] writes.
#[derive(Clone, Copy, PartialEq)]
enum FactoryWrite {
    /// Only presets that have no file yet.
    Missing,
    /// Every preset, replacing existing files.
    All,
    /// Only presets whose file still exists (updates them without re-adding deleted ones).
    Existing,
}

/// Writes the factory presets. Existing files are only replaced when `overwrite` is set.
pub fn install_factory(plugin: PluginId, plugin_version: &str, factory: &[FactoryPreset], overwrite: bool) -> Result<usize, String> {
    install_factory_with(plugin, plugin_version, factory, overwrite, None)
}

/// [`install_factory`], with the extra state of each preset from `state`.
pub fn install_factory_with(
    plugin: PluginId,
    plugin_version: &str,
    factory: &[FactoryPreset],
    overwrite: bool,
    state: Option<FactoryState>,
) -> Result<usize, String> {
    write_factory(plugin, plugin_version, factory, if overwrite { FactoryWrite::All } else { FactoryWrite::Missing }, state)
}

fn write_factory(plugin: PluginId, plugin_version: &str, factory: &[FactoryPreset], mode: FactoryWrite, state: Option<FactoryState>) -> Result<usize, String> {
    let dir = presets_dir(plugin).ok_or("No Documents folder found")?.join(FACTORY_FOLDER);
    let mut written = 0;
    for f in factory {
        let path = dir.join(f.folder).join(format!("{}.{EXTENSION}", f.name));
        let skip = match mode {
            FactoryWrite::Missing => path.exists(),
            FactoryWrite::All => false,
            FactoryWrite::Existing => !path.exists(),
        };
        if skip {
            continue;
        }
        let mut p = PresetFile::new(plugin.name, plugin_version, f.name);
        p.author = plugin.suite.name.into();
        p.description = f.description.into();
        for (id, v) in f.values {
            let stored = match v {
                Val::F(x) => StoredValue { value: *x, text: None },
                Val::B(b) => StoredValue {
                    value: if *b { 1.0 } else { 0.0 },
                    text: None,
                },
                Val::E(name) => StoredValue {
                    value: 0.0,
                    text: Some((*name).into()),
                },
            };
            p.params.insert((*id).into(), stored);
        }
        p.state = state.and_then(|get| get(f.name));
        p.save(&path)?;
        written += 1;
    }
    Ok(written)
}

#[derive(Debug, Clone)]
pub struct PresetEntry {
    pub name: String,
    /// Folder relative to the presets root, `/`-separated ("" for the root).
    pub folder: String,
    pub path: PathBuf,
}

impl PresetEntry {
    pub fn is_factory(&self) -> bool {
        self.folder == FACTORY_FOLDER || self.folder.starts_with("Factory/")
    }
}

/// Lists all presets under `root`, sorted with the root first, then folders, then names.
pub fn scan(root: &Path) -> Vec<PresetEntry> {
    fn walk(dir: &Path, root: &Path, out: &mut Vec<PresetEntry>) {
        let Ok(rd) = std::fs::read_dir(dir) else { return };
        for e in rd.flatten() {
            let p = e.path();
            if p.is_dir() {
                walk(&p, root, out);
            } else if p.extension().is_some_and(|x| x == EXTENSION) {
                let folder = p
                    .parent()
                    .and_then(|d| d.strip_prefix(root).ok())
                    .map(|r| r.to_string_lossy().replace('\\', "/"))
                    .unwrap_or_default();
                let name = p.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
                out.push(PresetEntry { name, folder, path: p });
            }
        }
    }
    let mut out = Vec::new();
    walk(root, root, &mut out);
    out.sort_by(|a, b| {
        let fa = (a.is_factory(), a.folder.to_lowercase());
        let fb = (b.is_factory(), b.folder.to_lowercase());
        fa.cmp(&fb).then(a.name.to_lowercase().cmp(&b.name.to_lowercase()))
    });
    out
}

/// Whether a `/`-separated path starts in `folder` (ignoring case, like most file systems here).
fn in_folder(path: &str, folder: Option<&str>) -> bool {
    folder.is_some_and(|f| path.split('/').next().is_some_and(|first| first.eq_ignore_ascii_case(f)))
}

fn sanitize(s: &str) -> String {
    s.split('/')
        .map(|part| {
            part.chars()
                .map(|c| if c.is_alphanumeric() || " -_()&.,'".contains(c) { c } else { '_' })
                .collect::<String>()
                .trim()
                .to_string()
        })
        .filter(|p| !p.is_empty() && p != "." && p != "..")
        .collect::<Vec<_>>()
        .join("/")
}

pub fn open_folder(path: &Path) {
    let _ = std::fs::create_dir_all(path);
    #[cfg(target_os = "windows")]
    let cmd = "explorer";
    #[cfg(target_os = "macos")]
    let cmd = "open";
    #[cfg(all(unix, not(target_os = "macos")))]
    let cmd = "xdg-open";
    let _ = std::process::Command::new(cmd).arg(path).spawn();
}

/// What happened in the preset bar this frame.
#[derive(Default)]
pub struct PresetResponse {
    /// Screen area covered by the browser popup, if open.
    pub overlay: Option<Rect>,
    /// A preset was just applied (parameter values arrive over the next frames).
    pub loaded: bool,
}

/// The preset bar (previous / name / next) and its browser popup.
pub struct PresetBrowser {
    plugin: PluginId,
    plugin_version: &'static str,
    factory: &'static [FactoryPreset],
    exclude: &'static [&'static str],
    /// Extra parameters kept as they are while loading, when the plugin's lock is on.
    locked: Option<&'static [&'static str]>,
    /// A folder under the presets root that holds something else (see
    /// [`PresetBrowser::with_reserved_folder`]).
    reserved: Option<&'static str>,
    entries: Vec<PresetEntry>,
    current: Option<PresetEntry>,
    /// Normalized values right after loading, to show when the preset has been modified.
    loaded_values: Option<Vec<f32>>,
    pending_snapshot: u8,
    open: bool,
    search: String,
    save_name: String,
    confirm: Option<&'static str>,
    message: Option<String>,
    initialized: bool,
    extra: Option<Arc<dyn ExtraState>>,
    factory_state: Option<FactoryState>,
    /// The extra state's version right after loading.
    loaded_extra: Option<u64>,
    colors: PresetColors,
}

/// Text colors of the preset bar and browser; plugins with their own (or a light) theme set
/// them with [`PresetBrowser::set_colors`].
#[derive(Debug, Clone, Copy)]
pub struct PresetColors {
    pub text: egui::Color32,
    pub dim: egui::Color32,
    pub accent: egui::Color32,
}

impl Default for PresetColors {
    fn default() -> Self {
        Self { text: theme::TEXT, dim: theme::TEXT_DIM, accent: theme::ACCENT }
    }
}

impl PresetBrowser {
    /// Overrides the text colors (the default is the suite's standard dark theme).
    pub fn set_colors(&mut self, colors: PresetColors) {
        self.colors = colors;
    }

    /// Presets also store and restore `extra`; factory presets get theirs from `factory_state`.
    pub fn with_extra(mut self, extra: Arc<dyn ExtraState>, factory_state: Option<FactoryState>) -> Self {
        self.extra = Some(extra);
        self.factory_state = factory_state;
        self
    }

    /// Leaves a top-level folder out of the browser and refuses to save into it, for plugins that
    /// keep files there that aren't whole presets (such as the presets of a single module).
    pub fn with_reserved_folder(mut self, folder: &'static str) -> Self {
        self.reserved = Some(folder);
        self
    }

    fn extra_version(&self) -> Option<u64> {
        self.extra.as_ref().map(|x| x.version())
    }

    /// `exclude` lists parameter IDs that presets never store or change (e.g. bypass).
    pub fn new(
        plugin: PluginId,
        plugin_version: &'static str,
        factory: &'static [FactoryPreset],
        exclude: &'static [&'static str],
    ) -> Self {
        Self {
            plugin,
            plugin_version,
            factory,
            exclude,
            locked: None,
            reserved: None,
            entries: Vec::new(),
            current: None,
            loaded_values: None,
            pending_snapshot: 0,
            open: false,
            search: String::new(),
            save_name: String::new(),
            confirm: None,
            message: None,
            initialized: false,
            extra: None,
            factory_state: None,
            loaded_extra: None,
            colors: PresetColors::default(),
        }
    }

    /// While `ids` is set, loading presets leaves those parameters unchanged (e.g. a limiter's
    /// "Lock Output" option). Saving still stores them.
    pub fn set_locked(&mut self, ids: Option<&'static [&'static str]>) {
        self.locked = ids;
    }

    /// The preset loaded (or saved) last, if any.
    pub fn current(&self) -> Option<&PresetEntry> {
        self.current.as_ref()
    }

    fn load_exclusions(&self) -> Vec<&'static str> {
        self.exclude
            .iter()
            .chain(self.locked.unwrap_or(&[]))
            .copied()
            .collect()
    }

    fn root(&self) -> Option<PathBuf> {
        presets_dir(self.plugin)
    }

    fn refresh(&mut self) {
        self.entries = self.root().map(|r| scan(&r)).unwrap_or_default();
        self.entries.retain(|e| !in_folder(&e.folder, self.reserved));
    }

    fn values(params: &dyn Params) -> Vec<f32> {
        params
            .param_map()
            .into_iter()
            // SAFETY: See `capture()`
            .map(|(_, p, _)| unsafe { p.unmodulated_normalized_value() })
            .collect()
    }

    fn is_modified(&self, params: &dyn Params) -> bool {
        match &self.loaded_values {
            Some(v) => {
                Self::values(params)
                    .iter()
                    .zip(v)
                    .any(|(a, b)| (a - b).abs() > 1e-5)
                    || self.extra_version() != self.loaded_extra
            }
            None => false,
        }
    }

    fn load_entry(&mut self, gui: &GuiContext, params: &dyn Params, entry: PresetEntry) -> bool {
        match PresetFile::load(&entry.path) {
            Ok(p) => {
                apply(gui, params, &p, &self.load_exclusions());
                if let Some(x) = &self.extra {
                    x.restore(p.state.as_ref());
                }
                self.current = Some(entry);
                // Values arrive asynchronously; take the "unmodified" snapshot a few frames later
                self.loaded_values = None;
                self.pending_snapshot = 8;
                self.message = None;
                true
            }
            Err(e) => {
                self.message = Some(e);
                false
            }
        }
    }

    fn step(&mut self, gui: &GuiContext, params: &dyn Params, delta: isize) -> bool {
        if self.entries.is_empty() {
            return false;
        }
        let n = self.entries.len() as isize;
        let pos = self
            .current
            .as_ref()
            .and_then(|c| self.entries.iter().position(|e| e.path == c.path))
            .map_or(if delta > 0 { -1 } else { 0 }, |p| p as isize);
        let next = (pos + delta).rem_euclid(n) as usize;
        let entry = self.entries[next].clone();
        self.load_entry(gui, params, entry)
    }

    fn save_as(&mut self, params: &dyn Params, name: &str) {
        let clean = sanitize(name);
        if clean.is_empty() {
            self.message = Some("Enter a preset name (use Folder/Name for a category)".into());
            return;
        }
        if clean.split('/').next() == Some(FACTORY_FOLDER) {
            self.message = Some("The Factory folder is reserved; choose another folder".into());
            return;
        }
        if clean.contains('/') && in_folder(&clean, self.reserved) {
            self.message = Some("That folder is reserved; choose another folder".into());
            return;
        }
        let Some(root) = self.root() else { return };
        let path = root.join(format!("{clean}.{EXTENSION}"));
        let display = clean.rsplit('/').next().unwrap_or(&clean).to_string();
        let mut preset = capture(params, self.plugin.name, self.plugin_version, &display, self.exclude);
        preset.state = self.extra.as_ref().map(|x| x.capture());
        match preset.save(&path) {
            Ok(()) => {
                self.refresh();
                self.current = self.entries.iter().find(|e| e.path == path).cloned();
                self.loaded_values = Some(Self::values(params));
                self.loaded_extra = self.extra_version();
                self.message = Some(format!("Saved \"{display}\""));
                self.save_name.clear();
            }
            Err(e) => self.message = Some(format!("Save failed: {e}")),
        }
    }

    /// Draws the preset bar. Call from the plugin's top bar.
    pub fn ui(&mut self, ui: &mut Ui, gui: &GuiContext, params: &dyn Params) -> PresetResponse {
        let mut response = PresetResponse::default();
        if !self.initialized {
            self.initialized = true;
            // First run, or the plugin ships a different factory set: add the missing factory
            // presets (a set the user already has isn't re-added, so deleted presets stay
            // deleted until the set changes). When the factory presets' contents changed, the
            // files still there are rewritten (users can't save into the Factory folder, so
            // nothing of theirs is lost)
            if let Some(root) = self.root() {
                let marker = root.join(FACTORY_FOLDER).join(FACTORY_MARKER);
                let names = factory_signature(self.factory);
                let content = factory_content_signature(self.factory, self.factory_state);
                let installed = std::fs::read_to_string(&marker).unwrap_or_default();
                let mut lines = installed.lines().map(str::trim);
                let (old_names, old_content) = (lines.next().unwrap_or(""), lines.next().unwrap_or(""));
                let mut ok = true;
                if old_names != names {
                    ok &= write_factory(self.plugin, self.plugin_version, self.factory, FactoryWrite::Missing, self.factory_state).is_ok();
                }
                if old_content != content {
                    ok &= write_factory(self.plugin, self.plugin_version, self.factory, FactoryWrite::Existing, self.factory_state).is_ok();
                }
                if ok && (old_names != names || old_content != content) {
                    let _ = std::fs::write(&marker, format!("{names}
{content}
"));
                }
            }
            self.refresh();
            // Debug builds: name the factory preset a plugin loaded at startup (`FP_PRESET`,
            // for screenshots) in the preset bar
            if cfg!(debug_assertions) {
                if let Ok(name) = std::env::var("FP_PRESET") {
                    if let Some(entry) = self.entries.iter().find(|e| e.is_factory() && e.name == name) {
                        self.current = Some(entry.clone());
                        self.pending_snapshot = 8;
                    }
                }
            }
        }
        if self.pending_snapshot > 0 {
            self.pending_snapshot -= 1;
            if self.pending_snapshot == 0 {
                self.loaded_values = Some(Self::values(params));
                self.loaded_extra = self.extra_version();
            }
            ui.ctx().request_repaint();
        }

        if ui.small_button("<").on_hover_text("Previous preset").clicked() {
            response.loaded |= self.step(gui, params, -1);
        }
        let modified = self.is_modified(params);
        let name = self.current.as_ref().map_or("Presets", |c| c.name.as_str());
        let color = if self.current.is_none() || modified { self.colors.dim } else { self.colors.text };
        let label = if modified && self.current.is_some() { format!("{name} *") } else { name.to_string() };
        let button = ui
            .add_sized([170.0, 22.0], egui::Button::new(RichText::new(label).color(color)))
            .on_hover_text("Preset browser");
        if button.clicked() {
            self.open = !self.open;
            self.confirm = None;
            if self.open {
                self.refresh();
            }
        }
        if ui.small_button(">").on_hover_text("Next preset").clicked() {
            response.loaded |= self.step(gui, params, 1);
        }

        if self.open {
            let area = egui::Area::new(egui::Id::unique(("preset_browser", self.plugin.name)))
                .pivot(Align2::CENTER_TOP)
                .fixed_pos(pos2(button.rect.center().x, button.rect.bottom() + 4.0))
                .order(egui::Order::Foreground)
                .show(ui.ctx(), |ui| {
                    egui::Frame::popup(ui.style()).show(ui, |ui| {
                        ui.set_width(340.0);
                        response.loaded |= self.browser(ui, gui, params);
                    })
                });
            let rect = area.response.rect;
            response.overlay = Some(rect);
            // Close when clicking elsewhere
            let clicked_outside = ui.input(|i| i.pointer.any_pressed())
                && ui
                    .input(|i| i.pointer.interact_pos())
                    .is_some_and(|p| !rect.contains(p) && !button.rect.contains(p));
            if clicked_outside {
                self.open = false;
            }
        }
        response
    }

    fn browser(&mut self, ui: &mut Ui, gui: &GuiContext, params: &dyn Params) -> bool {
        let mut loaded = false;
        ui.horizontal(|ui| {
            ui.add(
                egui::TextEdit::singleline(&mut self.search)
                    .hint_text("Search presets")
                    .desired_width(240.0),
            );
            if ui.small_button("Refresh").clicked() {
                self.refresh();
            }
        });

        let query = self.search.to_lowercase();
        let visible: Vec<PresetEntry> = self
            .entries
            .iter()
            .filter(|e| {
                query.is_empty()
                    || e.name.to_lowercase().contains(&query)
                    || e.folder.to_lowercase().contains(&query)
            })
            .cloned()
            .collect();

        egui::ScrollArea::vertical().max_height(260.0).show(ui, |ui| {
            if visible.is_empty() {
                ui.label(RichText::new("No presets found").color(self.colors.dim));
            }
            let mut last_folder: Option<&str> = None;
            for e in &visible {
                if last_folder != Some(e.folder.as_str()) {
                    let title = if e.folder.is_empty() { "User" } else { e.folder.as_str() };
                    ui.label(RichText::new(title).size(10.0).color(self.colors.accent));
                    last_folder = Some(e.folder.as_str());
                }
                let selected = self.current.as_ref().is_some_and(|c| c.path == e.path);
                if ui.selectable_label(selected, format!("   {}", e.name)).clicked() {
                    loaded |= self.load_entry(gui, params, e.clone());
                }
            }
        });

        ui.separator();
        ui.horizontal(|ui| {
            ui.add(
                egui::TextEdit::singleline(&mut self.save_name)
                    .hint_text("Name (or Folder/Name)")
                    .desired_width(200.0),
            );
            if ui.button("Save As").clicked() {
                let name = self.save_name.clone();
                self.save_as(params, &name);
            }
        });

        let user_preset = self.current.as_ref().filter(|c| !c.is_factory()).cloned();
        ui.horizontal(|ui| {
            let save_label = if self.confirm == Some("save") { "Overwrite?" } else { "Save" };
            if ui
                .add_enabled(user_preset.is_some(), egui::Button::new(save_label))
                .on_hover_text("Overwrite the current preset")
                .on_disabled_hover_text("Factory presets can't be overwritten; use Save As")
                .clicked()
            {
                if self.confirm == Some("save") {
                    if let Some(c) = &user_preset {
                        let name = if c.folder.is_empty() { c.name.clone() } else { format!("{}/{}", c.folder, c.name) };
                        self.save_as(params, &name);
                    }
                    self.confirm = None;
                } else {
                    self.confirm = Some("save");
                }
            }
            let delete_label = if self.confirm == Some("delete") { "Really delete?" } else { "Delete" };
            if ui
                .add_enabled(user_preset.is_some(), egui::Button::new(delete_label))
                .clicked()
            {
                if self.confirm == Some("delete") {
                    if let Some(c) = &user_preset {
                        match std::fs::remove_file(&c.path) {
                            Ok(()) => {
                                self.message = Some(format!("Deleted \"{}\"", c.name));
                                self.current = None;
                                self.loaded_values = None;
                            }
                            Err(e) => self.message = Some(format!("Delete failed: {e}")),
                        }
                        self.refresh();
                    }
                    self.confirm = None;
                } else {
                    self.confirm = Some("delete");
                }
            }
            if ui.button("Init").on_hover_text("Reset every parameter to its default").clicked() {
                let empty = PresetFile::new(self.plugin.name, self.plugin_version, "Init");
                apply(gui, params, &empty, &self.load_exclusions());
                if let Some(x) = &self.extra {
                    x.restore(None);
                }
                self.current = None;
                self.loaded_values = None;
                loaded = true;
            }
        });

        ui.horizontal(|ui| {
            if ui
                .button("Save as Default")
                .on_hover_text("New instances start with the current settings")
                .clicked()
            {
                self.save_as(params, DEFAULT_NAME);
            }
            if ui.button("Open Folder").on_hover_text("Show the presets in the file manager").clicked() {
                if let Some(root) = self.root() {
                    open_folder(&root);
                }
            }
            if ui.button("Restore Factory").clicked() {
                self.message = Some(match install_factory_with(self.plugin, self.plugin_version, self.factory, true, self.factory_state) {
                    Ok(n) => format!("Restored {n} factory presets"),
                    Err(e) => format!("Restore failed: {e}"),
                });
                self.refresh();
            }
        });

        if let Some(root) = self.root() {
            ui.label(
                RichText::new(root.display().to_string())
                    .size(10.0)
                    .color(with_alpha(self.colors.dim, 0.8)),
            );
        }
        if let Some(msg) = &self.message {
            ui.label(RichText::new(msg).size(11.0).color(self.colors.accent));
        }
        loaded
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sanitize_keeps_folders_and_strips_bad_characters() {
        assert_eq!(sanitize("Vocals/My: Preset?"), "Vocals/My_ Preset_");
        assert_eq!(sanitize("../evil/../x"), "evil/x");
        assert_eq!(sanitize("  Spaces  "), "Spaces");
    }

    #[test]
    fn reserved_folder_covers_its_subfolders_only() {
        assert!(in_folder("Modules/Dynamics", Some("Modules")));
        assert!(in_folder("modules", Some("Modules")));
        assert!(!in_folder("Mine/Modules", Some("Modules")));
        assert!(!in_folder("Modules 2", Some("Modules")));
        assert!(!in_folder("", Some("Modules")));
        assert!(!in_folder("Modules", None));
    }

    #[test]
    fn preset_file_round_trips() {
        let dir = std::env::temp_dir().join(format!("fp_preset_test_{}", std::process::id()));
        let mut p = PresetFile::new("Test", "1.0", "Round Trip");
        p.params.insert("gain".into(), StoredValue { value: -3.5, text: None });
        p.params.insert("mode".into(), StoredValue { value: 2.0, text: Some("Warm".into()) });
        let path = dir.join("Sub").join("Round Trip.fppreset");
        p.save(&path).unwrap();
        let back = PresetFile::load(&path).unwrap();
        assert_eq!(back.name, "Round Trip");
        assert_eq!(back.params["gain"].value, -3.5);
        assert_eq!(back.params["mode"].text.as_deref(), Some("Warm"));
        let entries = scan(&dir);
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].folder, "Sub");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
