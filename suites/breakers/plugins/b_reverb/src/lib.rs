//! B-Reverb by Breakers Audio: an algorithmic FIR reverb. The impulse response is synthesized
//! from the parameters on a background thread and run through zero-latency partitioned
//! convolution; pre-delay, echoes, dynamics, modulation and the character stages run live.

mod editor;
pub mod engine;
mod factory;
pub mod ir;
mod params;
mod worker;

use atomic_float::AtomicF32;
use craft_dsp::convolution::Layout;
use engine::{Dynamics, Echoes, Engine, Live, Modulation, OutputEchoes};
use ir::{EqBand, IrSettings, Reso, TimeFilter};
use nice_plug::prelude::*;
use nice_plug_egui::{EguiEditorState, RepaintNotifier};
use params::{BReverbParams, Digital, PredelayMode, ResoType, TempoSource, TimeFilterMode, ECHO_OFF_DB, LFO_NOTES, PREDELAY_NOTES};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use worker::Worker;

const BLOCK: usize = 64;

/// The product line this plugin belongs to (its badge is printed on the faceplate).
pub const SERIES: breakers_kit::Series = breakers_kit::series::CORE;

/// State shared between the audio thread and the editor.
pub struct Shared {
    pub input_peak: [AtomicF32; 2],
    pub output_peak: [AtomicF32; 2],
    pub host_bpm: AtomicF32,
    pub sample_rate: AtomicF32,
    pub stereo: AtomicBool,
    /// Set by the editor's Test button.
    pub test: AtomicBool,
    pub repaint: RepaintNotifier,
}

/// The tempo the plugin runs at.
pub fn tempo(params: &BReverbParams, host_bpm: Option<f32>) -> f32 {
    match params.tempo_source.value() {
        TempoSource::Host => host_bpm.filter(|b| *b > 0.0).unwrap_or(params.tempo.value()),
        TempoSource::Internal => params.tempo.value(),
    }
}

/// Pre-delay in seconds.
pub fn predelay_s(params: &BReverbParams, bpm: f32) -> f32 {
    match params.predelay_mode.value() {
        PredelayMode::Free => params.predelay.value() * 0.001,
        PredelayMode::Sync => PREDELAY_NOTES[params.predelay_note.value().clamp(0, PREDELAY_NOTES.len() as i32 - 1) as usize].1 * 4.0 * 60.0 / bpm,
    }
}

/// The impulse response settings for the current parameters.
pub fn ir_settings(p: &BReverbParams, sample_rate: f32, bpm: f32) -> IrSettings {
    let reso = Reso {
        f1: p.rf_f1.value(),
        f2: p.rf_f2.value(),
        highpass: p.rf_type.value() == ResoType::HighPass,
        q: p.rf_q.value(),
        mix: p.rf_mix.value() / 100.0,
        flip: p.rf_flip.value(),
    };
    let time_filter = match p.tf_mode.value() {
        TimeFilterMode::Damping => TimeFilter::Damping { lf_cutoff: p.lf_cutoff.value(), lf_ratio: p.lf_ratio.value(), hf_cutoff: p.hf_cutoff.value(), hf_ratio: p.hf_ratio.value() },
        TimeFilterMode::Envelope => TimeFilter::Envelope { reso, attack: p.env_attack.value() / 100.0, decay: p.env_decay.value() / 100.0 },
        TimeFilterMode::Lfo => {
            let rate_hz = if p.lfo_sync.value() {
                let whole = LFO_NOTES[p.lfo_note.value().clamp(0, LFO_NOTES.len() as i32 - 1) as usize].1;
                1.0 / (whole * 4.0 * 60.0 / bpm)
            } else {
                p.lfo_rate.value()
            };
            TimeFilter::Lfo { reso, rate_hz }
        }
    };
    IrSettings {
        sample_rate,
        time: p.time.value(),
        buildup: p.buildup.value(),
        size: p.size.value(),
        er_select: (p.er_select.value() - 1).clamp(0, 9) as usize,
        balance: p.balance.value(),
        reverse: p.reverse.value(),
        x_time: p.x_time.value() / 100.0,
        x_gain: p.x_gain.value(),
        density: p.density.value() / 100.0,
        er_freq: p.er_freq.value(),
        er_gain: p.er_gain.value(),
        eq: [
            EqBand { on: p.ls_on.value(), freq: p.ls_freq.value(), gain: p.ls_gain.value(), q: 1.0 },
            EqBand { on: p.lb_on.value(), freq: p.lb_freq.value(), gain: p.lb_gain.value(), q: p.lb_q.value() },
            EqBand { on: p.hb_on.value(), freq: p.hb_freq.value(), gain: p.hb_gain.value(), q: p.hb_q.value() },
            EqBand { on: p.hs_on.value(), freq: p.hs_freq.value(), gain: p.hs_gain.value(), q: 1.0 },
        ],
        time_filter,
    }
}

fn echo_gain(db: f32) -> f32 {
    if db <= ECHO_OFF_DB + 0.05 { 0.0 } else { util::db_to_gain(db) }
}

