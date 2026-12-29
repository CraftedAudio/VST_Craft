//! The signal path: input gain, Source Focus, the module chain, output stage, dither, codec
//! monitor, reference playback and global bypass, with the metering on the way.
//!
//! Every module in the chain is processed all the time, also when switched off or not soloed;
//! its output is crossfaded with its (latency-aligned) input, so switching never clicks and
//! the overall latency stays put. The plugin's latency is the sum of the chain's latencies.

use crate::modules::*;
use crate::params::*;
use crate::shared::{store_max, trace, Producers, Shared, TraceFrame, TRACE_RATE, TRACE_VALUES};
use craft_dsp::loudness::{lufs, LoudnessAnalyzer, MomentaryLoudness};
use craft_dsp::truepeak::TruePeakDetector;
use nice_plug::prelude::*;
use nucleon_dsp as dsp;
use nucleon_dsp::util::{coef, db_to_gain, gain_to_db, BlockDelay, MAX_BLOCK};
use std::sync::atomic::Ordering;

/// All module instances.
pub struct Modules {
    pub eq: [Box<dsp::eq::Equalizer>; 2],
    pub dyneq: Box<dsp::dyneq::DynamicEq>,
    pub dynamics: Box<dsp::dynamics::Dynamics>,
    pub harmonics: Box<dsp::exciter::Exciter>,
    pub width: Box<dsp::imager::Imager>,
    pub micro: Box<dsp::impact::Impact>,
    pub maximizer: Box<dsp::maximizer::Maximizer>,
    pub bass: Box<dsp::bass::BassShaper>,
    pub clarity: Box<dsp::clarity::Clarity>,
    pub low_contrast: Box<dsp::lowfocus::LowFocus>,
    pub rebalance: Box<dsp::separation::Separator>,
    pub match_eq: Box<dsp::matcheq::MatchEq>,
    pub resonance: Box<dsp::shaper::ResonanceTamer>,
    pub tonal: Box<dsp::stabilizer::Stabilizer>,
    pub source_eq: Box<dsp::separation::Separator>,
    pub restore: Box<dsp::peak_restore::PeakRestore>,
    pub retro_comp: Box<dsp::retro::RetroCompressor>,
    pub retro_eq: Box<dsp::retro::RetroEq>,
    pub retro_lim: Box<dsp::retro::RetroLimiter>,
    pub retro_tape: Box<dsp::retro::RetroTape>,
}

impl Modules {
    pub fn new(sr: f32) -> Self {
        Self {
            eq: [Box::new(dsp::eq::Equalizer::new(sr)), Box::new(dsp::eq::Equalizer::new(sr))],
            dyneq: Box::new(dsp::dyneq::DynamicEq::new(sr)),
            dynamics: Box::new(dsp::dynamics::Dynamics::new(sr)),
            harmonics: Box::new(dsp::exciter::Exciter::new(sr)),
            width: Box::new(dsp::imager::Imager::new(sr)),
            micro: Box::new(dsp::impact::Impact::new(sr)),
            maximizer: Box::new(dsp::maximizer::Maximizer::new(sr)),
            bass: Box::new(dsp::bass::BassShaper::new(sr)),
            clarity: Box::new(dsp::clarity::Clarity::new(sr)),
            low_contrast: Box::new(dsp::lowfocus::LowFocus::new(sr)),
            rebalance: Box::new(dsp::separation::Separator::new(sr)),
            match_eq: Box::new(dsp::matcheq::MatchEq::new(sr)),
            resonance: Box::new(dsp::shaper::ResonanceTamer::new(sr)),
            tonal: Box::new(dsp::stabilizer::Stabilizer::new(sr)),
            source_eq: Box::new(dsp::separation::Separator::new(sr)),
            restore: Box::new(dsp::peak_restore::PeakRestore::new(sr)),
            retro_comp: Box::new(dsp::retro::RetroCompressor::new(sr)),
            retro_eq: Box::new(dsp::retro::RetroEq::new(sr)),
            retro_lim: Box::new(dsp::retro::RetroLimiter::new(sr)),
            retro_tape: Box::new(dsp::retro::RetroTape::new(sr)),
        }
    }

    pub fn latency(&self, kind: ModuleKind) -> usize {
        match kind {
            ModuleKind::Empty => 0,
            ModuleKind::Equalizer1 => self.eq[0].latency(),
            ModuleKind::Equalizer2 => self.eq[1].latency(),
            ModuleKind::DynamicEq => self.dyneq.latency(),
            ModuleKind::Dynamics => self.dynamics.latency(),
            ModuleKind::Harmonics => self.harmonics.latency(),
            ModuleKind::StereoWidth => self.width.latency(),
            ModuleKind::Microdynamics => self.micro.latency(),
            ModuleKind::Maximizer => self.maximizer.latency(),
            ModuleKind::BassShaper => self.bass.latency(),
            ModuleKind::Clarifier => self.clarity.latency(),
            ModuleKind::LowContrast => self.low_contrast.latency(),
            ModuleKind::MixRebalance => self.rebalance.latency(),
            ModuleKind::MatchEq => self.match_eq.latency(),
            ModuleKind::ResonanceTamer => self.resonance.latency(),
            ModuleKind::TonalBalancer => self.tonal.latency(),
            ModuleKind::SourceEq => self.source_eq.latency(),
            ModuleKind::PeakRestore => self.restore.latency(),
            ModuleKind::RetroCompressor => self.retro_comp.latency(),
            ModuleKind::RetroEq => self.retro_eq.latency(),
            ModuleKind::RetroLimiter => self.retro_lim.latency(),
            ModuleKind::RetroTape => self.retro_tape.latency(),
        }
    }

