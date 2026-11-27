//! The engine: runs the chain sample by sample. For each module: split into bands, step each
//! band's LFO clock, evaluate its lanes (wave, envelope), run the effect, mix each band with
//! its (latency-aligned) dry signal, sum.
//!
//! Also: the audio trigger (with a short look-ahead so the LFO restarts right on the
//! transient), MIDI triggers and palette switching, master bypass, display capture, and
//! picking up big buffers the loader thread prepared.

use super::bands::Splitter;
use super::compile::{CModule, Compiled};
use super::controls::Controls;
use super::env::{DetectFilter, Follower};
use super::fx::basic::{self, PanBand};
use super::fx::comp::CompBand;
use super::fx::crush::CrushBand;
use super::fx::drive::{self, DriveBand};
use super::fx::echo::{EchoBand, EchoBuffers};
use super::fx::filter::FilterBand;
use super::fx::flow::FlowBand;
use super::fx::noise::{NoiseBand, NoiseBuf};
use super::fx::pitch::{self, PitchBand};
use super::fx::reverb::{ir_tag, ReverbBand, ReverbUnit};
use super::fx::time::{TimeBand, TimeBuffers};
use super::fx::Ctx;
use super::lfo::{Clock, Frame, LaneRt};
use super::patch::{Kind, Trigger, KINDS};
use super::shared::{lane_slot, req, Display, Handoff, Resources, Trace, BINS};
use super::trigger::TransientDetector;
use super::util::{coef, midi_hz, Ring};
use craft_dsp::convolution::ConvolverIr;
use std::sync::atomic::Ordering;
use std::sync::Arc;

/// Look-ahead while any module is retriggered by audio (seconds).
pub const LOOKAHEAD_S: f32 = 0.010;
/// The longest delay of the bypass path and the dry paths (seconds).
const MAX_LATENCY_S: f32 = 0.5;

#[derive(Debug, Clone, Copy, Default)]
pub struct Transport {
    pub playing: bool,
    /// Song position at the block start (quarter notes), when known.
    pub beats: Option<f64>,
    pub seconds: Option<f64>,
    pub bpm: f64,
    pub beats_per_bar: f64,
}

#[derive(Debug, Clone, Copy)]
pub struct NoteOn {
    pub at: usize,
    pub note: u8,
    /// 0..15
    pub channel: u8,
}

/// The noise tag for a source at a rate.
pub fn noise_tag(source: u64, sr: f32) -> u64 {
    source ^ (sr as u64).wrapping_mul(0x9e37_79b9_7f4a_7c15)
}

// One per module, made once: the size difference doesn't matter
#[allow(clippy::large_enum_variant)]
enum Fx {
    Time([TimeBand; 3]),
    Pitch(Box<[PitchBand; 3]>),
    Drive(Box<[DriveBand; 3]>),
    Noise([NoiseBand; 3]),
    Reverb(Box<[ReverbBand; 3]>),
    Filter([FilterBand; 3]),
    Flow(Box<[FlowBand; 3]>),
    Crush(Box<[CrushBand; 3]>),
    Volume,
    Pan(Box<[PanBand; 3]>),
    Width,
    Echo([EchoBand; 3]),
    Comp([CompBand; 3]),
    Scope,
}

impl Fx {
    fn new(kind: Kind, sr: f32) -> Self {
        match kind {
            Kind::Time => Fx::Time(Default::default()),
            Kind::Pitch => Fx::Pitch(Box::new([PitchBand::new(sr), PitchBand::new(sr), PitchBand::new(sr)])),
            Kind::Drive => Fx::Drive(Box::new([DriveBand::new(sr), DriveBand::new(sr), DriveBand::new(sr)])),
            Kind::Noise => Fx::Noise(Default::default()),
            Kind::Reverb => Fx::Reverb(Box::new([ReverbBand::new(sr), ReverbBand::new(sr), ReverbBand::new(sr)])),
            Kind::Filter => Fx::Filter(Default::default()),
            Kind::Flow => Fx::Flow(Box::new([FlowBand::new(sr), FlowBand::new(sr), FlowBand::new(sr)])),
            Kind::Crush => Fx::Crush(Box::new([CrushBand::new(11), CrushBand::new(22), CrushBand::new(33)])),
            Kind::Volume => Fx::Volume,
            Kind::Pan => Fx::Pan(Box::new([PanBand::new(sr), PanBand::new(sr), PanBand::new(sr)])),
            Kind::Width => Fx::Width,
            Kind::Echo => Fx::Echo(Default::default()),
            Kind::Comp => Fx::Comp(Default::default()),
            Kind::Scope => Fx::Scope,
        }
    }

    fn reset(&mut self) {
        match self {
            Fx::Time(b) => b.iter_mut().for_each(|x| x.reset()),
            Fx::Pitch(b) => b.iter_mut().for_each(|x| x.reset()),
            Fx::Drive(b) => b.iter_mut().for_each(|x| x.reset()),
            Fx::Noise(b) => b.iter_mut().for_each(|x| x.reset()),
            Fx::Reverb(b) => b.iter_mut().for_each(|x| x.reset()),
            Fx::Filter(b) => b.iter_mut().for_each(|x| x.reset()),
            Fx::Flow(b) => b.iter_mut().for_each(|x| x.reset()),
            Fx::Crush(b) => b.iter_mut().for_each(|x| x.reset()),
            Fx::Pan(b) => b.iter_mut().for_each(|x| x.reset()),
            Fx::Echo(b) => b.iter_mut().for_each(|x| x.reset()),
            Fx::Comp(b) => b.iter_mut().for_each(|x| x.reset()),
            Fx::Volume | Fx::Width | Fx::Scope => {}
        }
    }
}

