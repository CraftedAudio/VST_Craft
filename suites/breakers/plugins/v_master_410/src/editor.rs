//! The V-Master 410 front panel: a rack of module plates side by side (Input, the three
//! reorderable modules in processing order, Output) and, folded out above them, the meter
//! bridge (peak meters, two VU meters and a phase correlation meter).
//!
//! The plates control both sides of a module together. The expand button opens a module with
//! a column per side (left and right, or mid and side), linked or not; the Limiter's expanded
//! view adds the side-chain filters. Drag a reorderable module by its grip to move it in the
//! chain.

use crate::params::{MeterSource, ModuleParams, Monitor, SideParams, StereoMode, VMaster410Params};
use crate::Shared;
use breakers_dsp::transfer::{order_index, ORDERS};
use breakers_kit::controls::{dial_angle, gr20_position, led_ladder, paint_knob, value_tip, vu_position, KnobLook, Needle, VuMeter, VuScale};
use breakers_kit::panel::keep_aspect;
use breakers_kit::{toolbar, Faceplate, Finish, Panel};
use craft_gui::history::History as UndoHistory;
use craft_gui::presets::PresetBrowser;
use craft_gui::theme;
use egui::{pos2, vec2, Align2, Color32, CornerRadius, Rect, Response, Sense, Shape as EShape, Stroke, StrokeKind, Ui, Vec2};
use nice_plug::context::gui::GuiContext;
use nice_plug::prelude::*;
use nice_plug_egui::resizable_window::ResizableWindow;
use nice_plug_egui::{create_egui_editor, EguiEditor, EguiEditorState, EguiNiceSettings, NiceEguiApp};
use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::time::{Duration, Instant};

/// The rack's design size, and the meter bridge's height above it when folded out.
const RACK: Vec2 = vec2(1200.0, 600.0);
const BRIDGE_H: f32 = 230.0;
const TOOLBAR: f32 = 30.0;

/// Module plate geometry (design units).
const TOP: f32 = 8.0;
const BOT: f32 = 592.0;
const GAP: f32 = 6.0;
const INPUT_X: f32 = 8.0;
const INPUT_W: f32 = 200.0;
const CHAIN_X: f32 = INPUT_X + INPUT_W + GAP;
/// Widths of Tone, Limiter and Filter.
const WIDTHS: [f32; 3] = [300.0, 220.0, 170.0];
const OUTPUT_X: f32 = 922.0;
const OUTPUT_W: f32 = 270.0;
/// The expanded view covers Input and the chain.
const EXP_X: f32 = INPUT_X;
const EXP_W: f32 = OUTPUT_X - GAP - INPUT_X - 2.0;

/// The sweep of continuous knobs (300 degrees).
const DEFAULT_SWEEP: f32 = std::f32::consts::PI * 5.0 / 3.0;

const NAMES: [&str; 4] =["INPUT", "TONE", "LIMITER", "FILTER"];
const NUMBERS: [&str; 4] = ["MODULE 411", "MODULE 412", "MODULE 413", "MODULE 414"];

const PLATE: Faceplate = Faceplate { base: Color32::from_rgb(78, 83, 80), ink: Color32::from_rgb(238, 232, 214), accent: Color32::from_rgb(255, 176, 66), finish: Finish::Satin, corner: 5.0 };
const BRIDGE_PLATE: Faceplate = Faceplate { base: Color32::from_rgb(58, 62, 60), ink: Color32::from_rgb(238, 232, 214), accent: Color32::from_rgb(255, 176, 66), finish: Finish::Satin, corner: 6.0 };
const RACK_BG: Color32 = Color32::from_rgb(20, 20, 19);
const INK: Color32 = Color32::from_rgb(238, 232, 214);
const DIM: Color32 = Color32::from_rgb(176, 174, 160);
const AMBER: Color32 = Color32::from_rgb(255, 176, 66);
const RED: Color32 = Color32::from_rgb(236, 72, 52);
const GREEN: Color32 = Color32::from_rgb(110, 220, 90);

fn ivory() -> KnobLook {
    KnobLook::chicken_head().colors(Color32::from_rgb(204, 196, 174), Color32::from_rgb(232, 224, 202), Color32::from_rgb(52, 44, 36))
}

fn black() -> KnobLook {
    KnobLook::skirted().colors(Color32::from_rgb(26, 26, 26), Color32::from_rgb(44, 44, 42), INK)
}

fn r(x: f32, y: f32, w: f32, h: f32) -> Rect {
    Rect::from_min_size(pos2(x, y), vec2(w, h))
}

/// The parameter lists of the given sides for one field (`pk!(sides, ratio)`).
macro_rules! pk {
    ($sides:expr, $($f:tt)+) => {
        $sides.iter().map(|s| &s.$($f)+).collect::<Vec<_>>()
    };
}

/// The design height for the bridge state.
fn design(bridge: bool) -> Vec2 {
    vec2(RACK.x, RACK.y + if bridge { BRIDGE_H } else { 0.0 })
}

pub fn default_state() -> Arc<EguiEditorState> {
    // Opens at the width that also fits the bridge, since showing it keeps the width.
    let scale = craft_gui::window::open_scale(design(true), TOOLBAR);
    craft_gui::window::editor_state(RACK * scale, TOOLBAR)
}

pub fn create(params: Arc<VMaster410Params>, shared: Arc<Shared>, state: Arc<EguiEditorState>) -> Option<EguiEditor<VMaster410Editor>> {
    let mut hint = ResizeHint::default();
    hint.can_resize = true;
    hint.can_resize_horizontally = true;
    hint.can_resize_vertically = true;
    let repaint = shared.repaint.clone();
    let undo = UndoHistory::new(params.as_ref());
    // Debug builds only: open a module's expanded view or the meter bridge at startup, for
    // screenshots
    let debug = |name: &str| if cfg!(debug_assertions) { std::env::var(name).ok() } else { None };
    if debug("FP_BRIDGE").is_some() {
        params.bridge.store(true, Ordering::Relaxed);
    }
    create_egui_editor(
        state,
        repaint,
        EguiNiceSettings::new().with_tile("V-Master 410").with_resize_hint(hint),
        VMaster410Editor {
            params,
            shared,
            gui: None,
            undo,
            presets: PresetBrowser::new(crate::factory::PLUGIN, env!("CARGO_PKG_VERSION"), crate::factory::FACTORY, crate::factory::NOT_IN_PRESETS),
            meters: Meters::default(),
            expanded: debug("FP_EXPAND").and_then(|v| v.parse().ok()).filter(|m: &usize| *m < 4),
            dragging: None,
            last_frame: Instant::now(),
        },
    )
}

/// Meter readings with their ballistics (levels and reductions in dB).
struct Meters {
    /// Plate meters: fall back at 30 dB/s.
    output: [f32; 2],
    /// The output readouts' held peaks.
    output_hold: [f32; 2],
    gr: [f32; 2],
    /// Peak program meters: instant rise, 12 dB/s fall, and their held peaks.
    ppm: [f32; 2],
    ppm_peak: [f32; 2],
    ppm_peak_age: [f32; 2],
    input_rms: [f32; 2],
    output_rms: [f32; 2],
    needles: [Needle; 2],
    corr: f32,
    /// Seconds since a solo or side-chain listen was last heard.
    listening: f32,
}

impl Default for Meters {
    fn default() -> Self {
        Self {
            output: [-150.0; 2],
            output_hold: [-150.0; 2],
            gr: [0.0; 2],
            ppm: [-150.0; 2],
            ppm_peak: [-150.0; 2],
            ppm_peak_age: [0.0; 2],
            input_rms: [-150.0; 2],
            output_rms: [-150.0; 2],
            needles: [Needle::vu(); 2],
            corr: 1.0,
            listening: 10.0,
        }
    }
}

pub struct VMaster410Editor {
    params: Arc<VMaster410Params>,
    shared: Arc<Shared>,
    gui: Option<GuiContext>,
    undo: UndoHistory,
    presets: PresetBrowser,
    meters: Meters,
    /// The module shown in the expanded view: 0 Input, 1 Tone, 2 Limiter, 3 Filter.
    expanded: Option<usize>,
    /// A reorderable module being dragged (0 Tone, 1 Limiter, 2 Filter) and the pointer's
    /// design x.
    dragging: Option<(usize, f32)>,
    last_frame: Instant,
}

/// What every drawing helper needs.
struct Ctx<'a> {
    panel: &'a Panel,
    painter: &'a egui::Painter,
    setter: &'a ParamSetter<'a>,
    mono: bool,
}

#[derive(Clone)]
struct LinkDrag {
    start: Vec<f32>,
    acc: f32,
}

