//! State shared between the audio thread and the editor.
//!
//! Meters are atomics (peak values are "highest since the editor last read them"); live curves
//! and module meters sit behind mutexes the audio thread only ever `try_lock`s; audio streams
//! for the analyzers go through lock-free ring buffers.

use crate::params::ModuleKind;
use atomic_float::AtomicF32;
use craft_dsp::sync::ready_mutex;
use nice_plug_egui::RepaintNotifier;
use nucleon_dsp::spectral::DISPLAY_POINTS;
use rtrb::{Consumer, Producer, RingBuffer};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, AtomicU8, Ordering};
use std::sync::Mutex;

/// Values recorded for the scrolling traces, about 200 times a second.
pub const TRACE_VALUES: usize = 28;
pub mod trace {
    /// Dynamics gain change, lane * 4 + band.
    pub const DYNAMICS: usize = 0;
    /// Microdynamics gain, lane * 4 + band.
    pub const MICRO: usize = 8;
    pub const MAX_GR_L: usize = 16;
    pub const MAX_GR_R: usize = 17;
    pub const MAX_BOOST: usize = 18;
    pub const RESONANCE: usize = 19;
    pub const RETRO_COMP: usize = 20;
    pub const RETRO_LIM: usize = 21;
    pub const RESTORE: usize = 22;
    /// Input and output peak (dBFS) of the chain.
    pub const IN_PEAK: usize = 23;
    pub const OUT_PEAK: usize = 24;
    pub const BASS_SUSTAIN: usize = 25;
    pub const BASS_PEAK: usize = 26;
}
pub type TraceFrame = [f32; TRACE_VALUES];
pub const TRACE_RATE: f32 = 200.0;

/// Live module meters that don't fit in a trace.
#[derive(Debug, Clone, Copy)]
pub struct ModuleMeters {
    pub dyneq: [[nucleon_dsp::dyneq::NodeMeter; 6]; 2],
    pub dynamics: [[nucleon_dsp::dynamics::BandMeter; 4]; 2],
    pub retro_comp: [nucleon_dsp::retro::CompMeter; 2],
    pub retro_lim_input: f32,
    pub bass: nucleon_dsp::bass::BassMeter,
    pub max_reduction: [f32; 2],
    pub dc_offset: [f32; 2],
    pub bits_now: [u32; 2],
    pub low_contrast: [[(f32, f32); 16]; 2],
}

impl Default for ModuleMeters {
    fn default() -> Self {
        Self {
            dyneq: Default::default(),
            dynamics: Default::default(),
            retro_comp: Default::default(),
            retro_lim_input: -150.0,
            bass: Default::default(),
            max_reduction: [0.0; 2],
            dc_offset: [0.0; 2],
            bits_now: [0; 2],
            low_contrast: [[(0.0, 0.0); 16]; 2],
        }
    }
}

/// Curves of the adaptive modules on the display points.
#[derive(Debug, Clone, Copy)]
pub struct Curves {
    pub clarity: [[f32; DISPLAY_POINTS]; 2],
    pub resonance: [[f32; DISPLAY_POINTS]; 2],
    pub tonal: [[f32; DISPLAY_POINTS]; 2],
    pub tonal_spectrum: [[f32; DISPLAY_POINTS]; 2],
    pub rebalance_focus: [f32; DISPLAY_POINTS],
    pub rebalance_rest: [f32; DISPLAY_POINTS],
}

impl Default for Curves {
    fn default() -> Self {
        Self {
            clarity: [[0.0; DISPLAY_POINTS]; 2],
            resonance: [[0.0; DISPLAY_POINTS]; 2],
            tonal: [[0.0; DISPLAY_POINTS]; 2],
            tonal_spectrum: [[-100.0; DISPLAY_POINTS]; 2],
            rebalance_focus: [-120.0; DISPLAY_POINTS],
            rebalance_rest: [-120.0; DISPLAY_POINTS],
        }
    }
}

/// Match EQ curves from the editor to the audio thread.
#[derive(Debug, Clone, Default)]
pub struct MatchCurves {
    pub version: u32,
    pub curves: [Vec<f32>; 2],
}

