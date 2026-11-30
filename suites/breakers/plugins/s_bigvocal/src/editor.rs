//! The S-BigVocal front panel: a retro-futurist brass machine on a riveted iron plate. At the
//! top, two brass "goggle" meters with ivory faces, the sensitivity bulb on the bridge between
//! them, the copper meter selector (left) and the bypass jewel (right). Input and Output hang
//! either side of the machine ring as big knurled knobs. The bronze tone plate holds LoCut, the
//! Lows / Presence / Air levers, HiCut and the MidDip slide. Below it: the dynamics (De-Esser,
//! the Compress valve wheel, the Focus switch and its amount), Mix and the nameplate, and the
//! saturation pistons (Tube, Solid State) with their LoCut and HiCut.
//!
//! The background gears turn while the compressor and de-esser work.

use crate::params::{FocusMode, MeterMode, SBigVocalParams};
use crate::Shared;
use breakers_kit::controls::{led, value_tip, Needle};
use breakers_kit::panel::keep_aspect;
use breakers_kit::session as ss;
use breakers_kit::{toolbar, Panel};
use craft_gui::history::History as UndoHistory;
use craft_gui::presets::PresetBrowser;
use craft_gui::theme;
use egui::epaint::TextShape;
use egui::{pos2, vec2, Align2, Color32, CornerRadius, FontId, Mesh, Painter, Pos2, Rect, Response, Sense, Shape, Stroke, StrokeKind, Ui, Vec2};
use nice_plug::context::gui::GuiContext;
use nice_plug::prelude::*;
use nice_plug_egui::resizable_window::ResizableWindow;
use nice_plug_egui::{create_egui_editor, EguiEditor, EguiEditorState, EguiNiceSettings, NiceEguiApp};
use std::f32::consts::{FRAC_PI_2, PI, TAU};
use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::time::{Duration, Instant};

const DESIGN: Vec2 = vec2(900.0, 640.0);
const TOOLBAR: f32 = 30.0;

const IRON_TOP: Color32 = Color32::from_rgb(46, 39, 33);
const IRON_BOTTOM: Color32 = Color32::from_rgb(20, 17, 15);
const BRASS: Color32 = Color32::from_rgb(184, 142, 74);
const BRASS_LIGHT: Color32 = Color32::from_rgb(240, 208, 136);
const BRASS_DARK: Color32 = Color32::from_rgb(92, 66, 30);
const COPPER: Color32 = Color32::from_rgb(178, 96, 54);
const COPPER_LIGHT: Color32 = Color32::from_rgb(232, 150, 100);
const COPPER_DARK: Color32 = Color32::from_rgb(86, 40, 20);
const BRONZE_TOP: Color32 = Color32::from_rgb(78, 62, 44);
const BRONZE_BOTTOM: Color32 = Color32::from_rgb(42, 33, 24);
const VERDIGRIS: Color32 = Color32::from_rgb(78, 132, 116);
const STEEL_BLUE: Color32 = Color32::from_rgb(78, 104, 132);
const IVORY: Color32 = Color32::from_rgb(238, 228, 200);
const IVORY_EDGE: Color32 = Color32::from_rgb(196, 180, 144);
const INK: Color32 = Color32::from_rgb(44, 30, 16);
/// Engraved labels on brass and bronze.
const ENGRAVE: Color32 = Color32::from_rgb(236, 214, 164);
const ENGRAVE_DIM: Color32 = Color32::from_rgb(170, 146, 104);
const NEEDLE_RED: Color32 = Color32::from_rgb(184, 30, 22);

/// Knob sweep: 270 degrees with the gap at the bottom.
const SWEEP: f32 = 1.5 * PI;
const START: f32 = 0.75 * PI;

/// The meters' scale: 30 dB down to 0.
const METER_RANGE: f32 = 30.0;
/// The goggles' centers.
const GOGGLES: [(f32, f32); 2] = [(360.0, 140.0), (540.0, 140.0)];

pub fn default_state() -> Arc<EguiEditorState> {
    craft_gui::window::editor_state(DESIGN, TOOLBAR)
}

pub fn create(params: Arc<SBigVocalParams>, shared: Arc<Shared>, state: Arc<EguiEditorState>) -> Option<EguiEditor<SBigVocalEditor>> {
    let mut hint = ResizeHint::default();
    hint.can_resize = true;
    hint.can_resize_horizontally = true;
    hint.can_resize_vertically = true;
    let repaint = shared.repaint.clone();
    let undo = UndoHistory::new(params.as_ref());
    create_egui_editor(
        state,
        repaint,
        EguiNiceSettings::new().with_tile("S-BigVocal").with_resize_hint(hint),
        SBigVocalEditor {
            params,
            shared,
            gui: None,
            undo,
            presets: PresetBrowser::new(crate::factory::PLUGIN, env!("CARGO_PKG_VERSION"), crate::factory::FACTORY, crate::factory::NOT_IN_PRESETS),
            input: [-150.0; 2],
            output: [-150.0; 2],
            input_clip: [false; 2],
            output_clip: [false; 2],
            sens: -150.0,
            comp_gr: 0.0,
            deess_gr: 0.0,
            needles: [Needle::vu(), Needle::vu()],
            gear_angle: 0.0,
            last_frame: Instant::now(),
        },
    )
}

pub struct SBigVocalEditor {
    params: Arc<SBigVocalParams>,
    shared: Arc<Shared>,
    gui: Option<GuiContext>,
    undo: UndoHistory,
    presets: PresetBrowser,
    /// Levels with fall-back (dB) and the latched clip lights.
    input: [f32; 2],
    output: [f32; 2],
    input_clip: [bool; 2],
    output_clip: [bool; 2],
    /// The level the sensitivity bulb judges (peak, slow fall-back).
    sens: f32,
    comp_gr: f32,
    deess_gr: f32,
    needles: [Needle; 2],
    gear_angle: f32,
    last_frame: Instant,
}

impl NiceEguiApp for SBigVocalEditor {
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
        let s = &self.shared;
        let to_db = |v: f32| 20.0 * (v + 1e-9).log10();
        for c in 0..2 {
            let i = to_db(s.input_peak[c].swap(0.0, Ordering::Relaxed));
            self.input[c] = i.max(self.input[c] - 20.0 * dt);
            self.input_clip[c] |= i > -0.01;
            let o = to_db(s.output_peak[c].swap(0.0, Ordering::Relaxed));
            self.output[c] = o.max(self.output[c] - 20.0 * dt);
            self.output_clip[c] |= o > -0.01;
        }
        let peak = self.input[0].max(self.input[1]);
        self.sens = peak.max(self.sens - 8.0 * dt);
        let g = s.comp_gr.swap(0.0, Ordering::Relaxed);
        self.comp_gr = g.max(self.comp_gr - 20.0 * dt);
        let d = s.deess_gr.swap(0.0, Ordering::Relaxed);
        self.deess_gr = d.max(self.deess_gr - 20.0 * dt);
        self.gear_angle = (self.gear_angle + dt * 0.04 * (self.comp_gr + self.deess_gr)) % TAU;

        // The needles: levels as dB below full scale, reduction as dB of reduction
        let mode = self.params.meter.value();
        for (c, needle) in self.needles.iter_mut().enumerate() {
            let value = match mode {
                MeterMode::Input => self.input[c],
                MeterMode::Output => self.output[c],
                MeterMode::Reduction => -self.comp_gr,
                MeterMode::DeEss => -self.deess_gr,
            };
            needle.update(((value + METER_RANGE) / METER_RANGE).clamp(0.0, 1.0), dt);
        }
        let moving = self.needles.iter().any(|n| n.position() > 0.001);
        let active = moving || self.input.iter().chain(&self.output).any(|v| *v > -100.0) || self.comp_gr > 0.01 || self.deess_gr > 0.01;

