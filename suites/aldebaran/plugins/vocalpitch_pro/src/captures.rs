//! Housekeeping for the audio Track Pitch & Time captures (WAV files in the Captures folder).
//!
//! Every open instance registers the files its document uses, so clearing or archiving only
//! touches files no open instance needs. Files used by projects that aren't open can't be seen,
//! which the editor says before anything is deleted.

use crate::graph_doc::{captures_dir, CaptureFile, GraphDoc};
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

/// (instance, the file names its document uses).
static IN_USE: Mutex<Vec<(u64, Vec<String>)>> = Mutex::new(Vec::new());

fn key(p: &Path) -> String {
    p.file_name().map(|n| n.to_string_lossy().to_lowercase()).unwrap_or_default()
}

/// Every file `doc` refers to (captured, waiting to load, or missing).
pub fn doc_files(doc: &GraphDoc) -> Vec<String> {
    let mut v: Vec<String> = doc.segments.iter().filter_map(|s| s.file.clone()).collect();
    v.extend(doc.pending_files.iter().chain(&doc.missing).map(|f| f.path.clone()));
    v
}

/// Records the files instance `id` uses (replacing what it used before).
pub fn register(id: u64, files: &[String]) {
    let names = files.iter().map(|f| key(Path::new(f))).collect();
    let mut reg = IN_USE.lock().unwrap_or_else(|e| e.into_inner());
    match reg.iter_mut().find(|(i, _)| *i == id) {
        Some(e) => e.1 = names,
        None => reg.push((id, names)),
    }
}

pub fn unregister(id: u64) {
    IN_USE.lock().unwrap_or_else(|e| e.into_inner()).retain(|(i, _)| *i != id);
}

fn in_use() -> HashSet<String> {
    IN_USE.lock().unwrap_or_else(|e| e.into_inner()).iter().flat_map(|(_, v)| v.iter().cloned()).collect()
}

/// Where a saved capture is now: its own path, or a file of that name in the Captures folder
/// (after an import, or a project moved to another computer).
pub fn resolve(path: &str) -> Option<PathBuf> {
    let p = PathBuf::from(path);
    if p.is_file() {
        return Some(p);
    }
    let alt = captures_dir()?.join(p.file_name()?);
    alt.is_file().then_some(alt)
}

/// The capture files on disk: (path, bytes, used by an open instance).
fn listing() -> Vec<(PathBuf, u64, bool)> {
    let used = in_use();
    let Some(dir) = captures_dir() else { return Vec::new() };
    let Ok(entries) = std::fs::read_dir(&dir) else { return Vec::new() };
    entries
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|x| x.eq_ignore_ascii_case("wav")))
        .map(|p| {
            let bytes = std::fs::metadata(&p).map(|m| m.len()).unwrap_or(0);
            let u = used.contains(&key(&p));
            (p, bytes, u)
        })
        .collect()
}

/// The folder's contents at a glance.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Stats {
    pub files: usize,
    pub bytes: u64,
    pub unused_files: usize,
    pub unused_bytes: u64,
}

pub fn stats() -> Stats {
    let mut s = Stats::default();
    for (_, bytes, used) in listing() {
        s.files += 1;
        s.bytes += bytes;
        if !used {
            s.unused_files += 1;
            s.unused_bytes += bytes;
        }
    }
    s
}

/// A size for people: "12.4 MB".
pub fn size_text(bytes: u64) -> String {
    let b = bytes as f64;
    if b >= 1e9 {
        format!("{:.2} GB", b / 1e9)
    } else if b >= 1e6 {
        format!("{:.1} MB", b / 1e6)
    } else if b >= 1e3 {
        format!("{:.0} KB", b / 1e3)
    } else {
        format!("{bytes} B")
    }
}

/// Deletes the capture files no open instance uses. Returns (files, bytes) removed.
pub fn clear_unused() -> (usize, u64) {
    let mut done = (0, 0);
    for (p, bytes, used) in listing() {
        if !used && std::fs::remove_file(&p).is_ok() {
            done.0 += 1;
            done.1 += bytes;
        }
    }
    done
}

/// Moves a file, copying across drives when a rename can't.
fn move_file(from: &Path, to: &Path) -> std::io::Result<()> {
    if std::fs::rename(from, to).is_ok() {
        return Ok(());
    }
    std::fs::copy(from, to)?;
    std::fs::remove_file(from)
}

/// Moves the capture files no open instance uses into `dest`. Returns (files, bytes) moved.
pub fn archive_unused(dest: &Path) -> Result<(usize, u64), String> {
    std::fs::create_dir_all(dest).map_err(|e| e.to_string())?;
    let mut done = (0, 0);
    for (p, bytes, used) in listing() {
        if used {
            continue;
        }
        let Some(name) = p.file_name() else { continue };
        move_file(&p, &dest.join(name)).map_err(|e| e.to_string())?;
        done.0 += 1;
        done.1 += bytes;
    }
    Ok(done)
}

/// Copies the files this document uses into `dest` (to send along with the project).
pub fn export(doc: &GraphDoc, dest: &Path) -> Result<usize, String> {
    std::fs::create_dir_all(dest).map_err(|e| e.to_string())?;
    let mut n = 0;
    for f in doc_files(doc) {
        let Some(src) = resolve(&f) else { continue };
        let Some(name) = src.file_name() else { continue };
        let to = dest.join(name);
        if to != src {
            std::fs::copy(&src, &to).map_err(|e| e.to_string())?;
        }
        n += 1;
    }
    Ok(n)
}

/// Brings in the missing files this document needs from `src` (copied to the Captures
/// folder), and queues them to load. Returns how many were found.
pub fn import(doc: &mut GraphDoc, src: &Path) -> Result<usize, String> {
    let dir = captures_dir().ok_or("no Documents folder")?;
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let mut found = Vec::new();
    let mut still = Vec::new();
    for f in std::mem::take(&mut doc.missing) {
        let name = Path::new(&f.path).file_name().map(|n| n.to_owned());
        match name.map(|n| (src.join(&n), dir.join(&n))) {
            Some((from, to)) if from.is_file() => {
                if from != to {
                    std::fs::copy(&from, &to).map_err(|e| e.to_string())?;
                }
                found.push(CaptureFile { path: to.to_string_lossy().into_owned(), start: f.start });
            }
            _ => still.push(f),
        }
    }
    let n = found.len();
    doc.missing = still;
    doc.pending_files.extend(found);
    Ok(n)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn registered_files_are_in_use_until_unregistered() {
        register(9_000_001, &["C:\\x\\Capture_A.wav".into()]);
        assert!(in_use().contains("capture_a.wav"));
        register(9_000_001, &[]);
        assert!(!in_use().contains("capture_a.wav"));
        register(9_000_001, &["capture_b.wav".into()]);
        unregister(9_000_001);
        assert!(!in_use().contains("capture_b.wav"));
    }

    #[test]
    fn sizes_read_well() {
        assert_eq!(size_text(512), "512 B");
        assert_eq!(size_text(12_400_000), "12.4 MB");
        assert_eq!(size_text(2_500_000_000), "2.50 GB");
    }
}
