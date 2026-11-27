//! Taper: a compressor with multiple styles, analog character and side chain EQ.

mod character;
mod dynamics;
mod editor;
mod engine;
mod factory;
mod params;
mod shared;
mod sidechain;

use dynamics::{model, Coefs, Settings};
use engine::{BlockSettings, Engine, SampleGains};
use craft_dsp::loudness::{lufs, MomentaryLoudness};
use nice_plug::prelude::*;
use nice_plug_egui::EguiEditorState;
use params::{TaperParams, TriggerInput, DRY_OFF, MAX_LOOKAHEAD_MS};
use shared::{LevelFrame, Producers, Shared};
use std::sync::atomic::Ordering;
use std::sync::Arc;

const BLOCK: usize = 32;
/// Level display columns per second.
const HISTORY_RATE: f32 = 200.0;

pub struct Taper {
    params: Arc<TaperParams>,
    shared: Arc<Shared>,
    editor_state: Arc<EguiEditorState>,
    producers: Producers,

    engine: Engine,
    sample_rate: f32,
    stereo: bool,
    latency: usize,
    loudness_in: [MomentaryLoudness; 2],
    loudness_out: [MomentaryLoudness; 2],
    midi_notes: i32,
    bypass_mix: f32,

    history_count: usize,
    history_frame: LevelFrame,
    repaint_counter: usize,

    /// Debug builds only: replace the input with a synthetic beat when `FP_TEST_SIGNAL` is set,
    /// so the standalone's dummy backend can exercise the meters and display.
    test_signal: bool,
    test_n: u64,
}

impl Default for Taper {
    fn default() -> Self {
        let (producers, streams) = shared::streams();
        let params = Arc::new(TaperParams::default());
        // New instances start from the user's "Default Setting" preset; a host restoring a
        // saved project overrides this afterwards
        craft_gui::presets::load_default_at_startup(params.as_ref(), factory::PLUGIN, factory::NOT_IN_PRESETS);
        Self {
            params,
            shared: Arc::new(Shared::new(streams)),
            editor_state: editor::default_state(),
            producers,
            engine: Engine::new(48_000.0, true),
            sample_rate: 48_000.0,
            stereo: true,
            latency: 0,
            loudness_in: [MomentaryLoudness::new(48_000.0), MomentaryLoudness::new(48_000.0)],
            loudness_out: [MomentaryLoudness::new(48_000.0), MomentaryLoudness::new(48_000.0)],
            midi_notes: 0,
            bypass_mix: 0.0,
            history_count: 0,
            history_frame: LevelFrame {
                input_db: -150.0,
                output_db: -150.0,
                gain_db: 0.0,
            },
            repaint_counter: 0,
            test_signal: cfg!(debug_assertions) && std::env::var_os("FP_TEST_SIGNAL").is_some(),
            test_n: 0,
        }
    }
}

fn test_sample(n: &mut u64, sample_rate: f32) -> [f32; 2] {
    let t = (*n as f64 / sample_rate as f64) as f32;
    *n += 1;
    let tau = std::f32::consts::TAU;
    let beat = (t * 2.0).fract();
    let kick = (-beat * 14.0).exp() * (tau * 55.0 * t).sin();
    let hat = (-((t * 4.0 + 0.5).fract()) * 40.0).exp() * ((t * 12345.0).sin() * 43758.5).rem_euclid(1.0).mul_add(2.0, -1.0);
    let pad = 0.12 * ((tau * 330.0 * t).sin() + 0.6 * (tau * 1200.0 * t).sin());
    let v = 0.5 * kick + 0.15 * hat + pad;
    [v, 0.9 * v + 0.05 * (tau * 440.0 * t).sin()]
}

impl Taper {
    fn latency_config(&self) -> (usize, usize) {
        let ms = self.params.max_lookahead.value().ms().min(MAX_LOOKAHEAD_MS);
        (
            (ms / 1000.0 * self.sample_rate).round() as usize,
            self.params.oversampling.value().stages(),
        )
    }