/// Drag (relative, Shift for fine), mouse wheel, Ctrl+click for the defaults and double-click
/// to type, for one or more linked parameters of any kind. Linked parameters move by the same
/// normalized amount, so offsets between sides are kept; stepped ones snap to their positions.
fn drive_all<P: Param>(ui: &mut Ui, resp: &Response, ps: &[&P], setter: &ParamSetter) {
    let id = resp.id.with("vm_link_drag");
    let mods = ui.input(|i| i.modifiers);
    let steps = ps[0].step_count().filter(|s| *s <= 24);
    let travel = steps.map_or(250.0, |s| (26.0 * s as f32).max(70.0));
    let snap = |v: f32| match steps {
        Some(s) => (v * s as f32).round() / s as f32,
        None => v,
    };
    if resp.drag_started() {
        ps.iter().for_each(|p| setter.begin_set_parameter(*p));
        ui.data_mut(|d| d.insert_temp(id, LinkDrag { start: ps.iter().map(|p| p.unmodulated_normalized_value()).collect(), acc: 0.0 }));
    }
    if resp.dragged() {
        if let Some(mut st) = ui.data(|d| d.get_temp::<LinkDrag>(id)) {
            let speed = if mods.shift && steps.is_none() { 0.15 } else { 1.0 } / travel;
            st.acc += -resp.drag_delta().y * speed;
            for (p, s) in ps.iter().zip(&st.start) {
                setter.set_parameter_normalized(*p, snap((s + st.acc).clamp(0.0, 1.0)));
            }
            ui.data_mut(|d| d.insert_temp(id, st));
        }
    }
    if resp.drag_stopped() {
        ps.iter().for_each(|p| setter.end_set_parameter(*p));
    }
    if resp.clicked() && mods.command {
        for p in ps {
            setter.begin_set_parameter(*p);
            setter.set_parameter_normalized(*p, p.default_normalized_value());
            setter.end_set_parameter(*p);
        }
    }
    if resp.hovered() {
        let scroll = ui.input(|i| i.smooth_scroll_delta.y);
        if scroll.abs() > 0.0 {
            let step = scroll.signum() * steps.map_or(if mods.shift { 0.003 } else { 0.02 }, |s| 1.0 / s as f32);
            for p in ps {
                setter.begin_set_parameter(*p);
                setter.set_parameter_normalized(*p, snap((p.unmodulated_normalized_value() + step).clamp(0.0, 1.0)));
                setter.end_set_parameter(*p);
            }
        }
    }
    let mut entry = ui.new_child(egui::UiBuilder::new().max_rect(resp.rect));
    craft_gui::knob::value_entry(&mut entry, resp, ps, setter);
}

/// Sets every parameter to one normalized value in one gesture each.
fn set_all<P: Param>(setter: &ParamSetter, ps: &[&P], norm: f32) {
    for p in ps {
        setter.begin_set_parameter(*p);
        setter.set_parameter_normalized(*p, norm);
        setter.end_set_parameter(*p);
    }
}

impl Ctx<'_> {
    fn label(&self, x: f32, y: f32, text: &str, size: f32, color: Color32) {
        self.panel.label(self.painter, x, y, text, size, color);
    }

    /// A knob for linked parameters. `labels` are spread over the sweep; for a stepped
    /// parameter with one label per position, clicking a label selects it.
    #[allow(clippy::too_many_arguments)]
    fn knob<P: Param>(&self, ui: &mut Ui, ps: &[&P], x: f32, y: f32, radius: f32, look: KnobLook, sweep: f32, labels: &[&str], tip: &str) -> Response {
        let p = self.panel;
        let resp = ui.allocate_rect(p.square(x, y, radius * 2.1), Sense::click_and_drag()).on_hover_text(tip);
        drive_all(ui, &resp, ps, self.setter);
        let steps = ps[0].step_count().filter(|s| *s <= 24);
        let n = labels.len();
        // Tick marks (selectors with a label per position need none) and labels
        let c = p.pos(x, y);
        let rr = p.len(radius);
        let clickable = steps.is_some_and(|s| s + 1 == n);
        let ticks = if clickable { 0 } else { steps.map_or(11, |s| s + 1) };
        for i in 0..ticks {
            let d = Vec2::angled(dial_angle(i as f32 / (ticks - 1) as f32, sweep));
            self.painter.line_segment([c + d * rr * 1.12, c + d * rr * 1.24], Stroke::new(p.len(1.1), DIM));
        }
        for (i, text) in labels.iter().enumerate() {
            if text.is_empty() {
                continue;
            }
            let t = if n > 1 { i as f32 / (n - 1) as f32 } else { 0.5 };
            let at = c + Vec2::angled(dial_angle(t, sweep)) * rr * 1.52;
            let lit = clickable && (ps[0].unmodulated_normalized_value() - t).abs() < 1e-3;
            if clickable {
                let w = p.len(6.0 * text.len() as f32 + 6.0);
                let hit = ui.allocate_rect(Rect::from_center_size(at, vec2(w, p.len(13.0))), Sense::click());
                if hit.clicked() {
                    set_all(self.setter, ps, t);
                }
            }
            self.painter.text(at, Align2::CENTER_CENTER, *text, p.font(8.5), if lit { AMBER } else { INK });
        }
        let norm = ps[0].unmodulated_normalized_value();
        paint_knob(self.painter, &look, c, rr, dial_angle(norm, sweep), norm);
        value_tip(ui, &resp, ps[0]);
        resp
    }

    /// A square keycap with a lamp lens. Returns the click response.
    fn button(&self, ui: &mut Ui, area: Rect, text: &str, lit: bool, lamp: Color32, size: f32) -> Response {
        let p = self.panel;
        let rect = p.rect(area.left(), area.top(), area.width(), area.height());
        let resp = ui.allocate_rect(rect, Sense::click());
        let c = CornerRadius::same(p.len(2.5) as u8);
        self.painter.rect_filled(rect.expand(p.len(1.5)), c, Color32::from_rgb(16, 16, 15));
        let fill = if lit {
            lamp
        } else if resp.hovered() {
            Color32::from_rgb(92, 92, 88)
        } else {
            Color32::from_rgb(70, 70, 67)
        };
        if lit {
            self.painter.rect_filled(rect.expand(p.len(3.0)), CornerRadius::same(p.len(5.0) as u8), lamp.gamma_multiply(0.18));
        }
        self.painter.rect_filled(rect, c, fill);
        self.painter.rect_filled(Rect::from_min_max(rect.min, pos2(rect.max.x, rect.min.y + rect.height() * 0.42)), c, Color32::from_white_alpha(if lit { 50 } else { 16 }));
        if !text.is_empty() {
            self.painter.text(rect.center(), Align2::CENTER_CENTER, text, p.font(size), if lit { Color32::from_rgb(40, 24, 10) } else { INK });
        }
        resp
    }

    /// A switch for linked booleans (all set to the opposite of the first).
    fn toggle(&self, ui: &mut Ui, ps: &[&BoolParam], area: Rect, text: &str, lamp: Color32) -> Response {
        let on = ps[0].value();
        let resp = self.button(ui, area, text, on, lamp, (area.height() * 0.45).min(10.0));
        if resp.clicked() {
            set_all(self.setter, ps, if on { 0.0 } else { 1.0 });
        }
        resp
    }

    /// One position of a selector for linked enums.
    fn choose<E: Enum + PartialEq + Copy + 'static>(&self, ui: &mut Ui, ps: &[&EnumParam<E>], value: E, area: Rect, text: &str) -> Response {
        let resp = self.button(ui, area, text, ps[0].value() == value, AMBER, (area.height() * 0.45).min(10.0));
        if resp.clicked() {
            for p in ps {
                self.setter.begin_set_parameter(*p);
                self.setter.set_parameter(*p, value);
                self.setter.end_set_parameter(*p);
            }
        }
        resp
    }

    /// A round power switch with a lamp.
    fn power(&self, ui: &mut Ui, param: &BoolParam, x: f32, y: f32, tip: &str) {
        let p = self.panel;
        let c = p.pos(x, y);
        let rr = p.len(9.0);
        let resp = ui.allocate_rect(Rect::from_center_size(c, Vec2::splat(rr * 2.4)), Sense::click()).on_hover_text(tip);
        if resp.clicked() {
            set_all(self.setter, &[param], if param.value() { 0.0 } else { 1.0 });
        }
        let on = param.value();
        self.painter.circle_filled(c, rr * 1.2, Color32::from_rgb(18, 18, 17));
        if on {
            self.painter.circle_filled(c, rr * 1.9, AMBER.gamma_multiply(0.16));
        }
        self.painter.circle_filled(c, rr, if on { AMBER } else if resp.hovered() { Color32::from_gray(96) } else { Color32::from_gray(74) });
        let ink = if on { Color32::from_rgb(50, 28, 8) } else { INK };
        let s = Stroke::new(p.len(1.6), ink);
        let arc: Vec<egui::Pos2> = (0..=16).map(|i| c + Vec2::angled(-std::f32::consts::FRAC_PI_2 + 0.7 + i as f32 / 16.0 * (std::f32::consts::TAU - 1.4)) * rr * 0.5).collect();
        self.painter.add(EShape::line(arc, s));
        self.painter.line_segment([c - vec2(0.0, rr * 0.62), c - vec2(0.0, rr * 0.12)], s);
    }

    /// A vertical fader for linked parameters (cap and slot), in a design-space rect.
    fn fader(&self, ui: &mut Ui, ps: &[&FloatParam], area: Rect, tip: &str) -> Response {
        let p = self.panel;
        let rect = p.rect(area.left(), area.top(), area.width(), area.height());
        let resp = ui.allocate_rect(rect, Sense::click_and_drag()).on_hover_text(tip);
        drive_all(ui, &resp, ps, self.setter);
        let cap_h = rect.width() * 0.9;
        let travel = rect.height() - cap_h;
        let slot = Rect::from_center_size(rect.center(), vec2(p.len(4.0), travel));
        self.painter.rect_filled(slot.expand(p.len(2.0)), CornerRadius::same(2), Color32::from_rgb(12, 12, 12));
        let norm = ps[0].unmodulated_normalized_value();
        let y = rect.bottom() - cap_h / 2.0 - norm * travel;
        let cap = Rect::from_center_size(pos2(rect.center().x, y), vec2(rect.width(), cap_h));
        let cc = CornerRadius::same(p.len(2.0) as u8);
        self.painter.rect_filled(cap.translate(vec2(p.len(1.5), p.len(2.5))), cc, Color32::from_black_alpha(130));
        self.painter.rect_filled(cap, cc, Color32::from_rgb(214, 206, 186));
        self.painter.rect_filled(Rect::from_min_max(cap.min, pos2(cap.max.x, cap.center().y)), cc, Color32::from_white_alpha(40));
        self.painter.line_segment([pos2(cap.left(), y), pos2(cap.right(), y)], Stroke::new(p.len(1.6), Color32::from_rgb(40, 34, 28)));
        value_tip(ui, &resp, ps[0]);
        resp
    }

    /// A small expand/collapse icon (two windows).
    fn window_icon(&self, ui: &mut Ui, x: f32, y: f32, tip: &str) -> bool {
        let p = self.panel;
        let area = p.rect(x - 11.0, y - 9.0, 22.0, 18.0);
        let resp = ui.allocate_rect(area, Sense::click()).on_hover_text(tip);
        let color = if resp.hovered() { AMBER } else { INK };
        let a = area.shrink(p.len(3.0));
        let back = a.translate(vec2(p.len(2.0), -p.len(2.0)));
        let front = a.translate(vec2(-p.len(2.0), p.len(2.0)));
        self.painter.rect_stroke(back, 1.0, Stroke::new(p.len(1.2), color), StrokeKind::Inside);
        self.painter.rect_filled(front, 1.0, PLATE.base);
        self.painter.rect_stroke(front, 1.0, Stroke::new(p.len(1.2), color), StrokeKind::Inside);
        resp.clicked()
    }
}

