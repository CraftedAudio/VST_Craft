//! State shared between the audio thread and the editor.

use atomic_float::AtomicF32;
use nice_plug_egui::RepaintNotifier;
use rtrb::{Consumer, Producer, RingBuffer};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::Mutex;

const RING: usize = 1 << 15;

/// The editor's ends of the analyzer sample streams (mono).
pub struct Streams {
    pub input: Consumer<f32>,
    pub output: Consumer<f32>,
    pub wet: Consumer<f32>,
}

pub struct Producers {
    pub input: Producer<f32>,
    pub output: Producer<f32>,
    pub wet: Producer<f32>,
}

pub fn streams() -> (Producers, Streams) {
    let (ip, ic) = RingBuffer::new(RING);
    let (op, oc) = RingBuffer::new(RING);
    let (wp, wc) = RingBuffer::new(RING);
    (
        Producers { input: ip, output: op, wet: wp },
        Streams { input: ic, output: oc, wet: wc },
    )
}

pub struct Shared {
    pub sample_rate: AtomicF32,
    pub channels: AtomicU32,
    /// Host tempo, for showing synced times.
    pub tempo: AtomicF32,
    /// Output peaks since the editor last read them.
    pub output_peak: [AtomicF32; 2],
    pub streams: Mutex<Option<Streams>>,
    pub repaint: RepaintNotifier,
}

impl Shared {
    pub fn new(streams: Streams) -> Self {
        Self {
            sample_rate: AtomicF32::new(48_000.0),
            channels: AtomicU32::new(2),
            tempo: AtomicF32::new(120.0),
            output_peak: Default::default(),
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
