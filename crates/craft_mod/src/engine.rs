//! The real-time side: a compiled, fixed-size copy of the patch, the sources' running state,
//! and the per-target modulation amounts.
//!
//! Every source gives a value of -1..1 (bipolar) or 0..1. A slot adds `value * level` (negated
//! when inverted) to its target, in the target's normalized range, so a full-level slot driven
//! by a full-scale bipolar source sweeps the whole range either way. When a snapping XLFO drives
//! a frequency target, 1.0 is one octave instead, so -1..1 covers exactly two octaves.
//!
//! Modulation of a source's own settings (an XLFO's rate, an EG's attack) is applied one tick
//! later, which keeps any chain of sources free of feedback loops.

use crate::patch::*;
use atomic_float::AtomicF32;
use craft_rt::{latest, LatestReceiver, LatestSender};
use std::sync::atomic::{AtomicU32, AtomicU64, AtomicUsize, Ordering};
use std::sync::Mutex;

/// The most targets a plugin can declare.
pub const MAX_TARGETS: usize = 192;

/// A plugin-side modulation target.
#[derive(Debug, Clone, Copy)]
pub struct TargetDef {
    /// Stable key stored in patches (normally the parameter ID).
    pub key: &'static str,
    pub name: &'static str,
    /// For frequency targets: octaves covered by the normalized range (snapping XLFOs use it).
    pub octaves: f32,
}

impl TargetDef {
    pub const fn new(key: &'static str, name: &'static str) -> Self {
        Self { key, name, octaves: 0.0 }
    }

    pub const fn freq(key: &'static str, name: &'static str, octaves: f32) -> Self {
        Self { key, name, octaves }
    }
}

pub fn index_of(targets: &[TargetDef], key: &str) -> Option<usize> {
    targets.iter().position(|t| t.key == key)
}

pub fn log_norm(v: f32, lo: f32, hi: f32) -> f32 {
    ((v.max(lo) / lo).ln() / (hi / lo).ln()).clamp(0.0, 1.0)
}

pub fn log_denorm(n: f32, lo: f32, hi: f32) -> f32 {
    lo * (hi / lo).powf(n.clamp(0.0, 1.0))
}

/// A source setting's value after adding `off` (normalized) to `base` (plain).
pub fn field_value(field: Field, base: f32, off: f32, synced: bool) -> f32 {
    if off == 0.0 {
        return base;
    }
    match field {
        Field::Rate if synced => log_denorm(log_norm(base, OFFSET_MIN, OFFSET_MAX) + off, OFFSET_MIN, OFFSET_MAX),
        Field::Rate => log_denorm(log_norm(base, RATE_MIN, RATE_MAX) + off, RATE_MIN, RATE_MAX),
        Field::Balance | Field::Glide => (base + 2.0 * off).clamp(-1.0, 1.0),
        Field::Phase => (base + off).rem_euclid(1.0),
        Field::Threshold => (base - off * THRESHOLD_MIN).clamp(THRESHOLD_MIN, 0.0),
        Field::Sustain => (base + off).clamp(0.0, 1.0),
        Field::Delay | Field::Attack | Field::Decay | Field::Hold | Field::Release => {
            let v = log_denorm(log_norm(base.max(TIME_MIN), TIME_MIN, TIME_MAX) + off, TIME_MIN, TIME_MAX);
            if v <= TIME_MIN * 1.01 {
                0.0
            } else {
                v
            }
        }
    }
}

/// A segment curve on 0..1 (`slope` -1..1; 0 is linear).
pub fn segment(u: f32, slope: f32) -> f32 {
    let u = u.clamp(0.0, 1.0);
    let k = slope * 6.0;
    if k.abs() < 1e-3 {
        u
    } else {
        ((k * u).exp() - 1.0) / (k.exp() - 1.0)
    }
}

/// The XLFO's value at `phase` (0..1, phase offset already added). `rand` holds the current
/// values of random steps. Returns the value and the step it falls in.
pub fn xlfo_value(steps: &[Step], phase: f32, balance: f32, glide: f32, snap: bool, rand: &[f32]) -> (f32, usize) {
    let n = steps.len();
    if n == 0 {
        return (0.0, 0);
    }
    let phase = phase.rem_euclid(1.0);
    // Balance moves where the first half of the steps ends
    let split = 0.5 + 0.45 * balance.clamp(-1.0, 1.0);
    let warped = if phase < split { 0.5 * phase / split } else { 0.5 + 0.5 * (phase - split) / (1.0 - split) };
    let p = warped * n as f32;
    let k = (p as usize).min(n - 1);
    let frac = p - k as f32;
    let value = |i: usize| {
        let v = if steps[i].random { rand.get(i).copied().unwrap_or(0.0) } else { steps[i].value };
        if snap {
            (v * 12.0).round() / 12.0
        } else {
            v
        }
    };
    let g = (steps[k].glide + glide).clamp(0.0, 1.0);
    let start = 1.0 - g;
    let v = if g <= 1e-4 || frac < start {
        value(k)
    } else {
        let u = (frac - start) / g;
        let a = value(k);
        a + (value((k + 1) % n) - a) * steps[k].curve.apply(u)
    };
    (v, k)
}