        let params = self.params.clone();
        ResizableWindow::new("s_bigvocal").min_size(DESIGN * 0.55 + vec2(0.0, TOOLBAR)).show(ui, |ui| {
            let setter = gui.param_setter();
            let full = ui.max_rect();
            let bar = Rect::from_min_max(full.min, pos2(full.max.x, full.min.y + TOOLBAR));
            let area = Rect::from_min_max(pos2(full.min.x, bar.max.y), full.max);
            toolbar::show(ui, bar, &mut self.undo, &mut self.presets, &gui, params.as_ref());
            let panel = Panel::fit(area, DESIGN);
            ui.painter().rect_filled(area, 0.0, Color32::from_gray(10));
            self.panel(ui, &panel, &setter, &params);
            toolbar::track_undo(ui, &mut self.undo);
        });
        keep_aspect(ui, DESIGN, TOOLBAR);
        if active || self.undo.is_pending() {
            ui.ctx().request_repaint_after(Duration::from_millis(16));
        }
    }
}

// --- Painting helpers (design units go through the panel) --------------------------------------

fn mix_color(a: Color32, b: Color32, t: f32) -> Color32 {
    let t = t.clamp(0.0, 1.0);
    let m = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
    Color32::from_rgba_unmultiplied(m(a.r(), b.r()), m(a.g(), b.g()), m(a.b(), b.b()), m(a.a(), b.a()))
}

/// A disc shaded from `top` to `bottom` (screen units).
fn shaded_disc(painter: &Painter, c: Pos2, r: f32, top: Color32, bottom: Color32) {
    let mut mesh = Mesh::default();
    mesh.colored_vertex(c, mix_color(top, bottom, 0.5));
    let n = 48;
    for i in 0..=n {
        let d = Vec2::angled(i as f32 / n as f32 * TAU);
        mesh.colored_vertex(c + d * r, mix_color(top, bottom, 0.5 + 0.5 * d.y));
    }
    for i in 0..n {
        mesh.add_triangle(0, i + 1, i + 2);
    }
    painter.add(Shape::mesh(mesh));
}

/// Turned metal: a disc whose brightness follows the angle, like light on a lathe-turned top.
fn turned_disc(painter: &Painter, c: Pos2, r: f32, base: Color32, light: Color32, dark: Color32) {
    let mut mesh = Mesh::default();
    mesh.colored_vertex(c, base);
    let n = 64;
    let shade = |a: f32| {
        let k = (2.0 * (a + 0.7)).cos();
        if k > 0.0 { mix_color(base, light, k * 0.8) } else { mix_color(base, dark, -k * 0.55) }
    };
    for i in 0..=n {
        let a = i as f32 / n as f32 * TAU;
        mesh.colored_vertex(c + Vec2::angled(a) * r, shade(a));
    }
    for i in 0..n {
        mesh.add_triangle(0, i + 1, i + 2);
    }
    painter.add(Shape::mesh(mesh));
}

/// An annulus shaded from `top` to `bottom`.
fn ring(painter: &Painter, c: Pos2, r0: f32, r1: f32, top: Color32, bottom: Color32) {
    let mut mesh = Mesh::default();
    let n = 72;
    for i in 0..=n {
        let d = Vec2::angled(i as f32 / n as f32 * TAU);
        let col = mix_color(top, bottom, 0.5 + 0.5 * d.y);
        mesh.colored_vertex(c + d * r0, col);
        mesh.colored_vertex(c + d * r1, col);
    }
    for i in 0..n as u32 {
        let k = 2 * i;
        mesh.add_triangle(k, k + 1, k + 2);
        mesh.add_triangle(k + 1, k + 3, k + 2);
    }
    painter.add(Shape::mesh(mesh));
}

/// A domed rivet (screen units).
fn rivet(painter: &Painter, p: Pos2, r: f32) {
    painter.circle_filled(p + vec2(r * 0.25, r * 0.35), r * 1.1, Color32::from_black_alpha(110));
    shaded_disc(painter, p, r, BRASS_LIGHT, BRASS_DARK);
    painter.circle_filled(p - vec2(r * 0.3, r * 0.35), r * 0.35, Color32::from_white_alpha(90));
}

/// A gear: body, teeth, spokes cut out and a hub (screen units).
#[allow(clippy::too_many_arguments)]
fn gear(painter: &Painter, c: Pos2, r: f32, teeth: usize, angle: f32, body: Color32, edge: Color32, hole: Color32) {
    let tooth = r * 0.16;
    for i in 0..teeth {
        let a = angle + i as f32 / teeth as f32 * TAU;
        let half = PI / teeth as f32 * 0.5;
        let pts = vec![
            c + Vec2::angled(a - half * 1.15) * (r - 1.0),
            c + Vec2::angled(a - half * 0.7) * (r + tooth),
            c + Vec2::angled(a + half * 0.7) * (r + tooth),
            c + Vec2::angled(a + half * 1.15) * (r - 1.0),
        ];
        painter.add(Shape::convex_polygon(pts, body, Stroke::new(r * 0.012, edge)));
    }
    painter.circle_filled(c, r, body);
    painter.circle_stroke(c, r * 0.97, Stroke::new(r * 0.02, edge));
    painter.circle_stroke(c, r * 0.78, Stroke::new(r * 0.03, edge));
    // Lightening holes between the spokes
    for i in 0..5 {
        let a = angle + (i as f32 + 0.5) / 5.0 * TAU;
        painter.circle_filled(c + Vec2::angled(a) * r * 0.5, r * 0.19, hole);
        painter.circle_stroke(c + Vec2::angled(a) * r * 0.5, r * 0.19, Stroke::new(r * 0.02, edge));
    }
    painter.circle_filled(c, r * 0.2, edge);
    painter.circle_filled(c, r * 0.09, hole);
}

/// A pipe between two screen points: a dark body, a mid band and a highlight.
fn pipe(painter: &Painter, a: Pos2, b: Pos2, w: f32, base: Color32, light: Color32, dark: Color32) {
    let n = (b - a).normalized().rot90();
    painter.line_segment([a, b], Stroke::new(w, dark));
    painter.line_segment([a - n * w * 0.08, b - n * w * 0.08], Stroke::new(w * 0.7, base));
    painter.line_segment([a - n * w * 0.22, b - n * w * 0.22], Stroke::new(w * 0.18, light));
}

/// Text along an arc around `c` (screen units), centered on `angle`. Reads left to right on the
/// top of the arc, or along the bottom when `bottom` is set.
#[allow(clippy::too_many_arguments)]
fn arc_text(painter: &Painter, c: Pos2, radius: f32, angle: f32, text: &str, font: FontId, color: Color32, bottom: bool) {
    let galleys: Vec<_> = text.chars().map(|ch| painter.layout_no_wrap(ch.to_string(), font.clone(), color)).collect();
    let spacing = font.size * 0.08;
    let total: f32 = galleys.iter().map(|g| g.size().x + spacing).sum::<f32>() - spacing;
    let dir = if bottom { -1.0 } else { 1.0 };
    let mut a = angle - dir * total / radius / 2.0;
    for g in galleys {
        let w = g.size().x;
        let mid = a + dir * w / 2.0 / radius;
        let rot = mid + dir * FRAC_PI_2;
        let p = c + Vec2::angled(mid) * radius;
        let half = vec2(w / 2.0, g.size().y / 2.0);
        let (s, co) = rot.sin_cos();
        let offset = vec2(half.x * co - half.y * s, half.x * s + half.y * co);
        painter.add(TextShape::new(p - offset, g, color).with_angle(rot));
        a += dir * (w + spacing) / radius;
    }
}

/// Engraved text: a dark cut under light ink (design units).
fn engraved(painter: &Painter, panel: &Panel, x: f32, y: f32, text: &str, size: f32, color: Color32) {
    panel.text(painter, x + 0.7, y + 0.9, Align2::CENTER_CENTER, text, panel.font(size), Color32::from_black_alpha(170));
    panel.text(painter, x, y, Align2::CENTER_CENTER, text, panel.font(size), color);
}

fn knob_angle(norm: f32) -> f32 {
    START + norm.clamp(0.0, 1.0) * SWEEP
}

