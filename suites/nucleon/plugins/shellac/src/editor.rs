//! The Shellac editor, in the Nucleon style. The header holds the presets, undo, the shared
//! Input/Output knob with its I/O selector, mono and bypass. Left, the turntable: decade
//! buttons over a spinning record that shows its dust, scratches, warp and wear, with RPM,
//! Spindown, Lo-fi and Wear below. Right, the noise dials, the Dust, Scratch and Warp sliders
//! and their Gain and Model knobs.

use crate::params::{Decade, Rpm, ShellacParams};
use crate::Shared;
use craft_gui::history::History as UndoHistory;
use craft_gui::presets::PresetBrowser;
use egui::{pos2, vec2, Align, Align2, Color32, CornerRadius, FontId, Layout, Pos2, Rect, Shape, Stroke, StrokeKind, Ui, UiBuilder, Vec2};
use nice_plug::context::gui::GuiContext;
use nice_plug::prelude::*;
use nice_plug_egui::resizable_window::ResizableWindow;
use nice_plug_egui::{create_egui_editor, EguiEditor, EguiEditorState, EguiNiceSettings, NiceEguiApp};
use nucleon_kit::theme::{self, with_alpha};
use nucleon_kit::widgets::{all_values, icon, param_toggle, segmented, toggle, vslider, Knob};
use std::f32::consts::TAU;
use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::time::{Duration, Instant};

const SIZE: Vec2 = vec2(900.0, 580.0);
const HEADER: f32 = 64.0;
/// The record's label color for each decade.
const LABELS: [Color32; 6] = [
    Color32::from_rgb(0xb0, 0x6a, 0x3a),
    Color32::from_rgb(0xd8, 0x4a, 0x4a),
    Color32::from_rgb(0xf0, 0x8c, 0x3c),
    Color32::from_rgb(0xe8, 0xb9, 0x4a),
    Color32::from_rgb(0x38, 0xd6, 0xe8),
    Color32::from_rgb(0x9b, 0x7b, 0xff),
];

pub fn default_state() -> Arc<EguiEditorState> {
    craft_gui::window::editor_state(SIZE, 0.0)
}

pub fn create(params: Arc<ShellacParams>, shared: Arc<Shared>, state: Arc<EguiEditorState>) -> Option<EguiEditor<ShellacEditor>> {
    let mut hint = ResizeHint::default();
    hint.can_resize = true;
    hint.can_resize_horizontally = true;
    hint.can_resize_vertically = true;
    let repaint = shared.repaint.clone();
    let undo = UndoHistory::new(params.as_ref());
    create_egui_editor(
        state,
        repaint,
        EguiNiceSettings::new().with_tile("Shellac").with_resize_hint(hint),
        ShellacEditor {
            params,
            shared,
            gui: None,
            undo,
            presets: PresetBrowser::new(crate::factory::PLUGIN, env!("CARGO_PKG_VERSION"), crate::factory::FACTORY, crate::factory::NOT_IN_PRESETS),
            knob_output: false,
            input: [-150.0; 2],
            output: [-150.0; 2],
            last_frame: Instant::now(),
        },
    )
}

pub struct ShellacEditor {
    params: Arc<ShellacParams>,
    shared: Arc<Shared>,
    gui: Option<GuiContext>,
    undo: UndoHistory,
    presets: PresetBrowser,
    /// The I/O selector: the header knob sets the output gain (else the input gain).
    knob_output: bool,
    /// Meter levels with fall-back (dB).
    input: [f32; 2],
    output: [f32; 2],
    last_frame: Instant,
}

