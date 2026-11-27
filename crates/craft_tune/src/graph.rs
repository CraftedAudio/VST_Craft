//! Graph mode: the tracked pitch of a performance, the correction objects drawn over it, and
//! the correction they add up to.
//!
//! Time is counted in *hops* (3 ms steps) from the start of the host's timeline, so tracked
//! data and objects stay where they belong in the song. The tracked pitch is the cleaned line
//! the tuner hears ([`crate::tuner::Tuner`] with High Quality alignment), one value per hop.
//!
//! **Objects** set a target pitch over a stretch of time: a **Note** holds one pitch, a
//! **Curve** follows any contour, a **Line** joins anchor points with straight segments. Each
//! has its own Retune Speed, Vibrato and Formant.
//!
//! **Rendering** works out, for every hop, how far the voice is moved. The singer's vibrato is
//! measured around a smoothed center (looking both ways, since the whole take is known); the
//! object's Vibrato scales it; the correction then closes the gap to the object's target at the
//! object's Retune Speed, exactly as Auto mode does. At 0 ms the output sits on the object; at
//! slower speeds more of the performance comes through.

use crate::correct::{CorrectSettings, Corrector};
use crate::notes::Targets;
use crate::vibrato::VibratoAnalyzer;
use serde::{Deserialize, Serialize};

/// Unvoiced gaps shorter than this (hops) don't restart a correction.
const GAP_HOPS: usize = 40;
/// Corner of the center's smoothing (Hz): well below vibrato rates.
const CENTER_HZ: f32 = 2.0;

/// The tracked performance: pitch (MIDI, NaN where unvoiced or untracked) and the waveform's
/// low and high peak per hop.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Track {
    pub start: i64,
    pub pitch: Vec<f32>,
    pub lo: Vec<f32>,
    pub hi: Vec<f32>,
    /// Hops that have been tracked (some may be unvoiced).
    pub tracked: Vec<bool>,
}

impl Track {
    pub fn is_empty(&self) -> bool {
        self.pitch.is_empty()
    }

    /// One past the last hop.
    pub fn end(&self) -> i64 {
        self.start + self.pitch.len() as i64
    }

    /// Makes room for `hop` (extending either way).
    fn reach(&mut self, hop: i64) {
        if self.pitch.is_empty() {
            self.start = hop;
        }
        if hop < self.start {
            let n = (self.start - hop) as usize;
            self.pitch.splice(0..0, std::iter::repeat_n(f32::NAN, n));
            self.lo.splice(0..0, std::iter::repeat_n(0.0, n));
            self.hi.splice(0..0, std::iter::repeat_n(0.0, n));
            self.tracked.splice(0..0, std::iter::repeat_n(false, n));
            self.start = hop;
        }
        let need = (hop - self.start + 1) as usize;
        if need > self.pitch.len() {
            self.pitch.resize(need, f32::NAN);
            self.lo.resize(need, 0.0);
            self.hi.resize(need, 0.0);
            self.tracked.resize(need, false);
        }
    }

    /// Records one hop.
    pub fn write(&mut self, hop: i64, pitch: Option<f32>, lo: f32, hi: f32) {
        self.reach(hop);
        let i = (hop - self.start) as usize;
        self.pitch[i] = pitch.unwrap_or(f32::NAN);
        self.lo[i] = lo;
        self.hi[i] = hi;
        self.tracked[i] = true;
    }

    pub fn pitch_at(&self, hop: i64) -> Option<f32> {
        let i = hop - self.start;
        if i < 0 || i as usize >= self.pitch.len() {
            return None;
        }
        let p = self.pitch[i as usize];
        p.is_finite().then_some(p)
    }

