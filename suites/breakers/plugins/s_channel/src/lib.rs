//! S-Channel by Breakers Audio: an all-in-one channel strip. Five modules in any order (Pre,
//! Gate, DS, EQ and Comp), each working in stereo, dual mono or mid/side with its own settings
//! for each side, and a master section with input and output faders, a brickwall limiter,
//! monitor modes and VU meters.

mod editor;
mod factory;
mod params;

use atomic_float::AtomicF32;
use breakers_dsp::session::{self as dsp, Channel, ChannelMeters, ChannelSettings};
use nice_plug::prelude::*;
use nice_plug_egui::{EguiEditorState, RepaintNotifier};
use params::{CompType, DsShape, GateMode, Monitor, SChannelParams, SatType, SideParams, Slope, Thump};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

/// The product line this plugin belongs to.
pub const SERIES: breakers_kit::Series = breakers_kit::series::SESSION;

/// Parameters are read (and filters redesigned) at most this often while they glide.
const CHUNK: usize = 32;

/// State shared between the audio thread and the editor (maxima since the editor last read
/// them; reductions in dB, levels linear).
pub struct Shared {
    pub gate: [AtomicF32; 2],
    /// DS band 1 sides, then band 2 sides.
    pub ds: [AtomicF32; 4],
    pub comp: [AtomicF32; 2],
    pub limiter: AtomicF32,
    pub input: [AtomicF32; 2],
    pub output: [AtomicF32; 2],
    /// Block RMS of the input (after the input faders) and the output.
    pub input_rms: [AtomicF32; 2],
    pub output_rms: [AtomicF32; 2],
    pub listening: AtomicBool,
    /// The plugin runs on a mono track.
    pub mono: AtomicBool,
    pub sc_connected: AtomicBool,
    pub sample_rate: AtomicF32,
    pub repaint: RepaintNotifier,
}

impl Shared {
    fn new() -> Self {
        let z = || AtomicF32::new(0.0);
        Self {
            gate: [z(), z()],
            ds: [z(), z(), z(), z()],
            comp: [z(), z()],
            limiter: z(),
            input: [z(), z()],
            output: [z(), z()],
            input_rms: [z(), z()],
            output_rms: [z(), z()],
            listening: AtomicBool::new(false),
            mono: AtomicBool::new(false),
            sc_connected: AtomicBool::new(false),
            sample_rate: AtomicF32::new(48_000.0),
            repaint: RepaintNotifier::new(),
        }
    }
}

pub struct SChannel {
    params: Arc<SChannelParams>,
    shared: Arc<Shared>,
    editor_state: Arc<EguiEditorState>,
    channel: Channel,
    mono: bool,
    /// The bypassed signal is delayed like the processed one.
    bypass_delay: Vec<[f32; 2]>,
    bypass_pos: usize,
    sample_rate: f32,
    bypass_mix: f32,
    repaint_counter: usize,
    /// Debug builds only: replace the input with a drum, bass and vocal-like loop when
    /// `FP_TEST_SIGNAL` is set, so the standalone's dummy backend can exercise the meters.
    test_signal: bool,
    test_n: u64,
}

impl Default for SChannel {
    fn default() -> Self {
        let params = Arc::new(SChannelParams::default());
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
        let channel = Channel::new(48_000.0);
        let latency = channel.latency();
        Self {
            params,
            shared: Arc::new(Shared::new()),
            editor_state: editor::default_state(),
            channel,
            mono: false,
            bypass_delay: vec![[0.0; 2]; latency + 1],
            bypass_pos: 0,
            sample_rate: 48_000.0,
            bypass_mix: 0.0,
            repaint_counter: 0,
            test_signal: cfg!(debug_assertions) && std::env::var_os("FP_TEST_SIGNAL").is_some(),
            test_n: 0,
        }
    }
}

