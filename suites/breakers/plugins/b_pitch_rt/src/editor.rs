//! The B-Pitch RT front panel, in the Breakers studio look shared with B-Pitch.
//!
//! - **Correction Control**: Speed and Note Transition (with Link), Tolerance Cents and Time,
//!   Vibrato and its Depth, and the Quality (latency) choice.
//! - **Pitch Correction**: the target note and the correction in cents (meter and readout),
//!   Correction on/off and amount, Formant correction.
//! - **In / Out** meters.
//! - **Global Settings**: Reference pitch, Root, Scale (an asterisk once edited), Reset Scale,
//!   key detection, Group Octaves, Send Scale to All and Receive Key.
//! - **Keyboard**: the correction rules, the range and the keys, with the keyboard / MIDI
//!   function (reference tone or target pitch) and the tone level.
//!
//! Right-click a control for MIDI Learn.

use crate::keyboard;
use crate::params::{reference_hz, BPitchRTParams, KeyMode, Quality, LEARNABLE};
use crate::{Shared, REQ_CANCEL, REQ_START};
use breakers_kit::controls::{set_once, SegmentDisplay, SegmentReadout};
use breakers_kit::panel::keep_aspect;
use breakers_kit::{toolbar, HwKnob, KnobLook, LampButton, Panel};
use breakers_pitch::bus;
use breakers_pitch::look::{self, lamp, text_box, AMBER, CORRECTED, DETECTED, DIM, FACEPLATE, INK, READOUT, RED};
use craft_gui::history::History as UndoHistory;
use craft_gui::presets::PresetBrowser;
use craft_gui::theme;
use craft_tune::grid::PRESETS;
use craft_tune::notes::{note_name, NOTE_NAMES};
use egui::{pos2, vec2, Align2, Color32, FontId, Key, Painter, Rect, Response, Stroke, Ui, Vec2};
use nice_plug::context::gui::GuiContext;
use nice_plug::prelude::*;
use nice_plug_egui::resizable_window::ResizableWindow;
use nice_plug_egui::{create_egui_editor, EguiEditor, EguiEditorState, EguiNiceSettings, NiceEguiApp};
use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::time::{Duration, Instant};

const DESIGN: Vec2 = vec2(1000.0, 580.0);
const TOOLBAR: f32 = 30.0;
/// The level meters cover -28 to 0 dBFS.
const METER_LO: f32 = -28.0;

pub fn default_state() -> Arc<EguiEditorState> {
    craft_gui::window::editor_state(DESIGN, TOOLBAR)
}

pub fn create(params: Arc<BPitchRTParams>, shared: Arc<Shared>, state: Arc<EguiEditorState>) -> Option<EguiEditor<BPitchRTEditor>> {
    let mut hint = ResizeHint::default();
    hint.can_resize = true;
    hint.can_resize_horizontally = true;
    hint.can_resize_vertically = true;
    let repaint = shared.repaint.clone();
    let undo = UndoHistory::new(params.as_ref());
    let received = shared.received.load(Ordering::Relaxed);
    create_egui_editor(
        state,
        repaint,
        EguiNiceSettings::new().with_tile("B-Pitch RT").with_resize_hint(hint),
        BPitchRTEditor {
            params,
            shared,
            gui: None,
            undo,
            presets: PresetBrowser::new(crate::factory::PLUGIN, env!("CARGO_PKG_VERSION"), crate::factory::FACTORY, crate::factory::NOT_IN_PRESETS),
            input: -150.0,
            output: -150.0,
            link_start: None,
            sent_at: None,
            received_seen: received,
            received_at: None,
            last_frame: Instant::now(),
        },
    )
}

pub struct BPitchRTEditor {
    params: Arc<BPitchRTParams>,
    shared: Arc<Shared>,
    gui: Option<GuiContext>,
    undo: UndoHistory,
    presets: PresetBrowser,
    /// Meter levels with fall-back (dBFS).
    input: f32,
    output: f32,
    /// Linked Speed / Note Transition drag: which knob (0 speed, 1 transition) and both
    /// normalized values when it started.
    link_start: Option<(usize, f32, f32)>,
    sent_at: Option<Instant>,
    received_seen: u64,
    received_at: Option<Instant>,
    last_frame: Instant,
}

