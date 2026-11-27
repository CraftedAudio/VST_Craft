//! B-Pitch's document: the scanned pitch, the notes cut from it and their corrections, the
//! curves drawn over it, and the settings new scans start with. It is saved with the project
//! (pitch packed compactly). No audio is kept: the correction is applied to the track as it
//! plays.

use craft_tune::graph::{PackedTrack, Track};
use craft_tune::grid::Grid;
use craft_tune::segment::{self, detect_vibrato, Drawn, Note, NoteParams, SegParams};
use serde::{Deserialize, Serialize};
use std::sync::atomic::{AtomicU64, Ordering};

static VERSIONS: AtomicU64 = AtomicU64::new(1);

/// A version number no other document state has had.
pub fn fresh_version() -> u64 {
    VERSIONS.fetch_add(1, Ordering::Relaxed)
}

/// How many undo steps are kept.
pub const UNDO_DEPTH: usize = 32;

#[derive(Debug, Clone)]
pub struct TuneDoc {
    /// Samples per hop when scanned (0: nothing scanned yet).
    pub hop: u32,
    pub track: Track,
    /// Sorted by start, never overlapping.
    pub notes: Vec<Note>,
    pub drawn: Vec<Drawn>,
    /// What new scans are corrected with (and what's shown with nothing selected).
    pub new_params: NoteParams,
    pub new_seg: SegParams,
    pub next_id: u64,
    /// The reference pitch (Hz) the track was scanned with (0: nothing scanned).
    pub scan_ref_hz: f32,
    /// Changes whenever anything that affects the correction changes (not saved).
    pub version: u64,
}

impl Default for TuneDoc {
    fn default() -> Self {
        Self { hop: 0, track: Track::default(), notes: Vec::new(), drawn: Vec::new(), new_params: NoteParams::default(), new_seg: SegParams::default(), next_id: 0, scan_ref_hz: 0.0, version: fresh_version() }
    }
}

#[derive(Serialize, Deserialize)]
#[serde(default)]
struct Saved {
    hop: u32,
    track: PackedTrack,
    notes: Vec<Note>,
    drawn: Vec<Drawn>,
    new_params: NoteParams,
    new_seg: SegParams,
    next_id: u64,
    scan_ref_hz: f32,
}

impl Default for Saved {
    fn default() -> Self {
        let d = TuneDoc::default();
        Self { hop: 0, track: PackedTrack::default(), notes: Vec::new(), drawn: Vec::new(), new_params: d.new_params, new_seg: d.new_seg, next_id: 0, scan_ref_hz: 0.0 }
    }
}

impl Serialize for TuneDoc {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        Saved {
            hop: self.hop,
            track: self.track.pack(),
            notes: self.notes.clone(),
            drawn: self.drawn.clone(),
            new_params: self.new_params,
            new_seg: self.new_seg,
            next_id: self.next_id,
            scan_ref_hz: self.scan_ref_hz,
        }
        .serialize(s)
    }
}

impl<'de> Deserialize<'de> for TuneDoc {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let s = Saved::deserialize(d)?;
        Ok(TuneDoc { hop: s.hop, track: Track::unpack(&s.track), notes: s.notes, drawn: s.drawn, new_params: s.new_params, new_seg: s.new_seg, next_id: s.next_id, scan_ref_hz: s.scan_ref_hz, version: fresh_version() })
    }
}

impl TuneDoc {
    pub fn touch(&mut self) {
        self.version = fresh_version();
    }

    pub fn hop_s(&self, sr: f32) -> f32 {
        self.hop.max(1) as f32 / sr.max(1.0)
    }

    /// Cuts the voiced stretches within `[a, b)` that no note covers yet into notes (with the
    /// new-scan settings). Returns the new notes' ids.
    pub fn segment_uncovered(&mut self, grid: &Grid, a: i64, b: i64, hop_s: f32) -> Vec<u64> {
        let a = a.max(self.track.start);
        let b = b.min(self.track.end());
        if a >= b {
            return Vec::new();
        }
        // Gaps between the notes overlapping the span
        let mut spans = Vec::new();
        let mut from = a;
        for n in self.notes.iter().filter(|n| n.end > a && n.start < b) {
            if n.start > from {
                spans.push((from, n.start));
            }
            from = from.max(n.end);
        }
        if from < b {
            spans.push((from, b));
        }
        if spans.is_empty() {
            return Vec::new();
        }
        let hop_vib = detect_vibrato(&self.track, hop_s);
        let mut ids = Vec::new();
        for (s, e) in spans {
            let new = segment::segment(&self.track, &hop_vib, s, e, grid, &self.new_seg, &self.new_params, hop_s, &mut self.next_id);
            ids.extend(new.iter().map(|n| n.id));
            self.notes.extend(new);
        }
        segment::tidy(&mut self.notes);
        self.touch();
        ids
    }