    /// The center of the voice (vibrato filtered out) at every hop: a zero-phase low-pass
    /// within each voiced stretch (two one-pole passes forward, two backward, around 2 Hz), so
    /// a 5 Hz vibrato leaves well under a cent of ripple.
    pub fn centers(&self) -> Vec<f32> {
        let n = self.pitch.len();
        let mut out = vec![f32::NAN; n];
        // The pole for about 2 Hz at the hop rate (3 ms)
        let alpha = 1.0 - (-std::f32::consts::TAU * CENTER_HZ * 0.003).exp();
        let mut i = 0;
        while i < n {
            if !self.pitch[i].is_finite() {
                i += 1;
                continue;
            }
            let a = i;
            while i < n && self.pitch[i].is_finite() {
                i += 1;
            }
            let run = &mut out[a..i];
            run.copy_from_slice(&self.pitch[a..i]);
            for _ in 0..2 {
                let mut y = run[0];
                for v in run.iter_mut() {
                    y += (*v - y) * alpha;
                    *v = y;
                }
                let mut y = run[run.len() - 1];
                for v in run.iter_mut().rev() {
                    y += (*v - y) * alpha;
                    *v = y;
                }
            }
        }
        out
    }

    /// Erases the hops in `[a, b)` (re-tracking).
    pub fn clear_range(&mut self, a: i64, b: i64) {
        for h in a.max(self.start)..b.min(self.end()) {
            let i = (h - self.start) as usize;
            self.pitch[i] = f32::NAN;
            self.tracked[i] = false;
            self.lo[i] = 0.0;
            self.hi[i] = 0.0;
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum Shape {
    Note { pitch: f32 },
    /// (hop, pitch) points, in time order.
    Curve { pts: Vec<(f64, f32)> },
    Line { pts: Vec<(f64, f32)> },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Object {
    pub id: u64,
    pub start: f64,
    pub end: f64,
    pub shape: Shape,
    pub retune_ms: f32,
    /// -1 removes the singer's vibrato, 0 keeps it, 1 doubles it.
    pub vibrato: f32,
    /// Formant shift (semitones).
    pub formant: f32,
}

fn interp(pts: &[(f64, f32)], t: f64) -> Option<f32> {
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

impl Object {
    pub fn is_note(&self) -> bool {
        matches!(self.shape, Shape::Note { .. })
    }

    /// The target pitch at hop `t`, if the object covers it.
    pub fn target_at(&self, t: f64) -> Option<f32> {
        if t < self.start || t > self.end {
            return None;
        }
        match &self.shape {
            Shape::Note { pitch } => Some(*pitch),
            Shape::Curve { pts } | Shape::Line { pts } => interp(pts, t),
        }
    }

    /// Moves the object by `dt` hops and `dp` semitones.
    pub fn shift(&mut self, dt: f64, dp: f32) {
        self.start += dt;
        self.end += dt;
        match &mut self.shape {
            Shape::Note { pitch } => *pitch += dp,
            Shape::Curve { pts } | Shape::Line { pts } => {
                for p in pts.iter_mut() {
                    p.0 += dt;
                    p.1 += dp;
                }
            }
        }
    }

    /// Splits at hop `t` (inside the object): self keeps the left part, the right part is
    /// returned with id `new_id`.
    pub fn split(&mut self, t: f64, new_id: u64) -> Option<Object> {
        if t <= self.start + 1.0 || t >= self.end - 1.0 {
            return None;
        }
        let mut right = self.clone();
        right.id = new_id;
        right.start = t;
        self.end = t;
        if let (Shape::Curve { pts } | Shape::Line { pts }, Shape::Curve { pts: rp } | Shape::Line { pts: rp }) = (&mut self.shape, &mut right.shape) {
            let at = interp(pts, t).unwrap_or(0.0);
            pts.retain(|p| p.0 < t);
            pts.push((t, at));
            rp.retain(|p| p.0 > t);
            rp.insert(0, (t, at));
        }
        Some(right)
    }

    /// The lowest and highest target pitch.
    pub fn pitch_range(&self) -> (f32, f32) {
        match &self.shape {
            Shape::Note { pitch } => (*pitch, *pitch),
            Shape::Curve { pts } | Shape::Line { pts } => pts.iter().fold((f32::MAX, f32::MIN), |(a, b), p| (a.min(p.1), b.max(p.1))),
        }
    }
}

/// The correction a set of objects makes, per hop from `start`.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Render {
    pub start: i64,
    /// The pitch change applied (semitones, 0 where no object).
    pub change: Vec<f32>,
    /// Formant shift (semitones).
    pub formant: Vec<f32>,
    /// The output pitch where an object applies (NaN elsewhere).
    pub output: Vec<f32>,
}

impl Render {
    /// The change and formant at a (fractional) hop, interpolated; zero outside.
    pub fn at(&self, hop: f64) -> (f32, f32) {
        let x = hop - self.start as f64;
        if x < 0.0 || self.change.is_empty() {
            return (0.0, 0.0);
        }
        let i = x.floor() as usize;
        if i + 1 >= self.change.len() {
            return if i < self.change.len() { (self.change[i], self.formant[i]) } else { (0.0, 0.0) };
        }
        let f = (x - i as f64) as f32;
        (self.change[i] + (self.change[i + 1] - self.change[i]) * f, self.formant[i] + (self.formant[i + 1] - self.formant[i]) * f)
    }
}

/// Renders `objects` over the tracked `track` (`hop_s` seconds per hop).
pub fn render(track: &Track, objects: &[Object], hop_s: f32) -> Render {
    let n = track.pitch.len();
    let mut r = Render { start: track.start, change: vec![0.0; n], formant: vec![0.0; n], output: vec![f32::NAN; n] };
    if n == 0 || objects.is_empty() {
        return r;
    }
    let centers = track.centers();
    let mut order: Vec<&Object> = objects.iter().collect();
    order.sort_by(|a, b| a.start.total_cmp(&b.start));
    let mut corr = 0.0f32;
    let mut gap = GAP_HOPS + 1;
    let mut current: Option<u64> = None;
    let mut k = 0;
    for i in 0..n {
        let t = (track.start + i as i64) as f64;
        // The object covering this hop: the latest one to have started
        while k < order.len() && order[k].end < t {
            k += 1;
        }
        let obj = order[k..].iter().take_while(|o| o.start <= t).filter(|o| o.end >= t).last().copied();
        let p = track.pitch[i];
        let Some(o) = obj.filter(|_| p.is_finite()) else {
            gap += 1;
            if gap > GAP_HOPS || obj.is_none() {
                corr = 0.0;
                current = None;
            }
            continue;
        };
        gap = 0;
        let target = o.target_at(t).unwrap_or(p);
        let center = if centers[i].is_finite() { centers[i] } else { p };
        let modified = center + (1.0 + o.vibrato) * (p - center);
        let goal = target - modified;
        if current != Some(o.id) && current.is_none() {
            // A correction starting from nothing begins where the voice is
            corr = if o.retune_ms <= 0.0 { goal } else { 0.0 };
        }
        current = Some(o.id);
        if o.retune_ms <= 0.0 {
            corr = goal;
        } else {
            let tau = o.retune_ms * 0.001 / 3.0;
            corr += (goal - corr) * (1.0 - (-hop_s / tau).exp());
        }
        let out = modified + corr;
        r.change[i] = out - p;
        r.formant[i] = o.formant;
        r.output[i] = out;
    }
    r
}

/// Default Retune Speeds for new objects (ms).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Defaults {
    pub note_ms: f32,
    pub curve_ms: f32,
    pub line_ms: f32,
}

impl Default for Defaults {
    fn default() -> Self {
        Self { note_ms: 20.0, curve_ms: 0.0, line_ms: 0.0 }
    }
}

/// Voiced stretches of the track within `[a, b)` (hop indices into the track).
fn voiced_runs(track: &Track, a: i64, b: i64, min_len: usize) -> Vec<(usize, usize)> {
    let lo = a.saturating_sub(track.start).clamp(0, track.pitch.len() as i64) as usize;
    let hi = b.saturating_sub(track.start).clamp(0, track.pitch.len() as i64) as usize;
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
        if i - s >= min_len {
            runs.push((s, i));
        }
    }
    runs
}

/// Curves that follow the tracked pitch within `[a, b)`.
pub fn curves_from_audio(track: &Track, a: i64, b: i64, d: &Defaults, next_id: &mut u64) -> Vec<Object> {
    let mut out = Vec::new();
    for (s, e) in voiced_runs(track, a, b, 6) {
        let mut pts: Vec<(f64, f32)> = (s..e).step_by(2).map(|i| ((track.start + i as i64) as f64, track.pitch[i])).collect();
        let last = ((track.start + e as i64 - 1) as f64, track.pitch[e - 1]);
        if pts.last().map(|p| p.0) != Some(last.0) {
            pts.push(last);
        }
        *next_id += 1;
        out.push(Object { id: *next_id, start: pts[0].0, end: last.0, shape: Shape::Curve { pts }, retune_ms: d.curve_ms, vibrato: 0.0, formant: 0.0 });
    }
    out
}

/// Curves that reproduce what Auto mode would do with `settings` and `targets`.
pub fn curves_from_auto(track: &Track, a: i64, b: i64, settings: &CorrectSettings, targets: &Targets, hop_s: f32, next_id: &mut u64) -> Vec<Object> {
    let mut out = Vec::new();
    for (s, e) in voiced_runs(track, a, b, 6) {
        let mut analyzer = VibratoAnalyzer::new();
        let mut corrector = Corrector::new();
        let mut pts = Vec::with_capacity((e - s) / 2 + 2);
        for i in s..e {
            let p = track.pitch[i];
            let v = analyzer.step(Some(p), hop_s);
            let c = corrector.step(Some(p), &v, targets, settings, hop_s);
            if (i - s) % 2 == 0 || i + 1 == e {
                pts.push(((track.start + i as i64) as f64, c.output));
            }
        }
        *next_id += 1;
        let (st, en) = (pts[0].0, pts[pts.len() - 1].0);
        out.push(Object { id: *next_id, start: st, end: en, shape: Shape::Curve { pts }, retune_ms: 0.0, vibrato: 0.0, formant: 0.0 });
    }
    out
}

/// Notes found in the tracked pitch within `[a, b)`. `density` (0..1) is how readily a change
/// of pitch starts a new note; each note lands on the nearest target of `targets`.
pub fn notes_from_audio(track: &Track, a: i64, b: i64, density: f32, targets: &Targets, d: &Defaults, hop_s: f32, next_id: &mut u64) -> Vec<Object> {
    let density = density.clamp(0.0, 1.0);
    // Semitones away from the note's running center that start a new note, and how long the
    // voice has to stay there
    let threshold = 1.1 - 0.75 * density;
    let hold = ((0.09 - 0.06 * density) / hop_s).round().max(2.0) as usize;
    let min_len = (0.05 / hop_s).round() as usize;
    let centers = track.centers();
    let mut out = Vec::new();
    for (s, e) in voiced_runs(track, a, b, min_len.max(4)) {
        let mut seg_start = s;
        let mut sum = 0.0f64;
        let mut count = 0usize;
        let mut away = 0usize;
        let mut close = |from: usize, to: usize, sum: f64, count: usize, out: &mut Vec<Object>| {
            if to - from < min_len || count == 0 {
                return;
            }
            let mean = (sum / count as f64) as f32;
            let pitch = targets.nearest(mean).map_or(mean.round(), |(n, _)| n as f32);
            *next_id += 1;
            out.push(Object {
                id: *next_id,
                start: (track.start + from as i64) as f64,
                end: (track.start + to as i64 - 1) as f64,
                shape: Shape::Note { pitch },
                retune_ms: d.note_ms,
                vibrato: 0.0,
                formant: 0.0,
            });
        };
        let mut i = s;
        while i < e {
            let c = if centers[i].is_finite() { centers[i] } else { track.pitch[i] };
            let mean = if count > 0 { (sum / count as f64) as f32 } else { c };
            if count > 0 && (c - mean).abs() > threshold {
                away += 1;
                if away >= hold {
                    let split = i + 1 - away;
                    close(seg_start, split, sum, count, &mut out);
                    seg_start = split;
                    sum = 0.0;
                    count = 0;
                    away = 0;
                    i = split;
                    continue;
                }
            } else {
                away = 0;
            }
            sum += c as f64;
            count += 1;
            i += 1;
        }
        close(seg_start, e, sum, count, &mut out);
    }
    out
}

/// A MIDI note recorded while tracking (hops).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct MidiNote {
    pub start: f64,
    pub end: f64,
    pub note: u8,
}

/// Notes from the MIDI recorded within `[a, b)`.
pub fn notes_from_midi(midi: &[MidiNote], a: i64, b: i64, d: &Defaults, next_id: &mut u64) -> Vec<Object> {
    midi.iter()
        .filter(|m| m.end > a as f64 && m.start < b as f64 && m.end > m.start)
        .map(|m| {
            *next_id += 1;
            Object { id: *next_id, start: m.start.max(a as f64), end: m.end.min(b as f64), shape: Shape::Note { pitch: m.note as f32 }, retune_ms: d.note_ms, vibrato: 0.0, formant: 0.0 }
        })
        .collect()
}

// ---- Compact storage ----------------------------------------------------------------------

const B64: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

pub fn b64_encode(bytes: &[u8]) -> String {
    let mut s = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for c in bytes.chunks(3) {
        let n = (c[0] as u32) << 16 | (*c.get(1).unwrap_or(&0) as u32) << 8 | *c.get(2).unwrap_or(&0) as u32;
        s.push(B64[(n >> 18) as usize & 63] as char);
        s.push(B64[(n >> 12) as usize & 63] as char);
        s.push(if c.len() > 1 { B64[(n >> 6) as usize & 63] as char } else { '=' });
        s.push(if c.len() > 2 { B64[n as usize & 63] as char } else { '=' });
    }
    s
}

pub fn b64_decode(s: &str) -> Vec<u8> {
    let val = |c: u8| B64.iter().position(|&b| b == c).map(|v| v as u32);
    let bytes: Vec<u8> = s.bytes().filter(|c| !c.is_ascii_whitespace()).collect();
    let mut out = Vec::with_capacity(bytes.len() / 4 * 3);
    for c in bytes.chunks(4) {
        if c.len() < 4 {
            break;
        }
        let v: Vec<Option<u32>> = c.iter().map(|&b| if b == b'=' { None } else { val(b) }).collect();
        let n = v.iter().take(4).fold(0u32, |acc, x| acc << 6 | x.unwrap_or(0));
        out.push((n >> 16) as u8);
        if v[2].is_some() {
            out.push((n >> 8) as u8);
        }
        if v[3].is_some() {
            out.push(n as u8);
        }
    }
    out
}

/// The track in a compact, saveable form: pitch as cents (i16, MIN = unvoiced), peaks as i8,
/// tracked flags as bits.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct PackedTrack {
    pub start: i64,
    pub len: usize,
    pub pitch: String,
    pub peaks: String,
    pub tracked: String,
}