impl NiceEguiApp for BPitchRTEditor {
    fn build(&mut self, egui_ctx: egui::Context, nice_gui_ctx: GuiContext, _frame: &mut nice_plug_egui::Frame) -> Result<(), nice_plug_egui::baseview::HandlerError> {
        theme::apply(&egui_ctx);
        self.gui = Some(nice_gui_ctx);
        Ok(())
    }

    fn editor_closed(&mut self) {
        self.shared.gui_note.store(-1, Ordering::Relaxed);
        self.shared.learning.store(-1, Ordering::Relaxed);
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut nice_plug_egui::Frame) {
        let Some(gui) = self.gui.clone() else { return };
        let now = Instant::now();
        let dt = now.duration_since(self.last_frame).as_secs_f32().min(0.1);
        self.last_frame = now;
        let r = Ordering::Relaxed;
        let fall = 20.0 * dt;
        self.input = self.shared.in_peak.swap(-150.0, r).max(self.input - fall);
        self.output = self.shared.out_peak.swap(-150.0, r).max(self.output - fall);
        let received = self.shared.received.load(r);
        if received != self.received_seen {
            self.received_seen = received;
            self.received_at = Some(now);
        }

        let params = self.params.clone();
        ResizableWindow::new("b_pitch_rt").min_size(DESIGN * 0.55 + vec2(0.0, TOOLBAR)).show(ui, |ui| {
            let setter = gui.param_setter();
            self.commit_controllers(&setter);
            let full = ui.max_rect();
            let bar = Rect::from_min_max(full.min, pos2(full.max.x, full.min.y + TOOLBAR));
            let area = Rect::from_min_max(pos2(full.min.x, bar.max.y), full.max);
            toolbar::show(ui, bar, &mut self.undo, &mut self.presets, &gui, params.as_ref());
            ui.painter().rect_filled(area, 0.0, Color32::from_gray(8));
            let panel = Panel::fit(area, DESIGN);
            let painter = ui.painter_at(area);
            FACEPLATE.paint(&painter, &panel);
            panel.screws(&painter, 10.0, 4.0);
            self.header(ui, &panel, &painter, &setter);
            self.correction_control(ui, &panel, &painter, &setter);
            self.pitch_correction(ui, &panel, &painter, &setter);
            self.meters(&panel, &painter);
            self.global(ui, &panel, &painter, &setter);
            self.keyboard(ui, &panel, &painter, &setter);
            toolbar::track_undo(ui, &mut self.undo);
        });
        if ui.input(|i| i.key_pressed(Key::Escape)) {
            self.shared.learning.store(-1, r);
        }
        keep_aspect(ui, DESIGN, TOOLBAR);
        ui.ctx().request_repaint_after(Duration::from_millis(if self.undo.is_pending() { 16 } else { 33 }));
    }
}

// --- Helpers -------------------------------------------------------------------------------------

fn section(panel: &Panel, painter: &Painter, x: f32, y: f32, w: f32, h: f32, title: &str) {
    painter.rect_filled(panel.rect(x, y, w, h), panel.len(4.0), Color32::from_black_alpha(40));
    panel.section(painter, Rect::from_min_size(pos2(x, y), vec2(w, h)), title, 9.0, FACEPLATE.accent, FACEPLATE.base);
}

