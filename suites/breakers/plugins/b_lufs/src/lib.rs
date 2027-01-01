//! B-LUFS by Breakers Audio: a program loudness meter for monitoring and logging. Momentary,
//! Short Term, Long Term (EBU, LM1 and dialog-gated DIAL at once), Loudness Range and True Peak,
//! with warnings, Over and Under counters, a loudness history and CSV logs. The audio passes
//! through untouched.

mod editor;
mod factory;
mod log;
mod params;

use breakers_dsp::loudness::{Meter, Readings, Weighting};
use craft_rt::{latest, LatestReceiver, LatestSender};
use log::{CsvLog, Entry, OFFLINE_ROWS};
use nice_plug::prelude::*;
use nice_plug_egui::{EguiEditorState, RepaintNotifier};
use params::{BLUFSParams, MomentaryScale};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

/// The product line this plugin belongs to (its badge is printed on the faceplate).
pub const SERIES: breakers_kit::Series = breakers_kit::series::CORE;

/// The history graph keeps this many 100 ms points (15 minutes).
pub const HISTORY_POINTS: usize = 9000;

/// Momentary and Short Term readings, one pair per block, for the history graph. Written by the
/// audio thread without locking.
pub struct History {
    points: Vec<AtomicU64>,
    /// Points written so far.
    count: AtomicUsize,
}

impl History {
    fn new() -> Self {
        Self { points: (0..HISTORY_POINTS).map(|_| AtomicU64::new(0)).collect(), count: AtomicUsize::new(0) }
    }

    fn push(&self, momentary: f32, short_term: f32) {
        let n = self.count.load(Ordering::Relaxed);
        self.points[n % HISTORY_POINTS].store((momentary.to_bits() as u64) << 32 | short_term.to_bits() as u64, Ordering::Relaxed);
        self.count.store(n + 1, Ordering::Release);
    }

    /// The latest `n` points (fewer at first), oldest first: (momentary, short term).
    pub fn latest(&self, n: usize, out: &mut Vec<(f32, f32)>) {
        out.clear();
        let count = self.count.load(Ordering::Acquire);
        let n = n.min(count).min(HISTORY_POINTS);
        for i in count - n..count {
            let v = self.points[i % HISTORY_POINTS].load(Ordering::Relaxed);
            out.push((f32::from_bits((v >> 32) as u32), f32::from_bits(v as u32)));
        }
    }
}

/// State shared between the audio thread, the editor and the log writer.
pub struct Shared {
    /// Latest meter readings, for the editor. Audio publishes; the editor drains.
    pub readings: Mutex<LatestReceiver<Readings>>,
    pub history: History,
    /// Channels in the track's layout.
    pub layout: AtomicUsize,
    /// Measuring right now (Play, and the transport running if Follow Transport is on).
    pub measuring: AtomicBool,
    /// Requests from the editor: Reset, clear the True Peak hold, clear the Momentary hold.
    pub reset: AtomicBool,
    pub reset_true_peak: AtomicBool,
    pub reset_momentary: AtomicBool,
    /// The real-time log, while one is open.
    pub realtime: Mutex<Option<CsvLog>>,
    pub realtime_on: AtomicBool,
    /// Where the off-line log goes when the plugin closes, and how many seconds it holds.
    pub offline_path: Mutex<Option<PathBuf>>,
    pub offline_rows: AtomicUsize,
    /// The last thing that went wrong with a log file.
    pub log_error: Mutex<Option<String>>,
    pub repaint: RepaintNotifier,
}

/// The unit the big readouts are shown in.
pub fn unit(p: &BLUFSParams) -> &'static str {
    match p.weighting.value().meter() {
        Weighting::K if p.mom_scale.value() == MomentaryScale::Lkfs => "LKFS",
        Weighting::K => "LUFS",
        Weighting::A => "dB(A)",
        Weighting::B => "dB(B)",
        Weighting::C => "dB(C)",
        Weighting::M => "dB SPL",
        Weighting::Flat => "dBFS",
    }
}

pub struct BLUFS {
    params: Arc<BLUFSParams>,
    shared: Arc<Shared>,
    editor_state: Arc<EguiEditorState>,
    meter: Meter,
    readings_tx: LatestSender<Readings>,
    layout: usize,
    sample_rate: f32,
    /// The off-line log: the first four hours measured by this instance.
    offline: Vec<Entry>,
    repaint_counter: usize,
    /// Debug builds only: replace the input with a program that changes level (and a stretch of
    /// talking) when `FP_TEST_SIGNAL` is set, so the standalone's dummy backend can exercise the
    /// meters.
    test_signal: bool,
    test_n: u64,
}