impl Track {
    pub fn pack(&self) -> PackedTrack {
        let mut pitch = Vec::with_capacity(self.pitch.len() * 2);
        for &p in &self.pitch {
            let v: i16 = if p.is_finite() { (p * 100.0).round().clamp(-32767.0, 32767.0) as i16 } else { i16::MIN };
            pitch.extend_from_slice(&v.to_le_bytes());
        }
        let mut peaks = Vec::with_capacity(self.pitch.len() * 2);
        for (lo, hi) in self.lo.iter().zip(&self.hi) {
            peaks.push((lo.clamp(-1.0, 1.0) * 127.0).round() as i8 as u8);
            peaks.push((hi.clamp(-1.0, 1.0) * 127.0).round() as i8 as u8);
        }
        let mut bits = vec![0u8; self.tracked.len().div_ceil(8)];
        for (i, &t) in self.tracked.iter().enumerate() {
            if t {
                bits[i / 8] |= 1 << (i % 8);
            }
        }
        PackedTrack { start: self.start, len: self.pitch.len(), pitch: b64_encode(&pitch), peaks: b64_encode(&peaks), tracked: b64_encode(&bits) }
    }

    pub fn unpack(p: &PackedTrack) -> Self {
        let pb = b64_decode(&p.pitch);
        let kb = b64_decode(&p.peaks);
        let tb = b64_decode(&p.tracked);
        let n = p.len.min(pb.len() / 2);
        let pitch = (0..n)
            .map(|i| {
                let v = i16::from_le_bytes([pb[2 * i], pb[2 * i + 1]]);
                if v == i16::MIN { f32::NAN } else { v as f32 / 100.0 }
            })
            .collect();
        let peak = |i: usize| kb.get(i).map_or(0.0, |&b| b as i8 as f32 / 127.0);
        Track {
            start: p.start,
            pitch,
            lo: (0..n).map(|i| peak(2 * i)).collect(),
            hi: (0..n).map(|i| peak(2 * i + 1)).collect(),
            tracked: (0..n).map(|i| tb.get(i / 8).is_some_and(|b| b & (1 << (i % 8)) != 0)).collect(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::notes::{Override, Scale};

    const HOP_S: f32 = 0.003;

    fn track_of(f: impl Fn(f32) -> Option<f32>, seconds: f32) -> Track {
        let mut t = Track::default();
        for i in 0..(seconds / HOP_S) as i64 {
            t.write(1000 + i, f(i as f32 * HOP_S), -0.5, 0.5);
        }
        t
    }

    fn note(id: u64, start: f64, end: f64, pitch: f32, retune_ms: f32, vibrato: f32) -> Object {
        Object { id, start, end, shape: Shape::Note { pitch }, retune_ms, vibrato, formant: 0.0 }
    }

    #[test]
    fn a_note_at_zero_speed_flattens_the_voice_onto_it() {
        let t = track_of(|s| Some(57.3 + 0.3 * (std::f32::consts::TAU * 5.0 * s).sin()), 1.0);
        let o = note(1, 1000.0, 1300.0, 57.0, 0.0, 0.0);
        let r = render(&t, &[o], HOP_S);
        for i in 0..300 {
            assert!((r.output[i] - 57.0).abs() < 1e-4, "{i}: {}", r.output[i]);
        }
        // Outside the note nothing changes
        assert_eq!(r.change[320], 0.0);
    }

    #[test]
    fn retune_speed_and_vibrato_per_object() {
        let t = track_of(|s| Some(57.3 + 0.3 * (std::f32::consts::TAU * 5.0 * s).sin()), 2.0);
        // Slow retune: centered on the note, vibrato kept
        let r = render(&t, &[note(1, 1000.0, 1666.0, 57.0, 150.0, 0.0)], HOP_S);
        let tail = &r.output[300..600];
        let mean = tail.iter().sum::<f32>() / tail.len() as f32;
        let (lo, hi) = tail.iter().fold((f32::MAX, f32::MIN), |(a, b), &x| (a.min(x), b.max(x)));
        assert!((mean - 57.0).abs() < 0.06, "{mean}");
        assert!(hi - lo > 0.35, "{lo}..{hi}");
        // Vibrato -100 % at the same speed: flat
        let r = render(&t, &[note(1, 1000.0, 1666.0, 57.0, 150.0, -1.0)], HOP_S);
        let (lo, hi) = r.output[300..600].iter().fold((f32::MAX, f32::MIN), |(a, b), &x| (a.min(x), b.max(x)));
        assert!(hi - lo < 0.08, "{lo}..{hi}");
    }

    #[test]
    fn curves_follow_their_points() {
        let t = track_of(|_| Some(60.0), 0.5);
        let c = Object { id: 1, start: 1000.0, end: 1100.0, shape: Shape::Curve { pts: vec![(1000.0, 60.0), (1100.0, 62.0)] }, retune_ms: 0.0, vibrato: 0.0, formant: 0.0 };
        let r = render(&t, &[c], HOP_S);
        assert!((r.output[50] - 61.0).abs() < 1e-3);
        assert!((r.change[100] - 2.0).abs() < 1e-3);
    }

    #[test]
    fn notes_from_audio_find_the_melody() {
        // A3, C4, B3 with vibrato, 30 cents off each
        let t = track_of(
            |s| {
                let base = if s < 0.5 { 57.3 } else if s < 1.0 { 60.25 } else { 58.8 };
                (s % 0.5 > 0.03).then_some(base + 0.2 * (std::f32::consts::TAU * 5.5 * s).sin())
            },
            1.5,
        );
        let targets = Targets::from_scale(0, Scale::Chromatic, |_| Override::Scale);
        let mut id = 0;
        let notes = notes_from_audio(&t, i64::MIN, i64::MAX, 0.5, &targets, &Defaults::default(), HOP_S, &mut id);
        let pitches: Vec<f32> = notes.iter().map(|o| if let Shape::Note { pitch } = o.shape { pitch } else { 0.0 }).collect();
        assert_eq!(pitches, vec![57.0, 60.0, 59.0], "{notes:?}");
    }

    #[test]
    fn density_splits_a_slide_into_more_notes() {
        // A slow two-semitone glide within one breath
        let t = track_of(|s| Some(57.0 + 2.0 * (s / 1.0).min(1.0)), 1.2);
        let targets = Targets::from_scale(0, Scale::Chromatic, |_| Override::Scale);
        let count = |d: f32| {
            let mut id = 0;
            notes_from_audio(&t, i64::MIN, i64::MAX, d, &targets, &Defaults::default(), HOP_S, &mut id).len()
        };
        assert!(count(1.0) > count(0.0), "{} vs {}", count(1.0), count(0.0));
    }

    #[test]
    fn curves_from_auto_match_auto_mode() {
        let t = track_of(|_| Some(57.35), 0.5);
        let targets = Targets::from_scale(0, Scale::Chromatic, |_| Override::Scale);
        let s = CorrectSettings { retune_s: 0.0, preserve_vibrato: false, ..Default::default() };
        let mut id = 0;
        let c = curves_from_auto(&t, i64::MIN, i64::MAX, &s, &targets, HOP_S, &mut id);
        assert_eq!(c.len(), 1);
        assert!((c[0].target_at(1100.0).unwrap() - 57.0).abs() < 1e-3);
    }

    #[test]
    fn split_and_shift() {
        let mut c = Object { id: 1, start: 0.0, end: 100.0, shape: Shape::Line { pts: vec![(0.0, 60.0), (100.0, 64.0)] }, retune_ms: 0.0, vibrato: 0.0, formant: 0.0 };
        let r = c.split(50.0, 2).unwrap();
        assert_eq!(c.end, 50.0);
        assert!((c.target_at(50.0).unwrap() - 62.0).abs() < 1e-4);
        assert!((r.target_at(50.0).unwrap() - 62.0).abs() < 1e-4);
        let mut n = note(3, 0.0, 10.0, 60.0, 0.0, 0.0);
        n.shift(5.0, 0.5);
        assert_eq!((n.start, n.end, n.target_at(6.0)), (5.0, 15.0, Some(60.5)));
    }

    #[test]
    fn packing_round_trips() {
        let t = track_of(|s| (s > 0.1).then_some(57.0 + s), 0.5);
        let back = Track::unpack(&t.pack());
        assert_eq!(back.start, t.start);
        assert_eq!(back.pitch.len(), t.pitch.len());
        for (a, b) in back.pitch.iter().zip(&t.pitch) {
            assert!((a.is_nan() && b.is_nan()) || (a - b).abs() < 0.006);
        }
        assert_eq!(back.tracked, t.tracked);
        assert!((back.hi[10] - 0.5).abs() < 0.01);
        assert_eq!(b64_decode(&b64_encode(b"hello!?")), b"hello!?");
    }
}
