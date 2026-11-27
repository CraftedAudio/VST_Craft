//! The session model: what each track (instance) and the session as a whole store. Every
//! instance saves its own track with the project, plus a copy of the global settings. Times are
//! in seconds on the host's timeline.

use serde::{Deserialize, Serialize};

/// Tracks one session handles.
pub const MAX_TRACKS: usize = 16;
/// Reference groups.
pub const MAX_REFS: u8 = 4;

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Default, Hash)]
pub enum Algorithm {
    #[default]
    A,
    B,
}

impl Algorithm {
    pub fn label(self) -> &'static str {
        match self {
            Algorithm::A => "TimeWarp A",
            Algorithm::B => "TimeWarp B",
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Default, Hash)]
pub enum PitchMode {
    #[default]
    Absolute,
    IgnoreVibrato,
}

impl PitchMode {
    pub fn label(self) -> &'static str {
        match self {
            PitchMode::Absolute => "Absolute",
            PitchMode::IgnoreVibrato => "Absolute, Ignore Vibrato",
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Default, Hash)]
pub enum Denoise {
    #[default]
    Auto,
    Off,
    On,
}

impl Denoise {
    pub fn label(self) -> &'static str {
        match self {
            Denoise::Auto => "Auto",
            Denoise::Off => "Off",
            Denoise::On => "On",
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Default, Hash)]
pub enum Role {
    Ref,
    #[default]
    Sync,
}

/// A stretch of the timeline (seconds).
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]
pub struct Span {
    pub start: f64,
    pub end: f64,
}

impl Span {
    pub fn new(a: f64, b: f64) -> Self {
        Self { start: a.min(b), end: a.max(b) }
    }

    pub fn contains(&self, t: f64) -> bool {
        t >= self.start && t < self.end
    }

    pub fn len(&self) -> f64 {
        self.end - self.start
    }
}

/// A sync marker: the take's moment `src` plays at `at` (it was created at `home`), blending
/// back over `left` and `right` seconds.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]
pub struct Marker {
    pub id: u64,
    pub src: f64,
    pub at: f64,
    pub home: f64,
    pub left: f64,
    pub right: f64,
}

/// The default border either side of a marker moved `moved` seconds from where it was made.
pub fn marker_border(moved: f64) -> f64 {
    breakers_dsp::stack::warp::marker_border((moved * breakers_dsp::stack::FRAME_RATE as f64) as f32) as f64 / breakers_dsp::stack::FRAME_RATE as f64
}

/// The settings of one region of a sync track (between splits).
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]
#[serde(default)]
pub struct Region {
    /// Time and pitch tightness, 0..100 (multiplied with the track's and the global ones).
    pub time: f32,
    pub pitch: f32,
    /// None follows the track's TimeWarp.
    pub warp: Option<Algorithm>,
    /// Added to the track's transpose and formant (cents).
    pub transpose: f32,
    pub formant: f32,
    /// Transpose and formant edited in cents instead of semitones.
    pub fine: bool,
}

impl Default for Region {
    fn default() -> Self {
        Self { time: 100.0, pitch: 100.0, warp: None, transpose: 0.0, formant: 0.0, fine: false }
    }
}

/// One track: an instance of the plugin on a DAW track.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(default)]
pub struct TrackState {
    /// Identifies the track within the session.
    pub uid: u64,
    pub name: String,
    /// The user renamed it: the DAW's track name no longer replaces it.
    pub name_edited: bool,
    /// Position in the track view.
    pub order: u32,
    pub role: Role,
    /// REF tracks: their group 1..=4. Sync tracks: the group they follow, 0 for none.
    pub group: u8,
    pub capture: bool,
    /// The capture file's name (without extension), and where its first sample sits.
    pub capture_id: String,
    pub capture_start: f64,
    /// Processing on (the track list's bypass button).
    pub on: bool,
    pub visible: bool,
    pub solo: bool,
    pub mute: bool,
    pub level_db: f32,
    pub denoise: Denoise,
    pub overlay: bool,
    pub time_on: bool,
    pub time: f32,
    pub pitch_on: bool,
    pub pitch: f32,
    /// Track transpose and formant (cents).
    pub transpose: f32,
    pub formant: f32,
    pub fine: bool,
    pub warp: Algorithm,
    pub pitch_mode: PitchMode,
    /// REF: stretches left out of the matching. Sync: stretches left unprocessed.
    pub ignore: Vec<Span>,
    pub bypass: Vec<Span>,
    /// Sync: region boundaries (sorted) and one more region than boundaries.
    pub splits: Vec<f64>,
    pub regions: Vec<Region>,
    pub markers: Vec<Marker>,
    /// Lane height (points) and waveform zoom.
    pub height: f32,
    pub wave_zoom: f32,
}

