//! Windows over the main view: Reference, Codec, Dither, Options, Meter options and module
//! presets.

use super::{Ctx, Overlay};
use crate::params::{DitherAmountParam, ModuleKind};
use crate::reference::{self, LoopSegment, ReferenceAudio, ReferenceInfo, MAX_REFERENCES};
use egui::{pos2, vec2, Align2, Color32, FontId, Rect, RichText, Sense, Shape, Stroke, Ui};
use nucleon_kit::theme::{self, with_alpha};
use nucleon_kit::widgets::{all_values, combo, param_toggle, segmented, toggle, value_box};
use std::path::PathBuf;
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};

type LoadSlot = Arc<Mutex<Option<Result<(PathBuf, ReferenceAudio), String>>>>;

/// Decoded reference tracks and loading state.
#[derive(Default)]
pub struct RefUi {
    pub cache: Vec<(String, Arc<ReferenceAudio>)>,
    pub loading: Vec<(String, LoadSlot)>,
    pub failed: Vec<String>,
    /// The track (path) the player currently holds.
    pub playing: Option<String>,
}

impl RefUi {
    pub fn get(&self, path: &str) -> Option<Arc<ReferenceAudio>> {
        self.cache.iter().find(|(p, _)| p == path).map(|(_, a)| a.clone())
    }

    fn start(&mut self, path: &str) {
        if self.get(path).is_some() || self.loading.iter().any(|(p, _)| p == path) || self.failed.iter().any(|p| p == path) {
            return;
        }
        let slot: LoadSlot = Arc::new(Mutex::new(None));
        reference::load_async(PathBuf::from(path), slot.clone());
        self.loading.push((path.to_owned(), slot));
    }

    /// Collects finished loads; returns newly loaded paths.
    fn poll(&mut self) -> Vec<(String, Result<(), String>)> {
        let mut done = Vec::new();
        self.loading.retain(|(path, slot)| {
            let r = slot.lock().ok().and_then(|mut s| s.take());
            match r {
                Some(Ok((_, audio))) => {
                    self.cache.push((path.clone(), Arc::new(audio)));
                    done.push((path.clone(), Ok(())));
                    false
                }
                Some(Err(e)) => {
                    self.failed.push(path.clone());
                    done.push((path.clone(), Err(e)));
                    false
                }
                None => true,
            }
        });
        done
    }
}

/// Keeps the player in step with the session's selected reference (also when no window is open).
pub fn sync_reference(c: &mut Ctx) {
    for (path, result) in c.ui.reference.poll() {
        match result {
            Ok(()) => {
                // Fill in the automatic loops for a track added just now
                if let (Some(a), Ok(mut s)) = (c.ui.reference.get(&path), c.params.session.write()) {
                    if let Some(info) = s.references.iter_mut().find(|r| r.path == path) {
                        if info.loops.is_empty() {
                            info.loops = a.segments.clone();
                        }
                    }
                }
            }
            Err(e) => c.ui.flash(format!("Could not load the reference: {e}")),
        }
    }
    let (selected, gain, loop_range) = match c.params.session.read() {
        Ok(s) => {
            let info = s.references.get(s.reference_selected).cloned();
            let range = info.as_ref().and_then(|i| i.selected_loop.and_then(|l| i.loops.get(l)).map(|l| (l.start, l.end)));
            (info.map(|i| i.path), s.reference_gain, range)
        }
        Err(_) => return,
    };
    c.shared.reference.gain_db.store(gain, Ordering::Relaxed);
    let (a, b) = loop_range.unwrap_or((0.0, 0.0));
    c.shared.reference.loop_start.store(a, Ordering::Relaxed);
    c.shared.reference.loop_end.store(b, Ordering::Relaxed);
    let Some(path) = selected else { return };
    if c.ui.reference.playing.as_deref() != Some(path.as_str()) {
        if let Some(audio) = c.ui.reference.get(&path) {
            if let Ok(mut slot) = c.shared.reference.audio.lock() {
                *slot = Some(audio);
            }
            c.shared.reference.restart.store(true, Ordering::Relaxed);
            c.ui.reference.playing = Some(path);
        } else if c.params.reference_on.value() || c.ui.overlay == Overlay::Reference {
            c.ui.reference.start(&path);
        }
    }
}

