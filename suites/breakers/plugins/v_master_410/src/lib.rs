//! V-Master 410 by Breakers Audio: a mastering transfer console. Input (gain, tape
//! equalization, polarity, transpose, balance and a 90 degree phase shift), a stepped four-band
//! Tone equalizer, a Limiter with three gain curves and side-chain filters, a stepped Filter
//! module and an Output section with a spreader, monitor modes and a fold-out meter bridge.
//! Tone, Limiter and Filter can be put in any order; each module works in stereo, dual or
//! mid/side with separate settings for each side.

mod editor;
mod factory;
mod params;

use atomic_float::AtomicF32;
use breakers_dsp::transfer::{self as dsp, Transfer, TransferMeters, TransferSettings};
use craft_dsp::dsp::DelayLine;
use nice_plug::prelude::*;
use nice_plug_egui::{EguiEditorState, RepaintNotifier};
use params::{LimiterType, Monitor, Phase, SideParams, VMaster410Params};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::Arc;

/// The product line this plugin belongs to.
pub const SERIES: breakers_kit::Series = breakers_kit::series::VINTAGE;

/// Parameters are read (and filters redesigned) at most this often while they glide.
const CHUNK: usize = 32;
/// The correlation meters' averaging time.
const CORRELATION_S: f32 = 0.3;

/// State shared between the audio thread and the editor (maxima since the editor last read
/// them; levels linear, reductions in dB).
pub struct Shared {
    pub input: [AtomicF32; 2],
    pub output: [AtomicF32; 2],
    pub input_rms: [AtomicF32; 2],
    pub output_rms: [AtomicF32; 2],
    pub gr: [AtomicF32; 2],
    /// Phase correlation (-1 .. +1) after the Input module and at the output.
    pub corr_in: AtomicF32,
    pub corr_out: AtomicF32,
    pub listening: AtomicBool,
    /// The plugin runs on a mono track.
    pub mono: AtomicBool,
    pub latency: AtomicU32,
    pub sample_rate: AtomicF32,
    pub repaint: RepaintNotifier,
}

impl Shared {
    fn new() -> Self {
        let z = || AtomicF32::new(0.0);
        Self {
            input: [z(), z()],
            output: [z(), z()],
            input_rms: [z(), z()],
            output_rms: [z(), z()],
            gr: [z(), z()],
            corr_in: AtomicF32::new(1.0),
            corr_out: AtomicF32::new(1.0),
            listening: AtomicBool::new(false),
            mono: AtomicBool::new(false),
            latency: AtomicU32::new(0),
            sample_rate: AtomicF32::new(48_000.0),
            repaint: RepaintNotifier::new(),
        }
    }
}

/// A running phase correlation: averaged products of the two channels.
#[derive(Default)]
struct Correlation {
    xy: f32,
    xx: f32,
    yy: f32,
}

impl Correlation {
    #[inline]
    fn push(&mut self, v: [f32; 2], k: f32) {
        self.xy += (v[0] * v[1] - self.xy) * k;
        self.xx += (v[0] * v[0] - self.xx) * k;
        self.yy += (v[1] * v[1] - self.yy) * k;
    }

    /// +1 for silence (nothing to disagree about).
    fn value(&self) -> f32 {
        let d = (self.xx * self.yy).sqrt();
        if d < 1e-12 { 1.0 } else { (self.xy / d).clamp(-1.0, 1.0) }
    }
}

pub struct VMaster410 {
    params: Arc<VMaster410Params>,
    shared: Arc<Shared>,
    editor_state: Arc<EguiEditorState>,
    console: Transfer,
    mono: bool,
    latency: usize,
    /// The bypassed signal is delayed like the processed one.
    dry: [DelayLine; 2],
    sample_rate: f32,
    bypass_mix: f32,
    corr_in: Correlation,
    corr_out: Correlation,
    repaint_counter: usize,
    /// Debug builds only: replace the input with a drum, bass and chord loop when
    /// `FP_TEST_SIGNAL` is set, so the standalone's dummy backend can exercise the meters.
    test_signal: bool,
    test_n: u64,
}

