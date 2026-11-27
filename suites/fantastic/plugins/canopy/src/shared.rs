//! State shared between the audio thread and the editor.

use atomic_float::AtomicF32;
use craft_dsp::loudness::LoudnessAnalyzer;
use nice_plug_egui::RepaintNotifier;
use rtrb::Consumer;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::Mutex;

/// One column of the scrolling level display.
#[derive(Debug, Clone, Copy)]
pub struct LevelFrame {
    pub input_db: f32,
    pub output_db: f32,
    /// Gain change in dB (<= 0).
    pub gain_db: f32,
    /// Short-term loudness in LUFS.
    pub loudness: f32,
}

impl LevelFrame {
    pub const EMPTY: Self = Self {
        input_db: -150.0,
        output_db: -150.0,
        gain_db: 0.0,
        loudness: -150.0,
    };
}

/// Published loudness measurements, in LUFS (range in LU).
#[derive(Default)]
pub struct Loudness {
    pub momentary: AtomicF32,
    pub short_term: AtomicF32,
    pub integrated: AtomicF32,
    pub range: AtomicF32,
    pub max_momentary: AtomicF32,
    pub max_short_term: AtomicF32,
}

pub struct Shared {
    pub sample_rate: AtomicF32,
    pub channels: AtomicU32,
    pub latency: AtomicU32,
    pub input_peak: [AtomicF32; 2],
    /// Sample or true peak, depending on true peak metering.
    pub output_peak: [AtomicF32; 2],
    /// Lowest gain change (dB) since the editor last read it.
    pub gain_change: AtomicF32,
    pub loudness: Loudness,
    pub true_peak_metering: AtomicBool,
    pub reset_loudness: AtomicBool,
    pub pause_loudness: AtomicBool,
    pub auto_reset: AtomicBool,
    /// Set by the audio thread when the loudness was reset, so the editor clears its readouts.
    pub reset_meters: AtomicBool,
    pub levels: Mutex<Option<Consumer<LevelFrame>>>,
    pub repaint: RepaintNotifier,
}

impl Shared {
    pub fn new(levels: Consumer<LevelFrame>) -> Self {
        let loudness = Loudness::default();
        for a in [
            &loudness.momentary,
            &loudness.short_term,
            &loudness.integrated,
            &loudness.max_momentary,
            &loudness.max_short_term,
        ] {
            a.store(-150.0, Ordering::Relaxed);
        }
        Self {
            sample_rate: AtomicF32::new(48_000.0),
            channels: AtomicU32::new(2),
            latency: AtomicU32::new(0),
            input_peak: Default::default(),
            output_peak: Default::default(),
            gain_change: AtomicF32::new(0.0),
            loudness,
            true_peak_metering: AtomicBool::new(true),
            reset_loudness: AtomicBool::new(false),
            pause_loudness: AtomicBool::new(false),
            auto_reset: AtomicBool::new(false),
            reset_meters: AtomicBool::new(false),
            levels: Mutex::new(Some(levels)),
            repaint: RepaintNotifier::new(),
        }
    }

    pub fn is_stereo(&self) -> bool {
        self.channels.load(Ordering::Relaxed) >= 2
    }

    pub fn publish_loudness(&self, a: &LoudnessAnalyzer) {
        let l = &self.loudness;
        l.momentary.store(a.momentary, Ordering::Relaxed);
        l.short_term.store(a.short_term, Ordering::Relaxed);
        l.integrated.store(a.integrated, Ordering::Relaxed);
        l.range.store(a.range, Ordering::Relaxed);
        l.max_momentary.store(a.max_momentary, Ordering::Relaxed);
        l.max_short_term.store(a.max_short_term, Ordering::Relaxed);
    }
}
