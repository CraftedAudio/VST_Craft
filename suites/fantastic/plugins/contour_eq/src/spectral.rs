//! Dual-backend spectral ducking / carving engine:
//! - Zero Latency: 48-band ERB-spaced bank of state variable bell filters
//!   (`craft_dsp::filter::SvfBell`) with state variable band-pass detectors.
//! - Linear Phase: Windowed Overlap-Add linear-convolution FIR via `realfft`.
//!
//! Sources: the ERB-rate scale is from B. R. Glasberg and B. C. J. Moore, "Derivation of
//! auditory filter shapes from notched-noise data", Hearing Research 47 (1990); the filters
//! follow the paper cited in `craft_dsp::filter::svf`.

use crate::params::{ms_weights, SpectralMode, SpectralStereo, WeightPlacement, NUM_BANDS};
use craft_dsp::dsp::{time_coef, DelayLine};
use craft_dsp::filter::{design_band, BandDesign, Sos, Svf, SvfBell};
use realfft::num_complex::Complex32;
use realfft::{ComplexToReal, RealFftPlanner, RealToComplex};
use std::f32::consts::PI;
use std::sync::Arc;

/// Number of ERB-spaced bands in the Zero Latency bank and UI reduction curve.
pub const SPECTRAL_BANDS: usize = 48;
/// Maximum spectral attenuation in dB.
pub const MAX_CUT_DB: f32 = 24.0;

/// Linear Phase FFT size (must be `>= LP_WIN + LP_FIR_LEN - 1` for linear convolution).
pub const LP_FFT: usize = 2048;
pub const LP_WIN: usize = 1024;
pub const LP_HOP: usize = 512;
pub const LP_FIR_LEN: usize = 1025;
const LP_BINS: usize = LP_FFT / 2 + 1;
/// Exact sample latency of the Linear Phase engine:
/// `(LP_WIN - LP_HOP) + LP_HOP + (LP_FIR_LEN - 1) / 2 = 512 + 512 + 512 = 1536`.
pub const LP_LATENCY: usize = LP_HOP + LP_WIN / 2 + (LP_FIR_LEN - 1) / 2;

const MIN_BAND_HZ: f64 = 30.0;
const MAX_BAND_HZ: f64 = 18_000.0;
const DET_Q: f32 = 4.0;
const SILENCE_FLOOR_DB: f32 = -120.0;

/// Converts Hz to Glasberg-Moore ERB-rate scale.
#[inline]
fn hz_to_erb(f: f64) -> f64 {
    21.4 * (0.00437 * f + 1.0).log10()
}

/// Converts Glasberg-Moore ERB-rate scale to Hz.
#[inline]
fn erb_to_hz(e: f64) -> f64 {
    (10f64.powf(e / 21.4) - 1.0) / 0.00437
}

/// Returns 48 ERB-spaced center frequencies from 30 Hz to 18 kHz.
pub fn band_freqs() -> [f64; SPECTRAL_BANDS] {
    let e0 = hz_to_erb(MIN_BAND_HZ);
    let e1 = hz_to_erb(MAX_BAND_HZ);
    std::array::from_fn(|i| {
        let t = i as f64 / (SPECTRAL_BANDS - 1) as f64;
        erb_to_hz(e0 + t * (e1 - e0))
    })
}

/// One active band of the Spectral detector sensitivity weighting EQ.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct WeightBandSpec {
    pub design: BandDesign,
    pub placement: WeightPlacement,
}

/// Plain snapshot of smoothed spectral controls for a processing block.
#[derive(Debug, Clone, Copy)]
pub struct SpectralSettings {
    pub enabled: bool,
    pub mode: SpectralMode,
    pub stereo_mode: SpectralStereo,
    /// Depth, 0..=100.
    pub depth: f32,
    /// Sharpness, 0..=100 (0 = broad, 100 = surgical local contrast).
    pub sharpness: f32,
    /// Threshold in dBFS (-60..=0).
    pub threshold_db: f32,
    /// Attack in seconds.
    pub attack_s: f64,
    /// Release in seconds.
    pub release_s: f64,
    /// Low-cut range bound in Hz.
    pub low_cut: f32,
    /// High-cut range bound in Hz.
    pub high_cut: f32,
    /// Stereo/M-S balance (-100..=100).
    pub balance: f32,
    /// Stereo link (0..=100).
    pub stereo_link: f32,
    /// Audition only the removed frequencies.
    pub delta: bool,
    /// Per-band detector sensitivity weighting EQ (0 bytes / 0 CPU when all `None`).
    pub weight_bands: [Option<WeightBandSpec>; NUM_BANDS],
}

impl Default for SpectralSettings {
    fn default() -> Self {
        Self {
            enabled: false,
            mode: SpectralMode::ZeroLatency,
            stereo_mode: SpectralStereo::MidSide,
            depth: 40.0,
            sharpness: 35.0,
            threshold_db: -24.0,
            attack_s: 0.008,
            release_s: 0.120,
            low_cut: 20.0,
            high_cut: 20_000.0,
            balance: 0.0,
            stereo_link: 100.0,
            delta: false,
            weight_bands: [None; NUM_BANDS],
        }
    }
}

/// Smooth 2nd-order Butterworth-like range weighting between `low_cut` and `high_cut`.
#[inline]
fn range_weight(freq: f32, low_cut: f32, high_cut: f32) -> f32 {
    if freq <= 0.0 {
        return 0.0;
    }
    let lo = if low_cut <= 20.5 {
        1.0
    } else {
        let r = low_cut / freq;
        let r2 = r * r;
        1.0 / (1.0 + r2 * r2)
    };
    let hi = if high_cut >= 19_950.0 {
        1.0
    } else {
        let r = freq / high_cut.max(20.0);
        let r2 = r * r;
        1.0 / (1.0 + r2 * r2)
    };
    lo * hi
}

/// Per-channel multiplier for a Weighting EQ band depending on `WeightPlacement` and `SpectralStereo`.
#[inline]
fn weight_channel_gains(placement: WeightPlacement, stereo_mode: SpectralStereo, stereo: bool) -> [f32; 2] {
    if !stereo {
        return match placement {
            WeightPlacement::Stereo | WeightPlacement::Mid => [1.0, 0.0],
            _ => [0.0, 0.0],
        };
    }
    match (stereo_mode, placement) {
        (_, WeightPlacement::Stereo) => [1.0, 1.0],
        (SpectralStereo::MidSide, WeightPlacement::Mid) => [1.0, 0.0],
        (SpectralStereo::MidSide, WeightPlacement::Side) => [0.0, 1.0],
        (SpectralStereo::MidSide, WeightPlacement::Left | WeightPlacement::Right) => [0.5, 0.5],
        (SpectralStereo::LeftRight, WeightPlacement::Left) => [1.0, 0.0],
        (SpectralStereo::LeftRight, WeightPlacement::Right) => [0.0, 1.0],
        (SpectralStereo::LeftRight, WeightPlacement::Mid | WeightPlacement::Side) => [0.5, 0.5],
    }
}

/// Computes target attenuation in dB (<= 0.0) for one band or bin.
#[inline]
fn target_cut_db(
    level_db: f32,
    broad_db: f32,
    local_avg_db: f32,
    threshold_db: f32,
    depth_norm: f32,
    sharpness_norm: f32,
    weight: f32,
    weight_db: f32,
) -> f32 {
    if depth_norm <= 0.0 || weight <= 1e-4 || weight_db <= -54.0 {
        return 0.0;
    }
    let (eff_thresh, contrast_scale, cut_gate) = if weight_db.abs() < 1e-4 {
        (threshold_db, 1.0, 1.0)
    } else {
        let gate = if weight_db < -24.0 {
            ((weight_db + 54.0) / 30.0).clamp(0.0, 1.0)
        } else {
            1.0
        };
        (
            threshold_db - weight_db,
            10f32.powf((weight_db / 40.0).clamp(-1.5, 0.75)),
            gate,
        )
    };
    let excess = (level_db - eff_thresh).max(0.0);
    let broad_excess = (broad_db - eff_thresh).max(0.0);
    let contrast = (level_db - local_avg_db).max(0.0) * contrast_scale;
    let peak_gate = ((level_db - (eff_thresh - 12.0)) / 12.0).clamp(0.0, 1.0);
    let drive = (broad_excess * (1.0 - sharpness_norm)
        + (0.2 * excess + 1.6 * contrast * peak_gate) * sharpness_norm)
        * cut_gate;
    if drive <= 0.0 {
        return 0.0;
    }
    let raw = drive * depth_norm * 0.75 * weight;
    -MAX_CUT_DB * (raw / MAX_CUT_DB).tanh()
}

