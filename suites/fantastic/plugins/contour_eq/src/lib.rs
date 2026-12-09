//! Contour EQ: a 24-band dynamic parametric equalizer.

mod character;
mod editor;
mod engine;
mod factory;
mod matching;
mod params;
mod saturation;
mod shared;
mod spectral;

use character::CharacterStage;
use craft_dsp::dsp::DelayLine;
use craft_dsp::filter::{design_band, BiquadState, Sos, MAX_SECTIONS};
use engine::{solo_design, BandEngine, BlockValues, Route, BLOCK};
use nice_plug::prelude::*;
use nice_plug_egui::EguiEditorState;
use params::{
    AnalyzerSettings, EqParams, PanMode, SpectralOrder, SpectralSource, NUM_BANDS,
};
use shared::{spectrum_streams, Shared, SpectrumProducers};
use spectral::{SpectralEngine, SpectralSettings, WeightBandSpec, LP_LATENCY};
use std::f64::consts::PI;
use std::sync::atomic::Ordering;
use std::sync::Arc;

/// Auto gain is estimated at these many log-spaced points between 20 Hz and 20 kHz.
const AUTO_GAIN_POINTS: usize = 32;

pub struct ContourEq {
    params: Arc<EqParams>,
    shared: Arc<Shared>,
    editor_state: Arc<EguiEditorState>,
    producers: SpectrumProducers,

    sample_rate: f64,
    stereo: bool,
    /// Heap allocated: hosts may construct plugins on threads with small stacks.
    bands: Box<[BandEngine]>,
    character: CharacterStage,

    /// Copy of the unprocessed input, used for bypass, solo, detection and the analyzer.
    dry: [Vec<f32>; 2],
    /// Dry signal delayed to match `reported_latency` (0 in Zero Latency, `LP_LATENCY` in Linear Phase).
    dry_delay: [DelayLine; 2],
    dry_aligned: [Vec<f32>; 2],
    /// Scratch buffer holding the trigger signal for `spectral`.
    spec_trigger: [Vec<f32>; 2],
    spectral: Box<SpectralEngine>,
    reported_latency: u32,

    solo_sos: Sos,
    solo_states: [[BiquadState; MAX_SECTIONS]; 2],
    solo_band: i32,

    auto_gain_dirty: bool,
    auto_gain_target: f64,
    auto_gain: f64,
    bypass_mix: f32,
    sc_listen_mix: f32,
    repaint_counter: usize,
    analyzer: AnalyzerSettings,
    matcher: matching::MatchProcessor,

    /// Debug builds only: replace the input with a synthetic mix when `FP_TEST_SIGNAL` is set,
    /// so the standalone's dummy backend can exercise the analyzer.
    test_signal: bool,
    test_n: u64,
}

impl Default for ContourEq {
    fn default() -> Self {
        let (producers, streams) = spectrum_streams();
        let params = Arc::new(EqParams::default());
        // New instances start from the user's "Default Setting" preset; a host restoring a
        // saved project overrides this afterwards
        craft_gui::presets::load_default_at_startup(params.as_ref(), factory::PLUGIN, factory::NOT_IN_PRESETS);
        if cfg!(debug_assertions) {
            debug_startup(params.as_ref());
        }
        Self {
            params,
            shared: Arc::new(Shared::new(streams)),
            editor_state: editor::default_state(),
            producers,
            sample_rate: 48_000.0,
            stereo: true,
            bands: (0..NUM_BANDS).map(|_| BandEngine::default()).collect(),
            character: CharacterStage::default(),
            dry: [Vec::new(), Vec::new()],
            dry_delay: [DelayLine::new(LP_LATENCY), DelayLine::new(LP_LATENCY)],
            dry_aligned: [Vec::new(), Vec::new()],
            spec_trigger: [Vec::new(), Vec::new()],
            spectral: Box::default(),
            reported_latency: 0,
            solo_sos: Sos::identity(),
            solo_states: [[BiquadState::default(); MAX_SECTIONS]; 2],
            solo_band: -1,
            auto_gain_dirty: true,
            auto_gain_target: 1.0,
            auto_gain: 1.0,
            bypass_mix: 0.0,
            sc_listen_mix: 0.0,
            repaint_counter: 0,
            analyzer: AnalyzerSettings::default(),
            matcher: Default::default(),
            test_signal: cfg!(debug_assertions) && std::env::var_os("FP_TEST_SIGNAL").is_some(),
            test_n: 0,
        }
    }
}