#[derive(Debug, Clone, Copy)]
pub struct CXlfo {
    pub rate_hz: f32,
    pub sync: Option<u8>,
    pub offset: f32,
    pub balance: f32,
    pub glide: f32,
    pub phase: f32,
    pub midi: MidiSync,
    pub snap: bool,
    pub steps: [Step; MAX_STEPS],
    pub n: usize,
}

#[derive(Debug, Clone, Copy)]
pub enum CKind {
    Empty,
    Xlfo(CXlfo),
    Eg(Eg),
    Ef(Ef),
    Midi(MidiSource),
    Xy(Xy),
}

#[derive(Debug, Clone, Copy)]
pub struct CSource {
    pub id: u32,
    pub kind: CKind,
}

#[derive(Debug, Clone, Copy)]
pub enum CTarget {
    None,
    Param(u16),
    Field(u8, Field),
    Slot(u8),
}

#[derive(Debug, Clone, Copy)]
pub struct CSlot {
    pub id: u32,
    pub source: u8,
    pub output: u8,
    pub target: CTarget,
    pub level: f32,
    /// +1, -1 when inverted, 0 when disabled.
    pub sign: f32,
    /// Normalized amount per unit of source value.
    pub scale: f32,
}

const EMPTY_SOURCE: CSource = CSource { id: 0, kind: CKind::Empty };
const EMPTY_SLOT: CSlot = CSlot { id: 0, source: 0, output: 0, target: CTarget::None, level: 0.0, sign: 0.0, scale: 1.0 };

/// The patch in fixed-size form, ready for the audio thread.
#[derive(Debug, Clone, Copy)]
pub struct Compiled {
    pub version: u64,
    pub sources: [CSource; MAX_SOURCES],
    pub n_sources: usize,
    pub slots: [CSlot; MAX_SLOTS],
    pub n_slots: usize,
    /// Slot indices in evaluation order: slots modulating other slots' levels come first.
    pub order: [u8; MAX_SLOTS],
}

impl Default for Compiled {
    fn default() -> Self {
        Self {
            version: 0,
            sources: [EMPTY_SOURCE; MAX_SOURCES],
            n_sources: 0,
            slots: [EMPTY_SLOT; MAX_SLOTS],
            n_slots: 0,
            order: [0; MAX_SLOTS],
        }
    }
}

pub fn compile(patch: &Patch, targets: &[TargetDef]) -> Compiled {
    let mut c = Compiled::default();
    for (i, s) in patch.sources.iter().take(MAX_SOURCES).enumerate() {
        let kind = match &s.kind {
            SourceKind::Xlfo(x) => {
                let mut steps = [Step::default(); MAX_STEPS];
                let n = x.steps.len().clamp(1, MAX_STEPS);
                for (d, s) in steps.iter_mut().zip(&x.steps) {
                    *d = *s;
                }
                if x.steps.is_empty() {
                    steps[0].value = 0.0;
                }
                CKind::Xlfo(CXlfo {
                    rate_hz: x.rate_hz.clamp(RATE_MIN, RATE_MAX),
                    sync: x.sync.filter(|&k| (k as usize) < SYNC_BARS.len()),
                    offset: x.offset.clamp(OFFSET_MIN, OFFSET_MAX),
                    balance: x.balance,
                    glide: x.glide,
                    phase: x.phase,
                    midi: x.midi,
                    snap: x.snap,
                    steps,
                    n,
                })
            }
            SourceKind::Eg(e) => CKind::Eg(*e),
            SourceKind::Ef(e) => CKind::Ef(*e),
            SourceKind::Midi(m) => CKind::Midi(*m),
            SourceKind::Xy(x) => CKind::Xy(*x),
        };
        c.sources[i] = CSource { id: s.id, kind };
        c.n_sources = i + 1;
    }
    let source_index = |id: u32| patch.sources.iter().take(MAX_SOURCES).position(|s| s.id == id);
    let slots: Vec<&Slot> = patch.slots.iter().filter(|s| source_index(s.source).is_some()).take(MAX_SLOTS).collect();
    let slot_index = |id: u32| slots.iter().position(|s| s.id == id);
    for (i, s) in slots.iter().enumerate() {
        let src = source_index(s.source).unwrap_or(0);
        let snap = matches!(&patch.sources[src].kind, SourceKind::Xlfo(x) if x.snap);
        let mut scale = 1.0;
        let target = match &s.target {
            Target::Param(key) => match index_of(targets, key).filter(|&t| t < MAX_TARGETS) {
                Some(t) => {
                    if snap && targets[t].octaves > 0.0 {
                        scale = 1.0 / targets[t].octaves;
                    }
                    CTarget::Param(t as u16)
                }
                None => CTarget::None,
            },
            Target::Source { id, field } => source_index(*id).map_or(CTarget::None, |j| CTarget::Field(j as u8, *field)),
            Target::Slot(id) => slot_index(*id).filter(|&j| j != i).map_or(CTarget::None, |j| CTarget::Slot(j as u8)),
        };
        c.slots[i] = CSlot {
            id: s.id,
            source: src as u8,
            output: s.output,
            target,
            level: s.level.clamp(0.0, 1.0),
            sign: if !s.enabled {
                0.0
            } else if s.invert {
                -1.0
            } else {
                1.0
            },
            scale,
        };
        c.n_slots = i + 1;
    }
    // Depth: how many slot levels a slot's value passes through. Deeper ones go first.
    let n = c.n_slots;
    let depth = |mut i: usize| {
        let mut d = 0;
        while let CTarget::Slot(j) = c.slots[i].target {
            d += 1;
            i = j as usize;
            if d > n {
                break;
            }
        }
        d
    };
    let mut order: Vec<(usize, usize)> = (0..n).map(|i| (depth(i), i)).collect();
    order.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)));
    for (k, (_, i)) in order.into_iter().enumerate() {
        c.order[k] = i as u8;
    }
    c
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Stage {
    #[default]
    Idle,
    Delay,
    Attack,
    Decay,
    Sustain,
    Hold,
    Release,
}