impl Default for VMaster410 {
    fn default() -> Self {
        let params = Arc::new(VMaster410Params::default());
        craft_gui::presets::load_default_at_startup(params.as_ref(), factory::PLUGIN, factory::NOT_IN_PRESETS);
        // Debug builds only: start with a factory preset (by name), for screenshots
        if let (true, Some(name)) = (cfg!(debug_assertions), std::env::var_os("FP_PRESET")) {
            if let Some(f) = factory::FACTORY.iter().find(|f| std::ffi::OsStr::new(f.name) == name) {
                let map: std::collections::HashMap<String, ParamPtr> = params.param_map().into_iter().map(|(id, p, _)| (id, p)).collect();
                for (id, v) in f.values {
                    let p = map[*id];
                    // SAFETY: nothing else uses the parameters while the plugin is being constructed
                    unsafe {
                        let norm = match v {
                            craft_gui::presets::Val::F(x) => p.preview_normalized(*x),
                            craft_gui::presets::Val::B(b) => *b as u8 as f32,
                            craft_gui::presets::Val::E(e) => p.string_to_normalized_value(e).unwrap_or(0.0),
                        };
                        p._internal_set_normalized_value(norm);
                    }
                }
            }
        }
        let capacity = Transfer::latency_for(false, 48_000.0) + 1;
        Self {
            params,
            shared: Arc::new(Shared::new()),
            editor_state: editor::default_state(),
            console: Transfer::new(48_000.0),
            mono: false,
            latency: 0,
            dry: [DelayLine::new(capacity), DelayLine::new(capacity)],
            sample_rate: 48_000.0,
            bypass_mix: 0.0,
            corr_in: Correlation::default(),
            corr_out: Correlation::default(),
            repaint_counter: 0,
            test_signal: cfg!(debug_assertions) && std::env::var_os("FP_TEST_SIGNAL").is_some(),
            test_n: 0,
        }
    }
}

/// A two-bar loop at 120 BPM: kick, snare, hats, a bass line and a wide chord pad.
fn test_sample(n: &mut u64, sample_rate: f32) -> [f32; 2] {
    use std::f32::consts::TAU;
    let t = *n as f32 / sample_rate;
    *n += 1;
    let beat = t % 0.5;
    let eighth = t % 0.25;
    let noise = ((*n as f32 * 12.9898).sin() * 43758.547).rem_euclid(1.0) * 2.0 - 1.0;
    let kick = 0.8 * (TAU * (50.0 + 90.0 * (-beat * 35.0).exp()) * beat).sin() * (-beat * 7.0).exp();
    let snare = if (t / 0.5) as u32 % 2 == 1 { 0.35 * noise * (-beat * 18.0).exp() } else { 0.0 };
    let hat = 0.06 * noise * (-eighth * 60.0).exp();
    let note = [41.2, 41.2, 55.0, 49.0][(t / 1.0) as usize % 4];
    let bass = 0.25 * (TAU * note * t).sin() + 0.06 * (TAU * 2.0 * note * t).sin();
    let pad = |f: f32, d: f32| (1..=4).map(|k| (TAU * f * k as f32 * t + d).sin() / (k * k) as f32).sum::<f32>() * 0.05;
    let c = kick + bass + snare;
    // About -6 dBFS peaks, around the reference level in RMS
    let g = 0.5;
    [g * (c + hat * 0.7 + pad(220.0, 0.0) + pad(277.2, 0.3)), g * (c + hat + pad(220.0, 1.2) + pad(329.6, 0.9))]
}

/// One side's settings from its parameters (floats advance their smoothers by `n` samples).
fn side(s: &SideParams, n: u32) -> (dsp::InputSide, dsp::ToneSide, dsp::LimiterSide, dsp::FilterSide) {
    let f = |p: &FloatParam| p.smoothed.next_step(n);
    let input = dsp::InputSide { gain_db: f(&s.in_gain), tape: s.tape.value().dsp(), pole: s.pole.value() };
    let mut tone = dsp::ToneSide::default();
    for (b, p) in tone.bands.iter_mut().zip(s.bands()) {
        *b = dsp::ToneBand { on: p.on.value(), freq: p.freq.value().clamp(0, 4) as usize, gain_db: f(&p.gain), shape: p.shape.value().dsp(), solo: p.solo.value() };
    }
    let limiter = dsp::LimiterSide {
        recovery: s.recovery.value().clamp(1, 6) as u8,
        makeup_db: f(&s.makeup),
        ratio: f(&s.ratio),
        mix: f(&s.mix) * 0.01,
        hp_on: s.sc_hp_on.value(),
        hp_freq: f(&s.sc_hp),
        bell_on: s.sc_bell_on.value(),
        bell_freq: f(&s.sc_bell),
        bell_db: f(&s.sc_bell_gain),
        lp_on: s.sc_lp_on.value(),
        lp_freq: f(&s.sc_lp),
        listen: s.sc_listen.value(),
    };
    let filter = dsp::FilterSide { hp: s.hp.value().max(0) as usize, presence: s.presence.value().max(0) as usize, presence_db: f(&s.presence_gain), lp: s.lp.value().max(0) as usize };
    (input, tone, limiter, filter)
}

