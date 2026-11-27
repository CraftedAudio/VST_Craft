//! F-Channel by Breakers Audio: a complete channel strip in double precision. A four-band
//! equalizer with an analyzer, a gate/expander and a compressor (full or vocal) with their own
//! side chains (internal, pre-EQ or external, each with a filter and listen), a switchable
//! signal path, a clip-guard limiter, the output fader, phase and image rotation.

mod editor;
mod factory;
mod params;

use atomic_float::AtomicF32;
use breakers_dsp::florence::{BandFilter, BandSettings, ChannelEq, CompSettings, Compressor, Expander, ExpanderSettings, ScFilter, ScSettings};
use breakers_dsp::maximizer::{Limiter, LimiterSettings};
use nice_plug::prelude::*;
use nice_plug_egui::{EguiEditorState, RepaintNotifier};
use params::{CompMode, FChannelParams, GateMode, Order, ScParams, ScSource};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

/// The product line this plugin belongs to (its badge is printed on the faceplate).
pub const SERIES: breakers_kit::Series = breakers_kit::series::FLORENCE;

/// Filter coefficients are updated this often (samples).
const UPDATE: usize = 16;

/// State shared between the audio thread and the editor (maxima since the editor last read
/// them).
pub struct Shared {
    /// Detector levels of the gate and compressor (dBFS).
    pub gate_level: AtomicF32,
    pub comp_level: AtomicF32,
    /// Gate, compressor and clip-guard reduction (dB), and the clip guard's alone.
    pub total_gr: AtomicF32,
    pub limit_gr: AtomicF32,
    /// With the EQ last: how far the output went over full scale (dB, 0 when it didn't).
    pub clip_over: AtomicF32,
    pub output_peak: [AtomicF32; 2],
    pub sc_connected: AtomicBool,
    /// Mono in, stereo out: Rotate pans.
    pub mono_in: AtomicBool,
    pub sample_rate: AtomicF32,
    /// Post-EQ audio for the analyzer.
    pub spectrum: Mutex<Option<rtrb::Consumer<f32>>>,
    pub repaint: RepaintNotifier,
}

pub struct FChannel {
    params: Arc<FChannelParams>,
    shared: Arc<Shared>,
    editor_state: Arc<EguiEditorState>,
    eq: [ChannelEq; 2],
    gate: Expander,
    comp: Compressor,
    gate_sc: ScFilter,
    comp_sc: ScFilter,
    limiter: Limiter,
    /// Delays the EQ-last path and the bypass like the limiter's look-ahead.
    delay: [Vec<f64>; 5],
    delay_pos: usize,
    spectrum: rtrb::Producer<f32>,
    sample_rate: f32,
    bypass_mix: f64,
    mono_in: bool,
    repaint_counter: usize,
    /// Debug builds only: replace the input with a drum and vocal mix when `FP_TEST_SIGNAL` is
    /// set, so the standalone's dummy backend can exercise the meters and analyzer.
    test_signal: bool,
    test_n: u64,
}

impl Default for FChannel {
    fn default() -> Self {
        let params = Arc::new(FChannelParams::default());
        craft_gui::presets::load_default_at_startup(params.as_ref(), factory::PLUGIN, factory::NOT_IN_PRESETS);
        let (producer, consumer) = rtrb::RingBuffer::new(1 << 15);
        let limiter = Limiter::new(48_000.0);
        let latency = limiter.latency();
        Self {
            params,
            shared: Arc::new(Shared {
                gate_level: AtomicF32::new(-150.0),
                comp_level: AtomicF32::new(-150.0),
                total_gr: AtomicF32::new(0.0),
                limit_gr: AtomicF32::new(0.0),
                clip_over: AtomicF32::new(0.0),
                output_peak: [AtomicF32::new(0.0), AtomicF32::new(0.0)],
                sc_connected: AtomicBool::new(false),
                mono_in: AtomicBool::new(false),
                sample_rate: AtomicF32::new(48_000.0),
                spectrum: Mutex::new(Some(consumer)),
                repaint: RepaintNotifier::new(),
            }),
            editor_state: editor::default_state(),
            eq: Default::default(),
            gate: Expander::new(48_000.0),
            comp: Compressor::new(48_000.0),
            gate_sc: ScFilter::default(),
            comp_sc: ScFilter::default(),
            limiter,
            delay: std::array::from_fn(|_| vec![0.0; latency + 1]),
            delay_pos: 0,
            spectrum: producer,
            sample_rate: 48_000.0,
            bypass_mix: 0.0,
            mono_in: false,
            repaint_counter: 0,
            test_signal: cfg!(debug_assertions) && std::env::var_os("FP_TEST_SIGNAL").is_some(),
            test_n: 0,
        }
    }
}

