//! Collect Samples: copies the samples the channels use into `<folder>/G-DrumTrigger Samples`,
//! one sub-folder per channel and sound, so they can be archived with the project:
//!
//! ```text
//! <folder>/G-DrumTrigger Samples/
//!     Snare/Snare Fat/...          a folder instrument, with its sub-folders
//!     Snare/Rim/rim1.wav ...       hand-picked one-shots
//!     Snare.json                   a preset of the channel, pointing at the copies
//!     G-DrumTrigger Session.gdtsession   (when every channel was collected)
//! ```
//!
//! Only WAV files the instruments read are copied. Files already there (the same size and
//! date, from an earlier collect) aren't copied again, and samples already inside the folder are
//! left where they are. Built-in drums can be saved as WAV files too (their six layers and
//! round robins at the session's rate). The editor then switches the slots to the copies,
//! unless asked not to.
//!
//! It runs on its own thread; the result is picked up by whichever window is open.

use crate::library;
use crate::model::{Channel, Source};
use breakers_dsp::trigger::synth::Drum;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

pub const ROOT: &str = "G-DrumTrigger Samples";
pub const SESSION_FILE: &str = "G-DrumTrigger Session";

pub struct Request {
    /// The folder picked (the samples go in its `G-DrumTrigger Samples` sub-folder).
    pub dest: PathBuf,
    /// The channels to collect.
    pub channels: Vec<Channel>,
    /// Write a session file of these channels too.
    pub session_file: bool,
    pub builtins: bool,
    pub switch: bool,
    pub sample_rate: f32,
    pub library: Option<PathBuf>,
}

pub struct Change {
    pub uid: u64,
    /// A slot, or `SLOTS + k` for pre-hit layer `k` (see `Channel::source_at`).
    pub slot: usize,
    pub old: Source,
    pub new: Source,
}

#[derive(Default)]
pub struct Outcome {
    pub root: PathBuf,
    pub dest: PathBuf,
    pub uids: Vec<u64>,
    pub switch: bool,
    /// Slots whose source has a copy (old to new).
    pub changes: Vec<Change>,
    pub copied: usize,
    /// Files that were there already.
    pub kept: usize,
    pub bytes: u64,
    pub errors: Vec<String>,
    pub cancelled: bool,
}

#[derive(Default)]
pub struct Progress {
    pub done: AtomicUsize,
    pub total: AtomicUsize,
    pub cancel: AtomicBool,
    pub finished: AtomicBool,
    pub result: Mutex<Option<Outcome>>,
}

/// Starts collecting on a thread.
pub fn start(req: Request) -> Arc<Progress> {
    let progress = Arc::new(Progress::default());
    let p = progress.clone();
    let spawned = std::thread::Builder::new().name("G-DrumTrigger collect".into()).spawn(move || {
        let out = run(req, &p);
        *crate::session::lock(&p.result) = Some(out);
        p.finished.store(true, Ordering::Release);
    });
    if let Err(e) = spawned {
        *crate::session::lock(&progress.result) = Some(Outcome { errors: vec![format!("Couldn't start: {e}")], ..Default::default() });
        progress.finished.store(true, Ordering::Release);
    }
    progress
}

/// Where the samples go for a picked folder.
pub fn root_for(dest: &Path) -> PathBuf {
    if dest.file_name().is_some_and(|n| n.to_string_lossy().eq_ignore_ascii_case(ROOT)) {
        dest.to_path_buf()
    } else {
        dest.join(ROOT)
    }
}

fn key(p: &Path) -> String {
    p.to_string_lossy().replace('/', "\\").trim_end_matches('\\').to_lowercase()
}

/// Whether `p` is inside `root`.
fn under(p: &Path, root: &Path) -> bool {
    let (p, r) = (key(p), key(root));
    p.starts_with(&r) && p[r.len()..].starts_with('\\')
}

enum Work {
    Copy(PathBuf, PathBuf),
    Render(Drum, PathBuf),
}

struct Plan {
    work: Vec<Work>,
    changes: Vec<Change>,
    errors: Vec<String>,
    /// Folders given out in this run (lowercase).
    taken: Vec<String>,
    /// Sources already planned: old to new.
    done: Vec<(Source, Source)>,
}

