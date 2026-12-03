//! G-DrumTrigger by Breakers Audio: drum replacement and reinforcement.
//!
//! Put one instance on each drum track. Each finds the hits in its track (Detail, Sensitivity,
//! ReTrigger and detection filters) and plays up to eight sample slots for them, with velocity
//! layers, round robins and articulations from any folder of WAV files, hand-picked one-shots or
//! the built-in synthesized drums. All instances in the host form a session: any window edits
//! any channel, and a channel can name other channels as bleed sources, so Leakage Suppression
//! ignores hits that are only bleed from the rest of the kit (the side-chain input works as a
//! bleed source too). A transient-driven gate shapes the original track, MIDI can trigger the
//! slots, the hits can be sent out as MIDI notes, and MIDI Capture turns a pass of the track
//! into a MIDI file to drag onto a host track. Collect Samples copies the samples in use into a
//! folder of the user's choice (the project's) and points the session at the copies.

mod collect;
mod dragout;
mod editor;
mod engine;
pub mod kits;
mod library;
mod midifile;
mod model;
mod params;
mod prehit;
mod presets;
mod session;

use craft_gui::suite::PluginId;
use engine::{Block, Engine, NoteIn};
use nice_plug::midi::{Channel, Key, VoiceID};
use nice_plug::prelude::*;
use nice_plug_egui::EguiEditorState;
use params::GDrumTriggerParams;
use session::{Member, Registry};
use std::sync::Arc;

/// The product line this plugin belongs to (its badge is printed in the window).
pub const SERIES: breakers_kit::Series = breakers_kit::series::GUILD;

pub const PLUGIN: PluginId = PluginId::new(&breakers_kit::SUITE, "G-DrumTrigger");

const MAX_NOTES: usize = 256;

pub struct GDrumTrigger {
    params: Arc<GDrumTriggerParams>,
    reg: Arc<Registry>,
    member: Arc<Member>,
    engine: Engine,
    editor_state: Arc<EguiEditorState>,
    input: Vec<f32>,
    mix: Vec<f32>,
    output: Vec<f32>,
    notes: Vec<NoteIn>,
    reported_latency: u32,
    /// Debug builds only: replace the input with a snare pattern (with kick bleed) when
    /// `FP_TEST_SIGNAL` is set, for the standalone's dummy backend.
    test_signal: bool,
    test_n: u64,
}

/// A snare track at 100 BPM: backbeats, two ghost notes per bar and kick bleed on the downbeats.
fn test_sample(n: u64, sr: f32) -> f32 {
    use std::f32::consts::TAU;
    let beat = 0.6;
    let t = n as f32 / sr;
    let bar = t % (4.0 * beat);
    let mut y = 0.0;
    let mut hit = |at: f32, amp: f32, f: f32, decay: f32, noise: f32| {
        if bar >= at {
            let dt = bar - at;
            let env = (-dt / decay).exp();
            let nz = ((n.wrapping_mul(2_654_435_761) >> 7) & 0xFFFF) as f32 / 32768.0 - 1.0;
            y += amp * env * ((TAU * f * dt).sin() * (1.0 - noise) + nz * noise);
        }
    };
    hit(beat, 0.7, 210.0, 0.09, 0.5);
    hit(3.0 * beat, 0.75, 210.0, 0.09, 0.5);
    hit(1.75 * beat, 0.05, 210.0, 0.05, 0.5);
    hit(3.5 * beat, 0.04, 210.0, 0.05, 0.5);
    hit(0.0, 0.12, 60.0, 0.15, 0.0);
    hit(2.0 * beat, 0.12, 60.0, 0.15, 0.0);
    y
}

/// Debug builds only: `FP_DEMO` starts with a filled-in channel (for screenshots).
fn demo_channel(c: &mut model::Channel) {
    use model::Source;
    c.name = "Snare".into();
    c.slots[0].source = Source::Builtin { id: "snare-fat".into() };
    c.slots[1].source = Source::Builtin { id: "clap".into() };
    c.slots[1].volume_db = -10.0;
    c.slots[2].source = Source::Builtin { id: "rimshot".into() };
    c.slots[2].range_lo = 110.0;
    c.slots[0].range_hi = 109.0;
    c.detail = 0.03;
    c.sensitivity = 88.0;
    c.low_cut_hz = 120.0;
    c.suppression = 35.0;
    c.gate = true;
    c.midi_out_note = 38;
    c.prehit.layers[0].source = Source::Builtin { id: "pre-reverse-snare".into() };
    c.prehit.layers[0].stretch = true;
    c.prehit.layers[0].length_ms = 320.0;
    c.prehit.layers[0].fade_in = 20.0;
    c.prehit.layers[1].source = Source::Builtin { id: "clap".into() };
    c.prehit.layers[1].reverse = true;
    c.prehit.layers[1].pitch = -5.0;
    c.prehit.layers[1].volume_db = -6.0;
}

