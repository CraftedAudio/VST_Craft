//! Tandem by Aldebaran Audio: double tracking from one take. The voice is sung again, once or
//! as a pair, with its own small differences in pitch, timing, vibrato and timbre, in unison
//! or an octave away, and the voice and its doubles are leveled and panned.
//!
//! The engine is `craft_tune::doubler`. This crate holds the parameters, the trace the
//! editor's scope draws, and the editor.

mod editor;
mod factory;
mod params;

use atomic_float::AtomicF32;
use craft_tune::doubler::{Doubler, DoublerSettings, Frame};
use nice_plug::prelude::*;
use nice_plug_egui::{EguiEditorState, RepaintNotifier};
use params::{gain, Doubles, TandemParams};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;

/// Hops of the engine's display frames kept for the scope (3 ms each: about six seconds).
pub const TRACE_LEN: usize = 2048;

/// The display frames, written by the audio thread and read by the editor without locks. A
/// frame being rewritten while it's read is a glitch in a drawing, nothing worse.
pub struct Trace {
    /// Per frame: pitch (NaN when unvoiced), cents 1 and 2, timing 1 and 2 (ms), duck (dB),
    /// and which doubles are heard (bits).
    frames: Vec<[AtomicF32; 7]>,
    /// Frames written so far.
    written: AtomicU64,
}

impl Trace {
    fn new() -> Self {
        Self { frames: (0..TRACE_LEN).map(|_| std::array::from_fn(|_| AtomicF32::new(0.0))).collect(), written: AtomicU64::new(0) }
    }

    fn push(&self, f: &Frame) {
        let n = self.written.load(Ordering::Relaxed);
        let slot = &self.frames[(n % TRACE_LEN as u64) as usize];
        let live = f.live.iter().enumerate().fold(0u32, |b, (i, &l)| b | ((l as u32) << i));
        let values = [f.pitch.unwrap_or(f32::NAN), f.cents[0], f.cents[1], f.timing_ms[0], f.timing_ms[1], f.duck_db, live as f32];
        for (a, v) in slot.iter().zip(values) {
            a.store(v, Ordering::Relaxed);
        }
        self.written.store(n + 1, Ordering::Release);
    }

    /// Frames written so far.
    pub fn written(&self) -> u64 {
        self.written.load(Ordering::Acquire)
    }

    /// Frame number `n` (it must be one of the last [`TRACE_LEN`] written).
    pub fn get(&self, n: u64) -> Frame {
        let s = &self.frames[(n % TRACE_LEN as u64) as usize];
        let v: [f32; 7] = std::array::from_fn(|i| s[i].load(Ordering::Relaxed));
        let live = v[6] as u32;
        Frame {
            pitch: (!v[0].is_nan()).then_some(v[0]),
            cents: [v[1], v[2]],
            timing_ms: [v[3], v[4]],
            duck_db: v[5],
            live: std::array::from_fn(|i| live & (1 << i) != 0),
        }
    }
}

/// State shared between the audio thread and the editor.
pub struct Shared {
    pub trace: Trace,
    /// The track is stereo (the pans work).
    pub stereo: AtomicBool,
    pub latency_ms: AtomicF32,
    pub repaint: RepaintNotifier,
}

pub struct Tandem {
    params: Arc<TandemParams>,
    shared: Arc<Shared>,
    editor_state: Arc<EguiEditorState>,
    doubler: Doubler,
    sample_rate: f32,
    stereo: bool,
    in_channels: usize,
    latency: usize,
    hops_seen: u64,
    repaint_counter: usize,
    /// Debug builds only: replace the input with a sung phrase when `FP_TEST_SIGNAL` is set.
    test_signal: bool,
    test_n: u64,
    noise: u32,
}

