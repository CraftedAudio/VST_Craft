//! S-Stack by Breakers Audio: vocal alignment. One instance goes on every vocal track; together
//! they form a session in which each take can be a reference (REF, up to four) or a sync track
//! that follows one. Sync tracks are lined up with their reference in time and pitch (doubles,
//! harmonies, backing vocals, dialogue replacement), with tightness controls per session, track
//! and region, ignored and bypassed stretches, sync markers, transpose and formant.
//!
//! The audio thread only does two things: while the host plays, it captures the track's input
//! into the session (on the host's timeline), and it plays the track's aligned take where one
//! exists (elsewhere the input passes through). Everything else happens on the engine thread
//! ([`engine`]) and in the editor.

mod capture;
#[cfg(debug_assertions)]
mod demo;
mod editor;
mod engine;
mod model;
mod params;
mod presets;
mod session;
mod settings;

use capture::Rendered;
use craft_gui::suite::PluginId;
use nice_plug::prelude::*;
use nice_plug_egui::EguiEditorState;
use params::SStackParams;
use session::{AudioEnds, Packet, Registry, Slot, PACKET};
use std::sync::atomic::Ordering;
use std::sync::Arc;

/// The product line this plugin belongs to (its badge is printed in the window).
pub const SERIES: breakers_kit::Series = breakers_kit::series::SESSION;

pub const PLUGIN: PluginId = PluginId::new(&breakers_kit::SUITE, "S-Stack");

pub struct SStack {
    params: Arc<SStackParams>,
    reg: Arc<Registry>,
    slot: Arc<Slot>,
    ends: AudioEnds,
    editor_state: Arc<EguiEditorState>,
    sample_rate: f32,
    offline: bool,
    /// The render being played, and the version it was picked up at.
    current: Option<Arc<Rendered>>,
    version: u64,
    /// The packet being filled for the engine.
    packet: Packet,
    /// Smoothed output gain, and the crossfade between the input (0) and the render (1).
    gain: f32,
    mix: f32,
}

impl Default for SStack {
    fn default() -> Self {
        let params = Arc::new(SStackParams::default());
        let reg = session::registry();
        let instance = model::new_id();
        let (slot, ends) = reg.join(params.track.clone(), params.globals.clone(), instance);
        // Debug builds only: fill the session with a demo (for the standalone and screenshots)
        #[cfg(debug_assertions)]
        if std::env::var_os("FP_DEMO").is_some() {
            demo::fill(&reg, &slot);
        }
        Self {
            params,
            reg,
            slot,
            ends,
            editor_state: editor::default_state(),
            sample_rate: 48_000.0,
            offline: false,
            current: None,
            version: 0,
            packet: Packet { pos: 0, len: 0, data: [0.0; PACKET] },
            gain: 1.0,
            mix: 0.0,
        }
    }
}

impl Drop for SStack {
    fn drop(&mut self) {
        self.reg.leave(&self.slot);
    }
}

impl SStack {
    /// Sends the packet being filled to the engine. Off-line (bouncing, freezing) the audio thread
    /// may wait for room; in real time a full queue drops the packet.
    fn flush(&mut self) {
        if self.packet.len == 0 {
            return;
        }
        let mut tries = 0;
        while self.ends.feed.push(self.packet).is_err() {
            if !self.offline || tries > 5000 {
                break;
            }
            self.reg.wake();
            std::thread::sleep(std::time::Duration::from_millis(1));
            tries += 1;
        }
        self.packet.len = 0;
    }

    /// Takes the newest render if there is one. The old one goes back to the engine to be freed.
    fn pick_up_render(&mut self) {
        let v = self.slot.render_version.load(Ordering::Acquire);
        if v == self.version {
            return;
        }
        let Ok(guard) = self.slot.rendered.try_lock() else { return };
        let new = guard.clone();
        drop(guard);
        self.version = v;
        if let Some(old) = std::mem::replace(&mut self.current, new) {
            if let Err(rtrb::PushError::Full(old)) = self.ends.trash.push(old) {
                // Nowhere to put it: keep it until there is (never free on this thread)
                std::mem::forget(old);
            }
        }
    }
}

impl Plugin for SStack {
    const NAME: &'static str = "S-Stack";
    const VENDOR: &'static str = breakers_kit::SUITE.vendor;
    const URL: &'static str = breakers_kit::SUITE.url;
    const EMAIL: &'static str = breakers_kit::SUITE.email;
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

    type Editor = nice_plug_egui::EguiEditor<editor::SStackEditor>;
    type SysExMessage = ();
    type BackgroundTask = ();

