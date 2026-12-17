//! Presets: a channel's eight slots (sounds and curves), its pre-hit, and its triggering and
//! gate settings.
//! They don't carry what belongs to the track: its name, bleed sources, side chain, latency or
//! MIDI settings. User presets are JSON files in `Documents/Breakers Audio/G-DrumTrigger/Presets`
//! (sub-folders allowed), or anywhere with Save As; factory presets use the built-in drums.
//!
//! Session files (`.gdtsession`) hold every channel of the session, track settings and bleed
//! sources included (by channel name); loading one matches channels by name.
//!
//! Sample paths are saved three ways: as they are, relative to the preset file, and relative
//! to the library folder. Loading tries them in that order, so a preset kept next to its
//! samples (Collect Samples writes one) loads on another computer or drive.

use crate::model::{Channel, Slot, Source};
use serde::{Deserialize, Serialize};
use std::path::{Component, Path, PathBuf};

pub const SESSION_EXT: &str = "gdtsession";

/// One slot's paths, relative to the preset file and to the library (one per path of its
/// source; "" where there's no relative path, such as another drive).
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
#[serde(default)]
pub struct SlotPaths {
    pub near: Vec<String>,
    pub library: Vec<String>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct PresetFile {
    pub name: String,
    #[serde(default)]
    pub description: String,
    pub channel: Channel,
    #[serde(default)]
    pub paths: Vec<SlotPaths>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct SessionChannel {
    pub channel: Channel,
    #[serde(default)]
    pub paths: Vec<SlotPaths>,
    /// The bleed sources by channel name.
    #[serde(default)]
    pub bleed: Vec<String>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct SessionFile {
    pub format: String,
    pub channels: Vec<SessionChannel>,
}

const SESSION_FORMAT: &str = "G-DrumTrigger session 1";

/// Copies a preset's part of `src` into `dst`.
pub fn apply(dst: &mut Channel, src: &Channel) {
    dst.slots = src.slots.clone();
    dst.link = src.link;
    dst.prehit = src.prehit.clone();
    dst.detail = src.detail;
    dst.sensitivity = src.sensitivity;
    dst.retrigger_ms = src.retrigger_ms;
    dst.low_cut_hz = src.low_cut_hz;
    dst.high_cut_hz = src.high_cut_hz;
    dst.gate = src.gate;
    dst.gate_attack_ms = src.gate_attack_ms;
    dst.gate_hold_ms = src.gate_hold_ms;
    dst.gate_release_ms = src.gate_release_ms;
    dst.normalize();
}

/// Copies a session file's channel into `dst`: everything but its identity, place in the
/// list, bleed sources (mapped by name by the caller) and collect folder.
pub fn apply_session(dst: &mut Channel, src: &Channel) {
    let keep = (dst.uid, dst.order, dst.name.clone(), dst.bleed.clone(), dst.collect_dir.clone());
    *dst = src.clone();
    (dst.uid, dst.order, dst.name, dst.bleed, dst.collect_dir) = keep;
    dst.normalize();
}

// ---------------------------------------------------------------------------------------------
// Portable paths

/// `path` relative to the folder `base` ("../Kits/snare"), with forward slashes; None on
/// another drive.
pub fn relative(path: &Path, base: &Path) -> Option<String> {
    // Windows and macOS file names ignore case; Linux's don't
    let norm = |c: Component| {
        let s = c.as_os_str().to_string_lossy();
        if cfg!(any(windows, target_os = "macos")) { s.to_lowercase() } else { s.into_owned() }
    };
    let p: Vec<Component> = path.components().collect();
    let b: Vec<Component> = base.components().collect();
    // Same drive (or root) first
    if p.is_empty() || b.is_empty() || norm(p[0]) != norm(b[0]) || !path.is_absolute() {
        return None;
    }
    let common = p.iter().zip(&b).take_while(|(x, y)| norm(**x) == norm(**y)).count();
    let mut parts: Vec<String> = std::iter::repeat_n("..".to_owned(), b.len() - common).collect();
    parts.extend(p[common..].iter().map(|c| c.as_os_str().to_string_lossy().into_owned()));
    Some(parts.join("/"))
}

fn rel_all(paths: &[String], base: Option<&Path>) -> Vec<String> {
    paths.iter().map(|p| base.and_then(|b| relative(Path::new(p), b)).unwrap_or_default()).collect()
}

/// The relative paths of a channel's slots, then its pre-hit layers.
pub fn slot_paths(c: &Channel, near: Option<&Path>, library: Option<&Path>) -> Vec<SlotPaths> {
    (0..c.source_count())
        .map(|i| {
            let paths = c.source_at(i).paths();
            SlotPaths { near: rel_all(&paths, near), library: rel_all(&paths, library) }
        })
        .collect()
}

fn exists(p: &Path) -> bool {
    p.exists()
}

/// Points slots whose files aren't where they were saved to the copies found through the
/// relative paths. (Anything still missing is searched for by name when it loads.)
pub fn resolve(c: &mut Channel, paths: &[SlotPaths], near: Option<&Path>, library: Option<&Path>) {
    for (i, sp) in (0..c.source_count()).zip(paths) {
        let source = c.source_at_mut(i);
        let old = source.paths();
        if old.is_empty() {
            continue;
        }
        let mut changed = false;
        let new: Vec<String> = old
            .iter()
            .enumerate()
            .map(|(i, p)| {
                if exists(Path::new(p)) {
                    return p.clone();
                }
                let tries = [(near, sp.near.get(i)), (library, sp.library.get(i))];
                for (base, rel) in tries {
                    if let (Some(b), Some(r)) = (base, rel) {
                        if !r.is_empty() {
                            let cand = b.join(r);
                            if exists(&cand) {
                                changed = true;
                                return clean(&cand);
                            }
                        }
                    }
                }
                p.clone()
            })
            .collect();
        if changed {
            *source = source.with_paths(new);
        }
    }
}

/// A path without `..` parts, as text.
fn clean(p: &Path) -> String {
    let mut out = PathBuf::new();
    for c in p.components() {
        match c {
            Component::ParentDir => {
                out.pop();
            }
            Component::CurDir => {}
            other => out.push(other.as_os_str()),
        }
    }
    out.to_string_lossy().into_owned()
}

// ---------------------------------------------------------------------------------------------
// Files

/// What a preset stores of a channel (no identity or bleed).
fn preset_channel(channel: &Channel) -> Channel {
    let mut c = channel.clone();
    c.uid = 0;
    c.bleed.clear();
    c.collect_dir.clear();
    c
}

/// Reads a preset file, pointing its samples at what can be found.
pub fn load_file(path: &Path, library: Option<&Path>) -> Option<PresetFile> {
    let text = std::fs::read_to_string(path).ok()?;
    let mut p: PresetFile = serde_json::from_str(&text).ok()?;
    p.channel.normalize();
    resolve(&mut p.channel, &p.paths, path.parent(), library);
    Some(p)
}

/// Saves into the preset library.
pub fn save(name: &str, channel: &Channel, library: Option<&Path>) -> std::io::Result<PathBuf> {
    let dir = crate::session::presets_dir().ok_or_else(|| std::io::Error::other("No Documents folder"))?;
    std::fs::create_dir_all(&dir)?;
    let path = dir.join(format!("{}.json", crate::midifile::safe_name(name)));
    save_to(&path, name, channel, library)?;
    Ok(path)
}

/// Saves a preset file anywhere.
pub fn save_to(path: &Path, name: &str, channel: &Channel, library: Option<&Path>) -> std::io::Result<()> {
    save_described(path, name, "", channel, library)
}

/// Saves a preset file with a description.
pub fn save_described(path: &Path, name: &str, description: &str, channel: &Channel, library: Option<&Path>) -> std::io::Result<()> {
    let c = preset_channel(channel);
    let paths = slot_paths(&c, path.parent(), library);
    let file = PresetFile { name: name.to_owned(), description: description.to_owned(), channel: c, paths };
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    std::fs::write(path, serde_json::to_string_pretty(&file).map_err(std::io::Error::other)?)
}

/// Saves the session's channels (bleed sources by name).
pub fn save_session(path: &Path, channels: &[Channel], library: Option<&Path>) -> std::io::Result<()> {
    let near = path.parent();
    let name_of = |uid: u64| channels.iter().find(|c| c.uid == uid).map(|c| c.name.clone());
    let file = SessionFile {
        format: SESSION_FORMAT.into(),
        channels: channels
            .iter()
            .map(|c| {
                let bleed = c.bleed.iter().filter_map(|u| name_of(*u)).collect();
                let mut ch = c.clone();
                ch.uid = 0;
                ch.bleed.clear();
                ch.collect_dir.clear();
                SessionChannel { paths: slot_paths(&ch, near, library), channel: ch, bleed }
            })
            .collect(),
    };
    if let Some(dir) = near {
        std::fs::create_dir_all(dir)?;
    }
    std::fs::write(path, serde_json::to_string_pretty(&file).map_err(std::io::Error::other)?)
}

/// Reads a session file, pointing its samples at what can be found.
pub fn load_session(path: &Path, library: Option<&Path>) -> Option<Vec<SessionChannel>> {
    let text = std::fs::read_to_string(path).ok()?;
    let mut f: SessionFile = serde_json::from_str(&text).ok()?;
    for sc in f.channels.iter_mut() {
        sc.channel.normalize();
        resolve(&mut sc.channel, &sc.paths, path.parent(), library);
    }
    Some(f.channels)
}

/// Channel names compare ignoring case and spaces at the ends.
pub fn same_name(a: &str, b: &str) -> bool {
    a.trim().eq_ignore_ascii_case(b.trim())
}

fn slot(id: &str, volume_db: f32) -> Slot {
    Slot { source: Source::Builtin { id: id.into() }, volume_db, ..Default::default() }
}

/// (name, description, channel)
pub fn factory() -> Vec<(&'static str, &'static str, Channel)> {
    let base = |slots: Vec<Slot>, edit: &dyn Fn(&mut Channel)| {
        let mut c = Channel::default();
        for (i, s) in slots.into_iter().enumerate() {
            c.slots[i] = s;
        }
        edit(&mut c);
        c.normalize();
        c
    };
    vec![
        ("Kick - Punch", "A punchy kick replacing or doubling the original", base(vec![slot("kick-punch", 0.0)], &|c| {
            c.high_cut_hz = 2000.0;
        })),
        ("Kick - Round + Sub", "A rounder kick with a sub layer under it", base(vec![slot("kick-round", 0.0), slot("kick-sub", -6.0)], &|c| {
            c.high_cut_hz = 2000.0;
        })),
        ("Kick - Tight Click", "A short, clicky kick for busy double-kick parts", base(vec![slot("kick-tight", 0.0)], &|c| {
            c.high_cut_hz = 3000.0;
            c.retrigger_ms = 40.0;
            c.slots[0].release_s = 0.4;
        })),
        ("Snare - Crack", "A bright snare with a sharp stick", base(vec![slot("snare-crack", 0.0)], &|c| {
            c.low_cut_hz = 120.0;
        })),
        ("Snare - Fat + Clap", "A fat snare with a quiet clap layered on top", base(vec![slot("snare-fat", 0.0), slot("clap", -10.0)], &|c| {
            c.low_cut_hz = 120.0;
        })),
        ("Snare - Rimshot Accents", "Tight snare, with rimshots on the hardest hits only", base(vec![slot("snare-tight", 0.0), slot("rimshot", -2.0)], &|c| {
            c.low_cut_hz = 120.0;
            c.slots[0].range_hi = 109.0;
            c.slots[1].range_lo = 110.0;
        })),
        ("Snare - Ghost Notes", "High sensitivity and a narrower dynamic range for ghost notes", base(vec![slot("snare-tight", 0.0)], &|c| {
            c.low_cut_hz = 150.0;
            c.sensitivity = 88.0;
            c.detail = 0.04;
            c.slots[0].dynamics = 70.0;
        })),
        ("Tom - High", "High rack tom", base(vec![slot("tom-high", 0.0)], &|c| {
            c.retrigger_ms = 60.0;
        })),
        ("Tom - Mid", "Mid rack tom", base(vec![slot("tom-mid", 0.0)], &|c| {
            c.retrigger_ms = 60.0;
        })),
        ("Tom - Floor", "Floor tom", base(vec![slot("tom-floor", 0.0)], &|c| {
            c.retrigger_ms = 70.0;
        })),
        ("Gate - Tight", "No samples; the gate on, for cleaning up the original (turn Mix down)", base(vec![], &|c| {
            c.gate = true;
            c.gate_hold_ms = 40.0;
            c.gate_release_ms = 80.0;
        })),
        ("Gate - Natural", "No samples; a longer gate that keeps the drum's ring", base(vec![], &|c| {
            c.gate = true;
            c.gate_hold_ms = 150.0;
            c.gate_release_ms = 300.0;
        })),
    ]
}

/// User presets: (name, path), in folder order.
pub fn user() -> Vec<(String, PathBuf)> {
    let mut out = Vec::new();
    if let Some(dir) = crate::session::presets_dir() {
        collect(&dir, &dir, &mut out);
    }
    out.sort_by(|a, b| a.0.to_lowercase().cmp(&b.0.to_lowercase()));
    out
}

fn collect(root: &Path, dir: &Path, out: &mut Vec<(String, PathBuf)>) {
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    for e in rd.flatten() {
        let p = e.path();
        if p.is_dir() {
            collect(root, &p, out);
        } else if p.extension().is_some_and(|x| x.eq_ignore_ascii_case("json")) {
            let rel = p.strip_prefix(root).unwrap_or(&p).with_extension("");
            out.push((rel.to_string_lossy().replace('\\', " / "), p));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn factory_presets_are_valid() {
        for (name, _, c) in factory() {
            for s in &c.slots {
                if let Source::Builtin { id } = &s.source {
                    assert!(breakers_dsp::trigger::synth::Drum::from_id(id).is_some(), "{name}: {id}");
                }
            }
            let mut n = c.clone();
            n.normalize();
            assert_eq!(n, c, "{name} is normalized");
        }
    }

    #[test]
    fn apply_keeps_the_track_settings() {
        let mut dst = Channel { name: "Snare".into(), uid: 7, bleed: vec![3], sidechain: true, latency: 0, midi_out: true, ..Default::default() };
        let (_, _, src) = factory().into_iter().find(|p| p.0 == "Snare - Crack").unwrap();
        apply(&mut dst, &src);
        assert_eq!(dst.name, "Snare");
        assert_eq!(dst.bleed, vec![3]);
        assert!(dst.sidechain && dst.midi_out && dst.latency == 0);
        assert_eq!(dst.slots[0].source, Source::Builtin { id: "snare-crack".into() });
        assert_eq!(dst.low_cut_hz, 120.0);
    }

    #[test]
    #[cfg(windows)]
    fn relative_paths() {
        assert_eq!(relative(Path::new("D:/Proj/Song/Samples/Snare"), Path::new("D:/Proj/Song")).as_deref(), Some("Samples/Snare"));
        assert_eq!(relative(Path::new("D:/Kits/Snare"), Path::new("D:/Proj/Song")).as_deref(), Some("../../Kits/Snare"));
        assert_eq!(relative(Path::new("d:/kits/a.wav"), Path::new("D:/Kits")).as_deref(), Some("a.wav"));
        assert_eq!(relative(Path::new("E:/Kits/Snare"), Path::new("D:/Proj")), None);
    }

    #[test]
    #[cfg(unix)]
    fn relative_paths_unix() {
        assert_eq!(relative(Path::new("/proj/song/Samples/Snare"), Path::new("/proj/song")).as_deref(), Some("Samples/Snare"));
        assert_eq!(relative(Path::new("/kits/Snare"), Path::new("/proj/song")).as_deref(), Some("../../kits/Snare"));
        assert_eq!(relative(Path::new("song/a.wav"), Path::new("/proj")), None);
        #[cfg(target_os = "linux")]
        assert_eq!(relative(Path::new("/Kits/a.wav"), Path::new("/kits")).as_deref(), Some("../Kits/a.wav"));
    }

    #[test]
    fn a_moved_preset_finds_its_samples() {
        let root = std::env::temp_dir().join(format!("g_drumtrigger_preset_{}", crate::model::new_id()));
        let old = root.join("old");
        std::fs::create_dir_all(old.join("Samples/Snare")).unwrap();
        std::fs::write(old.join("Samples/one.wav"), b"x").unwrap();
        let mut c = Channel::default();
        c.slots[0].source = Source::Folder { path: old.join("Samples/Snare").to_string_lossy().into_owned() };
        c.slots[1].source = Source::Files { paths: vec![old.join("Samples/one.wav").to_string_lossy().into_owned()] };
        c.slots[2].source = Source::Builtin { id: "clap".into() };
        save_to(&old.join("Snare.json"), "Snare", &c, None).unwrap();
        // The whole folder moves
        let new = root.join("new");
        std::fs::rename(&old, &new).unwrap();
        let p = load_file(&new.join("Snare.json"), None).unwrap();
        assert_eq!(p.channel.slots[0].source, Source::Folder { path: new.join("Samples").join("Snare").to_string_lossy().into_owned() });
        assert_eq!(p.channel.slots[1].source, Source::Files { paths: vec![new.join("Samples").join("one.wav").to_string_lossy().into_owned()] });
        assert_eq!(p.channel.slots[2].source, Source::Builtin { id: "clap".into() });
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn sessions_keep_bleed_by_name() {
        let dir = std::env::temp_dir().join(format!("g_drumtrigger_session_{}", crate::model::new_id()));
        let kick = Channel { uid: 11, name: "Kick".into(), latency: 1, ..Default::default() };
        let snare = Channel { uid: 22, name: "Snare".into(), bleed: vec![11], midi_out: true, ..Default::default() };
        let path = dir.join(format!("Song.{SESSION_EXT}"));
        save_session(&path, &[kick, snare], None).unwrap();
        let chans = load_session(&path, None).unwrap();
        assert_eq!(chans.len(), 2);
        assert_eq!(chans[1].bleed, vec!["Kick".to_owned()]);
        let mut dst = Channel { uid: 5, name: "snare ".into(), order: 3, ..Default::default() };
        assert!(same_name(&dst.name, &chans[1].channel.name));
        apply_session(&mut dst, &chans[1].channel);
        assert!(dst.midi_out && dst.uid == 5 && dst.order == 3 && dst.name == "snare ");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