/// Scale ticks around a knob and the end labels (design units).
#[allow(clippy::too_many_arguments)]
fn knob_scale(painter: &Painter, panel: &Panel, x: f32, y: f32, r: f32, ticks: usize, min: &str, max: &str, color: Color32) {
    let c = panel.pos(x, y);
    for i in 0..=ticks {
        let a = knob_angle(i as f32 / ticks as f32);
        let major = i == 0 || i == ticks || (ticks >= 10 && i % (ticks / 2) == 0);
        let (r0, r1) = if major { (r + 4.0, r + 10.0) } else { (r + 5.0, r + 8.0) };
        painter.line_segment([c + Vec2::angled(a) * panel.len(r0), c + Vec2::angled(a) * panel.len(r1)], Stroke::new(panel.len(if major { 1.4 } else { 0.9 }), color));
    }
    let font = panel.font((r * 0.42).clamp(7.5, 10.0));
    for (text, norm) in [(min, 0.0), (max, 1.0)] {
        if !text.is_empty() {
            let p = c + Vec2::angled(knob_angle(norm)) * panel.len(r + 17.0);
            painter.text(p, Align2::CENTER_CENTER, text, font.clone(), color);
        }
    }
}

/// A continuous control's interaction (vertical drag, wheel, Ctrl+click, double-click to type)
/// on a round footprint; returns the response and the normalized value.
#[allow(clippy::too_many_arguments)]
fn knob_input(ui: &mut Ui, panel: &Panel, setter: &ParamSetter, p: &FloatParam, x: f32, y: f32, r: f32, tip: &str) -> (Response, f32) {
    let rect = Rect::from_center_size(panel.pos(x, y), Vec2::splat(panel.len(r * 2.3)));
    let resp = ui.allocate_rect(rect, Sense::click_and_drag()).on_hover_text(tip);
    ss::drive_linked(ui, &resp, &[p], setter, 220.0);
    value_tip(ui, &resp, p);
    (resp, p.unmodulated_normalized_value())
}

/// The knurled brass knob (Input, Output, the filters).
fn brass_knob(painter: &Painter, c: Pos2, r: f32, angle: f32, hovered: bool) {
    painter.circle_filled(c + vec2(r * 0.08, r * 0.16), r * 1.04, Color32::from_black_alpha(130));
    // Knurled skirt
    painter.circle_filled(c, r, BRASS_DARK);
    let n = (r * 1.4) as usize;
    for i in 0..n {
        let d = Vec2::angled(angle + i as f32 / n as f32 * TAU);
        let shade = mix_color(BRASS_DARK, BRASS_LIGHT, 0.5 + 0.5 * (-d.y * 0.7 - d.x * 0.3));
        painter.line_segment([c + d * r * 0.8, c + d * r * 0.99], Stroke::new((r * 0.06).max(1.0), shade));
    }
    let cap = r * 0.74;
    turned_disc(painter, c, cap, if hovered { mix_color(BRASS, BRASS_LIGHT, 0.2) } else { BRASS }, BRASS_LIGHT, BRASS_DARK);
    painter.circle_stroke(c, cap, Stroke::new((r * 0.04).max(0.8), BRASS_DARK));
    // Engraved pointer and a polished dot
    let d = Vec2::angled(angle);
    painter.line_segment([c + d * cap * 0.25, c + d * cap * 0.95], Stroke::new((r * 0.09).max(1.4), INK));
    painter.circle_filled(c + d * r * 0.9, (r * 0.07).max(1.2), IVORY);
}

/// A bone lever on a brass hub (the EQ).
fn lever_knob(painter: &Painter, c: Pos2, r: f32, angle: f32, hovered: bool) {
    painter.circle_filled(c + vec2(r * 0.1, r * 0.2), r * 0.62, Color32::from_black_alpha(120));
    shaded_disc(painter, c, r * 0.6, BRASS_LIGHT, BRASS_DARK);
    let d = Vec2::angled(angle);
    let n = d.rot90();
    let tip = c + d * r * 1.12;
    let tail = c - d * r * 0.55;
    let body = if hovered { Color32::from_rgb(250, 242, 220) } else { IVORY };
    let pts = vec![tip, c + n * r * 0.34 + d * r * 0.1, tail + n * r * 0.2, tail - n * r * 0.2, c - n * r * 0.34 + d * r * 0.1];
    let shadow: Vec<Pos2> = pts.iter().map(|p| *p + vec2(r * 0.08, r * 0.14)).collect();
    painter.add(Shape::convex_polygon(shadow, Color32::from_black_alpha(100), Stroke::NONE));
    painter.add(Shape::convex_polygon(pts, body, Stroke::new((r * 0.05).max(0.8), IVORY_EDGE)));
    painter.line_segment([c + d * r * 0.2, tip - d * r * 0.12], Stroke::new((r * 0.07).max(1.0), INK));
    painter.circle_filled(c, r * 0.16, BRASS_DARK);
    painter.circle_filled(c - vec2(r * 0.04, r * 0.05), r * 0.08, BRASS_LIGHT);
}

/// The valve wheel (Compress): a rim, five spokes and a handle that points at the value.
fn valve_wheel(painter: &Painter, c: Pos2, r: f32, angle: f32, hovered: bool) {
    painter.circle_filled(c + vec2(r * 0.06, r * 0.12), r * 1.02, Color32::from_black_alpha(120));
    let light = if hovered { Color32::from_rgb(255, 228, 160) } else { BRASS_LIGHT };
    for i in 0..5 {
        let d = Vec2::angled(angle + i as f32 / 5.0 * TAU);
        painter.line_segment([c, c + d * r * 0.86], Stroke::new(r * 0.13, BRASS_DARK));
        painter.line_segment([c - d.rot90() * r * 0.015, c + d * r * 0.86 - d.rot90() * r * 0.015], Stroke::new(r * 0.07, BRASS));
    }
    ring(painter, c, r * 0.8, r, light, BRASS_DARK);
    painter.circle_stroke(c, r * 0.9, Stroke::new(r * 0.025, Color32::from_white_alpha(50)));
    turned_disc(painter, c, r * 0.28, BRASS, light, BRASS_DARK);
    painter.circle_filled(c, r * 0.1, BRASS_DARK);
    // The handle on the rim
    let h = c + Vec2::angled(angle) * r * 0.9;
    painter.circle_filled(h + vec2(r * 0.03, r * 0.06), r * 0.15, Color32::from_black_alpha(120));
    shaded_disc(painter, h, r * 0.14, Color32::from_rgb(120, 40, 30), Color32::from_rgb(50, 14, 10));
    painter.circle_filled(h - vec2(r * 0.04, r * 0.05), r * 0.05, Color32::from_white_alpha(110));
}

impl SBigVocalEditor {
    fn panel(&mut self, ui: &mut Ui, panel: &Panel, setter: &ParamSetter, p: &SBigVocalParams) {
        let painter = ui.painter_at(panel.rect);
        self.backplate(&painter, panel);
        self.goggles(ui, panel, &painter, p);
        self.meter_selector(ui, panel, &painter, setter, p);
        self.bypass(ui, panel, &painter, setter, p);
        self.input_output(ui, panel, &painter, setter, p);
        self.tone_plate(ui, panel, &painter, setter, p);
        self.dynamics(ui, panel, &painter, setter, p);
        self.saturation(ui, panel, &painter, setter, p);
        self.nameplate(ui, panel, &painter, setter, p);
    }

