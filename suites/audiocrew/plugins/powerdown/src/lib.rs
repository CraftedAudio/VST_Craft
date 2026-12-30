//! PowerDown by Audio Crew: tape stops, dives and rhythmic repitching. The signal processing
//! lives in `audiocrew_dsp::stop`.

#![allow(clippy::needless_range_loop)]

mod editor;
pub mod factory;
pub mod params;

use atomic_float::{AtomicF32, AtomicF64};
use audiocrew_dsp::stop::{Engine, Transport};
use craft_rt::{latest, LatestReceiver, LatestSender};
use nice_plug::prelude::*;
use nice_plug_egui::{EguiEditorState, RepaintNotifier};
use params::PowerParams;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

/// Columns of the scope inside the Pitch knob: the last two beats of output.
pub const COLS: usize = 200;

/// The scope: min and max per column, and whether a cut or slice restart fell in it, oldest first.
#[derive(Clone, Copy)]
pub struct Scope {
    pub min: [f32; COLS],
    pub max: [f32; COLS],
    pub mark: [bool; COLS],
}

impl Default for Scope {
    fn default() -> Self {
        Self { min: [0.0; COLS], max: [0.0; COLS], mark: [false; COLS] }
    }
}

/// State shared between the audio thread and the editor.
pub struct Shared {
    pub bar_phase: AtomicF32,
    pub speed: AtomicF32,
    pub engaged: AtomicF32,
    pub playing: AtomicBool,
    pub bpm: AtomicF64,
    pub beats_per_bar: AtomicF64,
    pub loop_active: AtomicBool,
    pub loop_start: AtomicF32,
    pub loop_len: AtomicF32,
    pub limit: AtomicBool,
    pub latency_ms: AtomicF32,
    /// The scope's latest snapshot for the editor. Audio publishes; the editor drains.
    pub scope: Mutex<LatestReceiver<Scope>>,
    pub repaint: RepaintNotifier,
}

pub struct PowerDown {
    params: Arc<PowerParams>,
    shared: Arc<Shared>,
    editor_state: Arc<EguiEditorState>,
    engine: Engine,
    sr: f32,
    latency: u32,
    scope: Scope,
    scope_tx: LatestSender<Scope>,
    col: usize,
    col_n: usize,
    col_mark: bool,
    col_min: f32,
    col_max: f32,
    repaint_counter: usize,
    /// Debug builds only: a drum loop at 120 BPM with the transport running
    /// (`FP_TEST_SIGNAL`), so the standalone shows the effect.
    test_signal: bool,
    test_n: u64,
    test_rng: u32,
}

impl Default for PowerDown {
    fn default() -> Self {
        let params = Arc::new(PowerParams::default());
        craft_gui::presets::load_default_at_startup(params.as_ref(), factory::PLUGIN, factory::NOT_IN_PRESETS);
        if cfg!(debug_assertions) {
            debug_startup(&params);
        }
        let (scope_tx, scope_rx) = latest(16);
        Self {
            params,
            shared: Arc::new(Shared {
                bar_phase: AtomicF32::new(0.0),
                speed: AtomicF32::new(1.0),
                engaged: AtomicF32::new(0.0),
                playing: AtomicBool::new(false),
                bpm: AtomicF64::new(120.0),
                beats_per_bar: AtomicF64::new(4.0),
                loop_active: AtomicBool::new(false),
                loop_start: AtomicF32::new(0.0),
                loop_len: AtomicF32::new(0.0),
                limit: AtomicBool::new(false),
                latency_ms: AtomicF32::new(0.0),
                scope: Mutex::new(scope_rx),
                repaint: RepaintNotifier::new(),
            }),
            editor_state: editor::default_state(),
            engine: Engine::new(48000.0),
            sr: 48000.0,
            latency: 0,
            scope: Scope::default(),
            scope_tx,
            col: 0,
            col_n: 0,
            col_mark: false,
            col_min: 0.0,
            col_max: 0.0,
            repaint_counter: 0,
            test_signal: cfg!(debug_assertions) && std::env::var_os("FP_TEST_SIGNAL").is_some(),
            test_n: 0,
            test_rng: 0x2468_ace1,
        }
    }
}

impl Plugin for PowerDown {
    const NAME: &'static str = "PowerDown";
    const VENDOR: &'static str = audiocrew_kit::SUITE.vendor;
    const URL: &'static str = audiocrew_kit::SUITE.url;
    const EMAIL: &'static str = audiocrew_kit::SUITE.email;
    const VERSION: &'static str = env!("CARGO_PKG_VERSION");

