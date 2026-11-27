//! Presets for an installed kit: one per drum, in `Presets/Kits/<kit>/`, each loading that drum
//! into slot 1 (the Close version where there is one) with triggering settings to start from.
//! They're small JSON files pointing at the kit's samples; the samples stay in the kits folder.

use super::Kit;
use crate::model::{Channel, Slot, Source};
use std::path::{Path, PathBuf};

/// The kit's preset folder.
pub fn dir(kit: &Kit) -> Option<PathBuf> {
    crate::session::presets_dir().map(|d| d.join("Kits").join(kit.name))
}

pub fn exist(kit: &Kit) -> bool {
    dir(kit).is_some_and(|d| d.is_dir())
}

pub fn remove(kit: &Kit) {
    if let Some(d) = dir(kit) {
        let _ = std::fs::remove_dir_all(&d);
        // The Kits folder goes too once it's empty (remove_dir refuses otherwise)
        if let Some(kits) = d.parent() {
            let _ = std::fs::remove_dir(kits);
        }
    }
}

/// Writes the kit's presets (replacing earlier ones). Returns how many.
pub fn make(kit: &Kit, kit_dir: &Path) -> Result<usize, String> {
    let out = dir(kit).ok_or("No documents folder for presets")?;
    let _ = std::fs::remove_dir_all(&out);
    let mut instruments = Vec::new();
    instrument_dirs(kit_dir, &mut instruments);
    instruments.sort();
    let mut n = 0;
    for inst in &instruments {
        let rel = inst.strip_prefix(kit_dir).unwrap_or(inst);
        let label: Vec<String> = rel.components().map(|c| c.as_os_str().to_string_lossy().into_owned()).collect();
        if label.is_empty() {
            continue;
        }
        let name = label.join(" ");
        let close = inst.join("Close").is_dir();
        let mut c = Channel::default();
        c.slots[0] = Slot {
            source: Source::Folder { path: inst.to_string_lossy().into_owned() },
            articulation: if close { "Close".into() } else { String::new() },
            ..Default::default()
        };
        tune_for(&mut c, &name);
        c.normalize();
        let file = out.join(rel).with_extension("json");
        // A drum folder's own name is the file; its parent folders become groups
        let file = if file.file_stem().is_some() { file } else { out.join(format!("{name}.json")) };
        let description = format!("{}: {name}{}", kit.name, if close { " (Close; Mix in the articulation menu)" } else { "" });
        crate::presets::save_described(&file, &format!("{} - {name}", kit.name), &description, &c, None).map_err(|e| format!("{}: {e}", file.display()))?;
        n += 1;
    }
    Ok(n)
}

/// Folders holding a drum: WAV files, or Close / Mix folders of them.
fn instrument_dirs(d: &Path, out: &mut Vec<PathBuf>) {
    let Ok(rd) = std::fs::read_dir(d) else { return };
    let mut subs = Vec::new();
    let mut wavs = false;
    for e in rd.flatten() {
        let p = e.path();
        if e.file_name().to_string_lossy().starts_with('.') {
            continue;
        }
        if p.is_dir() {
            subs.push(p);
        } else if crate::library::is_wav(&p) {
            wavs = true;
        }
    }
    if wavs || subs.iter().any(|s| s.file_name().is_some_and(|n| n == "Close")) {
        out.push(d.to_path_buf());
    } else {
        for s in subs {
            instrument_dirs(&s, out);
        }
    }
}

/// Starting points for triggering, from the drum's name (as the factory presets do).
fn tune_for(c: &mut Channel, name: &str) {
    let n = name.to_lowercase();
    let has = |w: &[&str]| w.iter().any(|x| n.contains(x));
    if has(&["kick", "kdrum", "bass drum"]) {
        c.high_cut_hz = 2000.0;
    } else if has(&["snare", "rim", "side stick", "sidestick", "cross stick"]) {
        c.low_cut_hz = 120.0;
    } else if has(&["tom"]) {
        c.retrigger_ms = 60.0;
    } else if has(&["hihat", "hi hat", "hat", "ride", "crash", "china", "splash", "cymbal", "bell", "stack"]) {
        c.low_cut_hz = 300.0;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn presets_point_at_the_drums() {
        let root = std::env::temp_dir().join(format!("gdt_kitpresets_{}", std::process::id()));
        let kit = root.join("Kit");
        for d in ["Snare/Close", "Snare/Mix", "Toms/Tom 1/Close", "Kick"] {
            std::fs::create_dir_all(kit.join(d)).unwrap();
        }
        for f in ["Snare/Close/hit 001.wav", "Snare/Mix/hit 001.wav", "Toms/Tom 1/Close/hit 001.wav", "Kick/hit 001.wav"] {
            super::super::audio::write_wav(&kit.join(f), 48_000, &[0.5, 0.2], &[0.5, 0.2]).unwrap();
        }
        let mut found = Vec::new();
        instrument_dirs(&kit, &mut found);
        found.sort();
        assert_eq!(found, vec![kit.join("Kick"), kit.join("Snare"), kit.join("Toms").join("Tom 1")]);
        let mut c = Channel::default();
        tune_for(&mut c, "Snare Rim");
        assert_eq!(c.low_cut_hz, 120.0);
        let _ = std::fs::remove_dir_all(&root);
    }
}
