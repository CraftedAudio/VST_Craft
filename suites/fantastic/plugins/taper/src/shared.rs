//! State shared between the audio thread and the editor.

use atomic_float::AtomicF32;
use nice_plug_egui::RepaintNotifier;
use rtrb::{Consumer, Producer, RingBuffer};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::Mutex;

/// One column of the scrolling level display.
#[derive(Debug, Clone, Copy, Default)]
pub struct LevelFrame {
    pub input_db: f32,
    pub output_db: f32,
    /// Gain change in dB: negative for compression, positive for upward compression.
    pub gain_db: f32,
}

/// The editor's ends of the audio-to-GUI streams.
pub struct Streams {
    pub levels: Consumer<LevelFrame>,
    pub sidechain: Consumer<f32>,
}

/// The audio thread's ends of the audio-to-GUI streams.
pub struct Producers {
    pub levels: Producer<LevelFrame>,
    pub sidechain: Producer<f32>,
}

pub fn streams() -> (Producers, Streams) {
    let (lp, lc) = RingBuffer::new(4096);
    let (sp, sc) = RingBuffer::new(1 << 15);
    (
        Producers {
            levels: lp,
            sidechain: sp,
        },
        Streams {
            levels: lc,
            sidechain: sc,
        },
    )
}

pub struct Shared {
    pub sample_rate: AtomicF32,
    pub channels: AtomicU32,
    pub latency: AtomicU32,
    /// Peaks since the editor last read them.
    pub input_peak: [AtomicF32; 2],
    pub output_peak: [AtomicF32; 2],
    /// Largest gain change magnitude since the editor last read it, and its sign.
    pub gain_change: AtomicF32,
    /// Current detector level in dB (for the threshold ring and knee display).
    pub detector_db: AtomicF32,
    /// Current threshold shift from Auto Threshold, in dB.
    pub auto_threshold_shift: AtomicF32,
    /// Current auto gain in dB.
    pub auto_gain_db: AtomicF32,
    /// Momentary loudness per channel (LUFS).
    pub input_loudness: [AtomicF32; 2],
    pub output_loudness: [AtomicF32; 2],
    pub streams: Mutex<Option<Streams>>,
    pub repaint: RepaintNotifier,
}

impl Shared {
    pub fn new(streams: Streams) -> Self {
        Self {
            sample_rate: AtomicF32::new(48_000.0),
            channels: AtomicU32::new(2),
            latency: AtomicU32::new(0),
            input_peak: Default::default(),
            output_peak: Default::default(),
            gain_change: AtomicF32::new(0.0),
            detector_db: AtomicF32::new(-150.0),
            auto_threshold_shift: AtomicF32::new(0.0),
            auto_gain_db: AtomicF32::new(0.0),
            input_loudness: std::array::from_fn(|_| AtomicF32::new(-150.0)),
            output_loudness: std::array::from_fn(|_| AtomicF32::new(-150.0)),
            streams: Mutex::new(Some(streams)),
            repaint: RepaintNotifier::new(),
        }
    }

    pub fn is_stereo(&self) -> bool {
        self.channels.load(Ordering::Relaxed) >= 2
    }
}