/// A finished Match EQ snapshot from the audio thread.
#[derive(Debug, Clone)]
pub struct MatchSnapshot {
    pub ready: Option<nucleon_dsp::matcheq::Snapshot>,
    pub power: [Vec<f32>; 2],
}

/// Level meter values of one side (input or output).
#[derive(Default)]
pub struct IoMeter {
    pub peak: [AtomicF32; 2],
    pub true_peak: [AtomicF32; 2],
    /// Mean square for the RMS readout, per channel.
    pub mean_square: [AtomicF32; 2],
    pub momentary: AtomicF32,
    pub short_term: AtomicF32,
    pub integrated: AtomicF32,
    pub range: AtomicF32,
    /// Mid and side peaks (for the mid/side meter source).
    pub mid_side: [AtomicF32; 2],
    pub clipped: AtomicBool,
}


/// Audio streams for the editor's analyzers.
pub struct Producers {
    /// Chain input, stereo.
    pub input: Producer<[f32; 2]>,
    /// Final output, stereo.
    pub output: Producer<[f32; 2]>,
    /// Module-specific signal (the Bass Shaper's low band, Peak Restore's input and gain).
    pub scope: Producer<[f32; 2]>,
    pub traces: Producer<TraceFrame>,
    /// Navigator capture: the chain input while the navigator listens.
    pub capture: Producer<[f32; 2]>,
    /// Harmonics added by the Harmonics module.
    pub harmonics: Producer<f32>,
}

pub struct Streams {
    pub input: Consumer<[f32; 2]>,
    pub output: Consumer<[f32; 2]>,
    pub scope: Consumer<[f32; 2]>,
    pub traces: Consumer<TraceFrame>,
    pub capture: Consumer<[f32; 2]>,
    pub harmonics: Consumer<f32>,
}

pub fn streams() -> (Producers, Streams) {
    let (pi, ci) = RingBuffer::new(1 << 15);
    let (po, co) = RingBuffer::new(1 << 15);
    let (ps, cs) = RingBuffer::new(1 << 14);
    let (pt, ct) = RingBuffer::new(2048);
    let (pc, cc) = RingBuffer::new(1 << 17);
    let (ph, ch) = RingBuffer::new(1 << 14);
    (
        Producers { input: pi, output: po, scope: ps, traces: pt, capture: pc, harmonics: ph },
        Streams { input: ci, output: co, scope: cs, traces: ct, capture: cc, harmonics: ch },
    )
}

/// A transient audition request from the editor (EQ band solo or spectrum alt-solo).
#[derive(Default)]
pub struct Audition {
    /// Packed (freq bits, q bits); 0 = none.
    packed: AtomicU64,
}

impl Audition {
    pub fn set(&self, v: Option<(f32, f32)>) {
        let p = v.map_or(0, |(f, q)| ((f.to_bits() as u64) << 32) | q.to_bits() as u64);
        self.packed.store(p, Ordering::Relaxed);
    }

    pub fn get(&self) -> Option<(f32, f32)> {
        let p = self.packed.load(Ordering::Relaxed);
        (p != 0).then(|| (f32::from_bits((p >> 32) as u32), f32::from_bits(p as u32)))
    }
}

pub struct Shared {
    pub sample_rate: AtomicF32,
    pub latency: AtomicU32,
    pub repaint: RepaintNotifier,
    pub input: IoMeter,
    pub output: IoMeter,
    /// Gain the gain match currently applies, dB.
    pub gain_match_db: AtomicF32,
    /// Difference meters of the chain tiles: output minus input level per module (dB).
    pub difference: [AtomicF32; 22],
    pub meters: Mutex<ModuleMeters>,
    pub curves: Mutex<Curves>,
    pub match_curves: Mutex<MatchCurves>,
    pub match_version: AtomicU32,
    pub match_capture: AtomicU8,
    pub match_snapshot: Mutex<MatchSnapshot>,
    pub match_frames: AtomicU32,
    /// EQ 1, EQ 2 and Dynamic EQ auditions.
    pub audition: [Audition; 3],
    /// Maximizer "learn input gain": loudness measured at the maximizer input while set.
    pub learn_max: AtomicBool,
    pub learn_max_lufs: AtomicF32,
    pub learn_max_seconds: AtomicF32,
    /// Peak Restore "learn threshold": highest input peak (dBFS) since the flag was set.
    pub learn_restore: AtomicBool,
    pub restore_peak: AtomicF32,
    pub navigator_capture: AtomicBool,
    pub bits_held: [AtomicU32; 2],
    pub reset_bits: AtomicBool,
    pub reset_loudness: AtomicBool,
    pub reference: crate::reference::Player,
    /// Integrated loudness at the maximizer input (for the navigator's loudness display).
    pub chain_lufs: AtomicF32,
    pub streams: Mutex<Option<Streams>>,
    /// The module whose live data the editor shows (by kind index).
    pub focused: AtomicU8,
}