impl Default for TrackState {
    fn default() -> Self {
        Self {
            uid: 0,
            name: String::new(),
            name_edited: false,
            order: 0,
            role: Role::Sync,
            group: 0,
            capture: true,
            capture_id: String::new(),
            capture_start: 0.0,
            on: true,
            visible: true,
            solo: false,
            mute: false,
            level_db: 0.0,
            denoise: Denoise::Auto,
            overlay: false,
            time_on: true,
            time: 100.0,
            pitch_on: true,
            pitch: 100.0,
            transpose: 0.0,
            formant: 0.0,
            fine: false,
            warp: Algorithm::A,
            pitch_mode: PitchMode::Absolute,
            ignore: Vec::new(),
            bypass: Vec::new(),
            splits: Vec::new(),
            regions: vec![Region::default()],
            markers: Vec::new(),
            height: 84.0,
            wave_zoom: 1.0,
        }
    }
}

impl TrackState {
    pub fn is_ref(&self) -> bool {
        self.role == Role::Ref
    }

    /// Keeps the regions consistent with the splits (after loading or editing).
    pub fn normalize(&mut self) {
        self.splits.sort_by(|a, b| a.total_cmp(b));
        self.splits.dedup_by(|a, b| (*a - *b).abs() < 1e-4);
        self.regions.resize(self.splits.len() + 1, self.regions.last().copied().unwrap_or_default());
        self.group = match self.role {
            Role::Ref => self.group.clamp(1, MAX_REFS),
            Role::Sync => self.group.min(MAX_REFS),
        };
        self.time = self.time.clamp(0.0, 100.0);
        self.pitch = self.pitch.clamp(0.0, 100.0);
        self.height = self.height.clamp(44.0, 400.0);
        self.wave_zoom = self.wave_zoom.clamp(0.25, 8.0);
    }

    /// The region at time `t`.
    pub fn region_index(&self, t: f64) -> usize {
        self.splits.iter().filter(|s| **s <= t).count()
    }

    /// Where region `i` starts and ends (unbounded at the ends).
    pub fn region_span(&self, i: usize) -> (f64, f64) {
        let start = if i == 0 { f64::NEG_INFINITY } else { self.splits[i - 1] };
        let end = self.splits.get(i).copied().unwrap_or(f64::INFINITY);
        (start, end)
    }

    /// Splits the region at `t` in two (both keep its settings).
    pub fn split_at(&mut self, t: f64) -> bool {
        if self.splits.iter().any(|s| (s - t).abs() < 0.01) {
            return false;
        }
        let i = self.region_index(t);
        let r = self.regions[i.min(self.regions.len() - 1)];
        self.splits.insert(i, t);
        self.regions.insert(i, r);
        true
    }

    /// Removes the split `i` (the two regions merge, keeping the left one's settings).
    pub fn remove_split(&mut self, i: usize) {
        if i < self.splits.len() {
            self.splits.remove(i);
            self.regions.remove(i + 1);
        }
    }
}