/// Applies attack/release ballistics to a negative-dB gain reduction value.
#[inline]
fn step_ballistics(current: &mut f32, target: f32, attack_coef: f32, release_coef: f32) {
    // More negative means deeper cut (attack); less negative means release.
    let coef = if target < *current {
        attack_coef
    } else {
        release_coef
    };
    *current += (target - *current) * coef;
    if *current > -1e-4 && target == 0.0 {
        *current = 0.0;
    }
}

/// Resolves per-channel weights from `balance` (-100..=100).
#[inline]
fn channel_weights(balance: f32, stereo: bool) -> [f32; 2] {
    if !stereo {
        return [1.0, 0.0];
    }
    let (a, b) = ms_weights(balance as f64);
    [a as f32, b as f32]
}

// ============================================================================
// Backend 1: Zero Latency (48-band ERB state variable filter bank)
// ============================================================================

const ZL_BLOCK: usize = 32;

pub struct ZeroLatencyEngine {
    sample_rate: f64,
    freqs_f32: [f32; SPECTRAL_BANDS],
    det: [[Svf; SPECTRAL_BANDS]; 2],
    bells: [[SvfBell; SPECTRAL_BANDS]; 2],
    bell_active: [[bool; SPECTRAL_BANDS]; 2],
    env_sq: [[f32; SPECTRAL_BANDS]; 2],
    level_db: [[f32; SPECTRAL_BANDS]; 2],
    gr_db: [[f32; SPECTRAL_BANDS]; 2],
    applied_db: [[f32; SPECTRAL_BANDS]; 2],
    dry_scratch: [[f32; ZL_BLOCK]; 2],
    main_buf: [[f32; ZL_BLOCK]; 2],
    trig_buf: [[f32; ZL_BLOCK]; 2],
    block_pos: usize,
    display_gr: [f32; SPECTRAL_BANDS],
    weight_key: Option<([Option<WeightBandSpec>; NUM_BANDS], SpectralStereo, bool, u64)>,
    weight_db: [[f32; SPECTRAL_BANDS]; 2],
}

impl Default for ZeroLatencyEngine {
    fn default() -> Self {
        let freqs = band_freqs();
        let freqs_f32 = std::array::from_fn(|i| freqs[i] as f32);
        let mut engine = Self {
            sample_rate: 48_000.0,
            freqs_f32,
            det: [[Svf::default(); SPECTRAL_BANDS]; 2],
            bells: [[SvfBell::default(); SPECTRAL_BANDS]; 2],
            bell_active: [[false; SPECTRAL_BANDS]; 2],
            env_sq: [[0.0; SPECTRAL_BANDS]; 2],
            level_db: [[SILENCE_FLOOR_DB; SPECTRAL_BANDS]; 2],
            gr_db: [[0.0; SPECTRAL_BANDS]; 2],
            applied_db: [[0.0; SPECTRAL_BANDS]; 2],
            dry_scratch: [[0.0; ZL_BLOCK]; 2],
            main_buf: [[0.0; ZL_BLOCK]; 2],
            trig_buf: [[0.0; ZL_BLOCK]; 2],
            block_pos: 0,
            display_gr: [0.0; SPECTRAL_BANDS],
            weight_key: None,
            weight_db: [[0.0; SPECTRAL_BANDS]; 2],
        };
        engine.prepare(48_000.0);
        engine
    }
}

impl ZeroLatencyEngine {
    pub fn prepare(&mut self, sample_rate: f64) {
        self.sample_rate = sample_rate.max(8_000.0);
        let sr = self.sample_rate as f32;
        for c in 0..2 {
            for b in 0..SPECTRAL_BANDS {
                let f = self.freqs_f32[b].min(sr * 0.45);
                self.det[c][b].set(f, DET_Q, sr);
                self.bells[c][b].set_flat();
            }
        }
        self.reset();
    }

    pub fn reset(&mut self) {
        for c in 0..2 {
            for b in 0..SPECTRAL_BANDS {
                self.det[c][b].reset();
                self.bells[c][b].reset();
                self.bells[c][b].set_flat();
                self.bell_active[c][b] = false;
                self.env_sq[c][b] = 0.0;
                self.level_db[c][b] = SILENCE_FLOOR_DB;
                self.gr_db[c][b] = 0.0;
                self.applied_db[c][b] = 0.0;
            }
        }
        self.block_pos = 0;
        self.display_gr.fill(0.0);
    }

    fn update_weights(&mut self, settings: &SpectralSettings, stereo: bool) {
        let key = (
            settings.weight_bands,
            settings.stereo_mode,
            stereo,
            self.sample_rate.to_bits(),
        );
        if self.weight_key.as_ref() == Some(&key) {
            return;
        }
        self.weight_key = Some(key);
        self.weight_db = [[0.0; SPECTRAL_BANDS]; 2];
        let mut sos = Sos::identity();
        for spec in settings.weight_bands.iter().flatten() {
            let [g0, g1] = weight_channel_gains(spec.placement, settings.stereo_mode, stereo);
            if g0 == 0.0 && g1 == 0.0 {
                continue;
            }
            design_band(&spec.design, self.sample_rate, &mut sos);
            for b in 0..SPECTRAL_BANDS {
                let db = 20.0 * sos.magnitude(self.freqs_f32[b] as f64, self.sample_rate).max(1e-9).log10() as f32;
                self.weight_db[0][b] += db * g0;
                if stereo {
                    self.weight_db[1][b] += db * g1;
                }
            }
        }
        for c in 0..2 {
            for v in &mut self.weight_db[c] {
                *v = v.clamp(-60.0, 30.0);
            }
        }
    }

