//! Terrace: a multiband compressor/expander with freely placed bands.

mod editor;
mod engine;
mod factory;
mod params;
mod shared;
mod split;

use engine::{BandTarget, Engine};
use nice_plug::prelude::*;
use nice_plug_egui::EguiEditorState;
use params::{DynMode, TerraceParams, NUM_BANDS};
use shared::{Shared, SpectrumProducers};
use split::BandEdges;
use std::sync::atomic::Ordering;
use std::sync::Arc;

const BLOCK: usize = 32;

pub struct Terrace {
    params: Arc<TerraceParams>,
    shared: Arc<Shared>,
    editor_state: Arc<EguiEditorState>,
    spectrum: SpectrumProducers,

    engine: Engine,
    sample_rate: f32,
    stereo: bool,
    latency: usize,
    bypass_mix: f32,
    repaint_counter: usize,

    /// Debug builds only: replace the input with a synthetic beat when `FP_TEST_SIGNAL` is set,
    /// so the standalone's dummy backend can exercise the meters and display.
    test_signal: bool,
    test_n: u64,
}

impl Default for Terrace {
    fn default() -> Self {
        let (spectrum, streams) = shared::spectrum_streams();
        let params = Arc::new(TerraceParams::default());
        craft_gui::presets::load_default_at_startup(params.as_ref(), factory::PLUGIN, factory::NOT_IN_PRESETS);
        Self {
            params,
            shared: Arc::new(Shared::new(streams)),
            editor_state: editor::default_state(),
            spectrum,
            engine: Engine::new(48_000.0, true),
            sample_rate: 48_000.0,
            stereo: true,
            latency: 0,
            bypass_mix: 0.0,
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

/// L/R balance gains for a pan position in -1..1.
fn balance(pan: f32) -> [f32; 2] {
    [(1.0 - pan).min(1.0), (1.0 + pan).min(1.0)]
}

impl Terrace {
    fn targets(&self) -> [BandTarget; NUM_BANDS] {
        let p = &self.params;
        let expert = p.expert.value();
        std::array::from_fn(|i| {
            let b = &p.bands[i];
            BandTarget {
                used: b.used.value(),
                bypass: b.bypass.value(),
                solo: b.solo.value(),
                mute: b.mute.value(),
                edges: BandEdges {
                    lo: b.freq_lo.value() as f64,
                    hi: b.freq_hi.value().max(b.freq_lo.value()) as f64,
                    slope_lo: b.slope_lo.value().db(),
                    slope_hi: b.slope_hi.value().db(),
                },
                threshold: b.threshold.smoothed.next_step(BLOCK as u32),
                range: b.range.value(),
                expand: b.mode.value() == DynMode::Expand,
                ratio: b.ratio.value(),
                knee: b.knee.value(),
                attack_pct: b.attack.value(),
                release_pct: b.release.value(),
                lookahead_ms: b.lookahead.value(),
                level_db: b.level.smoothed.next_step(BLOCK as u32),
                pan: b.pan.smoothed.next_step(BLOCK as u32),
                // Expert settings only apply in Expert mode; otherwise bands trigger on themselves
                sc_free: expert && b.sc_free.value(),
                sc_lo: b.sc_lo.value(),
                sc_hi: b.sc_hi.value(),
                sc_ext: expert && b.sc_ext.value(),
                audition: expert && b.audition.value(),
                link: if expert { b.link.value() / 100.0 } else { 1.0 },
                link_side: b.link_side.value(),
            }
        })
    }
}

impl Plugin for Terrace {
    const NAME: &'static str = "Terrace";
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

    type Editor = nice_plug_egui::EguiEditor<editor::TerraceEditor>;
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
        self.latency = self.engine.configure(
            self.params.oversampling.value().stages(),
            self.params.lookahead_on.value(),
        );
        context.set_latency_samples(self.latency as u32);
        self.shared.sample_rate.store(self.sample_rate, Ordering::Relaxed);
        self.shared.channels.store(channels, Ordering::Relaxed);
        self.shared.latency.store(self.latency as u32, Ordering::Relaxed);
        true
    }

    fn reset(&mut self) {
        self.engine.reset();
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

        let latency = self
            .engine
            .configure(params.oversampling.value().stages(), params.lookahead_on.value());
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
        let analyzer = if editor_open {
            params.analyzer.try_read().map(|a| *a).ok()
        } else {
            None
        };
        let bypass_target = if params.bypass.value() { 1.0 } else { 0.0 };
        let bypass_step = 1.0 / (0.01 * self.sample_rate);
        let io = buffer.as_slice();
        let s = &self.shared;

        let mut start = 0;
        while start < num_samples {
            let len = BLOCK.min(num_samples - start);
            let targets = self.targets();
            self.engine.set_targets(&targets, len);
            for i in start..start + len {
                let in_gain = util::db_to_gain(params.input_level.smoothed.next());
                let in_bal = balance(params.input_pan.smoothed.next());
                let out_gain = util::db_to_gain(params.output_level.smoothed.next());
                let out_bal = balance(params.output_pan.smoothed.next());
                let mix = params.mix.smoothed.next() / 100.0;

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
                let wet = self.engine.process(input, sc, mix);
                let dry = self.engine.bypass_signal(raw);
                self.bypass_mix += (bypass_target - self.bypass_mix).clamp(-bypass_step, bypass_step);
                for c in 0..channels {
                    let out = if channels > 1 { wet[c] * out_gain * out_bal[c] } else { wet[c] * out_gain };
                    io[c][i] = out * (1.0 - self.bypass_mix) + dry[c] * self.bypass_mix;
                    s.output_peak[c].fetch_max(io[c][i].abs(), Ordering::Relaxed);
                }

                if let Some(a) = &analyzer {
                    let mono = |v: [f32; 2]| if channels > 1 { 0.5 * (v[0] + v[1]) } else { v[0] };
                    if a.pre {
                        let _ = self.spectrum.pre.push(mono(input));
                    }
                    if a.post {
                        let _ = self.spectrum.post.push(mono([io[0][i], io[channels - 1][i]]));
                    }
                    if let (true, Some(sc)) = (a.sidechain, sc) {
                        let _ = self.spectrum.sidechain.push(mono(sc));
                    }
                }
            }
            start += len;
        }

        // Publish band meters
        let meters = self.engine.take_meters();
        for b in 0..NUM_BANDS {
            s.band_gain_db[b].store(meters.gain_db[b], Ordering::Relaxed);
            s.band_detector_db[b].store(meters.detector_db[b], Ordering::Relaxed);
        }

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

impl ClapPlugin for Terrace {
    const CLAP_ID: &'static str = "com.fantasticplugins.terrace";
    const CLAP_DESCRIPTION: Option<&'static str> =
        Some("Multiband compressor/expander with freely placed bands and Dynamic Phase processing");
    const CLAP_MANUAL_URL: Option<&'static str> = None;
    const CLAP_SUPPORT_URL: Option<&'static str> = None;
    const CLAP_FEATURES: &'static [ClapFeature] = &[
        ClapFeature::AudioEffect,
        ClapFeature::Compressor,
        ClapFeature::Expander,
        ClapFeature::Stereo,
        ClapFeature::Mono,
    ];
}

impl Vst3Plugin for Terrace {
    const VST3_CLASS_ID: [u8; 16] = *b"FantasticTerrace";
    const VST3_SUBCATEGORIES: &'static [Vst3SubCategory] =
        &[Vst3SubCategory::Fx, Vst3SubCategory::Dynamics];
}

nice_export_clap!(Terrace);
nice_export_vst3!(Terrace);
