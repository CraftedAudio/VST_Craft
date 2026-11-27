//! The modulation patch: the sources a user added, and the slots connecting them to targets.
//!
//! The patch is plain data (serde), saved with the project and in presets. The audio thread
//! never sees it: [`crate::engine::compile`] turns it into a fixed-size form first.

use serde::{Deserialize, Serialize};

pub const MAX_SOURCES: usize = 24;
pub const MAX_SLOTS: usize = 96;
pub const MAX_STEPS: usize = 16;
/// XY controllers and sliders read host parameters (so they can be automated); this many exist.
pub const MAX_XY: usize = 6;

/// Synced XLFO cycle lengths, in bars of 4/4.
pub const SYNC_BARS: [(&str, f64); 11] = [
    ("16 bars", 16.0),
    ("8 bars", 8.0),
    ("4 bars", 4.0),
    ("2 bars", 2.0),
    ("1 bar", 1.0),
    ("1/2", 0.5),
    ("1/4", 0.25),
    ("1/8", 0.125),
    ("1/16", 0.0625),
    ("1/32", 0.03125),
    ("1/64", 0.015625),
];

pub const RATE_MIN: f32 = 0.02;
pub const RATE_MAX: f32 = 500.0;
pub const OFFSET_MIN: f32 = 0.5;
pub const OFFSET_MAX: f32 = 2.0;
/// Envelope times (seconds).
pub const TIME_MIN: f32 = 0.0001;
pub const TIME_MAX: f32 = 20.0;
pub const THRESHOLD_MIN: f32 = -60.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Kind {
    Xlfo,
    Eg,
    Ef,
    Midi,
    Xy,
}