    const AUDIO_IO_LAYOUTS: &'static [AudioIOLayout] = &[
        AudioIOLayout { main_input_channels: NonZeroU32::new(2), main_output_channels: NonZeroU32::new(2), ..AudioIOLayout::const_default() },
        AudioIOLayout { main_input_channels: NonZeroU32::new(1), main_output_channels: NonZeroU32::new(1), ..AudioIOLayout::const_default() },
    ];

    type Editor = nice_plug_egui::EguiEditor<editor::PowerEditor>;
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

    fn activate(&mut self, _layout: &AudioIOLayout, buffer_config: &BufferConfig, context: &mut impl ActivateContext<Self>) -> bool {
        self.sr = buffer_config.sample_rate;
        self.engine = Engine::new(self.sr);
        self.latency = self.engine.latency_samples(&self.params.settings(0)) as u32;
        context.set_latency_samples(self.latency);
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
        let lat = self.engine.latency_samples(&s) as u32;
        if lat != self.latency {
            self.latency = lat;
            context.set_latency_samples(lat);
        }
        let channels = buffer.channels();
        let io = buffer.as_slice();
        let beat_step = bpm / 60.0 / self.sr as f64;
        let col_len = ((2.0 * 60.0 / bpm.max(1.0) * self.sr as f64) / COLS as f64).max(1.0) as usize;
        for i in 0..n {
            let mut x = [io[0][i], if channels > 1 { io[1][i] } else { io[0][i] }];
            if self.test_signal {
                let v = self.test_frame();
                x = [v, v];
            }
            let pitch = self.params.pitch.smoothed.next() / 100.0;
            let tr = Transport { playing, beats: beats0 + i as f64 * beat_step, bpm, beats_per_bar: bpb };
            let y = self.engine.process(x, pitch, &s, &tr);
            io[0][i] = y[0];
            if channels > 1 {
                io[1][i] = y[1];
            }
            // The scope
            let v = 0.5 * (y[0] + y[1]);
            self.col_min = self.col_min.min(v);
            self.col_max = self.col_max.max(v);
            self.col_mark |= self.engine.marker;
            self.col_n += 1;
            if self.col_n >= col_len {
                self.scope.min[self.col] = self.col_min;
                self.scope.max[self.col] = self.col_max;
                self.scope.mark[self.col] = self.col_mark;
                self.col = (self.col + 1) % COLS;
                self.col_n = 0;
                self.col_min = f32::MAX;
                self.col_max = f32::MIN;
                self.col_mark = false;
            }
        }

        if self.editor_state.is_open() {
            let sh = &self.shared;
            let e = &self.engine;
            sh.bar_phase.store(e.bar_phase, Ordering::Relaxed);
            sh.speed.store(e.speed, Ordering::Relaxed);
            sh.engaged.store(e.engaged_amount, Ordering::Relaxed);
            sh.playing.store(e.is_playing, Ordering::Relaxed);
            sh.bpm.store(bpm, Ordering::Relaxed);
            sh.beats_per_bar.store(bpb, Ordering::Relaxed);
            sh.loop_active.store(e.loop_active, Ordering::Relaxed);
            sh.loop_start.store(e.loop_section.0, Ordering::Relaxed);
            sh.loop_len.store(e.loop_section.1, Ordering::Relaxed);
            sh.limit.store(e.limit, Ordering::Relaxed);
            sh.latency_ms.store(self.latency as f32 / self.sr * 1000.0, Ordering::Relaxed);
            let mut sc = Scope::default();
            // Oldest first
            for k in 0..COLS {
                let j = (self.col + k) % COLS;
                sc.min[k] = self.scope.min[j];
                sc.max[k] = self.scope.max[j];
                sc.mark[k] = self.scope.mark[j];
            }
            self.scope_tx.publish(sc);
            self.repaint_counter += n;
            if self.repaint_counter as f32 > self.sr / 60.0 {
                self.repaint_counter = 0;
                sh.repaint.request_repaint();
            }
        }
        ProcessStatus::Normal
    }
}

impl PowerDown {
    /// A drum loop at 120 BPM: kick on the beats, snare on 2 and 4, hats on the eighths, and a
    /// bass note, so pitch changes are easy to hear.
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
        let tt = self.test_n as f32 / sr;
        let kick = (std::f32::consts::TAU * (50.0 + 90.0 * (-in_beat * 30.0).exp()) * in_beat).sin() * (-in_beat * 7.0).exp();
        let snare = if beat_no % 2 == 1 { noise * (-in_beat * 18.0).exp() * 0.6 } else { 0.0 };
        let hat = noise * (-eighth * 60.0).exp() * 0.15;
        let bass = (std::f32::consts::TAU * 110.0 * tt).sin() * 0.25 * (-eighth * 4.0).exp();
        0.45 * (0.8 * kick + snare + hat + bass)
    }
}

/// Debug builds only: a factory preset (`FP_PRESET`) and parameters by ID (`FP_PARAMS`).
fn debug_startup(params: &PowerParams) {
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

impl ClapPlugin for PowerDown {
    const CLAP_ID: &'static str = "com.audiocrew.powerdown";
    const CLAP_DESCRIPTION: Option<&'static str> = Some("Tape stops, dives, stutters and backspins, synced to the host");
    const CLAP_MANUAL_URL: Option<&'static str> = None;
    const CLAP_SUPPORT_URL: Option<&'static str> = None;
    const CLAP_FEATURES: &'static [ClapFeature] = &[ClapFeature::AudioEffect, ClapFeature::Stereo, ClapFeature::Mono, ClapFeature::PitchShifter];
}

impl Vst3Plugin for PowerDown {
    const VST3_CLASS_ID: [u8; 16] = *b"AudioCrwPowerDn1";
    const VST3_SUBCATEGORIES: &'static [Vst3SubCategory] = &[Vst3SubCategory::Fx, Vst3SubCategory::PitchShift];
}

nice_export_clap!(PowerDown);
nice_export_vst3!(PowerDown);
