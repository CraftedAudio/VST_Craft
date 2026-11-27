//! V-Tape 15 by Breakers Audio: a tube-powered quarter-inch tape machine with speed, bias, flux,
//! wow and flutter, hiss, and a slap/feedback tape delay.

mod editor;
mod factory;
mod params;

use breakers_dsp::tape::{Bias as TapeBias, Speed as TapeSpeed, Tape, TapeSettings};
use breakers_kit::classic::MeterLevels;
use craft_dsp::filter::Svf;
use nice_plug::prelude::*;
use nice_plug_egui::{EguiEditorState, RepaintNotifier};
use params::{Bias, DelayType, Monitor, Speed, VTape15Params, MAX_DELAY_MS, NOISE_OFF};
use std::sync::Arc;

/// The product line this plugin belongs to (its badge is printed on the faceplate).
pub const SERIES: breakers_kit::Series = breakers_kit::series::VINTAGE;

/// State shared between the audio thread and the editor. The meter's "input" is the level
/// after the Record control.
pub struct Shared {
    pub meter: MeterLevels,
    pub repaint: RepaintNotifier,
}

pub struct VTape15 {
    params: Arc<VTape15Params>,
    shared: Arc<Shared>,
    editor_state: Arc<EguiEditorState>,
    tape: Tape,
    echo: [Vec<f32>; 2],
    echo_mask: usize,
    echo_write: usize,
    echo_lp: [Svf; 2],
    echo_delay: f32,
    sample_rate: f32,
    bypass_mix: f32,
    repaint_counter: usize,
    /// Debug builds only: replace the input with a guitar-like test signal when `FP_TEST_SIGNAL` is set.
    test_signal: bool,
    test_n: u64,
}

impl Default for VTape15 {
    fn default() -> Self {
        let params = Arc::new(VTape15Params::default());
        craft_gui::presets::load_default_at_startup(params.as_ref(), factory::PLUGIN, factory::NOT_IN_PRESETS);
        let mut plugin = Self {
            params,
            shared: Arc::new(Shared { meter: MeterLevels::default(), repaint: RepaintNotifier::new() }),
            editor_state: editor::default_state(),
            tape: Tape::new(48_000.0),
            echo: [Vec::new(), Vec::new()],
            echo_mask: 0,
            echo_write: 0,
            echo_lp: [Svf::default(); 2],
            echo_delay: 0.0,
            sample_rate: 48_000.0,
            bypass_mix: 0.0,
            repaint_counter: 0,
            test_signal: cfg!(debug_assertions) && std::env::var_os("FP_TEST_SIGNAL").is_some(),
            test_n: 0,
        };
        plugin.allocate(48_000.0);
        plugin
    }
}

/// Plucked chords around 0 VU.
fn test_sample(n: &mut u64, sample_rate: f32) -> f32 {
    let t = *n as f32 / sample_rate;
    *n += 1;
    let beat = (t * 1.5).fract();
    let env = (-beat * 4.0).exp();
    let mut v = 0.0;
    for (k, f) in [110.0f32, 165.0, 220.0, 277.0].iter().enumerate() {
        v += (std::f32::consts::TAU * f * t).sin() / (k as f32 + 1.0);
    }
    0.2 * env * v
}

impl VTape15 {
    fn allocate(&mut self, sample_rate: f32) {
        let len = ((MAX_DELAY_MS * 0.001 + 0.05) * sample_rate) as usize;
        let len = len.next_power_of_two();
        self.echo = [vec![0.0; len], vec![0.0; len]];
        self.echo_mask = len - 1;
        self.echo_write = 0;
        self.tape = Tape::new(sample_rate);
        self.echo_delay = self.params.delay_time.value() * 0.001 * sample_rate;
    }

    fn tape_settings(&self) -> TapeSettings {
        let p = &self.params;
        let noise = p.noise.value();
        TapeSettings {
            speed: match p.speed.value() {
                Speed::Low => TapeSpeed::Low,
                Speed::High => TapeSpeed::High,
            },
            bias: match p.bias.value() {
                Bias::Nominal => TapeBias::Nominal,
                Bias::Over => TapeBias::Over,
            },
            flux: p.flux.value(),
            wow_flutter: p.wow_flutter.value(),
            noise_db: (noise > NOISE_OFF + 0.05).then_some(noise),
            input_monitor: p.monitor.value() == Monitor::Input,
        }
    }
}

impl Plugin for VTape15 {
    const NAME: &'static str = "V-Tape 15";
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

    type Editor = nice_plug_egui::EguiEditor<editor::VTape15Editor>;
    type SysExMessage = ();
    type BackgroundTask = ();

    fn params(&self) -> Arc<dyn Params> {
        self.params.clone()
    }

