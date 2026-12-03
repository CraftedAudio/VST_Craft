//! Instruments: what a slot plays, loaded from WAV files or synthesized.
//!
//! Any folder of drum hits becomes an instrument, whatever its files are called:
//!
//! - **Articulations** come from sub-folders (`hihat/closed`, `hihat/open`) and from file
//!   names that differ by more than a number (`crash1.wav`, `crash-bell1.wav`). Numbers,
//!   `V01`, `RR2` and `vel3` style tokens are ignored when grouping.
//! - Within an articulation each file's loudness is measured over its attack; the files are
//!   sorted by it, and files within 1.5 dB of each other become **round robins** of one
//!   **velocity layer**.
//! - Files picked by hand (one-shots) form a single articulation the same way.
//!
//! Leading silence is trimmed so every sample starts on its hit.

use crate::model::Source;
use breakers_dsp::trigger::synth::{self, Drum};
use std::path::{Path, PathBuf};

/// A file's attack loudness is measured over this long from its start (seconds).
const ATTACK_WINDOW_S: f32 = 0.05;
/// Files within this many dB of the first file in a layer are round robins of it.
const ROUND_ROBIN_DB: f32 = 1.5;
const MAX_LAYERS: usize = 32;
/// Longest sample kept (seconds); anything longer is cut with a fade.
const MAX_SECONDS: f32 = 20.0;

pub struct Sample {
    pub left: Vec<f32>,
    /// None for mono files.
    pub right: Option<Vec<f32>>,
    /// The file's sample rate.
    pub rate: f32,
    /// Attack loudness (dB, RMS over the attack window).
    pub loudness_db: f32,
}

impl Sample {
    pub fn len(&self) -> usize {
        self.left.len()
    }

    #[inline]
    pub fn frame(&self, i: usize) -> (f32, f32) {
        let l = self.left[i];
        (l, self.right.as_ref().map_or(l, |r| r[i]))
    }
}

pub struct Layer {
    /// Relative to the articulation's loudest layer (0 or below).
    pub loudness_db: f32,
    /// Round robins.
    pub takes: Vec<Sample>,
}

pub struct Articulation {
    pub name: String,
    /// Softest first.
    pub layers: Vec<Layer>,
}

pub struct Instrument {
    pub articulations: Vec<Articulation>,
}

impl Instrument {
    pub fn articulation_index(&self, name: &str) -> usize {
        self.articulations.iter().position(|a| a.name == name).unwrap_or(0)
    }

    pub fn names(&self) -> Vec<String> {
        self.articulations.iter().map(|a| a.name.clone()).collect()
    }
}

pub fn is_wav(p: &Path) -> bool {
    p.extension().is_some_and(|e| e.eq_ignore_ascii_case("wav"))
}

/// Reads a WAV file (any common format) and trims its leading silence.
pub fn read_wav(path: &Path) -> Result<Sample, String> {
    let mut r = match hound::WavReader::open(path) {
        Ok(r) => r,
        // Formats hound doesn't read (Vorbis-in-WAV, odd headers) go through the lenient decoder
        Err(e) => {
            let bytes = std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
            let mut a = crate::kits::audio::decode(&bytes, &path.to_string_lossy()).map_err(|_| format!("{}: {e}", path.display()))?;
            if a.frames() == 0 {
                return Err(format!("{}: empty file", path.display()));
            }
            let right = (a.channels.len() > 1).then(|| a.channels.swap_remove(1));
            let left = a.channels.swap_remove(0);
            return Ok(finish(left, right, a.rate as f32));
        }
    };
    let spec = r.spec();
    let ch = spec.channels.max(1) as usize;
    let max_frames = (MAX_SECONDS * spec.sample_rate as f32) as usize;
    let data: Vec<f32> = match spec.sample_format {
        hound::SampleFormat::Float => r.samples::<f32>().take(max_frames * ch).collect::<Result<_, _>>().map_err(|e| e.to_string())?,
        hound::SampleFormat::Int => {
            let scale = 1.0 / (1u64 << (spec.bits_per_sample.clamp(8, 32) - 1)) as f32;
            r.samples::<i32>().take(max_frames * ch).map(|s| s.map(|v| v as f32 * scale)).collect::<Result<_, _>>().map_err(|e| e.to_string())?
        }
    };
    let frames = data.len() / ch;
    if frames == 0 {
        return Err(format!("{}: empty file", path.display()));
    }
    let left: Vec<f32> = (0..frames).map(|i| data[i * ch]).collect();
    let right = (ch > 1).then(|| (0..frames).map(|i| data[i * ch + 1]).collect::<Vec<f32>>());
    Ok(finish(left, right, spec.sample_rate as f32))
}