/// The x of each reorderable module (by module) in an order.
fn chain_x(order: [usize; 3]) -> [f32; 3] {
    let mut xs = [0.0; 3];
    let mut x = CHAIN_X;
    for m in order {
        xs[m] = x;
        x += WIDTHS[m] + GAP;
    }
    xs
}

impl NiceEguiApp for VMaster410Editor {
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
        let active = self.read_meters(dt);
        let bridge = self.params.bridge.load(Ordering::Relaxed);
        let size = design(bridge);

        let params = self.params.clone();
        ResizableWindow::new("v_master_410").min_size(size * 0.55 + vec2(0.0, TOOLBAR)).show(ui, |ui| {
            let setter = gui.param_setter();
            let full = ui.max_rect();
            let bar = Rect::from_min_max(full.min, pos2(full.max.x, full.min.y + TOOLBAR));
            let area = Rect::from_min_max(pos2(full.min.x, bar.max.y), full.max);
            toolbar::show(ui, bar, &mut self.undo, &mut self.presets, &gui, params.as_ref());
            ui.painter().rect_filled(area, 0.0, RACK_BG);
            let whole = Panel::fit(area, size);
            let rack_area = Rect::from_min_max(whole.pos(0.0, size.y - RACK.y), whole.rect.max);
            if bridge {
                let bridge_area = Rect::from_min_max(whole.rect.min, whole.pos(RACK.x, BRIDGE_H));
                self.bridge(ui, &Panel::fit(bridge_area, vec2(RACK.x, BRIDGE_H)), &setter, &params);
            }
            self.rack(ui, &Panel::fit(rack_area, RACK), &setter, &params);
            toolbar::track_undo(ui, &mut self.undo);
        });
        keep_aspect(ui, design(self.params.bridge.load(Ordering::Relaxed)), TOOLBAR);
        if active || self.undo.is_pending() || self.dragging.is_some() {
            ui.ctx().request_repaint_after(Duration::from_millis(16));
        }
    }
}

impl VMaster410Editor {
    fn read_meters(&mut self, dt: f32) -> bool {
        let s = &self.shared;
        let m = &mut self.meters;
        let r = Ordering::Relaxed;
        let to_db = |v: f32| 20.0 * (v + 1e-9).log10();
        let p = &self.params;
        let source = p.meter_source.value();
        for c in 0..2 {
            let i = to_db(s.input[c].swap(0.0, r));
            let o = to_db(s.output[c].swap(0.0, r));
            m.output[c] = o.max(m.output[c] - 30.0 * dt);
            m.output_hold[c] = m.output_hold[c].max(o);
            m.gr[c] = s.gr[c].swap(0.0, r).max(m.gr[c] - 20.0 * dt);
            let ir = to_db(s.input_rms[c].swap(0.0, r));
            m.input_rms[c] = if ir > m.input_rms[c] { ir } else { m.input_rms[c] - 20.0 * dt };
            let or = to_db(s.output_rms[c].swap(0.0, r));
            m.output_rms[c] = if or > m.output_rms[c] { or } else { m.output_rms[c] - 20.0 * dt };
            // Peak program meters
            let level = if source == MeterSource::Input { i } else { o };
            m.ppm[c] = level.max(m.ppm[c] - 12.0 * dt);
            m.ppm_peak_age[c] += dt;
            if level >= m.ppm_peak[c] {
                m.ppm_peak[c] = level;
                m.ppm_peak_age[c] = 0.0;
            } else if !p.ppm_hold.value() && m.ppm_peak_age[c] > 2.0 {
                m.ppm_peak[c] -= 20.0 * dt;
            }
            // VU needles: 0 VU at the reference level
            let pos = match source {
                MeterSource::Input => vu_position(m.input_rms[c] - breakers_dsp::REFERENCE_DBFS),
                MeterSource::Output => vu_position(m.output_rms[c] - breakers_dsp::REFERENCE_DBFS),
                MeterSource::Gr => gr20_position(m.gr[c]),
            };
            m.needles[c].update(pos, dt);
        }
        let corr = if source == MeterSource::Input { s.corr_in.load(r) } else { s.corr_out.load(r) };
        m.corr += (corr - m.corr) * (dt * 8.0).min(1.0);
        m.listening = if s.listening.swap(false, r) { 0.0 } else { m.listening + dt };
        m.output.iter().chain(&m.ppm).any(|v| *v > -100.0) || m.gr.iter().any(|g| *g > 0.01) || m.needles.iter().any(|n| n.position() > 0.01)
    }

    // --- The rack ---------------------------------------------------------------------------