    /// The most latency a module can have (sizes the delay lines).
    pub fn max_latency(&self, kind: ModuleKind, sr: f32) -> usize {
        let xover = dsp::stft::Stft::size_for(8192, sr) / 2 + dsp::stft::Stft::size_for(512, sr);
        match kind {
            ModuleKind::Equalizer1 | ModuleKind::Equalizer2 => self.eq[0].digital_latency(),
            ModuleKind::DynamicEq => self.dyneq.digital_latency(),
            ModuleKind::Dynamics => xover + (dsp::dynamics::MAX_LOOKAHEAD_MS * 0.001 * sr) as usize + 2,
            ModuleKind::Harmonics => xover + 64,
            ModuleKind::StereoWidth | ModuleKind::Microdynamics => xover,
            ModuleKind::Maximizer => self.maximizer.latency_for(dsp::maximizer::MaxMode::Multiband).max(self.maximizer.latency_for(dsp::maximizer::MaxMode::Spectral(Default::default()))),
            _ => self.latency(kind),
        }
    }

    pub fn reset(&mut self) {
        self.eq.iter_mut().for_each(|e| e.reset());
        self.dyneq.reset();
        self.dynamics.reset();
        self.harmonics.reset();
        self.width.reset();
        self.micro.reset();
        self.maximizer.reset();
        self.bass.reset();
        self.clarity.reset();
        self.low_contrast.reset();
        self.rebalance.reset();
        self.match_eq.reset();
        self.resonance.reset();
        self.tonal.reset();
        self.source_eq.reset();
        self.restore.reset();
        self.retro_comp.reset();
        self.retro_eq.reset();
        self.retro_lim.reset();
        self.retro_tape.reset();
    }
}

/// Per-module bookkeeping in the chain.
struct Slot {
    dry: BlockDelay,
    /// 1 = the module is heard, 0 = bypassed.
    mix: f32,
    in_ms: f32,
    out_ms: f32,
}

const KINDS: usize = 22;

pub struct Engine {
    sr: f32,
    pub modules: Modules,
    slots: Vec<Slot>,
    dry_buf: [Vec<f32>; 2],
    rest: [Vec<f32>; 2],
    focus: dsp::separation::Separator,
    focus_rest: BlockDelay,
    focus_on: bool,
    bypass_delay: BlockDelay,
    bypass_mix: f32,
    pub latency: usize,
    chain_latency: usize,
    dc: dsp::dither::DcFilter,
    dc_meter: dsp::dither::DcMeter,
    ditherer: [dsp::dither::Ditherer; 2],
    bits: dsp::dither::BitMeter,
    codec: dsp::codec::CodecMonitor,
    // Gain match
    gm_in: [MomentaryLoudness; 2],
    gm_out: [MomentaryLoudness; 2],
    gm_db: f32,
    // Meters
    lufs_in: LoudnessAnalyzer,
    lufs_out: LoudnessAnalyzer,
    tp_in: [TruePeakDetector; 2],
    tp_out: [TruePeakDetector; 2],
    ms_in: [f32; 2],
    ms_out: [f32; 2],
    learn_lufs: LoudnessAnalyzer,
    learn_samples: usize,
    tonal_target: [f32; 31],
    match_version: u32,
    trace_count: usize,
    trace: TraceFrame,
    c_meter: f32,
    c_diff: f32,
    c_fade: f32,
}

impl Engine {
    pub fn new(sr: f32) -> Self {
        let modules = Modules::new(sr);
        let slots: Vec<Slot> = (0..KINDS)
            .map(|k| {
                let kind = if k == 0 { ModuleKind::Empty } else { ModuleKind::from_index(k) };
                Slot { dry: BlockDelay::new(modules.max_latency(kind, sr) + 8), mix: 1.0, in_ms: 0.0, out_ms: 0.0 }
            })
            .collect();
        let focus = dsp::separation::Separator::new(sr);
        let codec = dsp::codec::CodecMonitor::new(sr);
        let total: usize = (1..KINDS).map(|k| modules.max_latency(ModuleKind::from_index(k), sr) + 8).sum::<usize>() + focus.latency() + codec.latency() + 64;
        Self {
            sr,
            slots,
            dry_buf: [vec![0.0; MAX_BLOCK], vec![0.0; MAX_BLOCK]],
            rest: [vec![0.0; MAX_BLOCK], vec![0.0; MAX_BLOCK]],
            focus_rest: BlockDelay::new(total),
            focus,
            focus_on: false,
            bypass_delay: BlockDelay::new(total),
            bypass_mix: 0.0,
            latency: 0,
            chain_latency: 0,
            dc: dsp::dither::DcFilter::new(sr),
            dc_meter: dsp::dither::DcMeter::default(),
            ditherer: [dsp::dither::Ditherer::new(0x1234_5678, sr), dsp::dither::Ditherer::new(0x0bad_cafe, sr)],
            bits: dsp::dither::BitMeter::default(),
            codec,
            gm_in: [MomentaryLoudness::new(sr as f64), MomentaryLoudness::new(sr as f64)],
            gm_out: [MomentaryLoudness::new(sr as f64), MomentaryLoudness::new(sr as f64)],
            gm_db: 0.0,
            lufs_in: LoudnessAnalyzer::new(sr as f64),
            lufs_out: LoudnessAnalyzer::new(sr as f64),
            tp_in: Default::default(),
            tp_out: Default::default(),
            ms_in: [0.0; 2],
            ms_out: [0.0; 2],
            learn_lufs: LoudnessAnalyzer::new(sr as f64),
            learn_samples: 0,
            tonal_target: dsp::targets::genres()[0].tonal,
            match_version: u32::MAX,
            trace_count: 0,
            trace: [0.0; TRACE_VALUES],
            c_meter: coef(300.0, sr),
            c_diff: coef(400.0, sr),
            c_fade: 1.0 / (0.012 * sr),
            modules,
        }
    }

    pub fn reset(&mut self) {
        self.modules.reset();
        for s in &mut self.slots {
            s.dry.reset();
        }
        self.focus.reset();
        self.focus_rest.reset();
        self.bypass_delay.reset();
        self.dc.reset();
        self.codec.reset();
        self.ditherer.iter_mut().for_each(|d| d.reset());
    }