impl Default for GDrumTrigger {
    fn default() -> Self {
        let params = Arc::new(GDrumTriggerParams::default());
        if cfg!(debug_assertions) && std::env::var_os("FP_DEMO").is_some() {
            demo_channel(&mut params.channel.write().unwrap_or_else(|e| e.into_inner()));
        }
        let reg = session::registry();
        let (member, ends) = reg.join(params.channel.clone());
        let _ = member.host_params.set(params.clone());
        let engine = Engine::new(member.clone(), ends);
        Self {
            params,
            reg,
            member,
            engine,
            editor_state: editor::default_state(),
            input: vec![1.0; 1024],
            mix: vec![1.0; 1024],
            output: vec![1.0; 1024],
            notes: Vec::with_capacity(MAX_NOTES),
            reported_latency: u32::MAX,
            test_signal: cfg!(debug_assertions) && std::env::var_os("FP_TEST_SIGNAL").is_some(),
            test_n: 0,
        }
    }
}

impl Drop for GDrumTrigger {
    fn drop(&mut self) {
        self.reg.leave(&self.member);
    }
}

impl Plugin for GDrumTrigger {
    const NAME: &'static str = "G-DrumTrigger";
    const VENDOR: &'static str = breakers_kit::SUITE.vendor;
    const URL: &'static str = breakers_kit::SUITE.url;
    const EMAIL: &'static str = breakers_kit::SUITE.email;
    const VERSION: &'static str = env!("CARGO_PKG_VERSION");