/// All settings, advancing the smoothers by `n` samples.
fn settings(p: &VMaster410Params, n: u32, mono: bool) -> TransferSettings {
    let a = side(&p.a, n);
    let b = side(&p.b, n);
    let f = |x: &FloatParam| x.smoothed.next_step(n);
    TransferSettings {
        input: dsp::InputSettings {
            on: p.input.on.value(),
            mode: p.input.mode.value().dsp(),
            sides: [a.0, b.0],
            transpose: p.transpose.value(),
            balance_db: f(&p.balance),
            phase: match p.phase.value() {
                Phase::Stereo => dsp::PhaseShift::Stereo,
                Phase::Left90 => dsp::PhaseShift::Left90,
                Phase::Right90 => dsp::PhaseShift::Right90,
            },
        },
        tone: dsp::ToneSettings { on: p.tone.on.value(), mode: p.tone.mode.value().dsp(), sides: [a.1, b.1] },
        limiter: dsp::LimiterSettings {
            on: p.limiter.on.value(),
            mode: p.limiter.mode.value().dsp(),
            kind: match p.lim_type.value() {
                LimiterType::Original => dsp::LimiterType::Original,
                LimiterType::Modern => dsp::LimiterType::Modern,
                LimiterType::Limit => dsp::LimiterType::Limit,
            },
            sc_on: p.sc_on.value(),
            sides: [a.2, b.2],
        },
        filter: dsp::FilterSettings { on: p.filter.on.value(), mode: p.filter.mode.value().dsp(), sides: [a.3, b.3] },
        order: dsp::ORDERS[p.order.value().clamp(0, dsp::ORDERS.len() as i32 - 1) as usize],
        output: dsp::OutputSettings {
            spread_db: f(&p.spread),
            monitor: match p.monitor.value() {
                Monitor::Left => dsp::Monitor::Left,
                Monitor::Stereo => dsp::Monitor::Stereo,
                Monitor::Right => dsp::Monitor::Right,
                Monitor::Mid => dsp::Monitor::Mid,
                Monitor::Mono => dsp::Monitor::Mono,
                Monitor::Side => dsp::Monitor::Side,
            },
            level_db: [f(&p.out_l), f(&p.out_r)],
        },
        mono,
    }
}

impl VMaster410 {
    fn set_latency(&mut self, latency: usize) {
        self.latency = latency;
        self.dry.iter_mut().for_each(|d| d.set_delay(latency));
        self.shared.latency.store(latency as u32, Ordering::Relaxed);
    }
}

impl Plugin for VMaster410 {
    const NAME: &'static str = "V-Master 410";
    const VENDOR: &'static str = breakers_kit::SUITE.vendor;
    const URL: &'static str = breakers_kit::SUITE.url;
    const EMAIL: &'static str = breakers_kit::SUITE.email;
    const VERSION: &'static str = env!("CARGO_PKG_VERSION");

