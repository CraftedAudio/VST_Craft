//! Long-term spectrum analysis for EQ Match, and the registry that lets instances see each other.
//!
//! Every plugin instance in the host process shares this module's statics, so an instance can use
//! another instance's averaged output spectrum as its matching reference ("reference another
//! track"), even while that instance's editor is closed.

use realfft::num_complex::Complex32;
use realfft::{RealFftPlanner, RealToComplex};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, Weak};

pub const MATCH_FFT: usize = 8192;
const HOP: usize = MATCH_FFT / 2;
/// Frames quieter than this (RMS, dBFS) don't count towards the average.
const SILENCE_DB: f32 = -70.0;

/// An averaged power spectrum.
#[derive(Clone, Default)]
pub struct Snapshot {
    /// Mean power per FFT bin (`MATCH_FFT / 2 + 1` values), or empty if nothing analyzed yet.
    pub power: Vec<f32>,
    /// Number of non-silent frames averaged.
    pub frames: u32,
    pub sample_rate: f32,
}

impl Snapshot {
    pub fn seconds(&self) -> f32 {
        if self.sample_rate > 0.0 {
            self.frames as f32 * HOP as f32 / self.sample_rate
        } else {
            0.0
        }
    }
}

/// Averages the power spectrum of a signal over time. Allocates only on construction.
pub struct LongTermAnalyzer {
    fft: Arc<dyn RealToComplex<f32>>,
    window: Vec<f32>,
    ring: Vec<f32>,
    pos: usize,
    since_frame: usize,
    input: Vec<f32>,
    output: Vec<Complex32>,
    scratch: Vec<Complex32>,
    sum: Vec<f64>,
    frames: u32,
    norm: f32,
}

impl Default for LongTermAnalyzer {
    fn default() -> Self {
        let fft = RealFftPlanner::<f32>::new().plan_fft_forward(MATCH_FFT);
        let window: Vec<f32> = (0..MATCH_FFT)
            .map(|i| 0.5 - 0.5 * (2.0 * std::f32::consts::PI * i as f32 / MATCH_FFT as f32).cos())
            .collect();
        let gain = 2.0 / window.iter().sum::<f32>();
        Self {
            input: fft.make_input_vec(),
            output: fft.make_output_vec(),
            scratch: fft.make_scratch_vec(),
            fft,
            window,
            ring: vec![0.0; MATCH_FFT],
            pos: 0,
            since_frame: 0,
            sum: vec![0.0; MATCH_FFT / 2 + 1],
            frames: 0,
            norm: gain * gain,
        }
    }
}

impl LongTermAnalyzer {
    pub fn reset(&mut self) {
        self.sum.iter_mut().for_each(|s| *s = 0.0);
        self.frames = 0;
        self.since_frame = 0;
    }

    /// Adds a sample. Returns `true` when a new frame was averaged in.
    #[inline]
    pub fn push(&mut self, x: f32) -> bool {
        self.ring[self.pos] = x;
        self.pos = (self.pos + 1) % MATCH_FFT;
        self.since_frame += 1;
        if self.since_frame < HOP {
            return false;
        }
        self.since_frame = 0;

        let mut energy = 0.0f32;
        for i in 0..MATCH_FFT {
            let s = self.ring[(self.pos + i) % MATCH_FFT];
            energy += s * s;
            self.input[i] = s * self.window[i];
        }
        let rms_db = 10.0 * (energy / MATCH_FFT as f32 + 1e-20).log10();
        if rms_db < SILENCE_DB {
            return false;
        }
        if self
            .fft
            .process_with_scratch(&mut self.input, &mut self.output, &mut self.scratch)
            .is_err()
        {
            return false;
        }
        for (s, c) in self.sum.iter_mut().zip(&self.output) {
            *s += (c.norm_sqr() * self.norm) as f64;
        }
        self.frames += 1;
        true
    }

    /// Copies the current average into `out` without allocating once `out` has been sized.
    pub fn publish(&self, out: &Mutex<Snapshot>, sample_rate: f32) {
        if let Ok(mut snap) = out.try_lock() {
            if snap.power.len() == self.sum.len() {
                let n = self.frames.max(1) as f64;
                for (p, s) in snap.power.iter_mut().zip(&self.sum) {
                    *p = (*s / n) as f32;
                }
                snap.frames = self.frames;
                snap.sample_rate = sample_rate;
            }
        }
    }
}

fn empty_snapshot() -> Mutex<Snapshot> {
    craft_dsp::sync::ready_mutex(Snapshot {
        power: vec![0.0; MATCH_FFT / 2 + 1],
        frames: 0,
        sample_rate: 0.0,
    })
}

