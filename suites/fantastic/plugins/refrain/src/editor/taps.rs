//! Tap patterns: the extra taps as a reusable section preset, plus the pattern actions.

use crate::params::{RefrainParams, EXTRA_TAPS, MIN_LEVEL_DB};
use craft_gui::widgets::set_param;
use nice_plug::prelude::*;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct TapPoint {
    pub factor: f32,
    pub level_db: f32,
    #[serde(default)]
    pub pan: f32,
    #[serde(default = "yes")]
    pub enabled: bool,
}

fn yes() -> bool {
    true
}

fn tp(factor: f32, level_db: f32, pan: f32) -> TapPoint {
    TapPoint { factor, level_db, pan, enabled: true }
}

pub fn builtin() -> Vec<(&'static str, Vec<TapPoint>)> {
    let fade = |up: bool| -> Vec<TapPoint> {
        (1..8)
            .map(|k| {
                let t = k as f32 / 8.0;
                let level = if up { -24.0 + 21.0 * t } else { -3.0 - 21.0 * t };
                tp(t, level, 0.0)
            })
            .collect()
    };
    vec![
        ("Quarters", vec![tp(0.25, -3.0, 0.0), tp(0.5, -3.0, 0.0), tp(0.75, -3.0, 0.0)]),
        ("Eighths", (1..8).map(|k| tp(k as f32 / 8.0, -6.0, 0.0)).collect()),
        ("Triplets", vec![tp(1.0 / 3.0, -3.0, 0.0), tp(2.0 / 3.0, -3.0, 0.0)]),
        ("Dotted", vec![tp(0.375, -3.0, -0.4), tp(0.75, -6.0, 0.4)]),
        ("Gallop", vec![tp(0.5, -4.0, 0.0), tp(0.75, -4.0, 0.0)]),
        ("Swing", vec![tp(0.333, -6.0, -0.3), tp(0.5, -3.0, 0.3), tp(0.833, -6.0, -0.3)]),
        ("Fade In", fade(true)),
        ("Fade Out", fade(false)),
        ("Stereo Spread", vec![tp(0.25, -4.0, -0.8), tp(0.5, -4.0, 0.8), tp(0.75, -4.0, -0.8)]),
        (
            "Scatter",
            vec![tp(0.07, -14.0, 0.5), tp(0.19, -9.0, -0.6), tp(0.31, -12.0, 0.2), tp(0.46, -6.0, -0.2), tp(0.58, -10.0, 0.7), tp(0.83, -8.0, -0.5)],
        ),
    ]
}

pub fn dir() -> Option<PathBuf> {
    craft_gui::presets::plugin_dir(crate::factory::PLUGIN).map(|d| d.join("Tap Patterns"))
}

pub fn list_user() -> Vec<(String, PathBuf)> {
    let Some(d) = dir() else { return Vec::new() };
    let mut out: Vec<(String, PathBuf)> = std::fs::read_dir(d)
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

pub fn load(path: &std::path::Path) -> Option<Vec<TapPoint>> {
    serde_json::from_str(&std::fs::read_to_string(path).ok()?).ok()
}

pub fn save(name: &str, taps: &[TapPoint]) -> Result<(), String> {
    let clean: String = name.chars().map(|c| if c.is_alphanumeric() || " -_()&.,'".contains(c) { c } else { '_' }).collect();
    let clean = clean.trim();
    if clean.is_empty() {
        return Err("Enter a name".into());
    }
    let d = dir().ok_or("No Documents folder found")?;
    std::fs::create_dir_all(&d).map_err(|e| e.to_string())?;
    let text = serde_json::to_string_pretty(taps).map_err(|e| e.to_string())?;
    std::fs::write(d.join(format!("{clean}.json")), text).map_err(|e| e.to_string())
}

/// The extra taps in use.
pub fn capture(p: &RefrainParams) -> Vec<TapPoint> {
    p.taps
        .iter()
        .filter(|t| t.used.value())
        .map(|t| TapPoint { factor: t.factor.value(), level_db: t.level.value(), pan: t.pan.value(), enabled: t.enabled.value() })
        .collect()
}

/// Replaces the extra taps with `taps`.
pub fn apply(setter: &ParamSetter, p: &RefrainParams, taps: &[TapPoint]) {
    for (i, tparams) in p.taps.iter().enumerate() {
        match taps.get(i) {
            Some(t) => {
                set_param(setter, &tparams.factor, t.factor.clamp(0.0, 1.0));
                set_param(setter, &tparams.level, t.level_db.clamp(MIN_LEVEL_DB, 6.0));
                set_param(setter, &tparams.pan, t.pan.clamp(-1.0, 1.0));
                set_param(setter, &tparams.enabled, t.enabled);
                if !tparams.used.value() {
                    set_param(setter, &tparams.used, true);
                }
            }
            None => {
                if tparams.used.value() {
                    set_param(setter, &tparams.used, false);
                }
            }
        }
    }
}

/// A random pattern of 3 to 8 taps.
pub fn random(seed: u64) -> Vec<TapPoint> {
    let mut s = seed | 1;
    let mut next = move || {
        s ^= s << 13;
        s ^= s >> 7;
        s ^= s << 17;
        (s >> 11) as f32 / (1u64 << 53) as f32
    };
    let n = 3 + (next() * 6.0) as usize;
    let mut out: Vec<TapPoint> = (0..n.min(EXTRA_TAPS)).map(|_| tp(0.05 + 0.9 * next(), -18.0 + 15.0 * next(), next() * 2.0 - 1.0)).collect();
    out.sort_by(|a, b| a.factor.total_cmp(&b.factor));
    out
}

pub enum Action {
    Random,
    ResetPan,
    DeleteAll,
    SpaceEvenly,
    RampUp,
    RampDown,
}

pub fn act(setter: &ParamSetter, p: &RefrainParams, action: Action, seed: u64) {
    let mut taps = capture(p);
    match action {
        Action::Random => taps = random(seed),
        Action::ResetPan => taps.iter_mut().for_each(|t| t.pan = 0.0),
        Action::DeleteAll => taps.clear(),
        Action::SpaceEvenly => {
            taps.sort_by(|a, b| a.factor.total_cmp(&b.factor));
            let n = taps.len() as f32;
            for (k, t) in taps.iter_mut().enumerate() {
                t.factor = (k + 1) as f32 / (n + 1.0);
            }
        }
        Action::RampUp | Action::RampDown => {
            taps.sort_by(|a, b| a.factor.total_cmp(&b.factor));
            let n = taps.len().max(2) as f32 - 1.0;
            let up = matches!(action, Action::RampUp);
            for (k, t) in taps.iter_mut().enumerate() {
                let r = k as f32 / n;
                t.level_db = if up { -24.0 + 24.0 * r } else { -24.0 * r };
            }
        }
    }
    apply(setter, p, &taps);
}
