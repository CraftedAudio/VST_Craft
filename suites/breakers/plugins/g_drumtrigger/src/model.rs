//! What each instance saves: its channel (one drum track) with its triggering settings, its
//! bleed sources and its eight sample slots. Field names are stored in projects and presets:
//! rename only with `#[serde(alias)]`.

use serde::{Deserialize, Serialize};
use std::sync::atomic::{AtomicU64, Ordering};

pub const SLOTS: usize = 8;
/// The most bleed sources a channel can listen to.
pub const MAX_BLEED: usize = 16;

/// Latency modes (look-ahead), see `breakers_dsp::trigger::LATENCY_MS`.
pub const LATENCY_NAMES: [&str; 3] = ["Live", "Low", "Normal"];
/// Align's range (ms either way). How far earlier is possible also depends on the latency mode.
pub const ALIGN_MAX_MS: f32 = 10.0;

/// What a slot plays.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Source {
    #[default]
    Empty,
    /// One of the synthesized drums (`breakers_dsp::trigger::synth::Drum::id`).
    Builtin { id: String },
    /// A folder of samples: its WAV files (and those of its sub-folders) become velocity
    /// layers, round robins and articulations.
    Folder { path: String },
    /// One or more WAV files chosen by hand (one-shots): velocity layers by loudness.
    Files { paths: Vec<String> },
}

impl Source {
    /// The name shown in the slot.
    pub fn name(&self) -> String {
        match self {
            Source::Empty => String::new(),
            Source::Builtin { id } => breakers_dsp::trigger::synth::Drum::from_id(id)
                .map(|d| d.name())
                .or_else(|| crate::prehit::Builtin::from_id(id).map(|b| b.name()))
                .map(str::to_owned)
                .unwrap_or_else(|| id.clone()),
            Source::Folder { path } => file_stem(path),
            Source::Files { paths } => match paths.len() {
                0 => String::new(),
                1 => file_stem(&paths[0]),
                n => format!("{} (+{})", file_stem(&paths[0]), n - 1),
            },
        }
    }

    pub fn is_empty(&self) -> bool {
        matches!(self, Source::Empty)
    }

    /// The paths on disk it refers to (none for built-ins).
    pub fn paths(&self) -> Vec<String> {
        match self {
            Source::Folder { path } => vec![path.clone()],
            Source::Files { paths } => paths.clone(),
            _ => Vec::new(),
        }
    }

    /// The same kind of source with other paths (as many as [`Source::paths`] gave).
    pub fn with_paths(&self, paths: Vec<String>) -> Source {
        match self {
            Source::Folder { .. } => Source::Folder { path: paths.into_iter().next().unwrap_or_default() },
            Source::Files { .. } => Source::Files { paths },
            other => other.clone(),
        }
    }
}

pub fn file_stem(path: &str) -> String {
    std::path::Path::new(path).file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| path.to_owned())
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(default)]
pub struct Slot {
    pub source: Source,
    /// The chosen articulation's name ("" = the first).
    pub articulation: String,
    /// Mixer
    pub volume_db: f32,
    /// -100 (left) .. 100 (right)
    pub pan: f32,
    /// Semitones
    pub tune: f32,
    pub solo: bool,
    pub mute: bool,
    pub phase: bool,
    /// Curves: the envelope (attack ms, sustain s, release s)
    pub attack_ms: f32,
    pub sustain_s: f32,
    pub release_s: f32,
    /// 0..200, 100 = the usual velocity-to-level curve
    pub dynamics: f32,
    /// 0..100, 50 = linear
    pub velocity: f32,
    /// The velocities (1..127, after the Velocity curve) this slot plays
    pub range_lo: f32,
    pub range_hi: f32,
}

impl Default for Slot {
    fn default() -> Self {
        Self {
            source: Source::Empty,
            articulation: String::new(),
            volume_db: 0.0,
            pan: 0.0,
            tune: 0.0,
            solo: false,
            mute: false,
            phase: false,
            attack_ms: 0.0,
            sustain_s: 5.0,
            release_s: 10.0,
            dynamics: 100.0,
            velocity: 50.0,
            range_lo: 0.0,
            range_hi: 127.0,
        }
    }
}

