//! The patch: everything about a SoundSculptor setup that isn't a host parameter. The chain and
//! its order, each module's bands and their drawn waves, LFO timing, envelope followers, the
//! wave palette and the audio trigger setup.
//!
//! The patch is plain data (serde), saved with the plugin's state and with presets. The editor
//! edits it and compiles it ([`super::compile`]) into a fixed-size copy for the audio thread.

use super::wave::Wave;
use serde::{Deserialize, Serialize};

/// The effects and tools. The order here is stored (as names), never by index.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Kind {
    Time,
    Pitch,
    Drive,
    Noise,
    Reverb,
    Filter,
    Flow,
    Crush,
    Volume,
    Pan,
    Width,
    Echo,
    Comp,
    Scope,
}

pub const KINDS: usize = 14;

/// How a lane's value is drawn and read.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LaneDef {
    pub name: &'static str,
    /// The level the default wave sits at, and where a step that loses its chance goes.
    pub neutral: f32,
    /// A center line is drawn (pitch, pan, width).
    pub centered: bool,
}

const fn lane(name: &'static str, neutral: f32, centered: bool) -> LaneDef {
    LaneDef { name, neutral, centered }
}

impl Kind {
    pub const ALL: [Kind; KINDS] = [
        Kind::Time,
        Kind::Pitch,
        Kind::Drive,
        Kind::Noise,
        Kind::Reverb,
        Kind::Filter,
        Kind::Flow,
        Kind::Crush,
        Kind::Volume,
        Kind::Pan,
        Kind::Width,
        Kind::Echo,
        Kind::Comp,
        Kind::Scope,
    ];

    pub fn index(self) -> usize {
        self as usize
    }