/// Sets a learnable parameter (by index) to a normalized value, as one gesture.
fn set_learnable(setter: &ParamSetter, p: &BPitchRTParams, i: usize, norm: f32) {
    match LEARNABLE[i] {
        "speed" => set_once(setter, &p.speed, norm),
        "transition" => set_once(setter, &p.transition, norm),
        "link" => set_once(setter, &p.link, norm),
        "tol_cents" => set_once(setter, &p.tol_cents, norm),
        "tol_time" => set_once(setter, &p.tol_time, norm),
        "vibrato" => set_once(setter, &p.vibrato, norm),
        "vib_depth" => set_once(setter, &p.vib_depth, norm),
        "correction" => set_once(setter, &p.correction, norm),
        "amount" => set_once(setter, &p.amount, norm),
        "formant" => set_once(setter, &p.formant, norm),
        "reference" => set_once(setter, &p.reference, norm),
        "tone_level" => set_once(setter, &p.tone_level, norm),
        _ => {}
    }
}

fn learnable_name(i: usize) -> &'static str {
    match LEARNABLE[i] {
        "speed" => "Speed",
        "transition" => "Note Transition",
        "link" => "Link",
        "tol_cents" => "Tolerance Cents",
        "tol_time" => "Tolerance Time",
        "vibrato" => "Vibrato",
        "vib_depth" => "Vibrato Depth",
        "correction" => "Correction",
        "amount" => "Correction %",
        "formant" => "Formant Correction",
        "reference" => "Reference Pitch",
        _ => "Tone Level",
    }
}

fn index_of(id: &str) -> usize {
    LEARNABLE.iter().position(|l| *l == id).unwrap_or(0)
}

impl BPitchRTEditor {
    /// Controller moves the host hasn't heard of yet become ordinary edits.
    fn commit_controllers(&self, setter: &ParamSetter) {
        for i in 0..LEARNABLE.len() {
            let v = self.shared.cc_value[i].load(Ordering::Relaxed);
            if v.is_finite() {
                set_learnable(setter, &self.params, i, v);
            }
        }
    }

    /// The right-click menu with MIDI Learn for learnable parameter `i`.
    fn learn_menu(&self, resp: &Response, i: usize) {
        let shared = &self.shared;
        let map = &self.params.midi_map;
        resp.context_menu(|ui| {
            let learning = shared.learning.load(Ordering::Relaxed) == i as i32;
            if ui.button(if learning { "Cancel MIDI Learn" } else { "MIDI Learn" }).clicked() {
                shared.learning.store(if learning { -1 } else { i as i32 }, Ordering::Relaxed);
                ui.close();
            }
            if let Some(cc) = map.cc_for(i) {
                if ui.button(format!("Forget MIDI (CC {cc})")).clicked() {
                    map.forget(i);
                    ui.close();
                }
            }
        });
        // A learned control shows its controller
        if let Some(cc) = map.cc_for(i) {
            let r = resp.rect;
            ui_badge(resp, &format!("CC{cc}"), r);
        }
        if shared.learning.load(Ordering::Relaxed) == i as i32 {
            let blink = (resp.ctx.input(|i| i.time) * 3.0).fract() < 0.6;
            if blink {
                resp.ctx.layer_painter(resp.layer_id).rect_stroke(resp.rect.expand(2.0), 3.0, Stroke::new(2.0, RED), egui::StrokeKind::Outside);
            }
        }
    }

    /// A knob with its caption and readout.
    #[allow(clippy::too_many_arguments)]
    fn knob(&self, ui: &mut Ui, panel: &Panel, painter: &Painter, setter: &ParamSetter, param: &FloatParam, id: &str, x: f32, y: f32, size: f32, label: &str) -> Response {
        look::caption(panel, painter, x, y - size / 2.0 - 12.0, label);
        let resp = HwKnob::new(param, setter).look(KnobLook::skirted()).show(ui, panel.square(x, y, size));
        self.learn_menu(&resp, index_of(id));
        let display = SegmentDisplay { digits: 6, ..READOUT };
        let rr = panel.rect(x - 44.0, y + size / 2.0 + 6.0, 88.0, 22.0);
        let text = param.to_string().replace(" ms", "").replace(" %", "").replace(" ct", "").replace(" dB", "");
        SegmentReadout::new(param, setter, display).text(text).show(ui, rr);
        resp
    }