/// Big buffers the engine holds (they arrive from the loader).
#[derive(Default)]
struct Held {
    time: Option<Box<TimeBuffers>>,
    echo: Option<Box<EchoBuffers>>,
    noise: [Option<Box<NoiseBuf>>; 3],
    unit: [Option<Box<ReverbUnit>>; 3],
}

struct ModuleRt {
    kind: Kind,
    split: Splitter,
    clocks: [Clock; 3],
    lanes: [[LaneRt; 2]; 3],
    follow: [[Follower; 2]; 3],
    det: [[DetectFilter; 2]; 3],
    on: f32,
    mix: [f32; 3],
    shift: [[f32; 2]; 3],
    wave_prev: [[u8; 2]; 3],
    /// Dry band signals delayed by the module's latency (modules that have latency).
    dry: Option<Box<[Ring; 3]>>,
    fx: Fx,
    last_phase: [f32; 3],
    /// The latest detection signal per band and lane (envelope solo).
    last_det: [[f32; 2]; 3],
    started: bool,
}

impl ModuleRt {
    fn new(kind: Kind, sr: f32) -> Self {
        let seed = kind.index() as u32 * 977 + 1;
        Self {
            kind,
            split: Splitter::default(),
            clocks: [Clock::default(); 3],
            lanes: std::array::from_fn(|b| std::array::from_fn(|l| LaneRt::new(seed + (b * 2 + l) as u32 * 7919))),
            follow: [[Follower::default(); 2]; 3],
            det: [[DetectFilter::default(); 2]; 3],
            on: 1.0,
            mix: [1.0; 3],
            shift: [[0.0; 2]; 3],
            wave_prev: [[0; 2]; 3],
            dry: matches!(kind, Kind::Pitch | Kind::Drive).then(|| {
                let n = (MAX_LATENCY_S * sr) as usize;
                Box::new([Ring::new(n), Ring::new(n), Ring::new(n)])
            }),
            fx: Fx::new(kind, sr),
            last_phase: [0.0; 3],
            last_det: [[0.0; 2]; 3],
            started: false,
        }
    }

    fn reset(&mut self) {
        self.split.reset();
        for c in &mut self.clocks {
            c.reset();
        }
        for l in self.lanes.iter_mut().flatten() {
            l.reset();
        }
        for f in self.follow.iter_mut().flatten() {
            f.reset();
        }
        for d in self.det.iter_mut().flatten() {
            d.reset();
        }
        if let Some(d) = self.dry.as_mut() {
            for r in d.iter_mut() {
                r.reset();
            }
        }
        self.fx.reset();
        self.started = false;
    }
}

/// Which module and band the display follows, and its running trace.
struct Capture {
    trace: Box<Trace>,
    bin: usize,
    count: usize,
}

pub struct Engine {
    sr: f32,
    compiled: Box<Compiled>,
    modules: Vec<ModuleRt>,
    held: Held,
    garbage: [Option<Box<ConvolverIr>>; 8],
    controls: Controls,
    detector: TransientDetector,
    monitor_filter: DetectFilter,
    look: Ring,
    look_sc: Ring,
    look_len: usize,
    /// Scheduled audio triggers (sample times).
    pending: [i64; 16],
    n_pending: usize,
    t: i64,
    bypass: f32,
    bypass_ring: Ring,
    latency: usize,
    capture: Capture,
    display: Arc<Display>,
    res: Arc<Resources>,
    /// Requests already sent (bits), and when (block counter).
    inflight: u32,
    inflight_at: [u32; 16],
    blocks: u32,
    new_requests: u32,
    midi_out: [(usize, u8); 16],
    n_midi_out: usize,
    sc_level: f32,
    playing_prev: bool,
}

impl Engine {
    pub fn new(sr: f32, display: Arc<Display>, res: Arc<Resources>) -> Self {
        display.sample_rate.store(sr, Ordering::Relaxed);
        let n = (MAX_LATENCY_S * sr) as usize;
        Self {
            sr,
            compiled: Box::default(),
            modules: Kind::ALL.iter().map(|&k| ModuleRt::new(k, sr)).collect(),
            held: Held::default(),
            garbage: Default::default(),
            controls: Controls::default(),
            detector: TransientDetector::new(sr),
            monitor_filter: DetectFilter::default(),
            look: Ring::new((LOOKAHEAD_S * sr) as usize + 8),
            look_sc: Ring::new((LOOKAHEAD_S * sr) as usize + 8),
            look_len: (LOOKAHEAD_S * sr) as usize,
            pending: [0; 16],
            n_pending: 0,
            t: 0,
            bypass: 0.0,
            bypass_ring: Ring::new(n),
            latency: 0,
            capture: Capture { trace: Box::default(), bin: 0, count: 0 },
            display,
            res,
            inflight: 0,
            inflight_at: [0; 16],
            blocks: 0,
            new_requests: 0,
            midi_out: [(0, 0); 16],
            n_midi_out: 0,
            sc_level: 0.0,
            playing_prev: false,
        }
    }

    pub fn sample_rate(&self) -> f32 {
        self.sr
    }

    pub fn compiled(&self) -> &Compiled {
        &self.compiled
    }

    /// Takes a newer compiled patch from the hand-over, if any.
    pub fn take_patch(&mut self, handoff: &Handoff) {
        let old_chain: [bool; KINDS] = std::array::from_fn(|i| self.compiled.in_chain(Kind::ALL[i]));
        let old_hashes: [[[u64; 2]; 3]; KINDS] = std::array::from_fn(|k| std::array::from_fn(|b| std::array::from_fn(|l| self.compiled.modules[k].bands[b].lanes[l].hash)));
        if !handoff.take(&mut self.compiled) {
            return;
        }
        for (k, m) in self.modules.iter_mut().enumerate() {
            let now = self.compiled.in_chain(Kind::ALL[k]);
            if now && !old_chain[k] {
                m.reset();
            }
            for b in 0..3 {
                for l in 0..2 {
                    let lane = &mut m.lanes[b][l];
                    if lane.palette.is_some() && self.compiled.modules[k].bands[b].lanes[l].hash != old_hashes[k][b][l] {
                        lane.palette = None;
                    }
                }
            }
        }
    }

