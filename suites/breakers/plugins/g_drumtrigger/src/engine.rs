//! The audio side of one instance.
//!
//! Timing: the plugin reports a latency `L` (the latency mode). The detector looks at the input
//! `D = L - W` samples late, where `W` is the time a hit's level is measured after its onset.
//! A hit whose onset the detector saw at process sample `o` is confirmed at most `W` samples
//! later, and its samples start at process sample `o + W`. That's exactly when the output
//! (the input delayed by `L`) reaches the onset, so triggered samples line up with the original
//! hits sample for sample. The wait `D` is also what lets the detector read other tracks'
//! audio for the same moment even when the host processes those tracks after this one.
//!
//! Pre-hit: a pre-hit `P` samples long must start `P` samples before its hit, so the output is
//! delayed by `P` more (`L = D + W + P`) while the detector keeps its wait `D`. A hit is then
//! known `P` samples before the output reaches it, which is when its pre-hit starts.

use crate::library::Instrument;
use crate::model::{AudioSettings, CloseHits, PRE_LAYERS, PRE_MAX_MS, PRE_OFFSET_MS, SLOTS};
use crate::prehit::PreSample;
use crate::session::{feed, AudioEnds, CaptureEvent, Member, COL, FLAG_BLIND, FLAG_HIT, FLAG_MIDI};
use breakers_dsp::trigger::{dynamics_db, velocity_curve, Detector, Gate, LATENCY_MS, MEASURE_MS};
use std::sync::atomic::Ordering;
use std::sync::Arc;

const VOICES: usize = 96;
const VOICES_PER_SLOT: usize = 8;
const MAX_EVENTS: usize = 256;
const PRE_VOICES: usize = 16;
/// A pre-hit started late (after the previous hit, or cut short) fades in over this long.
const PRE_LATE_FADE_S: f32 = 0.005;
/// The audition voices' slot number.
const AUDITION: u8 = SLOTS as u8;
/// MIDI notes sent for hits last this long (seconds).
const NOTE_LENGTH_S: f32 = 0.04;
/// The gate starts opening this long before a hit's onset (seconds).
const GATE_PRE_S: f32 = 0.0003;

#[derive(Clone, Copy, Default)]
struct Voice {
    active: bool,
    slot: u8,
    art: u16,
    layer: u16,
    take: u16,
    pos: f64,
    step: f64,
    gain_l: f32,
    gain_r: f32,
    env: f32,
    attack_step: f32,
    /// Samples left at full level before the release.
    sustain: u32,
    release: f32,
    releasing: bool,
    /// A stolen voice fading out quickly.
    fade: f32,
    started: u64,
}

#[derive(Clone, Copy, Default, PartialEq)]
enum Kind {
    #[default]
    Hit,
    /// From MIDI input (no MIDI out, no capture).
    Midi,
    /// From the editor's test pad: plays at once (no MIDI out, no capture, no display mark).
    Pad,
    Audition,
    /// A pre-hit layer's sound starting (`layer`, `skip` samples into it).
    Pre,
}

#[derive(Clone, Copy, Default)]
struct Event {
    at: u64,
    velocity: f32,
    kind: Kind,
    layer: u8,
    skip: u32,
}

#[derive(Clone, Copy, Default)]
struct PreVoice {
    active: bool,
    layer: u8,
    pos: f64,
    step: f64,
    gain_l: f32,
    gain_r: f32,
    /// Fade-in when started late (1 = none).
    env: f32,
    env_step: f32,
    /// A stolen voice fading out quickly.
    fade: f32,
    started: u64,
}

/// Per-block information from the host.
#[derive(Clone, Copy, Default)]
pub struct Block {
    pub playing: bool,
    pub pos: Option<i64>,
    pub beats: Option<f64>,
    pub tempo: Option<f64>,
    pub bypass: bool,
}

/// A note for the host (`timing` within the block).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct NoteOut {
    pub timing: u32,
    pub on: bool,
    pub channel: u8,
    pub note: u8,
    pub velocity: f32,
}

/// A note from the host.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct NoteIn {
    pub timing: u32,
    /// 1..16
    pub channel: u8,
    pub note: u8,
    pub velocity: f32,
}

pub struct Engine {
    pub member: Arc<Member>,
    ends: AudioEnds,
    sr: f32,
    /// Latency, wait for references and measuring window (samples). `latency` includes the
    /// pre-hit's `pre_ahead`.
    latency: usize,
    pre_ahead: usize,
    wait: usize,
    measure: usize,
    /// Align: the samples' shift against the original hits (samples, negative = earlier). An
    /// earlier start is made by analysing that much sooner (a shorter `wait`).
    align: i64,
    n: u64,
    mask: usize,
    dry: Vec<[f32; 2]>,
    ana: Vec<f32>,
    side: Vec<f32>,
    scratch: Vec<f32>,
    detector: Detector,
    gate: Gate,
    events: [Event; MAX_EVENTS],
    n_events: usize,
    gate_opens: [u64; MAX_EVENTS],
    n_gate: usize,
    note_offs: [(u64, u8, u8); 32],
    n_offs: usize,
    voices: [Voice; VOICES],
    pre_voices: [PreVoice; PRE_VOICES],
    pre: [Option<Arc<PreSample>>; PRE_LAYERS],
    pre_rev: u64,
    /// When the last hit's samples start (for pre-hits that would reach back over it).
    last_hit: Option<u64>,
    instruments: [Option<Arc<Instrument>>; SLOTS],
    art: [usize; SLOTS],
    audition: Option<Arc<Instrument>>,
    rr: [[u16; 32]; SLOTS + 1],
    settings: AudioSettings,
    rev: u64,
    inst_rev: u64,
    audition_rev: u64,
    members_rev: u64,
    bleed: [usize; crate::model::MAX_BLEED],
    n_bleed: usize,
    bypass_mix: f32,
    // Display columns being filled
    col_level: f32,
    col_sup: f32,
    col_flags: u32,
    col_gate: f32,
}

