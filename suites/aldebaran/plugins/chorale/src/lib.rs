//! Chorale by Aldebaran Audio: turns one voice into a choir of 4, 8, 16 or 32 singers, each
//! with their own pitch, timing, vibrato and timbre, placed on a stage (singer by singer, or a
//! section at a time) and heard in a room or dry.
//!
//! The engine is `craft_tune::choir`. This crate holds the parameters, the stage (saved with
//! the project) and the editor.

mod editor;
mod factory;
mod params;
mod stage;

use atomic_float::AtomicF32;
use craft_tune::choir::{Choir, ChoirSettings, Place, MAX_SINGERS};
use nice_plug::prelude::*;
use nice_plug_egui::{EguiEditorState, RepaintNotifier};
use params::ChoraleParams;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::Arc;

/// State shared between the audio thread and the editor.
pub struct Shared {
    /// Each singer's loudest output since the editor last looked.
    pub peaks: [AtomicF32; MAX_SINGERS],
    /// The track is stereo (Stereo Spread works).
    pub stereo: AtomicBool,
    /// Bumped by the editor whenever it changes the stage.
    pub stage_version: AtomicU32,
    pub repaint: RepaintNotifier,
}

impl Shared {
    fn new() -> Self {
        Self { peaks: std::array::from_fn(|_| AtomicF32::new(0.0)), stereo: AtomicBool::new(true), stage_version: AtomicU32::new(0), repaint: RepaintNotifier::new() }
    }

    pub fn stage_changed(&self) {
        self.stage_version.fetch_add(1, Ordering::Relaxed);
    }
}

pub struct Chorale {
    params: Arc<ChoraleParams>,
    shared: Arc<Shared>,
    editor_state: Arc<EguiEditorState>,
    choir: Choir,
    sample_rate: f32,
    stereo: bool,
    in_channels: usize,
    /// The stage as last copied for the engine: (version, size), and samples since.
    stage_seen: Option<(u32, usize)>,
    stage_age: usize,
    places: [Place; MAX_SINGERS],
    seed: u32,
    repaint_counter: usize,
    /// Debug builds only: replace the input with a sung phrase when `FP_TEST_SIGNAL` is set.
    test_signal: bool,
    test_n: u64,
}

impl Default for Chorale {
    fn default() -> Self {
        let params = Arc::new(ChoraleParams::default());
        craft_gui::presets::load_default_at_startup(params.as_ref(), factory::PLUGIN, factory::NOT_IN_PRESETS);
        Self {
            params,
            shared: Arc::new(Shared::new()),
            editor_state: editor::default_state(),
            choir: Choir::new(48_000.0),
            sample_rate: 48_000.0,
            stereo: true,
            in_channels: 2,
            stage_seen: None,
            stage_age: 0,
            places: craft_tune::choir::default_places(),
            seed: 1,
            repaint_counter: 0,
            test_signal: cfg!(debug_assertions) && std::env::var_os("FP_TEST_SIGNAL").is_some(),
            test_n: 0,
        }
    }
}

/// A test phrase: a voice singing a slow line (A3, C4, E4, D4), a note a second, with gaps.
fn test_sample(n: u64, sample_rate: f32) -> f32 {
    use std::f32::consts::TAU;
    let t = n as f64 / sample_rate as f64;
    let notes = [57.0f64, 60.0, 64.0, 62.0];
    let k = (t as usize) % notes.len();
    let in_note = t.fract();
    if in_note > 0.85 {
        return 0.0;
    }
    let f = 440.0 * ((notes[k] - 69.0) / 12.0).exp2();
    // Phase from the note's start, with a gentle vibrato
    let phase = TAU as f64 * f * (in_note - 0.004 / (TAU as f64 * 5.5) * (TAU as f64 * 5.5 * in_note).cos());
    let env = (in_note * 30.0).min(1.0) * ((0.85 - in_note) * 30.0).min(1.0);
    let v: f64 = (1..12).map(|h| (phase * h as f64).sin() / (h as f64).powf(1.3)).sum();
    (0.2 * env * v) as f32
}