    fn header(&mut self, ui: &mut Ui, panel: &Panel, painter: &Painter, setter: &ParamSetter) {
        panel.text(painter, 24.0, 22.0, Align2::LEFT_CENTER, "B-PITCH RT", FontId::proportional(panel.len(19.0)), INK);
        panel.text(painter, 152.0, 23.0, Align2::LEFT_CENTER, "REAL-TIME PITCH CORRECTION", panel.font(8.5), DIM);
        panel.text(painter, 976.0, 22.0, Align2::RIGHT_CENTER, crate::SERIES.badge, panel.font(8.5), FACEPLATE.accent);
        LampButton::new(&self.params.bypass, setter).lamp(RED).text("BYPASS").show(ui, panel.rect(700.0, 10.0, 64.0, 24.0));
        let learning = self.shared.learning.load(Ordering::Relaxed);
        if learning >= 0 {
            let text = format!("MIDI LEARN: move a controller for {}  (Esc cancels)", learnable_name(learning as usize));
            panel.text(painter, 440.0, 22.0, Align2::CENTER_CENTER, &text, panel.font(9.5), RED);
        }
    }

    fn correction_control(&mut self, ui: &mut Ui, panel: &Panel, painter: &Painter, setter: &ParamSetter) {
        section(panel, painter, 16.0, 48.0, 548.0, 252.0, "CORRECTION CONTROL");
        let p = self.params.clone();
        let speed = self.knob(ui, panel, painter, setter, &p.speed, "speed", 86.0, 112.0, 70.0, "SPEED");
        let trans = self.knob(ui, panel, painter, setter, &p.transition, "transition", 216.0, 112.0, 70.0, "NOTE TRANSITION");
        // Link: moving one moves the other by as much
        let link = LampButton::new(&p.link, setter).lamp(AMBER).text("LINK").show(ui, panel.rect(122.0, 192.0, 58.0, 22.0));
        self.learn_menu(&link, index_of("link"));
        if p.link.value() {
            panel.line(painter, (86.0, 186.0), (86.0, 203.0), 1.2, AMBER);
            panel.line(painter, (216.0, 186.0), (216.0, 203.0), 1.2, AMBER);
            panel.line(painter, (86.0, 203.0), (122.0, 203.0), 1.2, AMBER);
            panel.line(painter, (180.0, 203.0), (216.0, 203.0), 1.2, AMBER);
            for (k, resp) in [(0usize, &speed), (1usize, &trans)] {
                if resp.drag_started() {
                    self.link_start = Some((k, p.speed.unmodulated_normalized_value(), p.transition.unmodulated_normalized_value()));
                }
                if resp.dragged() {
                    if let Some((who, s0, t0)) = self.link_start.filter(|l| l.0 == k) {
                        if who == 0 {
                            let d = p.speed.unmodulated_normalized_value() - s0;
                            set_once(setter, &p.transition, (t0 + d).clamp(0.0, 1.0));
                        } else {
                            let d = p.transition.unmodulated_normalized_value() - t0;
                            set_once(setter, &p.speed, (s0 + d).clamp(0.0, 1.0));
                        }
                    }
                }
                if resp.drag_stopped() {
                    self.link_start = None;
                }
            }
        }
        // Tolerance
        panel.text(painter, 418.0, 66.0, Align2::CENTER_CENTER, "TOLERANCE", panel.font(8.5), DIM);
        panel.line(painter, (334.0, 66.0), (380.0, 66.0), 1.0, DIM);
        panel.line(painter, (456.0, 66.0), (502.0, 66.0), 1.0, DIM);
        self.knob(ui, panel, painter, setter, &p.tol_cents, "tol_cents", 360.0, 118.0, 58.0, "CENTS");
        self.knob(ui, panel, painter, setter, &p.tol_time, "tol_time", 476.0, 118.0, 58.0, "TIME");

        // Vibrato
        panel.line(painter, (30.0, 222.0), (550.0, 222.0), 1.0, Color32::from_white_alpha(18));
        let vib = LampButton::new(&p.vibrato, setter).lamp(CORRECTED).text("VIBRATO").show(ui, panel.rect(36.0, 246.0, 92.0, 30.0));
        self.learn_menu(&vib, index_of("vibrato"));
        panel.text(painter, 82.0, 236.0, Align2::CENTER_CENTER, if p.vibrato.value() { "vibrato kept" } else { "vibrato corrected" }, panel.font(7.5), DIM);
        look::caption(panel, painter, 196.0, 236.0, "VIBRATO DEPTH");
        let depth = HwKnob::new(&p.vib_depth, setter).look(KnobLook::skirted()).enabled(p.vibrato.value()).show(ui, panel.square(196.0, 266.0, 40.0));
        self.learn_menu(&depth, index_of("vib_depth"));
        SegmentReadout::new(&p.vib_depth, setter, SegmentDisplay { digits: 4, ..READOUT }).text(format!("{:.0}", p.vib_depth.value())).show(ui, panel.rect(224.0, 256.0, 60.0, 22.0));

        // Quality
        look::caption(panel, painter, 418.0, 236.0, "QUALITY");
        let q = p.quality.value();
        let resp = text_box(ui, panel.rect(358.0, 248.0, 120.0, 26.0), match q {
            Quality::Zero => "ZERO LATENCY",
            Quality::Low => "LOW LATENCY",
            Quality::High => "HIGH QUALITY",
        }, AMBER, panel.len(10.5), "Zero Latency for live use; Low Latency and High Quality look ahead a little for cleaner shifting (the host compensates).\nClick to step, right-click to go back");
        let step = if resp.clicked() { 1 } else if resp.secondary_clicked() { -1 } else { 0 };
        if step != 0 {
            let all = [Quality::Zero, Quality::Low, Quality::High];
            let i = all.iter().position(|&a| a == q).unwrap_or(0) as i32;
            let next = all[(i + step).rem_euclid(3) as usize];
            setter.begin_set_parameter(&p.quality);
            setter.set_parameter(&p.quality, next);
            setter.end_set_parameter(&p.quality);
        }
        let ms = self.shared.latency_ms.load(Ordering::Relaxed);
        panel.text(painter, 418.0, 286.0, Align2::CENTER_CENTER, &format!("latency {ms:.1} ms"), panel.font(7.5), DIM);
    }