#[derive(Debug, Clone, Copy)]
struct State {
    id: u32,
    phase: f64,
    step: usize,
    rand: [f32; MAX_STEPS],
    stage: Stage,
    level: f32,
    t: f32,
    from: f32,
    gate: bool,
    det: f32,
    env: f32,
    fast: f32,
    slow: f32,
    meter: f32,
    out: [f32; 2],
}

impl Default for State {
    fn default() -> Self {
        Self {
            id: 0,
            phase: 0.0,
            step: usize::MAX,
            rand: [0.0; MAX_STEPS],
            stage: Stage::Idle,
            level: 0.0,
            t: 0.0,
            from: 0.0,
            gate: false,
            det: 0.0,
            env: 0.0,
            fast: 0.0,
            slow: 0.0,
            meter: -100.0,
            out: [0.0; 2],
        }
    }
}

#[derive(Debug, Clone, Copy, Default)]
pub struct Level {
    pub peak: f32,
    pub rms: f32,
}

/// What the plugin knows about the current tick.
#[derive(Debug, Clone, Copy)]
pub struct TickInput {
    pub samples: usize,
    pub sample_rate: f32,
    pub tempo: f64,
    /// Host position in quarter notes at the start of the tick, while playing.
    pub beats: Option<f64>,
    pub input: Level,
    pub sidechain: Level,
    /// The inputs of the bands of a multiband plugin (unused ones stay silent).
    pub bands: [Level; MAX_BAND_INPUTS],
    /// The XY parameters, normalized 0..1.
    pub xy: [[f32; 2]; MAX_XY],
}

/// Band inputs a multiband plugin can offer as triggers.
pub const MAX_BAND_INPUTS: usize = 6;

impl TickInput {
    /// The level of the signal a source triggers on.
    fn level(&self, t: Trigger) -> Level {
        match t {
            Trigger::Sidechain => self.sidechain,
            Trigger::Band(b) => self.bands.get(b as usize).copied().unwrap_or_default(),
            _ => self.input,
        }
    }
}

struct MidiState {
    held: [bool; 128],
    n_held: u32,
    velocity: f32,
    note: f32,
    bend: f32,
    pressure: f32,
    cc: [f32; 128],
    /// A note started since the last tick, and whether no other note was held then.
    note_on: bool,
    first: bool,
}

impl Default for MidiState {
    fn default() -> Self {
        Self { held: [false; 128], n_held: 0, velocity: 0.0, note: 0.0, bend: 0.0, pressure: 0.0, cc: [0.0; 128], note_on: false, first: false }
    }
}

fn db(x: f32) -> f32 {
    20.0 * x.max(1e-6).log10()
}

pub struct ModEngine {
    c: Box<Compiled>,
    inbox: Option<LatestReceiver<Compiled>>,
    st: Box<[State; MAX_SOURCES]>,
    field_off: Box<[[f32; FIELDS]; MAX_SOURCES]>,
    field_next: Box<[[f32; FIELDS]; MAX_SOURCES]>,
    slot_add: [f32; MAX_SLOTS],
    slot_val: [f32; MAX_SLOTS],
    target_off: Box<[f32; MAX_TARGETS]>,
    midi: MidiState,
    rng: u32,
    publish_count: u32,
}

impl Default for ModEngine {
    fn default() -> Self {
        Self::new()
    }
}

impl ModEngine {
    pub fn new() -> Self {
        Self {
            c: Box::default(),
            inbox: None,
            st: Box::new([State::default(); MAX_SOURCES]),
            field_off: Box::new([[0.0; FIELDS]; MAX_SOURCES]),
            field_next: Box::new([[0.0; FIELDS]; MAX_SOURCES]),
            slot_add: [0.0; MAX_SLOTS],
            slot_val: [0.0; MAX_SLOTS],
            target_off: Box::new([0.0; MAX_TARGETS]),
            midi: MidiState::default(),
            rng: 0x2545_f491,
            publish_count: 0,
        }
    }

    /// Take this engine's receive end from a shared patch handle. Call on the control or
    /// plugin-construction thread, before `sync` starts running on audio.
    pub fn attach(&mut self, shared: &ModShared) {
        self.inbox = shared.take_receiver();
    }