    /// The hops `[a, b)` covered by the notes `ids`.
    pub fn span_of(&self, ids: &[u64]) -> Option<(i64, i64)> {
        let sel: Vec<&Note> = self.notes.iter().filter(|n| ids.contains(&n.id)).collect();
        let a = sel.iter().map(|n| n.start).min()?;
        let b = sel.iter().map(|n| n.end).max()?;
        Some((a, b))
    }

    /// Cuts the span of the notes `ids` into notes again with `seg` on `grid`, keeping the
    /// first note's correction. Returns the new notes' ids.
    pub fn resegment(&mut self, ids: &[u64], grid: &Grid, seg: SegParams, hop_s: f32) -> Vec<u64> {
        let Some((a, b)) = self.span_of(ids) else { return Vec::new() };
        let params = self.notes.iter().find(|n| ids.contains(&n.id)).map_or(self.new_params, |n| n.params);
        self.notes.retain(|n| !(n.start >= a && n.end <= b));
        let vib = detect_vibrato(&self.track, hop_s);
        let new = segment::segment(&self.track, &vib, a, b, grid, &seg, &params, hop_s, &mut self.next_id);
        // Keep anything a partly overlapping note still covers
        let ids: Vec<u64> = new.iter().filter(|n| !self.notes.iter().any(|o| o.start < n.end && n.start < o.end)).map(|n| n.id).collect();
        self.notes.extend(new.into_iter().filter(|n| ids.contains(&n.id)));
        segment::tidy(&mut self.notes);
        self.touch();
        ids
    }

    /// Clear Selection: the notes `ids` and everything scanned under them are erased, so the
    /// next playback scans it again. Returns the span cleared.
    pub fn clear(&mut self, ids: &[u64], drawn: &[u64]) -> Option<(i64, i64)> {
        let note_span = self.span_of(ids);
        let drawn_span = self.drawn.iter().filter(|d| drawn.contains(&d.id)).fold(None, |acc: Option<(i64, i64)>, d| {
            let (s, e) = (d.start().floor() as i64, d.end().ceil() as i64 + 1);
            Some(acc.map_or((s, e), |(a, b)| (a.min(s), b.max(e))))
        });
        let (a, b) = match (note_span, drawn_span) {
            (Some(x), Some(y)) => (x.0.min(y.0), x.1.max(y.1)),
            (Some(x), None) | (None, Some(x)) => x,
            (None, None) => return None,
        };
        self.notes.retain(|n| n.end <= a || n.start >= b);
        self.drawn.retain(|d| d.end() < a as f64 || d.start() >= b as f64);
        self.track.clear_range(a, b);
        self.touch();
        Some((a, b))
    }

    /// Erases everything scanned.
    pub fn clear_all(&mut self) {
        self.track = Track::default();
        self.notes.clear();
        self.drawn.clear();
        self.scan_ref_hz = 0.0;
        self.touch();
    }
}

/// A step that can be undone: the notes and curves before it, and the scanned pitch of any span
/// it erased.
#[derive(Debug, Clone)]
pub struct Snapshot {
    pub label: String,
    notes: Vec<Note>,
    drawn: Vec<Drawn>,
    /// (first hop, pitch, tracked) of an erased span.
    track: Option<(i64, Vec<f32>, Vec<bool>)>,
}

fn grab(doc: &TuneDoc, label: &str, span: Option<(i64, i64)>) -> Snapshot {
    let track = span.map(|(a, b)| {
        let t = &doc.track;
        let lo = (a - t.start).clamp(0, t.pitch.len() as i64) as usize;
        let hi = (b - t.start).clamp(0, t.pitch.len() as i64) as usize;
        (t.start + lo as i64, t.pitch[lo..hi].to_vec(), t.tracked[lo..hi].to_vec())
    });
    Snapshot { label: label.to_owned(), notes: doc.notes.clone(), drawn: doc.drawn.clone(), track }
}

fn restore(doc: &mut TuneDoc, s: &Snapshot) {
    doc.notes = s.notes.clone();
    doc.drawn = s.drawn.clone();
    if let Some((start, pitch, tracked)) = &s.track {
        for (k, (&p, &t)) in pitch.iter().zip(tracked).enumerate() {
            let h = start + k as i64;
            let i = h - doc.track.start;
            if i >= 0 && (i as usize) < doc.track.pitch.len() {
                doc.track.pitch[i as usize] = p;
                doc.track.tracked[i as usize] = t;
            }
        }
    }
    doc.touch();
}

/// The graph's undo and redo history (32 steps).
#[derive(Debug, Default)]
pub struct History {
    undo: Vec<Snapshot>,
    redo: Vec<Snapshot>,
}