/// Kick, snare and a sung line over a little noise.
fn test_sample(n: &mut u64, sample_rate: f32) -> [f32; 2] {
    let t = *n as f32 / sample_rate;
    *n += 1;
    let noise = ((*n as f32 * 12.9898).sin() * 43758.547).rem_euclid(1.0) * 2.0 - 1.0;
    let beat = (t * 2.0).fract();
    let kick = 0.4 * (-beat * 13.0).exp() * (std::f32::consts::TAU * 54.0 * t).sin();
    let snare = 0.22 * (-((t * 2.0 + 0.5).fract()) * 17.0).exp() * noise;
    let f0 = 220.0 * (1.0 + 0.01 * (std::f32::consts::TAU * 5.0 * t).sin());
    let voice: f32 = (1..=10).map(|k| (std::f32::consts::TAU * f0 * k as f32 * t).sin() / k as f32).sum();
    let phrase = (t % 3.0) < 2.2;
    let v = if phrase { 0.12 * voice } else { 0.0 };
    [kick + snare + v + 0.003 * noise, kick + 0.85 * snare + v - 0.003 * noise]
}

fn sc_settings(p: &ScParams) -> ScSettings {
    ScSettings { on: p.on.value(), kind: p.kind.value().dsp(), freq: p.freq.value() as f64, bw: p.bw.value() as f64 }
}

impl FChannel {
    fn latency(&self) -> usize {
        self.limiter.latency()
    }

    /// Reads a delay line `k` (written this sample) at the limiter's latency.
    #[inline]
    fn delayed(&mut self, k: usize, x: f64) -> f64 {
        let line = &mut self.delay[k];
        let len = line.len();
        line[self.delay_pos] = x;
        line[(self.delay_pos + 1) % len]
    }

    fn update_filters(&mut self) {
        let p = &self.params;
        let sr = self.sample_rate as f64;
        let filters: [BandFilter; 4] = std::array::from_fn(|k| {
            let b = &p.bands[k];
            BandFilter::design(&BandSettings { on: b.on.value(), kind: b.kind(), freq: b.freq.smoothed.previous_value() as f64, gain_db: b.gain.smoothed.previous_value() as f64, q: b.q.smoothed.previous_value() as f64 }, sr)
        });
        self.eq.iter_mut().for_each(|e| e.set(&filters));
        self.gate_sc.set(&sc_settings(&p.gate_sc), sr);
        self.comp_sc.set(&sc_settings(&p.comp_sc), sr);
    }
}

impl Plugin for FChannel {
    const NAME: &'static str = "F-Channel";
    const VENDOR: &'static str = breakers_kit::SUITE.vendor;
    const URL: &'static str = breakers_kit::SUITE.url;
    const EMAIL: &'static str = breakers_kit::SUITE.email;
    const VERSION: &'static str = env!("CARGO_PKG_VERSION");