    /// Whether any slot is connected (when not, every offset is zero).
    pub fn is_active(&self) -> bool {
        self.c.n_slots > 0
    }

    /// The modulation of a plugin target, normalized.
    #[inline]
    pub fn offset(&self, target: usize) -> f32 {
        self.target_off.get(target).copied().unwrap_or(0.0)
    }

    /// Takes over a newly compiled patch, keeping the running state of sources that stay.
    pub fn adopt(&mut self, c: &Compiled) {
        let old = *self.st;
        let old_fields = *self.field_off;
        for i in 0..MAX_SOURCES {
            let id = c.sources[i].id;
            let prev = (i < c.n_sources).then(|| (0..MAX_SOURCES).find(|&j| old[j].id == id && id != 0)).flatten();
            match prev {
                Some(j) => {
                    self.st[i] = old[j];
                    self.field_off[i] = old_fields[j];
                }
                None => {
                    self.st[i] = State { id, ..State::default() };
                    self.field_off[i] = [0.0; FIELDS];
                }
            }
        }
        *self.c = *c;
    }

    /// Picks up the patch the editor published last, if it changed (never blocks).
    pub fn sync(&mut self) {
        let Some(inbox) = self.inbox.as_mut() else { return };
        if let Some(c) = inbox.take_latest() {
            if c.version != self.c.version {
                self.adopt(&c);
            }
        }
    }

    pub fn reset(&mut self) {
        for s in self.st.iter_mut() {
            *s = State { id: s.id, ..State::default() };
        }
        *self.field_off = [[0.0; FIELDS]; MAX_SOURCES];
        *self.target_off = [0.0; MAX_TARGETS];
        let cc = self.midi.cc;
        self.midi = MidiState { cc, ..MidiState::default() };
    }

    pub fn note_on(&mut self, note: u8, velocity: f32) {
        let n = (note as usize).min(127);
        self.midi.first = self.midi.n_held == 0;
        if !self.midi.held[n] {
            self.midi.held[n] = true;
            self.midi.n_held += 1;
        }
        self.midi.velocity = velocity.clamp(0.0, 1.0);
        self.midi.note = ((note as f32 - 60.0) / 64.0).clamp(-1.0, 1.0);
        self.midi.note_on = true;
    }

    pub fn note_off(&mut self, note: u8) {
        let n = (note as usize).min(127);
        if self.midi.held[n] {
            self.midi.held[n] = false;
            self.midi.n_held = self.midi.n_held.saturating_sub(1);
        }
    }

    pub fn all_notes_off(&mut self) {
        self.midi.held = [false; 128];
        self.midi.n_held = 0;
    }

    pub fn cc(&mut self, cc: u8, value: f32) {
        self.midi.cc[(cc as usize).min(127)] = value.clamp(0.0, 1.0);
    }

    /// -1..1
    pub fn pitch_bend(&mut self, value: f32) {
        self.midi.bend = value.clamp(-1.0, 1.0);
    }

    pub fn pressure(&mut self, value: f32) {
        self.midi.pressure = value.clamp(0.0, 1.0);
    }

    fn random(&mut self) -> f32 {
        self.rng ^= self.rng << 13;
        self.rng ^= self.rng >> 17;
        self.rng ^= self.rng << 5;
        (self.rng as f32 / u32::MAX as f32) * 2.0 - 1.0
    }