    fn params(&self) -> Arc<dyn Params> {
        self.params.clone()
    }

    fn editor(&mut self, _async_executor: AsyncExecutor<Self>) -> Option<Self::Editor> {
        editor::create(self.reg.clone(), self.slot.clone(), craft_gui::window::remember(&self.editor_state, &self.params.window, PLUGIN))
    }

    fn activate(&mut self, _layout: &AudioIOLayout, buffer_config: &BufferConfig, _context: &mut impl ActivateContext<Self>) -> bool {
        self.sample_rate = buffer_config.sample_rate;
        self.offline = buffer_config.process_mode == ProcessMode::Offline;
        self.reg.sample_rate.store(self.sample_rate, Ordering::Relaxed);
        true
    }

    fn reset(&mut self) {
        self.packet.len = 0;
        self.mix = 0.0;
        self.gain = self.slot.control.gain.load(Ordering::Relaxed);
    }

    fn process(&mut self, buffer: &mut Buffer, _aux: &mut AuxiliaryBuffers, context: &mut impl ProcessContext<Self>) -> ProcessStatus {
        let num_samples = buffer.samples();
        let channels = buffer.channels();
        if num_samples == 0 || channels == 0 {
            return ProcessStatus::Normal;
        }
        let transport = context.transport();
        let playing = transport.playing;
        let pos = transport.pos_samples().unwrap_or(0);
        self.reg.playing.store(playing, Ordering::Relaxed);
        self.reg.position.store(pos, Ordering::Relaxed);
        self.pick_up_render();

        let c = &self.slot.control;
        let capture = c.capture.load(Ordering::Relaxed) && playing && pos >= 0;
        let render = c.render.load(Ordering::Relaxed) && playing && pos >= 0 && !self.params.bypass.value();
        let gain_target = if self.params.bypass.value() { 1.0 } else { c.gain.load(Ordering::Relaxed) };
        let stereo = c.stereo.load(Ordering::Relaxed);
        let step = 1.0 / (0.005 * self.sample_rate);
        if !capture {
            self.flush();
        }
        let io = buffer.as_slice();
        for i in 0..num_samples {
            let t = pos + i as i64;
            if capture {
                let mono = if channels == 1 {
                    io[0][i]
                } else {
                    match stereo {
                        1 => io[0][i],
                        2 => io[1][i],
                        _ => 0.5 * (io[0][i] + io[1][i]),
                    }
                };
                // A jump in the timeline starts a new packet
                if self.packet.len > 0 && self.packet.pos + self.packet.len as u64 != t as u64 {
                    self.flush();
                }
                if self.packet.len == 0 {
                    self.packet.pos = t as u64;
                }
                self.packet.data[self.packet.len as usize] = mono;
                self.packet.len += 1;
                if self.packet.len as usize == PACKET {
                    self.flush();
                }
            }
            let aligned = if render { self.current.as_ref().and_then(|r| r.sample(t as usize)) } else { None };
            let target = aligned.is_some() as u8 as f32;
            self.mix += (target - self.mix).clamp(-step, step);
            self.gain += (gain_target - self.gain).clamp(-step, step);
            let a = aligned.unwrap_or(0.0);
            for ch in io.iter_mut() {
                ch[i] = (ch[i] * (1.0 - self.mix) + a * self.mix) * self.gain;
            }
        }
        if capture && self.offline {
            self.flush();
        }
        ProcessStatus::Normal
    }
}

impl ClapPlugin for SStack {
    const CLAP_ID: &'static str = "com.breakersaudio.s-stack";
    const CLAP_DESCRIPTION: Option<&'static str> = Some("Vocal alignment: lines up doubles, harmonies and backing vocals with a reference take in time and pitch");
    const CLAP_MANUAL_URL: Option<&'static str> = None;
    const CLAP_SUPPORT_URL: Option<&'static str> = None;
    const CLAP_FEATURES: &'static [ClapFeature] = &[ClapFeature::AudioEffect, ClapFeature::PitchShifter, ClapFeature::Utility, ClapFeature::Stereo, ClapFeature::Mono];
}

impl Vst3Plugin for SStack {
    const VST3_CLASS_ID: [u8; 16] = *b"BreakersSStack01";
    const VST3_SUBCATEGORIES: &'static [Vst3SubCategory] = &[Vst3SubCategory::Fx, Vst3SubCategory::PitchShift, Vst3SubCategory::Tools];
}

nice_export_clap!(SStack);
nice_export_vst3!(SStack);