impl Default for BLUFS {
    fn default() -> Self {
        let params = Arc::new(BLUFSParams::default());
        craft_gui::presets::load_default_at_startup(params.as_ref(), factory::PLUGIN, factory::NOT_IN_PRESETS);
        let (readings_tx, readings_rx) = latest(32);
        // Debug builds only: start with the settings hidden (the large history), for screenshots
        if cfg!(debug_assertions) && std::env::var_os("FP_HISTORY").is_some() {
            if let Ok(mut v) = params.view.write() {
                v.settings = false;
            }
        }
        Self {
            params,
            shared: Arc::new(Shared {
                readings: Mutex::new(readings_rx),
                history: History::new(),
                layout: AtomicUsize::new(2),
                measuring: AtomicBool::new(false),
                reset: AtomicBool::new(false),
                reset_true_peak: AtomicBool::new(false),
                reset_momentary: AtomicBool::new(false),
                realtime: Mutex::new(None),
                realtime_on: AtomicBool::new(false),
                offline_path: Mutex::new(None),
                offline_rows: AtomicUsize::new(0),
                log_error: Mutex::new(None),
                repaint: RepaintNotifier::new(),
            }),
            editor_state: editor::default_state(),
            meter: Meter::new(48_000.0, 2),
            readings_tx,
            layout: 2,
            sample_rate: 48_000.0,
            offline: Vec::with_capacity(OFFLINE_ROWS),
            repaint_counter: 0,
            test_signal: cfg!(debug_assertions) && std::env::var_os("FP_TEST_SIGNAL").is_some(),
            test_n: 0,
        }
    }
}

/// A test program: a band whose level moves between sections, with a talking voice for a while.
fn test_sample(n: &mut u64, sample_rate: f32) -> f32 {
    use std::f32::consts::TAU;
    let t = *n as f32 / sample_rate;
    *n += 1;
    let section = (t / 8.0) as u32 % 4;
    if section == 3 {
        // Talking: a buzzy voice in syllables with pauses
        let syl = (t * 4.5).fract();
        let env = if syl < 0.7 { (std::f32::consts::PI * syl / 0.7).sin().powi(2) } else { 0.0 };
        // 140 Hz with a slow 20 Hz drift: the phase (in cycles) is the integral of the pitch
        let tt = t % 32.0 - 24.0;
        let f0 = 140.0 + 20.0 * (TAU * 0.7 * tt).sin();
        let cycles = 140.0 * tt - 20.0 / (TAU * 0.7) * (TAU * 0.7 * tt).cos();
        let voice: f32 = (1..=16).map(|k| (TAU * cycles * k as f32).sin() / (1.0 + ((f0 * k as f32 - 700.0) / 300.0).powi(2))).sum();
        return 0.05 * env * voice;
    }
    let level = [0.12, 0.25, 0.06][section as usize];
    let beat = (t * 2.0).fract();
    let kick = (-beat * 18.0).exp() * (TAU * 55.0 * t).sin();
    let chord = [220.0, 277.2, 329.6, 440.0].iter().map(|f| (TAU * f * t).sin()).sum::<f32>() / 4.0;
    level * (kick + chord)
}

impl Plugin for BLUFS {
    const NAME: &'static str = "B-LUFS";
    const VENDOR: &'static str = breakers_kit::SUITE.vendor;
    const URL: &'static str = breakers_kit::SUITE.url;
    const EMAIL: &'static str = breakers_kit::SUITE.email;
    const VERSION: &'static str = env!("CARGO_PKG_VERSION");