    fn block_settings(&self, tempo: Option<f64>, len: u32) -> BlockSettings {
        let p = &self.params;
        let model = model(p.style.value());
        let dynamics = Settings {
            // len == 0 reads the current value without advancing the smoother
            threshold: if len == 0 {
                p.threshold.smoothed.previous_value()
            } else {
                p.threshold.smoothed.next_step(len)
            },
            ratio: p.ratio.value(),
            knee: p.knee.value(),
            range: p.range.value(),
            attack_ms: p.attack.value(),
            release_ms: p.release.value(),
            hold_ms: p.hold.value(),
            auto_release: p.auto_release.value(),
        };
        let tempo = tempo.unwrap_or(120.0);
        BlockSettings {
            coefs: Coefs::new(&model, &dynamics, self.sample_rate),
            model,
            dynamics,
            auto_threshold: p.auto_threshold.value(),
            link: p.stereo_link.value(),
            link_mode: p.link_mode.value(),
            trigger: p.sc_input.value(),
            character: p.character.value(),
            drive_db: p.drive.value() * 0.24,
            routing: p.routing.value(),
            auto_gain: p.auto_gain.value(),
            audition_trigger: p.audition_trigger.value(),
            audition_sidechain: p.sc_audition.value(),
            sync_period_beats: p.sync_rate.value().beats() * p.sync_offset.value() as f64 / 100.0,
            sync_length: p.sync_length.value() as f64 / 100.0,
            beats_per_sample: tempo / 60.0 / self.sample_rate as f64,
            lookahead_samples: (p.lookahead.value() / 1000.0 * self.sample_rate).round() as usize,
        }
    }
}

impl Plugin for Taper {
    const NAME: &'static str = "Taper";
    const VENDOR: &'static str = fantastic_kit::SUITE.vendor;
    const URL: &'static str = fantastic_kit::SUITE.url;
    const EMAIL: &'static str = fantastic_kit::SUITE.email;
    const VERSION: &'static str = env!("CARGO_PKG_VERSION");