    fn pitch_correction(&mut self, ui: &mut Ui, panel: &Panel, painter: &Painter, setter: &ParamSetter) {
        section(panel, painter, 576.0, 48.0, 288.0, 252.0, "PITCH CORRECTION");
        let p = self.params.clone();
        let r = Ordering::Relaxed;
        let target = self.shared.target.load(r);
        let detected = self.shared.detected.load(r);
        let cents = self.shared.change_cents.load(r);
        let active = target.is_finite();
        // Target note
        look::screen(painter, panel.rect(592.0, 68.0, 128.0, 66.0), panel.scale);
        let name = if active { note_name(target as i32) } else { "--".to_owned() };
        panel.text(painter, 656.0, 97.0, Align2::CENTER_CENTER, &name, FontId::monospace(panel.len(32.0)), if active { CORRECTED } else { CORRECTED.gamma_multiply(0.25) });
        panel.text(painter, 656.0, 127.0, Align2::CENTER_CENTER, "TARGET", panel.font(7.0), look::SCREEN_TEXT);
        // The correction in cents
        let display = SegmentDisplay { digits: 4, ..look::GREEN_READOUT };
        let text = if active { format!("{:+.0}", cents) } else { "----".to_owned() };
        display.paint(painter, panel.rect(736.0, 70.0, 112.0, 36.0), &text);
        panel.text(painter, 792.0, 116.0, Align2::CENTER_CENTER, "CENTS", panel.font(7.5), DIM);
        let sung = if detected.is_finite() {
            let n = detected.round();
            format!("sung {} {:+.0}", note_name(n as i32), (detected - n) * 100.0)
        } else {
            "no pitch".to_owned()
        };
        panel.text(painter, 792.0, 130.0, Align2::CENTER_CENTER, &sung, panel.font(7.5), DETECTED);
        // The meter: -100 .. +100 cents from the center
        let m = panel.rect(596.0, 150.0, 248.0, 16.0);
        painter.rect_filled(m.expand(panel.len(1.5)), 2.0, look::INSET);
        let x_of = |c: f32| m.center().x + (c / 100.0).clamp(-1.0, 1.0) * m.width() / 2.0;
        if active {
            let (a, b) = (x_of(0.0), x_of(cents));
            painter.rect_filled(Rect::from_x_y_ranges(a.min(b)..=a.max(b), m.y_range()), 1.0, CORRECTED);
        }
        for c in [-100.0, -50.0, -25.0, 0.0, 25.0, 50.0, 100.0f32] {
            let x = x_of(c);
            let tall = c == 0.0 || c.abs() == 100.0;
            painter.line_segment([pos2(x, m.bottom() + panel.len(1.0)), pos2(x, m.bottom() + panel.len(if tall { 6.0 } else { 3.5 }))], Stroke::new(panel.len(1.0), DIM));
            if c.abs() == 100.0 || c.abs() == 50.0 || c == 0.0 {
                painter.text(pos2(x, m.bottom() + panel.len(12.0)), Align2::CENTER_CENTER, format!("{:+.0}", c).replace("+0", "0"), panel.font(7.0), DIM);
            }
        }
        painter.line_segment([pos2(x_of(0.0), m.top()), pos2(x_of(0.0), m.bottom())], Stroke::new(panel.len(1.0), INK));

        // Correction on/off and amount, formant
        let corr = LampButton::new(&p.correction, setter).lamp(CORRECTED).text("CORRECTION").show(ui, panel.rect(594.0, 196.0, 100.0, 28.0));
        self.learn_menu(&corr, index_of("correction"));
        let formant = LampButton::new(&p.formant, setter).lamp(AMBER).text("FORMANT").show(ui, panel.rect(594.0, 240.0, 100.0, 28.0));
        self.learn_menu(&formant, index_of("formant"));
        panel.text(painter, 644.0, 278.0, Align2::CENTER_CENTER, if p.formant.value() { "corrected" } else { "non-corrected" }, panel.font(7.5), DIM);
        look::caption(panel, painter, 778.0, 196.0, "CORRECTION %");
        let amount = HwKnob::new(&p.amount, setter).look(KnobLook::skirted()).show(ui, panel.square(752.0, 234.0, 50.0));
        self.learn_menu(&amount, index_of("amount"));
        SegmentReadout::new(&p.amount, setter, SegmentDisplay { digits: 3, ..READOUT }).text(format!("{:.0}", p.amount.value())).show(ui, panel.rect(784.0, 224.0, 56.0, 22.0));
    }