    fn editor(&mut self, _async_executor: AsyncExecutor<Self>) -> Option<Self::Editor> {
        editor::create(self.params.clone(), self.shared.clone(), craft_gui::window::remember(&self.editor_state, &self.params.window, factory::PLUGIN))
    }

    fn activate(&mut self, _layout: &AudioIOLayout, buffer_config: &BufferConfig, context: &mut impl ActivateContext<Self>) -> bool {
        self.sample_rate = buffer_config.sample_rate;
        self.allocate(self.sample_rate);
        context.set_latency_samples(self.tape.latency() as u32);
        true
    }

    fn reset(&mut self) {
        self.tape.reset();
        self.echo.iter_mut().for_each(|e| e.fill(0.0));
        self.echo_lp.iter_mut().for_each(Svf::reset);
        self.bypass_mix = if self.params.bypass.value() { 1.0 } else { 0.0 };
    }

    fn process(&mut self, buffer: &mut Buffer, _aux: &mut AuxiliaryBuffers, _context: &mut impl ProcessContext<Self>) -> ProcessStatus {
        let num_samples = buffer.samples();
        let channels = buffer.channels().min(2);
        if num_samples == 0 || channels == 0 {
            return ProcessStatus::Normal;
        }
        let settings = self.tape_settings();
        self.tape.set(&settings);
        let p = self.params.clone();
        let sr = self.sample_rate;
        for lp in &mut self.echo_lp {
            lp.set(p.lowpass.value(), 0.7, sr);
        }
        let level = p.delay_level.value() / 100.0;
        let feedback = if p.delay_type.value() == DelayType::Feedback { 0.75 * level } else { 0.0 };
        let target_delay = p.delay_time.value() * 0.001 * sr;
        let bypass_target = if p.bypass.value() { 1.0 } else { 0.0 };
        let bypass_step = 1.0 / (0.01 * sr);
        let (mut in_ms, mut out_ms) = (0.0f32, 0.0f32);
        let io = buffer.as_slice();
        for i in 0..num_samples {
            let rec = util::db_to_gain(p.record.smoothed.next());
            let play = util::db_to_gain(p.playback.smoothed.next());
            let mut x = [io[0][i], io[channels - 1][i]];
            if self.test_signal {
                let v = test_sample(&mut self.test_n, sr);
                x = [v, v];
            }
            let recorded = [x[0] * rec, x[1] * rec];
            let mut y = self.tape.process(recorded, channels);

            // Tape delay: the time glides when changed, like moving a head
            self.echo_delay += (target_delay - self.echo_delay) * 0.0005;
            let w = self.echo_write;
            for c in 0..channels {
                let pos = w as f32 - self.echo_delay.max(1.0);
                let k = pos.floor();
                let f = pos - k;
                let k = k as isize as usize;
                let a = self.echo[c][k & self.echo_mask];
                let b = self.echo[c][k.wrapping_add(1) & self.echo_mask];
                let echo = self.echo_lp[c].lowpass(a + (b - a) * f);
                self.echo[c][w] = y[c] + echo * feedback;
                y[c] += echo * level;
            }
            self.echo_write = (w + 1) & self.echo_mask;

            self.bypass_mix += (bypass_target - self.bypass_mix).clamp(-bypass_step, bypass_step);
            for c in 0..channels {
                io[c][i] = y[c] * play * (1.0 - self.bypass_mix) + x[c] * self.bypass_mix;
                in_ms += recorded[c] * recorded[c];
                out_ms += io[c][i] * io[c][i];
            }
        }

        if self.editor_state.is_open() {
            let n = (num_samples * channels) as f32;
            self.shared.meter.report(in_ms / n, out_ms / n, 0.0);
            self.repaint_counter += num_samples;
            if self.repaint_counter as f32 > self.sample_rate / 60.0 {
                self.repaint_counter = 0;
                self.shared.repaint.request_repaint();
            }
        }
        ProcessStatus::Normal
    }
}

impl ClapPlugin for VTape15 {
    const CLAP_ID: &'static str = "com.breakersaudio.v-tape-15";
    const CLAP_DESCRIPTION: Option<&'static str> = Some("Tube tape machine with speed, bias, flux, wow and flutter, hiss and tape delay");
    const CLAP_MANUAL_URL: Option<&'static str> = None;
    const CLAP_SUPPORT_URL: Option<&'static str> = None;
    const CLAP_FEATURES: &'static [ClapFeature] = &[ClapFeature::AudioEffect, ClapFeature::Distortion, ClapFeature::Delay, ClapFeature::Stereo, ClapFeature::Mono];
}

impl Vst3Plugin for VTape15 {
    const VST3_CLASS_ID: [u8; 16] = *b"BreakersVTap8719";
    const VST3_SUBCATEGORIES: &'static [Vst3SubCategory] = &[Vst3SubCategory::Fx, Vst3SubCategory::Distortion];
}

nice_export_clap!(VTape15);
nice_export_vst3!(VTape15);