    /// Advances every source by one tick and recomputes all offsets.
    pub fn tick(&mut self, inp: &TickInput) {
        let n_src = self.c.n_sources;
        if n_src == 0 {
            self.midi.note_on = false;
            return;
        }
        let dt = inp.samples as f32 / inp.sample_rate.max(1.0);
        let note_on = std::mem::take(&mut self.midi.note_on);
        for i in 0..n_src {
            let kind = self.c.sources[i].kind;
            let off = self.field_off[i];
            let f = |field: Field, base: f32| field_value(field, base, off[field.index()], false);
            match kind {
                CKind::Empty => {}
                CKind::Xlfo(x) => {
                    let synced = x.sync.is_some();
                    let rate = field_value(Field::Rate, if synced { x.offset } else { x.rate_hz }, off[Field::Rate.index()], synced);
                    if let (Some(k), true) = (x.sync, inp.tempo > 0.0) {
                        // The offset multiplies the cycle length (150% is dotted)
                        let beats_per_cycle = SYNC_BARS[k as usize].1 * 4.0 * rate as f64;
                        let cycles_per_beat = 1.0 / beats_per_cycle;
                        match inp.beats {
                            // Locked to the song position unless the speed is being modulated
                            Some(b) if off[Field::Rate.index()] == 0.0 => self.st[i].phase = (b * cycles_per_beat).rem_euclid(1.0),
                            _ => self.st[i].phase += dt as f64 * inp.tempo / 60.0 * cycles_per_beat,
                        }
                    } else {
                        self.st[i].phase += (dt * rate) as f64;
                    }
                    let restart = note_on && (x.midi == MidiSync::Retrigger || (x.midi == MidiSync::Legato && self.midi.first));
                    if restart {
                        self.st[i].phase = 0.0;
                    }
                    self.st[i].phase = self.st[i].phase.rem_euclid(1.0);
                    let phase = (self.st[i].phase as f32 + f(Field::Phase, x.phase)).rem_euclid(1.0);
                    let steps = &x.steps[..x.n];
                    // A random step draws a new value each time it starts
                    let (_, k) = xlfo_value(steps, phase, f(Field::Balance, x.balance), f(Field::Glide, x.glide), false, &self.st[i].rand);
                    if k != self.st[i].step {
                        self.st[i].step = k;
                        if steps[k].random {
                            self.st[i].rand[k] = self.random();
                        }
                        // The next step too, so a glide into it already knows its value
                        let next = (k + 1) % x.n;
                        if steps[next].random && x.n > 1 {
                            self.st[i].rand[next] = self.random();
                        }
                    }
                    let (v, _) = xlfo_value(steps, phase, f(Field::Balance, x.balance), f(Field::Glide, x.glide), x.snap, &self.st[i].rand);
                    self.st[i].out = [v, v];
                    self.st[i].meter = phase;
                }
                CKind::Eg(e) => {
                    let threshold = f(Field::Threshold, e.threshold_db);
                    let st = &mut self.st[i];
                    let (gate, retrigger) = match e.trigger {
                        Trigger::Midi => (self.midi.n_held > 0, note_on),
                        t => {
                            let lv = inp.level(t).peak;
                            st.det = lv.max(st.det * (-dt / 0.03).exp());
                            let level = db(st.det);
                            st.meter = level;
                            let open = if st.gate { level > threshold - 6.0 } else { level > threshold };
                            (open, false)
                        }
                    };
                    let times = [
                        f(Field::Delay, e.delay),
                        f(Field::Attack, e.attack),
                        f(Field::Decay, e.decay),
                        f(Field::Hold, e.hold),
                        f(Field::Release, e.release),
                    ];
                    let sustain = f(Field::Sustain, e.sustain);
                    eg_step(st, &e, gate, retrigger, dt, times, sustain);
                    let v = if e.neutral { st.level - sustain } else { st.level };
                    st.out = [v, v];
                }
                CKind::Ef(e) => {
                    let st = &mut self.st[i];
                    let lv = inp.level(e.trigger).rms;
                    let coef = |t: f32| 1.0 - (-dt / t.max(1e-4)).exp();
                    let attack = f(Field::Attack, e.attack);
                    let release = f(Field::Release, e.release);
                    let gain = 10f32.powf(e.gain_db / 20.0);
                    let v = if e.transient {
                        st.fast += (lv - st.fast) * coef(if lv > st.fast { 0.0005 } else { 0.015 });
                        st.slow += (lv - st.slow) * coef(if lv > st.slow { 0.025 } else { 0.25 });
                        let burst = ((db(st.fast) - db(st.slow)) / 12.0 * gain).clamp(0.0, 1.0);
                        st.env += (burst - st.env) * coef(if burst > st.env { attack } else { release });
                        st.meter = db(st.fast);
                        st.env
                    } else {
                        st.env += (lv - st.env) * coef(if lv > st.env { attack } else { release });
                        st.meter = db(st.env);
                        ((db(st.env * gain) + 54.0) / 54.0).clamp(0.0, 1.0)
                    };
                    st.out = [v, v];
                }
                CKind::Midi(m) => {
                    let raw = match m.input {
                        MidiInput::Velocity => self.midi.velocity,
                        MidiInput::Note => self.midi.note,
                        MidiInput::PitchBend => self.midi.bend,
                        MidiInput::ModWheel => self.midi.cc[1],
                        MidiInput::Aftertouch => self.midi.pressure,
                        MidiInput::Controller => self.midi.cc[(m.cc as usize).min(127)],
                    };
                    let v = m.response.apply(raw);
                    self.st[i].out = [v, v];
                    self.st[i].meter = raw;
                }
                CKind::Xy(x) => {
                    let xy = inp.xy[(x.index as usize).min(MAX_XY - 1)];
                    let map = |v: f32| if x.unipolar { v.clamp(0.0, 1.0) } else { v.clamp(0.0, 1.0) * 2.0 - 1.0 };
                    self.st[i].out = if x.slider { [map(xy[1]), map(xy[1])] } else { [map(xy[0]), map(xy[1])] };
                }
            }
        }

        // The slots: levels first (deepest chains first), then the targets
        let n = self.c.n_slots;
        self.slot_add[..n].fill(0.0);
        self.target_off.fill(0.0);
        for row in self.field_next.iter_mut().take(n_src) {
            *row = [0.0; FIELDS];
        }
        for k in 0..n {
            let i = self.c.order[k] as usize;
            let s = self.c.slots[i];
            let v = self.st[s.source as usize].out[(s.output as usize).min(1)];
            let level = (s.level + self.slot_add[i]).clamp(0.0, 1.0);
            let c = s.sign * level * v;
            self.slot_val[i] = c;
            match s.target {
                CTarget::None => {}
                CTarget::Param(t) => self.target_off[t as usize] += c * s.scale,
                CTarget::Field(j, field) => self.field_next[j as usize][field.index()] += c,
                CTarget::Slot(j) => self.slot_add[j as usize] += c,
            }
        }
        std::mem::swap(&mut self.field_off, &mut self.field_next);
    }

