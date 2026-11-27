//! Built-in waves (the Wave Presets each module offers), the modules' default state, and the
//! Quick Presets of the selection screen.

use super::patch::{Kind, Module, Trigger, LENGTHS};
use super::wave::{Point, PointKind, Wave};

pub struct WavePreset {
    pub category: &'static str,
    pub name: &'static str,
    pub build: fn() -> Wave,
}

const fn wp(category: &'static str, name: &'static str, build: fn() -> Wave) -> WavePreset {
    WavePreset { category, name, build }
}

fn pts(list: &[(f32, f32)]) -> Wave {
    Wave::from_points(list.iter().map(|&(x, y)| Point::new(x, y)).collect())
}

fn with_kind(mut w: Wave, k: PointKind) -> Wave {
    w.set_kind(k, None);
    w
}

/// A sine-like wave from soft points, `cycles` times between `lo` and `hi`, starting at the
/// middle going up.
pub fn sine(lo: f32, hi: f32, cycles: usize) -> Wave {
    let mid = 0.5 * (lo + hi);
    let mut p = vec![Point::new(0.0, mid).with_kind(PointKind::Soft)];
    for c in 0..cycles {
        let w = 1.0 / cycles as f32;
        let x0 = c as f32 * w;
        p.push(Point::new(x0 + 0.25 * w, hi).with_kind(PointKind::Soft));
        p.push(Point::new(x0 + 0.75 * w, lo).with_kind(PointKind::Soft));
    }
    p.push(Point::new(1.0, mid).with_kind(PointKind::Soft));
    Wave::from_points(p)
}

fn triangle(lo: f32, hi: f32, cycles: usize) -> Wave {
    let mut p = vec![Point::new(0.0, lo)];
    for c in 0..cycles {
        let w = 1.0 / cycles as f32;
        p.push(Point::new((c as f32 + 0.5) * w, hi));
        p.push(Point::new((c as f32 + 1.0) * w, lo));
    }
    Wave::from_points(p)
}

fn saw(from: f32, to: f32, cycles: usize, kind: PointKind) -> Wave {
    let mut p = Vec::new();
    for c in 0..cycles {
        let w = 1.0 / cycles as f32;
        p.push(Point::new(c as f32 * w, from).with_kind(kind));
        p.push(Point::new((c + 1) as f32 * w, to).with_kind(kind));
    }
    Wave::from_points(p)
}

/// Steps: one value per equal cell, as hard or medium steps.
pub fn steps(values: &[f32], kind: PointKind) -> Wave {
    let n = values.len().max(1);
    let mut p = Vec::new();
    for (i, &v) in values.iter().enumerate() {
        p.push(Point::new(i as f32 / n as f32, v).with_kind(kind));
        p.push(Point::new((i + 1) as f32 / n as f32, v).with_kind(kind));
    }
    Wave::from_points(p)
}

/// A gate: `pattern` cells on (1) or off (0) at `lo`.
fn gate(pattern: &str, lo: f32) -> Wave {
    let v: Vec<f32> = pattern.chars().filter(|c| !c.is_whitespace()).map(|c| if c == 'x' { 1.0 } else { lo }).collect();
    steps(&v, PointKind::Medium)
}

/// A side chain duck: down to `depth`, back up by `rise` of the cycle with a bend.
fn duck(depth: f32, rise: f32, curve: f32, cycles: usize) -> Wave {
    let mut p = Vec::new();
    for c in 0..cycles {
        let w = 1.0 / cycles as f32;
        let x0 = c as f32 * w;
        p.push(Point::new(x0, depth).with_kind(PointKind::Medium).with_curve(curve));
        p.push(Point::new(x0 + rise * w, 1.0));
        p.push(Point::new(x0 + w, 1.0).with_kind(PointKind::Medium));
    }
    // Steps at every cycle start
    let mut w = Wave::from_points(p);
    w.sanitize();
    w
}