    /// The iron plate, gears, pipes and the machine ring.
    fn backplate(&self, painter: &Painter, panel: &Panel) {
        let r = panel.rect;
        painter.add(breakers_kit::panel::vertical_gradient(r, IRON_TOP, IRON_BOTTOM));
        // Plate seams and rivet rows
        for y in [18.0, 622.0] {
            panel.line(painter, (0.0, y + 8.0), (900.0, y + 8.0), 1.2, Color32::from_black_alpha(120));
            for i in 0..30 {
                rivet(painter, panel.pos(15.0 + i as f32 * 30.0, y), panel.len(3.2));
            }
        }
        // Background gears, dark and quiet; they turn with the gain reduction
        let a = self.gear_angle;
        let body = Color32::from_rgb(52, 42, 32);
        let edge = Color32::from_rgb(82, 66, 46);
        let hole = Color32::from_rgb(22, 18, 15);
        gear(painter, panel.pos(90.0, 560.0), panel.len(96.0), 22, a, body, edge, hole);
        gear(painter, panel.pos(205.0, 640.0), panel.len(50.0), 12, -a * 1.84 + 0.1, body, edge, hole);
        gear(painter, panel.pos(820.0, 580.0), panel.len(74.0), 18, -a * 1.2, body, edge, hole);
        gear(painter, panel.pos(840.0, 455.0), panel.len(40.0), 10, a * 2.2, body, edge, hole);
        gear(painter, panel.pos(60.0, 160.0), panel.len(44.0), 11, -a * 1.5, body, edge, hole);

        // Pipes from the side gauges into the machine
        let pw = panel.len(14.0);
        pipe(painter, panel.pos(0.0, 214.0), panel.pos(70.0, 214.0), pw, COPPER, COPPER_LIGHT, COPPER_DARK);
        pipe(painter, panel.pos(165.0, 360.0), panel.pos(230.0, 360.0), pw, COPPER, COPPER_LIGHT, COPPER_DARK);
        pipe(painter, panel.pos(830.0, 214.0), panel.pos(900.0, 214.0), pw, COPPER, COPPER_LIGHT, COPPER_DARK);
        pipe(painter, panel.pos(670.0, 360.0), panel.pos(735.0, 360.0), pw, COPPER, COPPER_LIGHT, COPPER_DARK);
        for (x, y) in [(70.0, 214.0), (830.0, 214.0), (165.0, 360.0), (735.0, 360.0)] {
            let c = panel.pos(x, y);
            painter.rect_filled(Rect::from_center_size(c, vec2(panel.len(10.0), panel.len(20.0))), CornerRadius::same(panel.len(2.0) as u8), BRASS_DARK);
            painter.rect_filled(Rect::from_center_size(c - vec2(panel.len(1.0), panel.len(1.0)), vec2(panel.len(6.0), panel.len(18.0))), CornerRadius::same(panel.len(2.0) as u8), BRASS);
        }

        // The machine ring
        let c = panel.pos(450.0, 380.0);
        painter.circle_filled(c, panel.len(262.0), Color32::from_rgb(30, 25, 21));
        ring(painter, c, panel.len(248.0), panel.len(262.0), BRASS_LIGHT, BRASS_DARK);
        ring(painter, c, panel.len(240.0), panel.len(248.0), Color32::from_rgb(20, 16, 13), Color32::from_rgb(40, 32, 26));
        for i in 0..36 {
            let d = Vec2::angled(i as f32 / 36.0 * TAU);
            rivet(painter, c + d * panel.len(255.0), panel.len(2.8));
        }
        // Fine grid in the well, like a sieve plate
        let well = panel.len(238.0);
        for k in -11..=11 {
            let o = k as f32 * panel.len(21.0);
            let h = (well * well - o * o).max(0.0).sqrt();
            let col = Color32::from_white_alpha(7);
            painter.line_segment([c + vec2(o, -h), c + vec2(o, h)], Stroke::new(panel.len(0.8), col));
            painter.line_segment([c + vec2(-h, o), c + vec2(h, o)], Stroke::new(panel.len(0.8), col));
        }
    }

    /// The two meters, the bridge and the sensitivity bulb.
    fn goggles(&mut self, ui: &mut Ui, panel: &Panel, painter: &Painter, p: &SBigVocalParams) {
        let mode = p.meter.value();
        // The bridge between them
        let br = panel.rect(400.0, 116.0, 100.0, 34.0);
        painter.rect_filled(br.translate(vec2(0.0, panel.len(3.0))), CornerRadius::same(panel.len(8.0) as u8), Color32::from_black_alpha(120));
        painter.add(breakers_kit::panel::vertical_gradient(br, BRASS_LIGHT, BRASS_DARK));
        painter.rect_stroke(br, CornerRadius::same(panel.len(2.0) as u8), Stroke::new(panel.len(1.0), BRASS_DARK), StrokeKind::Inside);

        let (mode_text, tip) = match mode {
            MeterMode::Input => ("INPUT", "Input level after the Input control: 30 dB below full scale up to 0 dBFS"),
            MeterMode::Output => ("OUTPUT", "Output level: 30 dB below full scale up to 0 dBFS"),
            MeterMode::Reduction => ("GAIN RED.", "Compressor gain reduction: 0 (right) to 30 dB (left)"),
            MeterMode::DeEss => ("DE-ESS", "De-esser reduction: 0 (right) to 30 dB (left)"),
        };
        let mono = false;
        for (k, (x, y)) in GOGGLES.iter().enumerate() {
            let c = panel.pos(*x, *y);
            // Bezel with rivets
            painter.circle_filled(c + vec2(panel.len(3.0), panel.len(6.0)), panel.len(84.0), Color32::from_black_alpha(140));
            ring(painter, c, panel.len(66.0), panel.len(82.0), BRASS_LIGHT, BRASS_DARK);
            ring(painter, c, panel.len(62.0), panel.len(67.0), BRASS_DARK, BRASS_LIGHT);
            for i in 0..10 {
                let d = Vec2::angled(i as f32 / 10.0 * TAU + 0.3);
                rivet(painter, c + d * panel.len(74.0), panel.len(2.6));
            }
            // Face
            shaded_disc(painter, c, panel.len(62.0), IVORY, IVORY_EDGE);
            let pivot = c + vec2(0.0, panel.len(26.0));
            let scale_r = panel.len(58.0);
            let a0 = -PI * 0.78;
            let a1 = -PI * 0.22;
            let angle_of = |pos: f32| a0 + (a1 - a0) * pos;
            // The hot zone (the last 5 dB) and the ticks
            let mut hot = Vec::new();
            for i in 0..=12 {
                hot.push(pivot + Vec2::angled(angle_of(25.0 / 30.0 + i as f32 / 12.0 * 5.0 / 30.0)) * (scale_r + panel.len(2.0)));
            }
            painter.add(Shape::line(hot, Stroke::new(panel.len(3.0), Color32::from_rgb(196, 60, 40))));
            for db in 0..=30 {
                let pos = db as f32 / 30.0;
                let d = Vec2::angled(angle_of(pos));
                let major = db % 5 == 0;
                let len = panel.len(if major { 8.0 } else { 4.5 });
                painter.line_segment([pivot + d * (scale_r - len), pivot + d * scale_r], Stroke::new(panel.len(if major { 1.3 } else { 0.8 }), INK));
                if major {
                    let label = format!("{}", 30 - db);
                    painter.text(pivot + d * (scale_r - panel.len(16.0)), Align2::CENTER_CENTER, label, panel.font(9.0), INK);
                }
            }
            painter.text(c + vec2(0.0, panel.len(4.0)), Align2::CENTER_CENTER, mode_text, panel.font(8.5), INK.gamma_multiply(0.8));
            let side = if mono { "" } else if k == 0 { "L" } else { "R" };
            painter.text(c + vec2(0.0, panel.len(-36.0)), Align2::CENTER_CENTER, side, panel.font(8.0), INK.gamma_multiply(0.6));
            // Needle
            let pos = self.needles[k].position().clamp(-0.03, 1.04);
            let d = Vec2::angled(angle_of(pos));
            painter.line_segment([pivot + vec2(panel.len(1.5), panel.len(2.0)), pivot + d * scale_r * 1.02 + vec2(panel.len(1.5), panel.len(2.0))], Stroke::new(panel.len(1.6), Color32::from_black_alpha(60)));
            painter.line_segment([pivot - d * panel.len(8.0), pivot + d * scale_r * 1.02], Stroke::new(panel.len(1.6), NEEDLE_RED));
            shaded_disc(painter, pivot, panel.len(7.0), BRASS_LIGHT, BRASS_DARK);
            // Clip light under the pivot
            let clip = match mode {
                MeterMode::Input => self.input_clip[k],
                _ => self.output_clip[k],
            };
            let lc = c + vec2(0.0, panel.len(46.0));
            led(painter, lc, panel.len(4.0), Color32::from_rgb(250, 50, 40), if clip { 1.0 } else { 0.0 });
            let clip_resp = ui.allocate_rect(Rect::from_center_size(lc, Vec2::splat(panel.len(14.0))), Sense::click()).on_hover_text("Clip light: lit when the level reached 0 dBFS. Click to reset");
            if clip_resp.clicked() {
                self.input_clip = [false; 2];
                self.output_clip = [false; 2];
            }
            // Glass: a soft reflection
            painter.add(Shape::line(
                (0..=16).map(|i| c + Vec2::angled(-PI * 0.95 + i as f32 / 16.0 * PI * 0.5) * panel.len(54.0)).collect(),
                Stroke::new(panel.len(5.0), Color32::from_white_alpha(40)),
            ));
            ui.allocate_rect(Rect::from_center_size(c - vec2(0.0, panel.len(12.0)), vec2(panel.len(110.0), panel.len(80.0))), Sense::hover()).on_hover_text(tip);
        }

        // The sensitivity bulb on top of the bridge: dark when the level is low, then green, yellow
        // (the sweet spot) and red (hot)
        let (color, level, state) = if self.sens >= -3.0 {
            (Color32::from_rgb(255, 60, 40), 1.0, "hot")
        } else if self.sens >= -10.0 {
            (Color32::from_rgb(255, 214, 60), 1.0, "sweet spot")
        } else if self.sens >= -20.0 {
            (Color32::from_rgb(110, 230, 90), 1.0, "green")
        } else {
            (Color32::from_rgb(110, 230, 90), 0.0, "low")
        };
        let bc = panel.pos(450.0, 82.0);
        painter.rect_filled(Rect::from_center_size(bc + vec2(0.0, panel.len(22.0)), vec2(panel.len(12.0), panel.len(26.0))), CornerRadius::same(2), BRASS_DARK);
        painter.circle_filled(bc + vec2(0.0, panel.len(2.0)), panel.len(17.0), Color32::from_black_alpha(120));
        ring(painter, bc, panel.len(12.0), panel.len(16.0), BRASS_LIGHT, BRASS_DARK);
        if level > 0.0 {
            painter.circle_filled(bc, panel.len(26.0), color.gamma_multiply(0.12));
            painter.circle_filled(bc, panel.len(18.0), color.gamma_multiply(0.18));
        }
        led(painter, bc, panel.len(9.5), color, level);
        painter.circle_filled(bc - vec2(panel.len(3.5), panel.len(4.0)), panel.len(2.5), Color32::from_white_alpha(150));
        arc_text(painter, bc, panel.len(22.0), -FRAC_PI_2, "SENSITIVITY", panel.font(7.5), ENGRAVE, false);
        ui.allocate_rect(Rect::from_center_size(bc, Vec2::splat(panel.len(34.0))), Sense::hover())
            .on_hover_text(format!("Sensitivity light: {state}. Turn Input up on the loudest part of the track until it lights green or yellow"));
    }