/// Pre-hit layers per channel.
pub const PRE_LAYERS: usize = 2;
/// The longest pre-hit (ms): also the most latency it adds.
pub const PRE_MAX_MS: f32 = 2000.0;
pub const PRE_MIN_MS: f32 = 10.0;
/// Offset's range (ms either way).
pub const PRE_OFFSET_MS: f32 = 50.0;

/// What a pre-hit does when the hit before it is closer than its length.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum CloseHits {
    /// Starts at the previous hit, with a short fade-in, still ending on its own hit.
    #[default]
    Fit,
    /// Plays whole, over the previous hit.
    Full,
    /// Isn't played.
    Skip,
}

/// One pre-hit layer: a sound that ends on each hit (a reversed sample builds up into it).
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(default)]
pub struct PreLayer {
    pub source: Source,
    pub reverse: bool,
    /// Off: the sample's own length; on: stretched (or squeezed) to `length_ms`, same pitch.
    pub stretch: bool,
    pub length_ms: f32,
    /// Semitones, independent of the length.
    pub pitch: f32,
    /// Fades as a share of the length (0..100 %).
    pub fade_in: f32,
    pub fade_out: f32,
    /// Where it ends against the hit (ms, negative = before).
    pub offset_ms: f32,
    pub volume_db: f32,
    pub pan: f32,
    /// 0..200, 100 = the slots' usual velocity-to-level curve, 0 = always full level.
    pub dynamics: f32,
    pub solo: bool,
    pub mute: bool,
    pub phase: bool,
}

impl Default for PreLayer {
    fn default() -> Self {
        Self {
            source: Source::Empty,
            reverse: false,
            stretch: false,
            length_ms: 250.0,
            pitch: 0.0,
            fade_in: 0.0,
            fade_out: 0.0,
            offset_ms: 0.0,
            volume_db: 0.0,
            pan: 0.0,
            dynamics: 100.0,
            solo: false,
            mute: false,
            phase: false,
        }
    }
}

impl PreLayer {
    /// What the rendered sound depends on (the rest applies as it plays).
    pub fn render_key(&self) -> PreRender {
        PreRender {
            source: self.source.clone(),
            reverse: self.reverse,
            length_ms: self.stretch.then_some(self.length_ms),
            pitch: self.pitch,
            fade_in: self.fade_in,
            fade_out: self.fade_out,
        }
    }
}

/// The settings a pre-hit layer's sound is rendered with.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct PreRender {
    pub source: Source,
    pub reverse: bool,
    /// None: the sample's own length.
    pub length_ms: Option<f32>,
    pub pitch: f32,
    pub fade_in: f32,
    pub fade_out: f32,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(default)]
pub struct PreHit {
    /// Off: no pre-hit and no latency for it, whatever is loaded.
    pub on: bool,
    pub close: CloseHits,
    pub layers: Vec<PreLayer>,
}

impl Default for PreHit {
    fn default() -> Self {
        Self { on: true, close: CloseHits::Fit, layers: vec![PreLayer::default(); PRE_LAYERS] }
    }
}

/// Curve Link: which curve controls move together on all eight slots.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Default)]
#[serde(default)]
pub struct Link {
    pub attack: bool,
    pub sustain: bool,
    pub release: bool,
    pub dynamics: bool,
    pub velocity: bool,
    pub range: bool,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(default)]
pub struct Channel {
    /// Identifies the channel in the session (bleed lists refer to it).
    pub uid: u64,
    pub name: String,
    /// Place in the channel list.
    pub order: u32,
    /// Only shares this track's audio as a bleed source (passes it through, no triggering).
    pub listen_only: bool,

    // Triggering
    pub detail: f32,
    pub sensitivity: f32,
    pub retrigger_ms: f32,
    pub low_cut_hz: f32,
    pub high_cut_hz: f32,

    // Leakage suppression
    pub suppression: f32,
    /// Other channels whose audio bleeds into this one.
    pub bleed: Vec<u64>,
    /// Also use the plugin's side-chain input as a bleed source.
    pub sidechain: bool,

    // Gate (on the original audio)
    pub gate: bool,
    pub gate_attack_ms: f32,
    pub gate_hold_ms: f32,
    pub gate_release_ms: f32,