/// A two-bar loop at 100 BPM: kick, snare, a bass line and a sung-like tone with sibilant
/// bursts, panned a little apart.
fn test_sample(n: &mut u64, sample_rate: f32) -> [f32; 2] {
    use std::f32::consts::TAU;
    let t = *n as f32 / sample_rate;
    *n += 1;
    let beat = t % 0.6;
    let noise = ((*n as f32 * 12.9898).sin() * 43758.547).rem_euclid(1.0) * 2.0 - 1.0;
    let kick = 0.7 * (TAU * (48.0 + 80.0 * (-beat * 30.0).exp()) * beat).sin() * (-beat * 8.0).exp();
    let snare = if (t / 0.6) as u32 % 2 == 1 { 0.4 * noise * (-beat * 20.0).exp() } else { 0.0 };
    let note = [55.0, 55.0, 65.4, 49.0][(t / 1.2) as usize % 4];
    let bass = 0.2 * (TAU * note * t).sin();
    let f0 = 220.0 * (1.0 + 0.01 * (TAU * 5.0 * t).sin());
    let voice: f32 = (1..=6).map(|k| (TAU * f0 * k as f32 * t).sin() / k as f32).sum::<f32>() * 0.12 * (0.5 + 0.5 * (TAU * 0.4 * t).sin().abs());
    let ess = if (t % 2.4) > 2.1 { 0.08 * noise } else { 0.0 };
    let c = kick + bass + snare * 0.7;
    [c + 0.8 * voice + ess, c + 0.6 * voice + 0.7 * ess + 0.1 * snare]
}

/// One side's settings from its parameters (floats advance their smoothers by `n` samples).
fn side(s: &SideParams, n: u32) -> (dsp::PreSide, dsp::GateSide, dsp::DsSide, dsp::EqSide, dsp::CompSide) {
    let f = |p: &FloatParam| p.smoothed.next_step(n);
    let slope = |v: Slope| match v {
        Slope::S6 => dsp::Slope::S6,
        Slope::S12 => dsp::Slope::S12,
        Slope::S18 => dsp::Slope::S18,
        Slope::S24 => dsp::Slope::S24,
    };
    let pre = dsp::PreSide {
        sat_on: s.sat_on.value(),
        sat_type: match s.sat_type.value() {
            SatType::Odd => dsp::SatType::Odd,
            SatType::Even => dsp::SatType::Even,
            SatType::Heavy => dsp::SatType::Heavy,
            SatType::Crush => dsp::SatType::Crush,
        },
        sat: f(&s.sat) * 0.01,
        hp_on: s.hp_on.value(),
        hp_freq: f(&s.hp_freq),
        hp_slope: slope(s.hp_slope.value()),
        hp_res: f(&s.hp_res),
        lp_on: s.lp_on.value(),
        lp_freq: f(&s.lp_freq),
        lp_slope: slope(s.lp_slope.value()),
        lp_res: f(&s.lp_res),
        thump_on: s.thump_on.value(),
        thump_db: if s.thump.value() == Thump::Four { 4.0 } else { 2.0 },
    };
    let gate = dsp::GateSide {
        expander: s.gate_mode.value() == GateMode::Exp,
        threshold: f(&s.gate_threshold),
        floor: f(&s.gate_floor),
        close: f(&s.gate_close),
        attack_ms: f(&s.gate_attack),
        release_ms: f(&s.gate_release),
        sc_hp: f(&s.gate_sc_hp),
        sc_lp: f(&s.gate_sc_lp),
    };
    let band = |b: &params::DsBandParams| dsp::DsBand {
        on: b.on.value(),
        shape: match b.shape.value() {
            DsShape::LowShelf => dsp::DsShape::LowShelf,
            DsShape::Bell => dsp::DsShape::Bell,
            DsShape::Narrow => dsp::DsShape::Notch,
            DsShape::HighShelf => dsp::DsShape::HighShelf,
        },
        freq: f(&b.freq),
        threshold: f(&b.threshold),
        listen: b.listen.value(),
    };
    let ds = dsp::DsSide { bands: [band(&s.ds1), band(&s.ds2)] };
    let eqb = |b: &params::EqBandParams| dsp::EqBand { on: b.on.value(), kind: b.kind.value().clamp(0, 2) as u8, gain: f(&b.gain), freq: f(&b.freq), q: f(&b.q) };
    let eq = dsp::EqSide { high: eqb(&s.eq_high), mid: eqb(&s.eq_mid), tone: eqb(&s.eq_tone), low: eqb(&s.eq_low) };
    let comp = dsp::CompSide {
        kind: match s.comp_type.value() {
            CompType::Vca => dsp::CompKind::Vca,
            CompType::Fet => dsp::CompKind::Fet,
            CompType::Opt => dsp::CompKind::Opt,
            CompType::Soft => dsp::CompKind::Soft,
        },
        threshold: f(&s.comp_threshold),
        ratio: f(&s.comp_ratio),
        attack_ms: f(&s.comp_attack),
        release_ms: f(&s.comp_release),
        mix: f(&s.comp_mix) * 0.01,
        output_db: f(&s.comp_output),
        ls_on: s.comp_ls_on.value(),
        ls_gain: f(&s.comp_ls_gain),
        ls_freq: f(&s.comp_ls_freq),
        bell_on: s.comp_bell_on.value(),
        bell_gain: f(&s.comp_bell_gain),
        bell_freq: f(&s.comp_bell_freq),
        hp_on: s.comp_hp_on.value(),
        hp_freq: f(&s.comp_hp_freq),
        listen: s.comp_listen.value(),
    };
    (pre, gate, ds, eq, comp)
}