    const AUDIO_IO_LAYOUTS: &'static [AudioIOLayout] = &[
        AudioIOLayout {
            main_input_channels: NonZeroU32::new(2),
            main_output_channels: NonZeroU32::new(2),
            aux_input_ports: &[new_nonzero_u32(2)],
            names: PortNames { aux_inputs: &["Bleed Side Chain"], ..PortNames::const_default() },
            ..AudioIOLayout::const_default()
        },
        AudioIOLayout {
            main_input_channels: NonZeroU32::new(1),
            main_output_channels: NonZeroU32::new(2),
            aux_input_ports: &[new_nonzero_u32(1)],
            names: PortNames { aux_inputs: &["Bleed Side Chain"], ..PortNames::const_default() },
            ..AudioIOLayout::const_default()
        },
        AudioIOLayout {
            main_input_channels: NonZeroU32::new(1),
            main_output_channels: NonZeroU32::new(1),
            aux_input_ports: &[new_nonzero_u32(1)],
            names: PortNames { aux_inputs: &["Bleed Side Chain"], ..PortNames::const_default() },
            ..AudioIOLayout::const_default()
        },
    ];

    const MIDI_INPUT: MidiConfig = MidiConfig::Basic;
    const MIDI_OUTPUT: MidiConfig = MidiConfig::Basic;
    const SAMPLE_ACCURATE_AUTOMATION: bool = false;

    type Editor = nice_plug_egui::EguiEditor<editor::GDrumTriggerEditor>;
    type SysExMessage = ();
    type BackgroundTask = ();

    fn params(&self) -> Arc<dyn Params> {
        self.params.clone()
    }

    fn editor(&mut self, _async_executor: AsyncExecutor<Self>) -> Option<Self::Editor> {
        editor::create(self.params.clone(), self.reg.clone(), self.member.clone(), craft_gui::window::remember(&self.editor_state, &self.params.window, PLUGIN))
    }

    fn activate(&mut self, _layout: &AudioIOLayout, buffer_config: &BufferConfig, context: &mut impl ActivateContext<Self>) -> bool {
        // The saved state is in place now
        self.reg.restored(&self.member);
        self.reg.set_sample_rate(buffer_config.sample_rate);
        let max = buffer_config.max_buffer_size as usize;
        self.input = vec![1.0; max.max(64)];
        self.mix = vec![1.0; max.max(64)];
        self.output = vec![1.0; max.max(64)];
        self.member.sample_rate.store(buffer_config.sample_rate, std::sync::atomic::Ordering::Relaxed);
        self.engine.activate(buffer_config.sample_rate, max);
        self.reported_latency = self.engine.latency();
        context.set_latency_samples(self.reported_latency);
        true
    }

    fn reset(&mut self) {
        self.engine.reset();
    }

    fn process(&mut self, buffer: &mut Buffer, aux: &mut AuxiliaryBuffers, context: &mut impl ProcessContext<Self>) -> ProcessStatus {
        let len = buffer.samples();
        if len == 0 || buffer.channels() == 0 {
            return ProcessStatus::Normal;
        }
        let len = len.min(self.input.len());
        let p = &self.params;
        p.input.smoothed.next_block(&mut self.input[..len], len);
        p.mix.smoothed.next_block(&mut self.mix[..len], len);
        p.output.smoothed.next_block(&mut self.output[..len], len);
        for i in 0..len {
            self.input[i] = util::db_to_gain(self.input[i]);
            self.mix[i] *= 0.01;
            self.output[i] = util::db_to_gain(self.output[i]);
        }
        self.notes.clear();
        while let Some(event) = context.next_event() {
            if let NoteEvent::NoteOn { timing, channel, key: Key::Number(note), velocity, .. } = event {
                if velocity > 0.0 && self.notes.len() < MAX_NOTES {
                    let ch = match channel {
                        Channel::Number(c) => c + 1,
                        _ => 1,
                    };
                    self.notes.push(NoteIn { timing, channel: ch, note, velocity });
                }
            }
        }
        if self.test_signal {
            let sr = self.member.sample_rate.load(std::sync::atomic::Ordering::Relaxed);
            for ch in buffer.as_slice().iter_mut() {
                for (i, x) in ch.iter_mut().enumerate() {
                    *x = test_sample(self.test_n + i as u64, sr);
                }
            }
            self.test_n += len as u64;
        }
        let t = context.transport();
        let block = Block { playing: t.playing, pos: t.pos_samples(), beats: t.pos_beats(), tempo: t.tempo, bypass: p.bypass.value() };
        let aux_in = aux.inputs.first_mut().map(|b| b.as_slice_immutable());
        let sides: [&[f32]; 2];
        let side_ref: &[&[f32]] = match aux_in {
            Some(s) if !s.is_empty() => {
                let a = &s[0][..len.min(s[0].len())];
                let b = if s.len() > 1 { &s[1][..len.min(s[1].len())] } else { a };
                sides = [a, b];
                if s.len() > 1 { &sides } else { &sides[..1] }
            }
            _ => &[],
        };
        let mut out_notes: [(u32, bool, u8, u8, f32); 32] = [(0, false, 0, 0, 0.0); 32];
        let mut n_out = 0;
        {
            let io = buffer.as_slice();
            let (input, mix, output) = (&self.input[..len], &self.mix[..len], &self.output[..len]);
            self.engine.process(io, side_ref, input, mix, output, block, &self.notes, |n| {
                if n_out < out_notes.len() {
                    out_notes[n_out] = (n.timing, n.on, n.channel, n.note, n.velocity);
                    n_out += 1;
                }
            });
        }
        for (timing, on, ch, note, vel) in out_notes.iter().take(n_out).copied() {
            let event = if on {
                NoteEvent::NoteOn { timing, voice_id: VoiceID::Wildcard, channel: Channel::Number(ch), key: Key::Number(note), velocity: vel }
            } else {
                NoteEvent::NoteOff { timing, voice_id: VoiceID::Wildcard, channel: Channel::Number(ch), key: Key::Number(note), velocity: 0.0 }
            };
            let _ = context.try_send_event(event);
        }
        let latency = self.engine.latency();
        if latency != self.reported_latency {
            self.reported_latency = latency;
            context.set_latency_samples(latency);
        }
        ProcessStatus::Normal
    }
}

impl ClapPlugin for GDrumTrigger {
    const CLAP_ID: &'static str = "com.breakersaudio.g-drumtrigger";
    const CLAP_DESCRIPTION: Option<&'static str> = Some("Drum trigger: replaces or reinforces drum hits with samples, with bleed suppression across tracks, a transient gate and MIDI capture");
    const CLAP_MANUAL_URL: Option<&'static str> = None;
    const CLAP_SUPPORT_URL: Option<&'static str> = None;
    const CLAP_FEATURES: &'static [ClapFeature] = &[ClapFeature::AudioEffect, ClapFeature::Drum, ClapFeature::Sampler, ClapFeature::Stereo, ClapFeature::Mono];
}

impl Vst3Plugin for GDrumTrigger {
    const VST3_CLASS_ID: [u8; 16] = *b"BreakersGDrumTrg";
    const VST3_SUBCATEGORIES: &'static [Vst3SubCategory] = &[Vst3SubCategory::Fx, Vst3SubCategory::Drum, Vst3SubCategory::Sampler];
}

nice_export_clap!(GDrumTrigger);
nice_export_vst3!(GDrumTrigger);
