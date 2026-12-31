//! Crisper by birchsound: an adaptive transient processor. The signal processing lives in
//! `birchsound_dsp`; this crate holds the parameters, presets and editor.

mod editor;
mod factory;
mod global;
mod params;

use atomic_float::AtomicF32;
use birchsound_dsp::grid::BANDS;
use birchsound_dsp::crisper::{Crisper as Engine, Settings};
use birchsound_dsp::analysis::Quality;
use global::{on, GLOBAL};
use nice_plug::prelude::*;
use nice_plug_egui::{EguiEditorState, RepaintNotifier};
use params::CrisperParams;
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicU32, Ordering};
use std::sync::Arc;

/// State shared between the audio thread and the editor.
pub struct Shared {
    pub sample_rate: AtomicF32,
    pub stereo: AtomicBool,
    /// The spectrum before and after the processing, in dB.
    pub level_db: [[AtomicF32; BANDS]; 2],
    /// The largest recent change per channel and band, in dB.
    pub gain_db: [[AtomicF32; BANDS]; 2],
    /// Counts updates of the two above.
    pub frames: AtomicU32,
    pub auto_gain_db: AtomicF32,
    /// What the output clipper takes off, in dB.
    pub clipped_db: AtomicF32,
    pub latency: AtomicU32,
    /// The node being listened to, or -1.
    pub listen: AtomicI32,
    pub repaint: RepaintNotifier,
}

impl Default for Shared {
    fn default() -> Self {
        let bands = |v: f32| std::array::from_fn(|_| std::array::from_fn(|_| AtomicF32::new(v)));
        Self {
            sample_rate: AtomicF32::new(48_000.0),
            stereo: AtomicBool::new(true),
            level_db: bands(-160.0),
            gain_db: bands(0.0),
            frames: AtomicU32::new(0),
            auto_gain_db: AtomicF32::new(0.0),
            clipped_db: AtomicF32::new(0.0),
            latency: AtomicU32::new(0),
            listen: AtomicI32::new(-1),
            repaint: RepaintNotifier::new(),
        }
    }
}

pub struct Crisper {
    params: Arc<CrisperParams>,
    shared: Arc<Shared>,
    editor_state: Arc<EguiEditorState>,
    engine: Box<Engine>,
    sample_rate: f32,
    offline: bool,
    latency: u32,
    repaint_counter: usize,

    /// Debug builds only: replace the input with a synthesized drum loop with a soft chord when
    /// `FP_TEST_SIGNAL` is set, so the standalone's dummy backend can exercise the display.
    test_signal: bool,
    test: TestSignal,
}

impl Default for Crisper {
    fn default() -> Self {
        let params = Arc::new(CrisperParams::default());
        craft_gui::presets::load_default_at_startup(params.as_ref(), factory::PLUGIN, factory::NOT_IN_PRESETS);
        if cfg!(debug_assertions) {
            debug_startup(&params);
        }
        Self {
            params,
            shared: Arc::default(),
            editor_state: editor::default_state(),
            engine: Box::new(Engine::new(48_000.0)),
            sample_rate: 48_000.0,
            offline: false,
            latency: 0,
            repaint_counter: 0,
            test_signal: cfg!(debug_assertions) && std::env::var_os("FP_TEST_SIGNAL").is_some(),
            test: TestSignal::default(),
        }
    }
}