impl Engine {
    pub fn new(member: Arc<Member>, ends: AudioEnds) -> Self {
        let settings = AudioSettings::from(&member.channel());
        let mut e = Self {
            member,
            ends,
            sr: 48_000.0,
            latency: 0,
            pre_ahead: 0,
            wait: 0,
            measure: 1,
            align: 0,
            n: 0,
            mask: 0,
            dry: Vec::new(),
            ana: Vec::new(),
            side: Vec::new(),
            scratch: Vec::new(),
            detector: Detector::new(48_000.0, MEASURE_MS[2]),
            gate: Gate::new(48_000.0),
            events: [Event::default(); MAX_EVENTS],
            n_events: 0,
            gate_opens: [0; MAX_EVENTS],
            n_gate: 0,
            note_offs: [(0, 0, 0); 32],
            n_offs: 0,
            voices: [Voice::default(); VOICES],
            pre_voices: [PreVoice::default(); PRE_VOICES],
            pre: Default::default(),
            pre_rev: u64::MAX,
            last_hit: None,
            instruments: Default::default(),
            art: [0; SLOTS],
            audition: None,
            rr: [[0; 32]; SLOTS + 1],
            settings,
            rev: 0,
            inst_rev: u64::MAX,
            audition_rev: 0,
            members_rev: u64::MAX,
            bleed: [0; crate::model::MAX_BLEED],
            n_bleed: 0,
            bypass_mix: 0.0,
            col_level: 0.0,
            col_sup: 0.0,
            col_flags: 0,
            col_gate: 1.0,
        };
        e.activate(48_000.0, 1024);
        e
    }

    /// Prepares for a sample rate and largest block (allocates; not on the audio thread).
    pub fn activate(&mut self, sr: f32, max_block: usize) {
        self.sr = sr;
        let longest = ((LATENCY_MS[2] + PRE_MAX_MS + PRE_OFFSET_MS) * 0.001 * sr) as usize + 4;
        let size = (longest + 1).next_power_of_two();
        self.mask = size - 1;
        self.dry = vec![[0.0; 2]; size];
        self.ana = vec![0.0; size];
        self.side = vec![0.0; size];
        self.scratch = vec![0.0; max_block.max(64)];
        self.detector = Detector::new(sr, MEASURE_MS[2]);
        self.gate = Gate::new(sr);
        self.apply_settings(true);
        self.reset();
    }

    pub fn reset(&mut self) {
        self.n = 0;
        self.dry.iter_mut().for_each(|x| *x = [0.0; 2]);
        self.ana.iter_mut().for_each(|x| *x = 0.0);
        self.side.iter_mut().for_each(|x| *x = 0.0);
        self.detector.reset();
        self.gate.reset();
        self.n_events = 0;
        self.n_gate = 0;
        self.n_offs = 0;
        for v in self.voices.iter_mut() {
            v.active = false;
        }
        for v in self.pre_voices.iter_mut() {
            v.active = false;
        }
        self.last_hit = None;
        self.col_level = 0.0;
        self.col_sup = 0.0;
        self.col_flags = 0;
        self.col_gate = 1.0;
        self.member.display.head.store(0, Ordering::Relaxed);
        self.member.display.gate_head.store(0, Ordering::Relaxed);
    }

    /// The latency to report (samples).
    pub fn latency(&self) -> u32 {
        self.latency as u32
    }

    /// A pre-hit layer's length at this rate (samples).
    fn pre_len(&self, k: usize) -> usize {
        self.pre[k].as_ref().map_or(0, |p| (p.len() as f64 * self.sr as f64 / p.rate as f64).ceil() as usize)
    }

    /// How far ahead the heard pre-hit layers start (samples).
    fn pre_ahead_now(&self) -> usize {
        (0..PRE_LAYERS)
            .filter(|&k| self.settings.pre[k].audible && self.pre[k].is_some())
            .map(|k| (self.pre_len(k) as i64 - (self.settings.pre[k].offset_ms * 0.001 * self.sr).round() as i64).max(0) as usize)
            .max()
            .unwrap_or(0)
    }

    fn apply_settings(&mut self, force: bool) {
        let mode = self.settings.latency as usize;
        let base = if self.settings.listen_only { 0 } else { (LATENCY_MS[mode] * 0.001 * self.sr).round() as usize };
        let pre_ahead = if self.settings.listen_only { 0 } else { self.pre_ahead_now() };
        let latency = (base + pre_ahead).min(self.mask);
        let pre_ahead = latency - base.min(latency);
        let measure = ((MEASURE_MS[mode] * 0.001 * self.sr) as usize).clamp(1, base.max(1));
        // Earlier than the hit only as far as the wait allows
        let room = base.saturating_sub(measure) as i64;
        let align = ((self.settings.align_ms * 0.001 * self.sr).round() as i64).max(-room);
        if force || latency != self.latency || measure != self.measure || align != self.align {
            self.latency = latency;
            self.pre_ahead = pre_ahead;
            self.measure = measure;
            self.align = align;
            self.wait = (room + align.min(0)) as usize;
            self.detector.set_measure_ms(measure as f32 * 1000.0 / self.sr);
        }
        self.detector.set(self.settings.detector);
        self.gate.set(self.settings.gate_attack_ms, self.settings.gate_hold_ms, self.settings.gate_release_ms);
        self.member.latency.store(self.latency as u32, Ordering::Relaxed);
        self.member.pre_latency.store(self.pre_ahead as u32, Ordering::Relaxed);
        self.member.wait.store(self.wait as u32, Ordering::Relaxed);
    }

