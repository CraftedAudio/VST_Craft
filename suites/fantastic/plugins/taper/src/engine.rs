//! The compressor signal path, independent of the plugin API so it can be tested directly.

use crate::character::Saturator;
use crate::dynamics::{
    auto_gain_db, static_gain, Coefs, Curve, Detector, Settings, StyleModel, TTM_CROSSOVERS,
};
use crate::params::{CharacterMode, LinkMode, Routing, TriggerInput};
use crate::sidechain::{PulseGenerator, SideChainEq};
use craft_dsp::dsp::DelayLine;
use craft_dsp::filter::ThreeBandSplit;
use craft_dsp::oversampling::{latency_for_stages, Oversampler, MAX_STAGES};

/// Settings that change at most once per processing block.
#[derive(Debug, Clone, Copy)]
pub struct BlockSettings {
    pub model: StyleModel,
    pub dynamics: Settings,
    pub coefs: Coefs,
    pub auto_threshold: bool,
    /// Stereo link, 0..200 %.
    pub link: f32,
    pub link_mode: LinkMode,
    pub trigger: TriggerInput,
    pub character: CharacterMode,
    pub drive_db: f32,
    pub routing: Routing,
    pub auto_gain: bool,
    pub audition_trigger: bool,
    pub audition_sidechain: bool,
    pub sync_period_beats: f64,
    pub sync_length: f64,
    pub beats_per_sample: f64,
    pub lookahead_samples: usize,
}

/// Smoothed per-sample values.
#[derive(Debug, Clone, Copy)]
pub struct SampleGains {
    pub input: f32,
    pub input_pan: f32,
    pub sidechain: f32,
    pub wet_db: f32,
    pub wet_pan: f32,
    /// Linear dry gain (0 when off).
    pub dry: f32,
    /// 0..2 (0..200 %).
    pub mix: f32,
    pub output: f32,
    pub output_pan: f32,
}

impl Default for SampleGains {
    fn default() -> Self {
        Self {
            input: 1.0,
            input_pan: 0.0,
            sidechain: 1.0,
            wet_db: 0.0,
            wet_pan: 0.0,
            dry: 0.0,
            mix: 1.0,
            output: 1.0,
            output_pan: 0.0,
        }
    }
}

/// What the meters need from one sample.
#[derive(Debug, Clone, Copy, Default)]
pub struct SampleMeters {
    pub input: [f32; 2],
    /// Gain change of the most compressed detector, in dB.
    pub gain_db: f32,
    pub detector_db: f32,
    /// The trigger signal (mono), for the side chain analyzer.
    pub sidechain: f32,
}

fn balance(pan: f32) -> (f32, f32) {
    ((1.0 - pan).min(1.0), (1.0 + pan).min(1.0))
}

#[inline]
fn db_to_gain(db: f32) -> f32 {
    10f32.powf(db / 20.0)
}

pub struct Engine {
    sample_rate: f32,
    stereo: bool,
    max_lookahead: usize,
    os_stages: usize,

    sc_eq: SideChainEq,
    pulse: PulseGenerator,
    sc_delay: [DelayLine; 2],
    audio_delay: [DelayLine; 2],
    dry_delay: [DelayLine; 2],
    bypass_delay: [DelayLine; 2],

    detectors: [Detector; 2],
    ttm_detectors: [[Detector; 3]; 2],
    ttm_audio: [ThreeBandSplit; 2],
    ttm_sidechain: [ThreeBandSplit; 2],

    oversamplers: [Oversampler; 2],
    saturators: [Saturator; 2],
    prev_gain: [f32; 2],
    last_out: [f32; 2],
}

impl Engine {
    pub fn new(sample_rate: f32, stereo: bool) -> Self {
        let cap = (sample_rate * crate::params::MAX_LOOKAHEAD_MS / 1000.0) as usize + 1;
        let total_cap = cap + latency_for_stages(MAX_STAGES) + 1;
        let split = || ThreeBandSplit::new(TTM_CROSSOVERS.0, TTM_CROSSOVERS.1, sample_rate as f64);
        Self {
            sample_rate,
            stereo,
            max_lookahead: 0,
            os_stages: 0,
            sc_eq: SideChainEq::default(),
            pulse: PulseGenerator::default(),
            sc_delay: std::array::from_fn(|_| DelayLine::new(cap)),
            audio_delay: std::array::from_fn(|_| DelayLine::new(cap)),
            dry_delay: std::array::from_fn(|_| DelayLine::new(total_cap)),
            bypass_delay: std::array::from_fn(|_| DelayLine::new(total_cap)),
            detectors: Default::default(),
            ttm_detectors: Default::default(),
            ttm_audio: [split(), split()],
            ttm_sidechain: [split(), split()],
            oversamplers: Default::default(),
            saturators: Default::default(),
            prev_gain: [1.0; 2],
            last_out: [0.0; 2],
        }
    }