impl Default for Tandem {
    fn default() -> Self {
        let params = Arc::new(TandemParams::default());
        craft_gui::presets::load_default_at_startup(params.as_ref(), factory::PLUGIN, factory::NOT_IN_PRESETS);
        Self {
            params,
            shared: Arc::new(Shared { trace: Trace::new(), stereo: AtomicBool::new(true), latency_ms: AtomicF32::new(0.0), repaint: RepaintNotifier::new() }),
            editor_state: editor::default_state(),
            doubler: Doubler::new(48_000.0),
            sample_rate: 48_000.0,
            stereo: true,
            in_channels: 2,
            latency: 0,
            hops_seen: 0,
            repaint_counter: 0,
            test_signal: cfg!(debug_assertions) && std::env::var_os("FP_TEST_SIGNAL").is_some(),
            test_n: 0,
            noise: 1,
        }
    }
}

/// A test phrase: a voice singing a slow line (A3, C4, E4, D4), a note a second, with an "s"
/// in each gap.
fn test_sample(n: u64, sample_rate: f32, noise: &mut u32) -> f32 {
    use std::f64::consts::TAU;
    let t = n as f64 / sample_rate as f64;
    let notes = [57.0f64, 60.0, 64.0, 62.0];
    let k = (t as usize) % notes.len();
    let in_note = t.fract();
    if in_note > 0.85 {
        // A short hiss in the gap, then silence
        if in_note < 0.93 {
            *noise ^= *noise << 13;
            *noise ^= *noise >> 17;
            *noise ^= *noise << 5;
            let w = (*noise >> 8) as f32 / (1u32 << 24) as f32 - 0.5;
            let env = ((in_note - 0.85) * 60.0).min(1.0).min((0.93 - in_note) * 60.0) as f32;
            return 0.12 * w * env;
        }
        return 0.0;
    }
    let f = 440.0 * ((notes[k] - 69.0) / 12.0).exp2();
    let phase = TAU * f * (in_note - 0.005 / (TAU * 5.5) * (TAU * 5.5 * in_note).cos());
    let env = (in_note * 30.0).min(1.0) * ((0.85 - in_note) * 30.0).min(1.0);
    let v: f64 = (1..12).map(|h| (phase * h as f64).sin() / (h as f64).powf(1.3)).sum();
    (0.2 * env * v) as f32
}

impl Tandem {
    fn settings(&self) -> DoublerSettings {
        let p = &self.params;
        let bypassed = p.bypass.value();
        let doubles = match p.doubles.value() {
            Doubles::Single => 1,
            Doubles::Pair => 2,
        };
        DoublerSettings {
            range: p.range.value().vocal(),
            low_latency: p.low_latency.value(),
            doubles: if bypassed { 0 } else { doubles },
            pitch: p.pitch.value() / 100.0,
            timing: p.timing.value() / 100.0,
            timbre: p.timbre.value() / 100.0,
            vibrato: p.vibrato.value() / 100.0,
            intervals: [p.interval_1.value().interval(), p.interval_2.value().interval()],
            sibilance: p.sibilance.value() / 100.0,
            low_cut_hz: p.low_cut.value(),
            high_cut_hz: p.high_cut.value(),
            original_level: if bypassed { 1.0 } else { gain(&p.original_level) },
            double_levels: [gain(&p.double_level), gain(&p.double2_level)],
            original_pan: if bypassed { 0.0 } else { p.original_pan.value() / 100.0 },
            double_pan: p.double_pan.value() / 100.0,
            stereo: self.stereo,
        }
    }

    fn set_latency(&mut self, latency: usize) {
        self.latency = latency;
        self.shared.latency_ms.store(latency as f32 / self.sample_rate * 1000.0, Ordering::Relaxed);
    }
}

impl Plugin for Tandem {
    const NAME: &'static str = "Tandem";
    const VENDOR: &'static str = aldebaran_kit::SUITE.vendor;
    const URL: &'static str = aldebaran_kit::SUITE.url;
    const EMAIL: &'static str = aldebaran_kit::SUITE.email;
    const VERSION: &'static str = env!("CARGO_PKG_VERSION");

    const AUDIO_IO_LAYOUTS: &'static [AudioIOLayout] = &[
        AudioIOLayout {
            main_input_channels: NonZeroU32::new(2),
            main_output_channels: NonZeroU32::new(2),
            ..AudioIOLayout::const_default()
        },
        // A mono voice onto a stereo track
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