fn window(ui: &mut Ui, c: &mut Ctx, anchor: Rect, width: f32, title: &str, add: impl FnOnce(&mut Ui, &mut Ctx)) {
    let pos = pos2((anchor.right() - width - 190.0).max(anchor.left() + 10.0), anchor.top() + 120.0);
    let resp = egui::Area::new(ui.scope_id().with(("overlay", title))).order(egui::Order::Foreground).fixed_pos(pos).show(ui.ctx(), |ui| {
        egui::Frame::popup(ui.style()).fill(theme::PANEL).inner_margin(12).show(ui, |ui| {
            ui.set_width(width);
            ui.horizontal(|ui| {
                ui.label(RichText::new(title).size(14.0).strong());
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.button("Close").clicked() {
                        c.ui.overlay = Overlay::None;
                    }
                });
            });
            ui.separator();
            add(ui, c);
        });
    });
    c.ui.overlay_rects.push(resp.response.rect);
}

pub fn show(ui: &mut Ui, full: Rect, c: &mut Ctx) {
    sync_reference(c);
    // Debug builds only: open with the module preset window (`FP_OPEN=presets`, for screenshots)
    if cfg!(debug_assertions) && c.ui.module_presets.kind.is_none() && std::env::var("FP_OPEN").is_ok_and(|v| v == "presets") {
        let kind = c.selected();
        c.ui.module_presets.open(kind);
        c.ui.overlay = Overlay::ModulePresets;
    }
    match c.ui.overlay {
        Overlay::None => {}
        Overlay::Reference => window(ui, c, full, 720.0, "Reference", reference_window),
        Overlay::Codec => window(ui, c, full, 380.0, "Codec Monitor", codec_window),
        Overlay::Dither => window(ui, c, full, 520.0, "Dither", dither_window),
        Overlay::Options => window(ui, c, full, 460.0, "Options", options_window),
        Overlay::MeterOptions => window(ui, c, full, 320.0, "Meter Options", meter_window),
        Overlay::ModulePresets => window(ui, c, full, 460.0, "Module Presets", super::common::module_presets),
    }
}