    pub fn process(
        &mut self,
        main0: &mut [f32],
        mut main1: Option<&mut [f32]>,
        trig0: &[f32],
        trig1: &[f32],
        settings: &SpectralSettings,
        enable_mix: f32,
        delta_mix: f32,
    ) {
        let n = main0.len();
        let stereo = main1.is_some();
        let ch_count = if stereo { 2 } else { 1 };
        let ms = stereo && settings.stereo_mode == SpectralStereo::MidSide;
        let active_processing = enable_mix > 1e-4;
        if active_processing {
            self.update_weights(settings, stereo);
        }

        let mut i = 0;
        while i < n {
            let chunk = (ZL_BLOCK - self.block_pos).min(n - i);

            // Copy chunk into working buffers (converting to M/S if needed).
            if ms {
                let m1 = main1.as_deref().unwrap();
                for k in 0..chunk {
                    let l = main0[i + k];
                    let r = m1[i + k];
                    self.main_buf[0][k] = (l + r) * 0.5;
                    self.main_buf[1][k] = (l - r) * 0.5;
                    let tl = trig0[i + k];
                    let tr = trig1[i + k];
                    self.trig_buf[0][k] = (tl + tr) * 0.5;
                    self.trig_buf[1][k] = (tl - tr) * 0.5;
                }
            } else {
                self.main_buf[0][..chunk].copy_from_slice(&main0[i..i + chunk]);
                self.trig_buf[0][..chunk].copy_from_slice(&trig0[i..i + chunk]);
                if let Some(m1) = main1.as_deref() {
                    self.main_buf[1][..chunk].copy_from_slice(&m1[i..i + chunk]);
                    self.trig_buf[1][..chunk].copy_from_slice(&trig1[i..i + chunk]);
                }
            }

            if active_processing {
                for c in 0..ch_count {
                    self.dry_scratch[c][..chunk].copy_from_slice(&self.main_buf[c][..chunk]);
                }

                // 1. Run SVF bandpass detectors over this chunk.
                let det_alpha = time_coef(0.002, self.sample_rate) as f32;
                let sr = self.sample_rate as f32;
                let max_f = sr * 0.45;
                for c in 0..ch_count {
                    for b in 0..SPECTRAL_BANDS {
                        if self.freqs_f32[b] > max_f {
                            self.env_sq[c][b] = 0.0;
                            self.level_db[c][b] = SILENCE_FLOOR_DB;
                            continue;
                        }
                        let det = &mut self.det[c][b];
                        let mut sq = self.env_sq[c][b];
                        for k in 0..chunk {
                            let y = det.bandpass_unit(self.trig_buf[c][k]);
                            sq += (y * y - sq) * det_alpha;
                        }
                        self.env_sq[c][b] = sq;
                        self.level_db[c][b] = 10.0 * (sq + 1e-12).log10();
                    }
                }

                // 2. Stereo link across channels.
                if stereo {
                    let link = (settings.stereo_link / 100.0).clamp(0.0, 1.0);
                    if link > 0.0 {
                        for b in 0..SPECTRAL_BANDS {
                            let l = self.level_db[0][b];
                            let r = self.level_db[1][b];
                            let linked = l.max(r);
                            self.level_db[0][b] = l + (linked - l) * link;
                            self.level_db[1][b] = r + (linked - r) * link;
                        }
                    }
                }

                // 3. Spectral contrast + target curve + ballistics.
                let depth_norm = (settings.depth / 100.0).clamp(0.0, 1.0);
                let sharp_norm = (settings.sharpness / 100.0).clamp(0.0, 1.0);
                let ch_w = channel_weights(settings.balance, stereo);
                let att_coef = time_coef(settings.attack_s, self.sample_rate / chunk as f64) as f32;
                let rel_coef = time_coef(settings.release_s, self.sample_rate / chunk as f64) as f32;
                let q_bell = 3.2 + 6.3 * sharp_norm;

                for c in 0..ch_count {
                    let w_ch = ch_w[c];
                    for b in 0..SPECTRAL_BANDS {
                        let f = self.freqs_f32[b];
                        if f > max_f {
                            self.gr_db[c][b] = 0.0;
                            continue;
                        }
                        let mut broad_sum = 0.0f32;
                        let mut broad_cnt = 0usize;
                        let lo_b = b.saturating_sub(2);
                        let hi_b = (b + 2).min(SPECTRAL_BANDS - 1);
                        for j in lo_b..=hi_b {
                            broad_sum += self.level_db[c][j];
                            broad_cnt += 1;
                        }
                        let broad_db = broad_sum / broad_cnt as f32;

                        let mut local_sum = 0.0f32;
                        let mut local_cnt = 0usize;
                        let lo_l = b.saturating_sub(6);
                        let hi_l = (b + 6).min(SPECTRAL_BANDS - 1);
                        for j in lo_l..=hi_l {
                            local_sum += self.level_db[c][j];
                            local_cnt += 1;
                        }
                        let local_avg_db = local_sum / local_cnt as f32;

                        let w_range = range_weight(f, settings.low_cut, settings.high_cut);
                        let target = target_cut_db(
                            self.level_db[c][b],
                            broad_db,
                            local_avg_db,
                            settings.threshold_db,
                            depth_norm,
                            sharp_norm,
                            w_range * w_ch,
                            self.weight_db[c][b],
                        );
                        step_ballistics(&mut self.gr_db[c][b], target, att_coef, rel_coef);
                    }

                    // 4. Overlap compensation and SVF bell update.
                    for b in 0..SPECTRAL_BANDS {
                        let g = self.gr_db[c][b];
                        if g >= -0.02 {
                            self.applied_db[c][b] = 0.0;
                            if self.bell_active[c][b] {
                                self.bells[c][b].set_flat();
                                self.bells[c][b].reset();
                                self.bell_active[c][b] = false;
                            }
                            continue;
                        }
                        let fb = self.freqs_f32[b];
                        let mut overlap_sum = 1.0f32;
                        let lo = b.saturating_sub(4);
                        let hi = (b + 4).min(SPECTRAL_BANDS - 1);
                        for j in lo..=hi {
                            if j == b {
                                continue;
                            }
                            let gj = self.gr_db[c][j];
                            if gj >= -0.02 {
                                continue;
                            }
                            let fj = self.freqs_f32[j];
                            let detune = 2.0 * q_bell * (fb / fj - fj / fb);
                            let w_ov = 1.0 / (1.0 + detune * detune);
                            overlap_sum += w_ov * (gj / g).clamp(0.0, 1.0);
                        }
                        let app = g / overlap_sum.clamp(1.0, 4.5);
                        self.applied_db[c][b] = app;
                        self.bells[c][b].set(fb, q_bell, app, sr);
                        self.bell_active[c][b] = true;
                    }

                    // 5. Filter main audio through active bells only.
                    let mut any_bell_active = false;
                    for b in 0..SPECTRAL_BANDS {
                        if !self.bell_active[c][b] {
                            continue;
                        }
                        any_bell_active = true;
                        let bell = &mut self.bells[c][b];
                        for k in 0..chunk {
                            self.main_buf[c][k] = bell.process(self.main_buf[c][k]);
                        }
                    }

                    // 6. Delta & enable crossfade (skip if completely flat to stay bit-exact).
                    if any_bell_active || delta_mix > 0.0 {
                        for k in 0..chunk {
                            let dry = self.dry_scratch[c][k];
                            let wet = self.main_buf[c][k];
                            let delta_sig = dry - wet;
                            let active = wet * (1.0 - delta_mix) + delta_sig * delta_mix;
                            self.main_buf[c][k] = dry * (1.0 - enable_mix) + active * enable_mix;
                        }
                    }
                }
            } else {
                // Disabled: decay GR cleanly and leave audio bit-flat.
                let rel_coef = time_coef(0.03, self.sample_rate / chunk as f64) as f32;
                for c in 0..ch_count {
                    for b in 0..SPECTRAL_BANDS {
                        step_ballistics(&mut self.gr_db[c][b], 0.0, rel_coef, rel_coef);
                        self.applied_db[c][b] = 0.0;
                        if self.bell_active[c][b] {
                            self.bells[c][b].set_flat();
                            self.bells[c][b].reset();
                            self.bell_active[c][b] = false;
                        }
                    }
                }
            }

            // Update display reduction curve.
            for b in 0..SPECTRAL_BANDS {
                let g = if stereo {
                    self.gr_db[0][b].min(self.gr_db[1][b])
                } else {
                    self.gr_db[0][b]
                };
                self.display_gr[b] = g * enable_mix;
            }

            // Write back (converting from M/S to L/R if needed).
            // When inactive (or no bells active and no delta), main0/main1 remain bit-exact.
            let any_active = active_processing
                && (delta_mix > 0.0
                    || (0..ch_count).any(|c| self.bell_active[c].iter().any(|&a| a)));
            if any_active {
                if ms {
                    let m1 = main1.as_deref_mut().unwrap();
                    for k in 0..chunk {
                        let m = self.main_buf[0][k];
                        let s = self.main_buf[1][k];
                        main0[i + k] = m + s;
                        m1[i + k] = m - s;
                    }
                } else {
                    main0[i..i + chunk].copy_from_slice(&self.main_buf[0][..chunk]);
                    if let Some(m1) = main1.as_deref_mut() {
                        m1[i..i + chunk].copy_from_slice(&self.main_buf[1][..chunk]);
                    }
                }
            }

            self.block_pos = (self.block_pos + chunk) % ZL_BLOCK;
            i += chunk;
        }
    }
}

// ============================================================================
// Backend 2: Linear Phase (Windowed Overlap-Add Linear-Convolution FIR)
// ============================================================================

pub struct LinearPhaseEngine {
    sample_rate: f64,
    fft_fwd: Arc<dyn RealToComplex<f32>>,
    fft_inv: Arc<dyn ComplexToReal<f32>>,
    scratch_fwd: Vec<Complex32>,
    scratch_inv: Vec<Complex32>,

    /// Periodic Hann analysis window of length `LP_WIN` (exact COLA at 50% overlap).
    win: Vec<f32>,
    win_norm_rms: f32,
    /// Symmetric Hann window of length `LP_FIR_LEN` for smooth FIR truncation.
    fir_win: Vec<f32>,

    in_hist: [Vec<f32>; 2],
    sc_hist: [Vec<f32>; 2],
    ola: [Vec<f32>; 2],
    out_buf: [Vec<f32>; 2],
    pos: usize,