/// Debug builds only, for screenshots: a factory preset (`FP_PRESET`) and parameters by ID
/// (`FP_PARAMS`, e.g. "depth=7;mode=Boost") at startup.
fn debug_startup(params: &CrisperParams) {
    use craft_gui::presets::Val;
    let map: std::collections::HashMap<String, ParamPtr> = params.param_map().into_iter().map(|(id, p, _)| (id, p)).collect();
    let set = |id: &str, value: &str| {
        let Some(p) = map.get(id) else { return };
        // SAFETY: nothing else uses the parameters while the plugin is being constructed
        unsafe {
            let norm = value.parse::<f32>().ok().map(|x| p.preview_normalized(x)).or_else(|| p.string_to_normalized_value(value));
            if let Some(n) = norm {
                p._internal_set_normalized_value(n);
            }
        }
    };
    if let Some(f) = std::env::var("FP_PRESET").ok().and_then(|name| factory::FACTORY.iter().find(|f| f.name == name)) {
        for (id, v) in f.values {
            match v {
                Val::F(x) => set(id, &x.to_string()),
                Val::B(b) => set(id, if *b { "1" } else { "0" }),
                Val::E(e) => set(id, e),
            }
        }
    }
    if let Ok(list) = std::env::var("FP_PARAMS") {
        for (id, value) in list.split(';').filter_map(|kv| kv.split_once('=')) {
            set(id.trim(), value.trim());
        }
    }
}

/// A drum loop over a soft chord: a thump, a noisy snap and small clicks.
#[derive(Default)]
struct TestSignal {
    n: u64,
    rng: u32,
}

impl TestSignal {
    fn next(&mut self, sample_rate: f32) -> [f32; 2] {
        let t = self.n as f64 / sample_rate as f64;
        self.n += 1;
        self.rng = self.rng.wrapping_mul(1664525).wrapping_add(1013904223);
        let noise = self.rng as f32 / u32::MAX as f32 * 2.0 - 1.0;
        let since = |period: f64, offset: f64| (t + period - offset).rem_euclid(period) as f32;
        let tone = |hz: f32, t: f32| (std::f32::consts::TAU * hz * t).sin();
        let (kick, snap, tick) = (since(1.0, 0.0), since(1.0, 0.5), since(0.25, 0.125));
        let mut v = 0.5 * tone(52.0 + 90.0 * (-kick / 0.02).exp(), kick) * (-kick / 0.09).exp();
        v += (0.25 * noise + 0.2 * tone(190.0, snap)) * (-snap / 0.05).exp();
        v += 0.08 * noise * (-tick / 0.008).exp();
        let chord: f64 = [220.0, 277.2, 329.6]
            .iter()
            .map(|f| (1..=12).map(|h| (std::f64::consts::TAU * f * h as f64 * t).sin() / (h as f64).powf(1.5)).sum::<f64>())
            .sum();
        let chord = 0.02 * chord as f32 + 0.002 * noise;
        [v + chord, v * 0.9 + chord]
    }
}

impl Crisper {
    fn settings(&self) -> Settings {
        let mut s = self.params.settings();
        s.low_latency |= on(&GLOBAL.low_latency_everywhere);
        if self.offline && on(&GLOBAL.ultra_on_render) {
            s.quality = Quality::Ultra;
        }
        s.listen = usize::try_from(self.shared.listen.load(Ordering::Relaxed)).ok();
        s.listen_delta = on(&GLOBAL.listen_delta);
        s
    }

    fn publish(&mut self, stereo: bool) {
        for (to, levels) in self.shared.level_db.iter().zip(self.engine.measure_display()) {
            to.iter().zip(levels).for_each(|(to, v)| to.store(*v, Ordering::Relaxed));
        }
        for c in 0..2 {
            let gains = if stereo || c == 0 { self.engine.take_gains(c) } else { *self.engine.gains(0) };
            self.shared.gain_db[c].iter().zip(&gains).for_each(|(to, v)| to.store(*v, Ordering::Relaxed));
        }
        self.shared.auto_gain_db.store(self.engine.auto_gain_db(), Ordering::Relaxed);
        self.shared.clipped_db.store(self.engine.take_clipped(), Ordering::Relaxed);
        self.shared.frames.fetch_add(1, Ordering::Release);
    }
}

impl Plugin for Crisper {
    const NAME: &'static str = "Crisper";
    const VENDOR: &'static str = birchsound_kit::SUITE.vendor;
    const URL: &'static str = birchsound_kit::SUITE.url;
    const EMAIL: &'static str = birchsound_kit::SUITE.email;
    const VERSION: &'static str = env!("CARGO_PKG_VERSION");