impl Plan {
    /// A free folder `base`, `base (2)`... : one not given out in this run whose existing
    /// files (an earlier collect) don't clash with `files` (relative path, size).
    fn folder(&mut self, base: &Path, files: &[(PathBuf, Option<u64>)]) -> PathBuf {
        for n in 1.. {
            let dir = if n == 1 { base.to_path_buf() } else { PathBuf::from(format!("{} ({n})", base.display())) };
            if self.taken.contains(&key(&dir)) {
                continue;
            }
            let clash = files.iter().any(|(rel, len)| {
                let t = dir.join(rel);
                match (std::fs::metadata(&t), len) {
                    (Ok(m), Some(len)) => m.len() != *len,
                    (Ok(_), None) => false,
                    (Err(_), _) => false,
                }
            });
            if !clash {
                self.taken.push(key(&dir));
                return dir;
            }
        }
        unreachable!()
    }
}

fn len(p: &Path) -> Option<u64> {
    std::fs::metadata(p).ok().map(|m| m.len())
}

fn plan(req: &Request, root: &Path) -> Plan {
    let mut plan = Plan { work: Vec::new(), changes: Vec::new(), errors: Vec::new(), taken: Vec::new(), done: Vec::new() };
    for c in &req.channels {
        let track = root.join(crate::midifile::safe_name(&c.name));
        for i in 0..c.source_count() {
            let old = c.source_at(i);
            if old.is_empty() || (matches!(old, Source::Builtin { .. }) && !req.builtins) {
                continue;
            }
            if let Some((_, new)) = plan.done.iter().find(|(o, _)| o == old) {
                let new = new.clone();
                if new != *old {
                    plan.changes.push(Change { uid: c.uid, slot: i, old: old.clone(), new });
                }
                continue;
            }
            let where_ = || format!("{} {}", c.name, Channel::place_name(i));
            let new = match old {
                Source::Empty => continue,
                Source::Builtin { id } => {
                    let Some(drum) = Drum::from_id(id) else { continue };
                    let dir = plan.folder(&track.join(crate::midifile::safe_name(drum.name())), &[]);
                    plan.work.push(Work::Render(drum, dir.clone()));
                    Source::Folder { path: dir.to_string_lossy().into_owned() }
                }
                Source::Folder { path } => {
                    let src = PathBuf::from(path);
                    if under(&src, root) {
                        plan.done.push((old.clone(), old.clone()));
                        continue;
                    }
                    if !src.is_dir() {
                        plan.errors.push(format!("Missing: {} ({})", crate::model::file_stem(path), where_()));
                        continue;
                    }
                    let files = library::wav_files(&src);
                    if files.is_empty() {
                        plan.errors.push(format!("No WAV files in {} ({})", src.display(), where_()));
                        continue;
                    }
                    let rel: Vec<(PathBuf, Option<u64>)> = files.iter().map(|f| (f.strip_prefix(&src).unwrap_or(f).to_path_buf(), len(f))).collect();
                    let name = src.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| "Samples".into());
                    let dir = plan.folder(&track.join(crate::midifile::safe_name(&name)), &rel);
                    for (f, (r, _)) in files.iter().zip(&rel) {
                        plan.work.push(Work::Copy(f.clone(), dir.join(r)));
                    }
                    Source::Folder { path: dir.to_string_lossy().into_owned() }
                }
                Source::Files { paths } => {
                    let srcs: Vec<PathBuf> = paths.iter().map(PathBuf::from).collect();
                    if srcs.iter().all(|p| under(p, root)) {
                        plan.done.push((old.clone(), old.clone()));
                        continue;
                    }
                    if let Some(m) = srcs.iter().find(|p| !p.is_file()) {
                        plan.errors.push(format!("Missing: {} ({})", m.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(), where_()));
                        continue;
                    }
                    // File names made unique within the folder
                    let mut names: Vec<String> = Vec::new();
                    let rel: Vec<(PathBuf, Option<u64>)> = srcs
                        .iter()
                        .map(|p| {
                            let stem = p.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| "hit".into());
                            let ext = p.extension().map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| "wav".into());
                            let mut name = format!("{stem}.{ext}");
                            let mut n = 2;
                            while names.contains(&name.to_lowercase()) {
                                name = format!("{stem} ({n}).{ext}");
                                n += 1;
                            }
                            names.push(name.to_lowercase());
                            (PathBuf::from(name), len(p))
                        })
                        .collect();
                    let first = srcs[0].file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| "One-shots".into());
                    let dir = plan.folder(&track.join(crate::midifile::safe_name(&first)), &rel);
                    let mut new_paths = Vec::new();
                    for (src, (r, _)) in srcs.iter().zip(&rel) {
                        let to = dir.join(r);
                        new_paths.push(to.to_string_lossy().into_owned());
                        plan.work.push(Work::Copy(src.clone(), to));
                    }
                    Source::Files { paths: new_paths }
                }
            };
            plan.done.push((old.clone(), new.clone()));
            plan.changes.push(Change { uid: c.uid, slot: i, old: old.clone(), new });
        }
    }
    plan
}