    /// Picks up changed settings, instruments and session members (never blocks).
    fn poll(&mut self) {
        let member = self.member.clone();
        let reg = crate::session::registry();
        let rev = member.rev.load(Ordering::Acquire);
        let members_rev = reg.members_rev.load(Ordering::Acquire);
        if rev != self.rev || members_rev != self.members_rev {
            let fresh = member.state.try_read().ok().map(|st| AudioSettings::from(&st));
            if let Some(fresh) = fresh {
                self.settings = fresh;
                self.rev = rev;
                self.apply_settings(false);
                self.members_rev = u64::MAX;
            }
        }
        if members_rev != self.members_rev {
            let members = reg.members.try_read();
            if let Ok(members) = members {
                self.n_bleed = 0;
                for u in &self.settings.bleed[..self.settings.bleed_count] {
                    if let Some(m) = members.iter().find(|m| m.uid.load(Ordering::Relaxed) == *u) {
                        if m.feed != self.member.feed {
                            self.bleed[self.n_bleed] = m.feed;
                            self.n_bleed += 1;
                        }
                    }
                }
                self.members_rev = members_rev;
            }
        }
        let inst_rev = member.inst_rev.load(Ordering::Acquire);
        if inst_rev != self.inst_rev {
            let loaded = member.loaded.try_lock();
            if let Ok(loaded) = loaded {
                for i in 0..SLOTS {
                    let same = match (&self.instruments[i], &loaded[i]) {
                        (Some(a), Some(b)) => Arc::ptr_eq(a, b),
                        (None, None) => true,
                        _ => false,
                    };
                    let art = member.art[i].load(Ordering::Acquire);
                    if !same {
                        // Voices of the old instrument stop (their samples go away)
                        for v in self.voices.iter_mut().filter(|v| v.active && v.slot as usize == i) {
                            v.active = false;
                        }
                        let old = std::mem::replace(&mut self.instruments[i], loaded[i].clone());
                        self.discard(old);
                    } else if art != self.art[i] {
                        for v in self.voices.iter_mut().filter(|v| v.active && v.slot as usize == i) {
                            v.fade = 1.0;
                        }
                    }
                    self.art[i] = art;
                }
                drop(loaded);
                self.inst_rev = inst_rev;
            }
        }
        let pre_rev = member.pre_rev.load(Ordering::Acquire);
        if pre_rev != self.pre_rev {
            let loaded = member.pre_loaded.try_lock();
            if let Ok(loaded) = loaded {
                for k in 0..PRE_LAYERS {
                    let same = match (&self.pre[k], &loaded[k]) {
                        (Some(a), Some(b)) => Arc::ptr_eq(a, b),
                        (None, None) => true,
                        _ => false,
                    };
                    if !same {
                        for v in self.pre_voices.iter_mut().filter(|v| v.active && v.layer as usize == k) {
                            v.active = false;
                        }
                        let old = std::mem::replace(&mut self.pre[k], loaded[k].clone());
                        if let Some(old) = old {
                            if let Err(rtrb::PushError::Full(old)) = self.ends.pre_trash.push(old) {
                                std::mem::forget(old);
                            }
                        }
                    }
                }
                drop(loaded);
                self.pre_rev = pre_rev;
                self.apply_settings(false);
            }
        }
        let arev = member.audition_rev.load(Ordering::Acquire);
        if arev != self.audition_rev {
            let new = member.audition.try_lock().ok().map(|a| a.clone());
            if let Some(new) = new {
                for v in self.voices.iter_mut().filter(|v| v.active && v.slot == AUDITION) {
                    v.active = false;
                }
                let old = std::mem::replace(&mut self.audition, new);
                self.discard(old);
                self.audition_rev = arev;
                if self.audition.is_some() {
                    self.schedule(Event { at: self.n, velocity: 0.85, kind: Kind::Audition, ..Default::default() });
                }
            }
        }
        let pad = f32::from_bits(member.pad.swap(0, Ordering::AcqRel));
        if pad > 0.0 && !self.settings.listen_only {
            // Late enough for the pre-hit to lead into it
            self.schedule_hit(self.n + self.pre_ahead as u64, pad, Kind::Pad);
        }
    }

    /// Gives an instrument back to be freed off the audio thread.
    fn discard(&mut self, inst: Option<Arc<Instrument>>) {
        if let Some(inst) = inst {
            if let Err(rtrb::PushError::Full(inst)) = self.ends.trash.push(inst) {
                std::mem::forget(inst);
            }
        }
    }

    fn schedule(&mut self, e: Event) {
        if self.n_events == MAX_EVENTS {
            return;
        }
        // Kept in time order
        let mut i = self.n_events;
        while i > 0 && self.events[i - 1].at > e.at {
            self.events[i] = self.events[i - 1];
            i -= 1;
        }
        self.events[i] = e;
        self.n_events += 1;
    }

    /// Schedules a hit's samples at `at`, and its pre-hit layers ending on it.
    fn schedule_hit(&mut self, at: u64, velocity: f32, kind: Kind) {
        self.schedule(Event { at, velocity, kind, ..Default::default() });
        let prev = self.last_hit.filter(|&p| p < at);
        self.last_hit = Some(at);
        for k in 0..PRE_LAYERS {
            let a = self.settings.pre[k];
            let len = self.pre_len(k) as i64;
            if !a.audible || len == 0 {
                continue;
            }
            let end = at as i64 + (a.offset_ms * 0.001 * self.sr).round() as i64;
            let start = end - len;
            let mut from = start;
            if let Some(p) = prev {
                if start < p as i64 {
                    match self.settings.pre_close {
                        CloseHits::Full => {}
                        CloseHits::Skip => continue,
                        CloseHits::Fit => from = p as i64,
                    }
                }
            }
            // Never in the past (the latency may just have grown)
            from = from.max(self.n as i64);
            if from >= end {
                continue;
            }
            self.schedule(Event { at: from as u64, velocity, kind: Kind::Pre, layer: k as u8, skip: (from - start) as u32 });
        }
    }

    /// Starts a pre-hit layer's sound.
    fn start_pre(&mut self, layer: usize, velocity: f32, skip: u32) {
        let Some(sample) = self.pre[layer].as_ref() else { return };
        let a = self.settings.pre[layer];
        let step = sample.rate as f64 / self.sr as f64;
        let level = breakers_dsp::trigger::gain(dynamics_db(velocity, a.dynamics)) * a.gain * if a.phase { -1.0 } else { 1.0 };
        let k = self.pre_voices.iter().position(|v| !v.active).unwrap_or_else(|| (0..PRE_VOICES).min_by_key(|&k| self.pre_voices[k].started).unwrap_or(0));
        let late = skip > 0;
        self.pre_voices[k] = PreVoice {
            active: true,
            layer: layer as u8,
            pos: skip as f64 * step,
            step,
            gain_l: level * a.left,
            gain_r: level * a.right,
            env: if late { 0.0 } else { 1.0 },
            env_step: 1.0 / (PRE_LATE_FADE_S * self.sr).max(1.0),
            fade: 0.0,
            started: self.n,
        };
    }

    /// The pre-hit voices' next sample.
    #[inline]
    fn pre_next(&mut self) -> (f32, f32) {
        let mut l = 0.0;
        let mut r = 0.0;
        let fade_step = 1.0 / (0.003 * self.sr);
        for v in self.pre_voices.iter_mut().filter(|v| v.active) {
            let Some(sample) = self.pre[v.layer as usize].as_deref() else {
                v.active = false;
                continue;
            };
            let i = v.pos as usize;
            let len = sample.len();
            if i >= len {
                v.active = false;
                continue;
            }
            let (x0, x1) = (sample.frame(i), sample.frame((i + 1).min(len - 1)));
            let f = (v.pos - i as f64) as f32;
            let sl = x0.0 + (x1.0 - x0.0) * f;
            let sr = x0.1 + (x1.1 - x0.1) * f;
            let mut g = v.env;
            if v.env < 1.0 {
                v.env = (v.env + v.env_step).min(1.0);
            }
            if v.fade > 0.0 {
                v.fade -= fade_step;
                if v.fade <= 0.0 {
                    v.active = false;
                }
                g *= v.fade.max(0.0);
            }
            l += sl * v.gain_l * g;
            r += sr * v.gain_r * g;
            v.pos += v.step;
        }
        (l, r)
    }

