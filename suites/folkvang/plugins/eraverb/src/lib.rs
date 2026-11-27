//! EraVerb by Folkvang Audio: a vintage algorithmic reverb with 22 modes and three era colors.
//! The signal processing lives in `folkvang_dsp::vintage`.

#![allow(clippy::needless_range_loop)]

mod editor;
mod factory;
mod params;

use atomic_float::AtomicF32;
use folkvang_dsp::vintage::{self, Engine, Settings};
use nice_plug::prelude::*;
use nice_plug_egui::{EguiEditorState, RepaintNotifier};
use params::EraVerbParams;
use std::sync::atomic::Ordering;
use std::sync::Arc;

/// Settings are applied this often (in samples); parameters are smoothed in between.
const CHUNK: usize = 32;

/// State shared between the audio thread and the editor.
pub struct Shared {
    /// RMS of the input and of the wet signal over the latest block.
    pub input_rms: AtomicF32,
    pub wet_rms: AtomicF32,
    /// The largest ducking reduction over the latest block, in dB (positive).
    pub duck_db: AtomicF32,
    pub repaint: RepaintNotifier,
}

pub struct EraVerb {
    params: Arc<EraVerbParams>,
    shared: Arc<Shared>,
    editor_state: Arc<EguiEditorState>,
    engine: Engine,
    sample_rate: f32,
    /// One input channel (mono, or mono in / stereo out).
    mono_in: bool,
    bypass_mix: f32,
    repaint_counter: usize,

    /// Debug builds only: replace the input with short percussive bursts when `FP_TEST_SIGNAL`
    /// is set, so the standalone's dummy backend shows the reverb working.
    test_signal: bool,
    test_n: u64,
    test_rng: u32,
}

impl Default for EraVerb {
    fn default() -> Self {
        let params = Arc::new(EraVerbParams::default());
        craft_gui::presets::load_default_at_startup(params.as_ref(), factory::PLUGIN, factory::NOT_IN_PRESETS);
        if cfg!(debug_assertions) {
            debug_startup(&params);
        }
        Self {
            params,
            shared: Arc::new(Shared { input_rms: AtomicF32::new(0.0), wet_rms: AtomicF32::new(0.0), duck_db: AtomicF32::new(0.0), repaint: RepaintNotifier::new() }),
            editor_state: editor::default_state(),
            engine: Engine::new(48_000.0),
            sample_rate: 48_000.0,
            mono_in: false,
            bypass_mix: 0.0,
            repaint_counter: 0,
            test_signal: cfg!(debug_assertions) && std::env::var_os("FP_TEST_SIGNAL").is_some(),
            test_n: 0,
            test_rng: 0x1234_5678,
        }
    }
}

/// The engine settings for the current (smoothed) parameter values.
fn settings(p: &EraVerbParams, steps: u32) -> Settings {
    let f = |param: &FloatParam| if steps > 0 { param.smoothed.next_step(steps) } else { param.value() };
    Settings {
        mode: p.mode.value().to_index(),
        color: p.color.value().color(),
        predelay_ms: f(&p.predelay),
        decay_s: f(&p.decay),
        size: f(&p.size) / 100.0,
        attack: f(&p.attack) / 100.0,
        early_diffusion: f(&p.early) / 100.0,
        late_diffusion: f(&p.late) / 100.0,
        bass_mult: f(&p.bass_mult),
        bass_freq: f(&p.bass_xover),
        high_shelf_db: f(&p.high_shelf),
        high_freq: f(&p.high_freq),
        mod_rate: f(&p.mod_rate),
        mod_depth: f(&p.mod_depth) / 100.0,
        high_cut: f(&p.high_cut),
        low_cut: f(&p.low_cut),
    }
}

impl Plugin for EraVerb {
    const NAME: &'static str = "EraVerb";
    const VENDOR: &'static str = folkvang_kit::SUITE.vendor;
    const URL: &'static str = folkvang_kit::SUITE.url;
    const EMAIL: &'static str = folkvang_kit::SUITE.email;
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

    type Editor = nice_plug_egui::EguiEditor<editor::EraVerbEditor>;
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

    fn activate(&mut self, layout: &AudioIOLayout, buffer_config: &BufferConfig, _context: &mut impl ActivateContext<Self>) -> bool {
        self.mono_in = layout.main_input_channels.map_or(1, |c| c.get()) == 1;
        if buffer_config.sample_rate != self.sample_rate {
            self.sample_rate = buffer_config.sample_rate;
            self.engine = Engine::new(self.sample_rate);
        }
        self.engine.update(&settings(&self.params, 0));
        true
    }

    fn reset(&mut self) {
        self.bypass_mix = if self.params.bypass.value() { 1.0 } else { 0.0 };
        self.engine.reset();
    }

