//! What the audio thread shares with the editor and the loader thread: the compiled patch
//! hand-over, the display data, and the slots big buffers arrive through.

use super::compile::Compiled;
use super::fx::echo::EchoBuffers;
use super::fx::noise::NoiseBuf;
use super::fx::reverb::{ReverbIr, ReverbUnit};
use super::fx::time::TimeBuffers;
use super::patch::KINDS;
use atomic_float::AtomicF32;
use craft_dsp::convolution::ConvolverIr;
use craft_dsp::sync::ready_mutex;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::Mutex;

/// Hands compiled patches to the audio thread without blocking it. The audio thread swaps the
/// new one in and leaves the old one in the slot, where the next publish drops it.
pub struct Handoff {
    slot: Mutex<Option<Box<Compiled>>>,
    version: AtomicU64,
}

impl Default for Handoff {
    fn default() -> Self {
        Self { slot: Mutex::new(None), version: AtomicU64::new(0) }
    }
}

impl Handoff {
    pub fn publish(&self, mut c: Compiled) {
        let v = self.version.fetch_add(1, Ordering::AcqRel) + 1;
        c.version = v;
        let new = Box::new(c);
        if let Ok(mut s) = self.slot.lock() {
            // The old box (if any) is dropped here, on the publishing thread
            *s = Some(new);
        }
    }

    /// On the audio thread: swaps in a newer patch, if one is waiting.
    pub fn take(&self, current: &mut Box<Compiled>) -> bool {
        if self.version.load(Ordering::Acquire) <= current.version {
            return false;
        }
        let Ok(mut s) = self.slot.try_lock() else { return false };
        match s.as_mut() {
            Some(new) if new.version > current.version => {
                std::mem::swap(new, current);
                true
            }
            _ => false,
        }
    }
}

/// Bins of the oscilloscope trace across one LFO cycle.
pub const BINS: usize = 400;

/// The selected module's signals across its LFO cycle (min/max per bin), for the editor.
#[derive(Clone)]
pub struct Trace {
    pub in_lo: [[f32; BINS]; 2],
    pub in_hi: [[f32; BINS]; 2],
    pub out_lo: [[f32; BINS]; 2],
    pub out_hi: [[f32; BINS]; 2],
    /// Peak of the side chain (or the envelope's detection signal).
    pub sc: [f32; BINS],
    /// The lanes' final values.
    pub value: [[f32; BINS]; 2],
    /// Which module and band the trace shows (255 = none).
    pub kind: u8,
    pub band: u8,
}

impl Default for Trace {
    fn default() -> Self {
        Self {
            in_lo: [[0.0; BINS]; 2],
            in_hi: [[0.0; BINS]; 2],
            out_lo: [[0.0; BINS]; 2],
            out_hi: [[0.0; BINS]; 2],
            sc: [0.0; BINS],
            value: [[f32::NAN; BINS]; 2],
            kind: 255,
            band: 1,
        }
    }
}

impl Trace {
    pub fn clear(&mut self) {
        let kind = self.kind;
        let band = self.band;
        *self = Self { kind, band, ..Self::default() };
    }
}

pub const LANE_SLOTS: usize = KINDS * 3 * 2;

pub fn lane_slot(kind: usize, band: usize, lane: usize) -> usize {
    (kind * 3 + band) * 2 + lane
}

/// Live values for the editor.
pub struct Display {
    /// Written by the editor: the module (kind index, 255 = none) and band on screen.
    pub selected: AtomicU32,
    pub selected_band: AtomicU32,
    /// The editor is open (the audio thread only collects display data then).
    pub active: AtomicBool,
    pub trace: Mutex<Box<Trace>>,
    /// The selected module: each band's LFO phase, and each lane's value (final, and the wave
    /// part before the envelope) and envelope.
    pub phase: [AtomicF32; 3],
    pub value: [[AtomicF32; 2]; 3],
    pub wave: [[AtomicF32; 2]; 3],
    pub env: [[AtomicF32; 2]; 3],
    /// Compressor gain reduction per band (dB, largest since read).
    pub gr: [AtomicF32; 3],
    /// Drive input peak (largest since read).
    pub drive_peak: AtomicF32,
    /// Time: read offset and range (samples) of the selected band.
    pub time_offset: AtomicF32,
    pub time_range: AtomicF32,
    /// Counts detected transients (the trigger light).
    pub transients: AtomicU32,
    pub latency: AtomicU32,
    /// A side chain is connected and carries signal.
    pub sidechain: AtomicBool,
    /// Palette waves loaded by MIDI or automation, per lane: (count << 8) | slot.
    pub palette_loads: [AtomicU64; LANE_SLOTS],
    pub sample_rate: AtomicF32,
    pub bpm: AtomicF32,
}

impl Default for Display {
    fn default() -> Self {
        Self {
            selected: AtomicU32::new(255),
            selected_band: AtomicU32::new(1),
            active: AtomicBool::new(false),
            trace: ready_mutex(Box::default()),
            phase: Default::default(),
            value: Default::default(),
            wave: Default::default(),
            env: Default::default(),
            gr: Default::default(),
            drive_peak: AtomicF32::new(0.0),
            time_offset: AtomicF32::new(0.0),
            time_range: AtomicF32::new(1.0),
            transients: AtomicU32::new(0),
            latency: AtomicU32::new(0),
            sidechain: AtomicBool::new(false),
            palette_loads: std::array::from_fn(|_| AtomicU64::new(0)),
            sample_rate: AtomicF32::new(48000.0),
            bpm: AtomicF32::new(120.0),
        }
    }
}

/// Resource requests (bits).
pub mod req {
    pub const TIME: u32 = 1;
    pub const ECHO: u32 = 2;
    pub const NOISE: u32 = 4; // << band
    pub const UNIT: u32 = 32; // << band
    pub const IR: u32 = 256; // << band
}

/// Where buffers built off the audio thread arrive, and where the audio thread leaves what it
/// no longer needs (dropped by the loader).
pub struct Resources {
    pub time: Mutex<Option<Box<TimeBuffers>>>,
    pub echo: Mutex<Option<Box<EchoBuffers>>>,
    pub noise: [Mutex<Option<Box<NoiseBuf>>>; 3],
    pub unit: [Mutex<Option<Box<ReverbUnit>>>; 3],
    pub ir: [Mutex<Option<Box<ReverbIr>>>; 3],
    pub garbage: [Mutex<Option<Box<ConvolverIr>>>; 12],
    /// Requests the loader is working on (it clears them when done).
    pub pending: AtomicU32,
}

impl Default for Resources {
    fn default() -> Self {
        Self {
            time: ready_mutex(None),
            echo: ready_mutex(None),
            noise: std::array::from_fn(|_| ready_mutex(None)),
            unit: std::array::from_fn(|_| ready_mutex(None)),
            ir: std::array::from_fn(|_| ready_mutex(None)),
            garbage: std::array::from_fn(|_| ready_mutex(None)),
            pending: AtomicU32::new(0),
        }
    }
}

impl Resources {
    /// Drops what the audio thread left behind (loader thread).
    pub fn collect_garbage(&self) {
        for g in &self.garbage {
            if let Ok(mut s) = g.lock() {
                s.take();
            }
        }
    }
}