    /// Applies the parameters to one module.
    fn apply(&mut self, kind: ModuleKind, p: &ExosphereParams, shared: &Shared, tempo: f64) {
        let m = &mut self.modules;
        match kind {
            ModuleKind::Empty => {}
            ModuleKind::Equalizer1 => m.eq[0].set(&p.eq1.settings(kind, shared.audition_for(kind))),
            ModuleKind::Equalizer2 => m.eq[1].set(&p.eq2.settings(kind, shared.audition_for(kind))),
            ModuleKind::DynamicEq => m.dyneq.set(&p.dyneq.settings(shared.audition_for(kind))),
            ModuleKind::Dynamics => m.dynamics.set(&p.dynamics.settings()),
            ModuleKind::Harmonics => m.harmonics.set(&p.harmonics.settings()),
            ModuleKind::StereoWidth => m.width.set(&p.width.settings()),
            ModuleKind::Microdynamics => m.micro.set(&p.micro.settings(tempo)),
            ModuleKind::Maximizer => m.maximizer.set(&p.maximizer.settings(0.0)),
            ModuleKind::BassShaper => m.bass.set(&p.bass.settings()),
            ModuleKind::Clarifier => m.clarity.set(&p.clarity.settings()),
            ModuleKind::LowContrast => m.low_contrast.set(&p.low_contrast.settings()),
            ModuleKind::MixRebalance => m.rebalance.set(&p.rebalance.mode()),
            ModuleKind::MatchEq => {
                let capture = match shared.match_capture.load(Ordering::Relaxed) {
                    1 => Some(dsp::matcheq::Snapshot::Reference),
                    2 => Some(dsp::matcheq::Snapshot::ApplyTo),
                    _ => None,
                };
                m.match_eq.set(&p.match_eq.settings(capture));
                let v = shared.match_version.load(Ordering::Relaxed);
                if v != self.match_version {
                    if let Ok(c) = shared.match_curves.try_lock() {
                        for lane in 0..2 {
                            m.match_eq.set_curve(lane, &c.curves[lane]);
                        }
                        self.match_version = v;
                    }
                }
            }
            ModuleKind::ResonanceTamer => m.resonance.set(&p.resonance.settings()),
            ModuleKind::TonalBalancer => {
                let t = p.tonal.target.value();
                if t == TargetParam::Navigator {
                    if let Ok(s) = p.session.try_read() {
                        if s.navigator_tonal.len() == 31 {
                            self.tonal_target.copy_from_slice(&s.navigator_tonal);
                        }
                    }
                } else {
                    self.tonal_target = dsp_target(t.to_index());
                }
                m.tonal.set(&p.tonal.settings(self.tonal_target));
            }
            ModuleKind::SourceEq => m.source_eq.set(&p.source_eq.mode()),
            ModuleKind::PeakRestore => m.restore.set(&p.restore.settings()),
            ModuleKind::RetroCompressor => m.retro_comp.set(&p.retro_comp.settings()),
            ModuleKind::RetroEq => m.retro_eq.set(&p.retro_eq.settings()),
            ModuleKind::RetroLimiter => m.retro_lim.set(&p.retro_lim.settings()),
            ModuleKind::RetroTape => m.retro_tape.set(&p.retro_tape.settings()),
        }
    }

    fn run(&mut self, kind: ModuleKind, l: &mut [f32], r: &mut [f32]) {
        let m = &mut self.modules;
        match kind {
            ModuleKind::Empty => {}
            ModuleKind::Equalizer1 => m.eq[0].process(l, r),
            ModuleKind::Equalizer2 => m.eq[1].process(l, r),
            ModuleKind::DynamicEq => m.dyneq.process(l, r),
            ModuleKind::Dynamics => m.dynamics.process(l, r),
            ModuleKind::Harmonics => m.harmonics.process(l, r),
            ModuleKind::StereoWidth => m.width.process(l, r),
            ModuleKind::Microdynamics => m.micro.process(l, r),
            ModuleKind::Maximizer => m.maximizer.process(l, r),
            ModuleKind::BassShaper => m.bass.process(l, r),
            ModuleKind::Clarifier => m.clarity.process(l, r),
            ModuleKind::LowContrast => m.low_contrast.process(l, r),
            ModuleKind::MixRebalance => m.rebalance.process(l, r),
            ModuleKind::MatchEq => m.match_eq.process(l, r),
            ModuleKind::ResonanceTamer => m.resonance.process(l, r),
            ModuleKind::TonalBalancer => m.tonal.process(l, r),
            ModuleKind::SourceEq => m.source_eq.process(l, r),
            ModuleKind::PeakRestore => m.restore.process(l, r),
            ModuleKind::RetroCompressor => m.retro_comp.process(l, r),
            ModuleKind::RetroEq => m.retro_eq.process(l, r),
            ModuleKind::RetroLimiter => m.retro_lim.process(l, r),
            ModuleKind::RetroTape => m.retro_tape.process(l, r),
        }
    }

    /// Computes the latency for the current chain and settings (call after applying them).
    fn compute_latency(&self, chain: &[ModuleKind], p: &ExosphereParams) -> (usize, usize) {
        let chain_lat: usize = chain.iter().map(|&k| self.modules.latency(k)).sum();
        let focus = if p.source_focus.value() != SourceFocusParam::FullMix { self.focus.latency() } else { 0 };
        let codec = if p.codec_on.value() { self.codec.latency() } else { 0 };
        (chain_lat, chain_lat + focus + codec)
    }

