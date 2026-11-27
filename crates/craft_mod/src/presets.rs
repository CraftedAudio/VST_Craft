//! Section presets: saved settings for one source (XLFO, EG, EF or MIDI), and the built-in ones.
//!
//! User presets are JSON files in `<plugin folder>/Section Presets/<kind>/`. A preset named
//! "Default" there is what new sources of that kind start with.

use crate::patch::*;
use std::path::{Path, PathBuf};

pub const DEFAULT: &str = "Default";

fn steps(values: &[f32], glide: f32, curve: Curve) -> Vec<Step> {
    values.iter().map(|&value| Step { value, random: false, curve, glide }).collect()
}

fn ramp(up: bool) -> Vec<Step> {
    let n = 16;
    (0..n)
        .map(|i| {
            let t = i as f32 / (n - 1) as f32;
            let v = if up { -1.0 + 2.0 * t } else { 1.0 - 2.0 * t };
            Step { value: v, random: false, curve: Curve::Linear, glide: if i == n - 1 { 0.0 } else { 1.0 } }
        })
        .collect()
}

fn random(glide: f32, curve: Curve) -> Vec<Step> {
    vec![Step { value: 0.0, random: true, curve, glide }; 2]
}

/// The built-in presets of a kind of source.
pub fn builtin(kind: Kind) -> Vec<(&'static str, SourceKind)> {
    let x = |name, steps: Vec<Step>| (name, SourceKind::Xlfo(Xlfo { steps, ..Xlfo::default() }));
    match kind {
        Kind::Xlfo => vec![
            ("Sine", SourceKind::Xlfo(Xlfo::default())),
            x("Triangle", steps(&[1.0, -1.0], 1.0, Curve::Linear)),
            x("Saw Up", ramp(true)),
            x("Saw Down", ramp(false)),
            x("Square", steps(&[1.0, -1.0], 0.0, Curve::Linear)),
            x("Pulse", steps(&[1.0, -1.0, -1.0, -1.0], 0.0, Curve::Linear)),
            x("Random Steps", random(0.0, Curve::Linear)),
            x("Smooth Random", random(1.0, Curve::Sine)),
            x("Staircase", steps(&[-1.0, -0.714, -0.429, -0.143, 0.143, 0.429, 0.714, 1.0], 0.0, Curve::Linear)),
            x("Bounce", steps(&[1.0, -1.0, 0.5, -1.0], 0.6, Curve::Sqrt)),
        ],
        Kind::Eg => vec![
            ("Default", SourceKind::Eg(Eg::default())),
            ("Pluck", SourceKind::Eg(Eg { attack: 0.001, decay: 0.15, sustain: 0.0, release: 0.1, ..Eg::default() })),
            ("Swell", SourceKind::Eg(Eg { attack: 0.6, attack_slope: 0.4, decay: 0.5, sustain: 1.0, release: 0.8, ..Eg::default() })),
            ("Gate", SourceKind::Eg(Eg { attack: 0.002, decay: 0.01, sustain: 1.0, release: 0.05, ..Eg::default() })),
            ("Slow Release", SourceKind::Eg(Eg { attack: 0.005, decay: 0.2, sustain: 0.8, hold: 0.2, release: 2.5, ..Eg::default() })),
        ],
        Kind::Ef => vec![
            ("Default", SourceKind::Ef(Ef::default())),
            ("Fast", SourceKind::Ef(Ef { attack: 0.001, release: 0.06, ..Ef::default() })),
            ("Slow", SourceKind::Ef(Ef { attack: 0.04, release: 0.6, ..Ef::default() })),
            ("Transients", SourceKind::Ef(Ef { attack: 0.001, release: 0.12, transient: true, ..Ef::default() })),
        ],
        Kind::Midi => vec![
            ("Velocity", SourceKind::Midi(MidiSource::default())),
            ("Mod Wheel", SourceKind::Midi(MidiSource { input: MidiInput::ModWheel, ..MidiSource::default() })),
            ("Pitch Bend", SourceKind::Midi(MidiSource { input: MidiInput::PitchBend, ..MidiSource::default() })),
            ("Aftertouch", SourceKind::Midi(MidiSource { input: MidiInput::Aftertouch, ..MidiSource::default() })),
            ("Sustain Pedal", SourceKind::Midi(MidiSource { input: MidiInput::Controller, cc: 64, ..MidiSource::default() })),
            ("Expression", SourceKind::Midi(MidiSource { input: MidiInput::Controller, cc: 11, ..MidiSource::default() })),
        ],
        Kind::Xy => Vec::new(),
    }
}

fn folder(kind: Kind) -> &'static str {
    match kind {
        Kind::Xlfo => "XLFO",
        Kind::Eg => "Envelope Generator",
        Kind::Ef => "Envelope Follower",
        Kind::Midi => "MIDI Source",
        Kind::Xy => "XY Controller",
    }
}

pub fn dir(root: &Path, kind: Kind) -> PathBuf {
    root.join("Section Presets").join(folder(kind))
}

/// The user's presets of a kind, sorted by name.
pub fn list(root: &Path, kind: Kind) -> Vec<(String, PathBuf)> {
    let mut out: Vec<(String, PathBuf)> = std::fs::read_dir(dir(root, kind))
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|x| x == "json"))
        .filter_map(|p| Some((p.file_stem()?.to_string_lossy().into_owned(), p)))
        .collect();
    out.sort_by_key(|(n, _)| n.to_lowercase());
    out
}

pub fn load(path: &Path, kind: Kind) -> Option<SourceKind> {
    let text = std::fs::read_to_string(path).ok()?;
    let s: SourceKind = serde_json::from_str(&text).ok()?;
    (s.kind() == kind).then_some(s)
}

pub fn save(root: &Path, name: &str, settings: &SourceKind) -> Result<(), String> {
    let clean: String = name.chars().map(|c| if c.is_alphanumeric() || " -_()&.,'".contains(c) { c } else { '_' }).collect();
    let clean = clean.trim();
    if clean.is_empty() {
        return Err("Enter a name".into());
    }
    let d = dir(root, settings.kind());
    std::fs::create_dir_all(&d).map_err(|e| e.to_string())?;
    let text = serde_json::to_string_pretty(settings).map_err(|e| e.to_string())?;
    std::fs::write(d.join(format!("{clean}.json")), text).map_err(|e| e.to_string())
}

/// What a new source of `kind` starts with.
pub fn initial(root: Option<&Path>, kind: Kind, slider: bool) -> SourceKind {
    if let Some(s) = root.and_then(|r| load(&dir(r, kind).join(format!("{DEFAULT}.json")), kind)) {
        return s;
    }
    match kind {
        Kind::Xlfo => SourceKind::Xlfo(Xlfo::default()),
        Kind::Eg => SourceKind::Eg(Eg::default()),
        Kind::Ef => SourceKind::Ef(Ef::default()),
        Kind::Midi => SourceKind::Midi(MidiSource::default()),
        Kind::Xy => SourceKind::Xy(Xy { slider, ..Xy::default() }),
    }
}
