//! Note segments: the scanned performance cut into notes, each with its own correction, and
//! the correction curve they add up to.
//!
//! Time is counted in hops (as in [`crate::graph`]). After a scan, every voiced stretch is cut
//! into **notes**: each hop is assigned the grid note it belongs to, held through small moves by
//! the Tolerance time (a leap steeper than [`SLOPE_SEMIS_PER_S`] and more than a whole step
//! from the held note counts at once), and runs of
//! the same note become segments. With Vibrato segmentation on, stretches with natural vibrato
//! are judged by their center, so a wide vibrato stays one note, and those notes are marked as
//! having vibrato.
//!
//! **Rendering** walks the track hop by hop like the real-time corrector: within a note the
//! correction closes the gap to its target at the note's Speed; after a change of note it moves
//! at that note's Note Transition; Ratio applies part of it. Notes with detected vibrato keep it
//! (measured around the zero-phase center) and Natural Vibrato scales it; Synthetic Vibrato
//! adds a waveform from the note's start. Drawn curves (pencil and line) replace the
//! correction where they lie.

use crate::graph::{Render, Track};
use crate::grid::{Grid, Resolve};
use crate::vibrato::{shape_value, Shape, VibratoAnalyzer};
use serde::{Deserialize, Serialize};

/// A pitch change steeper than this (semitones per second) moves to the next note at once,
/// whatever the Tolerance.
pub const SLOPE_SEMIS_PER_S: f32 = 30.0;
/// ...when it lands this far from the held note (semitones); smaller slips wait for Tolerance.
const LEAP_SEMIS: f32 = 1.5;
/// Notes shorter than this (seconds) are folded into a neighbor.
const MIN_NOTE_S: f32 = 0.03;
/// Unvoiced gaps shorter than this (hops) don't restart a correction.
const GAP_HOPS: usize = 40;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum SynthShape {
    #[default]
    Sine,
    Triangle,
    Square,
    SawUp,
    SawDown,
}

impl SynthShape {
    pub const ALL: [SynthShape; 5] = [SynthShape::Sine, SynthShape::Triangle, SynthShape::Square, SynthShape::SawUp, SynthShape::SawDown];

    pub fn name(self) -> &'static str {
        match self {
            SynthShape::Sine => "Sine",
            SynthShape::Triangle => "Triangle",
            SynthShape::Square => "Square",
            SynthShape::SawUp => "Saw Up",
            SynthShape::SawDown => "Saw Down",
        }
    }

    fn shape(self) -> Shape {
        match self {
            SynthShape::Sine => Shape::Sine,
            SynthShape::Triangle => Shape::Triangle,
            SynthShape::Square => Shape::Square,
            SynthShape::SawUp => Shape::Saw,
            SynthShape::SawDown => Shape::SawDown,
        }
    }
}

/// A note's correction.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct NoteParams {
    pub speed_ms: f32,
    pub transition_ms: f32,
    /// 0..1
    pub ratio: f32,
    /// Natural vibrato manipulation (on notes where vibrato was detected).
    pub natural_on: bool,
    /// 0..2: 0 flattens, 1 as sung, 2 doubles.
    pub natural_amount: f32,
    pub natural_attack_ms: f32,
    pub synth_on: bool,
    pub synth_shape: SynthShape,
    pub synth_predelay_ms: f32,
    pub synth_rate_hz: f32,
    /// Peak to peak (400 cents swings a whole step either way).
    pub synth_depth_cents: f32,
    pub synth_attack_ms: f32,
}

impl Default for NoteParams {
    fn default() -> Self {
        Self {
            speed_ms: 15.0,
            transition_ms: 120.0,
            ratio: 1.0,
            natural_on: false,
            natural_amount: 1.0,
            natural_attack_ms: 0.0,
            synth_on: false,
            synth_shape: SynthShape::Sine,
            synth_predelay_ms: 0.0,
            synth_rate_hz: 5.0,
            synth_depth_cents: 0.0,
            synth_attack_ms: 0.0,
        }
    }
}

/// How a stretch was cut into notes.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct SegParams {
    pub tolerance_ms: f32,
    pub vibrato: bool,
}