    /// Processes one block of at most [`MAX_BLOCK`] samples. Returns the latency.
    #[allow(clippy::too_many_arguments)]
    pub fn process(&mut self, l: &mut [f32], r: &mut [f32], p: &ExosphereParams, shared: &Shared, prod: Option<&mut Producers>, tempo: f64) -> usize {
        let n = l.len().min(MAX_BLOCK);
        let (chain, len) = p.chain();
        let chain = &chain[..len];

        for &k in chain {
            self.apply(k, p, shared, tempo);
        }
        let (chain_lat, total) = self.compute_latency(chain, p);
        if total != self.latency {
            self.latency = total;
            self.bypass_delay.set_delay(total);
        }
        if chain_lat != self.chain_latency {
            self.chain_latency = chain_lat;
            self.focus_rest.set_delay(chain_lat);
        }

        // Keep the bypass path: the raw input, delayed like the processing
        let (dry_l, dry_r) = self.dry_buf.split_at_mut(1);
        let (dry_l, dry_r) = (&mut dry_l[0][..n], &mut dry_r[0][..n]);
        dry_l.copy_from_slice(&l[..n]);
        dry_r.copy_from_slice(&r[..n]);
        self.bypass_delay.process_block(dry_l, dry_r);
        let mut bypass_l = [0.0f32; MAX_BLOCK];
        let mut bypass_r = [0.0f32; MAX_BLOCK];
        bypass_l[..n].copy_from_slice(dry_l);
        bypass_r[..n].copy_from_slice(dry_r);

        // Input gain
        let link_in = p.input_link.value();
        for i in 0..n {
            let gl = p.input_l.smoothed.next();
            let gr = p.input_r.smoothed.next();
            let gr = if link_in { gl } else { gr };
            l[i] *= db_to_gain(gl);
            r[i] *= db_to_gain(gr);
        }
        self.meter_input(l, r, n, shared);
        let mut prod = prod;
        if let Some(pr) = prod.as_deref_mut() {
            for i in 0..n {
                let _ = pr.input.push([l[i], r[i]]);
            }
            if shared.navigator_capture.load(Ordering::Relaxed) {
                for i in 0..n {
                    let _ = pr.capture.push([l[i], r[i]]);
                }
            }
        }
        for c in 0..2 {
            let x = if c == 0 { &l[..n] } else { &r[..n] };
            for &v in x {
                self.gm_in[c].push(v);
            }
        }

        // Source Focus: the chain works on one source, the rest bypasses it
        let focus = p.source_focus.value();
        let focus_on = focus != SourceFocusParam::FullMix;
        if focus_on != self.focus_on {
            self.focus_on = focus_on;
            self.focus.reset();
            self.focus_rest.reset();
        }
        if focus_on {
            let stem = match focus {
                SourceFocusParam::Vocals => dsp::separation::Stem::Vocals,
                SourceFocusParam::Bass => dsp::separation::Stem::Bass,
                _ => dsp::separation::Stem::Drums,
            };
            self.focus.set(&dsp::separation::SeparatorMode::Split(stem));
            let (ra, rb) = self.rest.split_at_mut(1);
            self.focus.process_split(&mut l[..n], &mut r[..n], &mut ra[0][..n], &mut rb[0][..n]);
        }

        // The chain
        let any_solo = chain.iter().any(|&k| p.header(k).is_some_and(|h| h.solo.value()));
        let dc_point = chain.iter().position(|&k| matches!(k, ModuleKind::Maximizer | ModuleKind::RetroLimiter));
        let dc_on = p.dither.dc_filter.value();
        for (pos, &kind) in chain.iter().enumerate() {
            let Some(h) = p.header(kind) else { continue };
            if Some(pos) == dc_point || (dc_point.is_none() && pos + 1 == chain.len()) {
                for i in 0..n {
                    self.dc_meter.push([l[i], r[i]], 1e-5);
                }
                if dc_on && dc_point.is_some() {
                    for i in 0..n {
                        l[i] = self.dc.process(0, l[i]);
                        r[i] = self.dc.process(1, r[i]);
                    }
                }
            }
            let heard = h.on.value() && (!any_solo || h.solo.value());
            let own_delta = matches!(kind, ModuleKind::Maximizer | ModuleKind::BassShaper);
            let delta = h.delta.value() && !own_delta;
            let lat = self.modules.latency(kind);
            let k = kind.to_index();
            {
                let slot = &mut self.slots[k];
                slot.dry.set_delay(lat);
                let (a, b) = self.dry_buf.split_at_mut(1);
                a[0][..n].copy_from_slice(&l[..n]);
                b[0][..n].copy_from_slice(&r[..n]);
                slot.dry.process_block(&mut a[0][..n], &mut b[0][..n]);
            }
            self.run(kind, &mut l[..n], &mut r[..n]);
            let slot = &mut self.slots[k];
            let (dl, dr) = (&self.dry_buf[0][..n], &self.dry_buf[1][..n]);
            let target = if heard { 1.0 } else { 0.0 };
            for i in 0..n {
                let (mut yl, mut yr) = (l[i], r[i]);
                if delta {
                    yl -= dl[i];
                    yr -= dr[i];
                }
                slot.mix += (target - slot.mix).clamp(-self.c_fade, self.c_fade);
                if slot.mix < 1.0 {
                    yl = dl[i] + (yl - dl[i]) * slot.mix;
                    yr = dr[i] + (yr - dr[i]) * slot.mix;
                }
                slot.in_ms += ((dl[i] * dl[i] + dr[i] * dr[i]) * 0.5 - slot.in_ms) * self.c_diff;
                slot.out_ms += ((yl * yl + yr * yr) * 0.5 - slot.out_ms) * self.c_diff;
                l[i] = yl;
                r[i] = yr;
            }
            let diff = if slot.in_ms > 1e-10 { 10.0 * ((slot.out_ms + 1e-20) / slot.in_ms).log10() } else { 0.0 };
            shared.difference[k].store(diff, Ordering::Relaxed);

            if kind == ModuleKind::Maximizer && shared.learn_max.load(Ordering::Relaxed) {
                // Loudness the maximizer's input would have with its current gain
                let g = db_to_gain(p.maximizer.gain.value());
                for i in 0..n {
                    self.learn_lufs.push(&[self.dry_buf[0][i] * g, self.dry_buf[1][i] * g]);
                }
                self.learn_samples += n;
                shared.learn_max_lufs.store(self.learn_lufs.integrated, Ordering::Relaxed);
                shared.learn_max_seconds.store(self.learn_samples as f32 / self.sr, Ordering::Relaxed);
            }
            if kind == ModuleKind::MatchEq {
                if let Some(kind) = self.modules.match_eq.finished.take() {
                    if let Ok(mut snap) = shared.match_snapshot.try_lock() {
                        for lane in 0..2 {
                            snap.power[lane].copy_from_slice(&self.modules.match_eq.snapshot[lane]);
                        }
                        snap.ready = Some(kind);
                    }
                }
                shared.match_frames.store(self.modules.match_eq.capture_frames() as u32, Ordering::Relaxed);
            }
        }
        if !shared.learn_max.load(Ordering::Relaxed) && self.learn_samples > 0 {
            self.learn_samples = 0;
            self.learn_lufs.reset();
        }
        if shared.learn_restore.load(Ordering::Relaxed) {
            store_max(&shared.restore_peak, gain_to_db(self.modules.restore.peak_seen));
        } else {
            self.modules.restore.peak_seen = 0.0;
        }

        if focus_on {
            let (ra, rb) = self.rest.split_at_mut(1);
            self.focus_rest.process_block(&mut ra[0][..n], &mut rb[0][..n]);
            for i in 0..n {
                l[i] += ra[0][i];
                r[i] += rb[0][i];
            }
        }

        // Gain match: hold the output loudness at the input's
        for c in 0..2 {
            let x = if c == 0 { &l[..n] } else { &r[..n] };
            for &v in x {
                self.gm_out[c].push(v);
            }
        }
        let lin = lufs(self.gm_in[0].mean_square() + self.gm_in[1].mean_square());
        let lout = lufs(self.gm_out[0].mean_square() + self.gm_out[1].mean_square());
        if p.gain_match.value() {
            if lin > -60.0 && lout > -70.0 {
                let want = (lin - lout).clamp(-24.0, 24.0);
                self.gm_db += (want - self.gm_db) * (n as f32 / (1.5 * self.sr)).min(1.0);
            }
        } else {
            self.gm_db *= 1.0 - (n as f32 / (0.05 * self.sr)).min(1.0);
        }
        shared.gain_match_db.store(self.gm_db, Ordering::Relaxed);
        shared.chain_lufs.store(lout, Ordering::Relaxed);

        // Output gain
        let link_out = p.output_link.value();
        let gm = db_to_gain(self.gm_db);
        for i in 0..n {
            let gl = p.output_l.smoothed.next();
            let gr = p.output_r.smoothed.next();
            let gr = if link_out { gl } else { gr };
            l[i] *= db_to_gain(gl) * gm;
            r[i] *= db_to_gain(gr) * gm;
        }

        // Dither
        if p.dither_on.value() {
            let ds = dsp::dither::DitherSettings {
                bits: p.dither.bits.value().bits(),
                amount: match p.dither.amount.value() {
                    DitherAmountParam::Off => dsp::dither::DitherAmount::Off,
                    DitherAmountParam::Low => dsp::dither::DitherAmount::Low,
                    DitherAmountParam::Medium => dsp::dither::DitherAmount::Medium,
                    DitherAmountParam::Strong => dsp::dither::DitherAmount::Strong,
                },
                auto_blank: p.dither.auto_blank.value(),
                harmonic_suppression: p.dither.harmonic_suppression.value(),
                limit_peaks: p.dither.limit_peaks.value(),
                shaping: p.dither.shaping.value() / 100.0,
            };
            for i in 0..n {
                l[i] = self.ditherer[0].process(l[i], &ds);
                r[i] = self.ditherer[1].process(r[i], &ds);
            }
        }
        for i in 0..n {
            self.bits.push(0, l[i]);
            self.bits.push(1, r[i]);
        }

        // Codec monitor
        if p.codec_on.value() {
            self.codec.set(&dsp::codec::CodecSettings {
                format: if p.codec.format.value() == CodecFormatParam::Aac { dsp::codec::CodecFormat::AacStyle } else { dsp::codec::CodecFormat::Mp3Style },
                bit_rate: p.codec.rate.value().kbps(),
                solo_artifacts: p.codec.solo.value(),
            });
            self.codec.process(&mut l[..n], &mut r[..n]);
        }

        // Reference playback replaces the output
        if p.reference_on.value() {
            shared.reference.render(&mut l[..n], &mut r[..n], self.sr);
        }

        // Monitoring helpers
        if p.swap.value() {
            for i in 0..n {
                std::mem::swap(&mut l[i], &mut r[i]);
            }
        }
        if p.mono.value() {
            for i in 0..n {
                let m = (l[i] + r[i]) * 0.5;
                l[i] = m;
                r[i] = m;
            }
        }

        // Global bypass
        let target = if p.bypass.value() { 1.0 } else { 0.0 };
        for i in 0..n {
            self.bypass_mix += (target - self.bypass_mix).clamp(-self.c_fade, self.c_fade);
            if self.bypass_mix > 0.0 {
                l[i] += (bypass_l[i] - l[i]) * self.bypass_mix;
                r[i] += (bypass_r[i] - r[i]) * self.bypass_mix;
            }
        }

        self.meter_output(l, r, n, shared);
        if let Some(pr) = prod.as_deref_mut() {
            for i in 0..n {
                let _ = pr.output.push([l[i], r[i]]);
            }
            self.push_scopes(pr, shared, n);
            self.push_trace(pr, n);
        }
        self.publish_meters(shared);
        self.latency
    }