/// A trim envelope: on until `hold`, falling to silence by `end` of the cycle.
fn trim(hold: f32, end: f32, curve: f32) -> Wave {
    Wave::from_points(vec![
        Point::new(0.0, 1.0).with_kind(PointKind::Medium),
        Point::new(hold, 1.0).with_curve(curve),
        Point::new(end, 0.0),
        Point::new(1.0, 0.0).with_kind(PointKind::Medium),
    ])
}

/// Time: every `repeat_every` cells, replay the first cell of the group. A flat line inside a
/// cell keeps the offset constant (normal playback); each repeat steps the offset back by
/// one cell.
fn stutter(cells: usize, repeat_every: usize) -> Wave {
    let mut p = Vec::new();
    for i in 0..cells {
        let g = (i / repeat_every) * repeat_every;
        let y = 1.0 - (i - g) as f32 / cells as f32;
        p.push(Point::new(i as f32 / cells as f32, y));
        p.push(Point::new((i + 1) as f32 / cells as f32, y));
    }
    Wave::from_points(p)
}

fn semis(st: f32) -> f32 {
    0.5 + st / 48.0
}

pub fn wave_presets(kind: Kind) -> Vec<WavePreset> {
    use PointKind::*;
    match kind {
        Kind::Volume => vec![
            wp("Sidechain", "Pump", || duck(0.0, 0.55, 0.35, 1)),
            wp("Sidechain", "Short Pump", || duck(0.0, 0.3, 0.3, 1)),
            wp("Sidechain", "Soft Pump", || duck(0.25, 0.7, 0.5, 1)),
            wp("Sidechain", "Deep Pump", || duck(0.0, 0.8, 0.6, 1)),
            wp("Sidechain", "Double Pump", || duck(0.0, 0.5, 0.35, 2)),
            wp("Sidechain", "Gentle", || duck(0.5, 0.5, 0.2, 1)),
            wp("Trimming", "Short", || trim(0.15, 0.3, 0.4)),
            wp("Trimming", "Medium", || trim(0.3, 0.55, 0.4)),
            wp("Trimming", "Long", || trim(0.5, 0.9, 0.5)),
            wp("Trimming", "Click", || trim(0.03, 0.08, 0.0)),
            wp("Trimming", "Swell", || Wave::from_points(vec![Point::new(0.0, 0.0).with_curve(0.5), Point::new(0.9, 1.0), Point::new(1.0, 0.0).with_kind(Medium)])),
            wp("Rhythmic", "Trance 1", || gate("x.xx x.x. xx.x x.xx", 0.0)),
            wp("Rhythmic", "Trance 2", || gate("xx.x .xx. x.xx .x.x", 0.0)),
            wp("Rhythmic", "Offbeat", || gate(".x.x .x.x .x.x .x.x", 0.0)),
            wp("Rhythmic", "Eighths", || gate("x.x.x.x.x.x.x.x.", 0.0)),
            wp("Rhythmic", "Dotted", || gate("x..x..x..x..x..x", 0.0)),
            wp("Rhythmic", "Half Gate", || gate("x.xx.xx.", 0.3)),
            wp("Basic", "Sine", || sine(0.0, 1.0, 1)),
            wp("Basic", "Triangle", || triangle(0.0, 1.0, 1)),
            wp("Basic", "Saw Down", || saw(1.0, 0.0, 1, Medium)),
            wp("Basic", "Saw Up", || saw(0.0, 1.0, 1, Medium)),
            wp("Basic", "Square", || steps(&[1.0, 0.0], Medium)),
            wp("Basic", "Flat", || Wave::flat(1.0)),
        ],
        Kind::Time => vec![
            wp("Stutter", "1/8 Repeat", || stutter(8, 2)),
            wp("Stutter", "1/16 Repeat", || stutter(16, 4)),
            wp("Stutter", "Triple", || stutter(12, 3)),
            wp("Stutter", "Roll", || stutter(16, 8)),
            wp("Speed", "Half Speed", || pts(&[(0.0, 1.0), (1.0, 0.5)])),
            wp("Speed", "Quarter Speed", || pts(&[(0.0, 1.0), (1.0, 0.25)])),
            wp("Speed", "Half, Then Catch Up", || pts(&[(0.0, 1.0), (0.5, 0.75), (0.5, 1.0), (1.0, 1.0)])),
            wp("Speed", "Reverse", || with_kind(pts(&[(0.0, 1.0), (0.5, 0.0), (0.5, 1.0), (1.0, 0.0)]), Medium)),
            wp("Speed", "Reverse Half", || with_kind(pts(&[(0.0, 1.0), (0.5, 1.0), (1.0, 0.0)]), Medium)),
            wp("Tape", "Tape Stop", || Wave::from_points(vec![Point::new(0.0, 1.0).with_curve(0.45), Point::new(1.0, 0.0)])),
            wp("Tape", "Stop And Start", || Wave::from_points(vec![Point::new(0.0, 1.0).with_curve(0.45), Point::new(0.75, 0.25).with_kind(Medium), Point::new(0.75, 1.0).with_kind(Medium), Point::new(1.0, 1.0)])),
            wp("Tape", "Wow", || sine(0.85, 1.0, 2)),
            wp("Tape", "Scratch", || with_kind(pts(&[(0.0, 1.0), (0.25, 0.85), (0.5, 1.0), (0.625, 0.9), (0.75, 1.0), (1.0, 1.0)]), Soft)),
            wp("Basic", "Flat (Off)", || Wave::flat(1.0)),
        ],
        Kind::Pitch => vec![
            wp("Intervals", "Octave Up", || Wave::flat(semis(12.0))),
            wp("Intervals", "Octave Down", || Wave::flat(semis(-12.0))),
            wp("Intervals", "Fifth Up", || Wave::flat(semis(7.0))),
            wp("Intervals", "Arp 0 7 12 19", || steps(&[semis(0.0), semis(7.0), semis(12.0), semis(19.0)], PointKind::Medium)),
            wp("Intervals", "Arp Down", || steps(&[semis(0.0), semis(-5.0), semis(-12.0), semis(-17.0)], PointKind::Medium)),
            wp("Intervals", "Octave Jumps", || steps(&[semis(0.0), semis(12.0), semis(0.0), semis(-12.0)], PointKind::Medium)),
            wp("FX", "Riser", || Wave::from_points(vec![Point::new(0.0, semis(0.0)).with_curve(0.4), Point::new(1.0, semis(24.0))])),
            wp("FX", "Drop", || Wave::from_points(vec![Point::new(0.0, semis(0.0)).with_curve(-0.4), Point::new(1.0, semis(-24.0))])),
            wp("FX", "Dive Bomb", || Wave::from_points(vec![Point::new(0.0, semis(0.0)), Point::new(0.6, semis(0.0)).with_curve(0.5), Point::new(1.0, semis(-24.0))])),
            wp("FX", "Vibrato", || sine(semis(-0.5), semis(0.5), 8)),
            wp("Basic", "Sine +-12", || sine(semis(-12.0), semis(12.0), 1)),
            wp("Basic", "Saw Up", || saw(semis(0.0), semis(12.0), 1, PointKind::Medium)),
            wp("Basic", "Center", || Wave::flat(0.5)),
        ],
        Kind::Pan => vec![
            wp("Basic", "Sine", || sine(0.0, 1.0, 1)),
            wp("Basic", "Gentle Sine", || sine(0.3, 0.7, 1)),
            wp("Basic", "Triangle", || triangle(0.0, 1.0, 1)),
            wp("Basic", "Left Right", || steps(&[0.0, 1.0], PointKind::Medium)),
            wp("Rhythmic", "Ping Pong 8", || steps(&[0.15, 0.85, 0.15, 0.85, 0.15, 0.85, 0.15, 0.85], PointKind::Medium)),
            wp("Rhythmic", "Circle 16", || steps(&[0.5, 0.75, 1.0, 0.75, 0.5, 0.25, 0.0, 0.25, 0.5, 0.75, 1.0, 0.75, 0.5, 0.25, 0.0, 0.25], PointKind::Medium)),
            wp("Rhythmic", "Scatter", || steps(&[0.5, 0.1, 0.8, 0.35, 0.95, 0.2, 0.6, 0.05], PointKind::Medium)),
            wp("Basic", "Center", || Wave::flat(0.5)),
        ],
        Kind::Width => vec![
            wp("Basic", "Breathe", || sine(0.0, 1.0, 1)),
            wp("Basic", "Riser", || Wave::from_points(vec![Point::new(0.0, 0.0).with_curve(0.3), Point::new(1.0, 1.0)])),
            wp("Basic", "Narrow Down", || Wave::from_points(vec![Point::new(0.0, 1.0).with_curve(-0.3), Point::new(1.0, 0.0)])),
            wp("Rhythmic", "Wide Hits", || gate("x...x...x...x...", 0.5)),
            wp("Rhythmic", "Mono Offbeats", || steps(&[0.5, 0.0, 0.5, 0.0], PointKind::Medium)),
            wp("Basic", "Original", || Wave::flat(0.5)),
            wp("Basic", "Mono", || Wave::flat(0.0)),
            wp("Basic", "Extra Wide", || Wave::flat(0.85)),
        ],
        _ => vec![
            wp("Basic", "Sine", || sine(0.0, 1.0, 1)),
            wp("Basic", "Triangle", || triangle(0.0, 1.0, 1)),
            wp("Basic", "Saw Down", || saw(1.0, 0.0, 1, PointKind::Medium)),
            wp("Basic", "Saw Up", || saw(0.0, 1.0, 1, PointKind::Medium)),
            wp("Basic", "Square", || steps(&[1.0, 0.0], PointKind::Medium)),
            wp("Basic", "Pulse 25%", || steps(&[1.0, 0.0, 0.0, 0.0], PointKind::Medium)),
            wp("Wobble", "Wobble 2", || sine(0.1, 0.9, 2)),
            wp("Wobble", "Wobble 4", || sine(0.1, 0.9, 4)),
            wp("Wobble", "Wobble 3", || sine(0.1, 0.9, 3)),
            wp("Wobble", "Slow To Fast", || Wave::from_points(vec![
                Point::new(0.0, 0.1).with_kind(PointKind::Soft), Point::new(0.25, 0.9).with_kind(PointKind::Soft), Point::new(0.5, 0.1).with_kind(PointKind::Soft),
                Point::new(0.625, 0.9).with_kind(PointKind::Soft), Point::new(0.75, 0.1).with_kind(PointKind::Soft), Point::new(0.8125, 0.9).with_kind(PointKind::Soft),
                Point::new(0.875, 0.1).with_kind(PointKind::Soft), Point::new(0.9375, 0.9).with_kind(PointKind::Soft), Point::new(1.0, 0.1).with_kind(PointKind::Soft),
            ])),
            wp("Rhythmic", "Steps 1", || steps(&[0.9, 0.3, 0.6, 0.2, 0.8, 0.4, 0.7, 0.1], PointKind::Medium)),
            wp("Rhythmic", "Steps 2", || steps(&[0.2, 0.2, 0.9, 0.2, 0.5, 0.2, 0.9, 0.6], PointKind::Medium)),
            wp("Rhythmic", "Hits", || gate("x...x.x.x...x.xx", 0.15)),
            wp("Rhythmic", "Offbeat", || gate(".x.x.x.x", 0.1)),
            wp("Sweeps", "Rise", || Wave::from_points(vec![Point::new(0.0, 0.0).with_curve(0.3), Point::new(1.0, 1.0)])),
            wp("Sweeps", "Fall", || Wave::from_points(vec![Point::new(0.0, 1.0).with_curve(-0.3), Point::new(1.0, 0.0)])),
            wp("Sweeps", "Up And Down", || Wave::from_points(vec![Point::new(0.0, 0.0).with_curve(0.3), Point::new(0.5, 1.0).with_kind(PointKind::Soft).with_curve(-0.3), Point::new(1.0, 0.0)])),
            wp("Sweeps", "Swell", || Wave::from_points(vec![Point::new(0.0, 0.0).with_curve(0.6), Point::new(0.95, 1.0), Point::new(1.0, 0.0).with_kind(PointKind::Medium)])),
            wp("Basic", "Flat Top", || Wave::flat(1.0)),
            wp("Basic", "Flat Middle", || Wave::flat(0.5)),
        ],
    }
}