    /// Copies the live values for the editor (every few ticks, cheaply).
    pub fn publish(&mut self, live: &Live) {
        self.publish_count += 1;
        if !self.publish_count.is_multiple_of(4) {
            return;
        }
        let c = &self.c;
        live.n_sources.store(c.n_sources, Ordering::Relaxed);
        for i in 0..c.n_sources {
            live.ids[i].store(c.sources[i].id, Ordering::Relaxed);
            live.out[i][0].store(self.st[i].out[0], Ordering::Relaxed);
            live.out[i][1].store(self.st[i].out[1], Ordering::Relaxed);
            live.meter[i].store(self.st[i].meter, Ordering::Relaxed);
            live.stage[i].store(self.st[i].stage as u32, Ordering::Relaxed);
            live.level[i].store(self.st[i].level, Ordering::Relaxed);
            for f in 0..FIELDS {
                live.fields[i][f].store(self.field_off[i][f], Ordering::Relaxed);
            }
        }
        live.n_slots.store(c.n_slots, Ordering::Relaxed);
        for i in 0..c.n_slots {
            live.slot_ids[i].store(c.slots[i].id, Ordering::Relaxed);
            live.slot_val[i].store(self.slot_val[i], Ordering::Relaxed);
        }
        for (d, s) in live.targets.iter().zip(self.target_off.iter()) {
            d.store(*s, Ordering::Relaxed);
        }
    }
}

fn eg_step(st: &mut State, e: &Eg, gate: bool, retrigger: bool, dt: f32, times: [f32; 5], sustain: f32) {
    let [delay, attack, decay, hold, release] = times;
    let start = |st: &mut State| {
        st.t = 0.0;
        st.from = st.level;
        st.stage = if delay > 1e-4 { Stage::Delay } else { Stage::Attack };
    };
    if gate && (!st.gate || retrigger) {
        start(st);
    } else if !gate && st.gate && matches!(st.stage, Stage::Delay | Stage::Attack | Stage::Decay | Stage::Sustain) {
        st.t = 0.0;
        st.stage = Stage::Hold;
    }
    st.gate = gate;
    st.t += dt;
    match st.stage {
        Stage::Idle => st.level = 0.0,
        Stage::Delay => {
            if st.t >= delay {
                st.t = 0.0;
                st.from = st.level;
                st.stage = Stage::Attack;
            }
        }
        Stage::Attack => {
            let u = if attack > 1e-4 { st.t / attack } else { 1.0 };
            st.level = st.from + (1.0 - st.from) * segment(u, e.attack_slope);
            if u >= 1.0 {
                st.level = 1.0;
                st.t = 0.0;
                st.stage = Stage::Decay;
            }
        }
        Stage::Decay => {
            let u = if decay > 1e-4 { st.t / decay } else { 1.0 };
            st.level = 1.0 - (1.0 - sustain) * segment(u, e.decay_slope);
            if u >= 1.0 {
                st.stage = Stage::Sustain;
            }
        }
        Stage::Sustain => st.level = sustain,
        Stage::Hold => {
            if st.t >= hold {
                st.t = 0.0;
                st.from = st.level;
                st.stage = Stage::Release;
            }
        }
        Stage::Release => {
            let u = if release > 1e-4 { st.t / release } else { 1.0 };
            st.level = st.from * (1.0 - segment(u, e.release_slope));
            if u >= 1.0 {
                st.level = 0.0;
                st.stage = Stage::Idle;
            }
        }
    }
}

/// Live values for the editor, written by the audio thread.
pub struct Live {
    pub n_sources: AtomicUsize,
    pub ids: [AtomicU32; MAX_SOURCES],
    pub out: [[AtomicF32; 2]; MAX_SOURCES],
    /// XLFO: the phase. EG and EF: the trigger level in dB. MIDI: the raw input.
    pub meter: [AtomicF32; MAX_SOURCES],
    /// EG stage (as `Stage as u32`) and level.
    pub stage: [AtomicU32; MAX_SOURCES],
    pub level: [AtomicF32; MAX_SOURCES],
    pub fields: [[AtomicF32; FIELDS]; MAX_SOURCES],
    pub n_slots: AtomicUsize,
    pub slot_ids: [AtomicU32; MAX_SLOTS],
    pub slot_val: [AtomicF32; MAX_SLOTS],
    pub targets: [AtomicF32; MAX_TARGETS],
}