    pub fn name(self) -> &'static str {
        match self {
            Kind::Time => "Time",
            Kind::Pitch => "Pitch",
            Kind::Drive => "Drive",
            Kind::Noise => "Noise",
            Kind::Reverb => "Reverb",
            Kind::Filter => "Filter",
            Kind::Flow => "Flow",
            Kind::Crush => "Crush",
            Kind::Volume => "Volume",
            Kind::Pan => "Pan",
            Kind::Width => "Width",
            Kind::Echo => "Echo",
            Kind::Comp => "Compressor",
            Kind::Scope => "Scope",
        }
    }

    /// A one-line description for the selection screen.
    pub fn blurb(self) -> &'static str {
        match self {
            Kind::Time => "Scrub through time: stutters, half-speed, reverse, tape stops",
            Kind::Pitch => "Pitch and formant shifting, four algorithms",
            Kind::Drive => "Distortion with twelve styles, from soft clip to wavefolding",
            Kind::Noise => "Layer noise that follows or ducks the input",
            Kind::Reverb => "Convolution reverb with shaped send and return",
            Kind::Filter => "Multimode filter, clean or warm, 6 to 24 dB",
            Kind::Flow => "Flanger and phaser",
            Kind::Crush => "Bit depth and sample rate reduction",
            Kind::Volume => "Sidechain pumping, gating, tremolo, trimming",
            Kind::Pan => "Level and Haas panning",
            Kind::Width => "Stereo width from mono to extra wide",
            Kind::Echo => "Tempo-synced delay with shaped send and feedback",
            Kind::Comp => "Compressor with side chain and multiband",
            Kind::Scope => "Oscilloscope anywhere in the chain",
        }
    }

    /// The prefix of this module's parameter IDs. Never change these.
    pub fn key(self) -> &'static str {
        match self {
            Kind::Time => "time",
            Kind::Pitch => "pitch",
            Kind::Drive => "drive",
            Kind::Noise => "noise",
            Kind::Reverb => "verb",
            Kind::Filter => "filter",
            Kind::Flow => "flow",
            Kind::Crush => "crush",
            Kind::Volume => "vol",
            Kind::Pan => "pan",
            Kind::Width => "width",
            Kind::Echo => "echo",
            Kind::Comp => "comp",
            Kind::Scope => "scope",
        }
    }

    pub fn from_key(key: &str) -> Option<Kind> {
        Kind::ALL.into_iter().find(|k| k.key() == key)
    }

    /// Tools (no LFO lanes).
    pub fn is_tool(self) -> bool {
        matches!(self, Kind::Comp | Kind::Scope)
    }

    /// The parameters the LFO and envelope move.
    pub fn lanes(self) -> &'static [LaneDef] {
        const TIME: [LaneDef; 1] = [lane("Time", 1.0, false)];
        const PITCH: [LaneDef; 2] = [lane("Pitch", 0.5, true), lane("Formant", 0.5, true)];
        const DRIVE: [LaneDef; 1] = [lane("Drive", 0.35, false)];
        const NOISE: [LaneDef; 2] = [lane("Noise", 0.0, false), lane("Pitch", 0.5, true)];
        const REVERB: [LaneDef; 2] = [lane("Send", 1.0, false), lane("Volume", 1.0, false)];
        const FILTER: [LaneDef; 2] = [lane("Cutoff", 1.0, false), lane("Resonance", 0.15, false)];
        const FLOW: [LaneDef; 2] = [lane("Center", 0.5, false), lane("Feedback", 0.5, false)];
        const CRUSH: [LaneDef; 2] = [lane("Bits", 1.0, false), lane("Resample", 1.0, false)];
        const VOLUME: [LaneDef; 1] = [lane("Volume", 1.0, false)];
        const PAN: [LaneDef; 1] = [lane("Pan", 0.5, true)];
        const WIDTH: [LaneDef; 1] = [lane("Width", 0.5, true)];
        const ECHO: [LaneDef; 2] = [lane("Send", 1.0, false), lane("Feedback", 0.4, false)];
        match self {
            Kind::Time => &TIME,
            Kind::Pitch => &PITCH,
            Kind::Drive => &DRIVE,
            Kind::Noise => &NOISE,
            Kind::Reverb => &REVERB,
            Kind::Filter => &FILTER,
            Kind::Flow => &FLOW,
            Kind::Crush => &CRUSH,
            Kind::Volume => &VOLUME,
            Kind::Pan => &PAN,
            Kind::Width => &WIDTH,
            Kind::Echo => &ECHO,
            Kind::Comp | Kind::Scope => &[],
        }
    }

    /// Effects with envelope followers (all but Time and Volume, and the tools).
    pub fn has_env(self) -> bool {
        !matches!(self, Kind::Time | Kind::Volume | Kind::Comp | Kind::Scope)
    }

    /// Envelope followers that follow or duck rather than add or multiply.
    pub fn env_follow_duck(self) -> bool {
        matches!(self, Kind::Noise | Kind::Reverb)
    }

    /// Whether the effect has a side chain overlay option (Volume) or detector (Compressor).
    pub fn has_bands(self) -> bool {
        self != Kind::Scope
    }
}

/// How fast the LFO runs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum LfoMode {
    /// Synced to the host's tempo, in bars and beats.
    #[default]
    Beats,
    /// Free running, in Hertz.
    Hertz,
    /// The frequency of the MIDI note played.
    Pitch,
}

/// What restarts the LFO.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum Trigger {
    /// Follows the host's play position.
    #[default]
    Sync,
    Midi,
    Audio,
}

/// Musical feel of a length.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum Feel {
    #[default]
    Straight,
    Triplet,
    Dotted,
}

impl Feel {
    pub fn factor(self) -> f64 {
        match self {
            Feel::Straight => 1.0,
            Feel::Triplet => 2.0 / 3.0,
            Feel::Dotted => 1.5,
        }
    }
}

/// Loop lengths in bars, shortest first.
pub const LENGTHS: [(f64, &str); 13] = [
    (1.0 / 128.0, "1/128"),
    (1.0 / 64.0, "1/64"),
    (1.0 / 32.0, "1/32"),
    (1.0 / 16.0, "1/16"),
    (1.0 / 8.0, "1/8"),
    (1.0 / 4.0, "1/4"),
    (1.0 / 2.0, "1/2"),
    (1.0, "1 Bar"),
    (2.0, "2 Bars"),
    (4.0, "4 Bars"),
    (8.0, "8 Bars"),
    (16.0, "16 Bars"),
    (32.0, "32 Bars"),
];
pub const LENGTH_1_BAR: u8 = 7;