/// The state a module starts in when added.
pub fn module_defaults(kind: Kind, m: &mut Module) {
    let set_wave = |m: &mut Module, lane: usize, w: Wave| {
        for b in &mut m.bands {
            if let Some(l) = b.lanes.get_mut(lane) {
                l.wave = w.clone();
            }
        }
    };
    match kind {
        Kind::Noise => {
            for b in &mut m.bands {
                b.source = "Tape Hiss".into();
                let l = &mut b.lanes[0];
                l.env.on = true;
                l.env.amount = 0.5;
                l.env.release_ms = 120.0;
            }
        }
        Kind::Reverb => {
            for b in &mut m.bands {
                b.source = "Concert Hall".into();
            }
        }
        Kind::Filter => set_wave(m, 0, sine(0.45, 0.95, 1)),
        Kind::Flow => {
            set_wave(m, 0, sine(0.25, 0.75, 1));
            for b in &mut m.bands {
                b.timing.length = 9; // 4 bars
            }
        }
        Kind::Pan => set_wave(m, 0, sine(0.25, 0.75, 1)),
        Kind::Crush => set_wave(m, 0, Wave::flat(0.6)),
        _ => {}
    }
}

/// Quick Presets offered on the selection screen.
pub fn quick_presets(kind: Kind) -> &'static [&'static str] {
    match kind {
        Kind::Time => &["Half-time"],
        Kind::Volume => &["Sidechain", "Trim"],
        Kind::Reverb => &["Send"],
        _ => &[],
    }
}