impl NiceEguiApp for ShellacEditor {
    fn build(&mut self, egui_ctx: egui::Context, nice_gui_ctx: GuiContext, _frame: &mut nice_plug_egui::Frame) -> Result<(), nice_plug_egui::baseview::HandlerError> {
        theme::apply(&egui_ctx);
        self.gui = Some(nice_gui_ctx);
        Ok(())
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut nice_plug_egui::Frame) {
        let Some(gui) = self.gui.clone() else { return };
        let now = Instant::now();
        let dt = now.duration_since(self.last_frame).as_secs_f32().min(0.1);
        self.last_frame = now;
        let to_db = |v: f32| 20.0 * (v + 1e-9).log10();
        for c in 0..2 {
            self.input[c] = to_db(self.shared.input_peak[c].swap(0.0, Ordering::Relaxed)).max(self.input[c] - 30.0 * dt);
            self.output[c] = to_db(self.shared.output_peak[c].swap(0.0, Ordering::Relaxed)).max(self.output[c] - 30.0 * dt);
        }
        let active = self.input.iter().chain(&self.output).any(|v| *v > -100.0);

        let params = self.params.clone();
        ResizableWindow::new("shellac").min_size(vec2(760.0, 500.0)).show(ui, |ui| {
            let setter = gui.param_setter();
            let full = ui.max_rect();
            ui.painter().rect_filled(full, 0.0, theme::BG);
            let header = Rect::from_min_max(full.min, pos2(full.max.x, full.min.y + HEADER));
            self.header(ui, header, &gui, &setter, &params);
            let body = Rect::from_min_max(pos2(full.min.x + 12.0, header.max.y + 12.0), pos2(full.max.x - 12.0, full.max.y - 12.0));
            let split = body.left() + body.width() * 0.56;
            self.turntable(ui, Rect::from_min_max(body.min, pos2(split - 6.0, body.max.y)), &setter, &params);
            self.surface(ui, Rect::from_min_max(pos2(split + 6.0, body.min.y), body.max), &setter, &params);

            let (interacted, busy) = ui.input(|i| {
                (
                    i.pointer.any_released() || i.smooth_scroll_delta != egui::Vec2::ZERO || i.events.iter().any(|e| matches!(e, egui::Event::Key { .. })),
                    i.pointer.any_down(),
                )
            });
            if interacted {
                self.undo.touch();
            }
            if !busy {
                self.undo.commit_if_changed();
            }
        });
        if active || self.undo.is_pending() {
            ui.ctx().request_repaint_after(Duration::from_millis(16));
        }
    }
}

/// A panel background.
fn panel(ui: &Ui, rect: Rect) {
    ui.painter().rect_filled(rect, CornerRadius::same(8), theme::PANEL);
    ui.painter().rect_stroke(rect, CornerRadius::same(8), Stroke::new(1.0, theme::GRID), StrokeKind::Inside);
}

fn title(ui: &Ui, pos: Pos2, text: &str) {
    ui.painter().text(pos, Align2::LEFT_CENTER, text, FontId::proportional(11.0), theme::TEXT_DIM);
}

/// A child ui laid out left to right in a rect.
fn row(ui: &mut Ui, rect: Rect) -> Ui {
    ui.new_child(UiBuilder::new().max_rect(rect).layout(Layout::left_to_right(Align::Center)))
}

