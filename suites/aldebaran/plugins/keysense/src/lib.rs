//! KeySense by Aldebaran Audio: detects the key, scale, reference tuning and tempo of a mix
//! (live, or from an audio file) and sends the key and scale to the suite's tuners.
//!
//! The audio passes through unchanged. The audio thread mixes it to mono, decimates it and
//! hands it to the worker thread ([`engine`]), which does the analysis; File mode decodes and
//! analyzes on a thread of its own ([`file`]). Sends go over the suite's key bus
//! (`aldebaran_kit::keybus`), which VocalPitch RT and VocalPitch Pro watch.

mod editor;
mod engine;
mod factory;
mod file;
mod params;

use craft_tune::songkey::Decimator;
use engine::{Shared, Worker, RING};
use nice_plug::prelude::*;
use nice_plug_egui::EguiEditorState;
use params::KeySenseParams;
use std::sync::atomic::Ordering;
use std::sync::Arc;

/// The keyboard's audition tone: a soft, decaying tone of a few overtones.
#[derive(Default)]
struct Voice {
    freq: f32,
    phase: f32,
    t: f32,
    on: bool,
}

impl Voice {
    const LENGTH_S: f32 = 1.6;

    fn start(&mut self, note: i32) {
        self.freq = 440.0 * ((note as f32 - 69.0) / 12.0).exp2();
        self.t = 0.0;
        self.on = true;
    }

    #[inline]
    fn next(&mut self, sample_rate: f32) -> f32 {
        if !self.on {
            return 0.0;
        }
        use std::f32::consts::TAU;
        let env = (self.t * 400.0).min(1.0) * (-self.t * 2.6).exp();
        let p = TAU * self.phase;
        let v = p.sin() + 0.35 * (2.0 * p).sin() + 0.12 * (3.0 * p).sin() + 0.05 * (4.0 * p).sin();
        self.phase = (self.phase + self.freq / sample_rate).fract();
        self.t += 1.0 / sample_rate;
        if self.t > Self::LENGTH_S {
            self.on = false;
        }
        0.16 * env * v
    }
}

pub struct KeySense {
    params: Arc<KeySenseParams>,
    shared: Arc<Shared>,
    editor_state: Arc<EguiEditorState>,
    _worker: Worker,
    ring: rtrb::Producer<f32>,
    decimator: Decimator,
    sample_rate: f32,
    /// The Key / Scale and Send values last seen (to notice automation).
    last_key: usize,
    last_send: bool,
    /// Whether the saved session has been looked at (once, after the project loads).
    session_checked: bool,
    audition_seq: u32,
    voice: Voice,
    level_sum: f32,
    level_n: usize,
    /// Debug builds only: replace the input with a song (drums over Am - F - C - G at 96 BPM,
    /// which reads as C major) and act as if the transport plays, when `FP_TEST_SIGNAL` is set.
    test_signal: bool,
    test_n: u64,
}

impl Default for KeySense {
    fn default() -> Self {
        let params = Arc::new(KeySenseParams::default());
        craft_gui::presets::load_default_at_startup(params.as_ref(), factory::PLUGIN, factory::NOT_IN_PRESETS);
        let shared = Arc::new(Shared::new());
        let (ring, consumer) = rtrb::RingBuffer::new(RING);
        let worker = Worker::spawn(params.clone(), shared.clone(), consumer);
        Self {
            last_key: params.key.value().to_index(),
            params,
            shared,
            editor_state: editor::default_state(),
            _worker: worker,
            ring,
            decimator: Decimator::new(48_000.0),
            sample_rate: 48_000.0,
            last_send: false,
            session_checked: false,
            audition_seq: 0,
            voice: Voice::default(),
            level_sum: 0.0,
            level_n: 0,
            test_signal: cfg!(debug_assertions) && std::env::var_os("FP_TEST_SIGNAL").is_some(),
            test_n: 0,
        }
    }
}

/// A test song: drums at 96 BPM over Am - F - C - G, a chord a bar.
fn test_sample(n: u64, sample_rate: f32) -> f32 {
    use std::f32::consts::TAU;
    let t = n as f32 / sample_rate;
    let beat = 60.0 / 96.0;
    let bar = (t / (4.0 * beat)) as usize % 4;
    let in_bar = t % (4.0 * beat);
    let in_beat = t % beat;
    let beat_no = (in_bar / beat) as usize;
    let chords: [[i32; 3]; 4] = [[57, 60, 64], [53, 57, 60], [48, 52, 55], [55, 59, 62]];
    let mut v = 0.0;
    for (i, &note) in chords[bar].iter().enumerate() {
        let f = 440.0 * ((note as f32 - 69.0) / 12.0).exp2();
        let env = (in_bar * 50.0).min(1.0) * (-in_bar * 0.6).exp();
        v += 0.05 * env * ((TAU * f * t).sin() + 0.4 * (TAU * 2.0 * f * t).sin() + 0.2 * (TAU * 3.0 * f * t).sin()) * if i == 0 { 1.3 } else { 1.0 };
    }
    let bass = 440.0 * ((chords[bar][0] as f32 - 81.0) / 12.0).exp2();
    v += 0.12 * (TAU * bass * t).sin() * (-in_beat * 2.0).exp();
    if beat_no % 2 == 0 {
        v += 0.45 * (TAU * (50.0 + 70.0 * (-in_beat * 30.0).exp()) * in_beat).sin() * (-in_beat * 10.0).exp();
    } else {
        let noise = ((n.wrapping_mul(2_654_435_761) >> 7) & 0xffff) as f32 / 32768.0 - 1.0;
        v += 0.2 * noise * (-in_beat * 16.0).exp();
    }
    v
}