/// Debug builds only, for screenshots: a factory preset (`FP_PRESET`), parameters by ID
/// (`FP_PARAMS`, e.g. "gain_2=5;q_2=2") and the display range in dB (`FP_RANGE`: 3, 6, 12 or
/// 30) at startup. `FP_SELECT=<band number>` selects a band when the editor opens.
fn debug_startup(params: &EqParams) {
    use craft_gui::presets::Val;
    let map: std::collections::HashMap<String, ParamPtr> = params.param_map().into_iter().map(|(id, p, _)| (id, p)).collect();
    let set = |id: &str, norm: Option<f32>| {
        if let (Some(p), Some(n)) = (map.get(id), norm) {
            // SAFETY: nothing else uses the parameters while the plugin is being constructed
            unsafe { p._internal_set_normalized_value(n) };
        }
    };
    if let Ok(name) = std::env::var("FP_PRESET") {
        if let Some(f) = factory::FACTORY.iter().find(|f| f.name == name) {
            for (id, v) in f.values {
                let Some(p) = map.get(*id) else { continue };
                // SAFETY: as above
                let norm = unsafe {
                    match v {
                        Val::F(x) => Some(p.preview_normalized(*x)),
                        Val::B(b) => Some(*b as u8 as f32),
                        Val::E(e) => p.string_to_normalized_value(e),
                    }
                };
                set(id, norm);
            }
        }
    }
    if let Ok(list) = std::env::var("FP_PARAMS") {
        for (id, value) in list.split(';').filter_map(|kv| kv.split_once('=')) {
            let Some(p) = map.get(id.trim()) else { continue };
            // SAFETY: as above
            let norm = unsafe { value.trim().parse::<f32>().ok().map(|x| p.preview_normalized(x)).or_else(|| p.string_to_normalized_value(value.trim())) };
            set(id.trim(), norm);
        }
    }
    if let Some(range) = std::env::var("FP_RANGE").ok().and_then(|r| r.parse::<f32>().ok()) {
        params.display.write().unwrap_or_else(|e| e.into_inner()).range_db = range;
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

impl ContourEq {
    /// Estimates the make-up gain from the static EQ curve, weighting all octaves equally.
    fn update_auto_gain(&mut self) {
        let mut power = [1.0f64; AUTO_GAIN_POINTS];
        let mut sos = Sos::identity();
        for band in &self.bands {
            // An M/S Blend band is two single-channel bands (mid and side)
            for d in [band.static_design, band.static_side].into_iter().flatten() {
                if !d.shape.has_gain() {
                    continue;
                }
                design_band(&d, self.sample_rate, &mut sos);
                for (i, p) in power.iter_mut().enumerate() {
                    let t = i as f64 / (AUTO_GAIN_POINTS - 1) as f64;
                    let w = 2.0 * PI * 20.0 * 1000f64.powf(t) / self.sample_rate;
                    let mag2 = sos.response_at(w).norm_sqr();
                    // Single-channel bands only affect half of the signal
                    *p *= if band.route == Route::Both {
                        mag2
                    } else {
                        mag2.sqrt()
                    };
                }
            }
        }
        let mean = power.iter().sum::<f64>() / AUTO_GAIN_POINTS as f64;
        self.auto_gain_target = (1.0 / mean.sqrt()).clamp(0.01, 100.0);
    }
}

impl Plugin for ContourEq {
    const NAME: &'static str = "Contour EQ";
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

    const SAMPLE_ACCURATE_AUTOMATION: bool = false;

    type Editor = nice_plug_egui::EguiEditor<editor::EqEditor>;
    type SysExMessage = ();
    type BackgroundTask = ();

    fn params(&self) -> Arc<dyn Params> {
        self.params.clone()
    }

    fn editor(&mut self, _async_executor: AsyncExecutor<Self>) -> Option<Self::Editor> {
        editor::create(
            self.params.clone(),
            self.shared.clone(),
            craft_gui::window::remember(&self.editor_state, &self.params.window, factory::PLUGIN),
        )
    }

    fn activate(
        &mut self,
        audio_io_layout: &AudioIOLayout,
        buffer_config: &BufferConfig,
        context: &mut impl ActivateContext<Self>,
    ) -> bool {
        self.sample_rate = buffer_config.sample_rate as f64;
        let channels = audio_io_layout
            .main_output_channels
            .map(NonZeroU32::get)
            .unwrap_or(2);
        self.stereo = channels >= 2;
        self.shared
            .sample_rate
            .store(buffer_config.sample_rate, Ordering::Relaxed);
        self.shared.num_channels.store(channels, Ordering::Relaxed);

        let max = (buffer_config.max_buffer_size as usize).max(BLOCK);
        for d in &mut self.dry {
            d.resize(max, 0.0);
        }
        for d in &mut self.dry_aligned {
            d.resize(max, 0.0);
        }
        for s in &mut self.spec_trigger {
            s.resize(max, 0.0);
        }
        for band in &mut self.bands {
            band.deactivate();
        }
        self.spectral.prepare(self.sample_rate);
        self.spectral.set_initial_mode(self.params.spectral.mode.value());
        let lat = self.spectral.latency_samples();
        for d in &mut self.dry_delay {
            *d = DelayLine::new(LP_LATENCY);
            d.set_delay(lat as usize);
        }
        self.reported_latency = lat;
        self.shared.spectral_latency.store(lat, Ordering::Relaxed);
        context.set_latency_samples(lat);

        self.auto_gain_dirty = true;
        true
    }

    fn reset(&mut self) {
        for band in &mut self.bands {
            band.reset();
        }
        for s in &mut self.solo_states {
            s.iter_mut().for_each(BiquadState::reset);
        }
        self.character.reset();
        self.spectral.reset();
        for d in &mut self.dry_delay {
            d.reset();
        }
        self.bypass_mix = if self.params.bypass.value() { 1.0 } else { 0.0 };
        self.sc_listen_mix = if self.params.spectral.listen.value() { 1.0 } else { 0.0 };
    }

    fn process(
        &mut self,
        buffer: &mut Buffer,
        aux: &mut AuxiliaryBuffers,
        context: &mut impl ProcessContext<Self>,
    ) -> ProcessStatus {
        let cap = self.dry[0].len();
        if cap == 0 {
            return ProcessStatus::Normal;
        }
        let num_samples = buffer.samples().min(cap);
        let channels = buffer.channels().min(2);
        if num_samples == 0 || channels == 0 {
            return ProcessStatus::Normal;
        }
        let stereo = self.stereo && channels == 2;
        let params = self.params.clone();
        let sr = self.sample_rate;

        let io = buffer.as_slice();
        if self.test_signal {
            for i in 0..num_samples {
                let v = test_sample(&mut self.test_n, self.sample_rate as f32);
                for c in 0..channels {
                    io[c][i] = v[c];
                }
            }
        }
        for (c, dry) in self.dry.iter_mut().enumerate().take(channels) {
            dry[..num_samples].copy_from_slice(&io[c][..num_samples]);
        }
        if !stereo {
            let (a, b) = self.dry.split_at_mut(1);
            b[0][..num_samples].copy_from_slice(&a[0][..num_samples]);
        }

        let sidechain = aux
            .inputs
            .first()
            .map(|b| b.as_slice_immutable())
            .filter(|s| !s.is_empty() && s[0].len() >= num_samples);
        self.shared
            .spectral_sc_present
            .store(sidechain.is_some(), Ordering::Relaxed);

        let solo = self.shared.solo_band.load(Ordering::Relaxed);
        let character = params.character.value();
        let pan_mode = params.pan_mode.value();
        let phase = if params.phase_invert.value() { -1.0 } else { 1.0 };
        let auto_gain_on = params.auto_gain.value();
        let bypass_target = if params.bypass.value() { 1.0 } else { 0.0 };
        let sc_listen_target = if params.spectral.listen.value() { 1.0 } else { 0.0 };
        let bypass_step = 1.0 / (0.01 * sr as f32);
        let editor_open = self.editor_state.is_open();
        // Never block the audio thread on the GUI; keep the last known settings instead
        if let Ok(a) = params.analyzer.try_read() {
            self.analyzer = *a;
        }
        let analyzer = self.analyzer;

        let sp = &params.spectral;
        let spec_order = sp.order.value();
        let spec_source = sp.source.value();
        let weight_eq_on = sp.weight_eq_enabled.value();
        let mut weight_bands = [None; NUM_BANDS];
        for (dst, b) in weight_bands.iter_mut().zip(&sp.bands) {
            if !b.used.value() {
                continue;
            }
            let freq = b.freq.smoothed.next_step(num_samples as u32) as f64;
            let gain_db = b.gain.smoothed.next_step(num_samples as u32) as f64;
            let q = b.q.smoothed.next_step(num_samples as u32) as f64;
            if weight_eq_on && b.enabled.value() {
                *dst = Some(WeightBandSpec {
                    design: craft_dsp::filter::BandDesign {
                        shape: b.shape(),
                        freq,
                        gain_db,
                        q,
                        slope_db: b.slope.value().db(),
                    },
                    placement: b.placement.value(),
                });
            }
        }
        let spec_settings = SpectralSettings {
            enabled: sp.enabled.value(),
            mode: sp.mode.value(),
            stereo_mode: sp.stereo_mode.value(),
            depth: sp.depth.smoothed.next_step(num_samples as u32),
            sharpness: sp.sharpness.smoothed.next_step(num_samples as u32),
            threshold_db: sp.threshold.smoothed.next_step(num_samples as u32),
            attack_s: (sp.attack.value() as f64) * 0.001,
            release_s: (sp.release.value() as f64) * 0.001,
            low_cut: sp.low_cut.smoothed.next_step(num_samples as u32),
            high_cut: sp.high_cut.smoothed.next_step(num_samples as u32),
            balance: sp.balance.smoothed.next_step(num_samples as u32),
            stereo_link: sp.stereo_link.value(),
            delta: sp.delta.value(),
            weight_bands,
        };

        // Pre-EQ spectral stage (when selected).
        if spec_order == SpectralOrder::PreEq {
            match spec_source {
                SpectralSource::SideChain => {
                    if let Some(sc) = sidechain {
                        self.spec_trigger[0][..num_samples].copy_from_slice(&sc[0][..num_samples]);
                        let sc1 = if sc.len() > 1 && sc[1].len() >= num_samples {
                            &sc[1][..num_samples]
                        } else {
                            &sc[0][..num_samples]
                        };
                        self.spec_trigger[1][..num_samples].copy_from_slice(sc1);
                    } else {
                        self.spec_trigger[0][..num_samples].fill(0.0);
                        self.spec_trigger[1][..num_samples].fill(0.0);
                    }
                }
                SpectralSource::Internal => {
                    self.spec_trigger[0][..num_samples].copy_from_slice(&self.dry[0][..num_samples]);
                    self.spec_trigger[1][..num_samples].copy_from_slice(&self.dry[1][..num_samples]);
                }
            }
            {
                let (left, right) = io.split_at_mut(1);
                let ch0 = &mut left[0][..num_samples];
                let ch1 = if stereo { Some(&mut right[0][..num_samples]) } else { None };
                self.spectral.process(
                    ch0,
                    ch1,
                    &self.spec_trigger[0][..num_samples],
                    &self.spec_trigger[1][..num_samples],
                    &spec_settings,
                );
            }
            let lat = self.spectral.latency_samples();
            if lat != self.reported_latency {
                self.reported_latency = lat;
                self.shared.spectral_latency.store(lat, Ordering::Relaxed);
                for d in &mut self.dry_delay {
                    d.set_delay(lat as usize);
                    d.reset();
                }
                context.set_latency_samples(lat);
            }
            for c in 0..2 {
                if self.reported_latency == 0 {
                    self.dry_aligned[c][..num_samples].copy_from_slice(&self.dry[c][..num_samples]);
                } else {
                    for i in 0..num_samples {
                        self.dry_aligned[c][i] = self.dry_delay[c].process(self.dry[c][i]);
                    }
                }
            }
        }

        // 24-band EQ stage.
        let mut start = 0;
        while start < num_samples {
            let len = BLOCK.min(num_samples - start);
            let end = start + len;
            let gain_scale = params.gain_scale.smoothed.next_step(len as u32) as f64 / 100.0;
            let eq_det_dry = if spec_order == SpectralOrder::PreEq {
                &self.dry_aligned
            } else {
                &self.dry
            };

            // Per-band coefficient and dynamics update
            let mut any_ms = false;
            for (i, (band, p)) in self.bands.iter_mut().zip(&params.bands).enumerate() {
                let step = |f: &FloatParam| f.smoothed.next_step(len as u32) as f64;
                let v = BlockValues {
                    freq: step(&p.freq),
                    gain: step(&p.gain),
                    q: step(&p.q),
                    ms_blend: step(&p.ms_blend),
                    ms_freq: step(&p.ms_freq),
                    ms_gain: step(&p.ms_gain),
                    sat: step(&p.sat_amount),
                };
                // Last block's saturation level, for the node's drive ring
                self.shared.sat_db[i].store(band.sat_db, Ordering::Relaxed);
                let route = Route::resolve(p.placement.value(), stereo);
                if !p.used.value() || !p.enabled.value() || route == Route::Off {
                    if band.static_design.is_some() {
                        self.auto_gain_dirty = true;
                    }
                    band.deactivate();
                    self.shared.dyn_gain_db[i].store(0.0, Ordering::Relaxed);
                    continue;
                }

                let src: [&[f32]; 2] = match sidechain {
                    Some(sc) if p.sidechain.value() => {
                        let a = &sc[0][start..end];
                        let b = if sc.len() > 1 { &sc[1][start..end] } else { a };
                        [a, b]
                    }
                    _ => [&eq_det_dry[0][start..end], &eq_det_dry[1][start..end]],
                };
                band.detect(p, &v, src, stereo, sr);
                if band.update(p, &v, gain_scale, stereo, sr) {
                    self.auto_gain_dirty = true;
                }
                any_ms |= band.route.is_mid_side();

                self.shared.dyn_gain_db[i].store(band.dyn_offset_db as f32, Ordering::Relaxed);
                self.shared.detector_db[i].store(band.detector_db as f32, Ordering::Relaxed);

                if solo == i as i32 {
                    let d = solo_design(p, v.freq, v.q);
                    design_band(&d, sr, &mut self.solo_sos);
                }
            }
            if solo != self.solo_band {
                for s in &mut self.solo_states {
                    s.iter_mut().for_each(BiquadState::reset);
                }
                self.solo_band = solo;
            }

            if self.auto_gain_dirty && auto_gain_on {
                self.update_auto_gain();
                self.auto_gain_dirty = false;
            }

            // Filtering: L/R stage, then the M/S stage if any band needs it
            {
                let (left, right) = io.split_at_mut(1);
                let ch0 = &mut left[0][start..end];
                let mut ch1 = if stereo {
                    Some(&mut right[0][start..end])
                } else {
                    None
                };
                for (band, p) in self.bands.iter_mut().zip(&params.bands).filter(|(b, _)| !b.route.is_mid_side()) {
                    band.process(p, ch0, ch1.as_deref_mut());
                }
                if any_ms {
                    if let Some(ch1) = ch1.as_deref_mut() {
                        for (l, r) in ch0.iter_mut().zip(ch1.iter_mut()) {
                            let (m, s) = ((*l + *r) * 0.5, (*l - *r) * 0.5);
                            *l = m;
                            *r = s;
                        }
                        for (band, p) in self.bands.iter_mut().zip(&params.bands).filter(|(b, _)| b.route.is_mid_side()) {
                            band.process(p, ch0, Some(ch1));
                        }
                        for (m, s) in ch0.iter_mut().zip(ch1.iter_mut()) {
                            let (l, r) = (*m + *s, *m - *s);
                            *m = l;
                            *s = r;
                        }
                    }
                }
            }

            start = end;
        }

        // Post-EQ spectral stage (default).
        if spec_order == SpectralOrder::PostEq {
            match spec_source {
                SpectralSource::SideChain => {
                    if let Some(sc) = sidechain {
                        self.spec_trigger[0][..num_samples].copy_from_slice(&sc[0][..num_samples]);
                        let sc1 = if sc.len() > 1 && sc[1].len() >= num_samples {
                            &sc[1][..num_samples]
                        } else {
                            &sc[0][..num_samples]
                        };
                        self.spec_trigger[1][..num_samples].copy_from_slice(sc1);
                    } else {
                        self.spec_trigger[0][..num_samples].fill(0.0);
                        self.spec_trigger[1][..num_samples].fill(0.0);
                    }
                }
                SpectralSource::Internal => {
                    self.spec_trigger[0][..num_samples].copy_from_slice(&io[0][..num_samples]);
                    let ch1_src = if stereo { &io[1][..num_samples] } else { &io[0][..num_samples] };
                    self.spec_trigger[1][..num_samples].copy_from_slice(ch1_src);
                }
            }
            {
                let (left, right) = io.split_at_mut(1);
                let ch0 = &mut left[0][..num_samples];
                let ch1 = if stereo { Some(&mut right[0][..num_samples]) } else { None };
                self.spectral.process(
                    ch0,
                    ch1,
                    &self.spec_trigger[0][..num_samples],
                    &self.spec_trigger[1][..num_samples],
                    &spec_settings,
                );
            }
            let lat = self.spectral.latency_samples();
            if lat != self.reported_latency {
                self.reported_latency = lat;
                self.shared.spectral_latency.store(lat, Ordering::Relaxed);
                for d in &mut self.dry_delay {
                    d.set_delay(lat as usize);
                    d.reset();
                }
                context.set_latency_samples(lat);
            }
            for c in 0..2 {
                if self.reported_latency == 0 {
                    self.dry_aligned[c][..num_samples].copy_from_slice(&self.dry[c][..num_samples]);
                } else {
                    for i in 0..num_samples {
                        self.dry_aligned[c][i] = self.dry_delay[c].process(self.dry[c][i]);
                    }
                }
            }
        }

        // Output section
        let mut out_start = 0;
        while out_start < num_samples {
            let len = BLOCK.min(num_samples - out_start);
            let out_end = out_start + len;
            let target_auto = if auto_gain_on { self.auto_gain_target } else { 1.0 };
            let auto_coef = 1.0 - (-(len as f64) / (0.05 * sr)).exp();
            self.auto_gain += (target_auto - self.auto_gain) * auto_coef;
            let auto_gain = self.auto_gain as f32;
            let soloing = (0..NUM_BANDS as i32).contains(&solo)
                && self.bands[solo as usize].route != Route::Off;

            for i in out_start..out_end {
                let out_gain = util::db_to_gain(params.output_gain.smoothed.next());
                let pan = params.output_pan.smoothed.next();
                let (g0, g1) = ((1.0 - pan).min(1.0), (1.0 + pan).min(1.0));

                let mut x = [0.0f32; 2];
                self.sc_listen_mix += (sc_listen_target - self.sc_listen_mix).clamp(-bypass_step, bypass_step);
                for (c, x) in x.iter_mut().enumerate().take(channels) {
                    *x = if soloing {
                        self.solo_sos
                            .process(&mut self.solo_states[c], self.dry_aligned[c][i] as f64)
                            as f32
                    } else {
                        let proc_sig = self.character.process(character, c, io[c][i]);
                        if self.sc_listen_mix > 0.0 {
                            let trig = self.spec_trigger[c][i];
                            proc_sig * (1.0 - self.sc_listen_mix) + trig * self.sc_listen_mix
                        } else {
                            proc_sig
                        }
                    };
                    *x *= auto_gain * out_gain * phase;
                }

                if stereo {
                    match pan_mode {
                        PanMode::LeftRight => {
                            x[0] *= g0;
                            x[1] *= g1;
                        }
                        PanMode::MidSide => {
                            let m = (x[0] + x[1]) * 0.5 * g0;
                            let s = (x[0] - x[1]) * 0.5 * g1;
                            x = [m + s, m - s];
                        }
                    }
                }

                self.bypass_mix += (bypass_target - self.bypass_mix).clamp(-bypass_step, bypass_step);
                for c in 0..channels {
                    io[c][i] = x[c] * (1.0 - self.bypass_mix) + self.dry_aligned[c][i] * self.bypass_mix;
                }
            }
            out_start = out_end;
        }

        // Metering and analyzer feeds
        for c in 0..channels {
            let peak = io[c][..num_samples]
                .iter()
                .fold(0.0f32, |m, s| m.max(s.abs()));
            self.shared.meter_peak[c].fetch_max(peak, Ordering::Relaxed);
        }
        self.shared
            .auto_gain_db
            .store(util::gain_to_db(self.auto_gain as f32), Ordering::Relaxed);

        // EQ Match analysis (only runs while a match panel is open somewhere in the session)
        {
            let dry = &self.dry_aligned;
            let out: &[&mut [f32]] = io;
            let inv = 1.0 / channels as f32;
            let pre = (0..num_samples).map(|i| (dry[0][i] + dry[1][i]) * 0.5);
            let post = (0..num_samples)
                .map(|i| out.iter().take(channels).map(|ch| ch[i]).sum::<f32>() * inv);
            let sc = sidechain.map(|sc| {
                (0..num_samples).map(move |i| sc.iter().map(|ch| ch[i]).sum::<f32>() / sc.len() as f32)
            });
            self.matcher.process(
                &self.shared.matching,
                &self.shared.instance,
                pre,
                post,
                sc,
                sr as f32,
            );
        }

        if editor_open {
            for (dst, &src) in self
                .shared
                .spectral_gr_db
                .iter()
                .zip(&self.spectral.display_gr)
            {
                dst.store(src, Ordering::Relaxed);
            }
            self.shared
                .spectral_peak_gr_db
                .store(self.spectral.peak_gr_db, Ordering::Relaxed);

            let norm = 1.0 / channels as f32;
            for i in 0..num_samples {
                if analyzer.pre {
                    let pre = (self.dry_aligned[0][i] + if stereo { self.dry_aligned[1][i] } else { 0.0 }) * norm;
                    let _ = self.producers.pre.push(pre);
                }
                if analyzer.post {
                    let post = io.iter().take(channels).map(|ch| ch[i]).sum::<f32>() * norm;
                    let _ = self.producers.post.push(post);
                }
                if analyzer.sidechain {
                    if let Some(sc) = sidechain {
                        let v = sc.iter().map(|ch| ch[i]).sum::<f32>() / sc.len() as f32;
                        let _ = self.producers.sidechain.push(v);
                    }
                }
            }
            self.repaint_counter += num_samples;
            if self.repaint_counter as f64 > sr / 60.0 {
                self.repaint_counter = 0;
                self.shared.repaint.request_repaint();
            }
        }

        ProcessStatus::Normal
    }
}

impl ClapPlugin for ContourEq {
    const CLAP_ID: &'static str = "com.fantasticplugins.contour-eq";
    const CLAP_DESCRIPTION: Option<&'static str> = Some("24-band dynamic parametric equalizer");
    const CLAP_MANUAL_URL: Option<&'static str> = None;
    const CLAP_SUPPORT_URL: Option<&'static str> = None;
    const CLAP_FEATURES: &'static [ClapFeature] = &[
        ClapFeature::AudioEffect,
        ClapFeature::Equalizer,
        ClapFeature::Stereo,
        ClapFeature::Mono,
    ];
}

impl Vst3Plugin for ContourEq {
    const VST3_CLASS_ID: [u8; 16] = *b"FantasticContour";
    const VST3_SUBCATEGORIES: &'static [Vst3SubCategory] =
        &[Vst3SubCategory::Fx, Vst3SubCategory::Eq];
}

nice_export_clap!(ContourEq);
nice_export_vst3!(ContourEq);