    fn meters(&self, panel: &Panel, painter: &Painter) {
        section(panel, painter, 876.0, 48.0, 108.0, 252.0, "IN / OUT");
        let (top, h) = (74.0, 196.0);
        let y_of = |db: f32| top + (db / METER_LO).clamp(0.0, 1.0) * h;
        for (x, db, label) in [(898.0, self.input, "IN"), (944.0, self.output, "OUT")] {
            painter.rect_filled(panel.rect(x - 2.0, top - 2.0, 22.0, h + 4.0), 2.0, look::INSET);
            let segments = 28;
            for k in 0..segments {
                let seg_top = -(k as f32);
                let lit = db > seg_top - 1.0;
                let color = if k < 2 { RED } else { AMBER };
                let r = panel.rect(x, top + k as f32 * h / segments as f32 + 0.6, 18.0, h / segments as f32 - 1.2);
                painter.rect_filled(r, 1.0, if lit { color } else { color.gamma_multiply(0.09) });
            }
            panel.text(painter, x + 9.0, 286.0, Align2::CENTER_CENTER, label, panel.font(8.0), INK);
        }
        for db in [0, -6, -12, -18, -24] {
            let y = y_of(db as f32);
            panel.text(painter, 930.0, y, Align2::CENTER_CENTER, &format!("{}", -db), panel.font(6.5), DIM);
        }
    }