    fn schedule_gate(&mut self, at: u64) {
        if self.n_gate == MAX_EVENTS {
            return;
        }
        let mut i = self.n_gate;
        while i > 0 && self.gate_opens[i - 1] > at {
            self.gate_opens[i] = self.gate_opens[i - 1];
            i -= 1;
        }
        self.gate_opens[i] = at;
        self.n_gate += 1;
    }

    /// Starts the slots' samples for a hit.
    fn trigger(&mut self, velocity: f32, audition: bool) {
        let slots: &[usize] = if audition { &[SLOTS] } else { &[0, 1, 2, 3, 4, 5, 6, 7] };
        for &slot in slots {
            let (inst, art) = if slot == SLOTS {
                (self.audition.clone(), 0)
            } else {
                (self.instruments[slot].clone(), self.art[slot])
            };
            let Some(inst) = inst else { continue };
            let Some(a) = inst.articulations.get(art.min(inst.articulations.len().saturating_sub(1))) else { continue };
            if a.layers.is_empty() {
                continue;
            }
            let s = if slot == SLOTS { crate::model::SlotAudio { audible: true, gain: 0.5, left: 1.0, right: 1.0, sustain_s: 10.0, release_s: 10.0, dynamics: 100.0, velocity: 50.0, range_hi: 127.0, ..Default::default() } } else { self.settings.slots[slot] };
            if !s.audible {
                continue;
            }
            let v = velocity_curve(velocity, s.velocity);
            let v127 = v * 127.0;
            if v127 < s.range_lo - 0.5 || v127 > s.range_hi + 0.5 {
                continue;
            }
            let layer = ((v * a.layers.len() as f32) as usize).min(a.layers.len() - 1);
            let l = &a.layers[layer];
            let rr = &mut self.rr[slot][layer.min(31)];
            let take = (*rr as usize) % l.takes.len();
            *rr = rr.wrapping_add(1);
            let sample = &l.takes[take];
            let level = breakers_dsp::trigger::gain(dynamics_db(v, s.dynamics) - l.loudness_db) * s.gain * if s.phase { -1.0 } else { 1.0 };
            let step = sample.rate as f64 / self.sr as f64 * 2f64.powf(s.tune as f64 / 12.0);
            // Too many voices on this slot: the oldest fades out
            let mut count = 0;
            let mut oldest: Option<usize> = None;
            for (k, vo) in self.voices.iter().enumerate() {
                if vo.active && vo.slot as usize == slot && vo.fade == 0.0 {
                    count += 1;
                    if oldest.is_none_or(|o| self.voices[o].started > vo.started) {
                        oldest = Some(k);
                    }
                }
            }
            if count >= VOICES_PER_SLOT {
                if let Some(o) = oldest {
                    self.voices[o].fade = 1.0;
                }
            }
            let free = self.voices.iter().position(|v| !v.active).or_else(|| {
                // No free voice: take the quietest fading one, else the oldest
                (0..VOICES).min_by_key(|&k| self.voices[k].started)
            });
            let Some(k) = free else { continue };
            let attack_n = s.attack_ms * 0.001 * self.sr;
            self.voices[k] = Voice {
                active: true,
                slot: slot as u8,
                art: art as u16,
                layer: layer as u16,
                take: take as u16,
                pos: 0.0,
                step,
                gain_l: level * s.left,
                gain_r: level * s.right,
                env: if attack_n < 1.0 { 1.0 } else { 0.0 },
                attack_step: if attack_n < 1.0 { 1.0 } else { 1.0 / attack_n },
                sustain: (s.sustain_s * self.sr) as u32,
                release: (breakers_dsp::trigger::gain(-60.0).ln() / (s.release_s.max(0.01) * self.sr)).exp(),
                releasing: false,
                fade: 0.0,
                started: self.n,
            };
        }
    }

    /// Mixes the voices' next sample.
    #[inline]
    fn voices_next(&mut self) -> (f32, f32, f32, f32) {
        let mut l = 0.0;
        let mut r = 0.0;
        let mut al = 0.0;
        let mut ar = 0.0;
        let fade_step = 1.0 / (0.003 * self.sr);
        for v in self.voices.iter_mut() {
            if !v.active {
                continue;
            }
            let inst = if v.slot == AUDITION { self.audition.as_deref() } else { self.instruments[v.slot as usize].as_deref() };
            let Some(sample) = inst.and_then(|i| i.articulations.get(v.art as usize)).and_then(|a| a.layers.get(v.layer as usize)).and_then(|l| l.takes.get(v.take as usize)) else {
                v.active = false;
                continue;
            };
            let i = v.pos as usize;
            let len = sample.len();
            if i + 1 >= len {
                v.active = false;
                continue;
            }
            let f = (v.pos - i as f64) as f32;
            let at = |k: isize| -> (f32, f32) {
                let k = (i as isize + k).clamp(0, len as isize - 1) as usize;
                sample.frame(k)
            };
            let (xm, x0, x1, x2) = (at(-1), at(0), at(1), at(2));
            let hermite = |xm: f32, x0: f32, x1: f32, x2: f32| {
                let c1 = 0.5 * (x1 - xm);
                let c2 = xm - 2.5 * x0 + 2.0 * x1 - 0.5 * x2;
                let c3 = 0.5 * (x2 - xm) + 1.5 * (x0 - x1);
                ((c3 * f + c2) * f + c1) * f + x0
            };
            let sl = hermite(xm.0, x0.0, x1.0, x2.0);
            let sr = hermite(xm.1, x0.1, x1.1, x2.1);
            // Envelope
            if v.releasing {
                v.env *= v.release;
                if v.env < 1e-4 {
                    v.active = false;
                }
            } else if v.env < 1.0 {
                v.env = (v.env + v.attack_step).min(1.0);
            } else if v.sustain > 0 {
                v.sustain -= 1;
            } else {
                v.releasing = true;
            }
            let mut g = v.env;
            if v.fade > 0.0 {
                v.fade -= fade_step;
                if v.fade <= 0.0 {
                    v.active = false;
                }
                g *= v.fade.max(0.0);
            }
            if v.slot == AUDITION {
                al += sl * v.gain_l * g;
                ar += sr * v.gain_r * g;
            } else {
                l += sl * v.gain_l * g;
                r += sr * v.gain_r * g;
            }
            v.pos += v.step;
        }
        (l, r, al, ar)
    }