/// Adds a span to a list, merging any it overlaps. Returns true when it overlapped another.
pub fn add_span(list: &mut Vec<Span>, span: Span) -> bool {
    let mut merged = span;
    let mut overlapped = false;
    list.retain(|s| {
        if s.end >= merged.start && s.start <= merged.end {
            merged = Span::new(merged.start.min(s.start), merged.end.max(s.end));
            overlapped = true;
            false
        } else {
            true
        }
    });
    list.push(merged);
    list.sort_by(|a, b| a.start.total_cmp(&b.start));
    overlapped
}

/// Session-wide settings (top bar), saved by every instance.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(default)]
pub struct Globals {
    pub time_on: bool,
    pub time: f32,
    pub pitch_on: bool,
    pub pitch: f32,
    /// The whole session bypassed (the top bar's power button).
    pub bypass: bool,
    pub show_markers: bool,
    pub list_open: bool,
    /// The timeline grid: index into [`GRIDS`].
    pub grid: usize,
    /// The preset last loaded or saved.
    pub preset: String,
    /// When these settings were last changed (milliseconds since 1970): the newest copy wins
    /// when a project is opened.
    pub stamp: u64,
}

impl Default for Globals {
    fn default() -> Self {
        Self { time_on: true, time: 100.0, pitch_on: true, pitch: 100.0, bypass: false, show_markers: true, list_open: true, grid: 0, preset: String::new(), stamp: 0 }
    }
}

/// Timeline grid choices: 0 is automatic, the others are seconds.
pub const GRIDS: [(&str, f64); 8] = [("Auto", 0.0), ("100ms", 0.1), ("250ms", 0.25), ("500ms", 0.5), ("1s", 1.0), ("2s", 2.0), ("5s", 5.0), ("10s", 10.0)];

/// Group colors: REF 1 to 4 (index 0 is "none").
pub fn group_color(group: u8) -> egui::Color32 {
    match group {
        1 => egui::Color32::from_rgb(168, 124, 255),
        2 => egui::Color32::from_rgb(244, 146, 60),
        3 => egui::Color32::from_rgb(52, 200, 150),
        4 => egui::Color32::from_rgb(64, 172, 255),
        _ => egui::Color32::from_rgb(130, 130, 136),
    }
}

/// Milliseconds since 1970.
pub fn now_ms() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64)
}

/// A new id: the clock mixed with a counter, never 0.
pub fn new_id() -> u64 {
    use std::sync::atomic::{AtomicU64, Ordering};
    static COUNTER: AtomicU64 = AtomicU64::new(1);
    let t = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos() as u64);
    let mut x = t ^ COUNTER.fetch_add(0x9E37_79B9_7F4A_7C15, Ordering::Relaxed) ^ (std::process::id() as u64) << 32;
    x ^= x >> 33;
    x = x.wrapping_mul(0xff51_afd7_ed55_8ccd);
    x ^= x >> 33;
    x.max(1)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spans_merge() {
        let mut list = Vec::new();
        assert!(!add_span(&mut list, Span::new(1.0, 2.0)));
        assert!(!add_span(&mut list, Span::new(3.0, 4.0)));
        assert!(add_span(&mut list, Span::new(1.5, 3.2)));
        assert_eq!(list, vec![Span::new(1.0, 4.0)]);
    }

    #[test]
    fn regions_follow_splits() {
        let mut t = TrackState::default();
        assert!(t.split_at(5.0));
        t.regions[1].time = 40.0;
        assert!(t.split_at(2.0));
        assert_eq!(t.regions.len(), 3);
        assert_eq!(t.region_index(1.0), 0);
        assert_eq!(t.region_index(3.0), 1);
        assert_eq!(t.regions[2].time, 40.0);
        t.remove_split(0);
        assert_eq!(t.splits, vec![5.0]);
        assert_eq!(t.regions.len(), 2);
        assert_eq!(t.region_span(1), (5.0, f64::INFINITY));
    }

    #[test]
    fn old_state_loads_with_defaults() {
        let t: TrackState = serde_json::from_str(r#"{"uid": 7, "name": "Lead"}"#).unwrap();
        assert_eq!(t.uid, 7);
        assert_eq!(t.regions.len(), 1);
        assert!(t.capture);
    }
}