impl Default for SegParams {
    fn default() -> Self {
        Self { tolerance_ms: 40.0, vibrato: false }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Note {
    pub id: u64,
    /// Hops `[start, end)`.
    pub start: i64,
    pub end: i64,
    /// The grid note it sits on.
    pub note: i32,
    /// Target pitch at the start and the end (equal unless slanted with the Curve tool).
    pub pitch_a: f32,
    pub pitch_b: f32,
    pub params: NoteParams,
    pub seg: SegParams,
    /// Natural vibrato was found in it (with Vibrato segmentation on).
    pub vibrato: bool,
}

impl Note {
    pub fn target_at(&self, hop: f64) -> f32 {
        let len = (self.end - self.start - 1).max(1) as f64;
        let f = ((hop - self.start as f64) / len).clamp(0.0, 1.0) as f32;
        self.pitch_a + (self.pitch_b - self.pitch_a) * f
    }

    pub fn len(&self) -> i64 {
        self.end - self.start
    }

    pub fn is_empty(&self) -> bool {
        self.end <= self.start
    }

    /// Moves the target by `semis` (both ends).
    pub fn transpose(&mut self, semis: f32) {
        self.pitch_a += semis;
        self.pitch_b += semis;
    }
}

/// A curve drawn with the pencil or line tool: output pitch at points (hop, MIDI), followed at
/// `speed_ms` (0: exactly).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Drawn {
    pub id: u64,
    pub pts: Vec<(f64, f32)>,
    pub speed_ms: f32,
}

impl Drawn {
    pub fn start(&self) -> f64 {
        self.pts.first().map_or(0.0, |p| p.0)
    }

    pub fn end(&self) -> f64 {
        self.pts.last().map_or(0.0, |p| p.0)
    }