    /// Exact `LP_LATENCY`-sample dry delay lines for clickless bypass & exact Delta nulling.
    dry_delay: [DelayLine; 2],

    /// Reusable FFT/spectrum work buffers (zero allocations on audio thread).
    time_buf: Vec<f32>,
    spec_buf: Vec<Complex32>,
    fir_spec: [Vec<Complex32>; 2],
    level_db: [Vec<f32>; 2],
    prefix_db: Vec<f32>,
    gr_db: [Vec<f32>; 2],

    /// Precomputed per-bin frequency tables.
    bin_freq: Vec<f32>,
    broad_bounds: Vec<(usize, usize)>,
    local_bounds: Vec<(usize, usize)>,
    erb_bin_map: [(usize, usize); SPECTRAL_BANDS],

    display_gr: [f32; SPECTRAL_BANDS],
    weight_key: Option<([Option<WeightBandSpec>; NUM_BANDS], SpectralStereo, bool, u64)>,
    weight_db: [Vec<f32>; 2],
    weight_per_channel: bool,
}

impl Default for LinearPhaseEngine {
    fn default() -> Self {
        let mut planner = RealFftPlanner::<f32>::new();
        let fft_fwd = planner.plan_fft_forward(LP_FFT);
        let fft_inv = planner.plan_fft_inverse(LP_FFT);
        let scratch_fwd = fft_fwd.make_scratch_vec();
        let scratch_inv = fft_inv.make_scratch_vec();

        // Periodic Hann window: w[i] + w[i + LP_HOP] == 1.0 identically.
        let win: Vec<f32> = (0..LP_WIN)
            .map(|i| 0.5 - 0.5 * (2.0 * PI * i as f32 / LP_WIN as f32).cos())
            .collect();
        let win_sum: f32 = win.iter().sum();
        let win_norm_rms = std::f32::consts::SQRT_2 / win_sum;

        // Symmetric Hann FIR window: fir_win[(LP_FIR_LEN - 1) / 2] == 1.0 identically.
        let fir_win: Vec<f32> = (0..LP_FIR_LEN)
            .map(|i| 0.5 - 0.5 * (2.0 * PI * i as f32 / (LP_FIR_LEN - 1) as f32).cos())
            .collect();

        let mut engine = Self {
            sample_rate: 48_000.0,
            fft_fwd,
            fft_inv,
            scratch_fwd,
            scratch_inv,
            win,
            win_norm_rms,
            fir_win,
            in_hist: [vec![0.0; LP_WIN], vec![0.0; LP_WIN]],
            sc_hist: [vec![0.0; LP_WIN], vec![0.0; LP_WIN]],
            ola: [vec![0.0; LP_FFT], vec![0.0; LP_FFT]],
            out_buf: [vec![0.0; LP_HOP], vec![0.0; LP_HOP]],
            pos: 0,
            dry_delay: [
                Self::make_delay(),
                Self::make_delay(),
            ],
            time_buf: vec![0.0; LP_FFT],
            spec_buf: vec![Complex32::default(); LP_BINS],
            fir_spec: [
                vec![Complex32::default(); LP_BINS],
                vec![Complex32::default(); LP_BINS],
            ],
            level_db: [
                vec![SILENCE_FLOOR_DB; LP_BINS],
                vec![SILENCE_FLOOR_DB; LP_BINS],
            ],
            prefix_db: vec![0.0; LP_BINS + 1],
            gr_db: [vec![0.0; LP_BINS], vec![0.0; LP_BINS]],
            bin_freq: vec![0.0; LP_BINS],
            broad_bounds: vec![(0, 1); LP_BINS],
            local_bounds: vec![(0, 1); LP_BINS],
            erb_bin_map: [(0, 1); SPECTRAL_BANDS],
            display_gr: [0.0; SPECTRAL_BANDS],
            weight_key: None,
            weight_db: [vec![0.0; LP_BINS], vec![0.0; LP_BINS]],
            weight_per_channel: false,
        };
        engine.prepare(48_000.0);
        engine
    }
}

impl LinearPhaseEngine {
    fn make_delay() -> DelayLine {
        let mut d = DelayLine::new(LP_LATENCY);
        d.set_delay(LP_LATENCY);
        d
    }

    pub fn prepare(&mut self, sample_rate: f64) {
        self.sample_rate = sample_rate.max(8_000.0);
        let bin_hz = self.sample_rate as f32 / LP_FFT as f32;
        let broad_ratio = 2f32.powf(0.38);
        let local_ratio = 2f32.powf(1.15);

        for k in 0..LP_BINS {
            let f = k as f32 * bin_hz;
            self.bin_freq[k] = f;
            if k == 0 {
                self.broad_bounds[k] = (0, 1);
                self.local_bounds[k] = (0, 1);
            } else {
                let b_lo = ((f / broad_ratio) / bin_hz).floor().max(1.0) as usize;
                let b_hi = (((f * broad_ratio) / bin_hz).ceil() as usize + 1).min(LP_BINS);
                self.broad_bounds[k] = (b_lo.min(LP_BINS - 1), b_hi.max(b_lo + 1));

                let l_lo = ((f / local_ratio) / bin_hz).floor().max(1.0) as usize;
                let l_hi = (((f * local_ratio) / bin_hz).ceil() as usize + 1).min(LP_BINS);
                self.local_bounds[k] = (l_lo.min(LP_BINS - 1), l_hi.max(l_lo + 1));
            }
        }

        let freqs = band_freqs();
        for b in 0..SPECTRAL_BANDS {
            let lo_f = if b == 0 {
                0.0
            } else {
                (freqs[b - 1] * freqs[b]).sqrt() as f32
            };
            let hi_f = if b + 1 == SPECTRAL_BANDS {
                (self.sample_rate * 0.5) as f32
            } else {
                (freqs[b] * freqs[b + 1]).sqrt() as f32
            };
            let mut k_lo = (lo_f / bin_hz).floor() as usize;
            let mut k_hi = ((hi_f / bin_hz).ceil() as usize).max(k_lo + 1);
            k_lo = k_lo.min(LP_BINS - 1);
            k_hi = k_hi.clamp(k_lo + 1, LP_BINS);
            self.erb_bin_map[b] = (k_lo, k_hi);
        }

        self.reset();
    }

    pub fn reset(&mut self) {
        for c in 0..2 {
            self.in_hist[c].fill(0.0);
            self.sc_hist[c].fill(0.0);
            self.ola[c].fill(0.0);
            self.out_buf[c].fill(0.0);
            self.dry_delay[c].reset();
            self.level_db[c].fill(SILENCE_FLOOR_DB);
            self.gr_db[c].fill(0.0);
        }
        self.pos = 0;
        self.display_gr.fill(0.0);
    }

    fn update_weights(&mut self, settings: &SpectralSettings, stereo: bool) {
        let key = (
            settings.weight_bands,
            settings.stereo_mode,
            stereo,
            self.sample_rate.to_bits(),
        );
        if self.weight_key.as_ref() == Some(&key) {
            return;
        }
        self.weight_key = Some(key);
        self.weight_db[0].fill(0.0);
        self.weight_db[1].fill(0.0);
        self.weight_per_channel = false;

        let mut sos = Sos::identity();
        for spec in settings.weight_bands.iter().flatten() {
            let [g0, g1] = weight_channel_gains(spec.placement, settings.stereo_mode, stereo);
            if g0 == 0.0 && g1 == 0.0 {
                continue;
            }
            if (g0 - g1).abs() > 1e-4 {
                self.weight_per_channel = true;
            }
            design_band(&spec.design, self.sample_rate, &mut sos);
            for k in 0..LP_BINS {
                let db = 20.0 * sos.magnitude(self.bin_freq[k] as f64, self.sample_rate).max(1e-9).log10() as f32;
                self.weight_db[0][k] += db * g0;
                if stereo {
                    self.weight_db[1][k] += db * g1;
                }
            }
        }
        for c in 0..2 {
            for v in &mut self.weight_db[c] {
                *v = v.clamp(-60.0, 30.0);
            }
        }
    }