/// Per-instance matching state shared between the audio thread and this instance's editor.
pub struct MatchShared {
    /// The EQ Match panel is open: analyze this instance's input and side chain.
    pub listening: AtomicBool,
    /// Which streams are currently being recorded.
    pub record_input: AtomicBool,
    pub record_reference: AtomicBool,
    /// Where a recorded reference comes from: false = side chain, true = plugin input.
    pub reference_from_input: AtomicBool,
    pub reset_input: AtomicBool,
    pub reset_reference: AtomicBool,
    pub input: Mutex<Snapshot>,
    pub reference: Mutex<Snapshot>,
}

impl Default for MatchShared {
    fn default() -> Self {
        Self {
            listening: AtomicBool::new(false),
            record_input: AtomicBool::new(true),
            record_reference: AtomicBool::new(true),
            reference_from_input: AtomicBool::new(false),
            reset_input: AtomicBool::new(false),
            reset_reference: AtomicBool::new(false),
            input: empty_snapshot(),
            reference: empty_snapshot(),
        }
    }
}

/// What other instances can see about this one.
pub struct InstanceInfo {
    pub id: u64,
    pub name: Mutex<String>,
    /// Averaged post-EQ output, analyzed while any EQ Match panel in the process is open.
    pub output: Mutex<Snapshot>,
}

static REGISTRY: Mutex<Vec<Weak<InstanceInfo>>> = Mutex::new(Vec::new());
static NEXT_ID: AtomicU64 = AtomicU64::new(1);
/// Number of open EQ Match panels across all instances.
static LISTENERS: AtomicUsize = AtomicUsize::new(0);
/// Bumped to make every instance restart its output average.
static EPOCH: AtomicU64 = AtomicU64::new(0);

pub fn register() -> Arc<InstanceInfo> {
    let id = NEXT_ID.fetch_add(1, Ordering::Relaxed);
    let info = Arc::new(InstanceInfo {
        id,
        name: Mutex::new(format!("Contour EQ #{id}")),
        output: empty_snapshot(),
    });
    if let Ok(mut r) = REGISTRY.lock() {
        r.retain(|w| w.strong_count() > 0);
        r.push(Arc::downgrade(&info));
    }
    info
}

/// All live instances other than `exclude`, as `(id, name)`.
pub fn others(exclude: u64) -> Vec<(u64, String)> {
    REGISTRY
        .lock()
        .map(|r| {
            r.iter()
                .filter_map(Weak::upgrade)
                .filter(|i| i.id != exclude)
                .map(|i| (i.id, i.name.lock().map(|n| n.clone()).unwrap_or_default()))
                .collect()
        })
        .unwrap_or_default()
}

pub fn instance_output(id: u64) -> Option<Snapshot> {
    let info = REGISTRY
        .lock()
        .ok()?
        .iter()
        .filter_map(Weak::upgrade)
        .find(|i| i.id == id)?;
    let snap = info.output.lock().ok()?.clone();
    Some(snap)
}

pub fn add_listener() {
    if LISTENERS.fetch_add(1, Ordering::SeqCst) == 0 {
        EPOCH.fetch_add(1, Ordering::SeqCst);
    }
}

pub fn remove_listener() {
    let _ = LISTENERS.try_update(Ordering::SeqCst, Ordering::SeqCst, |n| n.checked_sub(1));
}

pub fn restart_all_outputs() {
    EPOCH.fetch_add(1, Ordering::SeqCst);
}

pub fn anyone_listening() -> bool {
    LISTENERS.load(Ordering::Relaxed) > 0
}

pub fn epoch() -> u64 {
    EPOCH.load(Ordering::Relaxed)
}

/// The audio-thread side of matching for one instance.
#[derive(Default)]
pub struct MatchProcessor {
    input: LongTermAnalyzer,
    reference: LongTermAnalyzer,
    output: LongTermAnalyzer,
    epoch: u64,
}