    fn rack(&mut self, ui: &mut Ui, panel: &Panel, setter: &ParamSetter, p: &VMaster410Params) {
        let painter = ui.painter_at(panel.rect);
        painter.rect_filled(panel.rect, 0.0, RACK_BG);
        let mono = self.shared.mono.load(Ordering::Relaxed);
        let ctx = Ctx { panel, painter: &painter, setter, mono };
        let sides: Vec<&SideParams> = if mono { vec![&p.a] } else { vec![&p.a, &p.b] };
        let order = ORDERS[p.order.value().clamp(0, 5) as usize];
        let xs = chain_x(order);

        // While the expanded view is open, the plates underneath don't respond
        let mut plates = ui.new_child(egui::UiBuilder::new().max_rect(ui.max_rect()));
        if self.expanded.is_some() {
            plates.disable();
        }
        self.plate(&mut plates, &ctx, &p.input, 0, INPUT_X, INPUT_W);
        self.input_body(&mut plates, &ctx, p, &sides, INPUT_X, None);
        for m in 0..3 {
            let x = xs[m];
            self.plate(&mut plates, &ctx, p.reorderable()[m], m + 1, x, WIDTHS[m]);
            match m {
                0 => self.tone_body(&mut plates, &ctx, &sides, x, false),
                1 => self.limiter_body(&mut plates, &ctx, p, &sides, x, None),
                _ => self.filter_body(&mut plates, &ctx, &sides, x),
            }
            self.dim_if_off(&ctx, p.reorderable()[m], x, WIDTHS[m]);
        }
        self.dim_if_off(&ctx, &p.input, INPUT_X, INPUT_W);
        self.reorder_hint(&ctx, order);
        self.output(&mut plates, &ctx, p);

        if let Some(m) = self.expanded {
            if !self.expanded_view(ui, &ctx, p, m) {
                self.expanded = None;
            }
        }
    }

    /// A module plate with its header (power, grip, expand, stereo modes) and engraving.
    /// `module` is 0 Input, 1 Tone, 2 Limiter, 3 Filter.
    fn plate(&mut self, ui: &mut Ui, ctx: &Ctx, mp: &ModuleParams, module: usize, x: f32, w: f32) {
        let panel = ctx.panel;
        PLATE.paint_area(ctx.painter, panel, r(x, TOP, w, BOT - TOP));
        panel.screw(ctx.painter, x + w / 2.0, BOT - 10.0, 4.0);
        panel.text(ctx.painter, x + 10.0, BOT - 10.0, Align2::LEFT_CENTER, NUMBERS[module], panel.font(8.0), DIM);
        panel.text(ctx.painter, x + w - 10.0, BOT - 10.0, Align2::RIGHT_CENTER, NAMES[module], panel.font(10.5), INK);
        ctx.power(ui, &mp.on, x + 20.0, TOP + 20.0, "Module on/off");
        if ctx.window_icon(ui, x + w - 22.0, TOP + 20.0, "Expanded view: separate settings for each side") {
            self.expanded = Some(module);
        }
        if module > 0 {
            // The grip: drag to move the module in the chain
            let m = module - 1;
            let grip = ui.allocate_rect(panel.rect(x + w / 2.0 - 32.0, TOP + 8.0, 64.0, 22.0), Sense::drag()).on_hover_text("Drag to move the module in the chain");
            let held = grip.dragged() || self.dragging.map(|d| d.0) == Some(m);
            let color = if grip.hovered() || held { AMBER } else { DIM };
            for i in 0..6 {
                for j in 0..2 {
                    ctx.painter.circle_filled(panel.pos(x + w / 2.0 - 12.5 + i as f32 * 5.0, TOP + 16.0 + j as f32 * 5.0), panel.len(1.3), color);
                }
            }
            if grip.dragged() {
                if let Some(pos) = grip.interact_pointer_pos() {
                    self.dragging = Some((m, (pos.x - panel.rect.left()) / panel.scale));
                }
            }
            if grip.drag_stopped() {
                if let Some((m, px)) = self.dragging.take() {
                    self.drop_module(ctx, m, px);
                }
            }
        }
        if !ctx.mono {
            mode_buttons(ui, ctx, mp, x + w / 2.0 - 60.0, TOP + 40.0, 120.0);
        }
    }

    /// Moves a dragged module to where it was dropped.
    fn drop_module(&self, ctx: &Ctx, m: usize, px: f32) {
        let p = &self.params;
        let order = ORDERS[p.order.value().clamp(0, 5) as usize];
        let xs = chain_x(order);
        let mut keyed: Vec<(f32, usize)> = (0..3).map(|k| (if k == m { px } else { xs[k] + WIDTHS[k] / 2.0 }, k)).collect();
        keyed.sort_by(|a, b| a.0.total_cmp(&b.0));
        let index = order_index([keyed[0].1, keyed[1].1, keyed[2].1]);
        set_all(ctx.setter, &[&p.order], p.order.preview_normalized(index as i32));
    }

    /// Where a dragged module will land.
    fn reorder_hint(&self, ctx: &Ctx, order: [usize; 3]) {
        if let Some((m, px)) = self.dragging {
            let xs = chain_x(order);
            let panel = ctx.panel;
            ctx.painter.rect_stroke(panel.rect(xs[m] - 2.0, TOP - 2.0, WIDTHS[m] + 4.0, BOT - TOP + 4.0), 4.0, Stroke::new(panel.len(2.0), AMBER), StrokeKind::Outside);
            let others: Vec<usize> = (0..3).filter(|k| *k != m).collect();
            let slot = others.iter().filter(|k| xs[**k] + WIDTHS[**k] / 2.0 < px).count();
            panel.text(ctx.painter, px, TOP + 60.0, Align2::CENTER_CENTER, &format!("{} \u{2192} {}", NAMES[m + 1], slot + 1), panel.font(13.0), AMBER);
        }
    }

    fn dim_if_off(&self, ctx: &Ctx, mp: &ModuleParams, x: f32, w: f32) {
        if !mp.on.value() {
            ctx.painter.rect_filled(ctx.panel.rect(x + 2.0, TOP + 66.0, w - 4.0, BOT - TOP - 92.0), 0.0, Color32::from_black_alpha(55));
        }
    }

    // --- Module bodies ----------------------------------------------------------------------

    /// Input. In an expanded column (`column` = Some(side)) only the per-side controls are
    /// drawn; the stereo controls go in the middle column.
    fn input_body(&self, ui: &mut Ui, ctx: &Ctx, p: &VMaster410Params, s: &[&SideParams], x: f32, column: Option<usize>) {
        let cx = x + 100.0;
        let ms = p.input.mode.value() == StereoMode::MidSide && !ctx.mono;
        ctx.knob(ui, &pk!(s, in_gain), x + 55.0, 130.0, 25.0, black(), DEFAULT_SWEEP, &["-24", "", "0", "", "+24"], "Input level, -24 to +24 dB");
        ctx.label(x + 55.0, 178.0, "INPUT", 10.0, INK);
        ctx.knob(ui, &pk!(s, tape), x + 147.0, 130.0, 20.0, ivory(), 2.6, &["7.5", "15", "FLAT", "15", "7.5"], "Tape equalizer: the difference between the NAB and IEC curves at 7.5 or 15 ips");
        ctx.label(x + 118.0, 168.0, "NAB>IEC", 7.0, DIM);
        ctx.label(x + 176.0, 168.0, "IEC>NAB", 7.0, DIM);
        ctx.label(x + 147.0, 182.0, "TAPE EQ", 10.0, INK);
        let pole_text = |k: usize| match (ms, k) {
            (_, _) if ctx.mono => "POLE",
            (false, 0) => "POLE L",
            (false, _) => "POLE R",
            (true, 0) => "POLE M",
            (true, _) => "POLE S",
        };
        match column {
            None => {
                // The plate's pole switch is the first side's only
                ctx.toggle(ui, &[&p.a.pole], r(x + 36.0, 222.0, 38.0, 30.0), "", RED).on_hover_text("Polarity of the left side (the right side's switch is in the expanded view)");
                ctx.label(x + 55.0, 266.0, pole_text(0), 10.0, INK);
                self.input_stereo(ui, ctx, p, x + 147.0, cx);
            }
            Some(k) => {
                ctx.toggle(ui, &pk!(s, pole), r(x + 81.0, 222.0, 38.0, 30.0), "", RED).on_hover_text("Polarity: flips this side");
                ctx.label(x + 100.0, 266.0, pole_text(k), 10.0, INK);
            }
        }
    }

