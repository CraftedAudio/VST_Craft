//! The Dynamics module: up to four bands, each with a compressor and a limiter stage.
//!
//! Ratios below 1:1 turn the stages around: the compressor then raises signals *below* its
//! threshold (upward compression, `0.1:1` is the strongest), the limiter raises signals *above*
//! its threshold (upward expansion, `0.4:1` the strongest). The limiter works on the level after
//! the compressor, like two units in series, with its own (usually faster) timing.
//!
//! Detection is per band and stereo-linked within a channel set; the detection filter
//! (high-pass or tilt) shapes what the detector hears. Look-ahead delays the audio against the
//! detector. Adaptive release shortens the release for transient material and lengthens it for
//! sustained material. Auto gain matches each band's long-term output level to its input.

use crate::channels::{ChannelMode, Router};
use crate::crossover::{band_buffers, Crossover, CrossoverSettings, MAX_BANDS};
use crate::util::{coef, db_to_gain, gain_to_db, MAX_BLOCK};
use craft_dsp::filter::{design_band, BandDesign, BiquadState, Shape, Sos, MAX_SECTIONS};

pub const MAX_LOOKAHEAD_MS: f32 = 10.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Detection {
    #[default]
    Peak,
    Envelope,
    Rms,
}

#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub enum DetectionFilter {
    #[default]
    None,
    HighPass { freq: f32, slope: f32 },
    /// Tilt in dB/oct around 1 kHz (positive: the detector hears more highs).
    Tilt { amount: f32 },
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Stage {
    pub threshold: f32,
    pub ratio: f32,
    pub attack_ms: f32,
    pub release_ms: f32,
    pub knee: f32,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DynBand {
    pub on: bool,
    pub comp: Stage,
    pub limit: Stage,
    /// Dry share, 0..1.
    pub parallel: f32,
    pub gain: f32,
}

impl Default for DynBand {
    fn default() -> Self {
        Self {
            on: true,
            comp: Stage { threshold: 0.0, ratio: 2.0, attack_ms: 20.0, release_ms: 150.0, knee: 6.0 },
            limit: Stage { threshold: 0.0, ratio: 10.0, attack_ms: 2.0, release_ms: 80.0, knee: 0.0 },
            parallel: 0.0,
            gain: 0.0,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DynamicsSettings {
    pub mode: ChannelMode,
    pub crossover: CrossoverSettings,
    pub lanes: [[DynBand; MAX_BANDS]; 2],
    pub lane_on: [bool; 2],
    pub solo_lane: Option<usize>,
    pub band_solo: Option<usize>,
    pub detection: Detection,
    pub filter: DetectionFilter,
    /// Hear the filtered detector signal.
    pub filter_solo: bool,
    pub lookahead_ms: f32,
    pub auto_gain: bool,
    pub adaptive_release: bool,
    pub global_gain: f32,
}

impl Default for DynamicsSettings {
    fn default() -> Self {
        Self {
            mode: ChannelMode::Stereo,
            crossover: CrossoverSettings::default(),
            lanes: [[DynBand::default(); MAX_BANDS]; 2],
            lane_on: [true; 2],
            solo_lane: None,
            band_solo: None,
            detection: Detection::Peak,
            filter: DetectionFilter::None,
            filter_solo: false,
            lookahead_ms: 0.0,
            auto_gain: false,
            adaptive_release: false,
            global_gain: 0.0,
        }
    }
}

const MAX_UPWARD_DB: f32 = 24.0;
const MAX_EXPAND_DB: f32 = 12.0;

/// Gain change (dB) of the compressor stage for a detector level.
pub fn comp_gain(s: &Stage, level: f32) -> f32 {
    let knee = s.knee.max(0.0);
    if s.ratio >= 1.0 {
        let slope = 1.0 / s.ratio - 1.0;
        let over = level - s.threshold;
        if knee > 0.0 && over.abs() * 2.0 <= knee {
            slope * (over + knee / 2.0).powi(2) / (2.0 * knee)
        } else if over > 0.0 {
            slope * over
        } else {
            0.0
        }
    } else {
        // Upward compression: below the threshold, pulled toward it
        let slope = 1.0 - s.ratio.max(0.05);
        let under = s.threshold - level;
        let g = if knee > 0.0 && under.abs() * 2.0 <= knee {
            slope * (under + knee / 2.0).powi(2) / (2.0 * knee)
        } else if under > 0.0 {
            slope * under
        } else {
            0.0
        };
        // Silence stays silent
        let fade = ((level + 80.0) / 20.0).clamp(0.0, 1.0);
        g.min(MAX_UPWARD_DB) * fade
    }
}

/// Gain change (dB) of the limiter stage.
pub fn limit_gain(s: &Stage, level: f32) -> f32 {
    let knee = s.knee.max(0.0);
    let slope = if s.ratio >= 1.0 { 1.0 / s.ratio - 1.0 } else { 1.0 / s.ratio.max(0.1) - 1.0 };
    let over = level - s.threshold;
    let g = if knee > 0.0 && over.abs() * 2.0 <= knee {
        slope * (over + knee / 2.0).powi(2) / (2.0 * knee)
    } else if over > 0.0 {
        slope * over
    } else {
        0.0
    };
    g.min(MAX_EXPAND_DB)
}

/// The static curve of a band: output level for an input level.
pub fn static_curve(b: &DynBand, input: f32) -> f32 {
    let c = comp_gain(&b.comp, input);
    let l = limit_gain(&b.limit, input + c);
    input + c + l
}

#[derive(Clone, Copy, Default)]
struct BandState {
    det_filter: [[BiquadState; MAX_SECTIONS]; 2],
    env: f32,
    ms: f32,
    pk: f32,
    crest_peak: f32,
    crest_rms: f32,
    comp: f32,
    limit: f32,
    in_power: f32,
    out_power: f32,
    makeup: f32,
}

/// Live values per band for the meters.
#[derive(Debug, Clone, Copy, Default)]
pub struct BandMeter {
    pub level_db: f32,
    pub gain_db: f32,
    pub makeup_db: f32,
}

pub struct Dynamics {
    sr: f32,
    settings: DynamicsSettings,
    router: Router,
    xover: [Crossover; 2],
    bands: [[Vec<f32>; 2]; MAX_BANDS],
    state: [[BandState; MAX_BANDS]; 2],
    det_sos: Sos,
    det_key: Option<DetectionFilter>,
    delay: [Vec<Vec<f32>>; 2],
    delay_pos: usize,
    lookahead: usize,
    max_lookahead: usize,
    pub meters: [[BandMeter; MAX_BANDS]; 2],
    c_rms: f32,
    c_env: f32,
    c_peak: f32,
    c_crest: f32,
    c_auto: f32,
}

impl Dynamics {
    pub fn new(sample_rate: f32) -> Self {
        let max_lookahead = (MAX_LOOKAHEAD_MS * 0.001 * sample_rate).ceil() as usize + 1;
        let line = || vec![vec![0.0f32; max_lookahead + 1]; MAX_BANDS * 2];
        Self {
            sr: sample_rate,
            settings: DynamicsSettings::default(),
            router: Router::new(sample_rate),
            xover: [Crossover::new(sample_rate), Crossover::new(sample_rate)],
            bands: band_buffers(),
            state: [[BandState::default(); MAX_BANDS]; 2],
            det_sos: Sos::identity(),
            det_key: None,
            delay: [line(), line()],
            delay_pos: 0,
            lookahead: 0,
            max_lookahead,
            meters: [[BandMeter::default(); MAX_BANDS]; 2],
            c_rms: coef(10.0, sample_rate),
            c_env: coef(4.0, sample_rate),
            c_peak: coef(25.0, sample_rate),
            c_crest: coef(300.0, sample_rate),
            c_auto: coef(2000.0, sample_rate),
        }
    }

    pub fn latency(&self) -> usize {
        self.lookahead + self.xover[0].latency()
    }

    /// Latency for given settings (before they are applied).
    pub fn latency_for(&self, s: &DynamicsSettings) -> usize {
        let la = ((s.lookahead_ms.clamp(0.0, MAX_LOOKAHEAD_MS) * 0.001 * self.sr).round() as usize).min(self.max_lookahead);
        la + self.xover[0].latency_for(s.crossover.kind)
    }

    pub fn crossover(&self) -> &Crossover {
        &self.xover[0]
    }

    pub fn reset(&mut self) {
        self.router.reset();
        self.xover.iter_mut().for_each(Crossover::reset);
        self.state = [[BandState::default(); MAX_BANDS]; 2];
        for lane in &mut self.delay {
            lane.iter_mut().for_each(|d| d.fill(0.0));
        }
    }

    pub fn set(&mut self, s: &DynamicsSettings) {
        if s.mode != self.settings.mode {
            self.reset();
        }
        for x in &mut self.xover {
            x.set(&s.crossover);
        }
        let la = ((s.lookahead_ms.clamp(0.0, MAX_LOOKAHEAD_MS) * 0.001 * self.sr).round() as usize).min(self.max_lookahead);
        if la != self.lookahead {
            self.lookahead = la;
            for lane in &mut self.delay {
                lane.iter_mut().for_each(|d| d.fill(0.0));
            }
        }
        if self.det_key != Some(s.filter) {
            self.det_sos = Sos::identity();
            let sr = self.sr as f64;
            match s.filter {
                DetectionFilter::None => {}
                DetectionFilter::HighPass { freq, slope } => {
                    design_band(&BandDesign { shape: Shape::LowCut, freq: freq as f64, gain_db: 0.0, q: 1.0, slope_db: slope.clamp(6.0, 48.0) as f64 }, sr, &mut self.det_sos);
                }
                DetectionFilter::Tilt { amount } => {
                    // amount dB/oct over the 5 octaves either side of 1 kHz
                    design_band(&BandDesign { shape: Shape::FlatTilt, freq: 1000.0, gain_db: (amount * 5.0) as f64, q: 1.0, slope_db: 6.0 }, sr, &mut self.det_sos);
                }
            }
            self.det_key = Some(s.filter);
        }
        self.settings = *s;
    }

    pub fn process(&mut self, l: &mut [f32], r: &mut [f32]) {
        let n = l.len().min(MAX_BLOCK);
        let s = self.settings;
        let sr = self.sr;
        self.router.split(s.mode, &l[..n], &r[..n]);
        let chans = s.mode.lane_channels();
        let nb = s.crossover.bands.clamp(1, MAX_BANDS);
        let la = self.lookahead;
        let dlen = self.max_lookahead + 1;
        let global = db_to_gain(s.global_gain);

        for lane in 0..s.mode.lanes() {
            let [a, b] = self.router.lane(lane);
            self.xover[lane].split(&a[..n], &b[..n], &mut self.bands);
            a[..n].fill(0.0);
            b[..n].fill(0.0);
            let lane_active = s.lane_on[lane];
            for band in 0..nb {
                let p = s.lanes[lane][band];
                let st = &mut self.state[lane][band];
                let active = lane_active && p.on;
                let ca = coef(p.comp.attack_ms.max(0.01), sr);
                let la_c = coef(p.limit.attack_ms.max(0.01), sr);
                let mut level_max = -150.0f32;
                let mut gain_min = 0.0f32;
                for i in 0..n {
                    let x0 = self.bands[band][0][i];
                    let x1 = if chans == 2 { self.bands[band][1][i] } else { x0 };
                    // Detector input, through the detection filter
                    let (d0, d1) = if self.det_sos.is_empty() {
                        (x0, x1)
                    } else {
                        let [f0, f1] = &mut st.det_filter;
                        let d0 = self.det_sos.process(f0, x0 as f64) as f32;
                        let d1 = if chans == 2 { self.det_sos.process(f1, x1 as f64) as f32 } else { d0 };
                        (d0, d1)
                    };
                    if s.filter_solo {
                        // Hear the detector, aligned with the normal output
                        let pos = self.delay_pos + i;
                        let (w, rd) = (pos % dlen, (pos + dlen - la) % dlen);
                        let line0 = &mut self.delay[lane][band * 2];
                        line0[w] = d0;
                        self.bands[band][0][i] = line0[rd];
                        let line1 = &mut self.delay[lane][band * 2 + 1];
                        line1[w] = d1;
                        self.bands[band][1][i] = line1[rd];
                        continue;
                    }
                    let peak = d0.abs().max(d1.abs());
                    st.ms += (peak * peak - st.ms) * self.c_rms;
                    st.env += (peak - st.env) * self.c_env;
                    // Peak: instant rise, a short decay that bridges the gaps between waveform peaks
                    st.pk = peak.max(st.pk - st.pk * self.c_peak);
                    let level = match s.detection {
                        Detection::Peak => gain_to_db(st.pk),
                        // A sine's average absolute value is 0.637 of its peak
                        Detection::Envelope => gain_to_db(st.env * 1.5708),
                        Detection::Rms => 10.0 * (st.ms + 1e-20).log10() + 3.01,
                    };
                    level_max = level_max.max(level);

                    // Crest factor for adaptive release
                    let rel_scale = if s.adaptive_release {
                        st.crest_peak = (st.crest_peak - st.crest_peak * self.c_crest).max(peak);
                        st.crest_rms += (peak * peak - st.crest_rms) * self.c_crest;
                        let crest = gain_to_db(st.crest_peak) - 10.0 * (st.crest_rms + 1e-20).log10();
                        // Around 12 dB crest is neutral; transients (higher) release faster
                        2f32.powf(((12.0 - crest) / 6.0).clamp(-1.0, 1.0))
                    } else {
                        1.0
                    };
                    let cr = coef((p.comp.release_ms * rel_scale).max(1.0), sr);
                    let lr = coef((p.limit.release_ms * rel_scale).max(1.0), sr);

                    let ct = comp_gain(&p.comp, level);
                    // Attack when the gain change grows in magnitude
                    let c = if ct.abs() > st.comp.abs() { ca } else { cr };
                    st.comp += (ct - st.comp) * c;
                    let lt = limit_gain(&p.limit, level + st.comp);
                    let c = if lt.abs() > st.limit.abs() { la_c } else { lr };
                    st.limit += (lt - st.limit) * c;
                    let g = st.comp + st.limit;
                    if g.abs() > gain_min.abs() {
                        gain_min = g;
                    }

                    // Audio, delayed by the look-ahead
                    let pos = self.delay_pos + i;
                    let w = pos % dlen;
                    let rd = (pos + dlen - la) % dlen;
                    let line0 = &mut self.delay[lane][band * 2];
                    line0[w] = x0;
                    let y0 = line0[rd];
                    let line1 = &mut self.delay[lane][band * 2 + 1];
                    line1[w] = x1;
                    let y1 = line1[rd];

                    let (o0, o1) = if active {
                        let wet = db_to_gain(g + st.makeup + p.gain);
                        let dry = p.parallel.clamp(0.0, 1.0);
                        let mix = |y: f32| y * wet * (1.0 - dry) + y * dry * db_to_gain(p.gain);
                        (mix(y0), mix(y1))
                    } else {
                        (y0, y1)
                    };
                    if s.auto_gain && active {
                        st.in_power += (y0 * y0 + y1 * y1 - st.in_power) * self.c_auto;
                        st.out_power += (o0 * o0 + o1 * o1 - st.out_power) * self.c_auto;
                    }
                    self.bands[band][0][i] = o0;
                    self.bands[band][1][i] = o1;
                }
                // Auto gain: follow the long-term difference (excluding the band gain itself)
                if s.auto_gain && active && st.in_power > 1e-9 {
                    let diff = 10.0 * ((st.in_power + 1e-20) / (st.out_power + 1e-20)).log10() + p.gain;
                    st.makeup = (st.makeup + diff * 0.02).clamp(-24.0, 24.0);
                } else if !s.auto_gain {
                    st.makeup = 0.0;
                }
                self.meters[lane][band] = BandMeter { level_db: level_max, gain_db: gain_min, makeup_db: st.makeup };
            }
            // Sum the bands (or the soloed one)
            for band in 0..nb {
                if s.band_solo.is_some_and(|b| b != band) {
                    continue;
                }
                for i in 0..n {
                    a[i] += self.bands[band][0][i] * global;
                    if chans == 2 {
                        b[i] += self.bands[band][1][i] * global;
                    }
                }
            }
        }
        self.delay_pos = (self.delay_pos + n) % dlen;
        self.router.merge(&mut l[..n], &mut r[..n], s.solo_lane);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::crossover::CrossoverType;

    const SR: f32 = 48_000.0;

    fn run(d: &mut Dynamics, freq: f32, amp: f32) -> f32 {
        d.reset();
        let total = 48_000 * 2;
        let lat = d.latency();
        let input: Vec<f32> = (0..total).map(|i| amp * (2.0 * std::f32::consts::PI * freq * i as f32 / SR).sin()).collect();
        let (mut l, mut r) = (input.clone(), input.clone());
        let mut start = 0;
        while start < total {
            let end = (start + MAX_BLOCK).min(total);
            d.process(&mut l[start..end], &mut r[start..end]);
            start = end;
        }
        let from = total - 12_000;
        let po = l[from..].iter().fold(0.0f32, |m, v| m.max(v.abs()));
        let pi = input[from - lat..total - lat].iter().fold(0.0f32, |m, v| m.max(v.abs()));
        20.0 * (po / pi).log10()
    }

    #[test]
    fn curves() {
        let s = Stage { threshold: -20.0, ratio: 4.0, attack_ms: 1.0, release_ms: 1.0, knee: 0.0 };
        assert!((comp_gain(&s, -10.0) + 7.5).abs() < 1e-4);
        let up = Stage { ratio: 0.5, ..s };
        assert!((comp_gain(&up, -30.0) - 5.0).abs() < 1e-4);
        assert_eq!(comp_gain(&up, -10.0), 0.0);
        let exp = Stage { threshold: -20.0, ratio: 0.5, ..s };
        assert!((limit_gain(&exp, -10.0) - 10.0).abs() < 1e-4);
    }

    #[test]
    fn compresses_and_limits() {
        let mut d = Dynamics::new(SR);
        let mut s = DynamicsSettings::default();
        s.lanes[0][0].comp = Stage { threshold: -20.0, ratio: 4.0, attack_ms: 5.0, release_ms: 50.0, knee: 0.0 };
        s.lanes[0][0].limit = Stage { threshold: -12.0, ratio: 30.0, attack_ms: 1.0, release_ms: 50.0, knee: 0.0 };
        d.set(&s);
        // 0 dBFS: compressor brings it to -15, the limiter holds that near -12... compressor
        // output (-15) is under the limiter: total -15 dB
        let g = run(&mut d, 1000.0, 1.0);
        assert!((g + 15.0).abs() < 1.0, "{g}");
        // Quiet signals pass
        assert!(run(&mut d, 1000.0, 0.01).abs() < 0.2);
    }

    #[test]
    fn multiband_only_touches_its_band() {
        let mut d = Dynamics::new(SR);
        let mut s = DynamicsSettings::default();
        s.crossover = CrossoverSettings { kind: CrossoverType::Analog, bands: 2, freqs: [500.0, 2000.0, 8000.0], q: 1.0 };
        s.lanes[0][1].comp = Stage { threshold: -30.0, ratio: 10.0, attack_ms: 2.0, release_ms: 50.0, knee: 0.0 };
        d.set(&s);
        assert!(run(&mut d, 100.0, 0.5).abs() < 0.3);
        assert!(run(&mut d, 4000.0, 0.5) < -10.0);
    }

    #[test]
    fn lookahead_reports_latency() {
        let mut d = Dynamics::new(SR);
        let s = DynamicsSettings { lookahead_ms: 5.0, ..Default::default() };
        d.set(&s);
        assert_eq!(d.latency(), 240);
        // Unity processing with the delay
        assert!(run(&mut d, 1000.0, 0.1).abs() < 0.1);
    }
}