/// Trims leading silence, fades a cut end and measures the attack loudness.
fn finish(mut left: Vec<f32>, mut right: Option<Vec<f32>>, rate: f32) -> Sample {
    let mag = |i: usize, l: &[f32], r: &Option<Vec<f32>>| l[i].abs().max(r.as_ref().map_or(0.0, |r| r[i].abs()));
    let peak = (0..left.len()).fold(0.0f32, |m, i| m.max(mag(i, &left, &right)));
    if peak > 0.0 {
        let first = (0..left.len()).find(|&i| mag(i, &left, &right) > peak * 0.02).unwrap_or(0);
        // Keep a few samples before the hit's first audible sample
        let start = first.saturating_sub((rate * 0.0003) as usize);
        if start > 0 {
            left.drain(..start);
            if let Some(r) = right.as_mut() {
                r.drain(..start);
            }
        }
    }
    // A cut end (long files) fades over 20 ms
    if left.len() as f32 >= MAX_SECONDS * rate - 1.0 {
        let fade = (0.02 * rate) as usize;
        let n = left.len();
        for i in n.saturating_sub(fade)..n {
            let g = (n - i) as f32 / fade as f32;
            left[i] *= g;
            if let Some(r) = right.as_mut() {
                r[i] *= g;
            }
        }
    }
    let win = ((ATTACK_WINDOW_S * rate) as usize).clamp(1, left.len());
    let energy: f32 = (0..win).map(|i| {
        let (l, r) = (left[i], right.as_ref().map_or(left[i], |r| r[i]));
        0.5 * (l * l + r * r)
    }).sum();
    let loudness_db = 10.0 * (energy / win as f32).max(1e-12).log10();
    Sample { left, right, rate, loudness_db }
}

/// The articulation a file belongs to, from its name: lower case, words split at anything that
/// isn't a letter or digit, without numbers, velocity / round-robin tokens and trailing digits.
pub fn group_key(stem: &str) -> String {
    let lower = stem.to_lowercase();
    let words: Vec<&str> = lower.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).collect();
    let is_counter = |w: &str| {
        let digits = |s: &str| !s.is_empty() && s.chars().all(|c| c.is_ascii_digit());
        digits(w) || ["v", "rr", "vel", "velocity", "take", "hit", "var"].iter().any(|p| w.strip_prefix(p).is_some_and(digits))
    };
    let mut kept: Vec<String> = words.iter().filter(|w| !is_counter(w)).map(|w| w.to_string()).collect();
    if let Some(last) = kept.last_mut() {
        let trimmed = last.trim_end_matches(|c: char| c.is_ascii_digit()).to_owned();
        if trimmed.is_empty() {
            kept.pop();
        } else {
            *last = trimmed;
        }
    }
    kept.join(" ")
}