    /// Sets the whole patch at once (initialization, tests).
    pub fn set_compiled(&mut self, mut c: Compiled) {
        c.version = self.compiled.version + 1;
        *self.compiled = c;
        for m in &mut self.modules {
            m.reset();
        }
    }

    pub fn set_controls(&mut self, c: &Controls) {
        self.controls = *c;
    }

    pub fn reset(&mut self) {
        for m in &mut self.modules {
            m.reset();
        }
        self.detector.reset();
        self.look.reset();
        self.look_sc.reset();
        self.bypass_ring.reset();
        self.n_pending = 0;
        self.bypass = if self.controls.bypass { 1.0 } else { 0.0 };
        if let Some(e) = self.held.echo.as_mut() {
            for r in &mut e.rings {
                r.reset();
            }
        }
        for u in self.held.unit.iter_mut().flatten() {
            for c in &mut u.conv {
                c.reset();
            }
        }
    }

    /// The latency the current setup needs (samples).
    pub fn latency(&self) -> usize {
        self.latency
    }

    fn module_latency(&self, k: Kind) -> usize {
        match k {
            Kind::Pitch => pitch::latency(&self.controls.pitch, self.sr),
            Kind::Drive => drive::latency(),
            _ => 0,
        }
    }

    fn compute_latency(&self) -> usize {
        let look = if self.compiled.audio_trigger { self.look_len } else { 0 };
        let chain: usize = self.compiled.chain().iter().map(|&k| self.module_latency(k)).sum();
        (look + chain).min((MAX_LATENCY_S * self.sr) as usize - 8)
    }

    /// Requests raised in the last block (bits of [`req`]); the plugin hands them to the loader.
    pub fn take_requests(&mut self) -> u32 {
        std::mem::take(&mut self.new_requests)
    }

    /// MIDI notes to send (sample offset, note) from the last block.
    pub fn midi_out(&self) -> &[(usize, u8)] {
        &self.midi_out[..self.n_midi_out]
    }

    fn request(&mut self, bit: u32) {
        let slot = bit.trailing_zeros() as usize;
        let stale = self.blocks.wrapping_sub(self.inflight_at[slot.min(15)]) > 4000;
        if self.inflight & bit == 0 || stale {
            self.inflight |= bit;
            self.inflight_at[slot.min(15)] = self.blocks;
            self.new_requests |= bit;
        }
    }

    fn stash(&mut self, g: Box<ConvolverIr>) {
        // Leave it for the loader to drop; keep it if every slot is taken
        let mut g = Some(g);
        for slot in &self.res.garbage {
            if let Ok(mut s) = slot.try_lock() {
                if s.is_none() {
                    *s = g.take();
                    break;
                }
            }
        }
        if let Some(g) = g {
            if let Some(free) = self.garbage.iter_mut().find(|x| x.is_none()) {
                *free = Some(g);
            } else {
                // Nowhere to put it: forget it rather than free memory on the audio thread
                std::mem::forget(g);
            }
        }
    }

    /// Picks up buffers the loader prepared, and asks for missing ones.
    fn sync_resources(&mut self) {
        let sr = self.sr;
        // Retry leftover garbage
        for i in 0..self.garbage.len() {
            if let Some(g) = self.garbage[i].take() {
                self.stash(g);
            }
        }
        if self.compiled.in_chain(Kind::Time) && self.held.time.is_none() {
            let got = self.res.time.try_lock().ok().and_then(|mut s| if s.as_ref().is_some_and(|b| b.sr == sr) { s.take() } else { None });
            match got {
                Some(b) => {
                    self.held.time = Some(b);
                    self.inflight &= !req::TIME;
                }
                None => self.request(req::TIME),
            }
        }
        if self.compiled.in_chain(Kind::Echo) && self.held.echo.is_none() {
            let got = self.res.echo.try_lock().ok().and_then(|mut s| if s.as_ref().is_some_and(|b| b.sr == sr) { s.take() } else { None });
            match got {
                Some(b) => {
                    self.held.echo = Some(b);
                    self.inflight &= !req::ECHO;
                }
                None => self.request(req::ECHO),
            }
        }
        if self.compiled.in_chain(Kind::Noise) {
            for b in 0..3 {
                if !self.compiled.module(Kind::Noise).has_band(b) {
                    continue;
                }
                let want = noise_tag(self.compiled.module(Kind::Noise).bands[b].source, sr);
                if self.held.noise[b].as_ref().is_some_and(|n| n.tag == want) {
                    continue;
                }
                let mut got = false;
                if let Ok(mut s) = self.res.noise[b].try_lock() {
                    if s.as_ref().is_some_and(|n| n.tag == want) {
                        // The old buffer goes back into the slot for the loader to drop
                        std::mem::swap(&mut *s, &mut self.held.noise[b]);
                        got = true;
                    }
                }
                if got {
                    self.inflight &= !(req::NOISE << b);
                } else {
                    self.request(req::NOISE << b);
                }
            }
        }
        if self.compiled.in_chain(Kind::Reverb) {
            for b in 0..3 {
                if !self.compiled.module(Kind::Reverb).has_band(b) {
                    continue;
                }
                if self.held.unit[b].is_none() {
                    let got = self.res.unit[b].try_lock().ok().and_then(|mut s| if s.as_ref().is_some_and(|u| u.sr == sr) { s.take() } else { None });
                    match got {
                        Some(u) => {
                            self.held.unit[b] = Some(u);
                            self.inflight &= !(req::UNIT << b);
                        }
                        None => {
                            self.request(req::UNIT << b);
                            continue;
                        }
                    }
                }
                let want = ir_tag(self.compiled.module(Kind::Reverb).bands[b].source, &self.controls.reverb, sr);
                let Fx::Reverb(bands) = &mut self.modules[Kind::Reverb.index()].fx else { continue };
                if bands[b].tag == want {
                    continue;
                }
                let mut incoming = None;
                if let Ok(mut s) = self.res.ir[b].try_lock() {
                    if let Some(ir) = s.as_mut().filter(|ir| ir.tag == want && ir.ir.iter().all(Option::is_some)) {
                        // The responses move out; the empty shell stays for the loader to drop
                        incoming = Some([ir.ir[0].take(), ir.ir[1].take()]);
                    }
                }
                match incoming {
                    Some([Some(l), Some(r)]) => {
                        bands[b].tag = want;
                        let unit = self.held.unit[b].as_mut().expect("checked above");
                        let mut old = [unit.conv[0].set_ir(l), unit.conv[1].set_ir(r)];
                        for o in old.iter_mut() {
                            if let Some(g) = o.take() {
                                self.stash(g);
                            }
                        }
                        self.inflight &= !(req::IR << b);
                    }
                    _ => self.request(req::IR << b),
                }
            }
            for b in 0..3 {
                if let Some(u) = self.held.unit[b].as_mut() {
                    let mut gs = [u.conv[0].take_garbage(), u.conv[1].take_garbage()];
                    for g in gs.iter_mut() {
                        if let Some(g) = g.take() {
                            self.stash(g);
                        }
                    }
                }
            }
        }
    }