    fn meter_input(&mut self, l: &[f32], r: &[f32], n: usize, shared: &Shared) {
        let m = &shared.input;
        if shared.reset_loudness.load(Ordering::Relaxed) {
            self.lufs_in.reset();
        }
        let (mut pk, mut tp) = ([0.0f32; 2], [0.0f32; 2]);
        let (mut mid, mut side) = (0.0f32, 0.0f32);
        for i in 0..n {
            let x = [l[i], r[i]];
            for c in 0..2 {
                pk[c] = pk[c].max(x[c].abs());
                tp[c] = tp[c].max(self.tp_in[c].process(x[c]));
                self.ms_in[c] += (x[c] * x[c] - self.ms_in[c]) * self.c_meter;
            }
            mid = mid.max(((x[0] + x[1]) * 0.5).abs());
            side = side.max(((x[0] - x[1]) * 0.5).abs());
            self.lufs_in.push(&x);
        }
        for c in 0..2 {
            store_max(&m.peak[c], pk[c]);
            store_max(&m.true_peak[c], tp[c]);
            m.mean_square[c].store(self.ms_in[c], Ordering::Relaxed);
            if pk[c] > 1.0 {
                m.clipped.store(true, Ordering::Relaxed);
            }
        }
        store_max(&m.mid_side[0], mid);
        store_max(&m.mid_side[1], side);
        m.momentary.store(self.lufs_in.momentary, Ordering::Relaxed);
        m.short_term.store(self.lufs_in.short_term, Ordering::Relaxed);
        m.integrated.store(self.lufs_in.integrated, Ordering::Relaxed);
        m.range.store(self.lufs_in.range, Ordering::Relaxed);
        self.trace[trace::IN_PEAK] = self.trace[trace::IN_PEAK].max(gain_to_db(pk[0].max(pk[1])));
    }