/// Whether `to` already holds `from` (an earlier collect).
/// Copies `from` to `to` with the same modified date, so `same_file` knows it next time. Windows
/// and macOS keep the date on copy; Linux gives the copy the current time.
fn copy_keeping_date(from: &Path, to: &Path) -> std::io::Result<u64> {
    let n = std::fs::copy(from, to)?;
    let modified = std::fs::metadata(from)?.modified()?;
    std::fs::File::options().write(true).open(to)?.set_modified(modified)?;
    Ok(n)
}

fn same_file(from: &Path, to: &Path) -> bool {
    match (std::fs::metadata(from), std::fs::metadata(to)) {
        (Ok(a), Ok(b)) => a.len() == b.len() && a.modified().ok() == b.modified().ok(),
        _ => false,
    }
}

fn render(drum: Drum, dir: &Path, sample_rate: f32) -> Result<(usize, u64), String> {
    std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    let inst = library::load_builtin(drum, sample_rate);
    let name = crate::midifile::safe_name(drum.name());
    let (mut files, mut bytes) = (0, 0u64);
    for (l, layer) in inst.articulations[0].layers.iter().enumerate() {
        for (r, s) in layer.takes.iter().enumerate() {
            let path = dir.join(format!("{name} V{:02} RR{}.wav", l + 1, r + 1));
            let ch = if s.right.is_some() { 2 } else { 1 };
            let spec = hound::WavSpec { channels: ch, sample_rate: sample_rate.round() as u32, bits_per_sample: 32, sample_format: hound::SampleFormat::Float };
            let write = || -> Result<(), hound::Error> {
                let mut w = hound::WavWriter::create(&path, spec)?;
                for i in 0..s.len() {
                    let (a, b) = s.frame(i);
                    w.write_sample(a)?;
                    if ch == 2 {
                        w.write_sample(b)?;
                    }
                }
                w.finalize()
            };
            write().map_err(|e| format!("{}: {e}", path.display()))?;
            files += 1;
            bytes += len(&path).unwrap_or(0);
        }
    }
    Ok((files, bytes))
}

pub fn run(req: Request, progress: &Progress) -> Outcome {
    let root = root_for(&req.dest);
    let mut out = Outcome { root: root.clone(), dest: req.dest.clone(), uids: req.channels.iter().map(|c| c.uid).collect(), switch: req.switch, ..Default::default() };
    let plan = plan(&req, &root);
    out.errors = plan.errors;
    progress.total.store(plan.work.len(), Ordering::Relaxed);
    let mut failed: Vec<PathBuf> = Vec::new();
    for w in &plan.work {
        if progress.cancel.load(Ordering::Relaxed) {
            out.cancelled = true;
            return out;
        }
        match w {
            Work::Copy(from, to) => {
                if same_file(from, to) {
                    out.kept += 1;
                } else {
                    let r = to.parent().map_or(Ok(()), std::fs::create_dir_all).and_then(|_| copy_keeping_date(from, to));
                    match r {
                        Ok(n) => {
                            out.copied += 1;
                            out.bytes += n;
                        }
                        Err(e) => {
                            out.errors.push(format!("{}: {e}", from.display()));
                            failed.push(to.clone());
                        }
                    }
                }
            }
            Work::Render(drum, dir) => match render(*drum, dir, req.sample_rate) {
                Ok((n, b)) => {
                    out.copied += n;
                    out.bytes += b;
                }
                Err(e) => {
                    out.errors.push(e);
                    failed.push(dir.clone());
                }
            },
        }
        progress.done.fetch_add(1, Ordering::Relaxed);
    }
    // A source with any file that didn't copy keeps its old place
    let broken = |p: &String| {
        let a = key(Path::new(p));
        failed.iter().any(|f| {
            let b = key(f);
            a == b || under(f, Path::new(p)) || under(Path::new(p), f)
        })
    };
    out.changes = plan.changes.into_iter().filter(|ch| !ch.new.paths().iter().any(broken)).collect();

    // Presets next to the copies
    let collected: Vec<Channel> = req
        .channels
        .iter()
        .map(|c| {
            let mut c = c.clone();
            let uid = c.uid;
            for ch in out.changes.iter().filter(|ch| ch.uid == uid) {
                *c.source_at_mut(ch.slot) = ch.new.clone();
            }
            c
        })
        .collect();
    for c in &collected {
        let path = root.join(format!("{}.json", crate::midifile::safe_name(&c.name)));
        if let Err(e) = crate::presets::save_to(&path, &c.name, c, req.library.as_deref()) {
            out.errors.push(format!("{}: {e}", path.display()));
        }
    }
    if req.session_file {
        let path = root.join(format!("{SESSION_FILE}.{}", crate::presets::SESSION_EXT));
        if let Err(e) = crate::presets::save_session(&path, &collected, req.library.as_deref()) {
            out.errors.push(format!("{}: {e}", path.display()));
        }
    }
    out
}