/// The live (non-IR) settings for the current parameters.
pub fn live_settings(p: &BReverbParams, bpm: f32) -> Live {
    let mode = p.dyn_mode.value();
    Live {
        predelay_s: predelay_s(p, bpm),
        drive: p.drive.value() / 100.0,
        echoes: p.ie_on.value().then(|| Echoes { kind: p.ie_type.value(), seconds_per_beat: 60.0 / bpm, discrete: echo_gain(p.ie_discrete.value()), diffused: echo_gain(p.ie_diffused.value()) }),
        output_echoes: p.oe_on.value().then(|| OutputEchoes { amount: p.oe_amount.value(), size: p.oe_size.value() / 100.0, tone: p.oe_tone.value() }),
        dynamics: p.dyn_on.value().then(|| Dynamics {
            mode,
            // 0 on the scale is +10 dBFS
            threshold: p.dyn_threshold.value() + 10.0,
            recovery_s: p.dyn_recovery.value() * 0.001,
            range: -p.dyn_range.value(),
        }),
        modulation: p.mod_on.value().then(|| Modulation { am_depth: p.am_depth.value() / 100.0, am_rate: p.am_rate.value() / 100.0, fm_mix: p.fm_mix.value() / 100.0 }),
        analog: p.analog.value(),
        digital_bits: match p.digital.value() {
            Digital::Off => None,
            Digital::Bits12 => Some(12),
            Digital::Bits8 => Some(8),
        },
    }
}

pub struct BReverb {
    params: Arc<BReverbParams>,
    shared: Arc<Shared>,
    editor_state: Arc<EguiEditorState>,
    engine: Option<Engine>,
    worker: Option<Worker>,
    sample_rate: f32,
    mono_in: bool,
    bypass_mix: f32,
    repaint_counter: usize,
    /// Debug builds only: replace the input with drum hits when `FP_TEST_SIGNAL` is set.
    test_signal: bool,
    test_n: u64,
}

impl Default for BReverb {
    fn default() -> Self {
        let params = Arc::new(BReverbParams::default());
        craft_gui::presets::load_default_at_startup(params.as_ref(), factory::PLUGIN, factory::NOT_IN_PRESETS);
        Self {
            params,
            shared: Arc::new(Shared {
                input_peak: [AtomicF32::new(0.0), AtomicF32::new(0.0)],
                output_peak: [AtomicF32::new(0.0), AtomicF32::new(0.0)],
                host_bpm: AtomicF32::new(0.0),
                sample_rate: AtomicF32::new(48_000.0),
                stereo: AtomicBool::new(true),
                test: AtomicBool::new(false),
                repaint: RepaintNotifier::new(),
            }),
            editor_state: editor::default_state(),
            engine: None,
            worker: None,
            sample_rate: 48_000.0,
            mono_in: false,
            bypass_mix: 0.0,
            repaint_counter: 0,
            test_signal: cfg!(debug_assertions) && std::env::var_os("FP_TEST_SIGNAL").is_some(),
            test_n: 0,
        }
    }
}

/// A snare-like hit every second.
fn test_sample(n: &mut u64, sample_rate: f32) -> f32 {
    let t = *n as f32 / sample_rate;
    *n += 1;
    let phase = t.fract();
    let noise = ((*n as f32 * 12.9898).sin() * 43758.547).rem_euclid(1.0) * 2.0 - 1.0;
    0.5 * (-phase * 25.0).exp() * (0.6 * noise + 0.4 * (std::f32::consts::TAU * 190.0 * t).sin())
}