    /// The copper meter selector: IN, GR, D-S, OUT.
    fn meter_selector(&mut self, ui: &mut Ui, panel: &Panel, painter: &Painter, setter: &ParamSetter, p: &SBigVocalParams) {
        let (x, y) = (150.0, 108.0);
        let c = panel.pos(x, y);
        painter.circle_filled(c + vec2(panel.len(3.0), panel.len(5.0)), panel.len(62.0), Color32::from_black_alpha(120));
        ring(painter, c, panel.len(30.0), panel.len(60.0), COPPER_LIGHT, COPPER_DARK);
        ring(painter, c, panel.len(58.0), panel.len(61.0), COPPER_DARK, COPPER_LIGHT);
        for i in 0..8 {
            rivet(painter, c + Vec2::angled(i as f32 / 8.0 * TAU + 0.2) * panel.len(54.0), panel.len(2.2));
        }
        let positions = [(MeterMode::Input, "IN", -0.92 * PI), (MeterMode::Reduction, "GR", -0.64 * PI), (MeterMode::DeEss, "D-S", -0.36 * PI), (MeterMode::Output, "OUT", -0.08 * PI)];
        let current = p.meter.value();
        let mut angle = positions[0].2;
        for (mode, label, a) in positions {
            let lp = c + Vec2::angled(a) * panel.len(44.0);
            let lit = mode == current;
            if lit {
                angle = a;
            }
            let rect = Rect::from_center_size(lp, vec2(panel.len(26.0), panel.len(16.0)));
            let resp = ui.allocate_rect(rect, Sense::click());
            let color = if lit { Color32::from_rgb(255, 236, 190) } else if resp.hovered() { ENGRAVE } else { Color32::from_rgb(70, 30, 14) };
            painter.text(lp + vec2(panel.len(0.6), panel.len(0.8)), Align2::CENTER_CENTER, label, panel.font(10.0), Color32::from_black_alpha(if lit { 150 } else { 60 }));
            painter.text(lp, Align2::CENTER_CENTER, label, panel.font(10.0), color);
            if resp.clicked() {
                set_enum(setter, &p.meter, mode);
            }
        }
        // The lever
        let knob = Rect::from_center_size(c, Vec2::splat(panel.len(48.0)));
        let resp = ui.allocate_rect(knob, Sense::click()).on_hover_text("Meters: click to step through Input, Gain Reduction, De-Esser and Output (right-click steps back), or click a label");
        if resp.clicked() {
            set_enum(setter, &p.meter, MeterMode::from_index((current.to_index() + 1) % 4));
        } else if resp.secondary_clicked() {
            set_enum(setter, &p.meter, MeterMode::from_index((current.to_index() + 3) % 4));
        }
        lever_knob(painter, c, panel.len(22.0), angle, resp.hovered());
        arc_text(painter, c, panel.len(70.0), PI * 0.5, "METERS", panel.font(8.5), ENGRAVE_DIM, true);
    }

    /// The bypass jewel, top right.
    fn bypass(&mut self, ui: &mut Ui, panel: &Panel, painter: &Painter, setter: &ParamSetter, p: &SBigVocalParams) {
        let c = panel.pos(752.0, 100.0);
        let on = p.bypass.value();
        painter.circle_filled(c + vec2(panel.len(2.0), panel.len(4.0)), panel.len(30.0), Color32::from_black_alpha(120));
        ring(painter, c, panel.len(18.0), panel.len(28.0), BRASS_LIGHT, BRASS_DARK);
        for i in 0..6 {
            rivet(painter, c + Vec2::angled(i as f32 / 6.0 * TAU) * panel.len(23.0), panel.len(2.0));
        }
        let resp = ui.allocate_rect(Rect::from_center_size(c, Vec2::splat(panel.len(40.0))), Sense::click()).on_hover_text("Bypass: the jewel lights when the vocal passes untouched (still delayed by the plugin's latency)");
        if on {
            painter.circle_filled(c, panel.len(26.0), Color32::from_rgb(255, 50, 30).gamma_multiply(0.18));
        }
        shaded_disc(painter, c, panel.len(17.0), if on { Color32::from_rgb(255, 120, 90) } else { Color32::from_rgb(110, 26, 20) }, if on { Color32::from_rgb(200, 20, 10) } else { Color32::from_rgb(40, 8, 6) });
        // Facets
        for i in 0..8 {
            let a = i as f32 / 8.0 * TAU;
            painter.line_segment([c + Vec2::angled(a) * panel.len(7.0), c + Vec2::angled(a) * panel.len(16.0)], Stroke::new(panel.len(0.8), Color32::from_white_alpha(if on { 60 } else { 25 })));
        }
        painter.circle_stroke(c, panel.len(7.0), Stroke::new(panel.len(0.8), Color32::from_white_alpha(if on { 70 } else { 30 })));
        painter.circle_filled(c - vec2(panel.len(5.0), panel.len(6.0)), panel.len(3.0), Color32::from_white_alpha(if resp.hovered() { 200 } else { 140 }));
        arc_text(painter, c, panel.len(37.0), PI * 0.5, "BYPASS", panel.font(8.5), ENGRAVE_DIM, true);
        if resp.clicked() {
            setter.begin_set_parameter(&p.bypass);
            setter.set_parameter(&p.bypass, !on);
            setter.end_set_parameter(&p.bypass);
        }
    }