    /// Processes a block. `left`/`right` are the main channels (the same data twice for mono),
    /// `sc` the side chain when connected, `notes` this block's MIDI notes in order.
    pub fn process(&mut self, left: &mut [f32], right: &mut [f32], sc: Option<(&[f32], &[f32])>, notes: &[NoteOn], tr: &Transport) {
        let n = left.len().min(right.len());
        self.blocks = self.blocks.wrapping_add(1);
        self.n_midi_out = 0;
        self.sync_resources();
        self.latency = self.compute_latency();
        self.display.latency.store(self.latency as u32, Ordering::Relaxed);
        self.display.bpm.store(tr.bpm as f32, Ordering::Relaxed);
        let sr = self.sr;
        let c_smooth = coef(0.01, sr);
        let active = self.display.active.load(Ordering::Relaxed);
        let selected = self.display.selected.load(Ordering::Relaxed) as usize;
        let sel_band = (self.display.selected_band.load(Ordering::Relaxed) as usize).min(2);
        if self.capture.trace.kind as usize != selected || self.capture.trace.band as usize != sel_band {
            self.capture.trace.kind = selected.min(255) as u8;
            self.capture.trace.band = sel_band as u8;
            self.capture.trace.clear();
        }
        let bypass_target = if self.controls.bypass { 1.0 } else { 0.0 };
        let bypass_step = 1.0 / (0.01 * sr);
        let mut note_i = 0;
        let bpm = tr.bpm.max(1.0);
        let bpb = if tr.beats_per_bar > 0.0 { tr.beats_per_bar } else { 4.0 };
        let mut sc_peak = 0.0f32;
        // Palette waves by automation
        for (k, m) in self.modules.iter_mut().enumerate() {
            for b in 0..3 {
                for l in 0..2 {
                    let w = self.controls.wave[k][b][l];
                    if w != m.wave_prev[b][l] {
                        m.wave_prev[b][l] = w;
                        if w > 0 && self.compiled.palette.get(w as usize - 1).is_some_and(|p| p.is_some()) {
                            m.lanes[b][l].palette = Some(w - 1);
                            let slot = &self.display.palette_loads[lane_slot(k, b, l)];
                            let count = (slot.load(Ordering::Relaxed) >> 8) + 1;
                            slot.store((count << 8) | (w as u64 - 1), Ordering::Relaxed);
                        }
                    }
                }
            }
        }

        for i in 0..n {
            // MIDI
            while note_i < notes.len() && notes[note_i].at <= i {
                let ev = notes[note_i];
                note_i += 1;
                self.note_on(ev);
            }
            let play_started = tr.playing && !self.playing_prev && i == 0;
            let frame = Frame {
                playing: tr.playing && tr.beats.is_some(),
                beats: tr.beats.unwrap_or(0.0) + i as f64 * bpm / 60.0 / sr as f64,
                seconds: tr.seconds.unwrap_or(0.0) + i as f64 / sr as f64,
                bpm,
                beats_per_bar: bpb,
                play_started,
            };
            let input = [left[i], right[i]];
            let sc_in = sc.map(|(l, r)| [l[i], r[i]]);
            if let Some(s) = sc_in {
                sc_peak = sc_peak.max(s[0].abs()).max(s[1].abs());
            }
            let sc_ok = sc_in.is_some() && self.sc_level > 1e-5;
            let side = sc_in.unwrap_or([0.0; 2]);

            // Audio trigger, on the signal before the look-ahead
            let mut x = input;
            let mut s = side;
            if self.compiled.audio_trigger {
                let setup = self.compiled.trigger;
                let src = if setup.sidechain && sc_ok { side } else { input };
                let mono = 0.5 * (src[0] + src[1]);
                if self.detector.process(mono, &setup) {
                    let shift = (setup.shift_ms * 0.001 * sr) as i64;
                    let at = self.t + self.look_len as i64 - self.detector.lag() as i64 + shift;
                    if self.n_pending < self.pending.len() {
                        self.pending[self.n_pending] = at;
                        self.n_pending += 1;
                    }
                    self.display.transients.fetch_add(1, Ordering::Relaxed);
                    if let Some(note) = setup.midi_out {
                        if self.n_midi_out < self.midi_out.len() {
                            self.midi_out[self.n_midi_out] = (i, note);
                            self.n_midi_out += 1;
                        }
                    }
                }
                self.look.push(x);
                self.look_sc.push(s);
                x = [self.look.tap(0, self.look_len), self.look.tap(1, self.look_len)];
                s = [self.look_sc.tap(0, self.look_len), self.look_sc.tap(1, self.look_len)];
                // Fire the triggers due now
                let mut j = 0;
                while j < self.n_pending {
                    if self.pending[j] <= self.t {
                        self.audio_trigger();
                        self.pending[j] = self.pending[self.n_pending - 1];
                        self.n_pending -= 1;
                    } else {
                        j += 1;
                    }
                }
            }

            // The chain
            let mut y = x;
            for ci in 0..self.compiled.chain_len {
                let k = self.compiled.chain[ci];
                let ki = k.index();
                let lat = self.module_latency(k);
                let cm = &self.compiled.modules[ki];
                let capture = if active && selected == ki { Some(&mut self.capture) } else { None };
                y = process_module(
                    &mut self.modules[ki],
                    cm,
                    &self.compiled,
                    &self.controls,
                    &mut self.held,
                    &frame,
                    y,
                    s,
                    sc_ok,
                    lat,
                    sr,
                    c_smooth,
                    capture,
                    sel_band,
                    &self.display,
                );
            }

            // Monitoring: the trigger's or an envelope's detection signal
            if self.compiled.audio_trigger && self.compiled.trigger.monitor {
                let setup = self.compiled.trigger;
                self.monitor_filter.set(setup.lo_hz, setup.hi_hz, sr);
                let src = if setup.sidechain && sc_ok { s } else { x };
                let m = self.monitor_filter.process(0.5 * (src[0] + src[1]));
                y = [m, m];
            } else if selected < KINDS && self.compiled.in_chain(Kind::ALL[selected]) && self.compiled.modules[selected].solo_sc {
                let m = &self.modules[selected];
                let l = 0;
                let d = m.last_det[sel_band][l];
                y = [d, d];
            }

            // Master bypass: the dry signal, delayed like the chain
            self.bypass_ring.push(input);
            self.bypass += (bypass_target - self.bypass).clamp(-bypass_step, bypass_step);
            if self.bypass > 0.0 {
                let d = [self.bypass_ring.tap(0, self.latency), self.bypass_ring.tap(1, self.latency)];
                y = [y[0] + (d[0] - y[0]) * self.bypass, y[1] + (d[1] - y[1]) * self.bypass];
            }
            left[i] = if y[0].is_finite() { y[0] } else { 0.0 };
            right[i] = if y[1].is_finite() { y[1] } else { 0.0 };
            self.t += 1;
        }
        self.playing_prev = tr.playing;
        self.sc_level = self.sc_level.max(sc_peak) * 0.9 + sc_peak * 0.1;
        if sc.is_none() {
            self.sc_level = 0.0;
        }
        self.display.sidechain.store(self.sc_level > 1e-5, Ordering::Relaxed);

        if active {
            self.publish_display(selected, sel_band, n);
        }
    }

