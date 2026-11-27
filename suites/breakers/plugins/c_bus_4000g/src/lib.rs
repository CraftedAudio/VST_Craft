//! C-Bus 4000G by Breakers Audio: the master bus compressor of a large-format console
//! (G series), with an external side chain and the autofade.

mod editor;
mod factory;
mod params;

use atomic_float::AtomicF32;
use breakers_dsp::analog::{Color, Hum, Mains};
use breakers_dsp::buscomp::{BusComp, BusSettings};
use nice_plug::prelude::*;
use nice_plug_egui::{EguiEditorState, RepaintNotifier};
use params::{CBus4000GParams, Fade};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

/// The product line this plugin belongs to (its badge is printed on the faceplate).
pub const SERIES: breakers_kit::Series = breakers_kit::series::CLASSICS;

/// State shared between the audio thread and the editor.
pub struct Shared {
    /// Largest gain reduction (dB) since the editor last read it.
    pub gain_reduction: AtomicF32,
    /// The autofade's current gain (0..1).
    pub fade_gain: AtomicF32,
    /// The host connected the side chain input.
    pub sc_connected: AtomicBool,
    pub repaint: RepaintNotifier,
}

/// The autofade: a linear ramp of the output gain over the rate.
#[derive(Debug, Clone, Copy)]
struct Autofade {
    gain: f32,
}

impl Autofade {
    /// Advances one sample.
    #[inline]
    fn next(&mut self, state: Fade, rate_s: f32, sr: f32) -> f32 {
        let step = 1.0 / (rate_s.max(0.1) * sr);
        match state {
            Fade::Out => self.gain = (self.gain - step).max(0.0),
            Fade::In => self.gain = (self.gain + step).min(1.0),
            // Skipping the fade still ramps over 20 ms so it doesn't click
            Fade::Off => self.gain = (self.gain + 1.0 / (0.02 * sr)).min(1.0),
        }
        self.gain
    }
}

pub struct CBus4000G {
    params: Arc<CBus4000GParams>,
    shared: Arc<Shared>,
    editor_state: Arc<EguiEditorState>,
    comp: BusComp,
    color: [Color; 2],
    hum: Hum,
    fade: Autofade,
    sample_rate: f32,
    bypass_mix: f32,
    repaint_counter: usize,
    /// Debug builds only: replace the input with a drum and synth loop when `FP_TEST_SIGNAL`
    /// is set, so the standalone's dummy backend can exercise the meter.
    test_signal: bool,
    test_n: u64,
}

impl Default for CBus4000G {
    fn default() -> Self {
        let params = Arc::new(CBus4000GParams::default());
        craft_gui::presets::load_default_at_startup(params.as_ref(), factory::PLUGIN, factory::NOT_IN_PRESETS);
        Self {
            params,
            shared: Arc::new(Shared {
                gain_reduction: AtomicF32::new(0.0),
                fade_gain: AtomicF32::new(1.0),
                sc_connected: AtomicBool::new(false),
                repaint: RepaintNotifier::new(),
            }),
            editor_state: editor::default_state(),
            comp: BusComp::new(48_000.0),
            color: Default::default(),
            hum: Hum::new(48_000.0, 0x4000),
            fade: Autofade { gain: 1.0 },
            sample_rate: 48_000.0,
            bypass_mix: 0.0,
            repaint_counter: 0,
            test_signal: cfg!(debug_assertions) && std::env::var_os("FP_TEST_SIGNAL").is_some(),
            test_n: 0,
        }
    }
}

/// A mix: kick, snare and a sustained chord, peaking around -6 dBFS.
fn test_sample(n: &mut u64, sample_rate: f32) -> [f32; 2] {
    let t = *n as f32 / sample_rate;
    *n += 1;
    let beat = (t * 2.0).fract();
    let kick = 0.35 * (-beat * 14.0).exp() * (std::f32::consts::TAU * 55.0 * t).sin();
    let noise = ((*n as f32 * 12.9898).sin() * 43758.547).rem_euclid(1.0) * 2.0 - 1.0;
    let snare = 0.2 * (-((t * 2.0 + 0.5).fract()) * 18.0).exp() * noise;
    let chord = 0.08 * ((std::f32::consts::TAU * 220.0 * t).sin() + (std::f32::consts::TAU * 277.2 * t).sin() + (std::f32::consts::TAU * 329.6 * t).sin());
    [kick + snare + chord, kick + 0.8 * snare + chord]
}

impl Plugin for CBus4000G {
    const NAME: &'static str = "C-Bus 4000G";
    const VENDOR: &'static str = breakers_kit::SUITE.vendor;
    const URL: &'static str = breakers_kit::SUITE.url;
    const EMAIL: &'static str = breakers_kit::SUITE.email;
    const VERSION: &'static str = env!("CARGO_PKG_VERSION");

