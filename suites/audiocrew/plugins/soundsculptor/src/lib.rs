//! SoundSculptor by Audio Crew: a chain of effects shaped by drawn LFO waves and envelope
//! followers, each split into up to three bands. The engine lives in `audiocrew_dsp::sculpt`.

#![allow(clippy::needless_range_loop)]

mod editor;
pub mod factory;
pub mod loader;
pub mod params;
pub mod state;

use audiocrew_dsp::sculpt::shared::{Display, Resources};
use audiocrew_dsp::sculpt::{compile, Engine, NoteOn, Transport};
use loader::{Loader, Task};
use nice_plug::midi::{Channel, Key, VoiceID};
use nice_plug::prelude::*;
use nice_plug_egui::{EguiEditorState, RepaintNotifier};
use params::SculptParams;
use state::PatchHandle;
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};

/// Frames of plugin input and output for the editor's spectrum and vectorscope.
pub type Frame4 = [f32; 4];

/// State shared between the audio thread, the loader and the editor.
pub struct Shared {
    pub display: Arc<Display>,
    pub resources: Arc<Resources>,
    pub repaint: RepaintNotifier,
    pub stream: Mutex<Option<rtrb::Consumer<Frame4>>>,
}

const MAX_NOTES: usize = 256;

pub struct SoundSculptor {
    params: Arc<SculptParams>,
    handle: Arc<PatchHandle>,
    shared: Arc<Shared>,
    loader: Arc<Loader>,
    editor_state: Arc<EguiEditorState>,
    engine: Engine,
    sr: f32,
    latency: u32,
    notes: Vec<NoteOn>,
    mono: Vec<f32>,
    in_l: Vec<f32>,
    in_r: Vec<f32>,
    stream: Option<rtrb::Producer<Frame4>>,
    repaint_counter: usize,
    /// Debug builds only: a drum loop instead of the input (`FP_TEST_SIGNAL`), for screenshots.
    test_signal: bool,
    test_n: u64,
    test_rng: u32,
}

impl Default for SoundSculptor {
    fn default() -> Self {
        let params = Arc::new(SculptParams::default());
        let handle = state::handle(params.patch.clone());
        craft_gui::presets::load_default_at_startup_with(params.as_ref(), factory::PLUGIN, factory::NOT_IN_PRESETS, handle.as_ref());
        if cfg!(debug_assertions) {
            factory::debug_startup(&params, &handle);
        }
        let display = Arc::new(Display::default());
        let resources = Arc::new(Resources::default());
        let (producer, consumer) = rtrb::RingBuffer::new(16384);
        let shared = Arc::new(Shared { display: display.clone(), resources: resources.clone(), repaint: RepaintNotifier::new(), stream: Mutex::new(Some(consumer)) });
        let loader = Arc::new(Loader::new(params.clone(), params.patch.clone(), resources.clone(), display.clone()));
        Self {
            engine: Engine::new(48000.0, display, resources),
            params,
            handle,
            shared,
            loader,
            editor_state: editor::default_state(),
            sr: 48000.0,
            latency: 0,
            notes: Vec::with_capacity(MAX_NOTES),
            mono: Vec::new(),
            in_l: Vec::new(),
            in_r: Vec::new(),
            stream: Some(producer),
            repaint_counter: 0,
            test_signal: cfg!(debug_assertions) && std::env::var_os("FP_TEST_SIGNAL").is_some(),
            test_n: 0,
            test_rng: 0x1234_5678,
        }
    }
}

impl Plugin for SoundSculptor {
    const NAME: &'static str = "SoundSculptor";
    const VENDOR: &'static str = audiocrew_kit::SUITE.vendor;
    const URL: &'static str = audiocrew_kit::SUITE.url;
    const EMAIL: &'static str = audiocrew_kit::SUITE.email;
    const VERSION: &'static str = env!("CARGO_PKG_VERSION");