    /// The input's stereo controls: transpose centered on `tx`, balance and phase on `cx`.
    fn input_stereo(&self, ui: &mut Ui, ctx: &Ctx, p: &VMaster410Params, tx: f32, cx: f32) {
        let mut sub = ui.new_child(egui::UiBuilder::new().max_rect(ui.max_rect()));
        if ctx.mono {
            sub.disable();
        }
        ctx.toggle(&mut sub, &[&p.transpose], r(tx - 19.0, 222.0, 38.0, 30.0), "", AMBER).on_hover_text("Transpose: swaps left and right");
        ctx.label(tx, 266.0, "TRANSPOSE", 10.0, INK);
        ctx.knob(&mut sub, &[&p.balance], cx, 345.0, 24.0, black(), DEFAULT_SWEEP, &["5", "", "0", "", "5"], "Balance: the right side up and the left down (or the other way), up to 5 dB apart");
        ctx.label(cx - 46.0, 322.0, "L", 10.0, DIM);
        ctx.label(cx + 46.0, 322.0, "R", 10.0, DIM);
        ctx.label(cx, 392.0, "BAL", 10.0, INK);
        ctx.knob(&mut sub, &[&p.phase], cx, 470.0, 22.0, ivory(), 1.8, &["L+90", "STEREO", "R+90"], "Phase: turns one side 90 degrees against the other, for recordings with correlation problems");
        ctx.label(cx, 518.0, "PHASE", 10.0, INK);
        if ctx.mono {
            ctx.painter.rect_filled(ctx.panel.rect(cx - 70.0, 300.0, 140.0, 228.0), 0.0, PLATE.base.gamma_multiply(0.7));
        }
    }

    fn tone_body(&self, ui: &mut Ui, ctx: &Ctx, s: &[&SideParams], x: f32, expanded: bool) {
        // Band 4 at the top, band 1 at the bottom
        for (row, band) in (0..4).rev().enumerate() {
            let y = 128.0 + row as f32 * 112.0;
            let b: Vec<&crate::params::BandParams> = s.iter().map(|side| side.bands()[band]).collect();
            ctx.toggle(ui, &pk!(b, on), r(x + 10.0, y - 12.0, 24.0, 24.0), &format!("{}", band + 1), AMBER).on_hover_text("Band on/off");
            if expanded {
                ctx.toggle(ui, &pk!(b, solo), r(x + 10.0, y + 18.0, 24.0, 18.0), "S", Color32::from_rgb(120, 200, 255)).on_hover_text("Solo: hear only this band's region");
            }
            let names = &crate::params::TONE_FREQ_NAMES[band];
            let short: Vec<String> = names.iter().map(|n| n.trim_end_matches(" kHz").trim_end_matches(" Hz").to_owned()).collect();
            let short_refs: Vec<&str> = short.iter().map(String::as_str).collect();
            ctx.knob(ui, &pk!(b, freq), x + 78.0, y, 19.0, ivory(), 2.6, &short_refs, "Band frequency");
            ctx.label(x + 78.0, y + 36.0, if band < 2 { "Hz" } else { "kHz" }, 8.0, DIM);
            ctx.knob(ui, &pk!(b, gain), x + 164.0, y, 22.0, black(), DEFAULT_SWEEP, &["-10", "", "0", "", "+10"], "Band gain, -10 to +10 dB");
            ctx.knob(ui, &pk!(b, shape), x + 250.0, y, 18.0, ivory(), 2.6, &["LOW", "BL", "MED", "SH", "HIGH"], "Shape: low shelf, blunt (very wide), medium, sharp (narrow) or high shelf");
        }
        let y = 128.0 + 3.0 * 112.0 + 46.0;
        ctx.label(x + 78.0, y, "FREQUENCY", 10.0, INK);
        ctx.label(x + 164.0, y, "GAIN", 10.0, INK);
        ctx.label(x + 250.0, y, "SHAPE", 10.0, INK);
    }

    /// The Limiter. In an expanded column (`column` = Some(side)) the meter shows that side.
    fn limiter_body(&self, ui: &mut Ui, ctx: &Ctx, p: &VMaster410Params, s: &[&SideParams], x: f32, column: Option<usize>) {
        ctx.knob(ui, &[&p.lim_type], x + 58.0, 132.0, 21.0, ivory(), 1.8, &["ORIGINAL", "MODERN", "LIMIT"], "Type: Original (diode compressor), Modern (clean, low threshold) or Limit (the diode's hard knee); always the same on both sides");
        ctx.label(x + 58.0, 182.0, "TYPE", 10.0, INK);
        ctx.knob(ui, &pk!(s, recovery), x + 162.0, 132.0, 20.0, ivory(), 2.8, &["1", "2", "3", "4", "5", "6"], "Recovery: higher positions attack and recover more slowly");
        ctx.label(x + 162.0, 182.0, "RECOVERY", 10.0, INK);
        ctx.knob(ui, &pk!(s, makeup), x + 58.0, 250.0, 22.0, black(), DEFAULT_SWEEP, &["-12", "", "0", "", "+12"], "Make up: extra gain on the compressed signal only (automatic make-up is built in)");
        ctx.label(x + 58.0, 296.0, "MAKE UP", 10.0, INK);
        ctx.knob(ui, &pk!(s, ratio), x + 162.0, 250.0, 22.0, black(), DEFAULT_SWEEP, &["1", "", "50", "", "100"], "Ratio: how much of the reduction curve applies (100 = all of it, 50 = half the reduction)");
        ctx.label(x + 162.0, 296.0, "RATIO", 10.0, INK);
        if column.is_none() {
            ctx.toggle(ui, &[&p.sc_on], r(x + 40.0, 330.0, 36.0, 28.0), "", RED).on_hover_text("Side-chain filters on/off (set them in the expanded view)");
            ctx.label(x + 58.0, 372.0, "SC FILTERS", 10.0, INK);
        } else {
            ctx.toggle(ui, &pk!(s, sc_listen), r(x + 30.0, 330.0, 56.0, 26.0), "LISTEN", Color32::from_rgb(120, 200, 255)).on_hover_text("Hear the side chain (with its filters)");
        }
        ctx.knob(ui, &pk!(s, mix), x + 58.0, 460.0, 24.0, black(), DEFAULT_SWEEP, &["0", "", "50", "", "100"], "Mix: the uncompressed signal against the compressed one");
        ctx.label(x + 58.0, 508.0, "MIX", 10.0, INK);
        let gr = match column {
            Some(k) => self.meters.gr[k.min(1)],
            None => self.meters.gr[0].max(if ctx.mono { 0.0 } else { self.meters.gr[1] }),
        };
        gr_meter(ctx, x + 132.0, 330.0, 60.0, 184.0, gr);
        ctx.label(x + 162.0, 528.0, "GR", 10.0, INK);
    }

    fn filter_body(&self, ui: &mut Ui, ctx: &Ctx, s: &[&SideParams], x: f32) {
        let cx = x + 85.0;
        ctx.knob(ui, &pk!(s, lp), cx, 132.0, 21.0, ivory(), 3.0, &["8", "10", "12", "15", "20", "HIGH"], "Low-pass: 8 to 20 kHz, HIGH is off");
        ctx.label(cx, 182.0, "kHz  LOW PASS", 9.5, INK);
        ctx.knob(ui, &pk!(s, presence), cx, 262.0, 21.0, ivory(), 4.0, &[".5", ".8", "1.2", "1.8", "2.8", "4.2", "6.5", "10"], "Presence frequency: a medium-wide bell");
        ctx.label(cx, 312.0, "kHz  PRESENCE", 9.5, INK);
        ctx.knob(ui, &pk!(s, presence_gain), cx, 380.0, 22.0, black(), DEFAULT_SWEEP, &["-10", "", "0", "", "+10"], "Presence gain, -10 to +10 dB");
        ctx.label(cx, 426.0, "dB", 9.5, INK);
        ctx.knob(ui, &pk!(s, hp), cx, 494.0, 21.0, ivory(), 2.6, &["LOW", "40", "63", "80", "110"], "High-pass: 40 to 110 Hz, LOW is off");
        ctx.label(cx, 544.0, "Hz  HIGH PASS", 9.5, INK);
    }