    const AUDIO_IO_LAYOUTS: &'static [AudioIOLayout] = &[
        AudioIOLayout {
            main_input_channels: NonZeroU32::new(2),
            main_output_channels: NonZeroU32::new(2),
            aux_input_ports: &[new_nonzero_u32(2)],
            names: PortNames { aux_inputs: &["Side Chain"], ..PortNames::const_default() },
            ..AudioIOLayout::const_default()
        },
        AudioIOLayout {
            main_input_channels: NonZeroU32::new(1),
            main_output_channels: NonZeroU32::new(1),
            aux_input_ports: &[new_nonzero_u32(1)],
            names: PortNames { aux_inputs: &["Side Chain"], ..PortNames::const_default() },
            ..AudioIOLayout::const_default()
        },
    ];

    type Editor = nice_plug_egui::EguiEditor<editor::CBus4000GEditor>;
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
        self.comp = BusComp::new(self.sample_rate);
        self.hum = Hum::new(self.sample_rate, 0x4000);
        true
    }

    fn reset(&mut self) {
        self.comp.reset();
        self.color.iter_mut().for_each(Color::reset);
        self.bypass_mix = if self.params.bypass.value() { 1.0 } else { 0.0 };
        self.fade.gain = if self.params.fade.value() == Fade::Out { 0.0 } else { 1.0 };
    }

    fn process(&mut self, buffer: &mut Buffer, aux: &mut AuxiliaryBuffers, _context: &mut impl ProcessContext<Self>) -> ProcessStatus {
        let num_samples = buffer.samples();
        let channels = buffer.channels().min(2);
        if num_samples == 0 || channels == 0 {
            return ProcessStatus::Normal;
        }
        let p = self.params.clone();
        let sidechain = aux.inputs.first().map(|b| b.as_slice_immutable()).filter(|s| !s.is_empty() && s[0].len() >= num_samples);
        self.shared.sc_connected.store(sidechain.is_some(), Ordering::Relaxed);
        let external = if p.external_sc.value() { sidechain } else { None };
        let analog = p.analog.value();
        let fade_state = p.fade.value();
        let fade_rate = p.fade_rate.value();
        let bypass_target = if p.bypass.value() { 1.0 } else { 0.0 };
        let bypass_step = 1.0 / (0.01 * self.sample_rate);
        let base = BusSettings {
            ratio: p.ratio.value().value(),
            attack_ms: p.attack.value().ms(),
            release_s: p.release.value().seconds(),
            ..BusSettings::default()
        };
        let mut max_gr = 0.0f32;
        let io = buffer.as_slice();
        for i in 0..num_samples {
            self.comp.settings = BusSettings { threshold: p.threshold.smoothed.next(), makeup: p.makeup.smoothed.next(), ..base };
            let mut x = [io[0][i], io[channels - 1][i]];
            if self.test_signal {
                x = test_sample(&mut self.test_n, self.sample_rate);
            }
            // One detector for both channels: the input, or the external side chain
            let peak = match external {
                Some(sc) => sc[0][i].abs().max(sc[sc.len().min(2) - 1][i].abs()),
                None => x[0].abs().max(x[channels - 1].abs()),
            };
            let gr = self.comp.process(peak);
            max_gr = max_gr.max(gr);
            let gain = breakers_dsp::db_to_gain(self.comp.settings.makeup - gr);
            let noise = if analog { self.hum.next(Mains::Off, -140.0, -96.0) } else { 0.0 };
            let fade = self.fade.next(fade_state, fade_rate, self.sample_rate);
            self.bypass_mix += (bypass_target - self.bypass_mix).clamp(-bypass_step, bypass_step);
            for c in 0..channels {
                let mut y = x[c] * gain;
                if analog {
                    // The VCA and the output stage: a trace of transistor saturation and noise
                    y = self.color[c].process(y, 0.01, 0.9) + noise;
                }
                // The autofade works on the output, compressed or bypassed
                io[c][i] = (y * (1.0 - self.bypass_mix) + x[c] * self.bypass_mix) * fade;
            }
        }

        if self.editor_state.is_open() {
            let s = &self.shared;
            s.gain_reduction.fetch_max(if p.bypass.value() { 0.0 } else { max_gr }, Ordering::Relaxed);
            s.fade_gain.store(self.fade.gain, Ordering::Relaxed);
            self.repaint_counter += num_samples;
            if self.repaint_counter as f32 > self.sample_rate / 60.0 {
                self.repaint_counter = 0;
                s.repaint.request_repaint();
            }
        }
        ProcessStatus::Normal
    }
}

impl ClapPlugin for CBus4000G {
    const CLAP_ID: &'static str = "com.breakersaudio.c-bus-4000g";
    const CLAP_DESCRIPTION: Option<&'static str> = Some("Console master bus compressor with external side chain and autofade");
    const CLAP_MANUAL_URL: Option<&'static str> = None;
    const CLAP_SUPPORT_URL: Option<&'static str> = None;
    const CLAP_FEATURES: &'static [ClapFeature] = &[ClapFeature::AudioEffect, ClapFeature::Compressor, ClapFeature::Stereo, ClapFeature::Mono];
}

impl Vst3Plugin for CBus4000G {
    const VST3_CLASS_ID: [u8; 16] = *b"BreakersCBus8E7F";
    const VST3_SUBCATEGORIES: &'static [Vst3SubCategory] = &[Vst3SubCategory::Fx, Vst3SubCategory::Dynamics];
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn autofade_goes_out_in_and_skips() {
        let sr = 1000.0;
        let mut f = Autofade { gain: 1.0 };
        // Half way through a 2 s fade out
        for _ in 0..1000 {
            f.next(Fade::Out, 2.0, sr);
        }
        assert!((f.gain - 0.5).abs() < 0.01, "{}", f.gain);
        for _ in 0..1000 {
            f.next(Fade::Out, 2.0, sr);
        }
        assert!(f.gain < 1e-6);
        // Back in, linearly
        for _ in 0..500 {
            f.next(Fade::In, 2.0, sr);
        }
        assert!((f.gain - 0.25).abs() < 0.01, "{}", f.gain);
        // Skip: straight back to unity (in 20 ms)
        for _ in 0..25 {
            f.next(Fade::Off, 2.0, sr);
        }
        assert!((f.gain - 1.0).abs() < 1e-6);
    }
}

nice_export_clap!(CBus4000G);
nice_export_vst3!(CBus4000G);