    fn meter_output(&mut self, l: &[f32], r: &[f32], n: usize, shared: &Shared) {
        let m = &shared.output;
        if shared.reset_loudness.swap(false, Ordering::Relaxed) {
            self.lufs_out.reset();
        }
        let (mut pk, mut tp) = ([0.0f32; 2], [0.0f32; 2]);
        let (mut mid, mut side) = (0.0f32, 0.0f32);
        for i in 0..n {
            let x = [l[i], r[i]];
            for c in 0..2 {
                pk[c] = pk[c].max(x[c].abs());
                tp[c] = tp[c].max(self.tp_out[c].process(x[c]));
                self.ms_out[c] += (x[c] * x[c] - self.ms_out[c]) * self.c_meter;
            }
            mid = mid.max(((x[0] + x[1]) * 0.5).abs());
            side = side.max(((x[0] - x[1]) * 0.5).abs());
            self.lufs_out.push(&x);
        }
        for c in 0..2 {
            store_max(&m.peak[c], pk[c]);
            store_max(&m.true_peak[c], tp[c]);
            m.mean_square[c].store(self.ms_out[c], Ordering::Relaxed);
            if pk[c] > 1.0 {
                m.clipped.store(true, Ordering::Relaxed);
            }
        }
        store_max(&m.mid_side[0], mid);
        store_max(&m.mid_side[1], side);
        m.momentary.store(self.lufs_out.momentary, Ordering::Relaxed);
        m.short_term.store(self.lufs_out.short_term, Ordering::Relaxed);
        m.integrated.store(self.lufs_out.integrated, Ordering::Relaxed);
        m.range.store(self.lufs_out.range, Ordering::Relaxed);
        self.trace[trace::OUT_PEAK] = self.trace[trace::OUT_PEAK].max(gain_to_db(pk[0].max(pk[1])));
    }

    fn push_scopes(&mut self, pr: &mut Producers, shared: &Shared, n: usize) {
        let focused = ModuleKind::from_index((shared.focused.load(Ordering::Relaxed) as usize).min(KINDS - 1));
        match focused {
            ModuleKind::BassShaper => {
                for i in 0..n {
                    let _ = pr.scope.push([self.modules.bass.scope[i], 0.0]);
                }
            }
            ModuleKind::PeakRestore => {
                for i in 0..n {
                    let _ = pr.scope.push([self.modules.restore.waveform[i], self.modules.restore.gain_trace[i]]);
                }
            }
            ModuleKind::Harmonics => {
                for i in 0..n {
                    let _ = pr.harmonics.push(self.modules.harmonics.harmonics[0][i]);
                }
            }
            _ => {}
        }
    }

    fn push_trace(&mut self, pr: &mut Producers, n: usize) {
        let m = &self.modules;
        let t = &mut self.trace;
        let maxabs = |a: f32, b: f32| if b.abs() > a.abs() { b } else { a };
        for lane in 0..2 {
            for b in 0..4 {
                t[trace::DYNAMICS + lane * 4 + b] = maxabs(t[trace::DYNAMICS + lane * 4 + b], m.dynamics.meters[lane][b].gain_db);
                t[trace::MICRO + lane * 4 + b] = m.micro.gains[lane][b];
            }
        }
        t[trace::MAX_GR_L] = t[trace::MAX_GR_L].max(m.maximizer.meter.reduction[0]);
        t[trace::MAX_GR_R] = t[trace::MAX_GR_R].max(m.maximizer.meter.reduction[1]);
        t[trace::MAX_BOOST] = t[trace::MAX_BOOST].max(m.maximizer.meter.boost);
        t[trace::RESONANCE] = t[trace::RESONANCE].min(m.resonance.total[0]);
        t[trace::RETRO_COMP] = t[trace::RETRO_COMP].max(m.retro_comp.meters[0].reduction_db);
        t[trace::RETRO_LIM] = t[trace::RETRO_LIM].max(m.retro_lim.reduction_db);
        let restore = m.restore.gain_trace[..n].iter().fold(0.0f32, |a, &v| a.max(v));
        t[trace::RESTORE] = t[trace::RESTORE].max(restore);
        t[trace::BASS_SUSTAIN] = t[trace::BASS_SUSTAIN].max(m.bass.meter.sustain_gain_db);
        t[trace::BASS_PEAK] = t[trace::BASS_PEAK].max(m.bass.meter.peak_reduction_db);
        self.trace_count += n;
        let hop = (self.sr / TRACE_RATE) as usize;
        if self.trace_count >= hop {
            self.trace_count = 0;
            let _ = pr.traces.push(*t);
            *t = [0.0; TRACE_VALUES];
            t[trace::IN_PEAK] = -150.0;
            t[trace::OUT_PEAK] = -150.0;
        }
    }