/// The LFO timing of one band.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Timing {
    pub mode: LfoMode,
    /// Index into [`LENGTHS`].
    pub length: u8,
    pub feel: Feel,
    /// Hertz mode rate.
    pub hz: f32,
    /// Pitch mode: octaves added to the played note.
    pub transpose: i8,
    pub trigger: Trigger,
    /// Off: one shot per trigger, stopping at `end`.
    pub looping: bool,
    /// Where a one-shot stops (0..1 of the cycle).
    pub end: f32,
}

impl Default for Timing {
    fn default() -> Self {
        Self { mode: LfoMode::Beats, length: LENGTH_1_BAR, feel: Feel::Straight, hz: 1.0, transpose: 0, trigger: Trigger::Sync, looping: true, end: 1.0 }
    }
}

impl Timing {
    /// The cycle length in beats (quarter notes) for Beats mode, given the bar length in beats.
    pub fn beats(&self, beats_per_bar: f64) -> f64 {
        LENGTHS[(self.length as usize).min(LENGTHS.len() - 1)].0 * beats_per_bar * self.feel.factor()
    }

    pub fn length_name(&self) -> String {
        let base = LENGTHS[(self.length as usize).min(LENGTHS.len() - 1)].1;
        match self.feel {
            Feel::Straight => base.to_string(),
            Feel::Triplet => format!("{base} T"),
            Feel::Dotted => format!("{base} D"),
        }
    }
}

/// Envelope follower settings.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Env {
    pub on: bool,
    /// -1..1 of the depth range.
    pub amount: f32,
    /// Amount range: 2 = +-200 %, 4, 8.
    pub depth: u8,
    pub attack_ms: f32,
    pub hold_ms: f32,
    pub release_ms: f32,
    pub adaptive: bool,
    /// Gate threshold; at or below [`THRESHOLD_OFF`] everything is followed.
    pub threshold_db: f32,
    /// Moves the whole modulation up or down (-1..1).
    pub shift: f32,
    /// Multiply with the LFO instead of adding.
    pub multiply: bool,
    /// Noise and Reverb: duck instead of follow.
    pub duck: bool,
    /// Free: hear `lo_hz..hi_hz` of the input rather than the band's own range.
    pub free: bool,
    pub lo_hz: f32,
    pub hi_hz: f32,
    pub sidechain: bool,
}

pub const THRESHOLD_OFF: f32 = -80.0;

impl Default for Env {
    fn default() -> Self {
        Self {
            on: false,
            amount: 0.5,
            depth: 2,
            attack_ms: 5.0,
            hold_ms: 0.0,
            release_ms: 150.0,
            adaptive: false,
            threshold_db: THRESHOLD_OFF,
            shift: 0.0,
            multiply: false,
            duck: false,
            free: false,
            lo_hz: 20.0,
            hi_hz: 20000.0,
            sidechain: false,
        }
    }
}

/// One modulated parameter of one band: its wave, smoothing, grid and envelope follower.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Lane {
    pub wave: Wave,
    /// 0..1: how much hard corners are smoothed.
    pub smooth: f32,
    /// Grid cells per cycle (snap, swing, chance).
    pub grid: u8,
    /// 0..1: every second grid cell starts this much later (up to 3/4 of a cell).
    pub swing: f32,
    /// Per-cell chance (0..100) a cell plays its wave; empty or all 100 = always.
    pub chance: Vec<u8>,
    pub env: Env,
}

impl Default for Lane {
    fn default() -> Self {
        Self { wave: Wave::flat(1.0), smooth: 0.0, grid: 16, swing: 0.0, chance: Vec::new(), env: Env::default() }
    }
}

impl Lane {
    pub fn for_def(def: &LaneDef) -> Self {
        Self { wave: Wave::flat(def.neutral), ..Self::default() }
    }

    pub fn chance_active(&self) -> bool {
        self.chance.iter().any(|&c| c < 100)
    }
}

/// One band of a module.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct Band {
    pub timing: Timing,
    pub lanes: Vec<Lane>,
    /// Noise: the noise; Reverb: the impulse response ("" = the module's default).
    pub source: String,
}