/// "312 MB"
pub fn size_text(bytes: u64) -> String {
    let mb = bytes as f64 / (1024.0 * 1024.0);
    if mb >= 1024.0 {
        format!("{:.1} GB", mb / 1024.0)
    } else if mb >= 10.0 {
        format!("{mb:.0} MB")
    } else {
        format!("{mb:.1} MB")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wav(p: &Path, level: f32) {
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        let spec = hound::WavSpec { channels: 1, sample_rate: 44_100, bits_per_sample: 16, sample_format: hound::SampleFormat::Int };
        let mut w = hound::WavWriter::create(p, spec).unwrap();
        for i in 0..2000 {
            w.write_sample((level * 20000.0 * (i as f32 * 0.1).sin() * (-(i as f32) / 500.0).exp()) as i16).unwrap();
        }
        w.finalize().unwrap();
    }

    #[test]
    fn collects_folders_files_and_builtins() {
        let tmp = std::env::temp_dir().join(format!("g_drumtrigger_collect_{}", crate::model::new_id()));
        let kits = tmp.join("Kits");
        wav(&kits.join("Fat Snare/soft.wav"), 0.2);
        wav(&kits.join("Fat Snare/hard.wav"), 0.9);
        wav(&kits.join("Fat Snare/rim/rim1.wav"), 0.5);
        wav(&kits.join("a/hit.wav"), 0.5);
        wav(&kits.join("b/hit.wav"), 0.7);
        let mut snare = Channel { uid: 1, name: "Snare".into(), ..Default::default() };
        snare.slots[0].source = Source::Folder { path: kits.join("Fat Snare").to_string_lossy().into_owned() };
        snare.slots[1].source = Source::Files { paths: vec![kits.join("a/hit.wav").to_string_lossy().into_owned(), kits.join("b/hit.wav").to_string_lossy().into_owned()] };
        snare.slots[2].source = Source::Builtin { id: "clap".into() };
        snare.slots[3].source = Source::Folder { path: kits.join("Gone").to_string_lossy().into_owned() };
        // The same folder on another channel is copied once
        let mut kick = Channel { uid: 2, name: "Kick".into(), ..Default::default() };
        kick.slots[0].source = snare.slots[0].source.clone();
        let dest = tmp.join("Project");
        let req = |builtins| Request { dest: dest.clone(), channels: vec![snare.clone(), kick.clone()], session_file: true, builtins, switch: true, sample_rate: 48_000.0, library: None };
        let out = run(req(true), &Progress::default());
        let root = dest.join(ROOT);
        assert_eq!(out.errors.len(), 1, "{:?}", out.errors);
        assert!(out.errors[0].contains("Gone"));
        assert_eq!(out.changes.len(), 4);
        assert!(root.join("Snare/Fat Snare/rim/rim1.wav").is_file());
        assert!(root.join("Snare/hit/hit.wav").is_file() && root.join("Snare/hit/hit (2).wav").is_file());
        assert!(root.join("Snare/Clap/Clap V01 RR1.wav").is_file());
        assert!(!root.join("Kick").exists(), "shared folder copied once");
        assert!(root.join("Snare.json").is_file() && root.join(format!("{SESSION_FILE}.{}", crate::presets::SESSION_EXT)).is_file());
        // The copies load
        for ch in &out.changes {
            assert!(library::load(&ch.new, 48_000.0, &[]).is_ok(), "{:?}", ch.new);
        }
        assert_eq!(out.changes[3].uid, 2);
        assert_eq!(out.changes[3].new, out.changes[0].new);
        // The preset written next to them points at the copies
        let p = crate::presets::load_file(&root.join("Snare.json"), None).unwrap();
        assert_eq!(p.channel.slots[0].source, out.changes[0].new);
        // Again: nothing new to copy
        let again = run(req(false), &Progress::default());
        assert_eq!(again.copied, 0);
        assert_eq!(again.kept, 5);
        // Collecting the switched session leaves the copies where they are
        let mut switched = snare.clone();
        for ch in out.changes.iter().filter(|c| c.uid == 1) {
            *switched.source_at_mut(ch.slot) = ch.new.clone();
        }
        let third = run(Request { channels: vec![switched], session_file: false, ..req(false) }, &Progress::default());
        assert!(third.changes.is_empty() && third.copied == 0 && third.kept == 0);
        let _ = std::fs::remove_dir_all(&tmp);
    }
}
