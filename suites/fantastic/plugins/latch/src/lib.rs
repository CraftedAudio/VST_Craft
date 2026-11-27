//! Latch: a gate/expander with program-dependent styles, upward expansion and ducking.

mod editor;
pub mod engine;
mod factory;
mod params;
mod shared;

use engine::{Engine, Settings};
use nice_plug::prelude::*;
use nice_plug_egui::EguiEditorState;
use params::{ChannelMode, LatchParams, Style, LEVEL_OFF, SC_FILTER_MAX, SC_FILTER_MIN};
use shared::{LevelFrame, Shared};
use std::sync::atomic::Ordering;
use std::sync::Arc;

const BLOCK: usize = 32;
/// Level display columns per second.
const HISTORY_RATE: f32 = 150.0;

pub struct Latch {
    params: Arc<LatchParams>,
    shared: Arc<Shared>,
    editor_state: Arc<EguiEditorState>,
    levels: rtrb::Producer<LevelFrame>,

    engine: Engine,
    sample_rate: f32,
    stereo: bool,
    latency: usize,
    notes: i32,
    bypass_mix: f32,
    history_count: usize,
    history: LevelFrame,
    repaint_counter: usize,

    /// Debug builds only: replace the input with drum hits over noise when `FP_TEST_SIGNAL` is
    /// set, so the standalone's dummy backend can exercise the displays.
    test_signal: bool,
    test_n: u64,
}

impl Default for Latch {
    fn default() -> Self {
        let (levels, consumer) = shared::level_stream();
        let params = Arc::new(LatchParams::default());
        craft_gui::presets::load_default_at_startup(params.as_ref(), factory::PLUGIN, factory::NOT_IN_PRESETS);
        Self {
            params,
            shared: Arc::new(Shared::new(consumer)),
            editor_state: editor::default_state(),
            levels,
            engine: Engine::new(48_000.0, true),
            sample_rate: 48_000.0,
            stereo: true,
            latency: 0,
            notes: 0,
            bypass_mix: 0.0,
            history_count: 0,
            history: LevelFrame::EMPTY,
            repaint_counter: 0,
            test_signal: cfg!(debug_assertions) && std::env::var_os("FP_TEST_SIGNAL").is_some(),
            test_n: 0,
        }
    }
}

/// Drum hits twice a second over a constant noise floor (like bleed and hiss).
fn test_sample(n: &mut u64, sample_rate: f32) -> [f32; 2] {
    let t = (*n as f64 / sample_rate as f64) as f32;
    *n += 1;
    let phase = (t * 2.0).fract();
    let hit = 0.6 * (-phase * 18.0).exp() * (std::f32::consts::TAU * 90.0 * t * (1.0 + (-phase * 30.0).exp())).sin();
    let noise = 0.003 * (((*n as f32 * 12.9898).sin() * 43758.547).rem_euclid(1.0) * 2.0 - 1.0);
    let v = hit + noise;
    [v, v]
}

fn balance(pan: f32) -> [f32; 2] {
    [(1.0 - pan).min(1.0), (1.0 + pan).min(1.0)]
}

impl Latch {
    fn settings(&self) -> Settings {
        let p = &self.params;
        let style = p.style.value();
        let upward = style == Style::Upward;
        let level = |v: f32| (v > LEVEL_OFF + 0.05).then_some(v);
        let hp = p.sc_hp.value();
        let lp = p.sc_lp.value();
        Settings {
            style,
            threshold: if upward { p.up_threshold.smoothed.next_step(BLOCK as u32) } else { p.threshold.smoothed.next_step(BLOCK as u32) },
            ratio: if upward { p.up_ratio.value() } else { p.ratio.value() },
            range: p.range.smoothed.next_step(BLOCK as u32),
            attack_ms: p.attack.value(),
            release_ms: p.release.value(),
            hold_ms: p.hold.value(),
            knee: p.knee.value(),
            lookahead_ms: p.lookahead.value(),
            expert: p.expert.value(),
            external: p.sc_ext.value(),
            audition: p.sc_audition.value(),
            hp: (hp > SC_FILTER_MIN * 1.01).then_some(hp),
            lp: (lp < SC_FILTER_MAX * 0.99).then_some(lp),
            sc_gain_db: [p.sc_gain_l.value(), p.sc_gain_r.value()],
            sc_mix: [p.sc_mix_l.value(), p.sc_mix_r.value()],
            wet_db: level(p.wet.smoothed.next_step(BLOCK as u32)),
            wet_pan: p.wet_pan.value(),
            dry_db: level(p.dry.smoothed.next_step(BLOCK as u32)),
            dry_pan: p.dry_pan.value(),
            mid_side: p.channel_mode.value() == ChannelMode::MidSide,
            midi_on: p.midi.value() && self.notes > 0,
        }
    }
}

impl Plugin for Latch {
    const NAME: &'static str = "Latch";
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

    const MIDI_INPUT: MidiConfig = MidiConfig::Basic;