impl Kind {
    pub fn short(self) -> &'static str {
        match self {
            Kind::Xlfo => "XLFO",
            Kind::Eg => "EG",
            Kind::Ef => "EF",
            Kind::Midi => "MIDI",
            Kind::Xy => "XY",
        }
    }

    pub fn long(self) -> &'static str {
        match self {
            Kind::Xlfo => "XLFO",
            Kind::Eg => "Envelope Generator",
            Kind::Ef => "Envelope Follower",
            Kind::Midi => "MIDI Source",
            Kind::Xy => "XY Controller",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum Curve {
    #[default]
    Linear,
    Sqr,
    Sqrt,
    Sine,
}

impl Curve {
    pub const ALL: [Curve; 4] = [Curve::Linear, Curve::Sqr, Curve::Sqrt, Curve::Sine];

    pub fn name(self) -> &'static str {
        match self {
            Curve::Linear => "Linear",
            Curve::Sqr => "Sqr",
            Curve::Sqrt => "Sqrt",
            Curve::Sine => "Sine",
        }
    }

    /// The interpolation curve on 0..1.
    pub fn apply(self, u: f32) -> f32 {
        let u = u.clamp(0.0, 1.0);
        match self {
            Curve::Linear => u,
            Curve::Sqr => u * u,
            Curve::Sqrt => u.sqrt(),
            Curve::Sine => 0.5 - 0.5 * (std::f32::consts::PI * u).cos(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Step {
    /// -1..1
    pub value: f32,
    pub random: bool,
    pub curve: Curve,
    /// 0..1: where in the step the glide to the next one starts (1 = from the start).
    pub glide: f32,
}

impl Default for Step {
    fn default() -> Self {
        Self { value: 0.0, random: false, curve: Curve::Sine, glide: 1.0 }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum MidiSync {
    #[default]
    Off,
    Retrigger,
    Legato,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Xlfo {
    /// Free-running frequency in Hz.
    pub rate_hz: f32,
    /// Index into [`SYNC_BARS`] when synced to the host tempo.
    pub sync: Option<u8>,
    /// Synced cycle length multiplier, 0.5..2 (1.5 is dotted, 2/3 a triplet).
    pub offset: f32,
    /// -1..1: time balance between the first and last half of the steps.
    pub balance: f32,
    /// -1..1, added to every step's glide.
    pub glide: f32,
    /// 0..1 of a cycle.
    pub phase: f32,
    pub midi: MidiSync,
    /// Steps snap to semitones over a two-octave range.
    pub snap: bool,
    pub steps: Vec<Step>,
}

impl Default for Xlfo {
    fn default() -> Self {
        // Two steps gliding with a sine curve: a sine wave
        Self {
            rate_hz: 1.0,
            sync: None,
            offset: 1.0,
            balance: 0.0,
            glide: 0.0,
            phase: 0.0,
            midi: MidiSync::Off,
            snap: false,
            steps: vec![Step { value: 1.0, ..Step::default() }, Step { value: -1.0, ..Step::default() }],
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum Trigger {
    #[default]
    Input,
    Sidechain,
    Midi,
    /// The input of one band of a multiband plugin (0-based).
    Band(u8),
}

impl Trigger {
    pub fn name(self) -> &'static str {
        const BANDS: [&str; crate::engine::MAX_BAND_INPUTS] = ["Band 1", "Band 2", "Band 3", "Band 4", "Band 5", "Band 6"];
        match self {
            Trigger::Input => "Input",
            Trigger::Sidechain => "Side Chain",
            Trigger::Midi => "MIDI",
            Trigger::Band(b) => BANDS[(b as usize).min(BANDS.len() - 1)],
        }
    }

    /// Whether the plugin should play this signal while the Listen button is held.
    pub fn can_audition(self) -> bool {
        matches!(self, Trigger::Sidechain | Trigger::Band(_))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Eg {
    pub trigger: Trigger,
    pub threshold_db: f32,
    /// Neutral Sustain: the output is 0 during the sustain stage.
    pub neutral: bool,
    pub delay: f32,
    pub attack: f32,
    pub decay: f32,
    /// 0..1
    pub sustain: f32,
    pub hold: f32,
    pub release: f32,
    /// -1..1: from snappy (negative) through linear to slow-starting (positive).
    pub attack_slope: f32,
    pub decay_slope: f32,
    pub release_slope: f32,
}

impl Default for Eg {
    fn default() -> Self {
        Self {
            trigger: Trigger::Input,
            threshold_db: -30.0,
            neutral: false,
            delay: 0.0,
            attack: 0.01,
            decay: 0.3,
            sustain: 0.5,
            hold: 0.0,
            release: 0.4,
            attack_slope: 0.0,
            decay_slope: -0.5,
            release_slope: -0.5,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Ef {
    /// Input or Sidechain (MIDI isn't an audio signal).
    pub trigger: Trigger,
    pub attack: f32,
    pub release: f32,
    pub transient: bool,
    /// Sensitivity, -24..24 dB.
    pub gain_db: f32,
}

impl Default for Ef {
    fn default() -> Self {
        Self { trigger: Trigger::Input, attack: 0.005, release: 0.15, transient: false, gain_db: 0.0 }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum MidiInput {
    #[default]
    Velocity,
    Note,
    PitchBend,
    ModWheel,
    Aftertouch,
    Controller,
}

impl MidiInput {
    pub const ALL: [MidiInput; 6] = [MidiInput::Velocity, MidiInput::Note, MidiInput::PitchBend, MidiInput::ModWheel, MidiInput::Aftertouch, MidiInput::Controller];

    pub fn name(self) -> &'static str {
        match self {
            MidiInput::Velocity => "Velocity",
            MidiInput::Note => "Note",
            MidiInput::PitchBend => "Pitch Bend",
            MidiInput::ModWheel => "Mod Wheel",
            MidiInput::Aftertouch => "Aftertouch",
            MidiInput::Controller => "Controller",
        }
    }

    pub fn bipolar(self) -> bool {
        matches!(self, MidiInput::Note | MidiInput::PitchBend)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum Response {
    #[default]
    Linear,
    Exponential,
    Logarithmic,
    Square,
    SquareRoot,
    Sine,
}

impl Response {
    pub const ALL: [Response; 6] = [Response::Linear, Response::Exponential, Response::Logarithmic, Response::Square, Response::SquareRoot, Response::Sine];

    pub fn name(self) -> &'static str {
        match self {
            Response::Linear => "Linear",
            Response::Exponential => "Exponential",
            Response::Logarithmic => "Logarithmic",
            Response::Square => "Square",
            Response::SquareRoot => "Square Root",
            Response::Sine => "Sine",
        }
    }

    /// Shapes a value, keeping its sign.
    pub fn apply(self, x: f32) -> f32 {
        let a = x.abs().min(1.0);
        let k = 4.0f32;
        let y = match self {
            Response::Linear => a,
            Response::Exponential => ((k * a).exp() - 1.0) / (k.exp() - 1.0),
            Response::Logarithmic => (1.0 + (k.exp() - 1.0) * a).ln() / k,
            Response::Square => a * a,
            Response::SquareRoot => a.sqrt(),
            Response::Sine => 0.5 - 0.5 * (std::f32::consts::PI * a).cos(),
        };
        y.copysign(x)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct MidiSource {
    pub input: MidiInput,
    /// Controller number when the input is Controller.
    pub cc: u8,
    pub response: Response,
}

impl Default for MidiSource {
    fn default() -> Self {
        Self { input: MidiInput::Velocity, cc: 1, response: Response::Linear }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Xy {
    /// Which of the plugin's XY parameter pairs this controller moves (0..MAX_XY).
    pub index: u8,
    /// Slider mode: only the vertical axis.
    pub slider: bool,
    /// 0..1 instead of -1..1.
    pub unipolar: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type")]
pub enum SourceKind {
    Xlfo(Xlfo),
    Eg(Eg),
    Ef(Ef),
    Midi(MidiSource),
    Xy(Xy),
}

impl SourceKind {
    pub fn kind(&self) -> Kind {
        match self {
            SourceKind::Xlfo(_) => Kind::Xlfo,
            SourceKind::Eg(_) => Kind::Eg,
            SourceKind::Ef(_) => Kind::Ef,
            SourceKind::Midi(_) => Kind::Midi,
            SourceKind::Xy(_) => Kind::Xy,
        }
    }

    /// Number of outputs (an XY controller has X and Y).
    pub fn outputs(&self) -> u8 {
        match self {
            SourceKind::Xy(xy) if !xy.slider => 2,
            _ => 1,
        }
    }

    /// Whether the output runs -1..1 (otherwise 0..1).
    pub fn bipolar(&self) -> bool {
        match self {
            SourceKind::Xlfo(_) => true,
            SourceKind::Eg(eg) => eg.neutral,
            SourceKind::Ef(_) => false,
            SourceKind::Midi(m) => m.input.bipolar(),
            SourceKind::Xy(xy) => !xy.unipolar,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Source {
    pub id: u32,
    pub name: String,
    pub kind: SourceKind,
}

impl Source {
    /// The output's label: the name, plus X or Y for controllers with two outputs.
    pub fn output_name(&self, output: u8) -> String {
        if self.kind.outputs() > 1 {
            format!("{} {}", self.name, if output == 0 { "X" } else { "Y" })
        } else {
            self.name.clone()
        }
    }
}

/// A modulatable setting of a source itself.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Field {
    Rate,
    Balance,
    Glide,
    Phase,
    Threshold,
    Delay,
    Attack,
    Decay,
    Sustain,
    Hold,
    Release,
}

pub const FIELDS: usize = 11;

impl Field {
    pub fn index(self) -> usize {
        self as usize
    }

    pub fn name(self) -> &'static str {
        match self {
            Field::Rate => "Rate",
            Field::Balance => "Balance",
            Field::Glide => "Glide",
            Field::Phase => "Phase",
            Field::Threshold => "Threshold",
            Field::Delay => "Delay",
            Field::Attack => "Attack",
            Field::Decay => "Decay",
            Field::Sustain => "Sustain",
            Field::Hold => "Hold",
            Field::Release => "Release",
        }
    }
}

/// What a slot modulates.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Target {
    /// One of the plugin's targets, by its stable key (usually the parameter ID).
    Param(String),
    /// A setting of a source.
    Source { id: u32, field: Field },
    /// The level of another slot.
    Slot(u32),
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Slot {
    pub id: u32,
    pub source: u32,
    #[serde(default)]
    pub output: u8,
    pub target: Target,
    /// 0..1
    pub level: f32,
    #[serde(default)]
    pub invert: bool,
    #[serde(default = "yes")]
    pub enabled: bool,
}

fn yes() -> bool {
    true
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Patch {
    pub sources: Vec<Source>,
    pub slots: Vec<Slot>,
    pub next_id: u32,
}

impl Default for Patch {
    fn default() -> Self {
        Self { sources: Vec::new(), slots: Vec::new(), next_id: 1 }
    }
}

impl Patch {
    pub fn source(&self, id: u32) -> Option<&Source> {
        self.sources.iter().find(|s| s.id == id)
    }

    pub fn source_mut(&mut self, id: u32) -> Option<&mut Source> {
        self.sources.iter_mut().find(|s| s.id == id)
    }

    pub fn slot(&self, id: u32) -> Option<&Slot> {
        self.slots.iter().find(|s| s.id == id)
    }

    pub fn slot_mut(&mut self, id: u32) -> Option<&mut Slot> {
        self.slots.iter_mut().find(|s| s.id == id)
    }

    fn take_id(&mut self) -> u32 {
        let used = |id: u32| self.sources.iter().any(|s| s.id == id) || self.slots.iter().any(|s| s.id == id);
        let mut id = self.next_id.max(1);
        while used(id) {
            id += 1;
        }
        self.next_id = id + 1;
        id
    }

    /// The lowest-numbered name like "XLFO 2" that isn't taken yet.
    fn fresh_name(&self, base: &str) -> String {
        let mut n = 1;
        loop {
            let name = format!("{base} {n}");
            if !self.sources.iter().any(|s| s.name == name) {
                return name;
            }
            n += 1;
        }
    }

    /// The first free XY parameter pair, if any.
    pub fn free_xy(&self) -> Option<u8> {
        (0..MAX_XY as u8).find(|i| !self.sources.iter().any(|s| matches!(&s.kind, SourceKind::Xy(xy) if xy.index == *i)))
    }

    /// Adds a source with the given settings (or its kind's defaults). Returns its ID, or `None`
    /// when the patch is full (or no XY parameter pair is free).
    pub fn add_source(&mut self, kind: SourceKind) -> Option<u32> {
        if self.sources.len() >= MAX_SOURCES {
            return None;
        }
        let kind = match kind {
            SourceKind::Xy(mut xy) => {
                xy.index = self.free_xy()?;
                SourceKind::Xy(xy)
            }
            k => k,
        };
        let base = match &kind {
            SourceKind::Xy(xy) if xy.slider => "Slider",
            k => k.kind().short(),
        };
        let name = self.fresh_name(base);
        let id = self.take_id();
        self.sources.push(Source { id, name, kind });
        Some(id)
    }

    /// Removes a source with all of its slots and the slots modulating its settings.
    pub fn remove_source(&mut self, id: u32) {
        self.sources.retain(|s| s.id != id);
        let doomed: Vec<u32> = self
            .slots
            .iter()
            .filter(|s| s.source == id || matches!(s.target, Target::Source { id: t, .. } if t == id))
            .map(|s| s.id)
            .collect();
        for s in doomed {
            self.remove_slot(s);
        }
    }

    /// Removes a slot and every slot modulating its level.
    pub fn remove_slot(&mut self, id: u32) {
        let children: Vec<u32> = self.slots.iter().filter(|s| s.target == Target::Slot(id)).map(|s| s.id).collect();
        self.slots.retain(|s| s.id != id);
        for c in children {
            self.remove_slot(c);
        }
    }

    /// Whether `source` may modulate `target` without creating a loop.
    pub fn can_connect(&self, source: u32, target: &Target) -> bool {
        match target {
            Target::Param(_) => true,
            // A source may modulate other sources' settings (that's evaluated a tick later)
            Target::Source { id, .. } => self.source(*id).is_some(),
            Target::Slot(slot) => {
                // Not a slot of this source, nor one further up a chain that this source feeds
                let mut cur = Some(*slot);
                let mut hops = 0;
                while let Some(c) = cur {
                    let Some(s) = self.slot(c) else { return false };
                    if s.source == source || hops > MAX_SLOTS {
                        return false;
                    }
                    cur = match s.target {
                        Target::Slot(next) => Some(next),
                        _ => None,
                    };
                    hops += 1;
                }
                true
            }
        }
    }

    /// Connects a source output to a target with a new slot. Returns the slot's ID.
    pub fn connect(&mut self, source: u32, output: u8, target: Target, level: f32) -> Option<u32> {
        if self.slots.len() >= MAX_SLOTS || !self.can_connect(source, &target) {
            return None;
        }
        let id = self.take_id();
        self.slots.push(Slot { id, source, output, target, level: level.clamp(0.0, 1.0), invert: false, enabled: true });
        Some(id)
    }

    /// Renames plugin targets, for plugins whose controls move around (bands that are inserted
    /// or removed). `f` returns the new key, or `None` to remove the slots aimed at that target.
    pub fn remap_params(&mut self, f: impl Fn(&str) -> Option<String>) {
        let mut doomed = Vec::new();
        for s in &mut self.slots {
            if let Target::Param(key) = &s.target {
                match f(key) {
                    Some(k) => s.target = Target::Param(k),
                    None => doomed.push(s.id),
                }
            }
        }
        for id in doomed {
            self.remove_slot(id);
        }
    }

    /// Slots aimed at `target` directly.
    pub fn slots_for<'a>(&'a self, target: &'a Target) -> impl Iterator<Item = &'a Slot> {
        self.slots.iter().filter(move |s| &s.target == target)
    }

    /// Whether any slot (or a slot's level) affects `target`.
    pub fn is_modulated(&self, target: &Target) -> bool {
        self.slots.iter().any(|s| &s.target == target)
    }

    /// The kinds of source modulating `target`, for its indicator dots.
    pub fn kinds_for(&self, target: &Target) -> Vec<(Kind, u32)> {
        let mut out: Vec<(Kind, u32)> = Vec::new();
        for s in self.slots_for(target) {
            if let Some(src) = self.source(s.source) {
                if !out.iter().any(|(_, id)| *id == src.id) {
                    out.push((src.kind.kind(), src.id));
                }
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_names_and_removal() {
        let mut p = Patch::default();
        let a = p.add_source(SourceKind::Xlfo(Xlfo::default())).unwrap();
        let b = p.add_source(SourceKind::Eg(Eg::default())).unwrap();
        let c = p.add_source(SourceKind::Xlfo(Xlfo::default())).unwrap();
        assert_eq!(p.source(a).unwrap().name, "XLFO 1");
        assert_eq!(p.source(c).unwrap().name, "XLFO 2");
        let s1 = p.connect(a, 0, Target::Param("time".into()), 0.5).unwrap();
        let s2 = p.connect(b, 0, Target::Slot(s1), 0.5).unwrap();
        // b's slot already feeds s1, so s1's source can't modulate s2 (a loop)
        assert!(!p.can_connect(a, &Target::Slot(s2)));
        assert!(p.can_connect(c, &Target::Slot(s2)));
        p.connect(c, 0, Target::Source { id: a, field: Field::Rate }, 0.3).unwrap();
        p.remove_source(a);
        assert!(p.slots.is_empty(), "slots of a, and the slot feeding a's slot, are gone");
        assert!(p.slot(s2).is_none());
    }

    #[test]
    fn xy_pool_and_round_trip() {
        let mut p = Patch::default();
        for _ in 0..MAX_XY {
            assert!(p.add_source(SourceKind::Xy(Xy::default())).is_some());
        }
        assert!(p.add_source(SourceKind::Xy(Xy::default())).is_none());
        let json = serde_json::to_string(&p).unwrap();
        let back: Patch = serde_json::from_str(&json).unwrap();
        assert_eq!(back, p);
    }
}