impl Default for Live {
    fn default() -> Self {
        Self {
            n_sources: AtomicUsize::new(0),
            ids: std::array::from_fn(|_| AtomicU32::new(0)),
            out: std::array::from_fn(|_| [AtomicF32::new(0.0), AtomicF32::new(0.0)]),
            meter: std::array::from_fn(|_| AtomicF32::new(-100.0)),
            stage: std::array::from_fn(|_| AtomicU32::new(0)),
            level: std::array::from_fn(|_| AtomicF32::new(0.0)),
            fields: std::array::from_fn(|_| std::array::from_fn(|_| AtomicF32::new(0.0))),
            n_slots: AtomicUsize::new(0),
            slot_ids: std::array::from_fn(|_| AtomicU32::new(0)),
            slot_val: std::array::from_fn(|_| AtomicF32::new(0.0)),
            targets: std::array::from_fn(|_| AtomicF32::new(0.0)),
        }
    }
}

impl Live {
    fn source_index(&self, id: u32) -> Option<usize> {
        let n = self.n_sources.load(Ordering::Relaxed).min(MAX_SOURCES);
        (0..n).find(|&i| self.ids[i].load(Ordering::Relaxed) == id)
    }

    pub fn source_out(&self, id: u32, output: u8) -> f32 {
        self.source_index(id).map_or(0.0, |i| self.out[i][(output as usize).min(1)].load(Ordering::Relaxed))
    }

    pub fn meter(&self, id: u32) -> f32 {
        self.source_index(id).map_or(-100.0, |i| self.meter[i].load(Ordering::Relaxed))
    }

    pub fn eg(&self, id: u32) -> (Stage, f32) {
        self.source_index(id).map_or((Stage::Idle, 0.0), |i| {
            let stage = match self.stage[i].load(Ordering::Relaxed) {
                1 => Stage::Delay,
                2 => Stage::Attack,
                3 => Stage::Decay,
                4 => Stage::Sustain,
                5 => Stage::Hold,
                6 => Stage::Release,
                _ => Stage::Idle,
            };
            (stage, self.level[i].load(Ordering::Relaxed))
        })
    }

    pub fn field(&self, id: u32, field: Field) -> f32 {
        self.source_index(id).map_or(0.0, |i| self.fields[i][field.index()].load(Ordering::Relaxed))
    }

    pub fn slot(&self, id: u32) -> f32 {
        let n = self.n_slots.load(Ordering::Relaxed).min(MAX_SLOTS);
        (0..n).find(|&i| self.slot_ids[i].load(Ordering::Relaxed) == id).map_or(0.0, |i| self.slot_val[i].load(Ordering::Relaxed))
    }

    pub fn target(&self, index: usize) -> f32 {
        self.targets.get(index).map_or(0.0, |t| t.load(Ordering::Relaxed))
    }
}

/// The hand-over point between editor and audio thread.
pub struct ModShared {
    outbox: Mutex<LatestSender<Compiled>>,
    inbox: Mutex<Option<LatestReceiver<Compiled>>>,
    version: AtomicU64,
    pub live: Live,
}

impl Default for ModShared {
    fn default() -> Self {
        let (outbox, inbox) = latest(8);
        Self {
            outbox: Mutex::new(outbox),
            inbox: Mutex::new(Some(inbox)),
            version: AtomicU64::new(0),
            live: Live::default(),
        }
    }
}

impl ModShared {
    /// Move the receive end into a [`ModEngine`]. Until this happens the audio engine
    /// ignores this shared handle; after it does, the audio callback never locks it.
    pub fn take_receiver(&self) -> Option<LatestReceiver<Compiled>> {
        self.inbox.lock().ok().and_then(|mut inbox| inbox.take())
    }

