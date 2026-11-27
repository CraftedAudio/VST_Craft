//! State shared between the audio thread and the editor.

use atomic_float::AtomicF32;
use nice_plug_egui::RepaintNotifier;
use rtrb::{Consumer, Producer, RingBuffer};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::Mutex;

/// One column of the scrolling level display.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LevelFrame {
    pub input_db: f32,
    pub output_db: f32,
}

impl LevelFrame {
    pub const EMPTY: Self = Self {
        input_db: -150.0,
        output_db: -150.0,
    };
}

pub fn level_stream() -> (Producer<LevelFrame>, Consumer<LevelFrame>) {
    RingBuffer::new(4096)
}

pub struct Shared {
    pub sample_rate: AtomicF32,
    pub channels: AtomicU32,
    pub latency: AtomicU32,
    /// Peaks since the editor last read them.
    pub input_peak: AtomicF32,
    pub output_peak: AtomicF32,
    pub gain_db: AtomicF32,
    pub detector_db: AtomicF32,
    pub levels: Mutex<Option<Consumer<LevelFrame>>>,
    pub repaint: RepaintNotifier,
}

impl Shared {
    pub fn new(levels: Consumer<LevelFrame>) -> Self {
        Self {
            sample_rate: AtomicF32::new(48_000.0),
            channels: AtomicU32::new(2),
            latency: AtomicU32::new(0),
            input_peak: AtomicF32::new(0.0),
            output_peak: AtomicF32::new(0.0),
            gain_db: AtomicF32::new(0.0),
            detector_db: AtomicF32::new(-150.0),
            levels: Mutex::new(Some(levels)),
            repaint: RepaintNotifier::new(),
        }
    }

    pub fn sample_rate(&self) -> f64 {
        self.sample_rate.load(Ordering::Relaxed) as f64
    }

    pub fn is_stereo(&self) -> bool {
        self.channels.load(Ordering::Relaxed) >= 2
    }
}
