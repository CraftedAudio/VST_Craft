//! State shared between the audio thread and the editor.

use crate::params::NUM_BANDS;
use atomic_float::AtomicF32;
use nice_plug_egui::RepaintNotifier;
use rtrb::{Consumer, Producer, RingBuffer};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::Mutex;

const SPECTRUM_RING: usize = 1 << 15;

/// The editor side of the analyzer sample streams.
pub struct SpectrumStreams {
    pub pre: Consumer<f32>,
    pub post: Consumer<f32>,
    pub sidechain: Consumer<f32>,
}

/// The audio side of the analyzer sample streams.
pub struct SpectrumProducers {
    pub pre: Producer<f32>,
    pub post: Producer<f32>,
    pub sidechain: Producer<f32>,
}

pub fn spectrum_streams() -> (SpectrumProducers, SpectrumStreams) {
    let (pre_p, pre_c) = RingBuffer::new(SPECTRUM_RING);
    let (post_p, post_c) = RingBuffer::new(SPECTRUM_RING);
    let (sc_p, sc_c) = RingBuffer::new(SPECTRUM_RING);
    (
        SpectrumProducers {
            pre: pre_p,
            post: post_p,
            sidechain: sc_p,
        },
        SpectrumStreams {
            pre: pre_c,
            post: post_c,
            sidechain: sc_c,
        },
    )
}

pub struct Shared {
    pub sample_rate: AtomicF32,
    pub channels: AtomicU32,
    pub latency: AtomicU32,
    /// Current dynamic gain per band in dB (largest change since the editor last read it).
    pub band_gain_db: [AtomicF32; NUM_BANDS],
    /// Detector level per band in dB, for the threshold knob's side chain ring.
    pub band_detector_db: [AtomicF32; NUM_BANDS],
    /// Output peak per channel since the editor last read it.
    pub output_peak: [AtomicF32; 2],
    pub spectrum: Mutex<Option<SpectrumStreams>>,
    pub repaint: RepaintNotifier,
}

impl Shared {
    pub fn new(streams: SpectrumStreams) -> Self {
        Self {
            sample_rate: AtomicF32::new(48_000.0),
            channels: AtomicU32::new(2),
            latency: AtomicU32::new(0),
            band_gain_db: std::array::from_fn(|_| AtomicF32::new(0.0)),
            band_detector_db: std::array::from_fn(|_| AtomicF32::new(-150.0)),
            output_peak: Default::default(),
            spectrum: Mutex::new(Some(streams)),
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