impl MatchProcessor {
    /// `pre`, `post` and `sidechain` are mono sums of the block.
    pub fn process(
        &mut self,
        shared: &MatchShared,
        info: &InstanceInfo,
        pre: impl Iterator<Item = f32> + Clone,
        post: impl Iterator<Item = f32>,
        sidechain: Option<impl Iterator<Item = f32>>,
        sample_rate: f32,
    ) {
        if anyone_listening() {
            let e = epoch();
            if e != self.epoch {
                self.epoch = e;
                self.output.reset();
            }
            let mut new = false;
            for x in post {
                new |= self.output.push(x);
            }
            if new {
                self.output.publish(&info.output, sample_rate);
            }
        }

        if !shared.listening.load(Ordering::Relaxed) {
            return;
        }
        if shared.reset_input.swap(false, Ordering::Relaxed) {
            self.input.reset();
            self.input.publish(&shared.input, sample_rate);
        }
        if shared.reset_reference.swap(false, Ordering::Relaxed) {
            self.reference.reset();
            self.reference.publish(&shared.reference, sample_rate);
        }

        let from_input = shared.reference_from_input.load(Ordering::Relaxed);
        if shared.record_input.load(Ordering::Relaxed) {
            let mut new = false;
            for x in pre.clone() {
                new |= self.input.push(x);
            }
            if new {
                self.input.publish(&shared.input, sample_rate);
            }
        }
        if shared.record_reference.load(Ordering::Relaxed) {
            let mut new = false;
            if from_input {
                for x in pre {
                    new |= self.reference.push(x);
                }
            } else if let Some(sc) = sidechain {
                for x in sc {
                    new |= self.reference.push(x);
                }
            }
            if new {
                self.reference.publish(&shared.reference, sample_rate);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use craft_dsp::eqfit;
    use craft_dsp::filter::{design_band, BandDesign, BiquadState, Shape, Sos, MAX_SECTIONS};

    /// Deterministic white noise.
    fn noise(n: usize, seed: u32) -> Vec<f32> {
        let mut s = seed;
        (0..n)
            .map(|_| {
                s ^= s << 13;
                s ^= s >> 17;
                s ^= s << 5;
                (s as f32 / u32::MAX as f32 - 0.5) * 0.5
            })
            .collect()
    }

    fn analyze(x: &[f32], sr: f32) -> Vec<f32> {
        let mut a = LongTermAnalyzer::default();
        x.iter().for_each(|&s| {
            a.push(s);
        });
        let snap = empty_snapshot();
        a.publish(&snap, sr);
        let s = snap.lock().unwrap();
        eqfit::power_to_grid(&s.power, sr as f64, MATCH_FFT)
    }

    #[test]
    fn matching_recovers_the_inverse_of_a_coloration() {
        let sr = 48_000.0;
        let n = 48_000 * 20;
        // The input is noise with a +6 dB bump at 800 Hz; the reference is plain noise
        let coloration = BandDesign {
            shape: Shape::Bell,
            freq: 800.0,
            gain_db: 6.0,
            q: 1.0,
            slope_db: 12.0,
        };
        let mut sos = Sos::identity();
        design_band(&coloration, sr as f64, &mut sos);
        let mut state = [BiquadState::default(); MAX_SECTIONS];
        let input: Vec<f32> = noise(n, 1)
            .into_iter()
            .map(|x| sos.process(&mut state, x as f64) as f32)
            .collect();
        let reference = noise(n, 2);

        let target = eqfit::match_target(&analyze(&input, sr), &analyze(&reference, sr));
        let fits = eqfit::fit(&target, 6);
        let best = fits.last().expect("some bands");
        let correction = eqfit::sum_responses(best);

        // The correction should cancel the coloration around its center
        let k = (0..eqfit::GRID_POINTS)
            .min_by(|&a, &b| {
                (eqfit::grid_freq(a) - 800.0)
                    .abs()
                    .total_cmp(&(eqfit::grid_freq(b) - 800.0).abs())
            })
            .unwrap();
        assert!(
            (correction[k] + 6.0).abs() < 1.5,
            "correction at 800 Hz: {} dB",
            correction[k]
        );
        // And stay small far away from it
        let far = (0..eqfit::GRID_POINTS)
            .find(|&i| eqfit::grid_freq(i) > 10_000.0)
            .unwrap();
        assert!(correction[far].abs() < 1.5, "at 10 kHz: {}", correction[far]);
    }

    #[test]
    fn averages_a_sine_and_skips_silence() {
        let mut a = LongTermAnalyzer::default();
        for _ in 0..MATCH_FFT * 2 {
            a.push(0.0);
        }
        assert_eq!(a.frames, 0, "silence must not count");

        let sr = 48_000.0;
        for i in 0..MATCH_FFT * 4 {
            a.push((2.0 * std::f32::consts::PI * 1000.0 * i as f32 / sr).sin() * 0.5);
        }
        assert!(a.frames > 0);
        let snap = empty_snapshot();
        a.publish(&snap, sr);
        let s = snap.lock().unwrap();
        let peak_bin = s
            .power
            .iter()
            .enumerate()
            .max_by(|x, y| x.1.total_cmp(y.1))
            .unwrap()
            .0;
        let peak_hz = peak_bin as f32 * sr / MATCH_FFT as f32;
        assert!((peak_hz - 1000.0).abs() < 10.0, "{peak_hz}");
    }
}