/// Title case for display ("crash bell" -> "Crash Bell").
fn title(s: &str) -> String {
    s.split(' ')
        .filter(|w| !w.is_empty())
        .map(|w| {
            let mut c = w.chars();
            c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default()
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// Sorts samples by loudness into layers of round robins.
pub fn layers_from(mut samples: Vec<Sample>) -> Vec<Layer> {
    samples.sort_by(|a, b| a.loudness_db.total_cmp(&b.loudness_db));
    let mut layers: Vec<Layer> = Vec::new();
    for s in samples {
        match layers.last_mut() {
            Some(l) if s.loudness_db - l.takes[0].loudness_db < ROUND_ROBIN_DB => l.takes.push(s),
            _ => layers.push(Layer { loudness_db: s.loudness_db, takes: vec![s] }),
        }
    }
    // Too many layers: merge neighbours
    while layers.len() > MAX_LAYERS {
        let mut merged = Vec::with_capacity(layers.len() / 2 + 1);
        let mut it = layers.into_iter();
        while let Some(mut a) = it.next() {
            if let Some(b) = it.next() {
                a.takes.extend(b.takes);
            }
            merged.push(a);
        }
        layers = merged;
    }
    // Each layer's loudness: the mean of its takes, relative to the loudest layer
    for l in layers.iter_mut() {
        l.loudness_db = l.takes.iter().map(|s| s.loudness_db).sum::<f32>() / l.takes.len() as f32;
    }
    let top = layers.iter().map(|l| l.loudness_db).fold(f32::MIN, f32::max);
    for l in layers.iter_mut() {
        l.loudness_db -= top;
    }
    layers
}

/// The WAV files of an instrument folder, grouped into articulations: (name, files).
pub fn articulation_files(dir: &Path) -> Vec<(String, Vec<PathBuf>)> {
    let mut groups: Vec<(String, String, Vec<PathBuf>)> = Vec::new();
    let mut add = |key: String, name: String, p: PathBuf| match groups.iter_mut().find(|g| g.0 == key) {
        Some(g) => g.2.push(p),
        None => groups.push((key, name, vec![p])),
    };
    let mut files = Vec::new();
    collect_wavs(dir, 0, &mut files);
    files.sort();
    for p in files {
        let rel = p.strip_prefix(dir).unwrap_or(&p);
        let stem = p.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
        let folder: Vec<String> = rel.parent().map(|q| q.components().map(|c| c.as_os_str().to_string_lossy().into_owned()).collect()).unwrap_or_default();
        let key = group_key(&stem);
        let (k, name) = if folder.is_empty() {
            (key.clone(), title(&key))
        } else {
            // Files in a sub-folder: the folder names the articulation; differently named
            // files inside it are articulations of their own
            let f = folder.join(" / ");
            (format!("{}|{}", f.to_lowercase(), key), f)
        };
        add(k, name, p);
    }
    // Inside a sub-folder, a single name group keeps the folder's name; several get both
    let mut out: Vec<(String, Vec<PathBuf>)> = Vec::new();
    for (key, name, files) in &groups {
        let folder_part = key.split('|').next().unwrap_or("");
        let siblings = key.contains('|') && groups.iter().filter(|g| g.0.split('|').next() == Some(folder_part) && g.0.contains('|')).count() > 1;
        let name = if siblings { format!("{name}: {}", title(key.split('|').nth(1).unwrap_or(""))) } else { name.clone() };
        let name = if name.trim().is_empty() { "Hit".to_owned() } else { name };
        out.push((name, files.clone()));
    }
    out
}

/// The WAV files a folder instrument is made of (the same ones [`load_folder`] reads).
pub fn wav_files(dir: &Path) -> Vec<PathBuf> {
    let mut files = Vec::new();
    collect_wavs(dir, 0, &mut files);
    files.sort();
    files
}

fn collect_wavs(dir: &Path, depth: usize, out: &mut Vec<PathBuf>) {
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    for e in rd.flatten() {
        let p = e.path();
        if p.is_dir() {
            if depth < 3 {
                collect_wavs(&p, depth + 1, out);
            }
        } else if is_wav(&p) {
            out.push(p);
        }
    }
}

/// Loads a folder as an instrument.
pub fn load_folder(dir: &Path) -> Result<Instrument, String> {
    let groups = articulation_files(dir);
    if groups.is_empty() {
        return Err(format!("No WAV files in {}", dir.display()));
    }
    let mut articulations = Vec::new();
    let mut errors = Vec::new();
    for (name, files) in groups {
        let samples: Vec<Sample> = files.iter().filter_map(|f| read_wav(f).map_err(|e| errors.push(e)).ok()).collect();
        if !samples.is_empty() {
            articulations.push(Articulation { name, layers: layers_from(samples) });
        }
    }
    if articulations.is_empty() {
        return Err(errors.into_iter().next().unwrap_or_else(|| "No readable WAV files".into()));
    }
    Ok(Instrument { articulations })
}

/// Loads hand-picked files as one articulation.
pub fn load_files(paths: &[PathBuf]) -> Result<Instrument, String> {
    let mut samples = Vec::new();
    let mut first_error = None;
    for p in paths {
        match read_wav(p) {
            Ok(s) => samples.push(s),
            Err(e) => {
                first_error.get_or_insert(e);
            }
        }
    }
    if samples.is_empty() {
        return Err(first_error.unwrap_or_else(|| "No files".into()));
    }
    Ok(Instrument { articulations: vec![Articulation { name: "One-shot".into(), layers: layers_from(samples) }] })
}

/// Renders a built-in drum at the host's rate: six velocity layers of three round robins.
pub fn load_builtin(drum: Drum, sample_rate: f32) -> Instrument {
    let mut layers = Vec::new();
    for l in 0..synth::LAYERS {
        let level = l as f32 / (synth::LAYERS - 1) as f32;
        let takes = (0..synth::ROUND_ROBINS as u32).map(|v| finish(synth::render(drum, level, v, sample_rate), None, sample_rate)).collect::<Vec<_>>();
        let loudness_db = takes.iter().map(|s| s.loudness_db).sum::<f32>() / takes.len() as f32;
        layers.push(Layer { loudness_db, takes });
    }
    let top = layers.iter().map(|l| l.loudness_db).fold(f32::MIN, f32::max);
    for l in layers.iter_mut() {
        l.loudness_db -= top;
    }
    Instrument { articulations: vec![Articulation { name: "Hit".into(), layers }] }
}

/// Looks for a missing file or folder by name under `base` (case-insensitive, a bounded search).
pub fn find_missing(missing: &Path, base: &Path) -> Option<PathBuf> {
    let name = missing.file_name()?.to_string_lossy().to_lowercase();
    let want_dir = !is_wav(missing);
    // Prefer a match whose parent folder also matches
    let parent = missing.parent().and_then(|p| p.file_name()).map(|s| s.to_string_lossy().to_lowercase());
    let mut budget = 50_000usize;
    let mut best: Option<PathBuf> = None;
    let mut stack = vec![(base.to_path_buf(), 0usize)];
    while let Some((dir, depth)) = stack.pop() {
        let Ok(rd) = std::fs::read_dir(&dir) else { continue };
        for e in rd.flatten() {
            budget = budget.saturating_sub(1);
            if budget == 0 {
                return best;
            }
            let p = e.path();
            let is_dir = p.is_dir();
            if p.file_name().is_some_and(|n| n.to_string_lossy().to_lowercase() == name) && is_dir == want_dir {
                let parent_ok = parent.as_ref().is_some_and(|pn| p.parent().and_then(|q| q.file_name()).is_some_and(|q| q.to_string_lossy().to_lowercase() == *pn));
                if parent_ok {
                    return Some(p);
                }
                best.get_or_insert(p.clone());
            }
            if is_dir && depth < 8 {
                stack.push((p, depth + 1));
            }
        }
    }
    best
}

/// The outcome of loading a slot's source: the instrument, and the source as found (a moved
/// file's new path, when it had to be searched for).
pub struct Loaded {
    pub instrument: Instrument,
    pub found: Option<Source>,
}

/// Looks for a missing file or folder under each of `bases` in turn.
pub fn find_in(missing: &Path, bases: &[PathBuf]) -> Option<PathBuf> {
    bases.iter().filter(|b| b.is_dir()).find_map(|b| find_missing(missing, b))
}

/// Loads a source, searching `bases` (the library, collect folders...) for missing files.
pub fn load(source: &Source, sample_rate: f32, bases: &[PathBuf]) -> Result<Loaded, String> {
    match source {
        Source::Empty => Err("Empty".into()),
        Source::Builtin { id } => {
            if let Some(d) = Drum::from_id(id) {
                return Ok(Loaded { instrument: load_builtin(d, sample_rate), found: None });
            }
            let b = crate::prehit::Builtin::from_id(id).ok_or_else(|| format!("Unknown built-in sound {id}"))?;
            let take = b.render(sample_rate);
            Ok(Loaded { instrument: Instrument { articulations: vec![Articulation { name: "Pre-hit".into(), layers: vec![Layer { loudness_db: 0.0, takes: vec![take] }] }] }, found: None })
        }
        Source::Folder { path } => {
            let p = PathBuf::from(path);
            if p.is_dir() {
                return load_folder(&p).map(|instrument| Loaded { instrument, found: None });
            }
            let found = find_in(&p, bases).ok_or_else(|| format!("Missing: {}", crate::model::file_stem(path)))?;
            load_folder(&found).map(|instrument| Loaded { instrument, found: Some(Source::Folder { path: found.to_string_lossy().into_owned() }) })
        }
        Source::Files { paths } => {
            let mut moved = false;
            let mut resolved = Vec::new();
            for path in paths {
                let p = PathBuf::from(path);
                if p.is_file() {
                    resolved.push(p);
                } else if let Some(f) = find_in(&p, bases) {
                    moved = true;
                    resolved.push(f);
                } else {
                    return Err(format!("Missing: {}", crate::model::file_stem(path)));
                }
            }
            let found = moved.then(|| Source::Files { paths: resolved.iter().map(|p| p.to_string_lossy().into_owned()).collect() });
            load_files(&resolved).map(|instrument| Loaded { instrument, found })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn grouping_ignores_numbers_and_counters() {
        assert_eq!(group_key("kick1"), "kick");
        assert_eq!(group_key("kick22"), "kick");
        assert_eq!(group_key("crash-bell1"), "crash bell");
        assert_eq!(group_key("ride-mid-out-alt"), "ride mid out alt");
        assert_eq!(group_key("SNARE-V01-CustomWorks-6x13"), "snare customworks 6x");
        assert_eq!(group_key("SNARE-V07-CustomWorks-6x13"), "snare customworks 6x");
        assert_eq!(group_key("V01-Crash-18"), "crash");
        assert_eq!(group_key("Snare_RR3_vel12"), "snare");
        assert_eq!(group_key("01"), "");
    }

    fn hit(level: f32) -> Sample {
        let rate = 48_000.0;
        let mut v = vec![0.0f32; 2000];
        v.extend((0..9600).map(|i| level * (i as f32 * 0.05).sin() * (-(i as f32) / 3000.0).exp()));
        finish(v, None, rate)
    }

    #[test]
    fn trims_and_sorts_into_layers() {
        let s = hit(0.5);
        assert!(s.left[..20].iter().any(|x| x.abs() > 0.0), "leading silence trimmed");
        assert!(s.left.len() < 9700);
        // Two near-equal soft takes, one medium and one hard
        let layers = layers_from(vec![hit(0.9), hit(0.1), hit(0.105), hit(0.3)]);
        assert_eq!(layers.len(), 3);
        assert_eq!(layers[0].takes.len(), 2);
        assert_eq!(layers[2].loudness_db, 0.0);
        assert!((layers[1].loudness_db - 20.0 * (0.3f32 / 0.9).log10()).abs() < 0.3);
    }

    #[test]
    fn builtins_have_layers_and_round_robins() {
        let i = load_builtin(Drum::SnareFat, 48_000.0);
        assert_eq!(i.articulations.len(), 1);
        assert_eq!(i.articulations[0].layers.len(), synth::LAYERS);
        assert!(i.articulations[0].layers.iter().all(|l| l.takes.len() == synth::ROUND_ROBINS));
        assert!(i.articulations[0].layers[0].loudness_db < -12.0);
    }

    #[test]
    fn folders_group_by_subfolder_and_name() {
        let dir = std::env::temp_dir().join(format!("g_drumtrigger_test_{}", crate::model::new_id()));
        let write = |rel: &str, level: f32| {
            let p = dir.join(rel);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            let spec = hound::WavSpec { channels: 1, sample_rate: 44_100, bits_per_sample: 16, sample_format: hound::SampleFormat::Int };
            let mut w = hound::WavWriter::create(&p, spec).unwrap();
            for i in 0..4410 {
                w.write_sample((level * 30000.0 * (i as f32 * 0.07).sin() * (-(i as f32) / 900.0).exp()) as i16).unwrap();
            }
            w.finalize().unwrap();
        };
        write("crash1.wav", 0.2);
        write("crash2.wav", 0.8);
        write("crash-bell1.wav", 0.5);
        write("hats/closed/chh1.wav", 0.5);
        write("hats/closed/chh2.wav", 0.52);
        let inst = load_folder(&dir).unwrap();
        let names = inst.names();
        assert!(names.contains(&"Crash".to_owned()), "{names:?}");
        assert!(names.contains(&"Crash Bell".to_owned()), "{names:?}");
        assert!(names.contains(&"hats / closed".to_owned()), "{names:?}");
        let crash = &inst.articulations[inst.articulation_index("Crash")];
        assert_eq!(crash.layers.len(), 2);
        let chh = &inst.articulations[inst.articulation_index("hats / closed")];
        assert_eq!(chh.layers.len(), 1);
        assert_eq!(chh.layers[0].takes.len(), 2);
        // A moved folder is found again by name
        let moved = find_missing(Path::new("C:/nowhere/hats"), &dir).unwrap();
        assert!(moved.ends_with("hats"));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