    fn note_on(&mut self, ev: NoteOn) {
        let ch = self.compiled.midi_channel;
        if ch > 0 && ev.channel + 1 != ch {
            return;
        }
        let hz = midi_hz(ev.note as f32) as f64;
        let pc = ev.note % 12;
        if self.compiled.midi_switch && (1..=9).contains(&pc) {
            let slot = (pc - 1) as usize;
            if let Some(Some(p)) = self.compiled.palette.get(slot) {
                let (k, b, l) = (p.kind.index(), p.band as usize, p.lane as usize);
                self.modules[k].lanes[b][l].palette = Some(slot as u8);
                let s = &self.display.palette_loads[lane_slot(k, b, l)];
                let count = (s.load(Ordering::Relaxed) >> 8) + 1;
                s.store((count << 8) | slot as u64, Ordering::Relaxed);
            }
            return;
        }
        let retrigger = !self.compiled.midi_switch || pc == 0;
        for ci in 0..self.compiled.chain_len {
            let k = self.compiled.chain[ci].index();
            let cm = &self.compiled.modules[k];
            for b in 0..3 {
                let m = &mut self.modules[k];
                m.clocks[b].note_hz = hz;
                if retrigger && cm.bands[b].timing.trigger == Trigger::Midi {
                    m.clocks[b].trigger();
                    for l in &mut m.lanes[b] {
                        l.reset();
                    }
                }
            }
        }
    }

    fn audio_trigger(&mut self) {
        for ci in 0..self.compiled.chain_len {
            let k = self.compiled.chain[ci].index();
            let cm = &self.compiled.modules[k];
            for b in 0..3 {
                if cm.bands[b].timing.trigger == Trigger::Audio {
                    let m = &mut self.modules[k];
                    m.clocks[b].trigger();
                    for l in &mut m.lanes[b] {
                        l.reset();
                    }
                }
            }
        }
    }