    /// 0 Live, 1 Low, 2 Normal
    pub latency: u8,
    /// Moves the triggered samples against the original hits (ms, negative = earlier).
    pub align_ms: f32,

    // MIDI
    pub midi_in: bool,
    /// 0 = any channel, else 1..16
    pub midi_in_channel: u8,
    pub midi_in_note: u8,
    pub midi_out: bool,
    /// 1..16
    pub midi_out_channel: u8,
    pub midi_out_note: u8,

    pub slots: Vec<Slot>,
    pub link: Link,
    pub prehit: PreHit,

    /// The folder this channel's samples were last collected into ("" = never). Saved with
    /// the project; also searched for missing samples.
    pub collect_dir: String,
}

/// General MIDI drum notes, by the channel's name.
pub fn default_note(name: &str) -> u8 {
    let n = name.to_lowercase();
    if n.contains("kick") || n.contains("bass drum") {
        36
    } else if n.contains("snare") {
        38
    } else if n.contains("floor") {
        43
    } else if n.contains("tom") {
        45
    } else if n.contains("hat") {
        42
    } else {
        36
    }
}

impl Default for Channel {
    fn default() -> Self {
        Self {
            uid: 0,
            name: String::new(),
            order: 0,
            listen_only: false,
            detail: 0.1,
            sensitivity: 50.0,
            retrigger_ms: 30.0,
            low_cut_hz: 20.0,
            high_cut_hz: 20_000.0,
            suppression: 0.0,
            bleed: Vec::new(),
            sidechain: false,
            gate: false,
            gate_attack_ms: 0.5,
            gate_hold_ms: 60.0,
            gate_release_ms: 120.0,
            latency: 2,
            align_ms: 0.0,
            midi_in: false,
            midi_in_channel: 0,
            midi_in_note: 36,
            midi_out: false,
            midi_out_channel: 10,
            midi_out_note: 36,
            slots: vec![Slot::default(); SLOTS],
            link: Link::default(),
            prehit: PreHit::default(),
            collect_dir: String::new(),
        }
    }
}

impl Channel {
    /// Puts loaded or edited values back in range.
    pub fn normalize(&mut self) {
        self.slots.resize(SLOTS, Slot::default());
        self.latency = self.latency.min(2);
        self.align_ms = if self.align_ms.is_finite() { self.align_ms.clamp(-ALIGN_MAX_MS, ALIGN_MAX_MS) } else { 0.0 };
        self.detail = self.detail.clamp(0.0, 1.0);
        self.sensitivity = self.sensitivity.clamp(0.0, 100.0);
        self.retrigger_ms = self.retrigger_ms.clamp(1.0, 1000.0);
        self.low_cut_hz = self.low_cut_hz.clamp(20.0, 2000.0);
        self.high_cut_hz = self.high_cut_hz.clamp(200.0, 20_000.0);
        self.suppression = self.suppression.clamp(0.0, 100.0);
        self.bleed.retain(|u| *u != self.uid);
        self.bleed.dedup();
        self.bleed.truncate(MAX_BLEED);
        self.gate_attack_ms = self.gate_attack_ms.clamp(0.01, 100.0);
        self.gate_hold_ms = self.gate_hold_ms.clamp(0.0, 2000.0);
        self.gate_release_ms = self.gate_release_ms.clamp(1.0, 4000.0);
        self.midi_in_channel = self.midi_in_channel.min(16);
        self.midi_out_channel = self.midi_out_channel.clamp(1, 16);
        self.midi_in_note = self.midi_in_note.min(127);
        self.midi_out_note = self.midi_out_note.min(127);
        for s in &mut self.slots {
            s.volume_db = s.volume_db.clamp(-60.0, 12.0);
            s.pan = s.pan.clamp(-100.0, 100.0);
            s.tune = s.tune.clamp(-24.0, 24.0);
            s.attack_ms = s.attack_ms.clamp(0.0, 500.0);
            s.sustain_s = s.sustain_s.clamp(0.0, 10.0);
            s.release_s = s.release_s.clamp(0.01, 10.0);
            s.dynamics = s.dynamics.clamp(0.0, 200.0);
            s.velocity = s.velocity.clamp(0.0, 100.0);
            s.range_lo = s.range_lo.clamp(0.0, 127.0);
            s.range_hi = s.range_hi.clamp(s.range_lo, 127.0);
        }
        self.prehit.layers.resize(PRE_LAYERS, PreLayer::default());
        let fin = |v: f32, lo: f32, hi: f32, d: f32| if v.is_finite() { v.clamp(lo, hi) } else { d };
        for l in &mut self.prehit.layers {
            l.length_ms = fin(l.length_ms, PRE_MIN_MS, PRE_MAX_MS, 250.0);
            l.pitch = fin(l.pitch, -24.0, 24.0, 0.0);
            l.fade_in = fin(l.fade_in, 0.0, 100.0, 0.0);
            l.fade_out = fin(l.fade_out, 0.0, 100.0, 0.0);
            l.offset_ms = fin(l.offset_ms, -PRE_OFFSET_MS, PRE_OFFSET_MS, 0.0);
            l.volume_db = fin(l.volume_db, -60.0, 12.0, 0.0);
            l.pan = fin(l.pan, -100.0, 100.0, 0.0);
            l.dynamics = fin(l.dynamics, 0.0, 200.0, 100.0);
        }
    }