    const AUDIO_IO_LAYOUTS: &'static [AudioIOLayout] = &[
        AudioIOLayout {
            main_input_channels: NonZeroU32::new(2),
            main_output_channels: NonZeroU32::new(2),
            ..AudioIOLayout::const_default()
        },
        AudioIOLayout {
            main_input_channels: NonZeroU32::new(1),
            main_output_channels: NonZeroU32::new(1),
            ..AudioIOLayout::const_default()
        },
    ];

    type Editor = nice_plug_egui::EguiEditor<editor::VMaster410Editor>;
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
        self.mono = layout.main_output_channels.map_or(2, |c| c.get()) == 1;
        self.shared.mono.store(self.mono, Ordering::Relaxed);
        self.shared.sample_rate.store(self.sample_rate, Ordering::Relaxed);
        self.console = Transfer::new(self.sample_rate);
        let capacity = Transfer::latency_for(false, self.sample_rate) + 1;
        self.dry = [DelayLine::new(capacity), DelayLine::new(capacity)];
        let latency = self.console.set_live(self.params.live.value());
        self.console.set(settings(&self.params, 0, self.mono));
        self.set_latency(latency);
        context.set_latency_samples(latency as u32);
        true
    }

    fn reset(&mut self) {
        self.console.reset();
        self.dry.iter_mut().for_each(DelayLine::reset);
        self.bypass_mix = if self.params.bypass.value() { 1.0 } else { 0.0 };
    }

    fn process(&mut self, buffer: &mut Buffer, _aux: &mut AuxiliaryBuffers, context: &mut impl ProcessContext<Self>) -> ProcessStatus {
        let num_samples = buffer.samples();
        let channels = buffer.channels().min(2);
        if num_samples == 0 || channels == 0 {
            return ProcessStatus::Normal;
        }
        let p = self.params.clone();
        let latency = self.console.set_live(p.live.value());
        if latency != self.latency {
            self.set_latency(latency);
            context.set_latency_samples(latency as u32);
        }
        let bypass_target = if p.bypass.value() { 1.0 } else { 0.0 };
        let bypass_step = 1.0 / (0.01 * self.sample_rate);
        let k = 1.0 - (-1.0 / (CORRELATION_S * self.sample_rate)).exp();
        let mut meters = TransferMeters::default();
        let (mut in_ms, mut out_ms) = ([0.0f32; 2], [0.0f32; 2]);
        let io = buffer.as_slice();
        let mut start = 0;
        while start < num_samples {
            let n = CHUNK.min(num_samples - start);
            self.console.set(settings(&p, n as u32, self.mono));
            for i in start..start + n {
                let mut x = [io[0][i], io[channels - 1][i]];
                if self.test_signal {
                    x = test_sample(&mut self.test_n, self.sample_rate);
                    if channels == 1 {
                        x = [0.5 * (x[0] + x[1]); 2];
                    }
                }
                let y = self.console.process(x, &mut meters);
                for c in 0..2 {
                    in_ms[c] += meters.input_now[c] * meters.input_now[c];
                    out_ms[c] += meters.output_now[c] * meters.output_now[c];
                }
                self.corr_in.push(meters.input_now, k);
                self.corr_out.push(meters.output_now, k);
                let dry = [self.dry[0].process(x[0]), self.dry[1].process(x[1])];
                self.bypass_mix += (bypass_target - self.bypass_mix).clamp(-bypass_step, bypass_step);
                for c in 0..channels {
                    io[c][i] = y[c] * (1.0 - self.bypass_mix) + dry[c] * self.bypass_mix;
                }
            }
            start += n;
        }

        if self.editor_state.is_open() {
            let s = &self.shared;
            let r = Ordering::Relaxed;
            for c in 0..2 {
                s.input[c].fetch_max(meters.input[c], r);
                s.output[c].fetch_max(meters.output[c], r);
                s.gr[c].fetch_max(meters.gr[c], r);
                s.input_rms[c].fetch_max((in_ms[c] / num_samples as f32).sqrt(), r);
                s.output_rms[c].fetch_max((out_ms[c] / num_samples as f32).sqrt(), r);
            }
            s.corr_in.store(self.corr_in.value(), r);
            s.corr_out.store(self.corr_out.value(), r);
            if meters.listening {
                s.listening.store(true, r);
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

impl ClapPlugin for VMaster410 {
    const CLAP_ID: &'static str = "com.breakersaudio.v-master-410";
    const CLAP_DESCRIPTION: Option<&'static str> = Some("Mastering transfer console: tape equalization, a stepped four-band equalizer, a three-mode limiter with side-chain filters, stepped filters, a spreader and a meter bridge");
    const CLAP_MANUAL_URL: Option<&'static str> = None;
    const CLAP_SUPPORT_URL: Option<&'static str> = None;
    const CLAP_FEATURES: &'static [ClapFeature] = &[ClapFeature::AudioEffect, ClapFeature::Mastering, ClapFeature::Equalizer, ClapFeature::Compressor, ClapFeature::Limiter, ClapFeature::Stereo, ClapFeature::Mono];
}

impl Vst3Plugin for VMaster410 {
    const VST3_CLASS_ID: [u8; 16] = *b"BreakersVMstr410";
    const VST3_SUBCATEGORIES: &'static [Vst3SubCategory] = &[Vst3SubCategory::Fx, Vst3SubCategory::Mastering, Vst3SubCategory::Eq, Vst3SubCategory::Dynamics];
}

nice_export_clap!(VMaster410);
nice_export_vst3!(VMaster410);