impl Shared {
    pub fn new(streams: Streams) -> Self {
        Self {
            sample_rate: AtomicF32::new(48_000.0),
            latency: AtomicU32::new(0),
            repaint: RepaintNotifier::new(),
            input: IoMeter::default(),
            output: IoMeter::default(),
            gain_match_db: AtomicF32::new(0.0),
            difference: Default::default(),
            meters: ready_mutex(ModuleMeters::default()),
            curves: ready_mutex(Curves::default()),
            match_curves: ready_mutex(MatchCurves::default()),
            match_version: AtomicU32::new(0),
            match_capture: AtomicU8::new(0),
            match_snapshot: ready_mutex(MatchSnapshot {
                ready: None,
                power: [vec![0.0; nucleon_dsp::matcheq::ANALYSIS_SIZE / 2 + 1], vec![0.0; nucleon_dsp::matcheq::ANALYSIS_SIZE / 2 + 1]],
            }),
            match_frames: AtomicU32::new(0),
            audition: Default::default(),
            learn_max: AtomicBool::new(false),
            learn_max_lufs: AtomicF32::new(-150.0),
            learn_max_seconds: AtomicF32::new(0.0),
            learn_restore: AtomicBool::new(false),
            restore_peak: AtomicF32::new(-150.0),
            navigator_capture: AtomicBool::new(false),
            bits_held: Default::default(),
            reset_bits: AtomicBool::new(false),
            reset_loudness: AtomicBool::new(false),
            reference: crate::reference::Player::default(),
            chain_lufs: AtomicF32::new(-150.0),
            streams: Mutex::new(Some(streams)),
            focused: AtomicU8::new(0),
        }
    }

    pub fn audition_for(&self, kind: ModuleKind) -> Option<(f32, f32)> {
        match kind {
            ModuleKind::Equalizer1 => self.audition[0].get(),
            ModuleKind::Equalizer2 => self.audition[1].get(),
            ModuleKind::DynamicEq => self.audition[2].get(),
            _ => None,
        }
    }
}

/// `fetch_max` for an atomic float holding a non-negative peak.
#[inline]
pub fn store_max(a: &AtomicF32, v: f32) {
    let mut cur = a.load(Ordering::Relaxed);
    while v > cur {
        match a.compare_exchange_weak(cur, v, Ordering::Relaxed, Ordering::Relaxed) {
            Ok(_) => break,
            Err(c) => cur = c,
        }
    }
}


impl Shared {
    /// Computes the Match EQ curves from the session's snapshots and the current settings and
    /// hands them to the audio thread (when they changed). Allocates: editor or activate only.
    pub fn publish_match_curves(&self, params: &crate::params::ExosphereParams) {
        let Ok(session) = params.session.read() else { return };
        let curves: [Vec<f32>; 2] = std::array::from_fn(|lane| {
            let reference = &session.match_reference[lane.min(1)];
            let apply = &session.match_apply[lane.min(1)];
            // Lane B falls back to lane A's snapshots when it has none of its own
            let (r, a) = if reference.is_empty() || apply.is_empty() { (&session.match_reference[0], &session.match_apply[0]) } else { (reference, apply) };
            nucleon_dsp::matcheq::matched_curve(r, a, &params.match_eq.lane(lane))
        });
        drop(session);
        if let Ok(mut m) = self.match_curves.lock() {
            if m.curves != curves {
                m.curves = curves;
                m.version = m.version.wrapping_add(1);
                self.match_version.store(m.version, Ordering::Relaxed);
            }
        }
    }
}