/// Crossover slope (dB per octave).
pub const SLOPES: [u8; 3] = [6, 12, 24];

/// Scope tool settings.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ScopeSet {
    /// 0 = Left, 1 = Right, 2 = Both, 3 = Split.
    pub view: u8,
    /// Vertical zoom (1 = full scale).
    pub zoom: f32,
    pub show_sc: bool,
    pub freeze: bool,
}

impl Default for ScopeSet {
    fn default() -> Self {
        Self { view: 2, zoom: 1.0, show_sc: false, freeze: false }
    }
}

/// Compressor detector settings (one per band).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Detector {
    pub free: bool,
    pub lo_hz: f32,
    pub hi_hz: f32,
    pub sidechain: bool,
}

impl Default for Detector {
    fn default() -> Self {
        Self { free: false, lo_hz: 20.0, hi_hz: 20000.0, sidechain: false }
    }
}

/// One module (effect or tool) and everything about it that isn't a parameter.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Module {
    /// Low, Mid, High. Mid always exists; Low and High exist while their split is set.
    pub bands: Vec<Band>,
    /// Split frequencies (Hz), 0 = no low / high band.
    pub split_lo: f32,
    pub split_hi: f32,
    /// Slopes, as indices into [`SLOPES`].
    pub slope_lo: u8,
    pub slope_hi: u8,
    /// All bands follow the Mid band's LFO timing.
    pub link: bool,
    /// Solo band (0..3), or none.
    pub solo: Option<u8>,
    /// Editor selection: band and lane.
    pub band: u8,
    pub lane: u8,
    pub scope: ScopeSet,
    pub detectors: [Detector; 3],
    /// Volume: draw the side chain under the input.
    pub show_sc: bool,
    /// Solo the envelope (or detector) input: hear what it hears.
    pub solo_sc: bool,
}

impl Default for Module {
    fn default() -> Self {
        Self::new(Kind::Volume)
    }
}

impl Module {
    pub fn new(kind: Kind) -> Self {
        let band = Band { lanes: kind.lanes().iter().map(Lane::for_def).collect(), ..Band::default() };
        let mut m = Self {
            bands: vec![band.clone(), band.clone(), band],
            split_lo: 0.0,
            split_hi: 0.0,
            slope_lo: 2,
            slope_hi: 2,
            link: true,
            solo: None,
            band: 1,
            lane: 0,
            scope: ScopeSet::default(),
            detectors: [Detector::default(); 3],
            show_sc: false,
            solo_sc: false,
        };
        super::presets::module_defaults(kind, &mut m);
        m
    }

    /// Repairs a module loaded from older or hand-edited data: three bands, each with the
    /// kind's lanes.
    pub fn sanitize(&mut self, kind: Kind) {
        let defs = kind.lanes();
        if self.bands.len() != 3 {
            let fresh = Module::new(kind);
            self.bands.resize(3, fresh.bands[1].clone());
        }
        for b in &mut self.bands {
            if b.lanes.len() != defs.len() {
                b.lanes.resize_with(defs.len(), Lane::default);
                for (l, d) in b.lanes.iter_mut().zip(defs) {
                    if l.wave.points.len() < 2 {
                        l.wave = Wave::flat(d.neutral);
                    }
                }
            }
            for l in &mut b.lanes {
                l.wave.sanitize();
                l.grid = l.grid.clamp(1, 64);
                l.chance.truncate(64);
            }
        }
        self.band = self.band.min(2);
        self.lane = self.lane.min(defs.len().saturating_sub(1) as u8);
        self.slope_lo = self.slope_lo.min(2);
        self.slope_hi = self.slope_hi.min(2);
        if !self.has_band(self.band as usize) {
            self.band = 1;
        }
    }

    pub fn has_band(&self, b: usize) -> bool {
        match b {
            0 => self.split_lo > 0.0,
            2 => self.split_hi > 0.0,
            _ => true,
        }
    }

    /// The band whose timing band `b` follows.
    pub fn timing_band(&self, b: usize) -> usize {
        if self.link {
            1
        } else {
            b
        }
    }
}