    pub fn process(
        &mut self,
        main0: &mut [f32],
        mut main1: Option<&mut [f32]>,
        trig0: &[f32],
        trig1: &[f32],
        settings: &SpectralSettings,
        enable_mix: f32,
        delta_mix: f32,
    ) {
        let n = main0.len();
        let stereo = main1.is_some();
        let ms = stereo && settings.stereo_mode == SpectralStereo::MidSide;
        let active_processing = enable_mix > 1e-4;
        if active_processing {
            self.update_weights(settings, stereo);
        }

        for i in 0..n {
            let (m0, m1, t0, t1) = if ms {
                let l = main0[i];
                let r = main1.as_deref().unwrap()[i];
                let tl = trig0[i];
                let tr = trig1[i];
                ((l + r) * 0.5, (l - r) * 0.5, (tl + tr) * 0.5, (tl - tr) * 0.5)
            } else {
                let r = main1.as_deref().map_or(0.0, |b| b[i]);
                let tr = if stereo { trig1[i] } else { 0.0 };
                (main0[i], r, trig0[i], tr)
            };

            let dry0 = self.dry_delay[0].process(m0);
            let dry1 = if stereo {
                self.dry_delay[1].process(m1)
            } else {
                0.0
            };

            self.in_hist[0][LP_HOP + self.pos] = m0;
            self.sc_hist[0][LP_HOP + self.pos] = t0;
            if stereo {
                self.in_hist[1][LP_HOP + self.pos] = m1;
                self.sc_hist[1][LP_HOP + self.pos] = t1;
            }

            let wet0 = self.out_buf[0][self.pos];
            let wet1 = if stereo { self.out_buf[1][self.pos] } else { 0.0 };

            self.pos += 1;
            if self.pos == LP_HOP {
                self.process_hop(settings, stereo, active_processing, enable_mix);
                self.pos = 0;
            }

            let out0 = if active_processing {
                let delta_sig = dry0 - wet0;
                let active = wet0 * (1.0 - delta_mix) + delta_sig * delta_mix;
                dry0 * (1.0 - enable_mix) + active * enable_mix
            } else {
                dry0
            };
            let out1 = if stereo {
                if active_processing {
                    let delta_sig = dry1 - wet1;
                    let active = wet1 * (1.0 - delta_mix) + delta_sig * delta_mix;
                    dry1 * (1.0 - enable_mix) + active * enable_mix
                } else {
                    dry1
                }
            } else {
                0.0
            };

            if ms {
                main0[i] = out0 + out1;
                main1.as_deref_mut().unwrap()[i] = out0 - out1;
            } else {
                main0[i] = out0;
                if let Some(m1_buf) = main1.as_deref_mut() {
                    m1_buf[i] = out1;
                }
            }
        }
    }

    fn process_hop(
        &mut self,
        settings: &SpectralSettings,
        stereo: bool,
        active_processing: bool,
        enable_mix: f32,
    ) {
        let ch_count = if stereo { 2 } else { 1 };

        if !active_processing {
            let rel_coef = time_coef(0.03, self.sample_rate / LP_HOP as f64) as f32;
            for c in 0..ch_count {
                for g in &mut self.gr_db[c] {
                    step_ballistics(g, 0.0, rel_coef, rel_coef);
                }
                self.ola[c].fill(0.0);
                self.out_buf[c].fill(0.0);
            }
            self.display_gr.fill(0.0);
            self.shift_input_history(ch_count);
            return;
        }

        // 1. Analyze sidechain / trigger spectrum for active channels.
        for c in 0..ch_count {
            self.time_buf.fill(0.0);
            for k in 0..LP_WIN {
                self.time_buf[k] = self.sc_hist[c][k] * self.win[k];
            }
            let _ = self.fft_fwd.process_with_scratch(
                &mut self.time_buf,
                &mut self.spec_buf,
                &mut self.scratch_fwd,
            );
            let scale2 = self.win_norm_rms * self.win_norm_rms;
            for k in 0..LP_BINS {
                let p = self.spec_buf[k].norm_sqr() * scale2;
                self.level_db[c][k] = 10.0 * (p + 1e-12).log10();
            }
        }

        // 2. Stereo link across channels.
        if stereo {
            let link = (settings.stereo_link / 100.0).clamp(0.0, 1.0);
            if link > 0.0 {
                for k in 0..LP_BINS {
                    let l = self.level_db[0][k];
                    let r = self.level_db[1][k];
                    let linked = l.max(r);
                    self.level_db[0][k] = l + (linked - l) * link;
                    self.level_db[1][k] = r + (linked - r) * link;
                }
            }
        }

        // 3. Gain curve and FIR synthesis per channel.
        let depth_norm = (settings.depth / 100.0).clamp(0.0, 1.0);
        let sharp_norm = (settings.sharpness / 100.0).clamp(0.0, 1.0);
        let ch_w = channel_weights(settings.balance, stereo);
        let hop_rate = self.sample_rate / LP_HOP as f64;
        let att_coef = time_coef(settings.attack_s, hop_rate) as f32;
        let rel_coef = time_coef(settings.release_s, hop_rate) as f32;
        if active_processing {
            self.update_weights(settings, stereo);
        }

        let share_fir = stereo
            && settings.stereo_link >= 99.9
            && settings.balance.abs() < 0.05
            && !self.weight_per_channel;

        for c in 0..ch_count {
            self.prefix_db[0] = 0.0;
            for k in 0..LP_BINS {
                self.prefix_db[k + 1] = self.prefix_db[k] + self.level_db[c][k];
            }

            let w_ch = ch_w[c];
            for k in 0..LP_BINS {
                let f = self.bin_freq[k];
                let (b_lo, b_hi) = self.broad_bounds[k];
                let broad_db =
                    (self.prefix_db[b_hi] - self.prefix_db[b_lo]) / (b_hi - b_lo) as f32;
                let (l_lo, l_hi) = self.local_bounds[k];
                let local_avg_db =
                    (self.prefix_db[l_hi] - self.prefix_db[l_lo]) / (l_hi - l_lo) as f32;

                let w_range = range_weight(f, settings.low_cut, settings.high_cut);
                let target = target_cut_db(
                    self.level_db[c][k],
                    broad_db,
                    local_avg_db,
                    settings.threshold_db,
                    depth_norm,
                    sharp_norm,
                    w_range * w_ch,
                    self.weight_db[c][k],
                );
                step_ballistics(&mut self.gr_db[c][k], target, att_coef, rel_coef);
            }

            if c == 1 && share_fir {
                let (first, second) = self.fir_spec.split_at_mut(1);
                second[0].copy_from_slice(&first[0]);
            } else {
                self.synthesize_fir(c);
            }
        }

        // 4. Convolve windowed main input with synthesized linear-phase FIR and overlap-add.
        let inv_fft = 1.0 / LP_FFT as f32;
        for c in 0..ch_count {
            self.time_buf.fill(0.0);
            for k in 0..LP_WIN {
                self.time_buf[k] = self.in_hist[c][k] * self.win[k];
            }
            let _ = self.fft_fwd.process_with_scratch(
                &mut self.time_buf,
                &mut self.spec_buf,
                &mut self.scratch_fwd,
            );
            for k in 0..LP_BINS {
                self.spec_buf[k] = self.spec_buf[k] * self.fir_spec[c][k] * inv_fft;
            }
            self.spec_buf[0].im = 0.0;
            self.spec_buf[LP_BINS - 1].im = 0.0;
            let _ = self.fft_inv.process_with_scratch(
                &mut self.spec_buf,
                &mut self.time_buf,
                &mut self.scratch_inv,
            );
            for k in 0..LP_FFT {
                self.ola[c][k] += self.time_buf[k];
            }

            self.out_buf[c].copy_from_slice(&self.ola[c][..LP_HOP]);
            self.ola[c].copy_within(LP_HOP..LP_FFT, 0);
            self.ola[c][LP_FFT - LP_HOP..LP_FFT].fill(0.0);
        }

        // 5. Update 48-band ERB reduction curve for the UI (blend peak and bucket mean to avoid flicker).
        for b in 0..SPECTRAL_BANDS {
            let (k_lo, k_hi) = self.erb_bin_map[b];
            let mut min_g = 0.0f32;
            let mut sum_g = 0.0f32;
            let mut cnt = 0usize;
            for c in 0..ch_count {
                for &g in &self.gr_db[c][k_lo..k_hi] {
                    min_g = min_g.min(g);
                    sum_g += g;
                    cnt += 1;
                }
            }
            let mean_g = if cnt > 0 { sum_g / cnt as f32 } else { 0.0 };
            self.display_gr[b] = (0.65 * min_g + 0.35 * mean_g) * enable_mix;
        }

        self.shift_input_history(ch_count);
    }