    type Editor = nice_plug_egui::EguiEditor<editor::LatchEditor>;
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
        let channels = audio_io_layout.main_output_channels.map(NonZeroU32::get).unwrap_or(2);
        self.stereo = channels >= 2;
        self.engine = Engine::new(self.sample_rate, self.stereo);
        self.latency = self.engine.configure(self.params.oversampling.value().stages(), self.params.lookahead_on.value());
        context.set_latency_samples(self.latency as u32);
        self.shared.sample_rate.store(self.sample_rate, Ordering::Relaxed);
        self.shared.channels.store(channels, Ordering::Relaxed);
        self.shared.latency.store(self.latency as u32, Ordering::Relaxed);
        true
    }

    fn reset(&mut self) {
        self.engine.reset();
        self.notes = 0;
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
        let latency = self.engine.configure(params.oversampling.value().stages(), params.lookahead_on.value());
        if latency != self.latency {
            self.latency = latency;
            context.set_latency_samples(latency as u32);
            self.shared.latency.store(latency as u32, Ordering::Relaxed);
        }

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
        let io = buffer.as_slice();

        let mut start = 0;
        while start < num_samples {
            let len = BLOCK.min(num_samples - start);
            // MIDI notes in this block (block accurate is plenty for triggering)
            while let Some(event) = next_event {
                if event.timing() as usize >= start + len {
                    break;
                }
                match event {
                    NoteEvent::NoteOn { .. } => self.notes += 1,
                    NoteEvent::NoteOff { .. } => self.notes = (self.notes - 1).max(0),
                    _ => {}
                }
                next_event = context.next_event();
            }
            let settings = self.settings();
            self.engine.set(&settings);
            for i in start..start + len {
                let in_gain = util::db_to_gain(params.input_level.smoothed.next());
                let in_bal = balance(params.input_pan.smoothed.next());
                let out_gain = util::db_to_gain(params.output_level.smoothed.next());
                let out_bal = balance(params.output_pan.smoothed.next());

                let mut raw = [io[0][i], if channels > 1 { io[1][i] } else { io[0][i] }];
                if self.test_signal {
                    raw = test_sample(&mut self.test_n, self.sample_rate);
                }
                let input = if channels > 1 {
                    [raw[0] * in_gain * in_bal[0], raw[1] * in_gain * in_bal[1]]
                } else {
                    [raw[0] * in_gain; 2]
                };
                let sc = sidechain.map(|sc| [sc[0][i], sc[sc.len().min(2) - 1][i]]);
                let wet = self.engine.process(input, sc);
                let dry = self.engine.bypass_signal(raw);
                self.bypass_mix += (bypass_target - self.bypass_mix).clamp(-bypass_step, bypass_step);
                let mut out_peak = 0.0f32;
                for c in 0..channels {
                    let out = if channels > 1 { wet[c] * out_gain * out_bal[c] } else { wet[c] * out_gain };
                    io[c][i] = out * (1.0 - self.bypass_mix) + dry[c] * self.bypass_mix;
                    out_peak = out_peak.max(io[c][i].abs());
                }
                let in_peak = input[0].abs().max(input[channels - 1].abs());
                let s = &self.shared;
                s.input_peak.fetch_max(in_peak, Ordering::Relaxed);
                s.output_peak.fetch_max(out_peak, Ordering::Relaxed);
                if editor_open {
                    let h = &mut self.history;
                    h.input_db = h.input_db.max(util::gain_to_db(in_peak));
                    h.output_db = h.output_db.max(util::gain_to_db(out_peak));
                    self.history_count += 1;
                    if self.history_count >= history_hop {
                        let _ = self.levels.push(*h);
                        *h = LevelFrame::EMPTY;
                        self.history_count = 0;
                    }
                }
            }
            start += len;
        }

        let m = self.engine.take_meters();
        let s = &self.shared;
        if m.gain_db.abs() > s.gain_db.load(Ordering::Relaxed).abs() {
            s.gain_db.store(m.gain_db, Ordering::Relaxed);
        }
        s.detector_db.fetch_max(m.detector_db, Ordering::Relaxed);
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

impl ClapPlugin for Latch {
    const CLAP_ID: &'static str = "com.fantasticplugins.latch";
    const CLAP_DESCRIPTION: Option<&'static str> =
        Some("Gate/expander with program-dependent styles, upward expansion, ducking and expert side chain");
    const CLAP_MANUAL_URL: Option<&'static str> = None;
    const CLAP_SUPPORT_URL: Option<&'static str> = None;
    const CLAP_FEATURES: &'static [ClapFeature] = &[
        ClapFeature::AudioEffect,
        ClapFeature::Gate,
        ClapFeature::Expander,
        ClapFeature::Stereo,
        ClapFeature::Mono,
    ];
}

impl Vst3Plugin for Latch {
    const VST3_CLASS_ID: [u8; 16] = *b"FantasticLatch01";
    const VST3_SUBCATEGORIES: &'static [Vst3SubCategory] = &[Vst3SubCategory::Fx, Vst3SubCategory::Dynamics];
}

nice_export_clap!(Latch);
nice_export_vst3!(Latch);