    const AUDIO_IO_LAYOUTS: &'static [AudioIOLayout] = &[
        AudioIOLayout {
            main_input_channels: NonZeroU32::new(2),
            main_output_channels: NonZeroU32::new(2),
            aux_input_ports: &[new_nonzero_u32(2)],
            names: PortNames { layout: Some("Stereo"), main_input: Some("Input"), main_output: Some("Output"), aux_inputs: &["Sidechain"], aux_outputs: &[] },
            ..AudioIOLayout::const_default()
        },
        AudioIOLayout {
            main_input_channels: NonZeroU32::new(2),
            main_output_channels: NonZeroU32::new(2),
            ..AudioIOLayout::const_default()
        },
        AudioIOLayout {
            main_input_channels: NonZeroU32::new(1),
            main_output_channels: NonZeroU32::new(1),
            aux_input_ports: &[new_nonzero_u32(1)],
            names: PortNames { layout: Some("Mono"), main_input: Some("Input"), main_output: Some("Output"), aux_inputs: &["Sidechain"], aux_outputs: &[] },
            ..AudioIOLayout::const_default()
        },
    ];

    const MIDI_INPUT: MidiConfig = MidiConfig::Basic;
    const MIDI_OUTPUT: MidiConfig = MidiConfig::Basic;
    const SAMPLE_ACCURATE_AUTOMATION: bool = false;

    type Editor = nice_plug_egui::EguiEditor<editor::SculptEditor>;
    type SysExMessage = ();
    type BackgroundTask = Task;

    fn params(&self) -> Arc<dyn Params> {
        self.params.clone()
    }

    fn task_executor(&mut self) -> TaskExecutor<Self> {
        let loader = self.loader.clone();
        Box::new(move |task| loader.run(task))
    }

    fn editor(&mut self, _async_executor: AsyncExecutor<Self>) -> Option<Self::Editor> {
        editor::create(
            self.params.clone(),
            self.handle.clone(),
            self.shared.clone(),
            craft_gui::window::remember_at_least(&self.editor_state, &self.params.window, factory::PLUGIN, editor::MIN_SIZE),
        )
    }

    fn activate(&mut self, _layout: &AudioIOLayout, buffer_config: &BufferConfig, context: &mut impl ActivateContext<Self>) -> bool {
        self.sr = buffer_config.sample_rate;
        self.engine = Engine::new(self.sr, self.shared.display.clone(), self.shared.resources.clone());
        // The host may have restored a project: hand its patch to the engine
        self.handle.changed_externally();
        let patch = self.handle.snapshot();
        self.engine.set_compiled(compile(&patch));
        self.engine.set_controls(&self.params.controls(0));
        self.mono = vec![0.0; buffer_config.max_buffer_size as usize];
        self.in_l = vec![0.0; buffer_config.max_buffer_size as usize];
        self.in_r = vec![0.0; buffer_config.max_buffer_size as usize];
        // Ask for big buffers now rather than on the first block
        let mut probe_l = [0.0f32; 1];
        let mut probe_r = [0.0f32; 1];
        self.engine.process(&mut probe_l, &mut probe_r, None, &[], &Transport { bpm: 120.0, beats_per_bar: 4.0, ..Transport::default() });
        let bits = self.engine.take_requests();
        if bits != 0 {
            self.loader.run(Task::Load(bits));
        }
        self.latency = self.engine.latency() as u32;
        context.set_latency_samples(self.latency);
        true
    }

    fn reset(&mut self) {
        self.engine.reset();
    }

    fn process(&mut self, buffer: &mut Buffer, aux: &mut AuxiliaryBuffers, context: &mut impl ProcessContext<Self>) -> ProcessStatus {
        let n = buffer.samples();
        if n == 0 {
            return ProcessStatus::Normal;
        }
        let t = context.transport();
        let bpb = match (t.time_sig_numerator, t.time_sig_denominator) {
            (Some(num), Some(den)) if num > 0 && den > 0 => num as f64 * 4.0 / den as f64,
            _ => 4.0,
        };
        let tr = Transport { playing: t.playing, beats: t.pos_beats(), seconds: t.pos_seconds(), bpm: t.tempo.unwrap_or(120.0), beats_per_bar: bpb };

        self.notes.clear();
        while let Some(ev) = context.next_event() {
            if let NoteEvent::NoteOn { timing, channel, key: Key::Number(note), velocity, .. } = ev {
                if velocity > 0.0 && self.notes.len() < MAX_NOTES {
                    self.notes.push(NoteOn { at: timing as usize, note, channel: channel.number().unwrap_or(0) });
                }
            }
        }

        self.engine.take_patch(&self.handle.handoff);
        self.engine.set_controls(&self.params.controls(n as u32));
        let display_on = self.editor_state.is_open();
        self.shared.display.active.store(display_on, Ordering::Relaxed);

        let channels = buffer.channels();
        let io = buffer.as_slice();
        if self.test_signal {
            for i in 0..n {
                let x = self.test_frame();
                for c in io.iter_mut() {
                    c[i] = x;
                }
            }
        }
        let sc_buf = aux.inputs.first_mut().map(|b| b.as_slice_immutable());
        let sc = sc_buf.and_then(|s| match s.len() {
            0 => None,
            1 => Some((&s[0][..n], &s[0][..n])),
            _ => Some((&s[0][..n], &s[1][..n])),
        });
        // The input, before processing, for the editor
        let shown = n.min(self.in_l.len());
        if display_on {
            self.in_l[..shown].copy_from_slice(&io[0][..shown]);
            let r = if channels > 1 { &io[1][..shown] } else { &io[0][..shown] };
            self.in_r[..shown].copy_from_slice(r);
        }
        if channels >= 2 {
            let (a, b) = io.split_at_mut(1);
            self.engine.process(&mut a[0][..n], &mut b[0][..n], sc, &self.notes, &tr);
        } else {
            let len = n.min(self.mono.len());
            let m = &mut self.mono[..len];
            m.copy_from_slice(&io[0][..len]);
            self.engine.process(&mut io[0][..len], m, sc, &self.notes, &tr);
        }
        if display_on {
            if let Some(p) = self.stream.as_mut() {
                for i in 0..shown.min(p.slots()) {
                    let l = io[0][i];
                    let r = if channels > 1 { io[1][i] } else { l };
                    let _ = p.push([self.in_l[i], self.in_r[i], l, r]);
                }
            }
        }

        // MIDI notes on detected transients
        for &(at, note) in self.engine.midi_out() {
            let key = Key::Number(note);
            let channel = Channel::Number(0);
            let _ = context.try_send_event(NoteEvent::NoteOn { timing: at as u32, voice_id: VoiceID::Wildcard, channel, key, velocity: 1.0 });
            let _ = context.try_send_event(NoteEvent::NoteOff { timing: (at + 32).min(n - 1) as u32, voice_id: VoiceID::Wildcard, channel, key, velocity: 0.0 });
        }

        let latency = self.engine.latency() as u32;
        if latency != self.latency {
            self.latency = latency;
            context.set_latency_samples(latency);
        }
        let bits = self.engine.take_requests();
        if bits != 0 {
            self.shared.resources.pending.fetch_or(bits, Ordering::Relaxed);
            context.execute_background(Task::Load(bits));
        }

        if display_on {
            self.repaint_counter += n;
            if self.repaint_counter as f32 > self.sr / 30.0 {
                self.repaint_counter = 0;
                self.shared.repaint.request_repaint();
            }
        }
        let c = self.engine.compiled();
        let tails = c.in_chain(audiocrew_dsp::sculpt::Kind::Reverb) || c.in_chain(audiocrew_dsp::sculpt::Kind::Echo);
        if tails {
            ProcessStatus::KeepAlive
        } else {
            ProcessStatus::Normal
        }
    }
}