    /// Converts `gr_db[c]` into a causal, symmetric, Hann-windowed linear-phase FIR spectrum.
    fn synthesize_fir(&mut self, c: usize) {
        let mut max_cut = 0.0f32;
        for &g in &self.gr_db[c] {
            max_cut = max_cut.min(g);
        }
        // Fast path: flat 0 dB filter with exact 512-sample group delay `(-j)^k`.
        if max_cut >= -1e-4 {
            const DELAY_PHASES: [Complex32; 4] = [
                Complex32::new(1.0, 0.0),
                Complex32::new(0.0, -1.0),
                Complex32::new(-1.0, 0.0),
                Complex32::new(0.0, 1.0),
            ];
            for (k, s) in self.fir_spec[c].iter_mut().enumerate() {
                *s = DELAY_PHASES[k & 3];
            }
            return;
        }

        for (k, &g) in self.gr_db[c].iter().enumerate() {
            let mag = if g >= -1e-4 {
                1.0
            } else {
                10f32.powf(g * 0.05)
            };
            self.spec_buf[k] = Complex32::new(mag, 0.0);
        }
        self.spec_buf[0].im = 0.0;
        self.spec_buf[LP_BINS - 1].im = 0.0;
        let _ = self.fft_inv.process_with_scratch(
            &mut self.spec_buf,
            &mut self.time_buf,
            &mut self.scratch_inv,
        );

        // Circularly shift symmetric zero-phase IR by half = 512 and window with fir_win (1025 taps).
        let inv_fft = 1.0 / LP_FFT as f32;
        let half = (LP_FIR_LEN - 1) / 2;
        let mut fir_tmp = [0.0f32; LP_FIR_LEN];
        for i in 0..LP_FIR_LEN {
            let src = (i + LP_FFT - half) % LP_FFT;
            fir_tmp[i] = self.time_buf[src] * inv_fft * self.fir_win[i];
        }
        self.time_buf.fill(0.0);
        self.time_buf[..LP_FIR_LEN].copy_from_slice(&fir_tmp);

        let _ = self.fft_fwd.process_with_scratch(
            &mut self.time_buf,
            &mut self.fir_spec[c],
            &mut self.scratch_fwd,
        );
    }

    fn shift_input_history(&mut self, ch_count: usize) {
        for c in 0..ch_count {
            self.in_hist[c].copy_within(LP_HOP..LP_WIN, 0);
            self.sc_hist[c].copy_within(LP_HOP..LP_WIN, 0);
        }
    }
}

// ============================================================================
// Unified Wrapper with Click-Free Mode Crossfade
// ============================================================================

pub struct SpectralEngine {
    sample_rate: f64,
    zl: Box<ZeroLatencyEngine>,
    lp: Box<LinearPhaseEngine>,
    active_mode: SpectralMode,
    mode_fade: f32,
    switching_to: Option<SpectralMode>,
    enable_mix: f32,
    delta_mix: f32,
    pub display_gr: [f32; SPECTRAL_BANDS],
    pub peak_gr_db: f32,
}

impl Default for SpectralEngine {
    fn default() -> Self {
        Self {
            sample_rate: 48_000.0,
            zl: Box::default(),
            lp: Box::default(),
            active_mode: SpectralMode::ZeroLatency,
            mode_fade: 1.0,
            switching_to: None,
            enable_mix: 0.0,
            delta_mix: 0.0,
            display_gr: [0.0; SPECTRAL_BANDS],
            peak_gr_db: 0.0,
        }
    }
}

impl SpectralEngine {
    pub fn prepare(&mut self, sample_rate: f64) {
        self.sample_rate = sample_rate.max(8_000.0);
        self.zl.prepare(self.sample_rate);
        self.lp.prepare(self.sample_rate);
        self.display_gr.fill(0.0);
        self.peak_gr_db = 0.0;
    }

    pub fn set_initial_mode(&mut self, mode: SpectralMode) {
        self.active_mode = mode;
        self.switching_to = None;
        self.mode_fade = 1.0;
    }

    pub fn reset(&mut self) {
        self.zl.reset();
        self.lp.reset();
        self.mode_fade = 1.0;
        self.switching_to = None;
        self.display_gr.fill(0.0);
        self.peak_gr_db = 0.0;
    }

    pub fn latency_samples(&self) -> u32 {
        match self.active_mode {
            SpectralMode::ZeroLatency => 0,
            SpectralMode::LinearPhase => LP_LATENCY as u32,
        }
    }

    /// Processes `main` in place using `trig` as the spectral detector signal.
    pub fn process(
        &mut self,
        main0: &mut [f32],
        mut main1: Option<&mut [f32]>,
        trig0: &[f32],
        trig1: &[f32],
        settings: &SpectralSettings,
    ) {
        let n = main0.len();
        if n == 0 {
            return;
        }

        // Smooth enable & delta mixes across the buffer (~10 ms ramp).
        let ramp_step = n as f32 / (0.010 * self.sample_rate as f32).max(1.0);
        let target_en = if settings.enabled { 1.0 } else { 0.0 };
        let target_del = if settings.delta { 1.0 } else { 0.0 };
        self.enable_mix += (target_en - self.enable_mix).clamp(-ramp_step, ramp_step);
        self.delta_mix += (target_del - self.delta_mix).clamp(-ramp_step, ramp_step);

        // Mode switch handling: fade out -> swap & reset -> fade in (~15 ms each).
        if settings.mode != self.active_mode {
            self.switching_to = Some(settings.mode);
        } else if self.switching_to.is_some() && self.mode_fade > 0.0 {
            // User reverted before fade-out finished.
            self.switching_to = None;
        }

        let fade_step = n as f32 / (0.015 * self.sample_rate as f32).max(1.0);
        let prev_fade = self.mode_fade;
        if let Some(next_mode) = self.switching_to {
            self.mode_fade = (self.mode_fade - fade_step).max(0.0);
            if self.mode_fade == 0.0 {
                // Run the tail of the old mode to drain smoothly if needed, then swap.
                self.run_active(main0, main1.as_deref_mut(), trig0, trig1, settings);
                Self::apply_fade(main0, main1.as_deref_mut(), prev_fade, 0.0);
                self.active_mode = next_mode;
                self.switching_to = None;
                self.zl.reset();
                self.lp.reset();
                self.display_gr.fill(0.0);
                self.peak_gr_db = 0.0;
                return;
            }
        } else if self.mode_fade < 1.0 {
            self.mode_fade = (self.mode_fade + fade_step).min(1.0);
        }

        self.run_active(main0, main1.as_deref_mut(), trig0, trig1, settings);
        if prev_fade < 1.0 || self.mode_fade < 1.0 {
            Self::apply_fade(main0, main1, prev_fade, self.mode_fade);
        }
    }

    fn run_active(
        &mut self,
        main0: &mut [f32],
        main1: Option<&mut [f32]>,
        trig0: &[f32],
        trig1: &[f32],
        settings: &SpectralSettings,
    ) {
        match self.active_mode {
            SpectralMode::ZeroLatency => {
                self.zl.process(
                    main0,
                    main1,
                    trig0,
                    trig1,
                    settings,
                    self.enable_mix,
                    self.delta_mix,
                );
                self.display_gr = self.zl.display_gr;
            }
            SpectralMode::LinearPhase => {
                self.lp.process(
                    main0,
                    main1,
                    trig0,
                    trig1,
                    settings,
                    self.enable_mix,
                    self.delta_mix,
                );
                self.display_gr = self.lp.display_gr;
            }
        }
        let mut peak = 0.0f32;
        for &g in &self.display_gr {
            peak = peak.min(g);
        }
        self.peak_gr_db = peak;
    }

