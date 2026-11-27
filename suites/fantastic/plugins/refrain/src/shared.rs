//! State shared between the audio thread and the editor.

use atomic_float::AtomicF32;
use nice_plug_egui::RepaintNotifier;
use rtrb::{Consumer, Producer, RingBuffer};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::Mutex;

const RING: usize = 1 << 15;
/// Samples per activity frame for the delay display.
pub const ACTIVITY_HOP: usize = 256;

/// The editor's ends of the streams.
pub struct Streams {
    /// Wet output (mono), for the filter display's analyzer.
    pub wet: Consumer<f32>,
    /// Input and wet peaks per activity frame, for the delay display.
    pub activity: Consumer<(f32, f32)>,
}

pub struct Producers {
    pub wet: Producer<f32>,
    pub activity: Producer<(f32, f32)>,
}

pub fn streams() -> (Producers, Streams) {
    let (wp, wc) = RingBuffer::new(RING);
    let (ap, ac) = RingBuffer::new(4096);
    (Producers { wet: wp, activity: ap }, Streams { wet: wc, activity: ac })
}

pub struct Shared {
    pub sample_rate: AtomicF32,
    pub channels: AtomicU32,
    pub tempo: AtomicF32,
    /// The delay times in use (after sync, offset, pan and modulation).
    pub delay_ms: [AtomicF32; 2],
    pub output_peak: [AtomicF32; 2],
    /// Whether a side chain is connected and carrying signal.
    pub sidechain: AtomicBool,
    /// While held in the editor: play the side chain instead of the output.
    pub audition: AtomicBool,
    pub streams: Mutex<Option<Streams>>,
    pub repaint: RepaintNotifier,
}

impl Shared {
    pub fn new(streams: Streams) -> Self {
        Self {
            sample_rate: AtomicF32::new(48_000.0),
            channels: AtomicU32::new(2),
            tempo: AtomicF32::new(120.0),
            delay_ms: [AtomicF32::new(375.0), AtomicF32::new(375.0)],
            output_peak: Default::default(),
            sidechain: AtomicBool::new(false),
            audition: AtomicBool::new(false),
            streams: Mutex::new(Some(streams)),
            repaint: RepaintNotifier::new(),
        }
    }

    pub fn sample_rate(&self) -> f32 {
        self.sample_rate.load(Ordering::Relaxed)
    }

    pub fn is_stereo(&self) -> bool {
        self.channels.load(Ordering::Relaxed) >= 2
    }
}
