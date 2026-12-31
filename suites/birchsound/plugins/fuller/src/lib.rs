//! Fuller by birchsound: an adaptive tone shaper. The signal processing lives in
//! `birchsound_dsp`; this crate holds the parameters, presets and editor.

mod editor;
mod factory;
mod global;
mod params;

use atomic_float::AtomicF32;
use birchsound_dsp::grid::BANDS;
use birchsound_dsp::fuller::{Fuller as Engine, Mode, Settings};
use global::{on, GLOBAL};
use nice_plug::prelude::*;
use nice_plug_egui::{EguiEditorState, RepaintNotifier};
use params::FullerParams;
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicU32, Ordering};
use std::sync::Arc;

/// State shared between the audio thread and the editor.
pub struct Shared {
    pub sample_rate: AtomicF32,
    pub stereo: AtomicBool,
    pub sidechain_connected: AtomicBool,
    /// Measured level and current correction per channel and band, in dB.
    pub level_db: [[AtomicF32; BANDS]; 2],
    pub gain_db: [[AtomicF32; BANDS]; 2],
    /// The trend of the input: level in the middle of the spectrum, and dB per octave.
    pub trend: [[AtomicF32; 2]; 2],
    /// Average squash gain change per channel, in dB.
    pub squash_db: [AtomicF32; 2],
    /// What the Set buttons would set, or NaN while nothing has been heard.
    pub set_calibration: AtomicF32,
    pub set_trim: AtomicF32,
    /// Counts updates of the measurements above.
    pub frames: AtomicU32,
    pub auto_gain_db: AtomicF32,
    pub latency: AtomicU32,
    /// The tone control being listened to, or -1.
    pub listen: AtomicI32,
    pub learn: AtomicBool,
    pub repaint: RepaintNotifier,
}

impl Default for Shared {
    fn default() -> Self {
        let bands = |v: f32| std::array::from_fn(|_| std::array::from_fn(|_| AtomicF32::new(v)));
        Self {
            sample_rate: AtomicF32::new(48_000.0),
            stereo: AtomicBool::new(true),
            sidechain_connected: AtomicBool::new(false),
            level_db: bands(-160.0),
            gain_db: bands(0.0),
            trend: Default::default(),
            squash_db: Default::default(),
            set_calibration: AtomicF32::new(f32::NAN),
            set_trim: AtomicF32::new(f32::NAN),
            frames: AtomicU32::new(0),
            auto_gain_db: AtomicF32::new(0.0),
            latency: AtomicU32::new(0),
            listen: AtomicI32::new(-1),
            learn: AtomicBool::new(false),
            repaint: RepaintNotifier::new(),
        }
    }
}

pub struct Fuller {
    params: Arc<FullerParams>,
    shared: Arc<Shared>,
    editor_state: Arc<EguiEditorState>,
    engine: Box<Engine>,
    sample_rate: f32,
    offline: bool,
    latency: u32,
    repaint_counter: usize,

    /// Debug builds only: replace the input with a synthesized loop when
    /// `FP_TEST_SIGNAL` is set, so the standalone's dummy backend can exercise the display.
    test_signal: bool,
    test: TestSignal,
}