    fn publish_meters(&mut self, shared: &Shared) {
        let bits = self.bits.end_block();
        for c in 0..2 {
            shared.bits_held[c].fetch_or(bits[c], Ordering::Relaxed);
        }
        if shared.reset_bits.swap(false, Ordering::Relaxed) {
            shared.bits_held.iter().for_each(|b| b.store(0, Ordering::Relaxed));
        }
        let m = &self.modules;
        if let Ok(mut mm) = shared.meters.try_lock() {
            mm.dyneq = m.dyneq.meters;
            mm.dynamics = m.dynamics.meters;
            mm.retro_comp = m.retro_comp.meters;
            mm.retro_lim_input = m.retro_lim.input_db;
            mm.bass = m.bass.meter;
            mm.max_reduction = m.maximizer.meter.reduction;
            mm.dc_offset = self.dc_meter.offset();
            mm.bits_now = bits;
            mm.low_contrast = m.low_contrast.curve;
        }
        if let Ok(mut c) = shared.curves.try_lock() {
            c.clarity = m.clarity.curve;
            c.resonance = m.resonance.curve;
            c.tonal = m.tonal.curve;
            c.tonal_spectrum = m.tonal.spectrum;
            c.rebalance_focus = *m.rebalance.focus_spectrum();
            c.rebalance_rest = *m.rebalance.residual_spectrum();
        }
    }
}

/// A built-in tonal target by index (in [`TargetParam`] order).
fn dsp_target(index: usize) -> [f32; 31] {
    let g = TARGETS.get_or_init(dsp::targets::genres);
    g.get(index).map_or(g[0].tonal, |t| t.tonal)
}

static TARGETS: std::sync::OnceLock<Vec<dsp::targets::Target>> = std::sync::OnceLock::new();