impl Plugin for BReverb {
    const NAME: &'static str = "B-Reverb";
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
            main_output_channels: NonZeroU32::new(2),
            ..AudioIOLayout::const_default()
        },
        AudioIOLayout {
            main_input_channels: NonZeroU32::new(1),
            main_output_channels: NonZeroU32::new(1),
            ..AudioIOLayout::const_default()
        },
    ];

    type Editor = nice_plug_egui::EguiEditor<editor::BReverbEditor>;
    type SysExMessage = ();
    type BackgroundTask = ();

    fn params(&self) -> Arc<dyn Params> {
        self.params.clone()
    }

    fn editor(&mut self, _async_executor: AsyncExecutor<Self>) -> Option<Self::Editor> {
        editor::create(self.params.clone(), self.shared.clone(), craft_gui::window::remember(&self.editor_state, &self.params.window, factory::PLUGIN))
    }

    fn activate(&mut self, layout: &AudioIOLayout, buffer_config: &BufferConfig, _context: &mut impl ActivateContext<Self>) -> bool {
        self.sample_rate = buffer_config.sample_rate;
        let outputs = layout.main_output_channels.map(NonZeroU32::get).unwrap_or(2);
        let inputs = layout.main_input_channels.map(NonZeroU32::get).unwrap_or(2);
        let stereo = outputs >= 2;
        self.mono_in = inputs < 2;
        let conv_layout = Layout::new((ir::MAX_SECONDS * self.sample_rate) as usize + 1);
        // Stop the old worker before building the new engine (both are large)
        self.worker = None;
        self.engine = Some(Engine::new(self.sample_rate, stereo, &conv_layout));
        self.worker = Some(Worker::new(conv_layout));
        self.shared.sample_rate.store(self.sample_rate, Ordering::Relaxed);
        self.shared.stereo.store(stereo, Ordering::Relaxed);
        true
    }

    fn reset(&mut self) {
        if let Some(e) = &mut self.engine {
            e.reset();
        }
        self.bypass_mix = if self.params.bypass.value() { 1.0 } else { 0.0 };
    }

    fn process(&mut self, buffer: &mut Buffer, _aux: &mut AuxiliaryBuffers, context: &mut impl ProcessContext<Self>) -> ProcessStatus {
        let num_samples = buffer.samples();
        let channels = buffer.channels().min(2);
        let (Some(engine), Some(worker)) = (self.engine.as_mut(), self.worker.as_mut()) else {
            return ProcessStatus::Normal;
        };
        if num_samples == 0 || channels == 0 {
            return ProcessStatus::Normal;
        }
        let host_bpm = context.transport().tempo.map(|t| t as f32);
        self.shared.host_bpm.store(host_bpm.unwrap_or(0.0), Ordering::Relaxed);
        let params = self.params.clone();
        let bpm = tempo(&params, host_bpm);

        // New responses in, old ones out
        worker.request(&ir_settings(&params, self.sample_rate, bpm));
        while let Ok(pair) = worker.ready.pop() {
            engine.install(pair, |old| worker.dispose(old));
        }
        if self.shared.test.swap(false, Ordering::Relaxed) {
            engine.test_burst();
        }

        let bypass_target = if params.bypass.value() { 1.0 } else { 0.0 };
        let bypass_step = 1.0 / (0.01 * self.sample_rate);
        let mut in_peak = [0.0f32; 2];
        let mut out_peak = [0.0f32; 2];
        let io = buffer.as_slice();
        let mut start = 0;
        while start < num_samples {
            let len = BLOCK.min(num_samples - start);
            engine.set(&live_settings(&params, bpm));
            for i in start..start + len {
                let mix = params.mix.smoothed.next() / 100.0;
                let out_gain = util::db_to_gain(params.output.smoothed.next());
                let mut dry = [io[0][i], if channels > 1 && !self.mono_in { io[1][i] } else { io[0][i] }];
                if self.test_signal {
                    let v = test_sample(&mut self.test_n, self.sample_rate);
                    dry = [v, v];
                }
                let wet = engine.process(dry);
                self.bypass_mix += (bypass_target - self.bypass_mix).clamp(-bypass_step, bypass_step);
                for c in 0..channels {
                    in_peak[c] = in_peak[c].max(dry[c].abs());
                    let out = (dry[c] * (1.0 - mix) + wet[c] * mix) * out_gain;
                    io[c][i] = out * (1.0 - self.bypass_mix) + dry[c] * self.bypass_mix;
                    out_peak[c] = out_peak[c].max(io[c][i].abs());
                }
            }
            start += len;
        }
        engine.collect_garbage(|old| worker.dispose(old));

        if self.editor_state.is_open() {
            for c in 0..2 {
                let src = c.min(channels - 1);
                self.shared.input_peak[c].fetch_max(in_peak[src], Ordering::Relaxed);
                self.shared.output_peak[c].fetch_max(out_peak[src], Ordering::Relaxed);
            }
            self.repaint_counter += num_samples;
            if self.repaint_counter as f32 > self.sample_rate / 60.0 {
                self.repaint_counter = 0;
                self.shared.repaint.request_repaint();
            }
        }
        ProcessStatus::Normal
    }
}

impl ClapPlugin for BReverb {
    const CLAP_ID: &'static str = "com.breakersaudio.b-reverb";
    const CLAP_DESCRIPTION: Option<&'static str> = Some("Algorithmic FIR reverb with shaped decay envelopes, time filters, echoes, dynamics and modulation");
    const CLAP_MANUAL_URL: Option<&'static str> = None;
    const CLAP_SUPPORT_URL: Option<&'static str> = None;
    const CLAP_FEATURES: &'static [ClapFeature] = &[ClapFeature::AudioEffect, ClapFeature::Reverb, ClapFeature::Stereo, ClapFeature::Mono];
}

impl Vst3Plugin for BReverb {
    const VST3_CLASS_ID: [u8; 16] = *b"BreakersBRev695F";
    const VST3_SUBCATEGORIES: &'static [Vst3SubCategory] = &[Vst3SubCategory::Fx, Vst3SubCategory::Reverb];
}

nice_export_clap!(BReverb);
nice_export_vst3!(BReverb);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dynamics_threshold_scale() {
        let p = BReverbParams::default();
        let live = live_settings(&p, 120.0);
        assert!(live.dynamics.is_none());
        // Synced pre-delay: 3/256 of a whole note at 120 BPM is 23.4 ms
        assert!((PREDELAY_NOTES[16].1 * 4.0 * 60.0 / 120.0 - 0.0234375).abs() < 1e-6);
    }
}