    pub fn reset(&mut self) {
        self.sc_eq.reset();
        for d in self
            .sc_delay
            .iter_mut()
            .chain(&mut self.audio_delay)
            .chain(&mut self.dry_delay)
            .chain(&mut self.bypass_delay)
        {
            d.reset();
        }
        self.detectors.iter_mut().for_each(Detector::reset);
        self.ttm_detectors
            .iter_mut()
            .flatten()
            .for_each(Detector::reset);
        self.ttm_audio.iter_mut().for_each(ThreeBandSplit::reset);
        self.ttm_sidechain.iter_mut().for_each(ThreeBandSplit::reset);
        self.oversamplers.iter_mut().for_each(Oversampler::reset);
        self.saturators.iter_mut().for_each(Saturator::reset);
        self.prev_gain = [1.0; 2];
        self.last_out = [0.0; 2];
    }

    /// Sets the latency-affecting configuration. Returns the total latency in samples.
    pub fn configure_latency(&mut self, max_lookahead: usize, os_stages: usize) -> usize {
        self.max_lookahead = max_lookahead;
        if os_stages != self.os_stages {
            self.os_stages = os_stages;
            self.oversamplers.iter_mut().for_each(|o| o.set_stages(os_stages));
        }
        for d in &mut self.audio_delay {
            d.set_delay(max_lookahead);
        }
        let total = self.latency();
        for d in self.dry_delay.iter_mut().chain(&mut self.bypass_delay) {
            d.set_delay(total);
        }
        total
    }

    pub fn latency(&self) -> usize {
        self.max_lookahead + latency_for_stages(self.os_stages)
    }

    pub fn sidechain_eq(&mut self) -> &mut SideChainEq {
        &mut self.sc_eq
    }

    pub fn pulse(&mut self) -> &mut PulseGenerator {
        &mut self.pulse
    }

    /// Prepares per-block state. Call before processing the block's samples.
    pub fn begin_block(&mut self, b: &BlockSettings) {
        let la = b.lookahead_samples.min(self.max_lookahead);
        for d in &mut self.sc_delay {
            d.set_delay(self.max_lookahead - la);
        }
        let rate = self.sample_rate * (1 << self.os_stages) as f32;
        let (mode, drive) = match b.character {
            CharacterMode::Off if b.model.color > 0.0 => (CharacterMode::Tube, b.model.color * 12.0),
            m => (m, b.drive_db),
        };
        for s in &mut self.saturators {
            s.configure(mode, drive, rate);
        }
    }

    /// The make-up gain auto gain would apply with these settings.
    pub fn auto_gain(b: &BlockSettings) -> f32 {
        if b.auto_gain {
            auto_gain_db(&b.model, &b.dynamics)
        } else {
            0.0
        }
    }

    /// Settings with the threshold moved by Auto Threshold for a detector.
    fn effective(b: &BlockSettings, det: &Detector) -> Settings {
        let mut s = b.dynamics;
        if b.auto_threshold {
            s.threshold = (s.threshold + det.average_db + 18.0).clamp(-90.0, 24.0);
        }
        s
    }

