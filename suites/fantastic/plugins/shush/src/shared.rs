//! State shared between the audio thread and the editor.

use atomic_float::AtomicF32;
use nice_plug_egui::RepaintNotifier;
use rtrb::{Consumer, Producer, RingBuffer};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::Mutex;

/// One column of the scrolling level display.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LevelFrame {
    /// Input peak (after the input level), dBFS.
    pub input_db: f32,
    /// Largest gain reduction in dB (positive).
    pub reduction_db: f32,
}

impl LevelFrame {
    pub const EMPTY: Self = Self {
        input_db: -150.0,
        reduction_db: 0.0,
    };
}

/// The editor's ends of the audio-to-GUI streams.
pub struct Streams {
    pub levels: Consumer<LevelFrame>,
    /// The filtered trigger signal, for the side chain spectrum.
    pub trigger: Consumer<f32>,
}

pub struct Producers {
    pub levels: Producer<LevelFrame>,
    pub trigger: Producer<f32>,
}

pub fn streams() -> (Producers, Streams) {
    let (lp, lc) = RingBuffer::new(4096);
    let (tp, tc) = RingBuffer::new(1 << 15);
    (Producers { levels: lp, trigger: tp }, Streams { levels: lc, trigger: tc })
}

pub struct Shared {
    pub sample_rate: AtomicF32,
    pub channels: AtomicU32,
    pub latency: AtomicU32,
    /// Peaks since the editor last read them.
    pub output_peak: [AtomicF32; 2],
    pub reduction_db: AtomicF32,
    pub detector_db: AtomicF32,
    pub streams: Mutex<Option<Streams>>,
    pub repaint: RepaintNotifier,
}

impl Shared {
    pub fn new(streams: Streams) -> Self {
        Self {
            sample_rate: AtomicF32::new(48_000.0),
            channels: AtomicU32::new(2),
            latency: AtomicU32::new(0),
            output_peak: Default::default(),
            reduction_db: AtomicF32::new(0.0),
            detector_db: AtomicF32::new(-150.0),
            streams: Mutex::new(Some(streams)),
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