    fn publish_display(&mut self, selected: usize, sel_band: usize, n: usize) {
        if selected < KINDS {
            let m = &mut self.modules[selected];
            for b in 0..3 {
                self.display.phase[b].store(m.clocks[b].phase as f32, Ordering::Relaxed);
                for l in 0..2 {
                    self.display.value[b][l].store(m.lanes[b][l].value, Ordering::Relaxed);
                    self.display.wave[b][l].store(m.lanes[b][l].wave_value, Ordering::Relaxed);
                    self.display.env[b][l].store(m.follow[b][l].value(), Ordering::Relaxed);
                }
            }
            match &mut m.fx {
                Fx::Comp(bands) => {
                    for b in 0..3 {
                        self.display.gr[b].fetch_max(bands[b].shown_gr, Ordering::Relaxed);
                        bands[b].shown_gr = 0.0;
                    }
                }
                Fx::Drive(bands) => {
                    let p = bands.iter().map(|d| d.peak).fold(0.0, f32::max);
                    self.display.drive_peak.fetch_max(p, Ordering::Relaxed);
                    for d in bands.iter_mut() {
                        d.peak = 0.0;
                    }
                }
                Fx::Time(bands) => {
                    self.display.time_offset.store(bands[sel_band].shown_offset, Ordering::Relaxed);
                    self.display.time_range.store(bands[sel_band].shown_range.max(1.0), Ordering::Relaxed);
                }
                _ => {}
            }
        }
        self.capture.count += n;
        if self.capture.count as f32 > self.sr / 40.0 {
            self.capture.count = 0;
            if let Ok(mut t) = self.display.trace.try_lock() {
                t.clone_from(&self.capture.trace);
            }
        }
    }
}

/// Lane edges of band `b` (Hz), for detection filters that follow the band.
fn band_edges(cm: &CModule, b: usize) -> (f32, f32) {
    let lo = match b {
        0 => 20.0,
        1 if cm.split[0] > 0.0 => cm.split[0],
        1 => 20.0,
        _ => cm.split[1],
    };
    let hi = match b {
        0 => cm.split[0],
        1 if cm.split[1] > 0.0 => cm.split[1],
        1 => 20000.0,
        _ => 20000.0,
    };
    (lo, hi)
}