    /// Processes a block. `io` holds the main channels (1 or 2), `side` the side chain's (may
    /// be empty). `input`, `mix` and `output` hold per-sample gains (linear, mix 0..1).
    #[allow(clippy::too_many_arguments)]
    pub fn process(&mut self, io: &mut [&mut [f32]], side: &[&[f32]], input: &[f32], mix: &[f32], output: &[f32], block: Block, notes_in: &[NoteIn], mut note_out: impl FnMut(NoteOut)) {
        let len = io.first().map_or(0, |c| c.len());
        if len == 0 {
            return;
        }
        self.poll();
        let channels = io.len().min(2);
        let s = self.settings;
        let m = self.member.clone();
        m.block.fetch_max(len as u32, Ordering::Relaxed);
        m.playing.store(block.playing, Ordering::Relaxed);
        m.sidechain_connected.store(!side.is_empty(), Ordering::Relaxed);
        let pos = if block.playing { block.pos.filter(|p| *p >= 0) } else { None };
        let mask = self.mask;
        let (l_lat, wait) = (self.latency as u64, self.wait as u64);
        let use_side = s.sidechain && !side.is_empty();
        let shared = self.n_bleed > 0 && pos.is_some();
        let suppressing = self.detector.suppressing() && (use_side || shared);
        let mut late = false;
        let mut in_peak = 0.0f32;
        let mut sup_peak = 0.0f32;
        let mut out_peak = 0.0f32;
        let mut note_idx = 0;
        let bypass_target = if block.bypass { 1.0 } else { 0.0 };
        let bypass_step = 1.0 / (0.01 * self.sr);
        let pre = (GATE_PRE_S * self.sr) as u64;
        let note_len = (NOTE_LENGTH_S * self.sr) as u64;

        for i in 0..len {
            let n = self.n;
            let g_in = input.get(i).copied().unwrap_or(1.0);
            let xl = io[0][i] * g_in;
            let xr = if channels > 1 { io[1][i] * g_in } else { xl };
            let mono = 0.5 * (xl + xr);
            in_peak = in_peak.max(xl.abs().max(xr.abs()));
            self.dry[n as usize & mask] = [io[0][i], if channels > 1 { io[1][i] } else { io[0][i] }];
            self.ana[n as usize & mask] = mono;
            if i < self.scratch.len() {
                self.scratch[i] = mono;
            }
            if !side.is_empty() {
                let sc = if side.len() > 1 { 0.5 * (side[0][i] + side[1][i]) } else { side[0][i] };
                self.side[n as usize & mask] = sc;
            }

            // MIDI input plays the slots, lined up with the delayed output
            while note_idx < notes_in.len() && notes_in[note_idx].timing as usize <= i {
                let e = notes_in[note_idx];
                note_idx += 1;
                if s.midi_in && !s.listen_only && (s.midi_in_channel == 0 || s.midi_in_channel == e.channel) && e.note == s.midi_in_note {
                    self.schedule_hit(n + l_lat, e.velocity, Kind::Midi);
                }
            }

            // Analysis, `wait` samples behind the input
            if !s.listen_only {
                let a_n = n.wrapping_sub(wait);
                let xa = if n >= wait { self.ana[a_n as usize & mask] } else { 0.0 };
                let mut reference = 0.0;
                if suppressing && n >= wait {
                    if use_side {
                        reference += self.side[a_n as usize & mask];
                    }
                    if let Some(p) = pos {
                        let t = p + i as i64 - wait as i64;
                        for b in &self.bleed[..self.n_bleed] {
                            let f = feed(*b);
                            match f.read(t) {
                                Some(v) => reference += v,
                                None => {
                                    // Written recently but not this far yet: it came too late
                                    let w = f.written();
                                    if w > t - crate::session::FEED_SIZE as i64 && w <= t {
                                        late = true;
                                    }
                                }
                            }
                        }
                    }
                }
                let (hit, frame) = self.detector.process(xa, reference);
                sup_peak = sup_peak.max(frame.suppressed);
                // Display, on the input's time
                if n >= wait {
                    self.col_level = self.col_level.max(xa.abs());
                    self.col_sup = self.col_sup.max(frame.suppressed);
                    if frame.blind {
                        self.col_flags |= FLAG_BLIND;
                    }
                    if a_n % COL as u64 == COL as u64 - 1 {
                        let c = a_n / COL as u64;
                        let d = &self.member.display;
                        let k = c as usize % crate::session::COLS;
                        d.level[k].store(self.col_level.to_bits(), Ordering::Relaxed);
                        d.suppressed[k].store(self.col_sup.to_bits(), Ordering::Relaxed);
                        d.flags[k].store(self.col_flags, Ordering::Relaxed);
                        d.head.store(c + 1, Ordering::Release);
                        self.col_level = 0.0;
                        self.col_sup = 0.0;
                        self.col_flags = 0;
                    }
                }
                if let Some(h) = hit {
                    // When the delayed output reaches the hit, then moved by Align
                    let orig = h.onset + (l_lat - wait);
                    let at = (orig as i64 + self.align).max(0) as u64;
                    self.schedule_hit(at.max(n), h.velocity, Kind::Hit);
                    if s.gate {
                        self.schedule_gate(orig.saturating_sub(pre).max(n));
                    }
                    // Display: the hit's onset column
                    let onset_in = h.onset.wrapping_sub(wait);
                    let c = onset_in / COL as u64;
                    let cur = a_n / COL as u64;
                    if c >= cur {
                        self.col_flags |= FLAG_HIT;
                    } else {
                        self.member.display.flags[c as usize % crate::session::COLS].fetch_or(FLAG_HIT, Ordering::Relaxed);
                    }
                    // MIDI capture: the onset's place on the timeline (moved by Align, like the samples)
                    if let (Some(p), true) = (pos, block.playing) {
                        let onset_pos = p + i as i64 - n.saturating_sub(onset_in) as i64 + self.align;
                        let tempo = block.tempo.unwrap_or(120.0);
                        let beats = match block.beats {
                            Some(b) => b + (onset_pos - p) as f64 / self.sr as f64 * tempo / 60.0,
                            None => onset_pos as f64 / self.sr as f64 * tempo / 60.0,
                        };
                        let e = CaptureEvent { beats: beats.max(0.0), tempo, velocity: (h.velocity * 127.0).round().clamp(1.0, 127.0) as u8, note: s.midi_out_note, channel: s.midi_out_channel };
                        let _ = self.ends.capture.push(e);
                    }
                }
            }

            // Events due now
            while self.n_events > 0 && self.events[0].at <= n {
                let e = self.events[0];
                self.events.copy_within(1..self.n_events, 0);
                self.n_events -= 1;
                match e.kind {
                    Kind::Audition => self.trigger(e.velocity, true),
                    Kind::Pre => self.start_pre(e.layer as usize, e.velocity, e.skip),
                    Kind::Hit | Kind::Midi | Kind::Pad => {
                        self.trigger(e.velocity, false);
                        self.member.hits.fetch_add(1, Ordering::Relaxed);
                        if e.kind == Kind::Midi {
                            let c = n.wrapping_sub(l_lat) / COL as u64;
                            self.member.display.flags[c as usize % crate::session::COLS].fetch_or(FLAG_MIDI, Ordering::Relaxed);
                        }
                        if e.kind == Kind::Hit && s.midi_out && !block.bypass {
                            let ch = s.midi_out_channel.clamp(1, 16) - 1;
                            note_out(NoteOut { timing: i as u32, on: true, channel: ch, note: s.midi_out_note, velocity: e.velocity });
                            if self.n_offs < self.note_offs.len() {
                                self.note_offs[self.n_offs] = (n + note_len, ch, s.midi_out_note);
                                self.n_offs += 1;
                            }
                        }
                    }
                }
            }
            let mut k = 0;
            while k < self.n_offs {
                if self.note_offs[k].0 <= n {
                    let (_, ch, note) = self.note_offs[k];
                    note_out(NoteOut { timing: i as u32, on: false, channel: ch, note, velocity: 0.0 });
                    self.note_offs[k] = self.note_offs[self.n_offs - 1];
                    self.n_offs -= 1;
                } else {
                    k += 1;
                }
            }
            while self.n_gate > 0 && self.gate_opens[0] <= n {
                self.gate_opens.copy_within(1..self.n_gate, 0);
                self.n_gate -= 1;
                self.gate.open();
            }

            // Output: the input delayed by the latency, gated, mixed with the samples
            let d = if n >= l_lat { self.dry[(n - l_lat) as usize & mask] } else { [0.0; 2] };
            let gate = if s.gate && !s.listen_only { self.gate.next() } else { 1.0 };
            let (mut vl, mut vr, al, ar) = self.voices_next();
            let (pl, pr) = self.pre_next();
            vl += pl;
            vr += pr;
            let mx = if s.listen_only { 0.0 } else { mix.get(i).copied().unwrap_or(1.0) };
            let g_out = output.get(i).copied().unwrap_or(1.0);
            self.bypass_mix += (bypass_target - self.bypass_mix).clamp(-bypass_step, bypass_step);
            let wet_l = (d[0] * g_in * gate * (1.0 - mx) + vl * mx) * g_out + al;
            let wet_r = (d[1] * g_in * gate * (1.0 - mx) + vr * mx) * g_out + ar;
            // Bypass keeps the latency (the delayed input, ungated, at unity)
            let yl = wet_l * (1.0 - self.bypass_mix) + d[0] * self.bypass_mix;
            let yr = wet_r * (1.0 - self.bypass_mix) + d[1] * self.bypass_mix;
            if channels > 1 {
                io[0][i] = yl;
                io[1][i] = yr;
            } else {
                io[0][i] = 0.5 * (yl + yr);
            }
            out_peak = out_peak.max(yl.abs().max(yr.abs()));
            // Gate display, on the input's time
            if n >= l_lat {
                let o = n - l_lat;
                self.col_gate = self.col_gate.min(gate);
                if o % COL as u64 == COL as u64 - 1 {
                    let c = o / COL as u64;
                    let dsp = &self.member.display;
                    dsp.gate[c as usize % crate::session::COLS].store(self.col_gate.to_bits(), Ordering::Relaxed);
                    dsp.gate_head.store(c + 1, Ordering::Release);
                    self.col_gate = 1.0;
                }
            }
            self.n += 1;
        }

        // Share this track's input on the timeline
        if let Some(p) = pos {
            let n_share = len.min(self.scratch.len());
            feed(self.member.feed).write(p, &self.scratch[..n_share]);
        }
        if late {
            m.late_reference.store(true, Ordering::Relaxed);
        }
        m.in_peak.fetch_max(in_peak, Ordering::Relaxed);
        m.sup_peak.fetch_max(sup_peak, Ordering::Relaxed);
        m.out_peak.fetch_max(out_peak, Ordering::Relaxed);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Channel, Source};
    use std::sync::RwLock;
    use std::time::Duration;