/// A stored wave in the palette, and where it came from (MIDI switching loads it back there).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PaletteSlot {
    pub kind: Kind,
    pub band: u8,
    pub lane: u8,
    pub wave: Wave,
}

/// Transient detection for the Audio trigger mode, shared by every module.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct TriggerSetup {
    pub threshold_db: f32,
    pub sidechain: bool,
    /// Hear the detector's input.
    pub monitor: bool,
    pub lo_hz: f32,
    pub hi_hz: f32,
    /// 0 = Drums, 1 = General, 2 = Complex.
    pub algorithm: u8,
    /// 0..1 sensitivity to finer detail.
    pub detail: f32,
    /// -4..4 ms.
    pub shift_ms: f32,
    /// A MIDI note sent on every detected transient.
    pub midi_out: Option<u8>,
}

impl Default for TriggerSetup {
    fn default() -> Self {
        Self { threshold_db: -40.0, sidechain: false, monitor: false, lo_hz: 20.0, hi_hz: 20000.0, algorithm: 0, detail: 0.5, shift_ms: 0.0, midi_out: None }
    }
}

/// The whole setup.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Patch {
    pub chain: Vec<Kind>,
    /// The module open in the editor.
    pub selected: Option<Kind>,
    /// One per kind, in [`Kind::ALL`] order. Kept while a module is out of the chain.
    pub modules: Vec<Module>,
    pub palette: Vec<Option<PaletteSlot>>,
    /// MIDI notes C# to A load palette waves.
    pub midi_switch: bool,
    /// 0 = all channels, else 1..16.
    pub midi_channel: u8,
    pub trigger: TriggerSetup,
}

impl Default for Patch {
    fn default() -> Self {
        Self {
            chain: Vec::new(),
            selected: None,
            modules: Kind::ALL.iter().map(|&k| Module::new(k)).collect(),
            palette: vec![None; 9],
            midi_switch: false,
            midi_channel: 0,
            trigger: TriggerSetup::default(),
        }
    }
}

impl Patch {
    pub fn module(&self, k: Kind) -> &Module {
        &self.modules[k.index()]
    }

    pub fn module_mut(&mut self, k: Kind) -> &mut Module {
        &mut self.modules[k.index()]
    }

    /// Repairs patches loaded from older or hand-edited data.
    pub fn sanitize(&mut self) {
        if self.modules.len() != KINDS {
            let mut fresh = Patch::default().modules;
            for (i, m) in std::mem::take(&mut self.modules).into_iter().enumerate().take(KINDS) {
                fresh[i] = m;
            }
            self.modules = fresh;
        }
        for (k, m) in Kind::ALL.iter().zip(self.modules.iter_mut()) {
            m.sanitize(*k);
        }
        let mut seen = [false; KINDS];
        self.chain.retain(|k| !std::mem::replace(&mut seen[k.index()], true));
        if self.selected.is_some_and(|s| !self.chain.contains(&s)) {
            self.selected = self.chain.first().copied();
        }
        self.palette.resize(9, None);
        self.midi_channel = self.midi_channel.min(16);
    }

    /// Adds a module (if absent) after the selected one and selects it.
    pub fn add(&mut self, k: Kind) {
        if !self.chain.contains(&k) {
            let at = self.selected.and_then(|s| self.chain.iter().position(|&c| c == s)).map_or(self.chain.len(), |i| i + 1);
            self.chain.insert(at, k);
        }
        self.selected = Some(k);
    }

    pub fn remove(&mut self, k: Kind) {
        if let Some(i) = self.chain.iter().position(|&c| c == k) {
            self.chain.remove(i);
            if self.selected == Some(k) {
                self.selected = self.chain.get(i.min(self.chain.len().saturating_sub(1))).copied();
            }
        }
    }

    /// Whether any module in the chain is retriggered by audio.
    pub fn uses_audio_trigger(&self) -> bool {
        self.chain.iter().any(|&k| {
            let m = self.module(k);
            (0..3).any(|b| m.has_band(b) && m.bands[m.timing_band(b)].timing.trigger == Trigger::Audio)
        })
    }
}