    const AUDIO_IO_LAYOUTS: &'static [AudioIOLayout] = &[
        AudioIOLayout {
            main_input_channels: NonZeroU32::new(2),
            main_output_channels: NonZeroU32::new(2),
            aux_input_ports: &[new_nonzero_u32(2)],
            names: PortNames {
                aux_inputs: &["Side Chain"],
                ..PortNames::const_default()
            },
            ..AudioIOLayout::const_default()
        },
        AudioIOLayout {
            main_input_channels: NonZeroU32::new(1),
            main_output_channels: NonZeroU32::new(1),
            aux_input_ports: &[new_nonzero_u32(1)],
            names: PortNames {
                aux_inputs: &["Side Chain"],
                ..PortNames::const_default()
            },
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
            ..AudioIOLayout::const_default()
        },
    ];

    // MIDI notes can trigger compression
    const MIDI_INPUT: MidiConfig = MidiConfig::Basic;

    type Editor = nice_plug_egui::EguiEditor<editor::TaperEditor>;
    type SysExMessage = ();
    type BackgroundTask = ();

    fn params(&self) -> Arc<dyn Params> {
        self.params.clone()
    }

    fn editor(&mut self, _async_executor: AsyncExecutor<Self>) -> Option<Self::Editor> {
        editor::create(self.params.clone(), self.shared.clone(), craft_gui::window::remember(&self.editor_state, &self.params.window, factory::PLUGIN))
    }

    fn activate(
        &mut self,
        audio_io_layout: &AudioIOLayout,
        buffer_config: &BufferConfig,
        context: &mut impl ActivateContext<Self>,
    ) -> bool {
        self.sample_rate = buffer_config.sample_rate;
        let channels = audio_io_layout
            .main_output_channels
            .map(NonZeroU32::get)
            .unwrap_or(2);
        self.stereo = channels >= 2;
        self.engine = Engine::new(self.sample_rate, self.stereo);
        let (la, os) = self.latency_config();
        self.latency = self.engine.configure_latency(la, os);
        context.set_latency_samples(self.latency as u32);

        let sr = self.sample_rate as f64;
        self.loudness_in = [MomentaryLoudness::new(sr), MomentaryLoudness::new(sr)];
        self.loudness_out = [MomentaryLoudness::new(sr), MomentaryLoudness::new(sr)];
        self.shared.sample_rate.store(self.sample_rate, Ordering::Relaxed);
        self.shared.channels.store(channels, Ordering::Relaxed);
        self.shared.latency.store(self.latency as u32, Ordering::Relaxed);
        true
    }

    fn reset(&mut self) {
        self.engine.reset();
        self.loudness_in.iter_mut().for_each(MomentaryLoudness::reset);
        self.loudness_out.iter_mut().for_each(MomentaryLoudness::reset);
        self.midi_notes = 0;
        self.bypass_mix = if self.params.bypass.value() { 1.0 } else { 0.0 };
    }

    fn process(
        &mut self,
        buffer: &mut Buffer,
        aux: &mut AuxiliaryBuffers,
        context: &mut impl ProcessContext<Self>,
    ) -> ProcessStatus {
        let num_samples = buffer.samples();
        let channels = buffer.channels().min(2);
        if num_samples == 0 || channels == 0 {
            return ProcessStatus::Normal;
        }
        let params = self.params.clone();

        // Latency-affecting settings
        let (la, os) = self.latency_config();
        let latency = self.engine.configure_latency(la, os);
        if latency != self.latency {
            self.latency = latency;
            context.set_latency_samples(latency as u32);
            self.shared.latency.store(latency as u32, Ordering::Relaxed);
        }

        self.engine
            .sidechain_eq()
            .update(&params.sc_bands, self.sample_rate as f64);
        let tempo = context.transport().tempo;
        self.engine.pulse().sync(context.transport());

        let sidechain = aux
            .inputs
            .first()
            .map(|b| b.as_slice_immutable())
            .filter(|s| !s.is_empty() && s[0].len() >= num_samples);
        let editor_open = self.editor_state.is_open();
        let bypass_target = if params.bypass.value() { 1.0 } else { 0.0 };
        let bypass_step = 1.0 / (0.01 * self.sample_rate);
        let history_hop = (self.sample_rate / HISTORY_RATE) as usize;
        let mut next_event = context.next_event();
        let mut peak_gain = 0.0f32;
        let mut detector_db = -150.0f32;
        let io = buffer.as_slice();

        let mut start = 0;
        while start < num_samples {
            let len = BLOCK.min(num_samples - start);
            let b = self.block_settings(tempo, len as u32);
            self.engine.begin_block(&b);

            for i in start..start + len {
                // MIDI note triggering, sample accurate
                while let Some(event) = next_event {
                    if event.timing() as usize > i {
                        break;
                    }
                    match event {
                        NoteEvent::NoteOn { .. } => self.midi_notes += 1,
                        NoteEvent::NoteOff { .. } => self.midi_notes = (self.midi_notes - 1).max(0),
                        _ => {}
                    }
                    next_event = context.next_event();
                }

                let dry_gain = params.dry_gain.smoothed.next();
                let g = SampleGains {
                    input: util::db_to_gain(params.input_gain.smoothed.next()),
                    input_pan: params.input_pan.smoothed.next(),
                    sidechain: util::db_to_gain(params.sc_level.smoothed.next()),
                    wet_db: params.wet_gain.smoothed.next(),
                    wet_pan: params.wet_pan.smoothed.next(),
                    dry: if dry_gain <= DRY_OFF + 0.01 {
                        0.0
                    } else {
                        util::db_to_gain(dry_gain)
                    },
                    mix: params.mix.smoothed.next() / 100.0,
                    output: util::db_to_gain(params.output_gain.smoothed.next()),
                    output_pan: params.output_pan.smoothed.next(),
                };

                let mut input = [io[0][i], if channels > 1 { io[1][i] } else { io[0][i] }];
                if self.test_signal {
                    input = test_sample(&mut self.test_n, self.sample_rate);
                }
                let aux_frame = sidechain.map(|sc| [sc[0][i], sc[sc.len().min(2) - 1][i]]);
                let (out, meters) =
                    self.engine
                        .process(input, aux_frame, self.midi_notes > 0, &b, &g);
                let dry = self.engine.bypass_signal(input);

                self.bypass_mix += (bypass_target - self.bypass_mix).clamp(-bypass_step, bypass_step);
                for c in 0..channels {
                    io[c][i] = out[c] * (1.0 - self.bypass_mix) + dry[c] * self.bypass_mix;
                }

                // Metering
                for c in 0..channels {
                    self.loudness_in[c].push(meters.input[c]);
                    self.loudness_out[c].push(io[c][i]);
                }
                let in_peak = meters.input[0].abs().max(meters.input[1].abs());
                let out_peak = io[0][i].abs().max(io[channels - 1][i].abs());
                for c in 0..channels {
                    self.shared.input_peak[c].fetch_max(meters.input[c].abs(), Ordering::Relaxed);
                    self.shared.output_peak[c].fetch_max(io[c][i].abs(), Ordering::Relaxed);
                }
                if meters.gain_db.abs() > peak_gain.abs() {
                    peak_gain = meters.gain_db;
                }
                detector_db = detector_db.max(meters.detector_db);

                if editor_open {
                    let h = &mut self.history_frame;
                    h.input_db = h.input_db.max(util::gain_to_db(in_peak));
                    h.output_db = h.output_db.max(util::gain_to_db(out_peak));
                    if meters.gain_db.abs() > h.gain_db.abs() {
                        h.gain_db = meters.gain_db;
                    }
                    self.history_count += 1;
                    if self.history_count >= history_hop {
                        let _ = self.producers.levels.push(*h);
                        *h = LevelFrame {
                            input_db: -150.0,
                            output_db: -150.0,
                            gain_db: 0.0,
                        };
                        self.history_count = 0;
                    }
                    if b.trigger != TriggerInput::HostSync && b.trigger != TriggerInput::Midi {
                        let _ = self.producers.sidechain.push(meters.sidechain);
                    }
                }
            }
            start += len;
        }

        // Publish meter values
        let s = &self.shared;
        let prev = s.gain_change.load(Ordering::Relaxed);
        if peak_gain.abs() > prev.abs() {
            s.gain_change.store(peak_gain, Ordering::Relaxed);
        }
        s.detector_db.store(detector_db, Ordering::Relaxed);
        s.auto_threshold_shift
            .store(self.engine.auto_threshold_shift(), Ordering::Relaxed);
        for c in 0..channels {
            s.input_loudness[c].store(lufs(self.loudness_in[c].mean_square()), Ordering::Relaxed);
            s.output_loudness[c].store(lufs(self.loudness_out[c].mean_square()), Ordering::Relaxed);
        }
        let b = self.block_settings(tempo, 0);
        s.auto_gain_db.store(Engine::auto_gain(&b), Ordering::Relaxed);

        if editor_open {
            self.repaint_counter += num_samples;
            if self.repaint_counter as f32 > self.sample_rate / 60.0 {
                self.repaint_counter = 0;
                s.repaint.request_repaint();
            }
        }

        ProcessStatus::Normal
    }
}

impl ClapPlugin for Taper {
    const CLAP_ID: &'static str = "com.fantasticplugins.taper";
    const CLAP_DESCRIPTION: Option<&'static str> =
        Some("Compressor with multiple styles, analog character and side chain EQ");
    const CLAP_MANUAL_URL: Option<&'static str> = None;
    const CLAP_SUPPORT_URL: Option<&'static str> = None;
    const CLAP_FEATURES: &'static [ClapFeature] = &[
        ClapFeature::AudioEffect,
        ClapFeature::Compressor,
        ClapFeature::Stereo,
        ClapFeature::Mono,
    ];
}

impl Vst3Plugin for Taper {
    const VST3_CLASS_ID: [u8; 16] = *b"FantasticTaper01";
    const VST3_SUBCATEGORIES: &'static [Vst3SubCategory] =
        &[Vst3SubCategory::Fx, Vst3SubCategory::Dynamics];
}

nice_export_clap!(Taper);
nice_export_vst3!(Taper);