fn reference_window(ui: &mut Ui, c: &mut Ctx) {
    let session = c.params.session.read().map(|s| (s.references.clone(), s.reference_selected, s.reference_gain)).unwrap_or_default();
    let (refs, sel, gain) = session;
    ui.horizontal_wrapped(|ui| {
        for (i, r) in refs.iter().enumerate() {
            if toggle(ui, i == sel, &r.name, theme::ACCENT).clicked() {
                if let Ok(mut s) = c.params.session.write() {
                    s.reference_selected = i;
                }
            }
        }
        if refs.len() < MAX_REFERENCES && ui.button("+ Add").on_hover_text("WAV, AIFF, MP3, FLAC or AAC").clicked() {
            if let Some(files) = rfd::FileDialog::new().add_filter("Audio", &["wav", "aif", "aiff", "mp3", "flac", "m4a", "aac", "mp4"]).pick_files() {
                if let Ok(mut s) = c.params.session.write() {
                    for f in files.into_iter().take(MAX_REFERENCES - s.references.len()) {
                        let path = f.to_string_lossy().into_owned();
                        let name = f.file_stem().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                        if !s.references.iter().any(|r| r.path == path) {
                            s.references.push(ReferenceInfo { path: path.clone(), name, loops: Vec::new(), selected_loop: None });
                            c.ui.reference.start(&path);
                        }
                    }
                    s.reference_selected = s.references.len().saturating_sub(1);
                }
            }
        }
    });
    let Some(info) = refs.get(sel).cloned() else {
        ui.label(RichText::new("Add up to ten reference tracks to compare your master against. Switch Reference on in the I/O panel to hear them.").color(theme::TEXT_DIM));
        return;
    };
    let audio = c.ui.reference.get(&info.path);
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 130.0), Sense::hover());
    let painter = ui.painter_at(r);
    painter.rect_filled(r, 4.0, theme::DISPLAY_BG);
    match &audio {
        None => {
            c.ui.reference.start(&info.path);
            let text = if c.ui.reference.failed.contains(&info.path) { "This file could not be loaded" } else { "Loading..." };
            painter.text(r.center(), Align2::CENTER_CENTER, text, FontId::proportional(13.0), theme::TEXT_DIM);
        }
        Some(a) => {
            let dur = a.duration().max(0.01);
            let x = |t: f32| r.left() + (t / dur).clamp(0.0, 1.0) * r.width();
            // Loop segments
            for (i, seg) in info.loops.iter().enumerate() {
                let sr = Rect::from_min_max(pos2(x(seg.start), r.top()), pos2(x(seg.end), r.top() + 18.0));
                let selected = info.selected_loop == Some(i);
                let resp = ui.interact(sr, ui.scope_id().with(("seg", i)), Sense::click());
                painter.rect_filled(sr.shrink2(vec2(1.0, 0.0)), 2.0, with_alpha(theme::VIOLET, if selected { 0.6 } else if resp.hovered() { 0.35 } else { 0.2 }));
                painter.text(sr.center(), Align2::CENTER_CENTER, &seg.name, FontId::proportional(10.5), theme::TEXT);
                if resp.on_hover_text("Click to loop this part").clicked() {
                    if let Ok(mut s) = c.params.session.write() {
                        if let Some(ri) = s.references.get_mut(sel) {
                            ri.selected_loop = if selected { None } else { Some(i) };
                        }
                    }
                    c.shared.reference.restart.store(true, Ordering::Relaxed);
                }
            }
            let wave = Rect::from_min_max(pos2(r.left(), r.top() + 20.0), r.max);
            let cy = wave.center().y;
            let n = a.overview.len().max(1);
            let dx = wave.width() / n as f32;
            for (i, (lo, hi)) in a.overview.iter().enumerate() {
                let xx = wave.left() + i as f32 * dx;
                painter.vline(xx, (cy - hi * wave.height() * 0.5)..=(cy - lo * wave.height() * 0.5), Stroke::new(dx.max(1.0), with_alpha(theme::ACCENT, 0.6)));
            }
            let pos = c.shared.reference.position_s.load(Ordering::Relaxed);
            painter.vline(x(pos), wave.y_range(), Stroke::new(1.5, theme::TEXT));
            ui.horizontal(|ui| {
                ui.label(RichText::new(format!("{:.0}:{:02.0}  ·  {:.1} LUFS integrated", (dur / 60.0).floor(), dur % 60.0, a.loudness)).size(11.0).color(theme::TEXT_DIM));
            });
        }
    }
    ui.horizontal(|ui| {
        if toggle(ui, info.selected_loop.is_none(), "Whole Track", theme::VIOLET).clicked() {
            if let Ok(mut s) = c.params.session.write() {
                if let Some(ri) = s.references.get_mut(sel) {
                    ri.selected_loop = None;
                }
            }
        }
        let mut g = gain;
        if ui.add(egui::Slider::new(&mut g, -24.0..=12.0).text("Gain (dB)")).changed() {
            if let Ok(mut s) = c.params.session.write() {
                s.reference_gain = g;
            }
        }
        if let Some(a) = &audio {
            if ui.button("Match Loudness").on_hover_text("Set the gain so the reference sounds as loud as your output").clicked() {
                let out = c.shared.output.integrated.load(Ordering::Relaxed);
                if out > -70.0 {
                    if let Ok(mut s) = c.params.session.write() {
                        s.reference_gain = (out - a.loudness).clamp(-24.0, 12.0);
                    }
                }
            }
        }
        param_toggle(ui, c.setter, &c.params.reference_on, "Play Reference", theme::ACCENT);
        if ui.button("Remove").clicked() {
            if let Ok(mut s) = c.params.session.write() {
                s.references.remove(sel);
                s.reference_selected = s.reference_selected.min(s.references.len().saturating_sub(1));
            }
            c.ui.reference.playing = None;
            if let Ok(mut slot) = c.shared.reference.audio.lock() {
                *slot = None;
            }
        }
    });
    let _ = LoopSegment::default;
}

fn codec_window(ui: &mut Ui, c: &mut Ctx) {
    let p = &c.params.codec;
    ui.horizontal(|ui| {
        ui.label("Format");
        segmented(ui, c.setter, &p.format, &all_values::<crate::params::CodecFormatParam>(), theme::ACCENT);
    });
    ui.horizontal(|ui| {
        ui.label("Bit rate");
        combo(ui, "codec_rate", c.setter, &p.rate, 120.0);
    });
    param_toggle(ui, c.setter, &p.solo, "Solo Artifacts", theme::SOLO).on_hover_text("Hear only what the coder removes or adds");
    param_toggle(ui, c.setter, &c.params.codec_on, "Codec Monitor On", theme::ACCENT);
    let fmt = if p.format.value() == crate::params::CodecFormatParam::Aac { nucleon_dsp::codec::CodecFormat::AacStyle } else { nucleon_dsp::codec::CodecFormat::Mp3Style };
    ui.label(RichText::new(format!("At this rate, coders cut everything above about {:.1} kHz. Leave 1 to 1.5 dB of headroom: coding can raise peaks. Watch the output clip indicators.", nucleon_dsp::codec::cutoff(fmt, p.rate.value().kbps()) / 1000.0)).size(11.0).color(theme::TEXT_DIM));
}