    fn process(&mut self, buffer: &mut Buffer, _aux: &mut AuxiliaryBuffers, _context: &mut impl ProcessContext<Self>) -> ProcessStatus {
        let num_samples = buffer.samples();
        let channels = buffer.channels();
        if num_samples == 0 || channels == 0 {
            return ProcessStatus::Normal;
        }
        let bypass_target = if self.params.bypass.value() { 1.0 } else { 0.0 };
        let bypass_step = 1.0 / (0.01 * self.sample_rate);
        let (mut in_sq, mut wet_sq, mut duck_db) = (0.0f32, 0.0f32, 0.0f32);
        let io = buffer.as_slice();
        let mut start = 0;
        while start < num_samples {
            let len = (num_samples - start).min(CHUNK);
            let s = settings(&self.params, len as u32);
            self.engine.update(&s);
            let duck = self.params.ducking.smoothed.next_step(len as u32) / 100.0;
            let release = self.params.duck_release.smoothed.next_step(len as u32) / 1000.0;
            for i in start..start + len {
                let mix = self.params.mix.smoothed.next() / 100.0;
                self.bypass_mix += (bypass_target - self.bypass_mix).clamp(-bypass_step, bypass_step);
                let mut dry = [io[0][i], if channels > 1 && !self.mono_in { io[1][i] } else { io[0][i] }];
                if self.test_signal {
                    dry = self.test_frame();
                }
                let mut wet = self.engine.process(dry, duck, release);
                duck_db = duck_db.max(self.engine.duck_reduction_db());
                let out_gain = self.params.output.smoothed.next();
                if out_gain != 0.0 {
                    let g = util::db_to_gain(out_gain);
                    wet = [wet[0] * g, wet[1] * g];
                }
                in_sq += dry[0] * dry[0] + dry[1] * dry[1];
                wet_sq += wet[0] * wet[0] + wet[1] * wet[1];
                if channels == 1 {
                    let out = vintage::mix(dry[0], 0.5 * (wet[0] + wet[1]), mix);
                    io[0][i] = if self.bypass_mix == 0.0 { out } else { out * (1.0 - self.bypass_mix) + dry[0] * self.bypass_mix };
                } else {
                    for c in 0..2 {
                        let out = vintage::mix(dry[c], wet[c], mix);
                        io[c][i] = if self.bypass_mix == 0.0 { out } else { out * (1.0 - self.bypass_mix) + dry[c] * self.bypass_mix };
                    }
                }
            }
            start += len;
        }

        if self.editor_state.is_open() {
            let n = (num_samples * 2) as f32;
            self.shared.input_rms.store((in_sq / n).sqrt(), Ordering::Relaxed);
            self.shared.wet_rms.store((wet_sq / n).sqrt(), Ordering::Relaxed);
            // Keep the largest value until the editor has read it
            self.shared.duck_db.fetch_max(duck_db, Ordering::Relaxed);
            self.repaint_counter += num_samples;
            if self.repaint_counter as f32 > self.sample_rate / 30.0 {
                self.repaint_counter = 0;
                self.shared.repaint.request_repaint();
            }
        }

        // Keep being processed while the tail rings out
        let s = self.engine.settings();
        let tail = s.predelay_ms / 1000.0 + s.decay_s * s.bass_mult.max(1.0) * 1.3 + 0.5;
        ProcessStatus::Tail((tail * self.sample_rate) as u32)
    }
}

impl EraVerb {
    /// A drum-like hit every 1.5 seconds: a decaying noise burst over a low thump.
    fn test_frame(&mut self) -> [f32; 2] {
        let period = (1.5 * self.sample_rate) as u64;
        let t = (self.test_n % period) as f32 / self.sample_rate;
        self.test_n += 1;
        let mut s = self.test_rng;
        s ^= s << 13;
        s ^= s >> 17;
        s ^= s << 5;
        self.test_rng = s;
        let noise = (s as f32 / u32::MAX as f32) * 2.0 - 1.0;
        let env = (-t * 30.0).exp();
        let thump = (std::f32::consts::TAU * 80.0 * t).sin() * (-t * 18.0).exp();
        let x = 0.5 * (0.6 * noise * env + 0.8 * thump);
        [x, x]
    }
}

/// Debug builds only: a factory preset (`FP_PRESET`) and parameters by ID (`FP_PARAMS`, e.g.
/// "ReverbMode=Plate;ColorMode=1970s") at startup, for screenshots.
fn debug_startup(params: &EraVerbParams) {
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

impl ClapPlugin for EraVerb {
    const CLAP_ID: &'static str = "com.folkvangaudio.eraverb";
    const CLAP_DESCRIPTION: Option<&'static str> = Some("Vintage algorithmic reverb with 22 modes and three era colors");
    const CLAP_MANUAL_URL: Option<&'static str> = None;
    const CLAP_SUPPORT_URL: Option<&'static str> = None;
    const CLAP_FEATURES: &'static [ClapFeature] = &[ClapFeature::AudioEffect, ClapFeature::Reverb, ClapFeature::Stereo, ClapFeature::Mono];
}

impl Vst3Plugin for EraVerb {
    const VST3_CLASS_ID: [u8; 16] = *b"FolkvngEraVerb01";
    const VST3_SUBCATEGORIES: &'static [Vst3SubCategory] = &[Vst3SubCategory::Fx, Vst3SubCategory::Reverb];
}

nice_export_clap!(EraVerb);
nice_export_vst3!(EraVerb);