    /// One side's side-chain filters (expanded Limiter view).
    fn sc_body(&self, ui: &mut Ui, ctx: &Ctx, p: &VMaster410Params, s: &[&SideParams], x: f32) {
        let panel = ctx.panel;
        ctx.painter.rect_stroke(panel.rect(x, 96.0, 170.0, 450.0), 4.0, Stroke::new(panel.len(1.0), DIM), StrokeKind::Inside);
        panel.text(ctx.painter, x + 85.0, 108.0, Align2::CENTER_CENTER, if p.live.value() { "MINIMUM PHASE" } else { "LINEAR PHASE" }, panel.font(8.5), DIM);
        let mut touched = false;
        let mut row = |ui: &mut Ui, y: f32, on: Vec<&BoolParam>, text: &str, tip: &str| {
            let resp = ctx.toggle(ui, &on, r(x + 12.0, y - 10.0, 22.0, 20.0), "", AMBER).on_hover_text(tip);
            touched |= resp.clicked() && !on[0].value();
            ctx.label(x + 23.0, y + 20.0, text, 8.0, INK);
        };
        row(ui, 158.0, pk!(s, sc_lp_on), "LOW PASS", "Side-chain low-pass on/off (48 dB/oct)");
        row(ui, 300.0, pk!(s, sc_bell_on), "BELL", "Side-chain bell on/off");
        row(ui, 470.0, pk!(s, sc_hp_on), "HIGH PASS", "Side-chain high-pass on/off (48 dB/oct)");
        let a = ctx.knob(ui, &pk!(s, sc_lp), x + 104.0, 158.0, 20.0, black(), DEFAULT_SWEEP, &["1K", "", "22K"], "Side-chain low-pass frequency");
        ctx.label(x + 104.0, 198.0, "FREQUENCY", 8.0, INK);
        let b = ctx.knob(ui, &pk!(s, sc_bell), x + 104.0, 262.0, 20.0, black(), DEFAULT_SWEEP, &["100", "", "12K"], "Side-chain bell frequency");
        ctx.label(x + 104.0, 302.0, "FREQUENCY", 8.0, INK);
        let c = ctx.knob(ui, &pk!(s, sc_bell_gain), x + 104.0, 362.0, 20.0, black(), DEFAULT_SWEEP, &["-40", "", "0", "", "+40"], "Side-chain bell gain");
        ctx.label(x + 104.0, 402.0, "GAIN", 8.0, INK);
        let d = ctx.knob(ui, &pk!(s, sc_hp), x + 104.0, 470.0, 20.0, black(), DEFAULT_SWEEP, &["25", "", "1K"], "Side-chain high-pass frequency");
        ctx.label(x + 104.0, 510.0, "FREQUENCY", 8.0, INK);
        // Turning on a filter (or reaching for one) turns on the side-chain filters
        if (touched || [a, b, c, d].iter().any(|r| r.drag_started())) && !p.sc_on.value() {
            set_all(ctx.setter, &[&p.sc_on], 1.0);
        }
    }

    // --- Output -----------------------------------------------------------------------------

    fn output(&mut self, ui: &mut Ui, ctx: &Ctx, p: &VMaster410Params) {
        let panel = ctx.panel;
        let x = OUTPUT_X;
        let w = OUTPUT_W;
        PLATE.paint_area(ctx.painter, panel, r(x, TOP, w, BOT - TOP));
        for (sx, sy) in [(x + 12.0, TOP + 12.0), (x + w - 12.0, TOP + 12.0), (x + 12.0, BOT - 12.0), (x + w - 12.0, BOT - 12.0)] {
            panel.screw(ctx.painter, sx, sy, 4.0);
        }
        // Name plate
        let np = panel.rect(x + 30.0, TOP + 14.0, w - 60.0, 62.0);
        ctx.painter.rect_filled(np, CornerRadius::same(panel.len(3.0) as u8), Color32::from_rgb(28, 30, 29));
        ctx.painter.rect_stroke(np, CornerRadius::same(panel.len(3.0) as u8), Stroke::new(panel.len(1.0), Color32::from_rgb(150, 140, 110)), StrokeKind::Inside);
        ctx.label(x + w / 2.0, TOP + 36.0, "V-MASTER 410", 19.0, INK);
        ctx.label(x + w / 2.0, TOP + 58.0, "MASTERING TRANSFER CONSOLE", 7.5, DIM);
        panel.series_badge(ctx.painter, x + w / 2.0, TOP + 88.0, &crate::SERIES, 7.0, AMBER);

        let mut stereo = ui.new_child(egui::UiBuilder::new().max_rect(ui.max_rect()));
        if ctx.mono {
            stereo.disable();
        }
        ctx.knob(&mut stereo, &[&p.spread], x + w / 2.0, 150.0, 25.0, ivory(), DEFAULT_SWEEP, &["-5", "", "0", "", "+5"], "Spreader: the sum against the difference, narrower to wider (+/-5 dB)");
        ctx.label(x + w / 2.0, 196.0, "SPREADER", 10.0, INK);
        for (i, (m, text, tip)) in [
            (Monitor::Left, "L", "The left channel only, on the left"),
            (Monitor::Stereo, "STEREO", "Normal stereo"),
            (Monitor::Right, "R", "The right channel only, on the right"),
            (Monitor::Mid, "M", "The mid: (L+R)/2 on both sides"),
            (Monitor::Mono, "MONO", "A mono sum on both sides"),
            (Monitor::Side, "S", "The sides: (L-R)/2 on both sides"),
        ]
        .into_iter()
        .enumerate()
        {
            let (col, row) = (i % 3, i / 3);
            let (bx, bw) = match col {
                0 => (x + 58.0, 40.0),
                1 => (x + 104.0, 62.0),
                _ => (x + 172.0, 40.0),
            };
            ctx.choose(&mut stereo, &[&p.monitor], m, r(bx, 214.0 + row as f32 * 28.0, bw, 22.0), text).on_hover_text(tip);
        }
        if ctx.mono {
            ctx.painter.rect_filled(panel.rect(x + 40.0, 112.0, w - 80.0, 154.0), 0.0, PLATE.base.gamma_multiply(0.7));
        }

        // Output faders with a link, and their scale
        let (fy, fh) = (306.0, 230.0);
        ctx.label(x + 38.0, 294.0, "L", 10.0, INK);
        ctx.label(x + 102.0, 294.0, "R", 10.0, INK);
        ctx.toggle(ui, &[&p.out_link], r(x + 58.0, 282.0, 24.0, 18.0), "", AMBER).on_hover_text("Link: both faders move together (offsets are kept)");
        let link = p.out_link.value() && !ctx.mono;
        let (fl, fr): (Vec<&FloatParam>, Vec<&FloatParam>) = if link { (vec![&p.out_l, &p.out_r], vec![&p.out_r, &p.out_l]) } else { (vec![&p.out_l], vec![&p.out_r]) };
        for (fx, ps) in [(x + 38.0, fl), (x + 102.0, fr)] {
            ctx.fader(if fx > x + 60.0 { &mut stereo } else { &mut *ui }, &ps, r(fx - 12.0, fy, 24.0, fh), "Output level, -24 to +12 dB");
        }
        for db in [12.0f32, 6.0, 0.0, -6.0, -12.0, -18.0, -24.0] {
            let t = (db + 24.0) / 36.0;
            let y = fy + 24.0 * 0.45 + (1.0 - t) * (fh - 24.0 * 0.9);
            ctx.label(x + 70.0, y, &format!("{}", db.abs() as i32), 7.5, if db == 0.0 { AMBER } else { DIM });
        }
        ctx.label(x + 70.0, 556.0, "OUTPUT", 10.0, INK);

        // Output meters and peak readouts
        let segs: Vec<(f32, Color32)> = (0..30)
            .map(|i| {
                let db = -60.0 + i as f32 * 2.0;
                (db, if db >= -0.5 { RED } else if db >= -6.0 { AMBER } else { GREEN })
            })
            .collect();
        let n = if ctx.mono { 1 } else { 2 };
        for c in 0..n {
            let mx = x + 142.0 + c as f32 * 22.0;
            let rect = panel.rect(mx, 300.0, 14.0, 226.0);
            ctx.painter.rect_filled(rect.expand(panel.len(2.0)), 2.0, Color32::from_rgb(10, 10, 10));
            led_ladder(ctx.painter, rect, self.meters.output[c], &segs, true);
            let rd = panel.rect(mx - 4.0, 532.0, 22.0, 16.0);
            let resp = ui.allocate_rect(rd, Sense::click()).on_hover_text("Peak hold: click to reset");
            if resp.clicked() {
                self.meters.output_hold = [-150.0; 2];
            }
            ctx.painter.rect_filled(rd, 2.0, Color32::from_rgb(10, 14, 10));
            let h = self.meters.output_hold[c];
            let text = if h < -99.0 { "-".to_owned() } else { format!("{h:.1}") };
            ctx.painter.text(rd.center(), Align2::CENTER_CENTER, text, panel.font(7.5), if h >= -0.05 { RED } else { GREEN });
        }
        for (db, label) in [(0.0f32, "0"), (-6.0, "6"), (-12.0, "12"), (-20.0, "20"), (-30.0, "30"), (-40.0, "40"), (-60.0, "60")] {
            let y = 300.0 + 226.0 * (1.0 - (db + 60.0) / 60.0);
            ctx.label(x + 196.0, y.clamp(304.0, 522.0), label, 7.0, DIM);
        }

        // Live, meter bridge and the latency
        ctx.toggle(ui, &[&p.live], r(x + 212.0, 300.0, 46.0, 24.0), "LIVE", RED).on_hover_text("Live mode: no up-sampling and minimum-phase side-chain filters, for zero latency");
        let bridge = p.bridge.load(Ordering::Relaxed);
        if ctx.button(ui, r(x + 212.0, 334.0, 46.0, 24.0), "METERS", bridge, AMBER, 8.5).on_hover_text("Fold the meter bridge out or away").clicked() {
            p.bridge.store(!bridge, Ordering::Relaxed);
        }
        let latency = self.shared.latency.load(Ordering::Relaxed) as f32;
        let sr = self.shared.sample_rate.load(Ordering::Relaxed).max(1.0);
        ctx.label(x + 235.0, 374.0, "LATENCY", 7.0, DIM);
        ctx.label(x + 235.0, 386.0, &format!("{:.1} ms", latency / sr * 1000.0), 8.0, INK);
        if self.meters.listening < 0.3 {
            ctx.label(x + 235.0, 420.0, "SOLO /", 7.5, Color32::from_rgb(120, 200, 255));
            ctx.label(x + 235.0, 431.0, "LISTEN", 7.5, Color32::from_rgb(120, 200, 255));
        }
    }