    const AUDIO_IO_LAYOUTS: &'static [AudioIOLayout] = &[
        AudioIOLayout {
            main_input_channels: NonZeroU32::new(2),
            main_output_channels: NonZeroU32::new(2),
            aux_input_ports: &[new_nonzero_u32(2)],
            names: PortNames { aux_inputs: &["Side Chain"], ..PortNames::const_default() },
            ..AudioIOLayout::const_default()
        },
        AudioIOLayout {
            main_input_channels: NonZeroU32::new(1),
            main_output_channels: NonZeroU32::new(2),
            aux_input_ports: &[new_nonzero_u32(1)],
            names: PortNames { aux_inputs: &["Side Chain"], ..PortNames::const_default() },
            ..AudioIOLayout::const_default()
        },
        AudioIOLayout {
            main_input_channels: NonZeroU32::new(1),
            main_output_channels: NonZeroU32::new(1),
            aux_input_ports: &[new_nonzero_u32(1)],
            names: PortNames { aux_inputs: &["Side Chain"], ..PortNames::const_default() },
            ..AudioIOLayout::const_default()
        },
    ];

    type Editor = nice_plug_egui::EguiEditor<editor::FChannelEditor>;
    type SysExMessage = ();
    type BackgroundTask = ();

    fn params(&self) -> Arc<dyn Params> {
        self.params.clone()
    }

    fn editor(&mut self, _async_executor: AsyncExecutor<Self>) -> Option<Self::Editor> {
        editor::create(self.params.clone(), self.shared.clone(), craft_gui::window::remember(&self.editor_state, &self.params.window, factory::PLUGIN))
    }

    fn activate(&mut self, layout: &AudioIOLayout, buffer_config: &BufferConfig, context: &mut impl ActivateContext<Self>) -> bool {
        self.sample_rate = buffer_config.sample_rate;
        self.shared.sample_rate.store(self.sample_rate, Ordering::Relaxed);
        self.mono_in = layout.main_input_channels.map_or(2, |c| c.get()) == 1;
        self.shared.mono_in.store(self.mono_in && layout.main_output_channels.map_or(1, |c| c.get()) == 2, Ordering::Relaxed);
        self.gate = Expander::new(self.sample_rate);
        self.comp = Compressor::new(self.sample_rate);
        self.limiter = Limiter::new(self.sample_rate);
        let latency = self.latency();
        self.delay = std::array::from_fn(|_| vec![0.0; latency + 1]);
        self.delay_pos = 0;
        self.gate_sc = ScFilter::default();
        self.comp_sc = ScFilter::default();
        self.update_filters();
        context.set_latency_samples(latency as u32);
        true
    }

    fn reset(&mut self) {
        self.eq.iter_mut().for_each(ChannelEq::reset);
        self.gate.reset();
        self.comp.reset();
        self.gate_sc.reset();
        self.comp_sc.reset();
        self.limiter.reset();
        self.delay.iter_mut().for_each(|d| d.fill(0.0));
        self.bypass_mix = if self.params.bypass.value() { 1.0 } else { 0.0 };
    }

    fn process(&mut self, buffer: &mut Buffer, aux: &mut AuxiliaryBuffers, _context: &mut impl ProcessContext<Self>) -> ProcessStatus {
        let num_samples = buffer.samples();
        let out_channels = buffer.channels().min(2);
        if num_samples == 0 || out_channels == 0 {
            return ProcessStatus::Normal;
        }
        let p = self.params.clone();
        let sidechain = aux.inputs.first().map(|b| b.as_slice_immutable()).filter(|s| !s.is_empty() && s[0].len() >= num_samples);
        self.shared.sc_connected.store(sidechain.is_some(), Ordering::Relaxed);
        // Mono in: only the first channel carries audio
        let in_channels = if self.mono_in { 1 } else { out_channels };
        let eq_on = p.eq_on.value();
        let eq_first = p.order.value() == Order::EqDyn;
        let gate_on = p.gate_on.value();
        let comp_on = p.comp_on.value();
        let (gate_src, comp_src) = (p.gate_sc.source.value(), p.comp_sc.source.value());
        let listen = if p.comp_sc.listen.value() { Some(false) } else if p.gate_sc.listen.value() { Some(true) } else { None };
        let phase = if p.phase.value() { -1.0 } else { 1.0 };
        let bypass_target = if p.bypass.value() { 1.0 } else { 0.0 };
        let bypass_step = 1.0 / (0.01 * self.sample_rate as f64);
        let gate_base = ExpanderSettings { gate: p.gate_mode.value() == GateMode::Gate, release_ms: p.gate_release.value(), ..ExpanderSettings::default() };
        let comp_base = CompSettings {
            attack_ms: p.comp_attack.value(),
            release_ms: p.comp_release.value(),
            arc: p.comp_arc.value(),
            vox: p.comp_mode.value() == CompMode::Vox,
            ..CompSettings::default()
        };
        let (mut gate_level, mut comp_level, mut total_gr, mut limit_gr, mut over) = (-150.0f32, -150.0f32, 0.0f32, 0.0f32, 0.0f32);
        let mut out_peak = [0.0f32; 2];
        let io = buffer.as_slice();
        for i in 0..num_samples {
            if i % UPDATE == 0 {
                for b in &p.bands {
                    b.freq.smoothed.next_step(UPDATE as u32);
                    b.gain.smoothed.next_step(UPDATE as u32);
                    b.q.smoothed.next_step(UPDATE as u32);
                }
                self.update_filters();
            }
            self.gate.settings = ExpanderSettings { threshold: p.gate_threshold.smoothed.next(), floor: p.gate_floor.smoothed.next(), ..gate_base };
            self.comp.settings = CompSettings { threshold: p.comp_threshold.smoothed.next(), ratio: p.comp_ratio.smoothed.next(), ..comp_base };
            let fader = breakers_dsp::db_to_gain(p.output.smoothed.next()) as f64;
            let rotate = p.rotate.smoothed.next() as f64;

            let mut x = [io[0][i] as f64, io[in_channels - 1][i] as f64];
            if self.test_signal {
                let t = test_sample(&mut self.test_n, self.sample_rate);
                x = [t[0] as f64, if in_channels == 1 { t[0] as f64 } else { t[1] as f64 }];
            }
            let ext = sidechain.map_or(0.0, |sc| 0.5 * (sc[0][i] + sc[sc.len().min(2) - 1][i]) as f64);

            // EQ first (the dynamics hear the EQ, Pre-EQ taps the input) or the dynamics first
            let eq = |v: [f64; 2], eqs: &mut [ChannelEq; 2]| if eq_on { [eqs[0].process(v[0]), eqs[1].process(v[1])] } else { v };
            let pre = x;
            let dyn_in = if eq_first { eq(x, &mut self.eq) } else { x };
            let dyn_mono = 0.5 * (dyn_in[0] + dyn_in[1]);
            let pick = |src: ScSource| match src {
                ScSource::Int => dyn_mono,
                ScSource::PreEq => 0.5 * (pre[0] + pre[1]),
                ScSource::Ext => ext,
            };
            let gate_key = self.gate_sc.process(pick(gate_src));
            let g = if gate_on { self.gate.process(gate_key as f32) as f64 } else { 1.0 };
            gate_level = gate_level.max(self.gate.level_db());
            // The compressor follows the gate: its internal key is the gated signal
            let comp_raw = if comp_src == ScSource::Int { dyn_mono * g } else { pick(comp_src) };
            let comp_key = self.comp_sc.process(comp_raw);
            let cgr = if comp_on { self.comp.process(comp_key as f32) } else { 0.0 };
            comp_level = comp_level.max(self.comp.energy_db());
            let gain = g * breakers_dsp::db_to_gain(-cgr) as f64;
            let dyn_out = [dyn_in[0] * gain, dyn_in[1] * gain];
            let mut gr = cgr.max(0.0) + if gate_on { -breakers_dsp::gain_to_db(g.max(1e-6) as f32) } else { 0.0 };

            let mut y = if eq_first {
                // The clip guard holds the dynamics' output, after the fader, at full scale
                self.limiter.settings = LimiterSettings { threshold: 0.0, ceiling: 0.0, release_ms: 50.0, auto_release: true };
                let (l, lg) = self.limiter.process([(dyn_out[0] * fader) as f32, (dyn_out[1] * fader) as f32]);
                limit_gr = limit_gr.max(lg);
                gr += lg;
                [l[0] as f64, l[1] as f64]
            } else {
                let e = eq(dyn_out, &mut self.eq);
                let a = self.delayed(0, e[0] * fader);
                let b = self.delayed(1, e[1] * fader);
                over = over.max(breakers_dsp::gain_to_db(a.abs().max(b.abs()) as f32).max(0.0));
                [a, b]
            };
            total_gr = total_gr.max(gr);
            // The analyzer shows the signal after the EQ
            let _ = self.spectrum.push(0.5 * (y[0] + y[1]) as f32);

            if let Some(gate_key_listen) = listen {
                let k = if gate_key_listen { gate_key } else { comp_key };
                let k = self.delayed(2, k);
                y = [k, k];
            }
            // Image: pan a mono source, rotate a stereo one
            y = if self.mono_in { breakers_dsp::florence::pan(y[0] * std::f64::consts::SQRT_2, rotate) } else { breakers_dsp::florence::rotate(y, rotate) };
            let dry = [self.delayed(3, pre[0]), self.delayed(4, pre[1])];
            self.delay_pos = (self.delay_pos + 1) % self.delay[0].len();
            self.bypass_mix += (bypass_target - self.bypass_mix).clamp(-bypass_step, bypass_step);
            for c in 0..out_channels {
                let wet = y[c] * phase;
                let out = (wet * (1.0 - self.bypass_mix) + dry[c] * self.bypass_mix) as f32;
                io[c][i] = out;
                out_peak[c] = out_peak[c].max(out.abs());
            }
        }

        if self.editor_state.is_open() {
            let s = &self.shared;
            s.gate_level.fetch_max(gate_level, Ordering::Relaxed);
            s.comp_level.fetch_max(comp_level, Ordering::Relaxed);
            s.total_gr.fetch_max(total_gr, Ordering::Relaxed);
            s.limit_gr.fetch_max(limit_gr, Ordering::Relaxed);
            s.clip_over.fetch_max(over, Ordering::Relaxed);
            for c in 0..2 {
                s.output_peak[c].fetch_max(out_peak[c.min(out_channels - 1)], Ordering::Relaxed);
            }
            self.repaint_counter += num_samples;
            if self.repaint_counter as f32 > self.sample_rate / 60.0 {
                self.repaint_counter = 0;
                s.repaint.request_repaint();
            }
        }
        ProcessStatus::Normal
    }
}

impl ClapPlugin for FChannel {
    const CLAP_ID: &'static str = "com.breakersaudio.f-channel";
    const CLAP_DESCRIPTION: Option<&'static str> = Some("Channel strip: four-band EQ with analyzer, gate/expander and compressor with side chains, clip guard, fader and image rotation");
    const CLAP_MANUAL_URL: Option<&'static str> = None;
    const CLAP_SUPPORT_URL: Option<&'static str> = None;
    const CLAP_FEATURES: &'static [ClapFeature] = &[ClapFeature::AudioEffect, ClapFeature::Equalizer, ClapFeature::Compressor, ClapFeature::Gate, ClapFeature::Stereo, ClapFeature::Mono];
}

impl Vst3Plugin for FChannel {
    const VST3_CLASS_ID: [u8; 16] = *b"BreakersFCha0650";
    const VST3_SUBCATEGORIES: &'static [Vst3SubCategory] = &[Vst3SubCategory::Fx, Vst3SubCategory::Eq, Vst3SubCategory::Dynamics];
}

nice_export_clap!(FChannel);
nice_export_vst3!(FChannel);
