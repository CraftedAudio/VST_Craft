//! DragTime by Audio Crew: tape-style slowdown in host-synced loops. The signal processing
//! lives in `audiocrew_dsp::drag`.

#![allow(clippy::needless_range_loop)]

mod editor;
pub mod factory;
pub mod params;

use atomic_float::AtomicF32;
use audiocrew_dsp::drag::{Engine, Transport};
use craft_rt::{latest, LatestReceiver, LatestSender};
use nice_plug::prelude::*;
use nice_plug_egui::{EguiEditorState, RepaintNotifier};
use params::DragParams;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

/// Bins of the loop display: the input and output level across one loop.
pub const BINS: usize = 320;

/// State shared between the audio thread and the editor.
pub struct Shared {
    /// Position in the loop (0..1).
    pub phase: AtomicF32,
    /// Fade position: 0 = dry, 1 = full effect.
    pub amount: AtomicF32,
    /// Power as applied (after quantizing).
    pub power: AtomicBool,
    pub playing: AtomicBool,
    /// Peak levels across the loop: input, output. Audio publishes the latest bins; the
    /// editor drains them.
    pub levels: Mutex<LatestReceiver<[[f32; BINS]; 2]>>,
    pub repaint: RepaintNotifier,
}

pub struct DragTime {
    params: Arc<DragParams>,
    shared: Arc<Shared>,
    editor_state: Arc<EguiEditorState>,
    engine: Engine,
    sr: f32,
    levels: [[f32; BINS]; 2],
    levels_tx: LatestSender<[[f32; BINS]; 2]>,
    bin: usize,
    repaint_counter: usize,
    /// Debug builds only: a drum loop at 120 BPM with the transport running
    /// (`FP_TEST_SIGNAL`), so the standalone shows the effect.
    test_signal: bool,
    test_n: u64,
    test_rng: u32,
}

impl Default for DragTime {
    fn default() -> Self {
        let params = Arc::new(DragParams::default());
        craft_gui::presets::load_default_at_startup(params.as_ref(), factory::PLUGIN, factory::NOT_IN_PRESETS);
        if cfg!(debug_assertions) {
            debug_startup(&params);
        }
        let (levels_tx, levels_rx) = latest(32);
        Self {
            params,
            shared: Arc::new(Shared {
                phase: AtomicF32::new(0.0),
                amount: AtomicF32::new(1.0),
                power: AtomicBool::new(true),
                playing: AtomicBool::new(false),
                levels: Mutex::new(levels_rx),
                repaint: RepaintNotifier::new(),
            }),
            editor_state: editor::default_state(),
            engine: Engine::new(48000.0),
            sr: 48000.0,
            levels: [[0.0; BINS]; 2],
            levels_tx,
            bin: 0,
            repaint_counter: 0,
            test_signal: cfg!(debug_assertions) && std::env::var_os("FP_TEST_SIGNAL").is_some(),
            test_n: 0,
            test_rng: 0x2468_ace1,
        }
    }
}

impl Plugin for DragTime {
    const NAME: &'static str = "DragTime";
    const VENDOR: &'static str = audiocrew_kit::SUITE.vendor;
    const URL: &'static str = audiocrew_kit::SUITE.url;
    const EMAIL: &'static str = audiocrew_kit::SUITE.email;
    const VERSION: &'static str = env!("CARGO_PKG_VERSION");

    const AUDIO_IO_LAYOUTS: &'static [AudioIOLayout] = &[
        AudioIOLayout { main_input_channels: NonZeroU32::new(2), main_output_channels: NonZeroU32::new(2), ..AudioIOLayout::const_default() },
        AudioIOLayout { main_input_channels: NonZeroU32::new(1), main_output_channels: NonZeroU32::new(1), ..AudioIOLayout::const_default() },
    ];

    type Editor = nice_plug_egui::EguiEditor<editor::DragEditor>;
    type SysExMessage = ();
    type BackgroundTask = ();

    fn params(&self) -> Arc<dyn Params> {
        self.params.clone()
    }

    fn editor(&mut self, _async_executor: AsyncExecutor<Self>) -> Option<Self::Editor> {
        editor::create(
            self.params.clone(),
            self.shared.clone(),
            craft_gui::window::remember_at_least(&self.editor_state, &self.params.window, factory::PLUGIN, editor::MIN_SIZE),
        )
    }

    fn activate(&mut self, _layout: &AudioIOLayout, buffer_config: &BufferConfig, _context: &mut impl ActivateContext<Self>) -> bool {
        self.sr = buffer_config.sample_rate;
        self.engine = Engine::new(self.sr);
        self.engine.set_power_now(self.params.power.value());
        true
    }

    fn reset(&mut self) {
        self.engine.reset();
    }

    fn process(&mut self, buffer: &mut Buffer, _aux: &mut AuxiliaryBuffers, context: &mut impl ProcessContext<Self>) -> ProcessStatus {
        let n = buffer.samples();
        if n == 0 {
            return ProcessStatus::Normal;
        }
        let t = context.transport();
        let bpb = match (t.time_sig_numerator, t.time_sig_denominator) {
            (Some(num), Some(den)) if num > 0 && den > 0 => num as f64 * 4.0 / den as f64,
            _ => 4.0,
        };
        let bpm = t.tempo.unwrap_or(120.0);
        let mut playing = t.playing && t.pos_beats().is_some();
        let mut beats0 = t.pos_beats().unwrap_or(0.0);
        if self.test_signal {
            playing = true;
            beats0 = self.test_n as f64 / self.sr as f64 * 2.0;
        }
        let s = self.params.settings(n as u32);
        self.engine.set_band(&s);
        let channels = buffer.channels();
        let io = buffer.as_slice();
        let beat_step = bpm / 60.0 / self.sr as f64;
        for i in 0..n {
            let mut x = [io[0][i], if channels > 1 { io[1][i] } else { io[0][i] }];
            if self.test_signal {
                let v = self.test_frame();
                x = [v, v];
            }
            let tr = Transport { playing, beats: beats0 + i as f64 * beat_step, bpm, beats_per_bar: bpb };
            let y = self.engine.process(x, &s, &tr);
            io[0][i] = y[0];
            if channels > 1 {
                io[1][i] = y[1];
            }
            // Levels across the loop for the display
            let bin = ((self.engine.phase * BINS as f32) as usize).min(BINS - 1);
            if bin != self.bin {
                self.bin = bin;
                self.levels[0][bin] = 0.0;
                self.levels[1][bin] = 0.0;
            }
            self.levels[0][bin] = self.levels[0][bin].max(x[0].abs().max(x[1].abs()));
            self.levels[1][bin] = self.levels[1][bin].max(y[0].abs().max(y[1].abs()));
        }

        if self.editor_state.is_open() {
            let sh = &self.shared;
            sh.phase.store(self.engine.phase, Ordering::Relaxed);
            sh.amount.store(self.engine.amount, Ordering::Relaxed);
            sh.power.store(self.engine.power, Ordering::Relaxed);
            sh.playing.store(self.engine.is_playing, Ordering::Relaxed);
            self.levels_tx.publish(self.levels);
            self.repaint_counter += n;
            if self.repaint_counter as f32 > self.sr / 30.0 {
                self.repaint_counter = 0;
                sh.repaint.request_repaint();
            }
        }
        ProcessStatus::Normal
    }
}