    // --- The expanded view ------------------------------------------------------------------

    /// Returns false when the view is closed.
    fn expanded_view(&mut self, ui: &mut Ui, ctx: &Ctx, p: &VMaster410Params, module: usize) -> bool {
        let panel = ctx.panel;
        let area = r(EXP_X, TOP, EXP_W, BOT - TOP);
        let screen = panel.rect(area.left(), area.top(), area.width(), area.height());
        let _ = ui.allocate_rect(screen, Sense::click_and_drag());
        ctx.painter.rect_filled(screen.expand(panel.len(3.0)), 4.0, RACK_BG);
        PLATE.paint_area(ctx.painter, panel, area);
        let mp: &ModuleParams = match module {
            0 => &p.input,
            1 => &p.tone,
            2 => &p.limiter,
            _ => &p.filter,
        };

        // Header: module navigation, power, link, stereo modes, side-chain switch, close
        let hy = TOP + 10.0;
        for (i, name) in NAMES.iter().enumerate() {
            if ctx.button(ui, r(EXP_X + 46.0 + i as f32 * 78.0, hy, 72.0, 22.0), name, i == module, AMBER, 9.0).clicked() {
                self.expanded = Some(i);
            }
        }
        ctx.power(ui, &mp.on, EXP_X + 20.0, hy + 11.0, "Module on/off");
        let mut hx = EXP_X + 380.0;
        if !ctx.mono {
            ctx.toggle(ui, &[&mp.link], r(hx, hy, 50.0, 22.0), "LINK", AMBER).on_hover_text("Link: both sides move together (offsets are kept); switches are set alike");
            hx += 60.0;
            mode_buttons(ui, ctx, mp, hx, hy + 2.0, 132.0);
            hx += 146.0;
        }
        if module == 2 {
            ctx.toggle(ui, &[&p.sc_on], r(hx, hy, 84.0, 22.0), "SC FILTER", RED).on_hover_text("The side-chain filters' master switch");
        }
        let close = ctx.window_icon(ui, EXP_X + EXP_W - 22.0, hy + 11.0, "Back to the plates");
        panel.text(ctx.painter, EXP_X + 10.0, BOT - 10.0, Align2::LEFT_CENTER, NUMBERS[module], panel.font(8.0), DIM);
        panel.text(ctx.painter, EXP_X + EXP_W - 10.0, BOT - 10.0, Align2::RIGHT_CENTER, NAMES[module], panel.font(10.5), INK);

        // A column per side
        let ms = mp.mode.value() == StereoMode::MidSide;
        let link = mp.link.value();
        let names = if ms { ["M", "S"] } else { ["L", "R"] };
        let n = if ctx.mono { 1 } else { 2 };
        let side_list = |k: usize| -> Vec<&SideParams> {
            let (own, other) = if k == 0 { (&p.a, &p.b) } else { (&p.b, &p.a) };
            if link && !ctx.mono { vec![own, other] } else { vec![own] }
        };
        let col_plate = |x: f32, w: f32| {
            let rect = panel.rect(x - 4.0, 62.0, w + 8.0, BOT - 92.0);
            ctx.painter.rect_filled(rect, 4.0, Color32::from_black_alpha(40));
            ctx.painter.rect_stroke(rect, 4.0, Stroke::new(panel.len(1.0), Color32::from_white_alpha(20)), StrokeKind::Inside);
        };
        let side_name = |x: f32, k: usize| {
            if !ctx.mono {
                panel.text(ctx.painter, x, 78.0, Align2::CENTER_CENTER, names[k], panel.font(16.0), AMBER);
            }
        };
        match module {
            0 => {
                let start = EXP_X + (EXP_W - (3.0 * INPUT_W + 80.0)) / 2.0;
                for k in 0..n {
                    let x = if k == 0 { start } else { start + 2.0 * (INPUT_W + 40.0) };
                    col_plate(x, INPUT_W);
                    side_name(x + 100.0, k);
                    self.input_body(ui, ctx, p, &side_list(k), x, Some(k));
                }
                let gx = start + INPUT_W + 40.0;
                col_plate(gx, INPUT_W);
                panel.text(ctx.painter, gx + 100.0, 78.0, Align2::CENTER_CENTER, "STEREO", panel.font(12.0), AMBER);
                self.input_stereo(ui, ctx, p, gx + 100.0, gx + 100.0);
                ctx.label(gx + 100.0, 96.0, "(both sides)", 8.0, DIM);
            }
            1 => {
                let w = WIDTHS[0];
                let start = EXP_X + (EXP_W - (n as f32 * w + (n as f32 - 1.0) * 40.0)) / 2.0;
                for k in 0..n {
                    let x = start + k as f32 * (w + 40.0);
                    col_plate(x, w);
                    side_name(x + w / 2.0, k);
                    self.tone_body(ui, ctx, &side_list(k), x, true);
                }
            }
            2 => {
                let (sw, lw) = (170.0, WIDTHS[1]);
                let total = n as f32 * (sw + lw + 12.0) + (n as f32 - 1.0) * 20.0;
                let start = EXP_X + (EXP_W - total) / 2.0;
                for k in 0..n {
                    // Left: side chain then limiter; right: limiter then side chain
                    let (sx, lx) = if k == 0 { (start, start + sw + 12.0) } else { (start + sw + lw + 44.0 + lw + 12.0, start + sw + lw + 44.0) };
                    col_plate(lx, lw);
                    side_name(lx + lw / 2.0, k);
                    self.limiter_body(ui, ctx, p, &side_list(k), lx, Some(k));
                    self.sc_body(ui, ctx, p, &side_list(k), sx);
                }
            }
            _ => {
                let w = WIDTHS[2];
                let start = EXP_X + (EXP_W - (n as f32 * w + (n as f32 - 1.0) * 60.0)) / 2.0;
                for k in 0..n {
                    let x = start + k as f32 * (w + 60.0);
                    col_plate(x, w);
                    side_name(x + w / 2.0, k);
                    self.filter_body(ui, ctx, &side_list(k), x);
                }
            }
        }
        if !mp.on.value() {
            panel.text(ctx.painter, EXP_X + EXP_W / 2.0, BOT - 22.0, Align2::CENTER_CENTER, "MODULE OFF", panel.font(9.0), DIM);
        }
        !close
    }

    // --- The meter bridge -------------------------------------------------------------------

