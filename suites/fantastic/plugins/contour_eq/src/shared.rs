//! State shared between the audio thread and the editor.

use crate::matching::{self, InstanceInfo, MatchShared};
use crate::params::NUM_BANDS;
use crate::spectral::SPECTRAL_BANDS;
use atomic_float::AtomicF32;
use nice_plug_egui::RepaintNotifier;
use rtrb::{Consumer, Producer, RingBuffer};
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicU32, Ordering};
use std::sync::{Arc, Mutex};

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
    pub num_channels: AtomicU32,
    /// Current dynamic gain offset per band in dB, for drawing the moving curve.
    pub dyn_gain_db: [AtomicF32; NUM_BANDS],
    /// How hard each band's saturation is working, in dB (added energy over band energy).
    pub sat_db: [AtomicF32; NUM_BANDS],
    /// Detector level per band in dB, shown in the threshold slider.
    pub detector_db: [AtomicF32; NUM_BANDS],
    /// Band being auditioned through the solo button, or -1.
    pub solo_band: AtomicI32,
    /// Output peak per channel since the editor last read it.
    pub meter_peak: [AtomicF32; 2],
    /// The auto gain compensation currently applied, in dB.
    pub auto_gain_db: AtomicF32,
    /// Analyzer streams, taken by the editor while it is open.
    pub spectrum: Mutex<Option<SpectrumStreams>>,
    pub repaint: RepaintNotifier,
    /// EQ Match analysis for this instance.
    pub matching: MatchShared,
    /// This instance's entry in the process-wide instance registry.
    pub instance: Arc<InstanceInfo>,
    /// Live per-band spectral gain reduction in dB (<= 0.0), for the display curve.
    pub spectral_gr_db: [AtomicF32; SPECTRAL_BANDS],
    /// Peak spectral gain reduction in dB (<= 0.0) across all bands.
    pub spectral_peak_gr_db: AtomicF32,
    /// Current reported spectral latency in samples (0 or `LP_LATENCY`).
    pub spectral_latency: AtomicU32,
    /// Whether an external side chain bus is currently connected/available.
    pub spectral_sc_present: AtomicBool,
}

impl Shared {
    pub fn new(streams: SpectrumStreams) -> Self {
        Self {
            sample_rate: AtomicF32::new(48_000.0),
            num_channels: AtomicU32::new(2),
            dyn_gain_db: std::array::from_fn(|_| AtomicF32::new(0.0)),
            detector_db: std::array::from_fn(|_| AtomicF32::new(-120.0)),
            sat_db: std::array::from_fn(|_| AtomicF32::new(-120.0)),
            solo_band: AtomicI32::new(-1),
            meter_peak: std::array::from_fn(|_| AtomicF32::new(0.0)),
            auto_gain_db: AtomicF32::new(0.0),
            spectrum: Mutex::new(Some(streams)),
            repaint: RepaintNotifier::new(),
            matching: MatchShared::default(),
            instance: matching::register(),
            spectral_gr_db: std::array::from_fn(|_| AtomicF32::new(0.0)),
            spectral_peak_gr_db: AtomicF32::new(0.0),
            spectral_latency: AtomicU32::new(0),
            spectral_sc_present: AtomicBool::new(false),
        }
    }

    pub fn sample_rate(&self) -> f64 {
        self.sample_rate.load(Ordering::Relaxed) as f64
    }

    pub fn is_stereo(&self) -> bool {
        self.num_channels.load(Ordering::Relaxed) >= 2
    }
}