fn dither_window(ui: &mut Ui, c: &mut Ctx) {
    let p = &c.params.dither;
    ui.horizontal(|ui| {
        param_toggle(ui, c.setter, &c.params.dither_on, "Dither On", theme::ACCENT);
        ui.label("Bit depth");
        combo(ui, "dither_bits", c.setter, &p.bits, 90.0);
    });
    ui.horizontal(|ui| {
        ui.label("Amount");
        segmented(ui, c.setter, &p.amount, &all_values::<DitherAmountParam>(), theme::ACCENT);
    });
    ui.horizontal(|ui| {
        param_toggle(ui, c.setter, &p.auto_blank, "Auto-Blanking", theme::ACCENT).on_hover_text("Silent output after 0.7 s of digital silence");
        ui.add_enabled_ui(p.amount.value() == DitherAmountParam::Off, |ui| {
            param_toggle(ui, c.setter, &p.harmonic_suppression, "Harmonic Suppression", theme::ACCENT).on_hover_text("With Amount off: move the rounding error away from the music's harmonics");
        });
        param_toggle(ui, c.setter, &p.limit_peaks, "Limit Peaks", theme::ACCENT);
    });
    nucleon_kit::widgets::hslider(ui, c.setter, &p.shaping, 400.0, "Noise Shaping", theme::VIOLET, false);
    // The noise shaping curve
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 80.0), Sense::hover());
    let painter = ui.painter_at(r);
    painter.rect_filled(r, 4.0, theme::DISPLAY_BG);
    let s = p.shaping.value() / 100.0;
    const C: [f32; 9] = [2.10659, -2.57059, 2.62283, -2.42862, 1.70389, -0.97863, 0.49655, -0.19263, 0.02504];
    let pts: Vec<_> = (0..=200)
        .map(|i| {
            let w = std::f32::consts::PI * i as f32 / 200.0;
            let (mut re, mut im) = (1.0f32, 0.0f32);
            for (k, cf) in C.iter().enumerate() {
                let a = w * (k + 1) as f32;
                re -= s * cf * a.cos();
                im += s * cf * a.sin();
            }
            let db = 10.0 * (re * re + im * im + 1e-9).log10();
            pos2(r.left() + i as f32 / 200.0 * r.width(), r.center().y - db / 30.0 * r.height() * 0.5)
        })
        .collect();
    painter.hline(r.x_range(), r.center().y, Stroke::new(1.0, theme::GRID_STRONG));
    painter.add(Shape::line(pts, Stroke::new(1.6, theme::VIOLET)));
    painter.text(r.left_top() + vec2(6.0, 8.0), Align2::LEFT_CENTER, "Noise spectrum: 0 Hz to Nyquist", FontId::proportional(10.0), theme::TEXT_DIM);

    // Bit meter
    ui.add_space(4.0);
    let now = c.shared.meters.lock().map(|m| m.bits_now).unwrap_or([0; 2]);
    let held = [c.shared.bits_held[0].load(Ordering::Relaxed), c.shared.bits_held[1].load(Ordering::Relaxed)];
    let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 46.0), Sense::click());
    let painter = ui.painter_at(r);
    let cell = r.width() / 24.0;
    for ch in 0..2 {
        for bit in 0..24 {
            let mask = 1u32 << (23 - bit);
            let cr = Rect::from_min_size(pos2(r.left() + bit as f32 * cell + 1.0, r.top() + ch as f32 * 22.0), vec2(cell - 2.0, 18.0));
            let color: Color32 = if now[ch] & mask != 0 { theme::ACCENT } else if held[ch] & mask != 0 { with_alpha(theme::ACCENT, 0.35) } else { theme::PANEL_LO };
            painter.rect_filled(cr, 2.0, color);
        }
    }
    if resp.on_hover_text("Bits in use (bright: now, dim: since reset). Click to reset.").clicked() {
        c.shared.reset_bits.store(true, Ordering::Relaxed);
    }
    ui.horizontal(|ui| {
        let dc = c.shared.meters.lock().map(|m| m.dc_offset).unwrap_or([0.0; 2]);
        ui.label(RichText::new(format!("DC offset  L {:+.5}  R {:+.5}", dc[0], dc[1])).monospace().size(11.0));
        param_toggle(ui, c.setter, &p.dc_filter, "DC Filter", theme::GOLD).on_hover_text("A 1 Hz high-pass before the Maximizer or Retro Limiter");
    });
}