/// All settings, advancing the smoothers by `n` samples. On a mono track side 1 drives both.
fn settings(p: &SChannelParams, n: u32, mono: bool) -> ChannelSettings {
    let a = side(&p.a, n);
    let b = side(&p.b, n);
    let b = if mono { a } else { b };
    let modules = p.modules();
    let f = |x: &FloatParam| x.smoothed.next_step(n);
    let (in_l, in_r, out_l, out_r) = (f(&p.input_l), f(&p.input_r), f(&p.output_l), f(&p.output_r));
    ChannelSettings {
        pre: [a.0, b.0],
        gate: [a.1, b.1],
        ds: [a.2, b.2],
        eq: [a.3, b.3],
        comp: [a.4, b.4],
        on: modules.map(|m| m.on.value()),
        mode: modules.map(|m| if mono { dsp::StereoMode::Stereo } else { m.mode.value().dsp() }),
        order: dsp::order_from_index(p.order.value().max(0) as usize),
        gate_filters: p.gate_filters.value(),
        gate_ext: p.gate_ext.value(),
        ds_ext: p.ds_ext.value(),
        ds_output_db: f(&p.ds_output),
        comp_filters: p.comp_filters.value(),
        comp_ext: p.comp_ext.value(),
        master: dsp::MasterSettings {
            input_db: [in_l, if mono { in_l } else { in_r }],
            output_db: [out_l, if mono { out_l } else { out_r }],
            phase: [p.phase_l.value(), if mono { p.phase_l.value() } else { p.phase_r.value() }],
            limit_on: p.limit_on.value(),
            limit_db: f(&p.limit),
            monitor: if mono {
                dsp::Monitor::Stereo
            } else {
                match p.monitor.value() {
                    Monitor::Stereo => dsp::Monitor::Stereo,
                    Monitor::Mono => dsp::Monitor::Mono,
                    Monitor::Left => dsp::Monitor::Left,
                    Monitor::Right => dsp::Monitor::Right,
                    Monitor::Mid => dsp::Monitor::Mid,
                    Monitor::Side => dsp::Monitor::Side,
                }
            },
        },
    }
}