impl Default for Fuller {
    fn default() -> Self {
        let params = Arc::new(FullerParams::default());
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
/// (`FP_PARAMS`, e.g. "amount=7;level_1=3") at startup.
fn debug_startup(params: &FullerParams) {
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

/// A slowly changing sung-like tone over soft noise, boxy around 500 Hz and thin at the top.
#[derive(Default)]
struct TestSignal {
    n: u64,
    phase: f64,
    rng: u32,
    ring: [[f32; 2]; 3],
}

impl TestSignal {
    fn next(&mut self, sample_rate: f32) -> [f32; 2] {
        let t = self.n as f64 / sample_rate as f64;
        self.n += 1;
        let note = [196.0, 220.0, 261.6, 220.0][(t * 0.8) as usize % 4];
        self.phase = (self.phase + note * (1.0 + 0.006 * (t * 34.0).sin()) / sample_rate as f64).fract();
        let mut v = 0.0;
        for h in 1..=30 {
            v += (self.phase * h as f64 * std::f64::consts::TAU).sin() / (h as f64).powf(1.3);
        }
        self.rng = self.rng.wrapping_mul(1664525).wrapping_add(1013904223);
        let noise = self.rng as f32 / u32::MAX as f32 - 0.5;
        let phrase = (0.65 + 0.35 * (t * 2.1).sin()) as f32;
        let x = (0.11 * v as f32 + 0.02 * noise) * phrase;
        let mut out = [x, x];
        for (i, (f, pan)) in [(480.0f32, 0.5), (620.0, 0.7), (6400.0, 0.2)].iter().enumerate() {
            // Two-pole resonators
            let r = 0.985f32;
            let w = std::f32::consts::TAU * f / sample_rate;
            let [a, b] = self.ring[i];
            let y = x * 0.02 + 2.0 * r * w.cos() * a - r * r * b;
            self.ring[i] = [y, a];
            out[0] += y * 0.35 * pan;
            out[1] += y * 0.35 * (1.0 - pan);
        }
        out
    }
}

impl Fuller {
    fn settings(&self) -> Settings {
        let mut s = self.params.settings();
        if on(&GLOBAL.low_latency_everywhere) {
            s.mode = Mode::LowLatency;
        }
        // The two share their latency, so rendering stays in time
        if self.offline && s.mode == Mode::Normal && on(&GLOBAL.high_on_render) {
            s.mode = Mode::High;
        }
        s.listen = usize::try_from(self.shared.listen.load(Ordering::Relaxed)).ok();
        s.learn = self.shared.learn.load(Ordering::Relaxed);
        s
    }

    fn publish(&self, stereo: bool) {
        for c in 0..2 {
            let from = if stereo { c } else { 0 };
            for (to, v) in self.shared.level_db[c].iter().zip(self.engine.levels(from)) {
                to.store(*v, Ordering::Relaxed);
            }
            for (to, v) in self.shared.gain_db[c].iter().zip(self.engine.gains(from)) {
                to.store(*v, Ordering::Relaxed);
            }
            let (mid, slope) = self.engine.trend(from);
            self.shared.trend[c][0].store(mid, Ordering::Relaxed);
            self.shared.trend[c][1].store(slope, Ordering::Relaxed);
            self.shared.squash_db[c].store(self.engine.squashed(from), Ordering::Relaxed);
        }
        self.shared.auto_gain_db.store(self.engine.auto_gain_db(), Ordering::Relaxed);
        self.shared.set_calibration.store(self.engine.suggested_calibration().unwrap_or(f32::NAN), Ordering::Relaxed);
        self.shared.set_trim.store(self.engine.suggested_trim().unwrap_or(f32::NAN), Ordering::Relaxed);
        self.shared.frames.fetch_add(1, Ordering::Release);
    }
}

const LAYOUT: AudioIOLayout = AudioIOLayout {
    names: PortNames { aux_inputs: &["Side Chain"], ..PortNames::const_default() },
    ..AudioIOLayout::const_default()
};

impl Plugin for Fuller {
    const NAME: &'static str = "Fuller";
    const VENDOR: &'static str = birchsound_kit::SUITE.vendor;
    const URL: &'static str = birchsound_kit::SUITE.url;
    const EMAIL: &'static str = birchsound_kit::SUITE.email;
    const VERSION: &'static str = env!("CARGO_PKG_VERSION");

    const AUDIO_IO_LAYOUTS: &'static [AudioIOLayout] = &[
        AudioIOLayout {
            main_input_channels: NonZeroU32::new(2),
            main_output_channels: NonZeroU32::new(2),
            aux_input_ports: &[new_nonzero_u32(2)],
            ..LAYOUT
        },
        AudioIOLayout {
            main_input_channels: NonZeroU32::new(1),
            main_output_channels: NonZeroU32::new(1),
            aux_input_ports: &[new_nonzero_u32(1)],
            ..LAYOUT
        },
        AudioIOLayout { main_input_channels: NonZeroU32::new(2), main_output_channels: NonZeroU32::new(2), ..AudioIOLayout::const_default() },
        AudioIOLayout { main_input_channels: NonZeroU32::new(1), main_output_channels: NonZeroU32::new(1), ..AudioIOLayout::const_default() },
    ];

    type Editor = nice_plug_egui::EguiEditor<editor::FullerEditor>;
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

    fn process(&mut self, buffer: &mut Buffer, aux: &mut AuxiliaryBuffers, context: &mut impl ProcessContext<Self>) -> ProcessStatus {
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
        let key = aux.inputs.first().map(|b| b.as_slice_immutable()).filter(|k| !k.is_empty() && k.iter().all(|c| c.len() >= num_samples));
        let key = key.map(|k| [&k[0][..num_samples], &k[k.len().min(2) - 1][..num_samples]]);
        self.shared.sidechain_connected.store(key.is_some(), Ordering::Relaxed);

        let stereo = channels >= 2;
        let (first, rest) = io.split_at_mut(1);
        let right = rest.first_mut().map(|r| &mut r[..num_samples]);
        self.engine.process(&mut first[0][..num_samples], right, key, &s, &self.params.frozen.0);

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

impl ClapPlugin for Fuller {
    const CLAP_ID: &'static str = "com.birchsound.fuller";
    const CLAP_DESCRIPTION: Option<&'static str> = Some("Adaptive tone shaper");
    const CLAP_MANUAL_URL: Option<&'static str> = None;
    const CLAP_SUPPORT_URL: Option<&'static str> = None;
    const CLAP_FEATURES: &'static [ClapFeature] = &[ClapFeature::AudioEffect, ClapFeature::Stereo, ClapFeature::Mono, ClapFeature::Equalizer, ClapFeature::Mastering];
}

impl Vst3Plugin for Fuller {
    const VST3_CLASS_ID: [u8; 16] = *b"BirchSndFuller01";
    const VST3_SUBCATEGORIES: &'static [Vst3SubCategory] = &[Vst3SubCategory::Fx, Vst3SubCategory::Eq, Vst3SubCategory::Dynamics];
}

nice_export_clap!(Fuller);
nice_export_vst3!(Fuller);