fn options_window(ui: &mut Ui, c: &mut Ctx) {
    let mut v = c.view.clone();
    ui.label(RichText::new("Spectrum").strong().color(theme::ACCENT));
    ui.add(egui::Slider::new(&mut v.spectrum_tilt, 0.0..=6.0).text("Tilt (dB/oct, 3 shows pink noise flat)"));
    ui.horizontal(|ui| {
        ui.label("Speed");
        for (i, n) in ["Very slow", "Slow", "Medium", "Fast", "Very fast"].iter().enumerate() {
            if toggle(ui, v.spectrum_speed == i as u8, n, theme::ACCENT).clicked() {
                v.spectrum_speed = i as u8;
            }
        }
    });
    ui.checkbox(&mut v.show_peak_hold, "Show peak hold");
    ui.checkbox(&mut v.show_reference_spectrum, "Show the reference track's spectrum in the EQ displays");
    ui.add(egui::Slider::new(&mut v.alt_solo_q, 0.5..=12.0).text("Alt-solo filter Q"));
    ui.separator();
    ui.label(RichText::new("Equalizers").strong().color(theme::ACCENT));
    ui.horizontal(|ui| {
        param_toggle(ui, c.setter, &c.params.eq1.soft_saturation, "EQ 1 Soft Saturation", theme::ACCENT);
        param_toggle(ui, c.setter, &c.params.eq2.soft_saturation, "EQ 2 Soft Saturation", theme::ACCENT);
    });
    ui.separator();
    ui.label(RichText::new("Crossovers").strong().color(theme::ACCENT));
    egui::Grid::new("opt_xovers").num_columns(3).spacing([8.0, 6.0]).show(ui, |ui| {
        for (name, x) in [("Dynamics", &c.params.dynamics.xover), ("Harmonics", &c.params.harmonics.xover), ("Stereo Width", &c.params.width.xover), ("Microdynamics", &c.params.micro.xover)] {
            ui.label(name);
            combo(ui, ("opt_x", name), c.setter, &x.kind, 190.0);
            let digital = x.kind.value() == crate::params::XoverParam::Digital;
            ui.add_enabled_ui(digital, |ui| {
                value_box(ui, c.setter, &x.q, 70.0).on_hover_text("Steepness of the linear-phase crossover");
            });
            ui.end_row();
        }
    });
    ui.separator();
    ui.label(RichText::new("Metering").strong().color(theme::ACCENT));
    ui.checkbox(&mut v.true_peak_meters, "Detect true peaks in the I/O meters");
    ui.checkbox(&mut v.tooltips, "Show tooltips");
    if ui.button("Reset loudness measurements").clicked() {
        c.shared.reset_loudness.store(true, Ordering::Relaxed);
    }
    if v != c.view {
        c.update_view(|cur| *cur = v);
    }
    let _ = ModuleKind::Empty;
}

fn meter_window(ui: &mut Ui, c: &mut Ctx) {
    let mut v = c.view.clone();
    ui.label("Type");
    ui.horizontal_wrapped(|ui| {
        for (i, n) in super::io::METER_TYPES.iter().enumerate() {
            if toggle(ui, v.meter_type == i as u8, n, theme::ACCENT).clicked() {
                v.meter_type = i as u8;
            }
        }
    });
    ui.label("Scale");
    ui.horizontal(|ui| {
        for (i, n) in super::io::METER_SCALES.iter().enumerate() {
            if toggle(ui, v.meter_scale == i as u8, n, theme::ACCENT).clicked() {
                v.meter_scale = i as u8;
            }
        }
    });
    ui.horizontal(|ui| {
        ui.label("Source");
        if toggle(ui, !v.meter_source_ms, "Stereo", theme::ACCENT).clicked() {
            v.meter_source_ms = false;
        }
        if toggle(ui, v.meter_source_ms, "Mid/Side", theme::ACCENT).clicked() {
            v.meter_source_ms = true;
        }
    });
    ui.add(egui::Slider::new(&mut v.meter_range, 24.0..=96.0).text("Range (dB)"));
    ui.checkbox(&mut v.true_peak_meters, "True peaks");
    if v != c.view {
        c.update_view(|cur| *cur = v);
    }
}