    /// Compiles `patch` and hands it to the audio thread.
    pub fn publish(&self, patch: &Patch, targets: &[TargetDef]) {
        let mut c = compile(patch, targets);
        if let Ok(mut outbox) = self.outbox.lock() {
            c.version = self.version.load(Ordering::Relaxed) + 1;
            outbox.publish(c);
            self.version.store(c.version, Ordering::Release);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const TARGETS: &[TargetDef] = &[TargetDef::new("a", "A"), TargetDef::freq("f", "F", 10.0)];

    fn tick(e: &mut ModEngine, input: f32, beats: Option<f64>) {
        e.tick(&TickInput {
            samples: 32,
            sample_rate: 48_000.0,
            tempo: 120.0,
            beats,
            input: Level { peak: input, rms: input * 0.7 },
            sidechain: Level::default(),
            bands: [Level::default(); MAX_BAND_INPUTS],
            xy: [[0.5; 2]; MAX_XY],
        });
    }

    #[test]
    fn follower_listens_to_its_band() {
        let mut p = Patch::default();
        let ef = p.add_source(SourceKind::Ef(Ef { trigger: Trigger::Band(2), ..Ef::default() })).unwrap();
        p.connect(ef, 0, Target::Param("a".into()), 1.0).unwrap();
        let mut e = ModEngine::new();
        e.adopt(&compile(&p, TARGETS));
        let mut bands = [Level::default(); MAX_BAND_INPUTS];
        let run = |e: &mut ModEngine, bands: [Level; MAX_BAND_INPUTS]| {
            for _ in 0..200 {
                e.tick(&TickInput { samples: 32, sample_rate: 48_000.0, tempo: 120.0, beats: None, input: Level { peak: 1.0, rms: 0.7 }, sidechain: Level::default(), bands, xy: [[0.5; 2]; MAX_XY] });
            }
            e.offset(0)
        };
        // Loud main input, silent band 3: no output
        assert!(run(&mut e, bands) < 0.01);
        bands[2] = Level { peak: 0.8, rms: 0.5 };
        assert!(run(&mut e, bands) > 0.5);
    }

    #[test]
    fn xlfo_sine_reaches_both_extremes() {
        let mut p = Patch::default();
        let x = p.add_source(SourceKind::Xlfo(Xlfo { rate_hz: 5.0, ..Xlfo::default() })).unwrap();
        p.connect(x, 0, Target::Param("a".into()), 0.5).unwrap();
        let mut e = ModEngine::new();
        e.adopt(&compile(&p, TARGETS));
        let (mut lo, mut hi) = (0.0f32, 0.0f32);
        for _ in 0..1500 {
            tick(&mut e, 0.0, None);
            lo = lo.min(e.offset(0));
            hi = hi.max(e.offset(0));
        }
        assert!((hi - 0.5).abs() < 0.01 && (lo + 0.5).abs() < 0.01, "{lo} {hi}");
    }

    #[test]
    fn synced_xlfo_follows_the_song_position() {
        let mut p = Patch::default();
        let x = p
            .add_source(SourceKind::Xlfo(Xlfo {
                sync: Some(6), // a quarter bar = one beat
                steps: vec![Step { value: -1.0, glide: 0.0, ..Step::default() }, Step { value: 1.0, glide: 0.0, ..Step::default() }],
                ..Xlfo::default()
            }))
            .unwrap();
        p.connect(x, 0, Target::Param("a".into()), 1.0).unwrap();
        let mut e = ModEngine::new();
        e.adopt(&compile(&p, TARGETS));
        tick(&mut e, 0.0, Some(8.25));
        assert_eq!(e.offset(0), -1.0);
        tick(&mut e, 0.0, Some(8.75));
        assert_eq!(e.offset(0), 1.0);
    }

    #[test]
    fn eg_follows_the_input_and_slot_levels_stack() {
        let mut p = Patch::default();
        let eg = p.add_source(SourceKind::Eg(Eg { attack: 0.001, decay: 0.01, sustain: 0.5, release: 0.01, threshold_db: -20.0, ..Eg::default() })).unwrap();
        let xy = p.add_source(SourceKind::Xy(Xy { unipolar: true, ..Xy::default() })).unwrap();
        let s = p.connect(eg, 0, Target::Param("a".into()), 0.5).unwrap();
        // The XY's X (0.5, unipolar) raises the EG slot's level by 0.25
        p.connect(xy, 0, Target::Slot(s), 0.5).unwrap();
        let mut e = ModEngine::new();
        e.adopt(&compile(&p, TARGETS));
        for _ in 0..100 {
            tick(&mut e, 0.5, None);
        }
        assert!((e.offset(0) - 0.5 * 0.75).abs() < 0.01, "sustain at 0.5 times level 0.75: {}", e.offset(0));
        for _ in 0..200 {
            tick(&mut e, 0.0, None);
        }
        assert!(e.offset(0).abs() < 1e-3);
    }

    #[test]
    fn snapped_xlfo_moves_frequency_targets_in_semitones() {
        let mut p = Patch::default();
        let x = p
            .add_source(SourceKind::Xlfo(Xlfo { snap: true, steps: vec![Step { value: 7.0 / 12.0, glide: 0.0, ..Step::default() }], ..Xlfo::default() }))
            .unwrap();
        p.connect(x, 0, Target::Param("f".into()), 1.0).unwrap();
        let mut e = ModEngine::new();
        e.adopt(&compile(&p, TARGETS));
        tick(&mut e, 0.0, None);
        // 7 semitones on a 10-octave range
        assert!((e.offset(1) - 7.0 / 12.0 / 10.0).abs() < 1e-5);
    }

    #[test]
    fn state_survives_recompiles() {
        let mut p = Patch::default();
        let x = p.add_source(SourceKind::Xlfo(Xlfo { rate_hz: 0.5, ..Xlfo::default() })).unwrap();
        let mut e = ModEngine::new();
        e.adopt(&compile(&p, TARGETS));
        for _ in 0..300 {
            tick(&mut e, 0.0, None);
        }
        let phase = e.st[0].phase;
        p.add_source(SourceKind::Eg(Eg::default()));
        p.sources.swap(0, 1);
        e.adopt(&compile(&p, TARGETS));
        assert_eq!(e.st[1].phase, phase);
        assert_eq!(e.st[1].id, x);
    }

    #[test]
    fn published_patches_arrive_through_the_mailbox() {
        let shared = ModShared::default();
        let mut e = ModEngine::new();
        e.attach(&shared);
        let mut p = Patch::default();
        p.add_source(SourceKind::Xlfo(Xlfo::default())).unwrap();
        shared.publish(&p, TARGETS);
        e.sync();
        assert_eq!(e.c.n_sources, 1);
        shared.publish(&Patch::default(), TARGETS);
        e.sync();
        assert_eq!(e.c.n_sources, 0);
        assert_eq!(e.c.version, 2);
    }
}
