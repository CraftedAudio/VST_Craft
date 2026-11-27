//! Pieces shared by the Classics series: the In/GR/Out VU meter and the analog (mains)
//! switch.

use crate::controls::{vu_position, Needle};
use atomic_float::AtomicF32;
use nice_plug::prelude::*;
use std::sync::atomic::Ordering;

/// What the VU meter shows.
#[derive(Enum, Debug, Clone, Copy, PartialEq)]
pub enum MeterMode {
    #[name = "In"]
    Input,
    #[name = "GR"]
    GainReduction,
    #[name = "Out"]
    Output,
}

/// The modeled power supply (hum and noise).
#[derive(Enum, Debug, Clone, Copy, PartialEq)]
pub enum Mains {
    #[name = "50Hz"]
    Hz50,
    #[name = "60Hz"]
    Hz60,
    Off,
}

/// Levels the audio thread reports to the meter: the loudest block since the editor last
/// looked. Input and output are mean squares, gain reduction in dB.
#[derive(Default)]
pub struct MeterLevels {
    pub input_ms: AtomicF32,
    pub output_ms: AtomicF32,
    pub gain_reduction: AtomicF32,
}

impl MeterLevels {
    /// Audio thread: report one block.
    pub fn report(&self, input_ms: f32, output_ms: f32, gain_reduction: f32) {
        self.input_ms.fetch_max(input_ms, Ordering::Relaxed);
        self.output_ms.fetch_max(output_ms, Ordering::Relaxed);
        self.gain_reduction.fetch_max(gain_reduction, Ordering::Relaxed);
    }
}

/// The VU needle of a classic unit: 0 VU is `reference_dbfs` (RMS); in GR mode the needle
/// rests at 0 and falls with the gain reduction.
pub struct VuState {
    needle: Needle,
    reference_dbfs: f32,
    levels: [f32; 3],
}

impl VuState {
    pub fn new(reference_dbfs: f32) -> Self {
        Self { needle: Needle::vu(), reference_dbfs, levels: [-150.0, 0.0, -150.0] }
    }

    /// Reads the latest levels and moves the needle. Returns whether it is still moving.
    pub fn update(&mut self, mode: MeterMode, levels: &MeterLevels, dt: f32) -> bool {
        let to_db = |ms: f32| 10.0 * (ms + 1e-12).log10();
        // Held between editor frames so short blocks aren't missed, falling back smoothly
        let fresh = [to_db(levels.input_ms.swap(0.0, Ordering::Relaxed)), levels.gain_reduction.swap(0.0, Ordering::Relaxed), to_db(levels.output_ms.swap(0.0, Ordering::Relaxed))];
        for (l, f) in self.levels.iter_mut().zip(fresh) {
            *l = f.max(*l - 30.0 * dt);
        }
        let target = match mode {
            MeterMode::Input => vu_position(self.levels[0] - self.reference_dbfs),
            MeterMode::GainReduction => vu_position(-self.levels[1].max(0.0)),
            MeterMode::Output => vu_position(self.levels[2] - self.reference_dbfs),
        };
        let before = self.needle.position();
        let now = self.needle.update(target, dt);
        (now - before).abs() > 1e-4 || (now - target).abs() > 1e-3
    }

    pub fn position(&self) -> f32 {
        self.needle.position()
    }

    /// Changes the level shown as 0 VU (a meter calibration screw).
    pub fn set_reference(&mut self, reference_dbfs: f32) {
        self.reference_dbfs = reference_dbfs;
    }
}