    // Stereo, mono, 5.1 (L R C LFE Ls Rs) and 5.0 (L R C Ls Rs)
    const AUDIO_IO_LAYOUTS: &'static [AudioIOLayout] = &[
        AudioIOLayout { main_input_channels: NonZeroU32::new(2), main_output_channels: NonZeroU32::new(2), ..AudioIOLayout::const_default() },
        AudioIOLayout { main_input_channels: NonZeroU32::new(1), main_output_channels: NonZeroU32::new(1), ..AudioIOLayout::const_default() },
        AudioIOLayout { main_input_channels: NonZeroU32::new(6), main_output_channels: NonZeroU32::new(6), ..AudioIOLayout::const_default() },
        AudioIOLayout { main_input_channels: NonZeroU32::new(5), main_output_channels: NonZeroU32::new(5), ..AudioIOLayout::const_default() },
    ];

    type Editor = nice_plug_egui::EguiEditor<editor::BLUFSEditor>;
    type SysExMessage = ();
    type BackgroundTask = Entry;

    fn params(&self) -> Arc<dyn Params> {
        self.params.clone()
    }

    fn editor(&mut self, _async_executor: AsyncExecutor<Self>) -> Option<Self::Editor> {
        editor::create(self.params.clone(), self.shared.clone(), craft_gui::window::remember(&self.editor_state, &self.params.window, factory::PLUGIN))
    }

    /// Writes real-time log rows (on the background thread).
    fn task_executor(&mut self) -> TaskExecutor<Self> {
        let shared = self.shared.clone();
        Box::new(move |entry| {
            let mut log = shared.realtime.lock().unwrap_or_else(|e| e.into_inner());
            if let Some(file) = log.as_mut() {
                if let Err(e) = file.write(&entry) {
                    *shared.log_error.lock().unwrap_or_else(|e| e.into_inner()) = Some(format!("Real-time log stopped: {e}"));
                    *log = None;
                    shared.realtime_on.store(false, Ordering::Relaxed);
                }
            }
        })
    }

    fn activate(&mut self, layout: &AudioIOLayout, buffer_config: &BufferConfig, _context: &mut impl ActivateContext<Self>) -> bool {
        self.sample_rate = buffer_config.sample_rate;
        self.layout = layout.main_input_channels.map_or(2, |c| c.get() as usize).min(breakers_dsp::loudness::MAX_CHANNELS);
        self.shared.layout.store(self.layout, Ordering::Relaxed);
        self.meter = Meter::new(self.sample_rate as f64, self.layout);
        self.meter.set(&self.params.settings());
        true
    }

    fn reset(&mut self) {
        self.meter.set(&self.params.settings());
        self.meter.clear();
    }

    fn process(&mut self, buffer: &mut Buffer, _aux: &mut AuxiliaryBuffers, context: &mut impl ProcessContext<Self>) -> ProcessStatus {
        let num_samples = buffer.samples();
        let channels = buffer.channels().min(self.layout);
        if num_samples == 0 || channels == 0 {
            return ProcessStatus::Normal;
        }
        let s = &self.shared;
        if s.reset.swap(false, Ordering::Relaxed) {
            self.meter.reset();
        }
        if s.reset_true_peak.swap(false, Ordering::Relaxed) {
            self.meter.reset_true_peak();
        }
        if s.reset_momentary.swap(false, Ordering::Relaxed) {
            self.meter.reset_momentary_max();
        }
        let p = &self.params;
        self.meter.set(&p.settings());
        let transport = context.transport();
        let measuring = p.measure.value() && (!p.follow.value() || transport.playing);
        let position = transport.pos_seconds();
        s.measuring.store(measuring, Ordering::Relaxed);
        let method = p.method.value().meter().index();
        let realtime = s.realtime_on.load(Ordering::Relaxed);

        let io = buffer.as_slice();
        let mut frame = [0.0f32; breakers_dsp::loudness::MAX_CHANNELS];
        let mut updated = false;
        for i in 0..num_samples {
            if self.test_signal {
                let x = test_sample(&mut self.test_n, self.sample_rate);
                for ch in io.iter_mut().take(channels) {
                    ch[i] = x;
                }
            }
            for (c, ch) in io.iter().take(channels).enumerate() {
                frame[c] = ch[i];
            }
            if !self.meter.push(&frame[..channels], measuring) {
                continue;
            }
            updated = true;
            let r = self.meter.readings();
            s.history.push(r.momentary, r.short_term);
            if let Some(row) = self.meter.take_row() {
                let entry = Entry { row, position: position.map(|p| p + i as f64 / self.sample_rate as f64), method };
                if self.offline.len() < OFFLINE_ROWS {
                    // Capacity was reserved up front: no allocation here
                    self.offline.push(entry);
                    s.offline_rows.store(self.offline.len(), Ordering::Relaxed);
                }
                if realtime {
                    context.execute_background(entry);
                }
            }
        }

        if updated {
            self.readings_tx.publish(*self.meter.readings());
        }
        if self.editor_state.is_open() {
            self.repaint_counter += num_samples;
            if self.repaint_counter as f32 > self.sample_rate / 30.0 {
                self.repaint_counter = 0;
                s.repaint.request_repaint();
            }
        }
        ProcessStatus::Normal
    }
}

impl Drop for BLUFS {
    /// The off-line log is written when the plugin closes.
    fn drop(&mut self) {
        let path = self.shared.offline_path.lock().unwrap_or_else(|e| e.into_inner()).clone();
        if let Some(path) = path {
            let header = log::header(&self.params, self.layout, "off-line");
            if let Err(e) = log::write_offline(&path, &header, &self.offline) {
                nice_log!("B-LUFS: couldn't write the off-line log {}: {e}", path.display());
            }
        }
    }
}

impl ClapPlugin for BLUFS {
    const CLAP_ID: &'static str = "com.breakersaudio.b-lufs";
    const CLAP_DESCRIPTION: Option<&'static str> = Some("Loudness meter: momentary, short term, long term (EBU, LM1, dialog), loudness range and true peak, with warnings and CSV logs");
    const CLAP_MANUAL_URL: Option<&'static str> = None;
    const CLAP_SUPPORT_URL: Option<&'static str> = None;
    const CLAP_FEATURES: &'static [ClapFeature] = &[ClapFeature::AudioEffect, ClapFeature::Analyzer, ClapFeature::Utility, ClapFeature::Stereo, ClapFeature::Mono, ClapFeature::Surround];
}

impl Vst3Plugin for BLUFS {
    const VST3_CLASS_ID: [u8; 16] = *b"BreakersBLUFS001";
    const VST3_SUBCATEGORIES: &'static [Vst3SubCategory] = &[Vst3SubCategory::Fx, Vst3SubCategory::Analyzer, Vst3SubCategory::Surround];
}

nice_export_clap!(BLUFS);
nice_export_vst3!(BLUFS);