    const SR: f32 = 48_000.0;

    fn hit(buf: &mut [f32], at: usize, amp: f32, freq: f32) {
        for (i, y) in buf[at..].iter_mut().enumerate() {
            let t = i as f32 / SR;
            *y += amp * (std::f32::consts::TAU * freq * t).sin() * (-t / 0.05).exp();
        }
    }

    /// An engine on a new member with a built-in drum in slot 1, waiting for it to load.
    fn engine(edit: impl FnOnce(&mut Channel)) -> Engine {
        let reg = crate::session::registry();
        reg.set_sample_rate(SR);
        let mut c = Channel::default();
        c.slots[0].source = Source::Builtin { id: "snare-crack".into() };
        edit(&mut c);
        let state = Arc::new(RwLock::new(c));
        let (member, ends) = reg.join(state);
        reg.restored(&member);
        for _ in 0..500 {
            if member.inst_rev.load(Ordering::Acquire) > 0 && crate::session::lock(&member.loaded)[0].is_some() {
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        let mut e = Engine::new(member, ends);
        e.activate(SR, 512);
        e
    }

    fn run(e: &mut Engine, x: &[f32], side: Option<&[f32]>, playing: bool) -> Vec<f32> {
        let mut out = Vec::new();
        let ones = vec![1.0f32; 512];
        let mut notes = Vec::new();
        for (b, chunk) in x.chunks(512).enumerate() {
            let mut l = chunk.to_vec();
            let mut r = chunk.to_vec();
            let sc: Vec<f32> = side.map(|s| s[b * 512..b * 512 + chunk.len()].to_vec()).unwrap_or_default();
            let sides: Vec<&[f32]> = if side.is_some() { vec![&sc] } else { vec![] };
            let block = Block { playing, pos: Some((b * 512) as i64), beats: Some(b as f64 * 512.0 / SR as f64 * 2.0), tempo: Some(120.0), bypass: false };
            e.process(&mut [&mut l, &mut r], &sides, &ones, &ones, &ones, block, &[], |n| notes.push(n));
            out.extend_from_slice(&l);
        }
        out
    }

    #[test]
    fn samples_line_up_with_the_hits() {
        for mode in 0..3u8 {
            let mut e = engine(|c| c.latency = mode);
            let lat = e.latency() as usize;
            // Hits further apart than the built-in snare's length
            let mut x = vec![0.0f32; (SR * 2.0) as usize];
            hit(&mut x, 10_000, 0.7, 200.0);
            hit(&mut x, 50_000, 0.7, 200.0);
            let y = run(&mut e, &x, None, false);
            // The triggered sample starts where the original hit sits in the delayed output
            for at in [10_000usize, 50_000] {
                let first = y[at..].iter().position(|v| v.abs() > 0.01).map(|p| p + at).unwrap();
                let err = first as i64 - (at + lat) as i64;
                assert!((-3..=8).contains(&err), "mode {mode}: off by {err} samples");
                assert!(y[at + lat - 40..at + lat - 3].iter().all(|v| v.abs() < 1e-3), "mode {mode}: nothing before the hit");
            }
            crate::session::registry().leave(&e.member);
        }
    }

    #[test]
    fn align_moves_the_samples() {
        for mode in 0..3u8 {
            let room_ms = LATENCY_MS[mode as usize] - MEASURE_MS[mode as usize];
            for align_ms in [-6.0f32, -1.5, 0.0, 3.0, 10.0] {
                let mut e = engine(|c| {
                    c.latency = mode;
                    c.align_ms = align_ms;
                });
                let lat = e.latency() as usize;
                // Hits further apart than the built-in snare's length
                let mut x = vec![0.0f32; (SR * 2.0) as usize];
                hit(&mut x, 10_000, 0.7, 200.0);
                hit(&mut x, 60_000, 0.7, 200.0);
                let y = run(&mut e, &x, None, false);
                // Earlier only as far as the mode allows
                let want = (align_ms.max(-room_ms) * 0.001 * SR).round() as i64;
                for at in [10_000usize, 60_000] {
                    let from = at + lat - 1000;
                    let first = y[from..].iter().position(|v| v.abs() > 0.01).map(|p| (p + from) as i64).unwrap();
                    let err = first - (at + lat) as i64 - want;
                    assert!((-3..=8).contains(&err), "mode {mode}, align {align_ms} ms: off by {err} samples");
                }
                crate::session::registry().leave(&e.member);
            }
        }
    }

    /// An engine whose only sound is a pre-hit (the tone riser), waiting for it to render.
    fn pre_engine(close: CloseHits) -> Engine {
        let mut e = engine(|c| {
            c.slots[0].source = Source::Empty;
            c.prehit.layers[0].source = Source::Builtin { id: "pre-tone-riser".into() };
            c.prehit.close = close;
        });
        for _ in 0..500 {
            if crate::session::lock(&e.member.pre_loaded)[0].is_some() {
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        // The first block picks the render up (and the latency with it)
        run(&mut e, &[0.0; 512], None, false);
        e
    }

    #[test]
    fn a_pre_hit_ends_on_its_hit() {
        let mut e = pre_engine(CloseHits::Fit);
        let base = (LATENCY_MS[2] * 0.001 * SR).round() as usize;
        let pre = e.member.pre_latency.load(Ordering::Relaxed) as usize;
        // The riser is 400 ms, less its first few (silent) ms
        assert!(pre as f32 > 0.37 * SR && pre as f32 <= 0.4 * SR + 1.0, "{pre}");
        let lat = e.latency() as usize;
        assert_eq!(lat, base + pre);
        let mut x = vec![0.0f32; (SR * 3.0) as usize];
        hit(&mut x, 40_000, 0.7, 200.0);
        let y = run(&mut e, &x, None, false);
        let at = 40_000 + lat;
        // Loud right up to the hit, quiet after it, and it started about 400 ms before
        let last = y.iter().rposition(|v| v.abs() > 1e-3).unwrap() as i64;
        let err = last - at as i64;
        assert!((-12..=8).contains(&err), "ends {err} samples off the hit");
        let first = y.iter().position(|v| v.abs() > 1e-4).unwrap() as i64;
        let len = last - first;
        assert!((len - pre as i64).abs() < 600, "plays {len} samples of {pre}");
        crate::session::registry().leave(&e.member);
    }

    #[test]
    fn close_hits_follow_the_switch() {
        for close in [CloseHits::Fit, CloseHits::Full, CloseHits::Skip] {
            let mut e = pre_engine(close);
            let lat = e.latency() as usize;
            // 150 ms apart: closer than the 400 ms riser
            let mut x = vec![0.0f32; (SR * 3.0) as usize];
            hit(&mut x, 40_000, 0.7, 200.0);
            hit(&mut x, 47_200, 0.7, 200.0);
            let y = run(&mut e, &x, None, false);
            let between = y[40_000 + lat + 600..47_200 + lat - 200].iter().fold(0.0f32, |m, v| m.max(v.abs()));
            let before_first = y[40_000 + lat - 4_000..40_000 + lat - 3_000].iter().fold(0.0f32, |m, v| m.max(v.abs()));
            match close {
                CloseHits::Skip => assert!(between < 1e-4, "skip: {between}"),
                CloseHits::Fit => assert!(between > 0.05, "fit: {between}"),
                CloseHits::Full => assert!(between > 0.05, "full: {between}"),
            }
            // Only Full reaches back over the first hit (both pre-hits play there)
            let single = {
                let mut e1 = pre_engine(close);
                let mut x1 = vec![0.0f32; (SR * 3.0) as usize];
                hit(&mut x1, 40_000, 0.7, 200.0);
                let y1 = run(&mut e1, &x1, None, false);
                crate::session::registry().leave(&e1.member);
                y1[40_000 + lat - 4_000..40_000 + lat - 3_000].iter().fold(0.0f32, |m, v| m.max(v.abs()))
            };
            if close == CloseHits::Full {
                assert!(before_first > single * 1.05, "full overlaps: {before_first} vs {single}");
            } else {
                assert!((before_first - single).abs() < 1e-3, "{close:?} leaves the first alone");
            }
            crate::session::registry().leave(&e.member);
        }
    }

    #[test]
    fn hits_still_play_after_a_reset() {
        // Hosts reset plugins on play and stop: hits must keep playing, on time
        let mut e = engine(|_| {});
        let lat = e.latency() as usize;
        let mut x = vec![0.0f32; (SR * 1.5) as usize];
        hit(&mut x, 10_000, 0.7, 200.0);
        hit(&mut x, 50_000, 0.7, 200.0);
        run(&mut e, &x, None, true);
        e.reset();
        let y = run(&mut e, &x, None, true);
        for at in [10_000usize, 50_000] {
            let first = y[at..].iter().position(|v| v.abs() > 0.01).map(|p| p + at).expect("the sample plays after a reset");
            let err = first as i64 - (at + lat) as i64;
            assert!((-3..=8).contains(&err), "off by {err} samples after a reset");
        }
        crate::session::registry().leave(&e.member);
    }

    #[test]
    fn the_test_pad_plays_without_input() {
        // Silence in, transport stopped: a pad hit still plays the slots, at once
        let mut e = engine(|_| {});
        let x = vec![0.0f32; 4096];
        assert!(run(&mut e, &x, None, false).iter().all(|v| v.abs() < 1e-6));
        e.member.pad_hit(0.8);
        let y = run(&mut e, &x, None, false);
        let first = y.iter().position(|v| v.abs() > 0.01).expect("the pad plays the slots");
        assert!(first < 64, "the pad hit came {first} samples late");
        // Taken once: the next block is quiet again after the sound
        assert_eq!(e.member.pad.load(Ordering::Relaxed), 0);
        crate::session::registry().leave(&e.member);
    }

    #[test]
    fn mix_zero_passes_the_input_delayed() {
        let mut e = engine(|_| {});
        let lat = e.latency() as usize;
        let x: Vec<f32> = (0..4096).map(|i| (i as f32 * 0.01).sin() * 0.3).collect();
        let zeros = vec![0.0f32; 512];
        let ones = vec![1.0f32; 512];
        let mut y = Vec::new();
        for chunk in x.chunks(512) {
            let mut l = chunk.to_vec();
            let mut r = chunk.to_vec();
            e.process(&mut [&mut l, &mut r], &[], &ones, &zeros, &ones, Block::default(), &[], |_| {});
            y.extend_from_slice(&l);
        }
        for i in lat..4096 {
            assert!((y[i] - x[i - lat]).abs() < 1e-6);
        }
        crate::session::registry().leave(&e.member);
    }

    #[test]
    fn side_chain_bleed_is_suppressed() {
        let mut e = engine(|c| {
            c.sidechain = true;
            c.suppression = 50.0;
            c.detail = 0.05;
        });
        let len = SR as usize;
        let mut snare = vec![0.0f32; len];
        let mut kick = vec![0.0f32; len];
        hit(&mut snare, 5_000, 0.6, 220.0);
        hit(&mut kick, 20_000, 0.9, 70.0);
        hit(&mut snare, 20_050, 0.18, 70.0);
        hit(&mut snare, 35_000, 0.6, 220.0);
        let _ = run(&mut e, &snare, Some(&kick), false);
        assert_eq!(e.member.hits.load(Ordering::Relaxed), 2);
        crate::session::registry().leave(&e.member);
    }

    #[test]
    fn shared_tracks_are_bleed_references() {
        // The kick track's instance only shares its audio; the snare's uses it
        let reg = crate::session::registry();
        let kick_state = Arc::new(RwLock::new(Channel { listen_only: true, ..Default::default() }));
        let (kick_m, kick_ends) = reg.join(kick_state);
        reg.restored(&kick_m);
        let kick_uid = kick_m.uid.load(Ordering::Relaxed);
        let mut kick_e = Engine::new(kick_m.clone(), kick_ends);
        kick_e.activate(SR, 512);
        let mut e = engine(|c| {
            c.suppression = 50.0;
            c.detail = 0.05;
            c.bleed = vec![kick_uid];
        });
        let len = SR as usize;
        let mut snare = vec![0.0f32; len];
        let mut kick = vec![0.0f32; len];
        hit(&mut snare, 5_000, 0.6, 220.0);
        hit(&mut kick, 20_000, 0.9, 70.0);
        hit(&mut snare, 20_050, 0.18, 70.0);
        hit(&mut snare, 35_000, 0.6, 220.0);
        let ones = vec![1.0f32; 512];
        // The host runs the snare's track before the kick's, block by block
        for b in 0..len / 512 {
            let r = b * 512..(b + 1) * 512;
            let block = Block { playing: true, pos: Some(r.start as i64), ..Default::default() };
            let (mut l, mut rr) = (snare[r.clone()].to_vec(), snare[r.clone()].to_vec());
            e.process(&mut [&mut l, &mut rr], &[], &ones, &ones, &ones, block, &[], |_| {});
            let (mut kl, mut kr) = (kick[r.clone()].to_vec(), kick[r].to_vec());
            kick_e.process(&mut [&mut kl, &mut kr], &[], &ones, &ones, &ones, block, &[], |_| {});
            // A listen-only instance passes its input through untouched, without latency
            assert_eq!(kl, kick[b * 512..(b + 1) * 512].to_vec());
        }
        assert_eq!(e.member.hits.load(Ordering::Relaxed), 2);
        assert!(!e.member.late_reference.load(Ordering::Relaxed));
        reg.leave(&e.member);
        reg.leave(&kick_m);
    }

    #[test]
    fn midi_out_and_capture() {
        let mut e = engine(|c| {
            c.midi_out = true;
            c.midi_out_note = 38;
        });
        let mut x = vec![0.0f32; 48_000];
        hit(&mut x, 12_000, 0.5, 200.0);
        let ones = vec![1.0f32; 512];
        let mut notes = Vec::new();
        for (b, chunk) in x.chunks(512).enumerate() {
            let (mut l, mut r) = (chunk.to_vec(), chunk.to_vec());
            let block = Block { playing: true, pos: Some((b * 512) as i64), beats: Some((b * 512) as f64 / SR as f64 * 2.0), tempo: Some(120.0), bypass: false };
            e.process(&mut [&mut l, &mut r], &[], &ones, &ones, &ones, block, &[], |n| notes.push((b * 512 + n.timing as usize, n)));
        }
        assert_eq!(notes.len(), 2);
        assert!(notes[0].1.on && notes[0].1.note == 38 && !notes[1].1.on);
        let lat = e.latency() as i64;
        assert!((notes[0].0 as i64 - 12_000 - lat).abs() < 8, "note at {}", notes[0].0);
        e.member.drain_capture();
        let cap = crate::session::lock(&e.member.captured).clone();
        assert_eq!(cap.len(), 1);
        // Beat of the onset: 12000 samples at 120 BPM = 0.5 s = 1 beat
        assert!((cap[0].beats - 0.5).abs() < 0.002, "{}", cap[0].beats);
        crate::session::registry().leave(&e.member);
    }
}