    /// Solo covers the slots and the pre-hit layers together.
    pub fn any_solo(&self) -> bool {
        self.slots.iter().any(|s| s.solo) || self.prehit.layers.iter().any(|l| l.solo)
    }

    /// Whether a slot is heard (mute and solo).
    pub fn audible(&self, i: usize) -> bool {
        let s = &self.slots[i];
        !s.mute && (!self.any_solo() || s.solo)
    }

    /// Whether a pre-hit layer is heard (the pre-hit's switch, mute and solo).
    pub fn pre_audible(&self, k: usize) -> bool {
        let l = &self.prehit.layers[k];
        self.prehit.on && !self.listen_only && !l.mute && !l.source.is_empty() && (!self.any_solo() || l.solo)
    }

    /// Every sound source: the slots, then the pre-hit layers (index `SLOTS + k`).
    pub fn source_count(&self) -> usize {
        self.slots.len() + self.prehit.layers.len()
    }

    pub fn source_at(&self, i: usize) -> &Source {
        match i.checked_sub(self.slots.len()) {
            None => &self.slots[i].source,
            Some(k) => &self.prehit.layers[k].source,
        }
    }

    pub fn source_at_mut(&mut self, i: usize) -> &mut Source {
        match i.checked_sub(self.slots.len()) {
            None => &mut self.slots[i].source,
            Some(k) => &mut self.prehit.layers[k].source,
        }
    }

    /// "slot 3" or "pre-hit 1", for messages.
    pub fn place_name(i: usize) -> String {
        if i < SLOTS {
            format!("slot {}", i + 1)
        } else {
            format!("pre-hit {}", i - SLOTS + 1)
        }
    }
}

/// The settings the audio thread uses, copied out of [`Channel`] without allocating.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AudioSettings {
    pub listen_only: bool,
    pub detector: breakers_dsp::trigger::DetectorSettings,
    pub bleed: [u64; MAX_BLEED],
    pub bleed_count: usize,
    pub sidechain: bool,
    pub gate: bool,
    pub gate_attack_ms: f32,
    pub gate_hold_ms: f32,
    pub gate_release_ms: f32,
    pub latency: u8,
    pub align_ms: f32,
    pub midi_in: bool,
    pub midi_in_channel: u8,
    pub midi_in_note: u8,
    pub midi_out: bool,
    pub midi_out_channel: u8,
    pub midi_out_note: u8,
    pub slots: [SlotAudio; SLOTS],
    pub pre: [PreAudio; PRE_LAYERS],
    pub pre_close: CloseHits,
}

/// A pre-hit layer's settings that apply as it plays.
#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct PreAudio {
    pub audible: bool,
    pub gain: f32,
    pub left: f32,
    pub right: f32,
    pub phase: bool,
    pub dynamics: f32,
    pub offset_ms: f32,
}

#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct SlotAudio {
    pub audible: bool,
    pub gain: f32,
    /// Constant-power pan gains
    pub left: f32,
    pub right: f32,
    pub tune: f32,
    pub phase: bool,
    pub attack_ms: f32,
    pub sustain_s: f32,
    pub release_s: f32,
    pub dynamics: f32,
    pub velocity: f32,
    pub range_lo: f32,
    pub range_hi: f32,
}