    fn bridge(&mut self, ui: &mut Ui, panel: &Panel, setter: &ParamSetter, p: &VMaster410Params) {
        let painter = ui.painter_at(panel.rect);
        painter.rect_filled(panel.rect, 0.0, RACK_BG);
        BRIDGE_PLATE.paint_area(&painter, panel, r(8.0, 8.0, RACK.x - 16.0, BRIDGE_H - 12.0));
        let mono = self.shared.mono.load(Ordering::Relaxed);
        let ctx = Ctx { panel, painter: &painter, setter, mono };
        let (corr, gr, ppm, ppm_peak) = (self.meters.corr, self.meters.gr, self.meters.ppm, self.meters.ppm_peak);
        let source = p.meter_source.value();

        // Phase correlation: +1 at the top, -1 at the bottom
        ctx.label(50.0, 24.0, "PHASE", 10.0, INK);
        let well = panel.rect(30.0, 36.0, 40.0, 178.0);
        painter.rect_filled(well, 3.0, Color32::from_rgb(10, 12, 12));
        let dashes = 21;
        let lit = ((1.0 - corr) / 2.0 * (dashes - 1) as f32).round() as usize;
        for i in 0..dashes {
            let y = 44.0 + i as f32 * (162.0 / (dashes - 1) as f32);
            let value = 1.0 - 2.0 * i as f32 / (dashes - 1) as f32;
            let color = if value >= 0.0 { GREEN } else { RED };
            let on = if mono { i == 0 } else { i == lit || (i as isize - lit as isize).abs() == 1 && (i < 10) == (lit < 10) };
            let rect = panel.rect(38.0, y - 2.0, 24.0, 4.0);
            painter.rect_filled(rect, 1.0, if on { color } else { color.gamma_multiply(0.15) });
        }
        ctx.label(80.0, 44.0, "+1", 8.0, DIM);
        ctx.label(80.0, 125.0, "0", 8.0, DIM);
        ctx.label(80.0, 206.0, "-1", 8.0, DIM);

        // Peak meters
        let screen = panel.rect(100.0, 20.0, 500.0, 196.0);
        painter.rect_filled(screen.expand(panel.len(3.0)), 6.0, Color32::from_rgb(120, 122, 118));
        painter.rect_filled(screen, 5.0, Color32::from_rgb(14, 18, 16));
        let pk = |db: f32| ((db.clamp(-60.0, 0.0) + 60.0) / 60.0).powf(1.6);
        let (bx0, bx1) = (262.0, 586.0);
        let bar_x = |db: f32| bx0 + pk(db) * (bx1 - bx0);
        ctx.label(140.0, 44.0, "PEAK", 13.0, INK);
        ctx.toggle(ui, &[&p.ppm_hold], r(118.0, 62.0, 44.0, 20.0), "HOLD", AMBER).on_hover_text("Hold the peak readings until clicked (off: they fall back after two seconds)");
        ctx.label(140.0, 96.0, if p.ppm_hold.value() { "HOLD" } else { "NORMAL" }, 7.5, DIM);
        let rows = if mono { 1 } else { 2 };
        for c in 0..rows {
            let y = if c == 0 { 58.0 } else { 156.0 };
            let rd = panel.rect(178.0, y - 14.0, 70.0, 28.0);
            painter.rect_filled(rd, 2.0, Color32::from_rgb(6, 10, 8));
            let value = if source == MeterSource::Gr { -gr[c] } else { ppm_peak[c] };
            let text = if value < -99.0 { "---".to_owned() } else { format!("{value:+.1}") };
            let rr = ui.allocate_rect(rd, Sense::click()).on_hover_text("Click to reset the peak");
            if rr.clicked() {
                self.meters.ppm_peak[c] = -150.0;
            }
            painter.text(rd.center(), Align2::CENTER_CENTER, text, egui::FontId::monospace(panel.len(16.0)), GREEN);
            let track = panel.rect(bx0, y - 7.0, bx1 - bx0, 14.0);
            painter.rect_filled(track, 2.0, Color32::from_rgb(8, 22, 12));
            if source == MeterSource::Gr {
                // Reduction grows from the right end
                let x = bar_x(-gr[c]);
                painter.rect_filled(Rect::from_min_max(panel.pos(x, y - 6.0), panel.pos(bx1, y + 6.0)), 1.0, RED);
            } else {
                let x = bar_x(ppm[c]);
                painter.rect_filled(Rect::from_min_max(panel.pos(bx0, y - 6.0), panel.pos(x, y + 6.0)), 1.0, GREEN);
                let hx = bar_x(ppm_peak[c]);
                painter.rect_filled(Rect::from_min_max(panel.pos(hx - 1.5, y - 7.0), panel.pos(hx + 1.5, y + 7.0)), 0.0, if ppm_peak[c] > -0.1 { RED } else { Color32::from_rgb(200, 255, 170) });
            }
            ctx.label(596.0 - 2.0, y, if c == 0 { "L" } else { "R" }, 8.0, DIM);
        }
        let scale_y = if mono { 96.0 } else { 107.0 };
        for db in [-60.0f32, -50.0, -40.0, -30.0, -25.0, -20.0, -15.0, -10.0, -5.0, 0.0] {
            let x = bar_x(db);
            ctx.label(x, scale_y, &if db == 0.0 { "0dB".to_owned() } else { format!("{}", db as i32) }, 8.0, DIM);
            panel.line(&painter, (x, scale_y - 14.0), (x, scale_y - 9.0), 1.0, DIM);
            panel.line(&painter, (x, scale_y + 9.0), (x, scale_y + 14.0), 1.0, DIM);
        }

        // VU meters
        let vu = VuMeter { scale: if source == MeterSource::Gr { VuScale::Gr20 } else { VuScale::Vu }, legend: if source == MeterSource::Gr { "GR" } else { "VU" }, ..VuMeter::default() };
        for c in 0..2 {
            let x = 622.0 + c as f32 * 198.0;
            let bezel = panel.rect(x, 22.0, 186.0, 192.0);
            painter.rect_filled(bezel, 10.0, Color32::from_rgb(30, 32, 31));
            painter.rect_stroke(bezel, 10.0, Stroke::new(panel.len(1.5), Color32::from_rgb(90, 92, 88)), StrokeKind::Inside);
            let face = panel.rect(x + 12.0, 38.0, 162.0, 118.0);
            let pos = if mono && c == 1 { self.meters.needles[0].position() } else { self.meters.needles[c].position() };
            vu.paint(&painter, face, pos);
            ctx.label(x + 93.0, 178.0, if mono { "MONO" } else if c == 0 { "LEFT" } else { "RIGHT" }, 9.0, INK);
            panel.screw(&painter, x + 93.0, 200.0, 5.0);
        }

        // Source selector
        ctx.label(1104.0, 32.0, "METER SOURCE", 9.0, INK);
        ctx.knob(ui, &[&p.meter_source], 1104.0, 104.0, 26.0, ivory(), 1.8, &["IN", "GR", "OUT"], "What the meters show: the input (after the Input module), the Limiter's gain reduction or the output");
        ctx.label(1104.0, 166.0, "METER BRIDGE", 11.0, INK);
        ctx.label(1104.0, 186.0, "0 VU = -18 dBFS RMS", 7.5, DIM);
    }
}

/// The three stereo-mode buttons.
fn mode_buttons(ui: &mut Ui, ctx: &Ctx, mp: &ModuleParams, x: f32, y: f32, w: f32) {
    let bw = w / 3.0;
    for (i, (mode, text, tip)) in [
        (StereoMode::Stereo, "ST", "Stereo: left and right (the Limiter detects both together)"),
        (StereoMode::Duo, "DUO", "Duo: left and right separately"),
        (StereoMode::MidSide, "MS", "M/S: mid and side"),
    ]
    .into_iter()
    .enumerate()
    {
        ctx.choose(ui, &[&mp.mode], mode, r(x + i as f32 * bw + 2.0, y, bw - 4.0, 18.0), text).on_hover_text(tip);
    }
}

/// An edgewise gain reduction meter: 0 at the top, 20 dB at the bottom.
fn gr_meter(ctx: &Ctx, x: f32, y: f32, w: f32, h: f32, gr: f32) {
    let panel = ctx.panel;
    let outer = panel.rect(x, y, w, h);
    ctx.painter.rect_filled(outer.expand(panel.len(4.0)), 6.0, Color32::from_rgb(28, 28, 27));
    let face = outer.shrink(panel.len(4.0));
    ctx.painter.add(breakers_kit::panel::vertical_gradient(face, Color32::from_rgb(244, 236, 210), Color32::from_rgb(214, 202, 168)));
    let ypos = |g: f32| face.top() + (1.0 - gr20_position(g)) * face.height() * 0.9 + face.height() * 0.05;
    for g in [0.0f32, 1.0, 2.0, 3.0, 4.0, 6.0, 8.0, 10.0, 14.0, 20.0] {
        let yy = ypos(g);
        let major = matches!(g as i32, 0 | 2 | 4 | 6 | 10 | 20);
        ctx.painter.line_segment([egui::pos2(face.left() + panel.len(4.0), yy), egui::pos2(face.left() + panel.len(if major { 16.0 } else { 11.0 }), yy)], Stroke::new(panel.len(1.0), Color32::from_rgb(40, 34, 28)));
        if major {
            ctx.painter.text(egui::pos2(face.right() - panel.len(6.0), yy), Align2::RIGHT_CENTER, format!("{}", g as i32), panel.font(8.0), Color32::from_rgb(40, 34, 28));
        }
    }
    let yy = ypos(gr);
    ctx.painter.line_segment([egui::pos2(face.left() + panel.len(2.0), yy), egui::pos2(face.right() - panel.len(20.0), yy)], Stroke::new(panel.len(2.0), Color32::from_rgb(190, 30, 24)));
    ctx.painter.rect_filled(Rect::from_min_max(face.min, egui::pos2(face.max.x, face.min.y + face.height() * 0.15)), 0.0, Color32::from_white_alpha(30));
}