    const AUDIO_IO_LAYOUTS: &'static [AudioIOLayout] = &[
        AudioIOLayout { main_input_channels: NonZeroU32::new(2), main_output_channels: NonZeroU32::new(2), ..AudioIOLayout::const_default() },
        AudioIOLayout { main_input_channels: NonZeroU32::new(1), main_output_channels: NonZeroU32::new(1), ..AudioIOLayout::const_default() },
    ];

    type Editor = nice_plug_egui::EguiEditor<editor::CrisperEditor>;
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

    fn activate(&mut self, layout: &AudioIOLayout, buffer_config: &BufferConfig, context: &mut impl ActivateContext<Self>) -> bool {
        self.offline = buffer_config.process_mode == ProcessMode::Offline;
        if buffer_config.sample_rate != self.sample_rate {
            self.sample_rate = buffer_config.sample_rate;
            *self.engine = Engine::new(self.sample_rate);
        }
        self.shared.sample_rate.store(self.sample_rate, Ordering::Relaxed);
        self.shared.stereo.store(layout.main_output_channels.is_some_and(|c| c.get() >= 2), Ordering::Relaxed);
        let s = self.settings();
        self.engine.reset(&s);
        self.latency = self.engine.latency(&s) as u32;
        self.shared.latency.store(self.latency, Ordering::Relaxed);
        context.set_latency_samples(self.latency);
        true
    }

    fn reset(&mut self) {
        let s = self.settings();
        self.engine.reset(&s);
    }

    fn process(&mut self, buffer: &mut Buffer, _aux: &mut AuxiliaryBuffers, context: &mut impl ProcessContext<Self>) -> ProcessStatus {
        let num_samples = buffer.samples();
        let channels = buffer.channels();
        if num_samples == 0 || channels == 0 {
            return ProcessStatus::Normal;
        }
        let s = self.settings();
        let latency = self.engine.latency(&s) as u32;
        if latency != self.latency {
            self.latency = latency;
            self.shared.latency.store(latency, Ordering::Relaxed);
            context.set_latency_samples(latency);
        }
        let io = buffer.as_slice();
        if self.test_signal {
            for i in 0..num_samples {
                let v = self.test.next(self.sample_rate);
                for (ch, v) in io.iter_mut().zip(v) {
                    ch[i] = v;
                }
            }
        }
        let stereo = channels >= 2;
        let (first, rest) = io.split_at_mut(1);
        let right = rest.first_mut().map(|r| &mut r[..num_samples]);
        self.engine.process(&mut first[0][..num_samples], right, &s);

        if self.editor_state.is_open() {
            self.repaint_counter += num_samples;
            if self.repaint_counter as f32 > self.sample_rate / 60.0 {
                self.repaint_counter = 0;
                self.publish(stereo);
                self.shared.repaint.request_repaint();
            }
        }
        // The held audio has to come out after the input stops
        ProcessStatus::Tail(self.latency + 4096)
    }
}

impl ClapPlugin for Crisper {
    const CLAP_ID: &'static str = "com.birchsound.crisper";
    const CLAP_DESCRIPTION: Option<&'static str> = Some("Adaptive transient processor");
    const CLAP_MANUAL_URL: Option<&'static str> = None;
    const CLAP_SUPPORT_URL: Option<&'static str> = None;
    const CLAP_FEATURES: &'static [ClapFeature] = &[ClapFeature::AudioEffect, ClapFeature::Stereo, ClapFeature::Mono, ClapFeature::TransientShaper, ClapFeature::Mastering];
}

impl Vst3Plugin for Crisper {
    const VST3_CLASS_ID: [u8; 16] = *b"BirchSndCrisper1";
    const VST3_SUBCATEGORIES: &'static [Vst3SubCategory] = &[Vst3SubCategory::Fx, Vst3SubCategory::Dynamics];
}

nice_export_clap!(Crisper);
nice_export_vst3!(Crisper);