    /// The big Input and Output knobs on their gauge plates.
    fn input_output(&mut self, ui: &mut Ui, panel: &Panel, painter: &Painter, setter: &ParamSetter, p: &SBigVocalParams) {
        for (param, x, label, tip) in [
            (&p.input, 118.0, "INPUT", "Input: level into the chain, +/- 24 dB. Set it on the loudest part of the track so the sensitivity light shows green or yellow; it sets how hard the compressor works"),
            (&p.output, 782.0, "OUTPUT", "Output: level after the chain, +/- 24 dB. Use it to make up for level gained or lost in the processing"),
        ] {
            let y = 300.0;
            let c = panel.pos(x, y);
            painter.circle_filled(c + vec2(panel.len(3.0), panel.len(6.0)), panel.len(80.0), Color32::from_black_alpha(130));
            ring(painter, c, panel.len(70.0), panel.len(78.0), BRASS_LIGHT, BRASS_DARK);
            shaded_disc(painter, c, panel.len(70.0), BRONZE_TOP, BRONZE_BOTTOM);
            for i in 0..12 {
                rivet(painter, c + Vec2::angled(i as f32 / 12.0 * TAU + 0.13) * panel.len(74.0), panel.len(2.2));
            }
            // dB scale: -24 to +24, every 6 dB numbered
            for i in 0..=48 {
                let a = knob_angle(i as f32 / 48.0);
                let d = Vec2::angled(a);
                let major = i % 6 == 0;
                let (r0, r1) = if major { (44.0, 52.0) } else { (46.0, 50.0) };
                painter.line_segment([c + d * panel.len(r0), c + d * panel.len(r1)], Stroke::new(panel.len(if major { 1.3 } else { 0.7 }), ENGRAVE_DIM));
                if major && i % 12 == 0 {
                    let v = i - 24;
                    let t = if v > 0 { format!("+{v}") } else { format!("{v}") };
                    painter.text(c + d * panel.len(60.0), Align2::CENTER_CENTER, t, panel.font(8.0), ENGRAVE);
                }
            }
            arc_text(painter, c, panel.len(86.0), -FRAC_PI_2, label, panel.font(11.0), ENGRAVE, false);
            let (resp, norm) = knob_input(ui, panel, setter, param, x, y, 36.0, tip);
            brass_knob(painter, c, panel.len(36.0), knob_angle(norm), resp.hovered() || resp.dragged());
            let v = param.value();
            let t = if v.abs() < 0.05 { "0.0 dB".to_owned() } else { format!("{v:+.1} dB") };
            painter.text(c + vec2(0.0, panel.len(60.0)), Align2::CENTER_CENTER, t, panel.font(8.5), ENGRAVE);
        }
    }

    /// The bronze tone plate: LoCut, the three EQ levers, HiCut and the MidDip slide.
    fn tone_plate(&mut self, ui: &mut Ui, panel: &Panel, painter: &Painter, setter: &ParamSetter, p: &SBigVocalParams) {
        let plate = panel.rect(232.0, 228.0, 436.0, 148.0);
        let corner = CornerRadius::same(panel.len(18.0) as u8);
        painter.rect_filled(plate.translate(vec2(panel.len(3.0), panel.len(6.0))), corner, Color32::from_black_alpha(140));
        painter.rect_filled(plate.expand(panel.len(4.0)), CornerRadius::same(panel.len(21.0) as u8), BRASS_DARK);
        painter.rect_stroke(plate.expand(panel.len(4.0)), CornerRadius::same(panel.len(21.0) as u8), Stroke::new(panel.len(1.5), BRASS), StrokeKind::Inside);
        painter.rect_filled(plate, corner, BRONZE_BOTTOM);
        painter.add(breakers_kit::panel::vertical_gradient(plate.shrink(panel.len(10.0)), BRONZE_TOP, BRONZE_BOTTOM));
        for (x, y) in [(246.0, 242.0), (654.0, 242.0), (246.0, 362.0), (654.0, 362.0)] {
            rivet(painter, panel.pos(x, y), panel.len(3.0));
        }

        // LoCut and HiCut
        for (param, x, label, min, max, tip) in [
            (&p.lo_cut, 290.0, "LoCUT", "OFF", "1K", "LoCut: 18 dB/octave high-pass from 17 Hz to 1 kHz (fully left is Off). 60 to 120 Hz usually tightens a vocal"),
            (&p.hi_cut, 610.0, "HiCUT", "1.2K", "OFF", "HiCut: 12 dB/octave low-pass from 21 kHz down to 1.2 kHz (fully right is Off)"),
        ] {
            let y = 296.0;
            knob_scale(painter, panel, x, y, 20.0, 10, min, max, ENGRAVE_DIM);
            engraved(painter, panel, x, 252.0, label, 10.0, ENGRAVE);
            let (resp, norm) = knob_input(ui, panel, setter, param, x, y, 20.0, tip);
            brass_knob(painter, panel.pos(x, y), panel.len(20.0), knob_angle(norm), resp.hovered() || resp.dragged());
        }

        // The EQ levers
        for (param, x, label, freq, tip) in [
            (&p.lows, 380.0, "LOWS", "300 Hz", "Lows: shelf at 300 Hz, +/- 12 dB. Body and warmth"),
            (&p.presence, 450.0, "PRESENCE", "3 kHz", "Presence: bell at 3 kHz, +/- 12 dB. Brings the vocal forward"),
            (&p.air, 520.0, "AIR", "15 kHz", "Air: shelf at 15 kHz, +/- 12 dB. Openness and breath"),
        ] {
            let y = 294.0;
            knob_scale(painter, panel, x, y, 17.0, 8, "-", "+", ENGRAVE_DIM);
            engraved(painter, panel, x, 252.0, label, 9.5, ENGRAVE);
            panel.text(painter, x, 264.0, Align2::CENTER_CENTER, freq, panel.font(7.5), ENGRAVE_DIM);
            let (resp, norm) = knob_input(ui, panel, setter, param, x, y, 17.0, tip);
            lever_knob(painter, panel.pos(x, y), panel.len(17.0), knob_angle(norm), resp.hovered() || resp.dragged());
        }

        // The MidDip slide
        engraved(painter, panel, 292.0, 350.0, "MidDIP", 9.5, ENGRAVE);
        let marks: Vec<(f32, &str)> = vec![(p.mid_dip.preview_normalized(280.0), "OFF"), (p.mid_dip.preview_normalized(350.0), "350"), (p.mid_dip.preview_normalized(500.0), "500"), (p.mid_dip.preview_normalized(700.0), "700"), (1.0, "1K")];
        slide(ui, panel, painter, setter, &p.mid_dip, 340.0, 620.0, 350.0, &marks, "MidDip: a fixed 6.5 dB cut, swept from 301 Hz to 1 kHz (fully left is Off). 300-600 Hz for a cloudy, mushy tone; 600 Hz-1 kHz for nasal twang");
    }