/// Forces the target table into existence off the audio thread.
pub fn init_targets() {
    let _ = TARGETS.get_or_init(dsp::targets::genres);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shared::Shared;

    fn set_enum(p: &EnumParam<ModuleKind>, v: ModuleKind) {
        // SAFETY: test-only, nothing else touches the parameters
        unsafe {
            let ptr = p.as_ptr();
            ptr._internal_set_normalized_value(p.preview_normalized(v));
            ptr._internal_update_smoother(48_000.0, true);
        }
    }

    #[test]
    fn full_chain_runs_clean() {
        let sr = 48_000.0;
        let params = ExosphereParams::default();
        for (i, k) in ModuleKind::ALL.iter().enumerate() {
            set_enum(&params.slots[i].kind, *k);
        }
        let (_, streams) = crate::shared::streams();
        let shared = Shared::new(streams);
        let mut e = Engine::new(sr);
        let mut n = 0u64;
        let mut peak = 0.0f32;
        let mut latency = 0;
        for block in 0..(sr as usize * 4 / MAX_BLOCK) {
            let mut l = [0.0f32; MAX_BLOCK];
            let mut r = [0.0f32; MAX_BLOCK];
            for i in 0..MAX_BLOCK {
                let s = crate::test_sample(&mut n, sr);
                l[i] = s[0];
                r[i] = s[1];
            }
            let lat = e.process(&mut l, &mut r, &params, &shared, None, 120.0);
            if block == 0 {
                latency = lat;
            }
            assert_eq!(lat, latency, "latency must stay stable");
            for v in l.iter().chain(&r) {
                assert!(v.is_finite());
                peak = peak.max(v.abs());
            }
        }
        eprintln!("latency {latency} samples, peak {peak}");
        assert!(peak > 0.05 && peak <= 1.0, "{peak}");
    }

    /// What a module preset does to the test signal: (output peak, level change in dB, change
    /// against the same module switched off in dB).
    fn play_module_preset(kind: ModuleKind, preset: &craft_gui::presets::FactoryPreset) -> (f32, f64, f64) {
        let sr = 48_000.0;
        let file = crate::module_factory::to_file(kind, preset);
        let run = |on: bool| {
            let params = ExosphereParams::default();
            craft_gui::presets::apply_at_startup(&params, &file, &[]);
            set_enum(&params.slots[0].kind, kind);
            // SAFETY: test-only, nothing else touches the parameters
            unsafe { params.header(kind).unwrap().on.as_ptr()._internal_set_normalized_value(on as u8 as f32) };
            let (_, streams) = crate::shared::streams();
            let shared = Shared::new(streams);
            let mut e = Engine::new(sr);
            let mut n = 0u64;
            let mut out = Vec::new();
            for _ in 0..(sr as usize * 2 / MAX_BLOCK) {
                let mut l = [0.0f32; MAX_BLOCK];
                let mut r = [0.0f32; MAX_BLOCK];
                for i in 0..MAX_BLOCK {
                    // Wider than the plain test signal, so side-channel settings have work to do
                    let [a, b] = crate::test_sample(&mut n, sr);
                    let (mid, side) = ((a + b) * 0.5, (a - b) * 2.0);
                    (l[i], r[i]) = (mid + side, mid - side);
                }
                e.process(&mut l, &mut r, &params, &shared, None, 120.0);
                out.extend(l.iter().zip(&r).map(|(a, b)| [*a, *b]));
            }
            out
        };
        let (dry, wet) = (run(false), run(true));
        let energy = |x: &mut dyn Iterator<Item = f32>| x.map(|v| (v * v) as f64).sum::<f64>().max(1e-30);
        let (e_dry, e_wet) = (energy(&mut dry.iter().flatten().copied()), energy(&mut wet.iter().flatten().copied()));
        let diff = energy(&mut dry.iter().flatten().zip(wet.iter().flatten()).map(|(a, b)| b - a));
        assert!(wet.iter().flatten().all(|v| v.is_finite()), "{}", preset.name);
        let peak = wet.iter().flatten().fold(0.0f32, |a, v| a.max(v.abs()));
        (peak, 10.0 * (e_wet / e_dry).log10(), 10.0 * (diff / e_dry).log10())
    }

    /// Every module preset does something to the test signal, without breaking it or changing
    /// its level out of proportion.
    fn check_module_presets(part: usize) {
        for (i, kind) in ModuleKind::ALL.into_iter().enumerate() {
            if i % 7 != part {
                continue;
            }
            for f in crate::module_factory::presets(kind) {
                let (peak, level, change) = play_module_preset(kind, f);
                eprintln!("{:<18} {:<28} peak {peak:.2}  level {level:+5.1} dB  change {change:6.1} dB", kind.name(), f.name);
                // Loudness is the point of the limiters; everything else stays near the input
                let loud = matches!(kind, ModuleKind::Maximizer | ModuleKind::RetroLimiter | ModuleKind::RetroTape);
                assert!(level.abs() < if loud { 9.0 } else { 4.0 }, "{} / {}: {level} dB", kind.name(), f.name);
                assert!(peak < 1.5, "{} / {}: peak {peak}", kind.name(), f.name);
                // These wait for the user (flat nodes, a captured match) or for limited peaks
                let waits = f.name.ends_with("Start") && matches!(kind, ModuleKind::SourceEq)
                    || matches!(kind, ModuleKind::MatchEq | ModuleKind::PeakRestore)
                    || f.name == "Mix Bus Safety";
                assert!(waits || change > -70.0, "{} / {} does nothing: {change} dB", kind.name(), f.name);
            }
        }
    }

    // In parts, so they run side by side
    macro_rules! module_preset_tests {
        ($($name:ident $part:literal)*) => {
            $(#[test]
            fn $name() {
                check_module_presets($part);
            })*
        };
    }
    module_preset_tests! {
        module_presets_sound_sane_1 0
        module_presets_sound_sane_2 1
        module_presets_sound_sane_3 2
        module_presets_sound_sane_4 3
        module_presets_sound_sane_5 4
        module_presets_sound_sane_6 5
        module_presets_sound_sane_7 6
    }

    /// Every factory preset turns the test signal into finite, sensible output.
    #[test]
    fn factory_presets_sound_sane() {
        use craft_gui::presets::Val;
        let sr = 48_000.0;
        for f in crate::factory::FACTORY {
            let params = ExosphereParams::default();
            let map: std::collections::HashMap<String, ParamPtr> = params.param_map().into_iter().map(|(id, p, _)| (id, p)).collect();
            for (id, v) in f.values {
                let p = map[*id];
                // SAFETY: test-only, nothing else touches the parameters
                unsafe {
                    let norm = match v {
                        Val::F(x) => p.preview_normalized(*x),
                        Val::B(b) => *b as u8 as f32,
                        Val::E(name) => p.string_to_normalized_value(name).unwrap(),
                    };
                    p._internal_set_normalized_value(norm);
                    p._internal_update_smoother(sr as f32, true);
                }
            }
            let (_, streams) = crate::shared::streams();
            let shared = Shared::new(streams);
            let mut e = Engine::new(sr);
            let mut n = 0u64;
            let (mut peak, mut energy_in, mut energy_out) = (0.0f32, 0.0f64, 0.0f64);
            for _ in 0..(sr as usize * 3 / MAX_BLOCK) {
                let mut l = [0.0f32; MAX_BLOCK];
                let mut r = [0.0f32; MAX_BLOCK];
                for i in 0..MAX_BLOCK {
                    [l[i], r[i]] = crate::test_sample(&mut n, sr);
                    energy_in += (l[i] * l[i] + r[i] * r[i]) as f64;
                }
                e.process(&mut l, &mut r, &params, &shared, None, 120.0);
                for (a, b) in l.iter().zip(&r) {
                    assert!(a.is_finite() && b.is_finite(), "{}", f.name);
                    peak = peak.max(a.abs()).max(b.abs());
                    energy_out += (a * a + b * b) as f64;
                }
            }
            let change = 10.0 * (energy_out / energy_in).log10();
            eprintln!("{:<28} peak {peak:.3}  level change {change:+.1} dB", f.name);
            assert!(peak < 1.0 && change.abs() < 15.0, "{}", f.name);
        }
    }

    /// CPU per module, as a percentage of real time (run with --release --ignored --nocapture).
    #[test]
    #[ignore]
    fn cpu_per_module() {
        let sr = 48_000.0;
        let secs = 4;
        let blocks = sr as usize * secs / MAX_BLOCK;
        let mut n = 0u64;
        let input: Vec<[f32; 2]> = (0..blocks * MAX_BLOCK).map(|_| crate::test_sample(&mut n, sr)).collect();
        let run = |kinds: &[ModuleKind]| {
            let params = ExosphereParams::default();
            for (i, k) in kinds.iter().enumerate() {
                set_enum(&params.slots[i].kind, *k);
            }
            let (_, streams) = crate::shared::streams();
            let shared = Shared::new(streams);
            let mut e = Engine::new(sr);
            let start = std::time::Instant::now();
            for b in 0..blocks {
                let mut l = [0.0f32; MAX_BLOCK];
                let mut r = [0.0f32; MAX_BLOCK];
                for i in 0..MAX_BLOCK {
                    [l[i], r[i]] = input[b * MAX_BLOCK + i];
                }
                e.process(&mut l, &mut r, &params, &shared, None, 120.0);
            }
            start.elapsed().as_secs_f64() / secs as f64 * 100.0
        };
        let base = run(&[]);
        eprintln!("empty chain {base:.2} %");
        for k in ModuleKind::ALL {
            eprintln!("{:<20} {:.2} %", k.name(), run(&[k]) - base);
        }
        eprintln!("all modules {:.2} %", run(&ModuleKind::ALL));
    }
}

#[cfg(test)]
mod size_tests {
    #[test]
    fn print_sizes() {
        use std::mem::size_of;
        use nucleon_dsp as d;
        eprintln!("params {}", size_of::<crate::params::ExosphereParams>());
        eprintln!("eq params {}", size_of::<crate::modules::EqParams>());
        eprintln!("engine {}", size_of::<super::Engine>());
        eprintln!("modules {}", size_of::<super::Modules>());
        eprintln!("eq {} dyneq {} dyn {} exc {} img {} imp {} max {} bass {} xover {}", size_of::<d::eq::Equalizer>(), size_of::<d::dyneq::DynamicEq>(), size_of::<d::dynamics::Dynamics>(), size_of::<d::exciter::Exciter>(), size_of::<d::imager::Imager>(), size_of::<d::impact::Impact>(), size_of::<d::maximizer::Maximizer>(), size_of::<d::bass::BassShaper>(), size_of::<d::crossover::Crossover>());
        eprintln!("plugin {}", size_of::<crate::Exosphere>());
    }
}