impl AudioSettings {
    pub fn from(c: &Channel) -> Self {
        let mut bleed = [0u64; MAX_BLEED];
        let mut bleed_count = 0;
        for (i, u) in c.bleed.iter().take(MAX_BLEED).enumerate() {
            bleed[i] = *u;
            bleed_count = i + 1;
        }
        let mut slots = [SlotAudio::default(); SLOTS];
        for (i, s) in c.slots.iter().take(SLOTS).enumerate() {
            let a = (s.pan / 100.0 + 1.0) * std::f32::consts::FRAC_PI_4;
            slots[i] = SlotAudio {
                audible: c.audible(i),
                gain: breakers_dsp::trigger::gain(s.volume_db),
                // Unity at the center
                left: a.cos() * std::f32::consts::SQRT_2,
                right: a.sin() * std::f32::consts::SQRT_2,
                tune: s.tune,
                phase: s.phase,
                attack_ms: s.attack_ms,
                sustain_s: s.sustain_s,
                release_s: s.release_s,
                dynamics: s.dynamics,
                velocity: s.velocity,
                range_lo: s.range_lo,
                range_hi: s.range_hi,
            };
        }
        let mut pre = [PreAudio::default(); PRE_LAYERS];
        for (k, l) in c.prehit.layers.iter().take(PRE_LAYERS).enumerate() {
            let (left, right) = pan_gains(l.pan);
            pre[k] = PreAudio { audible: c.pre_audible(k), gain: breakers_dsp::trigger::gain(l.volume_db), left, right, phase: l.phase, dynamics: l.dynamics, offset_ms: l.offset_ms };
        }
        Self {
            listen_only: c.listen_only,
            detector: breakers_dsp::trigger::DetectorSettings {
                detail: c.detail,
                sensitivity: c.sensitivity,
                retrigger_ms: c.retrigger_ms,
                low_cut_hz: c.low_cut_hz,
                high_cut_hz: c.high_cut_hz,
                suppression: c.suppression,
            },
            bleed,
            bleed_count,
            sidechain: c.sidechain,
            gate: c.gate,
            gate_attack_ms: c.gate_attack_ms,
            gate_hold_ms: c.gate_hold_ms,
            gate_release_ms: c.gate_release_ms,
            latency: c.latency.min(2),
            align_ms: c.align_ms,
            midi_in: c.midi_in,
            midi_in_channel: c.midi_in_channel,
            midi_in_note: c.midi_in_note,
            midi_out: c.midi_out,
            midi_out_channel: c.midi_out_channel,
            midi_out_note: c.midi_out_note,
            slots,
            pre,
            pre_close: c.prehit.close,
        }
    }
}

/// Constant-power pan gains, unity at the center.
pub fn pan_gains(pan: f32) -> (f32, f32) {
    let a = (pan / 100.0 + 1.0) * std::f32::consts::FRAC_PI_4;
    (a.cos() * std::f32::consts::SQRT_2, a.sin() * std::f32::consts::SQRT_2)
}

/// A new unique id (time-based, never 0).
pub fn new_id() -> u64 {
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let t = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos() as u64).unwrap_or(1);
    (t ^ COUNTER.fetch_add(0x9E37_79B9_7F4A_7C15, Ordering::Relaxed)) | 1
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn old_or_partial_state_loads() {
        let c: Channel = serde_json::from_str(r#"{"name":"Snare","slots":[{"source":{"kind":"builtin","id":"snare-fat"}}]}"#).unwrap();
        let mut c = c;
        c.normalize();
        assert_eq!(c.slots.len(), SLOTS);
        assert_eq!(c.slots[0].source.name(), "Snare Fat");
        assert_eq!(c.slots[0].sustain_s, 5.0);
        let text = serde_json::to_string(&c).unwrap();
        assert_eq!(serde_json::from_str::<Channel>(&text).unwrap(), c);
    }

    #[test]
    fn pan_is_unity_at_center() {
        let a = AudioSettings::from(&Channel::default());
        assert!((a.slots[0].left - 1.0).abs() < 1e-5 && (a.slots[0].right - 1.0).abs() < 1e-5);
    }
}