impl DragTime {
    /// A drum loop at 120 BPM: kick on the beats, snare on 2 and 4, hats on the eighths.
    fn test_frame(&mut self) -> f32 {
        let sr = self.sr;
        let beat = (0.5 * sr) as u64;
        let pos = self.test_n % (beat * 4);
        self.test_n += 1;
        let in_beat = (pos % beat) as f32 / sr;
        let beat_no = pos / beat;
        let eighth = (pos % (beat / 2)) as f32 / sr;
        let mut s = self.test_rng;
        s ^= s << 13;
        s ^= s >> 17;
        s ^= s << 5;
        self.test_rng = s;
        let noise = (s as f32 / u32::MAX as f32) * 2.0 - 1.0;
        let kick = (std::f32::consts::TAU * (50.0 + 90.0 * (-in_beat * 30.0).exp()) * in_beat).sin() * (-in_beat * 7.0).exp();
        let snare = if beat_no % 2 == 1 { noise * (-in_beat * 18.0).exp() * 0.6 } else { 0.0 };
        let hat = noise * (-eighth * 60.0).exp() * 0.15;
        0.45 * (0.8 * kick + snare + hat)
    }
}

/// Debug builds only: a factory preset (`FP_PRESET`) and parameters by ID (`FP_PARAMS`).
fn debug_startup(params: &DragParams) {
    let map: std::collections::HashMap<String, ParamPtr> = params.param_map().into_iter().map(|(id, p, _)| (id, p)).collect();
    let set = |id: &str, norm: Option<f32>| {
        if let (Some(p), Some(n)) = (map.get(id), norm) {
            // SAFETY: nothing else uses the parameters while the plugin is being constructed
            unsafe { p._internal_set_normalized_value(n) };
        }
    };
    if let Some(name) = std::env::var_os("FP_PRESET") {
        if let Some(f) = factory::FACTORY.iter().find(|f| std::ffi::OsStr::new(f.name) == name) {
            for (id, v) in f.values {
                let Some(p) = map.get(*id) else { continue };
                // SAFETY: as above
                let norm = unsafe {
                    match v {
                        craft_gui::presets::Val::F(x) => Some(p.preview_normalized(*x)),
                        craft_gui::presets::Val::B(b) => Some(*b as u8 as f32),
                        craft_gui::presets::Val::E(e) => p.string_to_normalized_value(e),
                    }
                };
                set(id, norm);
            }
        }
    }
    if let Ok(list) = std::env::var("FP_PARAMS") {
        for (id, value) in list.split(';').filter_map(|kv| kv.split_once('=')) {
            // SAFETY: as above
            let norm = map.get(id.trim()).and_then(|p| unsafe { p.string_to_normalized_value(value.trim()) });
            set(id.trim(), norm);
        }
    }
}

impl ClapPlugin for DragTime {
    const CLAP_ID: &'static str = "com.audiocrew.dragtime";
    const CLAP_DESCRIPTION: Option<&'static str> = Some("Tape-style half-speed and slowdown effects in host-synced loops");
    const CLAP_MANUAL_URL: Option<&'static str> = None;
    const CLAP_SUPPORT_URL: Option<&'static str> = None;
    const CLAP_FEATURES: &'static [ClapFeature] = &[ClapFeature::AudioEffect, ClapFeature::Stereo, ClapFeature::Mono, ClapFeature::PitchShifter];
}

impl Vst3Plugin for DragTime {
    const VST3_CLASS_ID: [u8; 16] = *b"AudioCrwDragTim1";
    const VST3_SUBCATEGORIES: &'static [Vst3SubCategory] = &[Vst3SubCategory::Fx, Vst3SubCategory::PitchShift];
}

nice_export_clap!(DragTime);
nice_export_vst3!(DragTime);
