//! State shared between the audio thread and the editor.

use atomic_float::AtomicF32;
use craft_mod::patch::Trigger;
use nice_plug_egui::RepaintNotifier;
use rtrb::{Consumer, Producer, RingBuffer};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU8, Ordering};
use std::sync::Mutex;

pub fn spectrum_stream() -> (Producer<f32>, Consumer<f32>) {
    RingBuffer::new(1 << 15)
}

pub struct Shared {
    pub sample_rate: AtomicF32,
    pub channels: AtomicU32,
    pub latency: AtomicU32,
    /// Output peaks since the editor last read them.
    pub output_peak: [AtomicF32; 2],
    /// The output analyzer stream, taken by the editor while it is open.
    pub spectrum: Mutex<Option<Consumer<f32>>>,
    pub repaint: RepaintNotifier,
    /// What a modulation source's Listen button plays: 0 nothing, 1 the side chain, 2 + k band k.
    audition: AtomicU8,
    /// Signal arrives at the side chain input.
    pub sidechain: AtomicBool,
}

impl Shared {
    pub fn new(spectrum: Consumer<f32>) -> Self {
        Self {
            sample_rate: AtomicF32::new(48_000.0),
            channels: AtomicU32::new(2),
            latency: AtomicU32::new(0),
            output_peak: Default::default(),
            spectrum: Mutex::new(Some(spectrum)),
            repaint: RepaintNotifier::new(),
            audition: AtomicU8::new(0),
            sidechain: AtomicBool::new(false),
        }
    }

    pub fn sample_rate(&self) -> f64 {
        self.sample_rate.load(Ordering::Relaxed) as f64
    }

    pub fn is_stereo(&self) -> bool {
        self.channels.load(Ordering::Relaxed) >= 2
    }

    pub fn set_audition(&self, t: Option<Trigger>) {
        let v = match t {
            Some(Trigger::Sidechain) => 1,
            Some(Trigger::Band(k)) => 2 + k,
            _ => 0,
        };
        self.audition.store(v, Ordering::Relaxed);
    }

    pub fn audition(&self) -> Option<Trigger> {
        match self.audition.load(Ordering::Relaxed) {
            0 => None,
            1 => Some(Trigger::Sidechain),
            v => Some(Trigger::Band(v - 2)),
        }
    }
}
