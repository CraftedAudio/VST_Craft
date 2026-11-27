//! A downloaded kit's files: read straight out of a zip, or out of a folder a tar.bz2 was
//! unpacked into. Names always use forward slashes, relative to the archive's root.

use std::fs::File;
use std::io::{BufReader, Read};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;

pub enum Archive {
    Zip(zip::ZipArchive<BufReader<File>>),
    Dir(PathBuf),
}

impl Archive {
    pub fn open_zip(path: &Path) -> Result<Self, String> {
        let f = File::open(path).map_err(|e| format!("{}: {e}", path.display()))?;
        let z = zip::ZipArchive::new(BufReader::with_capacity(1 << 20, f)).map_err(|e| format!("{}: {e}", path.display()))?;
        Ok(Archive::Zip(z))
    }

    /// Unpacks a .tar.bz2 into `dir` (calling `tick` with the bytes read so far) and opens it.
    pub fn unpack_tar_bz2(path: &Path, dir: &Path, cancelled: &dyn Fn() -> bool, tick: &mut dyn FnMut(u64)) -> Result<Self, String> {
        let f = File::open(path).map_err(|e| format!("{}: {e}", path.display()))?;
        let read = Arc::new(AtomicU64::new(0));
        let counted = Counted { inner: BufReader::with_capacity(1 << 20, f), read: read.clone() };
        let mut t = tar::Archive::new(bzip2::read::BzDecoder::new(counted));
        std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
        let entries = t.entries().map_err(|e| e.to_string())?;
        for e in entries {
            if cancelled() {
                return Err(super::CANCELLED.into());
            }
            let mut e = e.map_err(|e| e.to_string())?;
            // `unpack_in` refuses paths that would leave `dir`
            e.unpack_in(dir).map_err(|e| e.to_string())?;
            tick(read.load(Ordering::Relaxed));
        }
        Ok(Archive::Dir(dir.to_path_buf()))
    }

    /// Every file's name (folders left out).
    pub fn names(&self) -> Vec<String> {
        match self {
            Archive::Zip(z) => z.file_names().filter(|n| !n.ends_with('/')).map(|n| n.to_owned()).collect(),
            Archive::Dir(d) => {
                let mut out = Vec::new();
                walk(d, d, &mut out);
                out
            }
        }
    }

    pub fn read(&mut self, name: &str) -> Result<Vec<u8>, String> {
        match self {
            Archive::Zip(z) => {
                let mut f = z.by_name(name).map_err(|e| format!("{name}: {e}"))?;
                let mut v = Vec::with_capacity(f.size() as usize);
                f.read_to_end(&mut v).map_err(|e| format!("{name}: {e}"))?;
                Ok(v)
            }
            Archive::Dir(d) => std::fs::read(d.join(name)).map_err(|e| format!("{name}: {e}")),
        }
    }

    pub fn read_text(&mut self, name: &str) -> Result<String, String> {
        let b = self.read(name)?;
        Ok(String::from_utf8_lossy(&b).into_owned())
    }
}

fn walk(root: &Path, dir: &Path, out: &mut Vec<String>) {
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    for e in rd.flatten() {
        let p = e.path();
        if p.is_dir() {
            walk(root, &p, out);
        } else if let Ok(rel) = p.strip_prefix(root) {
            out.push(rel.to_string_lossy().replace('\\', "/"));
        }
    }
}

/// Counts the compressed bytes read, for progress.
struct Counted<R> {
    inner: R,
    read: Arc<AtomicU64>,
}

impl<R: Read> Read for Counted<R> {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        let n = self.inner.read(buf)?;
        self.read.fetch_add(n as u64, Ordering::Relaxed);
        Ok(n)
    }
}

/// The part of a name after its last slash.
pub fn file_name(name: &str) -> &str {
    name.rsplit('/').next().unwrap_or(name)
}

/// The folder part of a name ("" at the root).
pub fn parent(name: &str) -> &str {
    name.rsplit_once('/').map_or("", |(p, _)| p)
}

/// Whether a name is an audio file the converters read.
pub fn is_audio(name: &str) -> bool {
    let l = name.to_lowercase();
    l.ends_with(".wav") || l.ends_with(".flac")
}