impl Chorale {
    fn settings(&self) -> ChoirSettings {
        let p = &self.params;
        let bypassed = p.bypass.value();
        ChoirSettings {
            singers: if bypassed { 0 } else { p.size.value().singers() },
            vibrato: p.vibrato.value() / 100.0,
            pitch: p.pitch.value() / 100.0,
            timing: p.timing.value() / 100.0,
            timbre: p.timbre.value() / 100.0,
            spread: p.spread.value() / 100.0,
            depth: p.depth.value() / 100.0,
            room_on: p.room_on.value() && !bypassed,
            room: p.room.value() / 100.0,
            room_size: p.room_size.value() / 100.0,
            low_cut_hz: p.low_cut.value(),
            mix: if bypassed { 0.0 } else { p.mix.value() / 100.0 },
            output: if bypassed { 1.0 } else { util::db_to_gain(p.output.value()) },
            sections: p.section_gains(),
            seed: self.seed,
            stereo: self.stereo,
        }
    }

    /// Copies the stage for the engine when it has changed (or now and then, for a project
    /// that has just loaded one).
    fn refresh_stage(&mut self, samples: usize) {
        let size = self.params.size.value().to_index();
        let version = self.shared.stage_version.load(Ordering::Relaxed);
        self.stage_age += samples;
        if self.stage_seen == Some((version, size)) && self.stage_age < 8192 {
            return;
        }
        // Never wait for the editor: try again next block
        if let Ok(stage) = self.params.stage.try_read() {
            self.places = stage.places(size);
            self.seed = stage.seed;
            self.stage_seen = Some((version, size));
            self.stage_age = 0;
            self.choir.set_places(&self.places);
        }
    }
}

impl Plugin for Chorale {
    const NAME: &'static str = "Chorale";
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
        // A mono voice into a stereo choir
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

    type Editor = nice_plug_egui::EguiEditor<editor::ChoraleEditor>;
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
        self.choir = Choir::new(self.sample_rate);
        self.stage_seen = None;
        self.refresh_stage(0);
        self.choir.set(&self.settings());
        self.choir.reset();
        context.set_latency_samples(self.choir.latency() as u32);
        true
    }

    fn reset(&mut self) {
        self.choir.set(&self.settings());
        self.choir.reset();
        self.test_n = 0;
    }

    fn process(&mut self, buffer: &mut Buffer, _aux: &mut AuxiliaryBuffers, _context: &mut impl ProcessContext<Self>) -> ProcessStatus {
        let num_samples = buffer.samples();
        let channels = buffer.channels();
        if num_samples == 0 || channels == 0 {
            return ProcessStatus::Normal;
        }
        self.refresh_stage(num_samples);
        let settings = self.settings();
        self.choir.set(&settings);
        let io = buffer.as_slice();
        // A mono-to-stereo track has the voice on the first channel only
        let in_channels = self.in_channels.min(channels);
        for i in 0..num_samples {
            if self.test_signal {
                let x = test_sample(self.test_n, self.sample_rate);
                self.test_n += 1;
                for ch in io.iter_mut() {
                    ch[i] = x;
                }
            }
            let mut frame = [io[0][i], if channels >= 2 { io[1][i] } else { io[0][i] }];
            self.choir.process(&mut frame, in_channels);
            io[0][i] = frame[0];
            if channels >= 2 {
                io[1][i] = frame[1];
            }
        }

        if self.editor_state.is_open() {
            let peaks = self.choir.take_peaks();
            for (a, p) in self.shared.peaks.iter().zip(peaks) {
                a.fetch_max(p, Ordering::Relaxed);
            }
            self.repaint_counter += num_samples;
            if self.repaint_counter as f32 > self.sample_rate / 30.0 {
                self.repaint_counter = 0;
                self.shared.repaint.request_repaint();
            }
        }
        ProcessStatus::Normal
    }
}

impl ClapPlugin for Chorale {
    const CLAP_ID: &'static str = "com.aldebaranaudio.chorale";
    const CLAP_DESCRIPTION: Option<&'static str> = Some("One voice into a choir of up to 32 singers, each placed on a stage");
    const CLAP_MANUAL_URL: Option<&'static str> = None;
    const CLAP_SUPPORT_URL: Option<&'static str> = None;
    const CLAP_FEATURES: &'static [ClapFeature] = &[ClapFeature::AudioEffect, ClapFeature::Chorus, ClapFeature::PitchShifter, ClapFeature::Stereo, ClapFeature::Mono];
}

impl Vst3Plugin for Chorale {
    const VST3_CLASS_ID: [u8; 16] = *b"AldebrnChorale01";
    const VST3_SUBCATEGORIES: &'static [Vst3SubCategory] = &[Vst3SubCategory::Fx, Vst3SubCategory::PitchShift, Vst3SubCategory::Modulation];
}

nice_export_clap!(Chorale);
nice_export_vst3!(Chorale);