/// Applies a Quick Preset to a fresh module.
pub fn apply_quick_preset(kind: Kind, name: &str, m: &mut Module) {
    let quarter = LENGTHS.iter().position(|l| l.1 == "1/4").unwrap_or(5) as u8;
    let half = LENGTHS.iter().position(|l| l.1 == "1/2").unwrap_or(6) as u8;
    for b in &mut m.bands {
        match (kind, name) {
            (Kind::Time, "Half-time") => {
                b.timing.length = half;
                b.lanes[0].wave = pts(&[(0.0, 1.0), (1.0, 0.5)]);
            }
            (Kind::Volume, "Sidechain") => {
                b.timing.length = quarter;
                b.lanes[0].wave = duck(0.0, 0.55, 0.35, 1);
            }
            (Kind::Volume, "Trim") => {
                b.timing.length = quarter;
                b.timing.trigger = Trigger::Audio;
                b.lanes[0].wave = trim(0.3, 0.6, 0.4);
            }
            (Kind::Reverb, "Send") => {
                b.timing.length = quarter;
                b.lanes[0].wave = Wave::from_points(vec![Point::new(0.0, 1.0).with_kind(PointKind::Medium), Point::new(0.2, 1.0), Point::new(0.2, 0.0).with_kind(PointKind::Medium), Point::new(1.0, 0.0)]);
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_preset_builds_a_valid_wave() {
        for k in Kind::ALL {
            for p in wave_presets(k) {
                let w = (p.build)();
                assert!(w.points.len() >= 2, "{}", p.name);
                assert_eq!(w.points[0].x, 0.0);
                assert_eq!(w.points.last().unwrap().x, 1.0);
                let mut t = vec![0.0; 512];
                w.render(&mut t);
                assert!(t.iter().all(|v| (0.0..=1.0).contains(v)), "{}", p.name);
            }
        }
    }

    #[test]
    fn stutter_repeats_the_slice_start() {
        // 8 cells, repeat every 2: cells 0,1 read normally from the cycle start, cell 2 jumps back
        let w = stutter(8, 2);
        assert!((w.raw_at(0.0) - 1.0).abs() < 1e-6);
        assert!((w.raw_at(0.25) - 1.0).abs() < 1e-6, "{}", w.raw_at(0.25));
    }
}