impl Plugin for KeySense {
    const NAME: &'static str = "KeySense";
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
        AudioIOLayout {
            main_input_channels: NonZeroU32::new(1),
            main_output_channels: NonZeroU32::new(1),
            ..AudioIOLayout::const_default()
        },
    ];

    type Editor = nice_plug_egui::EguiEditor<editor::KeySenseEditor>;
    type SysExMessage = ();
    type BackgroundTask = ();

    fn params(&self) -> Arc<dyn Params> {
        self.params.clone()
    }

    fn editor(&mut self, _async_executor: AsyncExecutor<Self>) -> Option<Self::Editor> {
        editor::create(self.params.clone(), self.shared.clone(), craft_gui::window::remember(&self.editor_state, &self.params.window, factory::PLUGIN))
    }

    fn activate(&mut self, _layout: &AudioIOLayout, buffer_config: &BufferConfig, _context: &mut impl ActivateContext<Self>) -> bool {
        self.sample_rate = buffer_config.sample_rate;
        self.decimator = Decimator::new(self.sample_rate);
        self.shared.analysis_rate.store(self.decimator.rate(), Ordering::Relaxed);
        // A project's saved values aren't automation
        self.last_key = self.params.key.value().to_index();
        self.last_send = self.params.send.value();
        if !self.session_checked {
            self.session_checked = true;
            // A project that already has a Listen result shows it instead of listening again
            let has_result = self.params.session.read().map(|s| s.listen.is_some()).unwrap_or(false);
            self.shared.listening.store(!has_result, Ordering::Relaxed);
        }
        true
    }

    fn reset(&mut self) {
        self.decimator.reset();
        self.voice.on = false;
    }

    fn process(&mut self, buffer: &mut Buffer, _aux: &mut AuxiliaryBuffers, context: &mut impl ProcessContext<Self>) -> ProcessStatus {
        let num_samples = buffer.samples();
        let channels = buffer.channels();
        if num_samples == 0 || channels == 0 {
            return ProcessStatus::Normal;
        }
        let s = &self.shared;
        let r = Ordering::Relaxed;
        let playing = context.transport().playing || self.test_signal;
        s.playing.store(playing, r);

        // Automation: the key moving means Manual mode; Send rising sends
        let key = self.params.key.value().to_index();
        if key != self.last_key {
            self.last_key = key;
            s.key_touched.store(true, r);
        }
        let send = self.params.send.value();
        if send && !self.last_send {
            s.send_request.store(true, r);
        }
        self.last_send = send;

        let seq = s.audition_seq.load(r);
        if seq != self.audition_seq {
            self.audition_seq = seq;
            self.voice.start(s.audition_note.load(r));
        }

        let capture = s.capture.load(r) && playing && !self.params.bypass.value();
        let io = buffer.as_slice();
        for i in 0..num_samples {
            if self.test_signal {
                let x = test_sample(self.test_n, self.sample_rate);
                self.test_n += 1;
                for ch in io.iter_mut() {
                    ch[i] = x;
                }
            }
            if capture {
                let mono = io.iter().map(|ch| ch[i]).sum::<f32>() / channels as f32;
                self.level_sum += mono * mono;
                self.level_n += 1;
                if let Some(y) = self.decimator.push(mono) {
                    // A full ring (the worker stalled) drops audio rather than blocking
                    let _ = self.ring.push(y);
                }
            }
            if self.voice.on {
                let v = self.voice.next(self.sample_rate);
                for ch in io.iter_mut() {
                    ch[i] += v;
                }
            }
        }

        if self.editor_state.is_open() && self.level_n as f32 > self.sample_rate / 30.0 {
            s.level.store((self.level_sum / self.level_n as f32).sqrt(), r);
            self.level_sum = 0.0;
            self.level_n = 0;
            s.repaint.request_repaint();
        } else if !capture && self.level_n == 0 {
            s.level.store(0.0, r);
        }
        ProcessStatus::Normal
    }
}

impl ClapPlugin for KeySense {
    const CLAP_ID: &'static str = "com.aldebaranaudio.keysense";
    const CLAP_DESCRIPTION: Option<&'static str> = Some("Key, scale, tuning and tempo detection that sends the key to the suite's tuners");
    const CLAP_MANUAL_URL: Option<&'static str> = None;
    const CLAP_SUPPORT_URL: Option<&'static str> = None;
    const CLAP_FEATURES: &'static [ClapFeature] = &[ClapFeature::AudioEffect, ClapFeature::Analyzer, ClapFeature::Stereo, ClapFeature::Mono];
}

impl Vst3Plugin for KeySense {
    const VST3_CLASS_ID: [u8; 16] = *b"AldebrnKeySeB615";
    const VST3_SUBCATEGORIES: &'static [Vst3SubCategory] = &[Vst3SubCategory::Fx, Vst3SubCategory::Analyzer];
}

nice_export_clap!(KeySense);
nice_export_vst3!(KeySense);