    fn global(&mut self, ui: &mut Ui, panel: &Panel, painter: &Painter, setter: &ParamSetter) {
        section(panel, painter, 16.0, 312.0, 968.0, 68.0, "GLOBAL SETTINGS");
        let p = self.params.clone();
        let store = p.scale.clone();
        let state = store.get();

        look::caption(panel, painter, 90.0, 330.0, "REFERENCE  Hz");
        let resp = SegmentReadout::new(&p.reference, setter, SegmentDisplay { digits: 6, ..READOUT }).text(format!("{:.2}", reference_hz(p.reference.value()))).show(ui, panel.rect(36.0, 340.0, 108.0, 28.0));
        self.learn_menu(&resp, index_of("reference"));

        look::caption(panel, painter, 196.0, 330.0, "ROOT");
        let root_resp = text_box(ui, panel.rect(164.0, 340.0, 64.0, 28.0), state.root_name(), AMBER, panel.len(13.0), "The scale's root note");
        egui::Popup::menu(&root_resp).id(ui.scope_id().with("root_menu")).show(|ui| {
            for (i, n) in NOTE_NAMES.iter().enumerate() {
                if ui.selectable_label(state.root as usize == i, *n).clicked() {
                    store.edit(|s| s.root = i as u8);
                    ui.close();
                }
            }
        });

        look::caption(panel, painter, 344.0, 330.0, "SCALE");
        let scale_resp = text_box(ui, panel.rect(242.0, 340.0, 204.0, 28.0), &state.label(), AMBER, panel.len(11.5), "The scale (an asterisk means it has been edited)");
        egui::Popup::menu(&scale_resp).id(ui.scope_id().with("scale_menu")).show(|ui| {
            ui.set_min_width(200.0);
            let mut group = "";
            for (i, sc) in PRESETS.iter().enumerate() {
                if sc.group != group {
                    group = sc.group;
                    ui.label(egui::RichText::new(group).small().color(DIM));
                }
                if ui.selectable_label(state.preset == i, sc.name).clicked() {
                    store.edit(|s| s.set_preset(i));
                    ui.close();
                }
            }
        });
        if lamp(ui, panel.rect(458.0, 340.0, 84.0, 28.0), "RESET SCALE", false, AMBER).on_hover_text("Undo every edit to the scale").clicked() {
            store.edit(|s| s.reset_scale());
        }

        // Key detection
        let progress = self.shared.key_progress.load(Ordering::Relaxed);
        let listening = progress >= 0.0;
        let detect_text = if listening { format!("LISTEN {:.0}%", progress * 100.0) } else { "DETECT KEY".to_owned() };
        if lamp(ui, panel.rect(552.0, 340.0, 92.0, 28.0), &detect_text, listening, CORRECTED).on_hover_text("Listens to the performance and sets the root and scale").clicked() {
            self.shared.key_request.store(if listening { REQ_CANCEL } else { REQ_START }, Ordering::Relaxed);
        }
        let result = self.shared.key_result.swap(-1, Ordering::Relaxed);
        if result >= 0 {
            let (key, minor) = ((result / 2) as u8, result % 2 == 1);
            let preset = breakers_pitch::preset_for_detected(if minor { craft_tune::notes::Scale::Minor } else { craft_tune::notes::Scale::Major });
            store.edit(|s| {
                s.root = key % 12;
                s.set_preset(preset);
            });
        }

        // Keyboard edits, and the scale between instances
        let group = p.group_octaves.load(Ordering::Relaxed);
        if lamp(ui, panel.rect(670.0, 340.0, 96.0, 28.0), "GROUP OCTAVES", group, AMBER).on_hover_text("Keyboard edits apply to the note in every octave").clicked() {
            p.group_octaves.store(!group, Ordering::Relaxed);
        }
        let flash = self.sent_at.is_some_and(|t| t.elapsed() < Duration::from_millis(600));
        if lamp(ui, panel.rect(776.0, 340.0, 96.0, 28.0), "SEND TO ALL", flash, AMBER).on_hover_text("Sends this root, scale and note rules to every other B-Pitch and B-Pitch RT that receives keys").clicked() {
            let _ = bus::send(self.shared.bus_id, &state);
            self.sent_at = Some(Instant::now());
        }
        LampButton::new(&p.receive_key, setter).lamp(CORRECTED).text("RECEIVE KEY").show(ui, panel.rect(882.0, 340.0, 92.0, 28.0)).on_hover_text("Take scales sent from other instances");
        if self.received_at.is_some_and(|t| t.elapsed() < Duration::from_secs(2)) {
            panel.text(painter, 928.0, 374.0, Align2::CENTER_CENTER, "scale received", panel.font(7.0), CORRECTED);
        }
    }