impl ShellacEditor {
    fn header(&mut self, ui: &mut Ui, rect: Rect, gui: &GuiContext, setter: &ParamSetter, p: &ShellacParams) {
        let painter = ui.painter();
        painter.rect_filled(rect, 0.0, theme::HEADER);
        painter.hline(rect.x_range(), rect.bottom() - 0.5, Stroke::new(1.0, theme::GRID_STRONG));
        // Logo: a little record
        let c = pos2(rect.left() + 30.0, rect.center().y);
        painter.circle_filled(c, 15.0, Color32::from_rgb(0x05, 0x06, 0x09));
        for r in [7.5, 10.0, 12.5] {
            painter.circle_stroke(c, r, Stroke::new(0.8, theme::GRID_STRONG));
        }
        painter.circle_filled(c, 5.0, theme::GOLD);
        painter.circle_filled(c, 1.2, theme::BG);
        painter.text(pos2(c.x + 24.0, c.y - 7.0), Align2::LEFT_CENTER, "SHELLAC", FontId::proportional(18.0), theme::TEXT);
        painter.text(pos2(c.x + 25.0, c.y + 11.0), Align2::LEFT_CENTER, "NUCLEON AUDIO", FontId::proportional(8.5), theme::TEXT_DIM);

        let mut left = row(ui, Rect::from_min_max(pos2(rect.left() + 170.0, rect.top()), pos2(rect.left() + 560.0, rect.bottom())).shrink2(vec2(0.0, 18.0)));
        if self.presets.ui(&mut left, gui, p).loaded {
            self.undo.touch();
        }
        left.add_space(10.0);
        if left.add_enabled(self.undo.can_undo(), egui::Button::new("Undo")).clicked() {
            self.undo.undo(gui);
        }
        if left.add_enabled(self.undo.can_redo(), egui::Button::new("Redo")).clicked() {
            self.undo.redo(gui);
        }
        let ab = if self.undo.active_ab == 0 { "A" } else { "B" };
        if toggle(&mut left, self.undo.active_ab == 1, ab, theme::VIOLET).on_hover_text("A/B: compare two settings").clicked() {
            self.undo.toggle_ab(gui);
        }

        // Right: the I/O knob with its selector, meters, mono and bypass
        let mut right = ui.new_child(UiBuilder::new().max_rect(Rect::from_min_max(pos2(rect.right() - 330.0, rect.top()), pos2(rect.right() - 12.0, rect.bottom()))).layout(Layout::right_to_left(Align::Center)));
        param_toggle(&mut right, setter, &p.bypass, "Bypass", theme::WARN).on_hover_text("Bypass: hear the unprocessed signal (delayed to match)");
        right.add_space(4.0);
        param_toggle(&mut right, setter, &p.mono, "Mono", theme::ACCENT).on_hover_text("Mono: sum the output to mono");
        right.add_space(8.0);
        let (meter_rect, _) = right.allocate_exact_size(vec2(26.0, 44.0), egui::Sense::hover());
        let levels = if self.knob_output { self.output } else { self.input };
        for (k, level) in levels.iter().enumerate() {
            let bar = Rect::from_min_size(pos2(meter_rect.left() + 4.0 + k as f32 * 10.0, meter_rect.top()), vec2(7.0, meter_rect.height()));
            right.painter().rect_filled(bar, CornerRadius::same(2), theme::DISPLAY_BG);
            let t = ((level + 48.0) / 48.0).clamp(0.0, 1.0);
            let fill = Rect::from_min_max(pos2(bar.left(), bar.bottom() - t * bar.height()), bar.max);
            right.painter().rect_filled(fill, CornerRadius::same(2), if *level > -1.0 { theme::WARN } else { theme::ACCENT });
        }
        let knob_param = if self.knob_output { &p.output } else { &p.input };
        right.add(|ui: &mut Ui| Knob::new(knob_param, setter, "").size(26.0).bipolar().color(theme::GOLD).show(ui));
        right.vertical(|ui| {
            ui.add_space(8.0);
            ui.label(egui::RichText::new(if self.knob_output { "Output" } else { "Input" }).size(10.5).color(theme::TEXT_DIM));
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 1.0;
                if icon(ui, "I", !self.knob_output, theme::GOLD, 18.0).on_hover_text("The knob sets the input gain: how hard the record is driven (more wear distortion)").clicked() {
                    self.knob_output = false;
                }
                if icon(ui, "O", self.knob_output, theme::GOLD, 18.0).on_hover_text("The knob sets the output gain").clicked() {
                    self.knob_output = true;
                }
            });
        });
    }

    /// Left: decade, the record, and the playback controls.
    fn turntable(&mut self, ui: &mut Ui, rect: Rect, setter: &ParamSetter, p: &ShellacParams) {
        panel(ui, rect);
        title(ui, pos2(rect.left() + 14.0, rect.top() + 18.0), "Decade");
        let mut decades = row(ui, Rect::from_min_size(pos2(rect.left() + 70.0, rect.top() + 6.0), vec2(rect.width() - 80.0, 24.0)));
        segmented(&mut decades, setter, &p.decade, &all_values::<Decade>(), theme::GOLD);

        let controls_h = 96.0;
        let deck = Rect::from_min_max(pos2(rect.left() + 10.0, rect.top() + 38.0), pos2(rect.right() - 10.0, rect.bottom() - controls_h));
        self.record(ui, deck, p);

        // RPM, Spindown, Lo-fi, Wear
        let (top, bottom) = (rect.bottom() - controls_h, rect.bottom() - 4.0);
        let mut rpm = ui.new_child(UiBuilder::new().max_rect(Rect::from_min_max(pos2(rect.left() + 14.0, top + 10.0), pos2(rect.left() + 170.0, bottom))).layout(Layout::top_down(Align::Min)));
        rpm.label(egui::RichText::new("RPM").size(10.5).color(theme::TEXT_DIM));
        segmented(&mut rpm, setter, &p.rpm, &all_values::<Rpm>(), theme::ACCENT);
        rpm.label(egui::RichText::new("Sets how often warp, crackle and\nscratches come around, not the pitch").size(9.5).color(theme::TEXT_FAINT));
        let mut mid = row(ui, Rect::from_min_max(pos2(rect.left() + 180.0, top + 20.0), pos2(rect.right() - 90.0, top + 56.0)));
        param_toggle(&mut mid, setter, &p.spindown, "Spindown", theme::VIOLET).on_hover_text("Spindown: the platter slows to a stop (and spins back up when you switch it off)");
        mid.add_space(6.0);
        param_toggle(&mut mid, setter, &p.lofi, "Lo-fi", theme::VIOLET).on_hover_text("Lo-fi: the record sampled through a vintage 12-bit, 26 kHz sampler");
        let mut wear = ui.new_child(UiBuilder::new().max_rect(Rect::from_min_max(pos2(rect.right() - 86.0, top + 6.0), pos2(rect.right() - 8.0, bottom))).layout(Layout::top_down(Align::Center)));
        wear.add(|ui: &mut Ui| Knob::new(&p.wear, setter, "Wear").size(40.0).color(theme::GOLD).show(ui))
            .on_hover_text("Wear: treble loss and groove distortion; drive the input for more distortion");
    }

    /// The turntable display.
    fn record(&self, ui: &mut Ui, rect: Rect, p: &ShellacParams) {
        let painter = ui.painter_at(rect);
        painter.rect_filled(rect, CornerRadius::same(6), theme::DISPLAY_BG);
        let phase = self.shared.phase.load(Ordering::Relaxed);
        let speed = self.shared.speed.load(Ordering::Relaxed);
        let decade = p.decade.value() as usize;
        let wear = p.wear.value() * 0.01;
        let dust = p.dust.value() * 0.01;
        let scratch = p.scratch.value() * 0.01;
        let warp = p.warp.value() * 0.01;
        let model = p.warp_model.value() as usize;

        let r = (rect.height() * 0.5 - 14.0).min(rect.width() * 0.5 - 60.0);
        let c = pos2(rect.left() + r + 26.0, rect.center().y);
        // The platter, then the record (its edge lifts with the warp, turning with the record)
        painter.circle_filled(c, r + 8.0, theme::PANEL_HI);
        painter.circle_stroke(c, r + 8.0, Stroke::new(2.0, with_alpha(LABELS[decade], 0.7)));
        let turn = -phase * TAU;
        let edge: Vec<Pos2> = (0..96)
            .map(|i| {
                let a = i as f32 / 96.0;
                let lift = warp * 4.0 * nucleon_dsp_shape(model, a);
                c + Vec2::angled(a * TAU + turn) * (r + lift)
            })
            .collect();
        painter.add(Shape::convex_polygon(edge, Color32::from_rgb(0x06, 0x07, 0x0a), Stroke::new(1.0, Color32::from_rgb(0x20, 0x24, 0x2e))));
        // Grooves: fainter with wear
        let groove = theme::mix(Color32::from_rgb(0x26, 0x2b, 0x36), Color32::from_rgb(0x12, 0x14, 0x1a), wear);
        let mut gr = r * 0.4;
        while gr < r - 3.0 {
            painter.circle_stroke(c, gr, Stroke::new(0.6, groove));
            gr += 3.2;
        }
        // A static sheen, as from a lamp above the deck
        for (a, w) in [(-0.6f32, 0.35f32), (2.5, 0.25)] {
            let pts: Vec<Pos2> = std::iter::once(c).chain((0..=12).map(|i| c + Vec2::angled(a + w * (i as f32 / 12.0 - 0.5)) * (r - 4.0))).collect();
            painter.add(Shape::convex_polygon(pts, Color32::from_white_alpha(7), Stroke::NONE));
        }
        // Dust specks and scratches, turning with the record
        let hash = |i: u32| ((i as f32 * 12.9898).sin() * 43758.547).rem_euclid(1.0);
        let specks = (dust * 90.0) as u32;
        for i in 0..specks {
            let a = hash(i * 3 + 1) * TAU + turn;
            let d = r * (0.42 + 0.56 * hash(i * 3 + 2));
            painter.circle_filled(c + Vec2::angled(a) * d, 0.6 + hash(i * 3 + 3) * 1.1, Color32::from_white_alpha(70 + (hash(i * 7) * 100.0) as u8));
        }
        let marks = (scratch * 6.0).ceil() as u32;
        for i in 0..marks {
            let a = hash(i * 5 + 101) * TAU + turn;
            let d0 = r * (0.45 + 0.4 * hash(i * 5 + 102));
            let len = r * (0.08 + 0.12 * hash(i * 5 + 103));
            let dir = Vec2::angled(a + 0.9 + hash(i * 5 + 104));
            let p0 = c + Vec2::angled(a) * d0;
            painter.line_segment([p0, p0 + dir * len], Stroke::new(1.0, Color32::from_white_alpha(120)));
        }
        // The label
        painter.circle_filled(c, r * 0.32, LABELS[decade]);
        painter.circle_filled(c, r * 0.32 - 3.0, theme::mix(LABELS[decade], Color32::BLACK, 0.12));
        let text_pos = c + Vec2::angled(turn - TAU / 4.0) * r * 0.16;
        painter.text(text_pos, Align2::CENTER_CENTER, "SHELLAC", FontId::proportional((r * 0.07).max(8.0)), Color32::from_rgba_unmultiplied(20, 16, 12, 200));
        let mark = c + Vec2::angled(turn + TAU / 4.0) * r * 0.2;
        painter.circle_filled(mark, 2.5, Color32::from_rgba_unmultiplied(20, 16, 12, 160));
        painter.circle_filled(c, 3.0, theme::PANEL_HI);

        // The tonearm: pivot top right, the stylus on the outer grooves
        let pivot = pos2(c.x + r + 34.0, rect.top() + 34.0);
        let stylus = c + Vec2::angled(-0.35) * (r * 0.78);
        painter.circle_filled(pivot, 13.0, theme::PANEL_HI);
        painter.circle_stroke(pivot, 13.0, Stroke::new(1.0, theme::GRID_STRONG));
        let elbow = pos2(pivot.x + 4.0, stylus.y - r * 0.15);
        painter.line_segment([pivot, elbow], Stroke::new(4.0, Color32::from_rgb(0x9a, 0xa4, 0xb6)));
        painter.line_segment([elbow, stylus], Stroke::new(4.0, Color32::from_rgb(0x9a, 0xa4, 0xb6)));
        let head = Rect::from_center_size(stylus, vec2(18.0, 10.0));
        painter.rect_filled(head, CornerRadius::same(2), Color32::from_rgb(0xc8, 0xcf, 0xdc));
        painter.circle_filled(pivot, 5.0, theme::GOLD);

        // Readouts
        let info_x = rect.right() - 12.0;
        let rpm = p.rpm.value().value() * speed;
        let state = if speed <= 0.0 { "stopped".to_owned() } else if speed < 1.0 { format!("{rpm:.1} rpm") } else { format!("{} rpm", p.rpm.to_string()) };
        painter.text(pos2(info_x, rect.bottom() - 30.0), Align2::RIGHT_CENTER, &state, FontId::proportional(12.0), if speed < 1.0 { theme::VIOLET } else { theme::TEXT_DIM });
        painter.text(pos2(info_x, rect.bottom() - 14.0), Align2::RIGHT_CENTER, &format!("{} player", p.decade.to_string()), FontId::proportional(11.0), theme::TEXT_FAINT);
    }

    /// Right: noise, dust, scratches and warp.
    fn surface(&mut self, ui: &mut Ui, rect: Rect, setter: &ParamSetter, p: &ShellacParams) {
        panel(ui, rect);
        title(ui, pos2(rect.left() + 14.0, rect.top() + 18.0), "Noise");
        let top = Rect::from_min_max(pos2(rect.left() + 10.0, rect.top() + 28.0), pos2(rect.right() - 10.0, rect.top() + 130.0));
        let mut r = ui.new_child(UiBuilder::new().max_rect(top).layout(Layout::left_to_right(Align::Center).with_main_justify(false)));
        let w = top.width() / 2.0;
        for (param, label, color, tip) in [
            (&p.mechanical, "Mechanical", theme::GOLD, "Mechanical noise: turntable rumble and a soft platter tick once a rotation. Best used lightly, for quiet parts that don't sound digitally silent"),
            (&p.electrical, "Electrical", theme::VIOLET, "Electrical noise: 60 Hz mains hum and preamp hiss. Best used lightly"),
        ] {
            r.allocate_ui_with_layout(vec2(w, top.height()), Layout::top_down(Align::Center), |ui| {
                ui.add(|ui: &mut Ui| Knob::new(param, setter, label).size(54.0).color(color).show(ui)).on_hover_text(tip);
            });
        }
        ui.painter().hline(rect.x_range().shrink(14.0), top.bottom() + 6.0, Stroke::new(1.0, theme::GRID));

        // Dust, Scratch and Warp: amount sliders, with gain and model knobs below
        let lanes = Rect::from_min_max(pos2(rect.left() + 10.0, top.bottom() + 14.0), pos2(rect.right() - 10.0, rect.bottom() - 8.0));
        let lw = lanes.width() / 3.0;
        let lanes_def: [(&str, &FloatParam, &str, Color32); 3] = [
            ("Dust", &p.dust, "Dust amount: random crackle and pops. Their speed follows the RPM", theme::GOLD),
            ("Scratch", &p.scratch, "Scratch amount: how many scratches the record has. Each pops once a rotation for a few rotations", theme::WARN),
            ("Warp", &p.warp, "Warp amount: how deep the warp is, a pitch wobble once a rotation in the shape set by Model", theme::ACCENT),
        ];
        for (k, &(label, amount, tip, color)) in lanes_def.iter().enumerate() {
            let lane = Rect::from_min_size(pos2(lanes.left() + k as f32 * lw, lanes.top()), vec2(lw, lanes.height()));
            ui.painter().text(pos2(lane.center().x, lane.top() + 6.0), Align2::CENTER_CENTER, label, FontId::proportional(11.0), theme::TEXT_DIM);
            let slider_h = lanes.height() - 120.0;
            let mut s = ui.new_child(UiBuilder::new().max_rect(Rect::from_min_size(pos2(lane.center().x - 20.0, lane.top() + 16.0), vec2(40.0, slider_h))).layout(Layout::top_down(Align::Center)));
            vslider(&mut s, setter, amount, vec2(36.0, slider_h), color).on_hover_text(tip);
            let mut k_ui = ui.new_child(UiBuilder::new().max_rect(Rect::from_min_max(pos2(lane.left(), lane.top() + 20.0 + slider_h), lane.max)).layout(Layout::top_down(Align::Center)));
            match k {
                0 => {
                    k_ui.add(|ui: &mut Ui| Knob::new(&p.dust_gain, setter, "Gain").size(34.0).color(color).bipolar().enabled(p.dust.value() > 0.0).show(ui)).on_hover_text("Dust gain: the level of the crackle");
                }
                1 => {
                    k_ui.add(|ui: &mut Ui| Knob::new(&p.scratch_gain, setter, "Gain").size(34.0).color(color).bipolar().enabled(p.scratch.value() > 0.0).show(ui)).on_hover_text("Scratch gain: the level of the scratches");
                }
                _ => {
                    k_ui.add(|ui: &mut Ui| Knob::new(&p.warp_model, setter, "Model").size(34.0).color(color).show(ui))
                        .on_hover_text("Warp model: Bowl (warped all the way around), Saddle (two dips a rotation), Edge (one bent corner), Dimple (a small dent), Ripple (a wavy edge)");
                }
            }
        }
    }
}

/// The warp shapes, for drawing the record's edge.
fn nucleon_dsp_shape(model: usize, phase: f32) -> f32 {
    nucleon_dsp::vinyl::warp_shape(model, phase)
}