    /// Processes one sample frame.
    pub fn process(
        &mut self,
        input: [f32; 2],
        aux: Option<[f32; 2]>,
        midi_active: bool,
        b: &BlockSettings,
        g: &SampleGains,
    ) -> ([f32; 2], SampleMeters) {
        let stereo = self.stereo;
        let channels = if stereo { 2 } else { 1 };
        let m = &b.model;
        let c = &b.coefs;

        // Input stage
        let (pl, pr) = balance(g.input_pan);
        let x = if stereo {
            [input[0] * g.input * pl, input[1] * g.input * pr]
        } else {
            [input[0] * g.input; 2]
        };

        // Trigger signal
        let mut sc = match b.trigger {
            TriggerInput::Internal if m.feedback => self.last_out,
            TriggerInput::Internal => x,
            TriggerInput::External => aux.unwrap_or(x),
            TriggerInput::HostSync => {
                let p = self.pulse.next(b.beats_per_sample, b.sync_period_beats, b.sync_length);
                [p, p]
            }
            TriggerInput::Midi => {
                let v = if midi_active { 1.0 } else { 0.0 };
                [v, v]
            }
        };
        if matches!(b.trigger, TriggerInput::Internal | TriggerInput::External) {
            sc = [sc[0] * g.sidechain, sc[1] * g.sidechain];
            sc = self.sc_eq.process(sc, stereo);
        }
        for ch in 0..2 {
            sc[ch] = self.sc_delay[ch].process(sc[ch]);
        }
        if !stereo {
            sc[1] = sc[0];
        }

        // Detection: per channel (link <= 100 %) or one mid/side detector (link > 100 %)
        let mid_side = stereo && b.link > 100.0;
        let ms_amount = ((b.link - 100.0) / 100.0).clamp(0.0, 1.0);
        let link = (b.link / 100.0).min(1.0);
        let detect_mid = matches!(b.link_mode, LinkMode::Mid | LinkMode::MidToSide);
        let apply_to_mid = matches!(b.link_mode, LinkMode::Mid | LinkMode::SideToMid);
        let a = [sc[0].abs(), sc[1].abs()];
        let peak = a[0].max(a[1]);
        let ms_det = if detect_mid {
            ((sc[0] + sc[1]) * 0.5).abs()
        } else {
            ((sc[0] - sc[1]) * 0.5).abs()
        };

        // Gain change in dB for each processing-domain channel (L/R or M/S)
        let mut gains = [0.0f32; 2];
        let mut band_gains = [[0.0f32; 3]; 2];
        let mut detector_db = -150.0f32;
        let mut worst = 0.0f32;

        // Weights of the computed gain change for each domain channel
        let weights = if mid_side {
            if apply_to_mid {
                [1.0, 1.0 - ms_amount]
            } else {
                [1.0 - ms_amount, 1.0]
            }
        } else {
            [1.0, 1.0]
        };

        if m.curve == Curve::Ttm {
            let split_sc = [self.ttm_sidechain[0].split(sc[0]), self.ttm_sidechain[1].split(sc[1])];
            for band in 0..3 {
                let ba = [split_sc[0][band].abs(), split_sc[1][band].abs()];
                if mid_side {
                    let mid = ((split_sc[0][band] + split_sc[1][band]) * 0.5).abs();
                    let side = ((split_sc[0][band] - split_sc[1][band]) * 0.5).abs();
                    let target = if detect_mid { mid } else { side };
                    let d_in = ba[0].max(ba[1]) * (1.0 - ms_amount) + target * ms_amount;
                    let det = &mut self.ttm_detectors[0][band];
                    let level = det.level(d_in, m, c);
                    let s = Self::effective(b, det);
                    let gc = det.step(static_gain(m, &s, level, band), m, &s, c);
                    detector_db = detector_db.max(level);
                    worst = if gc.abs() > worst.abs() { gc } else { worst };
                    band_gains[0][band] = gc * weights[0];
                    band_gains[1][band] = gc * weights[1];
                } else {
                    let bpeak = ba[0].max(ba[1]);
                    for ch in 0..channels {
                        let d_in = ba[ch] * (1.0 - link) + bpeak * link;
                        let det = &mut self.ttm_detectors[ch][band];
                        let level = det.level(d_in, m, c);
                        let s = Self::effective(b, det);
                        let gc = det.step(static_gain(m, &s, level, band), m, &s, c);
                        detector_db = detector_db.max(level);
                        worst = if gc.abs() > worst.abs() { gc } else { worst };
                        band_gains[ch][band] = gc;
                    }
                }
            }
        } else if mid_side {
            let d_in = peak * (1.0 - ms_amount) + ms_det * ms_amount;
            let det = &mut self.detectors[0];
            let level = det.level(d_in, m, c);
            let s = Self::effective(b, det);
            let gc = det.step(static_gain(m, &s, level, 0), m, &s, c);
            detector_db = level;
            worst = gc;
            gains = [gc * weights[0], gc * weights[1]];
        } else {
            for ch in 0..channels {
                let d_in = a[ch] * (1.0 - link) + peak * link;
                let det = &mut self.detectors[ch];
                let level = det.level(d_in, m, c);
                let s = Self::effective(b, det);
                let gc = det.step(static_gain(m, &s, level, 0), m, &s, c);
                detector_db = detector_db.max(level);
                worst = if gc.abs() > worst.abs() { gc } else { worst };
                gains[ch] = gc;
            }
        }

        // Audio path, delayed by the maximum lookahead
        let mut audio = [0.0f32; 2];
        for ch in 0..2 {
            audio[ch] = self.audio_delay[ch].process(x[ch]);
        }
        if mid_side {
            audio = [(audio[0] + audio[1]) * 0.5, (audio[0] - audio[1]) * 0.5];
        }

        let makeup = Self::auto_gain(b);
        let mut wet = [0.0f32; 2];
        for ch in 0..channels {
            let static_db = makeup * weights[ch] + g.wet_db;
            let (signal, gain_db) = if m.curve == Curve::Ttm {
                let bands = self.ttm_audio[ch].split(audio[ch]);
                let sum: f32 = bands
                    .iter()
                    .zip(&band_gains[ch])
                    .map(|(v, gb)| v * db_to_gain(gb * g.mix))
                    .sum();
                (sum, static_db * g.mix)
            } else {
                (audio[ch], (gains[ch] + static_db) * g.mix)
            };
            let target = db_to_gain(gain_db);

            // Gain and character at the oversampled rate
            let os = &mut self.oversamplers[ch];
            let sat = &mut self.saturators[ch];
            let prev = self.prev_gain[ch];
            let hi = os.upsample(signal);
            let n = hi.len() as f32;
            for (j, v) in hi.iter_mut().enumerate() {
                let gl = prev + (target - prev) * (j as f32 + 1.0) / n;
                let mut y = *v;
                if b.routing == Routing::Pre && sat.is_active() {
                    y = sat.process(y);
                }
                y *= gl;
                if b.routing == Routing::Post && sat.is_active() {
                    y = sat.process(y);
                }
                *v = y;
            }
            wet[ch] = os.downsample();
            self.prev_gain[ch] = target;
        }
        if !stereo {
            wet[1] = wet[0];
        }

        // Back to L/R and the wet mid/side balance
        let (mut l, mut r) = if mid_side {
            (wet[0] + wet[1], wet[0] - wet[1])
        } else {
            (wet[0], wet[1])
        };
        if stereo && g.wet_pan != 0.0 {
            let (gm, gs) = balance(g.wet_pan);
            let (mm, ss) = ((l + r) * 0.5 * gm, (l - r) * 0.5 * gs);
            l = mm + ss;
            r = mm - ss;
        }
        self.last_out = [l, r];

        // Dry (parallel) path, aligned with the wet path's latency
        let dry = [self.dry_delay[0].process(x[0]), self.dry_delay[1].process(x[1])];
        let mut out = [l + dry[0] * g.dry, r + dry[1] * g.dry];

        if b.audition_trigger {
            // Hear what the compressor removes
            out = [dry[0] - l, dry[1] - r];
        }
        if b.audition_sidechain {
            out = sc;
        }

        let (ol, or) = balance(g.output_pan);
        if stereo {
            out = [out[0] * g.output * ol, out[1] * g.output * or];
        } else {
            out = [out[0] * g.output; 2];
        }

        let meters = SampleMeters {
            input: x,
            gain_db: worst,
            detector_db,
            sidechain: (sc[0] + sc[1]) * 0.5,
        };
        (out, meters)
    }