    /// Dynamics: De-Esser, the Compress valve wheel, Focus and its amount.
    fn dynamics(&mut self, ui: &mut Ui, panel: &Panel, painter: &Painter, setter: &ParamSetter, p: &SBigVocalParams) {
        // A verdigris ribbon under the section
        let c = panel.pos(320.0, 485.0);
        ring(painter, c, panel.len(78.0), panel.len(92.0), VERDIGRIS, mix_color(VERDIGRIS, Color32::BLACK, 0.5));
        arc_text(painter, c, panel.len(85.0), PI * 0.62, "DYNAMICS", panel.font(9.5), Color32::from_rgb(226, 244, 236), true);

        // Compress: copper dial plate with a 0-100 scale and the valve wheel
        painter.circle_filled(c + vec2(panel.len(3.0), panel.len(6.0)), panel.len(74.0), Color32::from_black_alpha(140));
        shaded_disc(painter, c, panel.len(74.0), COPPER, COPPER_DARK);
        ring(painter, c, panel.len(70.0), panel.len(74.0), COPPER_LIGHT, COPPER_DARK);
        for i in 0..=20 {
            let a = knob_angle(i as f32 / 20.0);
            let d = Vec2::angled(a);
            let major = i % 5 == 0;
            painter.line_segment([c + d * panel.len(if major { 54.0 } else { 57.0 }), c + d * panel.len(64.0)], Stroke::new(panel.len(if major { 1.6 } else { 0.9 }), Color32::from_rgb(255, 222, 190)));
            if i % 10 == 0 {
                painter.text(c + d * panel.len(46.0), Align2::CENTER_CENTER, format!("{}", i * 5), panel.font(8.5), Color32::from_rgb(255, 230, 200));
            }
        }
        arc_text(painter, c, panel.len(58.0), FRAC_PI_2, "COMPRESS", panel.font(9.0), Color32::from_rgb(255, 236, 210), true);
        let (resp, norm) = knob_input(ui, panel, setter, &p.compress, 320.0, 485.0, 40.0, "Compress: one knob from smooth leveling to aggressive limiting. The threshold is fixed and low, so a very loud vocal is leveled a little even at 0. Makeup grows with the knob");
        valve_wheel(painter, c, panel.len(38.0), knob_angle(norm), resp.hovered() || resp.dragged());

        // De-Esser
        let (x, y) = (188.0, 452.0);
        painter.circle_filled(panel.pos(x, y), panel.len(36.0), Color32::from_black_alpha(90));
        ring(painter, panel.pos(x, y), panel.len(32.0), panel.len(36.0), BRASS_LIGHT, BRASS_DARK);
        knob_scale(painter, panel, x, y, 17.0, 10, "OFF", "100", ENGRAVE_DIM);
        let (resp, norm) = knob_input(ui, panel, setter, &p.deesser, x, y, 17.0, "De-Esser: fixed at 6 kHz, 0 (Off) to 100. Turn it up until harsh s sounds sit back");
        brass_knob(painter, panel.pos(x, y), panel.len(17.0), knob_angle(norm), resp.hovered() || resp.dragged());
        arc_text(painter, panel.pos(x, y), panel.len(42.0), -FRAC_PI_2, "DE-ESSER", panel.font(8.5), ENGRAVE, false);

        // Focus: a three-position switch and its amount
        let (x, y) = (214.0, 560.0);
        let fc = panel.pos(x, y);
        painter.circle_filled(fc + vec2(panel.len(2.0), panel.len(4.0)), panel.len(34.0), Color32::from_black_alpha(120));
        ring(painter, fc, panel.len(20.0), panel.len(32.0), COPPER_LIGHT, COPPER_DARK);
        let positions = [(FocusMode::Off, "OFF", -0.8 * PI), (FocusMode::One, "1", -0.5 * PI), (FocusMode::Two, "2", -0.2 * PI)];
        let current = p.focus.value();
        let mut angle = positions[0].2;
        for (mode, label, a) in positions {
            let lp = fc + Vec2::angled(a) * panel.len(44.0);
            let lit = mode == current;
            if lit {
                angle = a;
            }
            let resp = ui.allocate_rect(Rect::from_center_size(lp, vec2(panel.len(26.0), panel.len(16.0))), Sense::click());
            let color = if lit { Color32::from_rgb(255, 214, 110) } else if resp.hovered() { ENGRAVE } else { ENGRAVE_DIM };
            painter.text(lp, Align2::CENTER_CENTER, label, panel.font(9.5), color);
            if resp.clicked() {
                set_enum(setter, &p.focus, mode);
            }
        }
        let resp = ui.allocate_rect(Rect::from_center_size(fc, Vec2::splat(panel.len(40.0))), Sense::click()).on_hover_text("Focus: a mid band compressed with a slow attack and a quick release and added back, so the front of each note stands out. Focus 1 at 1 kHz, Focus 2 at 2 kHz. Click to step (right-click back)");
        if resp.clicked() {
            set_enum(setter, &p.focus, FocusMode::from_index((current.to_index() + 1) % 3));
        } else if resp.secondary_clicked() {
            set_enum(setter, &p.focus, FocusMode::from_index((current.to_index() + 2) % 3));
        }
        lever_knob(painter, fc, panel.len(18.0), angle, resp.hovered());
        arc_text(painter, fc, panel.len(42.0), PI * 0.5, "FOCUS", panel.font(9.0), ENGRAVE, true);

        let (x, y) = (282.0, 590.0);
        knob_scale(painter, panel, x, y, 12.0, 4, "", "", ENGRAVE_DIM);
        let enabled = current != FocusMode::Off;
        let (resp, norm) = knob_input(ui, panel, setter, &p.focus_amount, x, y, 12.0, "Focus Amount: how much of the focused band is added (50 is the house setting, 0 adds nothing, 100 twice as much)");
        brass_knob(painter, panel.pos(x, y), panel.len(12.0), knob_angle(norm), resp.hovered() || resp.dragged());
        if !enabled {
            painter.circle_filled(panel.pos(x, y), panel.len(13.0), Color32::from_black_alpha(110));
        }
        panel.text(painter, x + 18.0, y + 12.0, Align2::LEFT_CENTER, "AMOUNT", panel.font(7.5), ENGRAVE_DIM);
    }

    /// Saturation: the Tube and Solid State pistons and the saturation filters.
    fn saturation(&mut self, ui: &mut Ui, panel: &Panel, painter: &Painter, setter: &ParamSetter, p: &SBigVocalParams) {
        // A steel-blue banner
        let banner = panel.rect(510.0, 404.0, 196.0, 22.0);
        painter.rect_filled(banner.translate(vec2(panel.len(2.0), panel.len(3.0))), CornerRadius::same(panel.len(3.0) as u8), Color32::from_black_alpha(120));
        painter.add(breakers_kit::panel::vertical_gradient(banner, STEEL_BLUE, mix_color(STEEL_BLUE, Color32::BLACK, 0.5)));
        painter.rect_stroke(banner, CornerRadius::same(panel.len(3.0) as u8), Stroke::new(panel.len(1.0), BRASS), StrokeKind::Inside);
        engraved(painter, panel, 608.0, 415.0, "SATURATION", 10.0, Color32::from_rgb(226, 236, 248));

        let marks: Vec<(f32, &str)> = vec![(0.0, "OFF"), (0.5, "50"), (1.0, "100")];
        engraved(painter, panel, 532.0, 452.0, "TUBE", 9.5, ENGRAVE);
        slide(ui, panel, painter, setter, &p.tube, 568.0, 700.0, 452.0, &marks, "Tube: blends in a driven tube stage (mostly even harmonics), 0 (Off) to 100. Subtle at low settings, extreme at the top. Runs at twice the sample rate");
        engraved(painter, panel, 532.0, 500.0, "SOLID", 9.5, ENGRAVE);
        engraved(painter, panel, 532.0, 511.0, "STATE", 9.5, ENGRAVE);
        slide(ui, panel, painter, setter, &p.solid_state, 568.0, 700.0, 504.0, &marks, "Solid State: blends in a driven transistor stage (odd harmonics, more edge), 0 (Off) to 100. Runs at twice the sample rate");

        for (param, x, label, min, max, tip) in [
            (&p.sat_lo_cut, 570.0, "LoCUT", "OFF", "1K", "Saturation LoCut: takes the mud out of the saturation only, 17 Hz to 1 kHz (fully left is Off)"),
            (&p.sat_hi_cut, 664.0, "HiCUT", "1.2K", "OFF", "Saturation HiCut: takes the fizz off the saturation only, 21 kHz down to 1.2 kHz (fully right is Off)"),
        ] {
            let y = 572.0;
            painter.circle_filled(panel.pos(x, y), panel.len(31.0), Color32::from_black_alpha(90));
            ring(painter, panel.pos(x, y), panel.len(28.0), panel.len(31.0), mix_color(STEEL_BLUE, BRASS, 0.4), BRASS_DARK);
            knob_scale(painter, panel, x, y, 15.0, 10, min, max, ENGRAVE_DIM);
            let (resp, norm) = knob_input(ui, panel, setter, param, x, y, 15.0, tip);
            brass_knob(painter, panel.pos(x, y), panel.len(15.0), knob_angle(norm), resp.hovered() || resp.dragged());
            arc_text(painter, panel.pos(x, y), panel.len(37.0), -FRAC_PI_2, label, panel.font(8.0), ENGRAVE, false);
        }
    }