impl SoundSculptor {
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
        let snare = if beat_no % 2 == 1 { noise * (-in_beat * 18.0).exp() * 0.6 + (std::f32::consts::TAU * 190.0 * in_beat).sin() * (-in_beat * 20.0).exp() * 0.4 } else { 0.0 };
        let hat = noise * (-eighth * 60.0).exp() * 0.15;
        let pad = 0.12 * ((std::f32::consts::TAU * 220.0 * self.test_n as f32 / sr).sin() + 0.6 * (std::f32::consts::TAU * 277.2 * self.test_n as f32 / sr).sin());
        0.45 * (0.8 * kick + snare + hat + pad)
    }
}

impl ClapPlugin for SoundSculptor {
    const CLAP_ID: &'static str = "com.audiocrew.soundsculptor";
    const CLAP_DESCRIPTION: Option<&'static str> = Some("Multi-effect shaped by drawn LFOs and envelope followers, in up to three bands");
    const CLAP_MANUAL_URL: Option<&'static str> = None;
    const CLAP_SUPPORT_URL: Option<&'static str> = None;
    const CLAP_FEATURES: &'static [ClapFeature] = &[ClapFeature::AudioEffect, ClapFeature::Stereo, ClapFeature::Mono, ClapFeature::Filter, ClapFeature::Distortion];
}

impl Vst3Plugin for SoundSculptor {
    const VST3_CLASS_ID: [u8; 16] = *b"AudioCrwSculpt01";
    const VST3_SUBCATEGORIES: &'static [Vst3SubCategory] = &[Vst3SubCategory::Fx, Vst3SubCategory::Modulation];
}

nice_export_clap!(SoundSculptor);
nice_export_vst3!(SoundSculptor);