    pub fn at(&self, t: f64) -> Option<f32> {
        let pts = &self.pts;
        if pts.is_empty() || t < pts[0].0 || t > pts[pts.len() - 1].0 {
            return None;
        }
        let i = pts.partition_point(|p| p.0 <= t);
        if i == 0 {
            return Some(pts[0].1);
        }
        if i >= pts.len() {
            return Some(pts[pts.len() - 1].1);
        }
        let (t0, p0) = pts[i - 1];
        let (t1, p1) = pts[i];
        let f = if t1 > t0 { ((t - t0) / (t1 - t0)) as f32 } else { 0.0 };
        Some(p0 + (p1 - p0) * f)
    }
}

/// Which hops of the track have natural vibrato: a steady swing around the center (more than
/// about 12 cents, at 3 to 9 Hz) for at least a few cycles.
pub fn detect_vibrato(track: &Track, hop_s: f32) -> Vec<bool> {
    let n = track.pitch.len();
    let centers = track.centers();
    let mut out = vec![false; n];
    let win = ((0.36 / hop_s).round() as usize).max(8);
    let resid: Vec<f32> = (0..n).map(|i| if track.pitch[i].is_finite() && centers[i].is_finite() { track.pitch[i] - centers[i] } else { f32::NAN }).collect();
    let mut i = 0;
    while i + win <= n {
        let w = &resid[i..i + win];
        if w.iter().all(|v| v.is_finite()) {
            let rms = (w.iter().map(|v| v * v).sum::<f32>() / win as f32).sqrt();
            let crossings = w.windows(2).filter(|p| (p[0] >= 0.0) != (p[1] >= 0.0)).count();
            let rate = crossings as f32 / 2.0 / (win as f32 * hop_s);
            if rms > 0.085 && rms < 1.2 && (3.0..=9.0).contains(&rate) {
                out[i..i + win].iter_mut().for_each(|v| *v = true);
            }
        }
        i += win / 4;
    }
    out
}

/// Voiced stretches of the track within hops `[a, b)` (indices into the track).
fn voiced_runs(track: &Track, a: i64, b: i64) -> Vec<(usize, usize)> {
    let lo = (a - track.start).clamp(0, track.pitch.len() as i64) as usize;
    let hi = (b - track.start).clamp(0, track.pitch.len() as i64) as usize;
    let mut runs = Vec::new();
    let mut i = lo;
    while i < hi {
        if !track.pitch[i].is_finite() {
            i += 1;
            continue;
        }
        let s = i;
        while i < hi && track.pitch[i].is_finite() {
            i += 1;
        }
        runs.push((s, i));
    }
    runs
}

/// Cuts the voiced stretches within hops `[a, b)` into notes.
pub fn segment(track: &Track, vib: &[bool], a: i64, b: i64, grid: &Grid, seg: &SegParams, params: &NoteParams, hop_s: f32, next_id: &mut u64) -> Vec<Note> {
    let min_len = ((MIN_NOTE_S / hop_s).round() as usize).max(2);
    let tol_hops = (seg.tolerance_ms * 0.001 / hop_s).round() as usize;
    let mut out = Vec::new();
    for (s, e) in voiced_runs(track, a, b) {
        // The pitch each hop is judged by: in vibrato, the vibrato analyzer's center, which
        // follows the middle of the swing but jumps with a real note change (a smoothed center
        // would glide through the notes in between)
        let mut analyzer = VibratoAnalyzer::new();
        let reference: Vec<f32> = (s..e)
            .map(|i| {
                let p = track.pitch[i];
                let state = analyzer.step(Some(p), hop_s);
                let in_vib = seg.vibrato && vib.get(i).copied().unwrap_or(false);
                if in_vib && !state.chasing {
                    state.center
                } else {
                    p
                }
            })
            .collect();
        // Assign a grid note to every hop (None: left alone)
        let mut assigned: Vec<Option<i32>> = Vec::with_capacity(e - s);
        let mut current: Option<i32> = None;
        let mut away = 0usize;
        for (k, &r) in reference.iter().enumerate() {
            let cand = match grid.resolve(r) {
                Resolve::Note { note, .. } => Some(note),
                Resolve::Leave => None,
            };
            if k == 0 || current.is_none() {
                current = cand;
                away = 0;
            } else if cand != current {
                away += 1;
                // A steep leap well away from the held note is a new note at once
                let slope = (r - reference[k - 1]).abs() / hop_s;
                let leap = slope > SLOPE_SEMIS_PER_S && current.is_some_and(|c| (r - grid.pitch(c)).abs() > LEAP_SEMIS);
                if away > tol_hops || leap {
                    // The change began where the voice first left: those hops move too
                    let from = k + 1 - away;
                    for v in assigned[from..k].iter_mut() {
                        *v = cand;
                    }
                    current = cand;
                    away = 0;
                }
            } else {
                away = 0;
            }
            assigned.push(current);
        }
        // Runs of one note, with too-short ones folded into the previous (or next) note
        let mut runs: Vec<(usize, usize, Option<i32>)> = Vec::new();
        let mut k = 0;
        while k < assigned.len() {
            let n = assigned[k];
            let st = k;
            while k < assigned.len() && assigned[k] == n {
                k += 1;
            }
            runs.push((st, k, n));
        }
        let mut merged: Vec<(usize, usize, Option<i32>)> = Vec::new();
        for r in runs {
            match merged.last_mut() {
                Some(last) if r.1 - r.0 < min_len && last.2.is_some() => last.1 = r.1,
                Some(last) if last.1 - last.0 < min_len && r.2.is_some() => {
                    *last = (last.0, r.1, r.2);
                }
                _ => merged.push(r),
            }
        }
        // Each border between two notes goes where the sung pitch actually crosses halfway
        // between them (decisions made on the vibrato's center lag or lead the move)
        let window = (0.15 / hop_s).round() as usize;
        for j in 1..merged.len() {
            let (Some(a), Some(b)) = (merged[j - 1].2, merged[j].2) else { continue };
            if merged[j - 1].1 != merged[j].0 || a == b {
                continue;
            }
            let mid = (grid.pitch(a) + grid.pitch(b)) / 2.0;
            let up = b > a;
            let border = merged[j].0;
            let lo = (merged[j - 1].0 + min_len).max(border.saturating_sub(window)).max(1);
            let hi = (merged[j].1.saturating_sub(min_len)).min(border + window);
            let crosses = |k: usize| {
                let (p0, p1) = (track.pitch[s + k - 1], track.pitch[s + k]);
                p0.is_finite() && p1.is_finite() && if up { p0 < mid && p1 >= mid } else { p0 > mid && p1 <= mid }
            };
            if let Some(k) = (lo..=hi).filter(|&k| k < e - s && crosses(k)).min_by_key(|&k| k.abs_diff(border)) {
                merged[j - 1].1 = k;
                merged[j].0 = k;
            }
        }
        for (st, en, n) in merged {
            let Some(n) = n else { continue };
            let vib_hops = (s + st..s + en).filter(|&i| vib.get(i).copied().unwrap_or(false)).count();
            *next_id += 1;
            let pitch = grid.pitch(n);
            out.push(Note {
                id: *next_id,
                start: track.start + (s + st) as i64,
                end: track.start + (s + en) as i64,
                note: n,
                pitch_a: pitch,
                pitch_b: pitch,
                params: *params,
                seg: *seg,
                vibrato: seg.vibrato && vib_hops * 2 > en - st,
            });
        }
    }
    out
}

/// The center of a note's pitch (vibrato filtered out): two zero-phase passes of a 2 Hz
/// one-pole within the note, over its voiced hops (unvoiced ones are bridged).
fn note_center(pitch: &[f32], out: &mut [f32], hop_s: f32) {
    let alpha = 1.0 - (-std::f32::consts::TAU * 2.0 * hop_s).exp();
    let first = pitch.iter().copied().find(|p| p.is_finite());
    let Some(mut last) = first else { return };
    for (o, &p) in out.iter_mut().zip(pitch) {
        if p.is_finite() {
            last = p;
        }
        *o = last;
    }
    for _ in 0..2 {
        let mut y = out[0];
        for v in out.iter_mut() {
            y += (*v - y) * alpha;
            *v = y;
        }
        let mut y = out[out.len() - 1];
        for v in out.iter_mut().rev() {
            y += (*v - y) * alpha;
            *v = y;
        }
    }
}

/// Renders the correction of `notes` and `drawn` over `track`. `notes` must be sorted by start
/// and not overlap.
pub fn render(track: &Track, notes: &[Note], drawn: &[Drawn], hop_s: f32) -> Render {
    let n = track.pitch.len();
    let mut r = Render { start: track.start, change: vec![0.0; n], formant: vec![0.0; n], output: vec![f32::NAN; n] };
    if n == 0 {
        return r;
    }
    // Vibrato notes are measured around their own center: smoothed within the note only, so the
    // jump into a neighbouring note never leaks into it
    let mut centers = vec![f32::NAN; n];
    for nt in notes.iter().filter(|nt| nt.vibrato) {
        let a = (nt.start - track.start).clamp(0, n as i64) as usize;
        let b = (nt.end - track.start).clamp(0, n as i64) as usize;
        if a < b {
            note_center(&track.pitch[a..b], &mut centers[a..b], hop_s);
        }
    }
    let mut corr = 0.0f32;
    let mut gap = GAP_HOPS + 1;
    let mut prev: Option<u64> = None;
    let mut since_switch = f32::MAX;
    let mut k = 0usize;
    let mut drawn_out: Option<(u64, f32)> = None;
    for i in 0..n {
        let hop = track.start + i as i64;
        let t = hop as f64;
        let p = track.pitch[i];
        while k < notes.len() && notes[k].end <= hop {
            k += 1;
        }
        let note = notes.get(k).filter(|nt| nt.start <= hop && hop < nt.end);
        if !p.is_finite() {
            gap += 1;
            if gap > GAP_HOPS {
                corr = 0.0;
                prev = None;
                drawn_out = None;
            }
            continue;
        }
        gap = 0;
        // A drawn curve wins where it lies
        if let Some(d) = drawn.iter().rev().find(|d| d.at(t).is_some()) {
            let goal = d.at(t).unwrap_or(p);
            let y = match drawn_out {
                Some((id, y)) if id == d.id && d.speed_ms > 0.0 => y + (goal - y) * (1.0 - (-hop_s / (d.speed_ms * 0.001 / 3.0)).exp()),
                _ => goal,
            };
            drawn_out = Some((d.id, y));
            corr = y - p;
            r.change[i] = y - p;
            r.output[i] = y;
            continue;
        }
        drawn_out = None;
        let Some(nt) = note else {
            // Between notes (a left-alone stretch): the correction lets go
            corr *= (-hop_s / 0.02).exp();
            r.change[i] = corr;
            r.output[i] = p + corr;
            prev = None;
            continue;
        };
        let np = &nt.params;
        if prev != Some(nt.id) {
            since_switch = if prev.is_some() { 0.0 } else { f32::MAX };
            prev = Some(nt.id);
        } else {
            since_switch = (since_switch + hop_s).min(1e6);
        }
        let center = if centers[i].is_finite() { centers[i] } else { p };
        let keep_vib = nt.vibrato;
        let reference = if keep_vib { center } else { p };
        let target = nt.target_at(t);
        let goal = (target - reference) * np.ratio.clamp(0.0, 1.0);
        let speed = (np.speed_ms * 0.001).max(1e-4);
        let trans = (np.transition_ms * 0.001).max(1e-4);
        let w = if since_switch < trans { 1.0 } else if since_switch == f32::MAX { 0.0 } else { (-(since_switch - trans) / (0.3 * trans)).exp() };
        let time = (speed.ln() + (trans.ln() - speed.ln()) * w).exp();
        let tau = time / 3.0;
        if since_switch == f32::MAX && hop == nt.start && speed <= 0.002 {
            corr = goal;
        } else {
            corr += (goal - corr) * (1.0 - (-hop_s / tau).exp());
        }
        let into = (hop - nt.start) as f32 * hop_s;
        let mut out = p + corr;
        if keep_vib && np.natural_on {
            let env = if np.natural_attack_ms > 0.0 { (into / (np.natural_attack_ms * 0.001)).min(1.0) } else { 1.0 };
            let amount = 1.0 + (np.natural_amount - 1.0) * env;
            out += (amount - 1.0) * (p - center);
        }
        if np.synth_on && np.synth_depth_cents > 0.0 {
            let pre = np.synth_predelay_ms * 0.001;
            if into >= pre {
                let since = into - pre;
                let env = if np.synth_attack_ms > 0.0 { (since / (np.synth_attack_ms * 0.001)).min(1.0) } else { 1.0 };
                let phase = since * np.synth_rate_hz;
                out += shape_value(np.synth_shape.shape(), phase) * env * np.synth_depth_cents / 200.0;
            }
        }
        r.change[i] = out - p;
        r.output[i] = out;
    }
    r
}

// ---- Editing --------------------------------------------------------------------------------

/// Keeps notes sorted and drops empty ones.
pub fn tidy(notes: &mut Vec<Note>) {
    notes.retain(|n| !n.is_empty());
    notes.sort_by_key(|n| n.start);
}

/// Splits the note covering `hop` there. Returns the new (right) note's id.
pub fn slice(notes: &mut Vec<Note>, hop: i64, next_id: &mut u64) -> Option<u64> {
    let i = notes.iter().position(|n| n.start < hop && hop < n.end)?;
    if hop - notes[i].start < 2 || notes[i].end - hop < 2 {
        return None;
    }
    let mut right = notes[i].clone();
    let at = notes[i].target_at(hop as f64);
    *next_id += 1;
    right.id = *next_id;
    right.start = hop;
    right.pitch_a = at;
    notes[i].end = hop;
    notes[i].pitch_b = at;
    notes.insert(i + 1, right);
    Some(*next_id)
}

/// Joins note `id` to the next note when they touch: the joined note takes the next note's
/// target. Returns the joined note's id.
pub fn merge_next(notes: &mut Vec<Note>, id: u64) -> Option<u64> {
    let i = notes.iter().position(|n| n.id == id)?;
    let j = i + 1;
    if j >= notes.len() || notes[j].start != notes[i].end {
        return None;
    }
    let next = notes.remove(j);
    let n = &mut notes[i];
    n.end = next.end;
    n.note = next.note;
    n.pitch_a = next.pitch_a;
    n.pitch_b = next.pitch_b;
    n.vibrato |= next.vibrato;
    Some(n.id)
}

/// Brings every note in `ids` to the target of note `to`, joining those that touch. Returns the
/// ids left.
pub fn merge_selection(notes: &mut Vec<Note>, ids: &[u64], to: u64) -> Vec<u64> {
    let Some(t) = notes.iter().find(|n| n.id == to).map(|n| (n.note, n.pitch_a, n.pitch_b)) else { return ids.to_vec() };
    for n in notes.iter_mut().filter(|n| ids.contains(&n.id)) {
        n.note = t.0;
        n.pitch_a = t.1;
        n.pitch_b = t.2;
    }
    let mut i = 0;
    while i + 1 < notes.len() {
        let (a, b) = (&notes[i], &notes[i + 1]);
        if ids.contains(&a.id) && ids.contains(&b.id) && a.end == b.start {
            let b = notes.remove(i + 1);
            notes[i].end = b.end;
            notes[i].vibrato |= b.vibrato;
        } else {
            i += 1;
        }
    }
    notes.iter().filter(|n| ids.contains(&n.id) || n.id == to).map(|n| n.id).collect()
}

/// Moves the border between note `id` and the touching note on side `right` to `hop` (Trim).
/// Only between touching notes (no unvoiced gap). Returns whether it moved.
pub fn trim(notes: &mut [Note], id: u64, right: bool, hop: i64) -> bool {
    let Some(i) = notes.iter().position(|n| n.id == id) else { return false };
    if right {
        let j = i + 1;
        if j >= notes.len() || notes[j].start != notes[i].end {
            return false;
        }
        let h = hop.clamp(notes[i].start + 2, notes[j].end - 2);
        notes[i].end = h;
        notes[j].start = h;
    } else {
        if i == 0 || notes[i - 1].end != notes[i].start {
            return false;
        }
        let h = hop.clamp(notes[i - 1].start + 2, notes[i].end - 2);
        notes[i - 1].end = h;
        notes[i].start = h;
    }
    true
}

// ---- MIDI export ----------------------------------------------------------------------------

fn vlq(mut v: u32, out: &mut Vec<u8>) {
    let mut bytes = [0u8; 5];
    let mut k = 0;
    loop {
        bytes[k] = (v & 0x7f) as u8;
        v >>= 7;
        k += 1;
        if v == 0 {
            break;
        }
    }
    for j in (0..k).rev() {
        out.push(bytes[j] | if j > 0 { 0x80 } else { 0 });
    }
}

/// A standard MIDI file (format 0) of the corrected notes, with the correction's contour as
/// pitch bend (±2 semitones: 0 = -200 cents, 16383 = +200). `origin` is the hop at the start of
/// the file; `hop_s` seconds per hop.
pub fn export_midi(notes: &[Note], render: &Render, origin: i64, hop_s: f32, tempo_bpm: f32) -> Vec<u8> {
    const PPQ: u16 = 960;
    let tempo = tempo_bpm.clamp(20.0, 400.0);
    let ticks_per_hop = hop_s as f64 * tempo as f64 / 60.0 * PPQ as f64;
    let tick = |hop: f64| ((hop - origin as f64).max(0.0) * ticks_per_hop).round() as u32;
    // (tick, order, bytes): note offs before bends before note ons at the same tick
    let mut events: Vec<(u32, u8, [u8; 3])> = Vec::new();
    for n in notes {
        let key = n.note.clamp(0, 127) as u8;
        let mut last_bend = None;
        for h in n.start..n.end {
            let i = h - render.start;
            if i < 0 || i as usize >= render.output.len() {
                continue;
            }
            let o = render.output[i as usize];
            if !o.is_finite() || (h - n.start) % 3 != 0 {
                continue;
            }
            let cents = ((o - key as f32) * 100.0).clamp(-200.0, 200.0);
            let v = (((cents + 200.0) / 400.0) * 16383.0).round() as u16;
            if last_bend.is_none_or(|b: u16| b.abs_diff(v) > 8) {
                last_bend = Some(v);
                events.push((tick(h as f64), 1, [0xE0, (v & 0x7f) as u8, (v >> 7) as u8]));
            }
        }
        events.push((tick(n.start as f64), 2, [0x90, key, 100]));
        events.push((tick(n.end as f64), 0, [0x80, key, 0]));
    }
    // Centered bend at the end
    let end = notes.iter().map(|n| tick(n.end as f64)).max().unwrap_or(0);
    events.push((end, 1, [0xE0, 0x00, 0x40]));
    events.sort_by_key(|e| (e.0, e.1));
    let mut trk = Vec::new();
    // Tempo
    let us = (60_000_000.0 / tempo) as u32;
    trk.extend_from_slice(&[0x00, 0xFF, 0x51, 0x03, (us >> 16) as u8, (us >> 8) as u8, us as u8]);
    let mut now = 0u32;
    for (t, _, b) in events {
        vlq(t - now, &mut trk);
        now = t;
        trk.extend_from_slice(&b);
    }
    trk.extend_from_slice(&[0x00, 0xFF, 0x2F, 0x00]);
    let mut f = Vec::with_capacity(trk.len() + 22);
    f.extend_from_slice(b"MThd");
    f.extend_from_slice(&6u32.to_be_bytes());
    f.extend_from_slice(&0u16.to_be_bytes());
    f.extend_from_slice(&1u16.to_be_bytes());
    f.extend_from_slice(&PPQ.to_be_bytes());
    f.extend_from_slice(b"MTrk");
    f.extend_from_slice(&(trk.len() as u32).to_be_bytes());
    f.extend_from_slice(&trk);
    f
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::grid::ScaleState;

    const HOP_S: f32 = 0.003;

    fn track(f: impl Fn(f32) -> Option<f32>, seconds: f32) -> Track {
        let mut t = Track::default();
        for i in 0..(seconds / HOP_S) as i64 {
            t.write(i, f(i as f32 * HOP_S), -0.5, 0.5);
        }
        t
    }

    fn seg_all(t: &Track, seg: SegParams) -> Vec<Note> {
        let vib = detect_vibrato(t, HOP_S);
        let mut id = 0;
        segment(t, &vib, t.start, t.end(), &Grid::default(), &seg, &NoteParams::default(), HOP_S, &mut id)
    }

    #[test]
    fn steps_become_notes() {
        let t = track(|s| Some(if s < 0.5 { 57.2 } else { 60.1 }), 1.0);
        let notes = seg_all(&t, SegParams::default());
        assert_eq!(notes.len(), 2, "{notes:?}");
        assert_eq!((notes[0].note, notes[1].note), (57, 60));
        assert!((notes[1].start as f32 * HOP_S - 0.5).abs() < 0.01);
    }

    #[test]
    fn tolerance_ignores_short_slips() {
        // A 30 ms slip to A# inside a held A
        let t = track(|s| Some(if (0.4..0.43).contains(&s) { 58.0 } else { 57.0 }), 1.0);
        assert_eq!(seg_all(&t, SegParams { tolerance_ms: 60.0, vibrato: false }).len(), 1);
        assert!(seg_all(&t, SegParams { tolerance_ms: 0.0, vibrato: false }).len() >= 2);
    }

    #[test]
    fn vibrato_segmentation_keeps_a_wide_vibrato_as_one_note() {
        let t = track(|s| Some(57.2 + 0.6 * (std::f32::consts::TAU * 5.5 * s).sin()), 2.0);
        let plain = seg_all(&t, SegParams { tolerance_ms: 0.0, vibrato: false });
        let vib = seg_all(&t, SegParams { tolerance_ms: 0.0, vibrato: true });
        assert!(plain.len() > 4, "{}", plain.len());
        assert!(vib.len() <= 2, "{vib:?}");
        assert!(vib.iter().any(|n| n.vibrato && n.note == 57));
    }

    #[test]
    fn rendering_pulls_notes_in_and_keeps_detected_vibrato() {
        let t = track(|_| Some(57.3), 1.0);
        let notes = seg_all(&t, SegParams::default());
        let r = render(&t, &notes, &[], HOP_S);
        let last = r.output[r.output.len() - 1];
        assert!((last - 57.0).abs() < 1e-3, "{last}");
        // A vibrato note keeps its swing around the target; Natural at 0 flattens it
        let v = track(|s| Some(57.2 + 0.5 * (std::f32::consts::TAU * 5.5 * s).sin()), 2.0);
        let mut notes = seg_all(&v, SegParams { tolerance_ms: 40.0, vibrato: true });
        let r = render(&v, &notes, &[], HOP_S);
        let tail = &r.output[300..600];
        let (lo, hi) = tail.iter().fold((f32::MAX, f32::MIN), |(a, b), &o| (a.min(o), b.max(o)));
        assert!(((lo + hi) / 2.0 - 57.0).abs() < 0.1 && hi - lo > 0.7, "{lo} {hi}");
        for n in &mut notes {
            n.params.natural_on = true;
            n.params.natural_amount = 0.0;
        }
        let r = render(&v, &notes, &[], HOP_S);
        let worst = r.output[300..600].iter().map(|o| (o - 57.0).abs()).fold(0.0f32, f32::max);
        assert!(worst < 0.1, "{worst}");
    }

    #[test]
    fn vibrato_notes_do_not_overshoot_at_a_note_change() {
        // A sung step from A to C, both with vibrato: the corrected line must not swing past
        // either note around the change
        let f = |s: f32| Some(if s < 1.0 { 57.2 } else { 60.2 } + 0.25 * (std::f32::consts::TAU * 5.5 * s).sin());
        let t = track(f, 2.0);
        let notes = seg_all(&t, SegParams { tolerance_ms: 40.0, vibrato: true });
        assert!(notes.iter().all(|n| n.vibrato), "{notes:?}");
        let r = render(&t, &notes, &[], HOP_S);
        let (lo, hi) = r.output.iter().filter(|o| o.is_finite()).fold((f32::MAX, f32::MIN), |(a, b), &o| (a.min(o), b.max(o)));
        assert_eq!(notes.len(), 2, "{notes:?}");
        assert!(lo > 57.0 - 0.45 && hi < 60.0 + 0.45, "{lo}..{hi}");
    }

    #[test]
    fn transitions_and_ratio() {
        let t = track(|s| Some(if s < 0.5 { 57.0 } else { 59.0 }), 1.0);
        let mut notes = seg_all(&t, SegParams::default());
        // A slow transition into the second note can't follow a clean step any slower than
        // the singer: the output is the voice, already on B
        let r = render(&t, &notes, &[], HOP_S);
        assert!((r.output[(0.52 / HOP_S) as usize] - 59.0).abs() < 0.05);
        // Moving the second note up a semitone: reached at the note's transition speed
        notes[1].transpose(1.0);
        notes[1].params.transition_ms = 200.0;
        let r = render(&t, &notes, &[], HOP_S);
        let early = r.output[(0.53 / HOP_S) as usize];
        let late = r.output[(0.9 / HOP_S) as usize];
        assert!(early < 59.6 && (late - 60.0).abs() < 0.02, "{early} {late}");
        notes[1].params.ratio = 0.5;
        let r = render(&t, &notes, &[], HOP_S);
        assert!((r.output[(0.95 / HOP_S) as usize] - 59.5).abs() < 0.02);
    }

    #[test]
    fn synthetic_vibrato_after_its_predelay() {
        let t = track(|_| Some(57.0), 1.5);
        let mut notes = seg_all(&t, SegParams::default());
        notes[0].params.synth_on = true;
        notes[0].params.synth_depth_cents = 100.0;
        notes[0].params.synth_predelay_ms = 300.0;
        let r = render(&t, &notes, &[], HOP_S);
        let early = r.output[..(0.25 / HOP_S) as usize].iter().map(|o| (o - 57.0).abs()).fold(0.0f32, f32::max);
        let late = r.output[(0.6 / HOP_S) as usize..].iter().map(|o| (o - 57.0).abs()).fold(0.0f32, f32::max);
        assert!(early < 1e-3 && (late - 0.5).abs() < 0.02, "{early} {late}");
    }

    #[test]
    fn drawn_curves_replace_the_correction() {
        let t = track(|_| Some(57.2), 1.0);
        let notes = seg_all(&t, SegParams::default());
        let d = Drawn { id: 99, pts: vec![(100.0, 62.0), (200.0, 64.0)], speed_ms: 0.0 };
        let r = render(&t, &notes, &[d], HOP_S);
        assert!((r.output[150] - 63.0).abs() < 1e-3);
        assert!((r.output[250] - 57.0).abs() < 0.05);
    }

    #[test]
    fn slice_merge_and_trim() {
        let t = track(|s| Some(if s < 0.5 { 57.0 } else { 59.0 }), 1.0);
        let mut notes = seg_all(&t, SegParams::default());
        let mut id = 100;
        let first = notes[0].id;
        let new = slice(&mut notes, 80, &mut id).unwrap();
        assert_eq!(notes.len(), 3);
        notes[1].transpose(2.0);
        // Merge the first into the (moved) second: it takes the second's target
        assert_eq!(merge_next(&mut notes, first), Some(first));
        assert_eq!(notes.len(), 2);
        assert_eq!(notes[0].pitch_a, 59.0);
        assert!(notes.iter().all(|n| n.id != new));
        let border = notes[0].end;
        assert!(trim(&mut notes, first, true, border - 20));
        assert_eq!(notes[0].end, border - 20);
        assert_eq!(notes[1].start, border - 20);
    }

    #[test]
    fn midi_export_is_a_valid_file() {
        let t = track(|s| Some(if s < 0.5 { 57.3 } else { 60.0 }), 1.0);
        let notes = seg_all(&t, SegParams::default());
        let r = render(&t, &notes, &[], HOP_S);
        let f = export_midi(&notes, &r, 0, HOP_S, 120.0);
        assert_eq!(&f[..4], b"MThd");
        assert_eq!(&f[14..18], b"MTrk");
        let len = u32::from_be_bytes([f[18], f[19], f[20], f[21]]) as usize;
        assert_eq!(f.len(), 22 + len);
        assert_eq!(&f[f.len() - 3..], &[0xFF, 0x2F, 0x00]);
        // Both notes are in it
        assert!(f.windows(2).any(|w| w == [0x90, 57]) && f.windows(2).any(|w| w == [0x90, 60]));
    }

    #[test]
    fn scale_changes_retarget() {
        // In C major, a voice on C# goes to the nearer legal note
        let t = track(|_| Some(61.3), 0.5);
        let vib = detect_vibrato(&t, HOP_S);
        let mut id = 0;
        let g = ScaleState::from_preset(0, 2).grid();
        let notes = segment(&t, &vib, 0, t.end(), &g, &SegParams::default(), &NoteParams::default(), HOP_S, &mut id);
        assert_eq!(notes[0].note, 62);
    }
}