    /// How far Auto Threshold currently moves the threshold, in dB.
    pub fn auto_threshold_shift(&self) -> f32 {
        self.detectors[0].average_db + 18.0
    }

    /// The raw input delayed by the plugin latency, for latency-compensated bypass.
    #[inline]
    pub fn bypass_signal(&mut self, input: [f32; 2]) -> [f32; 2] {
        [self.bypass_delay[0].process(input[0]), self.bypass_delay[1].process(input[1])]
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dynamics::model;
    use crate::params::Style;

    const SR: f32 = 48_000.0;

    fn settings(style: Style) -> BlockSettings {
        let model = model(style);
        let dynamics = Settings {
            threshold: -20.0,
            ratio: 4.0,
            knee: 0.0,
            range: 60.0,
            attack_ms: 1.0,
            release_ms: 100.0,
            hold_ms: 0.0,
            auto_release: false,
        };
        BlockSettings {
            coefs: Coefs::new(&model, &dynamics, SR),
            model,
            dynamics,
            auto_threshold: false,
            link: 100.0,
            link_mode: LinkMode::Mid,
            trigger: TriggerInput::Internal,
            character: CharacterMode::Off,
            drive_db: 0.0,
            routing: Routing::Post,
            auto_gain: false,
            audition_trigger: false,
            audition_sidechain: false,
            sync_period_beats: 1.0,
            sync_length: 0.25,
            beats_per_sample: 0.0,
            lookahead_samples: 0,
        }
    }

    /// Runs a 1 kHz sine at `amp` and returns the steady-state output level change in dB.
    fn run(engine: &mut Engine, b: &BlockSettings, g: &SampleGains, amp: f32) -> f32 {
        engine.begin_block(b);
        let n = (SR * 1.0) as usize;
        let mut peak_in = 0.0f32;
        let mut peak_out = 0.0f32;
        for i in 0..n {
            let s = amp * (2.0 * std::f32::consts::PI * 1000.0 * i as f32 / SR).sin();
            let (out, _) = engine.process([s, s], None, false, b, g);
            if i > n / 2 {
                peak_in = peak_in.max(s.abs());
                peak_out = peak_out.max(out[0].abs());
            }
        }
        20.0 * (peak_out / peak_in).log10()
    }

    #[test]
    fn clean_style_compresses_by_the_ratio() {
        // A 0 dBFS sine is 20 dB over a -20 dB threshold; at 4:1 that's 15 dB of reduction
        let mut e = Engine::new(SR, true);
        e.configure_latency(0, 0);
        let change = run(&mut e, &settings(Style::Clean), &SampleGains::default(), 1.0);
        assert!((change + 15.0).abs() < 0.6, "{change}");
    }

    #[test]
    fn quiet_signals_pass_unchanged() {
        let mut e = Engine::new(SR, true);
        e.configure_latency(0, 0);
        let change = run(&mut e, &settings(Style::Clean), &SampleGains::default(), 0.01);
        assert!(change.abs() < 0.05, "{change}");
    }

    #[test]
    fn upward_style_raises_quiet_signals() {
        let mut e = Engine::new(SR, true);
        e.configure_latency(0, 0);
        let mut b = settings(Style::Upward);
        b.dynamics.range = 12.0;
        let change = run(&mut e, &b, &SampleGains::default(), 0.01);
        assert!(change > 6.0, "{change}");
    }

    #[test]
    fn mix_and_dry_work_and_oversampling_keeps_gain() {
        let b = settings(Style::Clean);
        // Mix 0 % means no gain change at all
        let mut e = Engine::new(SR, true);
        e.configure_latency(0, 0);
        let g = SampleGains {
            mix: 0.0,
            ..Default::default()
        };
        assert!(run(&mut e, &b, &g, 1.0).abs() < 0.05);

        // With 4x oversampling the result matches the plain path
        let mut e = Engine::new(SR, true);
        e.configure_latency(0, 2);
        let change = run(&mut e, &b, &SampleGains::default(), 1.0);
        assert!((change + 15.0).abs() < 0.6, "{change}");
    }

    #[test]
    fn mid_only_compression_leaves_the_side_alone() {
        let mut b = settings(Style::Clean);
        b.link = 200.0;
        b.link_mode = LinkMode::Mid;
        let mut e = Engine::new(SR, true);
        e.configure_latency(0, 0);
        e.begin_block(&b);
        // Loud mid (identical channels) plus a small side component
        let n = SR as usize;
        let mut side_in = 0.0f32;
        let mut side_out = 0.0f32;
        for i in 0..n {
            let t = 2.0 * std::f32::consts::PI * i as f32 / SR;
            let mid = (t * 1000.0).sin();
            let side = 0.05 * (t * 3000.0).sin();
            let (out, _) = e.process([mid + side, mid - side], None, false, &b, &SampleGains::default());
            if i > n / 2 {
                side_in = side_in.max(side.abs());
                side_out = side_out.max(((out[0] - out[1]) * 0.5).abs());
            }
        }
        let change = 20.0 * (side_out / side_in).log10();
        assert!(change.abs() < 0.3, "side changed by {change} dB");
    }

    #[test]
    fn latency_matches_the_configuration() {
        let mut e = Engine::new(SR, true);
        let lat = e.configure_latency(240, 3);
        assert_eq!(lat, 240 + latency_for_stages(3));
        // An impulse comes out exactly `lat` samples later at unity gain (nothing compresses)
        let b = settings(Style::Clean);
        e.begin_block(&b);
        let mut out = Vec::new();
        for i in 0..lat + 100 {
            let x = if i == 0 { 0.05 } else { 0.0 };
            out.push(e.process([x, x], None, false, &b, &SampleGains::default()).0[0]);
        }
        let peak = out
            .iter()
            .enumerate()
            .max_by(|a, b| a.1.abs().total_cmp(&b.1.abs()))
            .unwrap()
            .0;
        assert_eq!(peak, lat);
    }
}