    type Editor = nice_plug_egui::EguiEditor<editor::TandemEditor>;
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
        self.stereo = layout.main_output_channels.map_or(2, |c| c.get()) >= 2;
        self.in_channels = layout.main_input_channels.map_or(2, |c| c.get() as usize).clamp(1, 2);
        self.shared.stereo.store(self.stereo, Ordering::Relaxed);
        self.doubler = Doubler::new(self.sample_rate);
        self.doubler.set(&self.settings());
        self.doubler.reset();
        let latency = self.doubler.latency();
        self.set_latency(latency);
        context.set_latency_samples(latency as u32);
        true
    }

    fn reset(&mut self) {
        self.doubler.set(&self.settings());
        self.doubler.reset();
        self.test_n = 0;
    }

    fn process(&mut self, buffer: &mut Buffer, _aux: &mut AuxiliaryBuffers, context: &mut impl ProcessContext<Self>) -> ProcessStatus {
        let num_samples = buffer.samples();
        let channels = buffer.channels();
        if num_samples == 0 || channels == 0 {
            return ProcessStatus::Normal;
        }
        let settings = self.settings();
        self.doubler.set(&settings);
        let open = self.editor_state.is_open();
        let io = buffer.as_slice();
        // A mono-to-stereo track has the voice on the first channel only
        let in_channels = self.in_channels.min(channels);
        for i in 0..num_samples {
            if self.test_signal {
                let x = test_sample(self.test_n, self.sample_rate, &mut self.noise);
                self.test_n += 1;
                for ch in io.iter_mut() {
                    ch[i] = x;
                }
            }
            let mut frame = [io[0][i], if channels >= 2 { io[1][i] } else { io[0][i] }];
            self.doubler.process(&mut frame, in_channels);
            io[0][i] = frame[0];
            if channels >= 2 {
                io[1][i] = frame[1];
            }
            if open && self.doubler.hops() != self.hops_seen {
                self.hops_seen = self.doubler.hops();
                self.shared.trace.push(&self.doubler.frame());
            }
        }
        // A range or mode switch has gone through
        let latency = self.doubler.latency();
        if latency != self.latency {
            self.set_latency(latency);
            context.set_latency_samples(latency as u32);
        }

        if open {
            self.repaint_counter += num_samples;
            if self.repaint_counter as f32 > self.sample_rate / 30.0 {
                self.repaint_counter = 0;
                self.shared.repaint.request_repaint();
            }
        }
        ProcessStatus::Normal
    }
}

impl ClapPlugin for Tandem {
    const CLAP_ID: &'static str = "com.aldebaranaudio.tandem";
    const CLAP_DESCRIPTION: Option<&'static str> = Some("Double tracking from one take: a second voice (or a pair) with its own pitch, timing, vibrato and timbre");
    const CLAP_MANUAL_URL: Option<&'static str> = None;
    const CLAP_SUPPORT_URL: Option<&'static str> = None;
    const CLAP_FEATURES: &'static [ClapFeature] = &[ClapFeature::AudioEffect, ClapFeature::PitchShifter, ClapFeature::Stereo, ClapFeature::Mono];
}

impl Vst3Plugin for Tandem {
    const VST3_CLASS_ID: [u8; 16] = *b"AldebrnTandem001";
    const VST3_SUBCATEGORIES: &'static [Vst3SubCategory] = &[Vst3SubCategory::Fx, Vst3SubCategory::PitchShift];
}

nice_export_clap!(Tandem);
nice_export_vst3!(Tandem);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_trace_keeps_frames() {
        let t = Trace::new();
        let f = Frame { pitch: Some(57.0), cents: [3.0, -4.0], timing_ms: [10.0, -5.0], duck_db: -6.0, live: [true, false] };
        t.push(&Frame::default());
        t.push(&f);
        assert_eq!(t.written(), 2);
        assert_eq!(t.get(1), f);
        assert_eq!(t.get(0).pitch, None);
    }

    #[test]
    fn the_test_phrase_is_a_voice() {
        let mut noise = 1;
        let peak = (0..96_000).map(|n| test_sample(n, 48_000.0, &mut noise).abs()).fold(0.0, f32::max);
        assert!(peak > 0.1 && peak < 1.0);
    }
}