    /// Mix and the nameplate.
    fn nameplate(&mut self, ui: &mut Ui, panel: &Panel, painter: &Painter, setter: &ParamSetter, p: &SBigVocalParams) {
        let (x, y) = (456.0, 512.0);
        painter.circle_filled(panel.pos(x, y), panel.len(40.0), Color32::from_black_alpha(90));
        ring(painter, panel.pos(x, y), panel.len(36.0), panel.len(40.0), BRASS_LIGHT, BRASS_DARK);
        knob_scale(painter, panel, x, y, 20.0, 10, "DRY", "WET", ENGRAVE_DIM);
        let (resp, norm) = knob_input(ui, panel, setter, &p.mix, x, y, 20.0, "Mix: blends the processed vocal with the input (100 % is fully processed). Lower it for parallel compression and saturation");
        brass_knob(painter, panel.pos(x, y), panel.len(20.0), knob_angle(norm), resp.hovered() || resp.dragged());
        arc_text(painter, panel.pos(x, y), panel.len(46.0), -FRAC_PI_2, "MIX", panel.font(9.0), ENGRAVE, false);

        // The nameplate: an embossed copper plaque on two bolts
        let plate = panel.rect(356.0, 574.0, 188.0, 46.0);
        let corner = CornerRadius::same(panel.len(6.0) as u8);
        painter.rect_filled(plate.translate(vec2(panel.len(3.0), panel.len(5.0))), corner, Color32::from_black_alpha(150));
        painter.add(breakers_kit::panel::vertical_gradient(plate, COPPER_LIGHT, COPPER_DARK));
        painter.rect_stroke(plate, corner, Stroke::new(panel.len(1.5), COPPER_DARK), StrokeKind::Inside);
        painter.rect_stroke(plate.shrink(panel.len(4.0)), CornerRadius::same(panel.len(4.0) as u8), Stroke::new(panel.len(0.8), Color32::from_white_alpha(60)), StrokeKind::Inside);
        rivet(painter, panel.pos(368.0, 597.0), panel.len(3.2));
        rivet(painter, panel.pos(532.0, 597.0), panel.len(3.2));
        let font = panel.font(19.0);
        panel.text(painter, 451.2, 592.2, Align2::CENTER_CENTER, "S-BigVocal", font.clone(), COPPER_DARK);
        panel.text(painter, 450.0, 591.0, Align2::CENTER_CENTER, "S-BigVocal", font, Color32::from_rgb(255, 232, 206));
        panel.series_badge(painter, 450.0, 610.0, &crate::SERIES, 6.5, Color32::from_rgb(255, 222, 190));
    }
}

/// Sets an enum parameter as one gesture.
fn set_enum<E: Enum + PartialEq + 'static>(setter: &ParamSetter, p: &EnumParam<E>, value: E) {
    setter.begin_set_parameter(p);
    setter.set_parameter(p, value);
    setter.end_set_parameter(p);
}

/// A horizontal slide (MidDip, the saturators): a slot with marks and a brass piston handle.
/// Click or drag to set it directly; wheel, Ctrl+click and double-click work as on the knobs.
#[allow(clippy::too_many_arguments)]
fn slide(ui: &mut Ui, panel: &Panel, painter: &Painter, setter: &ParamSetter, p: &FloatParam, x0: f32, x1: f32, y: f32, marks: &[(f32, &str)], tip: &str) {
    let a = panel.pos(x0, y);
    let b = panel.pos(x1, y);
    // Slot
    let slot = Rect::from_min_max(a - vec2(panel.len(6.0), panel.len(4.0)), b + vec2(panel.len(6.0), panel.len(4.0)));
    painter.rect_filled(slot.expand(panel.len(2.0)), CornerRadius::same(panel.len(5.0) as u8), BRASS_DARK);
    painter.rect_filled(slot, CornerRadius::same(panel.len(4.0) as u8), Color32::from_rgb(12, 10, 8));
    for (norm, label) in marks {
        let x = a.x + (b.x - a.x) * norm;
        painter.line_segment([pos2(x, a.y - panel.len(9.0)), pos2(x, a.y - panel.len(6.0))], Stroke::new(panel.len(1.0), ENGRAVE_DIM));
        painter.text(pos2(x, a.y - panel.len(15.0)), Align2::CENTER_CENTER, *label, panel.font(7.5), ENGRAVE_DIM);
    }
    let area = Rect::from_min_max(a - vec2(panel.len(10.0), panel.len(12.0)), b + vec2(panel.len(10.0), panel.len(12.0)));
    let resp = ui.allocate_rect(area, Sense::click_and_drag()).on_hover_text(tip);
    let mods = ui.input(|i| i.modifiers);
    let set_from_pointer = |pos: Pos2| setter.set_parameter_normalized(p, ((pos.x - a.x) / (b.x - a.x)).clamp(0.0, 1.0));
    if resp.drag_started() {
        setter.begin_set_parameter(p);
    }
    if resp.dragged() {
        if let Some(pos) = resp.interact_pointer_pos() {
            set_from_pointer(pos);
        }
    }
    if resp.drag_stopped() {
        setter.end_set_parameter(p);
    }
    if resp.clicked() {
        setter.begin_set_parameter(p);
        if mods.command {
            setter.set_parameter_normalized(p, p.default_normalized_value());
        } else if let Some(pos) = resp.interact_pointer_pos() {
            set_from_pointer(pos);
        }
        setter.end_set_parameter(p);
    }
    if resp.hovered() {
        let scroll = ui.input(|i| i.smooth_scroll_delta.y + i.smooth_scroll_delta.x);
        if scroll.abs() > 0.0 {
            let step = scroll.signum() * if mods.shift { 0.003 } else { 0.02 };
            setter.begin_set_parameter(p);
            setter.set_parameter_normalized(p, (p.unmodulated_normalized_value() + step).clamp(0.0, 1.0));
            setter.end_set_parameter(p);
        }
    }
    let mut entry = ui.new_child(egui::UiBuilder::new().max_rect(resp.rect));
    craft_gui::knob::value_entry(&mut entry, &resp, &[p], setter);
    value_tip(ui, &resp, p);

    // The piston handle
    let norm = p.unmodulated_normalized_value();
    let hx = a.x + (b.x - a.x) * norm;
    let handle = Rect::from_center_size(pos2(hx, a.y), vec2(panel.len(16.0), panel.len(22.0)));
    let hc = CornerRadius::same(panel.len(4.0) as u8);
    painter.rect_filled(handle.translate(vec2(panel.len(2.0), panel.len(3.0))), hc, Color32::from_black_alpha(140));
    let light = if resp.hovered() || resp.dragged() { Color32::from_rgb(255, 230, 160) } else { BRASS_LIGHT };
    painter.add(breakers_kit::panel::vertical_gradient(handle, light, BRASS_DARK));
    painter.rect_stroke(handle, hc, Stroke::new(panel.len(1.0), BRASS_DARK), StrokeKind::Inside);
    for k in [-4.0, 0.0, 4.0] {
        painter.line_segment([pos2(hx + panel.len(k), handle.top() + panel.len(4.0)), pos2(hx + panel.len(k), handle.bottom() - panel.len(4.0))], Stroke::new(panel.len(1.0), Color32::from_black_alpha(90)));
    }
}