    fn keyboard(&mut self, ui: &mut Ui, panel: &Panel, painter: &Painter, setter: &ParamSetter) {
        section(panel, painter, 16.0, 392.0, 968.0, 180.0, "KEYBOARD");
        let p = self.params.clone();
        let mode = p.key_mode.value();
        LampButton::new(&p.key_mode, setter).lamp(AMBER).text("REF TONE").selects(0).show(ui, panel.rect(30.0, 404.0, 84.0, 22.0)).on_hover_text("Keys and MIDI notes play a reference tone");
        LampButton::new(&p.key_mode, setter).lamp(CORRECTED).text("TARGET PITCH").selects(1).show(ui, panel.rect(120.0, 404.0, 96.0, 22.0)).on_hover_text("Keys and MIDI notes force the target note: play the melody the voice should sing");
        panel.text(painter, 232.0, 415.0, Align2::LEFT_CENTER, "LEVEL", panel.font(8.0), INK);
        let level = HwKnob::new(&p.tone_level, setter).look(KnobLook::skirted()).enabled(mode == KeyMode::Tone).show(ui, panel.square(282.0, 415.0, 24.0));
        self.learn_menu(&level, index_of("tone_level"));
        SegmentReadout::new(&p.tone_level, setter, SegmentDisplay { digits: 5, ..READOUT }).text(format!("{:+.1}", p.tone_level.value())).show(ui, panel.rect(300.0, 405.0, 66.0, 20.0));
        // Legend
        let mut x = 560.0;
        for (rule, text) in [(craft_tune::grid::Rule::Legal, "legal"), (craft_tune::grid::Rule::Illegal, "illegal"), (craft_tune::grid::Rule::Up, "up"), (craft_tune::grid::Rule::Down, "down"), (craft_tune::grid::Rule::Bypass, "bypass")] {
            look::rule_mark(painter, panel.rect(x, 407.0, 16.0, 16.0), rule, true);
            panel.text(painter, x + 18.0, 415.0, Align2::LEFT_CENTER, text, panel.font(7.5), DIM);
            x += 66.0;
        }
        panel.text(painter, 976.0, 415.0, Align2::RIGHT_CENTER, "drag the gray edges for the range", panel.font(7.0), DIM);

        let r = Ordering::Relaxed;
        let detected = self.shared.detected.load(r);
        let target = self.shared.target.load(r);
        let held = [self.shared.held[0].load(r), self.shared.held[1].load(r)];
        let played = keyboard::show(ui, panel, Rect::from_min_size(pos2(28.0, 432.0), vec2(944.0, 132.0)), &p.scale, p.group_octaves.load(r), detected.is_finite().then_some(detected), target.is_finite().then_some(target as i32), held);
        self.shared.gui_note.store(played.note.unwrap_or(-1), r);
    }
}

/// A small badge in the corner of a control (its learned controller).
fn ui_badge(resp: &Response, text: &str, r: Rect) {
    let painter = resp.ctx.layer_painter(resp.layer_id);
    let font = FontId::proportional((r.height() * 0.16).clamp(6.0, 9.0));
    let at = pos2(r.right(), r.top());
    painter.text(at, Align2::RIGHT_TOP, text, font, Color32::from_rgb(120, 190, 255));
}