    fn apply_fade(main0: &mut [f32], mut main1: Option<&mut [f32]>, start: f32, end: f32) {
        let n = main0.len();
        if n == 0 {
            return;
        }
        let inv = 1.0 / n as f32;
        for i in 0..n {
            let g = start + (end - start) * (i as f32 * inv);
            main0[i] *= g;
            if let Some(m1) = main1.as_deref_mut() {
                m1[i] *= g;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FS: f64 = 48_000.0;

    fn sine(freq: f64, amp: f32, n: usize) -> Vec<f32> {
        (0..n)
            .map(|i| amp * (2.0 * std::f64::consts::PI * freq * i as f64 / FS).sin() as f32)
            .collect()
    }

    fn rms(x: &[f32]) -> f64 {
        (x.iter().map(|&s| (s as f64).powi(2)).sum::<f64>() / x.len() as f64).sqrt()
    }

    fn run_engine(
        engine: &mut SpectralEngine,
        main: &[f32],
        trig: &[f32],
        settings: &SpectralSettings,
        chunk_sizes: &[usize],
    ) -> [Vec<f32>; 2] {
        let n = main.len();
        let mut l = main.to_vec();
        let mut r = main.to_vec();
        let mut pos = 0;
        let mut c_idx = 0;
        while pos < n {
            let step = chunk_sizes[c_idx % chunk_sizes.len()].min(n - pos);
            c_idx += 1;
            let end = pos + step;
            engine.process(
                &mut l[pos..end],
                Some(&mut r[pos..end]),
                &trig[pos..end],
                &trig[pos..end],
                settings,
            );
            pos = end;
        }
        [l, r]
    }

    #[test]
    fn zero_latency_is_bit_flat_when_disabled_or_zero_depth() {
        let mut engine = SpectralEngine::default();
        engine.prepare(FS);
        let main = sine(1000.0, 0.5, 4096);
        let trig = sine(1000.0, 0.8, 4096);

        let settings_off = SpectralSettings {
            enabled: false,
            depth: 100.0,
            ..Default::default()
        };
        let [l_off, _] = run_engine(&mut engine, &main, &trig, &settings_off, &[128]);
        assert_eq!(l_off, main);

        let settings_zero = SpectralSettings {
            enabled: true,
            depth: 0.0,
            ..Default::default()
        };
        let [l_zero, _] = run_engine(&mut engine, &main, &trig, &settings_zero, &[128]);
        assert_eq!(l_zero, main);
    }

    #[test]
    fn linear_phase_unity_reconstruction_at_exact_latency() {
        let mut engine = SpectralEngine::default();
        engine.prepare(FS);
        engine.set_initial_mode(SpectralMode::LinearPhase);
        assert_eq!(engine.latency_samples(), LP_LATENCY as u32);

        // Broadband multi-sine + irregular buffer sizes (mimicking FL Studio).
        let n = 16_384;
        let main: Vec<f32> = (0..n)
            .map(|i| {
                let t = i as f64 / FS;
                0.35 * (2.0 * std::f64::consts::PI * 220.0 * t).sin() as f32
                    + 0.25 * (2.0 * std::f64::consts::PI * 1350.0 * t).sin() as f32
                    + 0.20 * (2.0 * std::f64::consts::PI * 6200.0 * t).sin() as f32
            })
            .collect();
        let silence = vec![0.0f32; n];
        let settings = SpectralSettings {
            enabled: true,
            mode: SpectralMode::LinearPhase,
            depth: 80.0,
            threshold_db: -12.0,
            ..Default::default()
        };

        let [l, r] = run_engine(&mut engine, &main, &silence, &settings, &[73, 199, 511, 17, 640]);
        let start = LP_LATENCY + 2048;
        let mut max_err = 0.0f32;
        for i in start..n {
            max_err = max_err.max((l[i] - main[i - LP_LATENCY]).abs());
            max_err = max_err.max((r[i] - main[i - LP_LATENCY]).abs());
        }
        assert!(max_err < 1e-4, "LinearPhase reconstruction max error = {max_err}");
    }

    #[test]
    fn both_modes_duck_targeted_frequency_and_preserve_distant_bands() {
        for mode in [SpectralMode::ZeroLatency, SpectralMode::LinearPhase] {
            let mut engine = SpectralEngine::default();
            engine.prepare(FS);
            engine.set_initial_mode(mode);

            let n = 48_000;
            let main_1k = sine(1000.0, 0.5, n);
            let main_100 = sine(100.0, 0.5, n);
            let trig_1k = sine(1000.0, 0.7, n);
            let main: Vec<f32> = main_1k.iter().zip(&main_100).map(|(a, b)| a + b).collect();

            let settings = SpectralSettings {
                enabled: true,
                mode,
                depth: 85.0,
                sharpness: 60.0,
                threshold_db: -30.0,
                attack_s: 0.005,
                release_s: 0.080,
                ..Default::default()
            };

            let [out, _] = run_engine(&mut engine, &main, &trig_1k, &settings, &[256]);
            let tail = &out[24_000..];
            // Measure 1000 Hz vs 100 Hz energy via DFT correlation.
            let tone_db = |f: f64| -> f64 {
                let (mut re, mut im) = (0.0, 0.0);
                for (k, &s) in tail.iter().enumerate() {
                    let ph = 2.0 * std::f64::consts::PI * f * k as f64 / FS;
                    re += s as f64 * ph.cos();
                    im += s as f64 * ph.sin();
                }
                let amp = 2.0 * (re * re + im * im).sqrt() / tail.len() as f64;
                20.0 * (amp / 0.5).log10()
            };

            let cut_1k = tone_db(1000.0);
            let cut_100 = tone_db(100.0);
            assert!(cut_1k < -4.0, "{mode:?}: expected >= 4 dB duck at 1 kHz, got {cut_1k:.2} dB");
            assert!(cut_100.abs() < 1.0, "{mode:?}: 100 Hz should stay untouched, got {cut_100:.2} dB");
        }
    }

    #[test]
    fn sharpness_increases_narrow_peak_selectivity() {
        for mode in [SpectralMode::ZeroLatency, SpectralMode::LinearPhase] {
            let n = 48_000;
            let main = sine(1000.0, 0.5, n);
            // Broadband noise + strong narrow 1 kHz spike.
            let trig: Vec<f32> = (0..n)
                .map(|i| {
                    let t = i as f64 / FS;
                    let broad = 0.08 * (2.0 * std::f64::consts::PI * 600.0 * t).sin() as f32
                        + 0.08 * (2.0 * std::f64::consts::PI * 1500.0 * t).sin() as f32;
                    let spike = 0.5 * (2.0 * std::f64::consts::PI * 1000.0 * t).sin() as f32;
                    broad + spike
                })
                .collect();

            let measure = |sharpness: f32| -> f64 {
                let mut engine = SpectralEngine::default();
                engine.prepare(FS);
                engine.set_initial_mode(mode);
                let settings = SpectralSettings {
                    enabled: true,
                    mode,
                    depth: 80.0,
                    sharpness,
                    threshold_db: -15.0,
                    ..Default::default()
                };
                let [out, _] = run_engine(&mut engine, &main, &trig, &settings, &[256]);
                20.0 * (rms(&out[24_000..]) / rms(&main[24_000..])).log10()
            };

            let broad_cut = measure(0.0);
            let sharp_cut = measure(100.0);
            assert!(
                sharp_cut < broad_cut - 1.5,
                "{mode:?}: high sharpness should duck protruding 1 kHz spike deeper: broad={broad_cut:.2}, sharp={sharp_cut:.2}"
            );
        }
    }

    #[test]
    fn linear_phase_delta_nulls_when_no_cut_and_isolates_cut_when_active() {
        let mut engine = SpectralEngine::default();
        engine.prepare(FS);
        engine.set_initial_mode(SpectralMode::LinearPhase);

        let n = 24_000;
        let main = sine(1000.0, 0.5, n);
        let silence = vec![0.0f32; n];
        let settings_flat = SpectralSettings {
            enabled: true,
            mode: SpectralMode::LinearPhase,
            depth: 80.0,
            threshold_db: -10.0,
            delta: true,
            ..Default::default()
        };
        let [out_flat, _] = run_engine(&mut engine, &main, &silence, &settings_flat, &[256]);
        let null_rms = rms(&out_flat[LP_LATENCY + 2048..]);
        assert!(null_rms < 1e-4, "Delta with no cut should null, got {null_rms}");

        let trig = sine(1000.0, 0.7, n);
        let settings_cut = SpectralSettings {
            threshold_db: -30.0,
            ..settings_flat
        };
        let [out_cut, _] = run_engine(&mut engine, &main, &trig, &settings_cut, &[256]);
        let cut_rms = rms(&out_cut[12_000..]);
        assert!(cut_rms > 0.1, "Delta with active cut should output carved signal, got {cut_rms}");
    }

    #[test]
    fn ms_balance_ducks_only_mid_when_set_to_mid() {
        for mode in [SpectralMode::ZeroLatency, SpectralMode::LinearPhase] {
            let mut engine = SpectralEngine::default();
            engine.prepare(FS);
            engine.set_initial_mode(mode);

            let n = 36_000;
            // Side signal: L = +x, R = -x; Mid signal = 0 (actually test L+R mid + L-R side).
            let mid_tone = sine(1000.0, 0.4, n);
            let side_tone = sine(2500.0, 0.4, n);
            let mut l: Vec<f32> = mid_tone.iter().zip(&side_tone).map(|(m, s)| m + s).collect();
            let mut r: Vec<f32> = mid_tone.iter().zip(&side_tone).map(|(m, s)| m - s).collect();
            let trig = sine(1000.0, 0.7, n);

            let settings = SpectralSettings {
                enabled: true,
                mode,
                stereo_mode: SpectralStereo::MidSide,
                balance: -100.0, // Mid only
                stereo_link: 0.0,
                depth: 90.0,
                threshold_db: -30.0,
                ..Default::default()
            };

            let mut pos = 0;
            while pos < n {
                let end = (pos + 256).min(n);
                engine.process(
                    &mut l[pos..end],
                    Some(&mut r[pos..end]),
                    &trig[pos..end],
                    &trig[pos..end],
                    &settings,
                );
                pos = end;
            }
            let tail = 24_000..n;
            let out_mid: Vec<f32> = tail.clone().map(|i| (l[i] + r[i]) * 0.5).collect();
            let out_side: Vec<f32> = tail.clone().map(|i| (l[i] - r[i]) * 0.5).collect();
            let mid_db = 20.0 * (rms(&out_mid) / rms(&mid_tone[tail.clone()])).log10();
            let side_db = 20.0 * (rms(&out_side) / rms(&side_tone[tail])).log10();
            assert!(mid_db < -3.0, "{mode:?}: Mid should be ducked, got {mid_db:.2} dB");
            assert!(side_db.abs() < 0.2, "{mode:?}: Side should be untouched, got {side_db:.2} dB");
        }
    }

    #[test]
    fn mode_switch_completes_smoothly_and_updates_latency() {
        let mut engine = SpectralEngine::default();
        engine.prepare(FS);
        assert_eq!(engine.latency_samples(), 0);

        let n = 4096;
        let main = sine(1000.0, 0.3, n);
        let trig = sine(1000.0, 0.5, n);
        let mut settings = SpectralSettings {
            enabled: true,
            mode: SpectralMode::LinearPhase,
            ..Default::default()
        };

        let [l, _] = run_engine(&mut engine, &main, &trig, &settings, &[256]);
        assert_eq!(engine.latency_samples(), LP_LATENCY as u32);
        assert!(l.iter().all(|s| s.is_finite() && s.abs() < 1.5));

        settings.mode = SpectralMode::ZeroLatency;
        let [l2, _] = run_engine(&mut engine, &main, &trig, &settings, &[256]);
        assert_eq!(engine.latency_samples(), 0);
        assert!(l2.iter().all(|s| s.is_finite() && s.abs() < 1.5));
    }

    #[test]
    fn weight_eq_boost_increases_ducking_and_cut_suppresses_it() {
        use craft_dsp::filter::Shape;
        for mode in [SpectralMode::ZeroLatency, SpectralMode::LinearPhase] {
            let n = 36_000;
            let main = sine(1000.0, 0.5, n);
            let trig = sine(1000.0, 0.35, n);

            let run_with_gain = |gain_db: f64| -> f64 {
                let mut engine = SpectralEngine::default();
                engine.prepare(FS);
                engine.set_initial_mode(mode);
                let mut weight_bands = [None; NUM_BANDS];
                weight_bands[0] = Some(WeightBandSpec {
                    design: BandDesign {
                        shape: Shape::Bell,
                        freq: 1000.0,
                        gain_db,
                        q: 1.0,
                        slope_db: 12.0,
                    },
                    placement: WeightPlacement::Stereo,
                });
                let settings = SpectralSettings {
                    enabled: true,
                    mode,
                    depth: 80.0,
                    sharpness: 30.0,
                    threshold_db: -18.0,
                    weight_bands,
                    ..Default::default()
                };
                let [out, _] = run_engine(&mut engine, &main, &trig, &settings, &[256]);
                20.0 * (rms(&out[24_000..]) / rms(&main[24_000..])).log10()
            };

            let boosted = run_with_gain(15.0);
            let flat = run_with_gain(0.0);
            let cut = run_with_gain(-24.0);
            assert!(
                boosted < flat - 2.0,
                "{mode:?}: +15 dB weighting boost should duck deeper: boosted={boosted:.2}, flat={flat:.2}"
            );
            assert!(
                cut.abs() < 0.2,
                "{mode:?}: -24 dB weighting cut should suppress ducking: cut={cut:.2}"
            );
        }
    }

    #[test]
    fn weight_eq_mid_side_placement_targets_individual_channels() {
        use craft_dsp::filter::Shape;
        for mode in [SpectralMode::ZeroLatency, SpectralMode::LinearPhase] {
            let mut engine = SpectralEngine::default();
            engine.prepare(FS);
            engine.set_initial_mode(mode);

            let n = 36_000;
            let mid_tone = sine(1000.0, 0.4, n);
            let side_tone = sine(1000.0, 0.4, n);
            let mut l: Vec<f32> = mid_tone.iter().zip(&side_tone).map(|(m, s)| m + s).collect();
            let mut r: Vec<f32> = mid_tone.iter().zip(&side_tone).map(|(m, s)| m - s).collect();
            let trig = sine(1000.0, 0.35, n);

            let mut weight_bands = [None; NUM_BANDS];
            // Boost Mid sensitivity and suppress Side sensitivity even with stereo_link = 100%
            weight_bands[0] = Some(WeightBandSpec {
                design: BandDesign {
                    shape: Shape::Bell,
                    freq: 1000.0,
                    gain_db: 15.0,
                    q: 1.0,
                    slope_db: 12.0,
                },
                placement: WeightPlacement::Mid,
            });
            weight_bands[1] = Some(WeightBandSpec {
                design: BandDesign {
                    shape: Shape::Bell,
                    freq: 1000.0,
                    gain_db: -24.0,
                    q: 1.0,
                    slope_db: 12.0,
                },
                placement: WeightPlacement::Side,
            });
            let settings = SpectralSettings {
                enabled: true,
                mode,
                stereo_mode: SpectralStereo::MidSide,
                stereo_link: 100.0,
                depth: 80.0,
                threshold_db: -18.0,
                weight_bands,
                ..Default::default()
            };

            let mut pos = 0;
            while pos < n {
                let end = (pos + 256).min(n);
                engine.process(
                    &mut l[pos..end],
                    Some(&mut r[pos..end]),
                    &trig[pos..end],
                    &trig[pos..end],
                    &settings,
                );
                pos = end;
            }
            let tail = 24_000..n;
            let out_mid: Vec<f32> = tail.clone().map(|i| (l[i] + r[i]) * 0.5).collect();
            let out_side: Vec<f32> = tail.clone().map(|i| (l[i] - r[i]) * 0.5).collect();
            let mid_db = 20.0 * (rms(&out_mid) / rms(&mid_tone[tail.clone()])).log10();
            let side_db = 20.0 * (rms(&out_side) / rms(&side_tone[tail])).log10();
            assert!(mid_db < -3.0, "{mode:?}: Mid should be ducked, got {mid_db:.2} dB");
            assert!(side_db.abs() < 0.25, "{mode:?}: Side should stay flat, got {side_db:.2} dB");
        }
    }
}