#[allow(clippy::too_many_arguments)]
#[inline]
fn process_module(
    rt: &mut ModuleRt,
    cm: &CModule,
    compiled: &Compiled,
    ctl: &Controls,
    held: &mut Held,
    frame: &Frame,
    x: [f32; 2],
    sc: [f32; 2],
    sc_ok: bool,
    latency: usize,
    sr: f32,
    c: f32,
    mut capture: Option<&mut Capture>,
    sel_band: usize,
    display: &Display,
) -> [f32; 2] {
    let k = rt.kind.index();
    rt.split.set(cm.split, cm.slope, sr);
    if !rt.started {
        rt.started = true;
        rt.on = if ctl.on[k] { 1.0 } else { 0.0 };
        rt.mix = std::array::from_fn(|b| ctl.mix[k][b] * ctl.master_mix);
        rt.shift = ctl.shift[k];
    }
    let bands = if rt.split.is_split() { rt.split.split(x) } else { [[0.0; 2], x, [0.0; 2]] };
    let defs = rt.kind.lanes();
    let mut out = [0.0f32; 2];
    let mut dry_sum = [0.0f32; 2];
    let shown_band = if rt.split.is_split() { sel_band } else { 1 };
    for b in 0..3 {
        if !cm.has_band(b) {
            continue;
        }
        let xb = bands[b];
        let cb = &cm.bands[b];
        let phase = rt.clocks[b].step(&cb.timing, frame, sr as f64) as f32;
        let period_s = rt.clocks[b].period_s as f32;
        let mut m = [0.5f32; 2];
        for l in 0..defs.len() {
            let cl = &cb.lanes[l];
            let e = if cl.env.on {
                let src = if cl.env.sidechain && sc_ok { sc } else if cl.env.free { x } else { xb };
                let f = &mut rt.det[b][l];
                if cl.env.free {
                    f.set(cl.env.lo_hz, cl.env.hi_hz, sr);
                } else if cl.env.sidechain && sc_ok {
                    let (lo, hi) = band_edges(cm, b);
                    f.set(lo, hi, sr);
                } else {
                    f.off();
                }
                let d = f.process(0.5 * (src[0] + src[1]));
                rt.last_det[b][l] = d;
                rt.follow[b][l].process(d, &cl.env, sr)
            } else {
                0.0
            };
            let table: &[f32] = match rt.lanes[b][l].palette.and_then(|s| compiled.palette.get(s as usize)).and_then(|p| p.as_ref()) {
                Some(p) => &p.table,
                None => &cl.table,
            };
            rt.shift[b][l] += (ctl.shift[k][b][l] - rt.shift[b][l]) * c;
            m[l] = rt.lanes[b][l].eval(cl, table, phase, rt.shift[b][l], e, period_s, sr);
        }
        let ctx = Ctx { sr, bpm: frame.bpm as f32, beats_per_bar: frame.beats_per_bar as f32, period: period_s * sr };
        let y = match &mut rt.fx {
            Fx::Time(st) => match held.time.as_mut() {
                Some(bufs) => st[b].process(&mut bufs.rings[b], xb, m[0], &ctl.time, &ctx),
                None => xb,
            },
            Fx::Pitch(st) => st[b].process(xb, m[0], m[1], &ctl.pitch),
            Fx::Drive(st) => st[b].process(xb, m[0], &ctl.drive, sr),
            Fx::Noise(st) => st[b].process(held.noise[b].as_deref(), xb, m[0], m[1], &ctl.noise, sr),
            Fx::Reverb(st) => {
                let s = &ctl.reverb;
                if s.clear {
                    let cl = &cb.lanes[1];
                    let last = rt.last_phase[b];
                    let crossed = cl.clears[..cl.n_clears].iter().any(|&p| if phase >= last { last < p && phase >= p } else { p > last || p <= phase });
                    if crossed {
                        if let Some(u) = held.unit[b].as_mut() {
                            for cv in &mut u.conv {
                                cv.reset();
                            }
                        }
                    }
                }
                st[b].process(held.unit[b].as_deref_mut(), xb, m[0], m[1], s, sr)
            }
            Fx::Filter(st) => st[b].process(xb, m[0], m[1], &ctl.filter, sr),
            Fx::Flow(st) => st[b].process(xb, m[0], m[1], &ctl.flow, sr),
            Fx::Crush(st) => st[b].process(xb, m[0], m[1], &ctl.crush, sr),
            Fx::Volume => basic::volume(xb, m[0], &ctl.volume),
            Fx::Pan(st) => st[b].process(xb, m[0], &ctl.pan, sr),
            Fx::Width => basic::width(xb, m[0], &ctl.width),
            Fx::Echo(st) => match held.echo.as_mut() {
                Some(bufs) => st[b].process(&mut bufs.rings[b], xb, m[0], m[1], &ctl.echo, frame.bpm as f32, sr),
                None => xb,
            },
            Fx::Comp(st) => {
                let d = &cm.detectors[b];
                let src = if d.sidechain && sc_ok { sc } else if d.free { x } else { xb };
                let f = &mut rt.det[b][0];
                if d.free {
                    f.set(d.lo_hz, d.hi_hz, sr);
                } else if d.sidechain && sc_ok {
                    let (lo, hi) = band_edges(cm, b);
                    f.set(lo, hi, sr);
                } else {
                    f.off();
                }
                let det = f.process(src[0].abs().max(src[1].abs()).copysign(src[0] + src[1]));
                rt.last_det[b][0] = det;
                st[b].process(xb, det, &ctl.comp[b], sr)
            }
            Fx::Scope => xb,
        };
        rt.last_phase[b] = phase;
        let dry = match (rt.dry.as_mut(), latency) {
            (Some(rings), l) if l > 0 => {
                rings[b].push(xb);
                [rings[b].tap(0, l), rings[b].tap(1, l)]
            }
            _ => xb,
        };
        rt.mix[b] += (ctl.mix[k][b] * ctl.master_mix - rt.mix[b]) * c;
        let mixv = rt.mix[b];
        let o = [dry[0] + (y[0] - dry[0]) * mixv, dry[1] + (y[1] - dry[1]) * mixv];
        dry_sum[0] += dry[0];
        dry_sum[1] += dry[1];
        if cm.solo.is_none_or(|s| s as usize == b) {
            out[0] += o[0];
            out[1] += o[1];
        }
        if b == shown_band {
            if let Some(cap) = capture.as_deref_mut() {
                let bin = ((phase * BINS as f32) as usize).min(BINS - 1);
                let t = &mut cap.trace;
                if bin != cap.bin {
                    cap.bin = bin;
                    for ch in 0..2 {
                        t.in_lo[ch][bin] = f32::MAX;
                        t.in_hi[ch][bin] = f32::MIN;
                        t.out_lo[ch][bin] = f32::MAX;
                        t.out_hi[ch][bin] = f32::MIN;
                    }
                    t.sc[bin] = 0.0;
                }
                for ch in 0..2 {
                    t.in_lo[ch][bin] = t.in_lo[ch][bin].min(xb[ch]);
                    t.in_hi[ch][bin] = t.in_hi[ch][bin].max(xb[ch]);
                    t.out_lo[ch][bin] = t.out_lo[ch][bin].min(o[ch]);
                    t.out_hi[ch][bin] = t.out_hi[ch][bin].max(o[ch]);
                }
                let det = if sc_ok { sc[0].abs().max(sc[1].abs()) } else { rt.last_det[b][0].abs() };
                t.sc[bin] = t.sc[bin].max(det);
                for l in 0..2 {
                    t.value[l][bin] = if l < defs.len() { m[l] } else { f32::NAN };
                }
            }
        }
    }
    let _ = display;
    rt.on += ((ctl.on[k] as u8 as f32) - rt.on) * c;
    if rt.on < 0.9999 {
        let w = rt.on;
        out = [dry_sum[0] + (out[0] - dry_sum[0]) * w, dry_sum[1] + (out[1] - dry_sum[1]) * w];
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sculpt::compile::compile;
    use crate::sculpt::patch::Patch;

    fn engine_with(kinds: &[Kind]) -> Engine {
        let mut e = Engine::new(48000.0, Arc::new(Display::default()), Arc::new(Resources::default()));
        let mut p = Patch::default();
        for &k in kinds {
            p.add(k);
        }
        e.set_compiled(compile(&p));
        e
    }

    fn run(e: &mut Engine, blocks: usize, f: impl Fn(usize) -> f32) -> Vec<f32> {
        let mut out = Vec::new();
        let mut t = 0;
        for _ in 0..blocks {
            let secs = t as f64 / 48000.0;
            let tr = Transport { playing: true, beats: Some(secs * 2.0), seconds: Some(secs), bpm: 120.0, beats_per_bar: 4.0 };
            let mut l: Vec<f32> = (0..256).map(|i| f(t + i)).collect();
            let mut r = l.clone();
            e.process(&mut l, &mut r, None, &[], &tr);
            out.extend_from_slice(&l);
            t += 256;
        }
        out
    }

    #[test]
    fn empty_chain_passes_audio() {
        let mut e = engine_with(&[]);
        let y = run(&mut e, 4, |i| (i as f32 * 0.01).sin());
        for (i, v) in y.iter().enumerate() {
            assert!((v - (i as f32 * 0.01).sin()).abs() < 1e-6);
        }
    }

    #[test]
    fn every_module_runs_clean() {
        for k in Kind::ALL {
            let mut e = engine_with(&[k]);
            let y = run(&mut e, 200, |i| 0.3 * (i as f32 * 0.03).sin());
            assert!(y.iter().all(|v| v.is_finite() && v.abs() < 4.0), "{k:?}");
        }
        let mut e = engine_with(&Kind::ALL);
        let y = run(&mut e, 200, |i| 0.3 * (i as f32 * 0.03).sin());
        assert!(y.iter().all(|v| v.is_finite()));
    }

    #[test]
    fn multiband_neutral_module_is_flat() {
        let mut e = Engine::new(48000.0, Arc::new(Display::default()), Arc::new(Resources::default()));
        let mut p = Patch::default();
        p.add(Kind::Volume);
        let m = p.module_mut(Kind::Volume);
        m.split_lo = 200.0;
        m.split_hi = 3000.0;
        e.set_compiled(compile(&p));
        let y = run(&mut e, 200, |i| 0.5 * (std::f32::consts::TAU * 1000.0 * i as f32 / 48000.0).sin());
        let peak = y[40000..].iter().fold(0.0f32, |m, v| m.max(v.abs()));
        assert!((peak - 0.5).abs() < 0.02, "{peak}");
    }

    #[test]
    fn latency_counts_pitch_and_lookahead() {
        let mut e = engine_with(&[Kind::Pitch]);
        run(&mut e, 1, |_| 0.0);
        assert_eq!(e.latency(), pitch::latency(&Default::default(), 48000.0));
        let mut p = Patch::default();
        p.add(Kind::Volume);
        p.module_mut(Kind::Volume).bands[1].timing.trigger = Trigger::Audio;
        e.set_compiled(compile(&p));
        run(&mut e, 1, |_| 0.0);
        assert_eq!(e.latency(), (LOOKAHEAD_S * 48000.0) as usize);
    }

    /// CPU use per module (run with --release --ignored --nocapture).
    #[test]
    #[ignore]
    fn print_cpu() {
        let sr = 48000.0f32;
        let res = Arc::new(Resources::default());
        let measure = |kinds: &[Kind], split: bool| -> f64 {
            let mut e = Engine::new(sr, Arc::new(Display::default()), res.clone());
            let mut p = Patch::default();
            for &k in kinds {
                p.add(k);
                if split {
                    let m = p.module_mut(k);
                    m.split_lo = 200.0;
                    m.split_hi = 3000.0;
                }
                // Give every lane some movement and an envelope
                for b in &mut p.module_mut(k).bands {
                    for l in &mut b.lanes {
                        l.wave = crate::sculpt::presets::sine(0.2, 0.8, 2);
                        l.env.on = k.has_env();
                    }
                }
            }
            e.set_compiled(compile(&p));
            // Big buffers, as the loader would make them
            *res.time.lock().unwrap() = Some(Box::new(TimeBuffers::new(sr)));
            *res.echo.lock().unwrap() = Some(Box::new(EchoBuffers::new(sr)));
            for b in 0..3 {
                *res.unit[b].lock().unwrap() = Some(Box::new(ReverbUnit::new(sr)));
                let ir = crate::sculpt::irgen::generate("Concert Hall", sr).unwrap();
                let l = crate::sculpt::fx::reverb::layout(sr);
                let tag = ir_tag(compile(&p).module(Kind::Reverb).bands[b].source, &Controls::default().reverb, sr);
                *res.ir[b].lock().unwrap() = Some(Box::new(crate::sculpt::fx::reverb::ReverbIr { ir: [Some(Box::new(ConvolverIr::new(&ir[0], &l))), Some(Box::new(ConvolverIr::new(&ir[1], &l)))], tag }));
                let n = crate::sculpt::noisegen::generate("Pink", sr).unwrap();
                let tag = noise_tag(compile(&p).module(Kind::Noise).bands[b].source, sr);
                *res.noise[b].lock().unwrap() = Some(Box::new(NoiseBuf { data: n, sr, tag }));
            }
            let tr = Transport { playing: true, beats: Some(0.0), seconds: Some(0.0), bpm: 120.0, beats_per_bar: 4.0 };
            let mut l = vec![0.0f32; 256];
            let mut r = vec![0.0f32; 256];
            // Warm up (picks up the buffers)
            for _ in 0..20 {
                e.process(&mut l, &mut r, None, &[], &tr);
            }
            let blocks = (sr as usize * 4) / 256;
            let mut t = 0usize;
            let start = std::time::Instant::now();
            for _ in 0..blocks {
                for i in 0..256 {
                    let x = 0.3 * ((t + i) as f32 * 0.031).sin();
                    l[i] = x;
                    r[i] = x;
                }
                t += 256;
                e.process(&mut l, &mut r, None, &[], &tr);
            }
            start.elapsed().as_secs_f64() / 4.0 * 100.0
        };
        for k in Kind::ALL {
            println!("{:<10} {:6.2} %   3 bands {:6.2} %", k.name(), measure(&[k], false), measure(&[k], true));
        }
        println!("All 14     {:6.2} %   3 bands {:6.2} %", measure(&Kind::ALL, false), measure(&Kind::ALL, true));
    }

    #[test]
    fn volume_follows_its_wave() {
        // A square wave on the volume, 1/4 note at 120 BPM = 24000 samples
        let mut p = Patch::default();
        p.add(Kind::Volume);
        let m = p.module_mut(Kind::Volume);
        m.bands[1].timing.length = 5;
        m.bands[1].lanes[0].wave = crate::sculpt::presets::steps(&[1.0, 0.0], crate::sculpt::wave::PointKind::Hard);
        let mut e = Engine::new(48000.0, Arc::new(Display::default()), Arc::new(Resources::default()));
        e.set_compiled(compile(&p));
        let y = run(&mut e, 100, |_| 0.5);
        assert!((y[5000] - 0.5).abs() < 1e-4, "{}", y[5000]);
        assert!(y[17000].abs() < 1e-4, "{}", y[17000]);
    }
}