impl Plugin for SChannel {
    const NAME: &'static str = "S-Channel";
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
            main_output_channels: NonZeroU32::new(1),
            aux_input_ports: &[new_nonzero_u32(1)],
            names: PortNames { aux_inputs: &["Side Chain"], ..PortNames::const_default() },
            ..AudioIOLayout::const_default()
        },
    ];

    type Editor = nice_plug_egui::EguiEditor<editor::SChannelEditor>;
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
        self.channel = Channel::new(self.sample_rate);
        let latency = self.channel.latency();
        self.bypass_delay = vec![[0.0; 2]; latency + 1];
        self.bypass_pos = 0;
        context.set_latency_samples(latency as u32);
        true
    }

    fn reset(&mut self) {
        self.channel.reset();
        self.bypass_delay.iter_mut().for_each(|d| *d = [0.0; 2]);
        self.bypass_mix = if self.params.bypass.value() { 1.0 } else { 0.0 };
    }

    fn process(&mut self, buffer: &mut Buffer, aux: &mut AuxiliaryBuffers, _context: &mut impl ProcessContext<Self>) -> ProcessStatus {
        let num_samples = buffer.samples();
        let channels = buffer.channels().min(2);
        if num_samples == 0 || channels == 0 {
            return ProcessStatus::Normal;
        }
        let p = self.params.clone();
        let sidechain = aux.inputs.first().map(|b| b.as_slice_immutable()).filter(|s| !s.is_empty() && s[0].len() >= num_samples);
        self.shared.sc_connected.store(sidechain.is_some(), Ordering::Relaxed);
        let bypass_target = if p.bypass.value() { 1.0 } else { 0.0 };
        let bypass_step = 1.0 / (0.01 * self.sample_rate);
        let mut meters = ChannelMeters::default();
        let (mut in_ms, mut out_ms) = ([0.0f32; 2], [0.0f32; 2]);
        let io = buffer.as_slice();
        let mut start = 0;
        while start < num_samples {
            let n = CHUNK.min(num_samples - start);
            self.channel.set(settings(&p, n as u32, self.mono));
            for i in start..start + n {
                let mut x = [io[0][i], io[channels - 1][i]];
                if self.test_signal {
                    x = test_sample(&mut self.test_n, self.sample_rate);
                }
                let ext = sidechain.map_or([0.0; 2], |sc| [sc[0][i], sc[sc.len().min(2) - 1][i]]);
                let before = meters.input;
                meters.input = [0.0; 2];
                let y = self.channel.process(x, ext, &mut meters);
                for c in 0..2 {
                    in_ms[c] += meters.input[c] * meters.input[c];
                    out_ms[c] += y[c] * y[c];
                }
                meters.input = [before[0].max(meters.input[0]), before[1].max(meters.input[1])];
                let len = self.bypass_delay.len();
                let read = (self.bypass_pos + 1) % len;
                let dry = self.bypass_delay[read];
                self.bypass_delay[self.bypass_pos] = x;
                self.bypass_pos = read;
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
                s.gate[c].fetch_max(meters.gate[c], r);
                s.comp[c].fetch_max(meters.comp[c], r);
                s.ds[c].fetch_max(meters.ds[0][c], r);
                s.ds[2 + c].fetch_max(meters.ds[1][c], r);
                s.input[c].fetch_max(meters.input[c], r);
                s.output[c].fetch_max(meters.output[c], r);
                s.input_rms[c].fetch_max((in_ms[c] / num_samples as f32).sqrt(), r);
                s.output_rms[c].fetch_max((out_ms[c] / num_samples as f32).sqrt(), r);
            }
            s.limiter.fetch_max(meters.limiter, r);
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

impl ClapPlugin for SChannel {
    const CLAP_ID: &'static str = "com.breakersaudio.s-channel";
    const CLAP_DESCRIPTION: Option<&'static str> = Some("All-in-one channel strip: saturation and filters, gate, dynamic EQ, equalizer and compressor in any order, with stereo, dual and mid/side modes");
    const CLAP_MANUAL_URL: Option<&'static str> = None;
    const CLAP_SUPPORT_URL: Option<&'static str> = None;
    const CLAP_FEATURES: &'static [ClapFeature] = &[ClapFeature::AudioEffect, ClapFeature::Equalizer, ClapFeature::Compressor, ClapFeature::Gate, ClapFeature::Distortion, ClapFeature::Limiter, ClapFeature::Stereo, ClapFeature::Mono];
}

impl Vst3Plugin for SChannel {
    const VST3_CLASS_ID: [u8; 16] = *b"BreakersSChan001";
    const VST3_SUBCATEGORIES: &'static [Vst3SubCategory] = &[Vst3SubCategory::Fx, Vst3SubCategory::Eq, Vst3SubCategory::Dynamics];
}

nice_export_clap!(SChannel);
nice_export_vst3!(SChannel);