impl History {
    /// Call before an edit. `span` is the stretch of scanned pitch the edit erases, if any.
    pub fn record(&mut self, doc: &TuneDoc, label: &str, span: Option<(i64, i64)>) {
        self.undo.push(grab(doc, label, span));
        if self.undo.len() > UNDO_DEPTH {
            self.undo.remove(0);
        }
        self.redo.clear();
    }

    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }

    /// Labels, most recent first.
    pub fn undo_labels(&self) -> Vec<String> {
        self.undo.iter().rev().map(|s| s.label.clone()).collect()
    }

    pub fn redo_labels(&self) -> Vec<String> {
        self.redo.iter().rev().map(|s| s.label.clone()).collect()
    }

    /// Undoes `steps` steps.
    pub fn undo(&mut self, doc: &mut TuneDoc, steps: usize) {
        for _ in 0..steps {
            let Some(s) = self.undo.pop() else { break };
            let span = s.track.as_ref().map(|(a, p, _)| (*a, *a + p.len() as i64));
            self.redo.push(grab(doc, &s.label, span));
            restore(doc, &s);
        }
    }

    pub fn redo(&mut self, doc: &mut TuneDoc, steps: usize) {
        for _ in 0..steps {
            let Some(s) = self.redo.pop() else { break };
            let span = s.track.as_ref().map(|(a, p, _)| (*a, *a + p.len() as i64));
            self.undo.push(grab(doc, &s.label, span));
            restore(doc, &s);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const HOP_S: f32 = 0.003;

    fn scanned(seconds: f32) -> TuneDoc {
        let mut d = TuneDoc { hop: 144, ..Default::default() };
        for i in 0..(seconds / HOP_S) as i64 {
            let t = i as f32 * HOP_S;
            let p = if (t % 1.0) < 0.8 { Some(if t < 1.0 { 57.2 } else { 60.1 }) } else { None };
            d.track.write(i, p, -0.3, 0.3);
        }
        d
    }

    #[test]
    fn scans_are_segmented_once() {
        let mut d = scanned(2.0);
        let g = Grid::default();
        // The first phrase and the silence after it (the worker always cuts at a silence)
        let ids = d.segment_uncovered(&g, 0, 300, HOP_S);
        assert_eq!(ids.len(), 1);
        // Scanning on: only the new stretch is cut
        let more = d.segment_uncovered(&g, 0, d.track.end(), HOP_S);
        assert_eq!(more.len(), 1);
        assert_eq!(d.notes.len(), 2);
        assert_eq!((d.notes[0].note, d.notes[1].note), (57, 60));
    }

    #[test]
    fn clearing_and_undo_bring_the_scan_back() {
        let mut d = scanned(2.0);
        let g = Grid::default();
        d.segment_uncovered(&g, 0, d.track.end(), HOP_S);
        let mut h = History::default();
        let first = d.notes[0].id;
        let span = d.span_of(&[first]);
        h.record(&d, "Clear", span);
        d.clear(&[first], &[]);
        assert_eq!(d.notes.len(), 1);
        assert!(d.track.pitch_at(100).is_none() && !d.track.tracked[100]);
        h.undo(&mut d, 1);
        assert_eq!(d.notes.len(), 2);
        assert!(d.track.pitch_at(100).is_some() && d.track.tracked[100]);
        h.redo(&mut d, 1);
        assert_eq!(d.notes.len(), 1);
        assert!(d.track.pitch_at(100).is_none());
    }

    #[test]
    fn the_document_round_trips() {
        let mut d = scanned(1.0);
        d.segment_uncovered(&Grid::default(), 0, d.track.end(), HOP_S);
        d.notes[0].params.speed_ms = 42.0;
        let json = serde_json::to_string(&d).unwrap();
        let back: TuneDoc = serde_json::from_str(&json).unwrap();
        assert_eq!(back.notes, d.notes);
        assert_eq!(back.track.pitch.len(), d.track.pitch.len());
        assert!((back.track.pitch[10] - 57.2).abs() < 0.01);
    }

    #[test]
    fn resegmenting_a_selection_with_new_tolerance() {
        let mut d = TuneDoc { hop: 144, ..Default::default() };
        // A held A with a short slip to A#
        for i in 0..300 {
            let t = i as f32 * HOP_S;
            d.track.write(i, Some(if (0.4..0.43).contains(&t) { 58.0 } else { 57.0 }), 0.0, 0.0);
        }
        d.new_seg = SegParams { tolerance_ms: 0.0, vibrato: false };
        d.segment_uncovered(&Grid::default(), 0, 300, HOP_S);
        assert!(d.notes.len() >= 2);
        let ids: Vec<u64> = d.notes.iter().map(|n| n.id).collect();
        let new = d.resegment(&ids, &Grid::default(), SegParams { tolerance_ms: 60.0, vibrato: false }, HOP_S);
        assert_eq!(new.len(), 1);
        assert_eq!(d.notes.len(), 1);
        assert_eq!(d.notes[0].seg.tolerance_ms, 60.0);
    }
}
