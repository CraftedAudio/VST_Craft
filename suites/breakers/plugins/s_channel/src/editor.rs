//! The S-Channel front panel: five dark module strips side by side, in processing order, and
//! the master section on the right (VU meters, monitor modes, limiter, input and output faders
//! with LED meters).
//!
//! Each strip has a reorder handle (drag the arrows to move the module), its name (on/off),
//! the stereo modes and the expand button. The strips control both sides together; the
//! expanded view opens a module with a column per side (left and right, or mid and side),
//! linked or not, plus the side-chain controls of the gate and compressor. Focus rings the
//! controls the loaded factory preset expects you to reach for first.

use crate::params::{CompType, DsShape, GateMode, Monitor, SChannelParams, SatType, SideParams, Slope, StereoMode, Thump, VuSource};
use crate::Shared;
use breakers_dsp::session::{index_from_order, order_from_index};
use breakers_kit::controls::{vu_position, Needle, VuMeter};
use breakers_kit::panel::keep_aspect;
use breakers_kit::session::{self as ss, Icon, Look};
use breakers_kit::{toolbar, Panel};
use craft_gui::history::History as UndoHistory;
use craft_gui::presets::PresetBrowser;
use craft_gui::theme;
use egui::{pos2, vec2, Align2, Color32, Painter, Rect, Sense, Stroke, Ui};
use nice_plug::context::gui::GuiContext;
use nice_plug::params::internals::ParamPtr;
use nice_plug::prelude::*;
use nice_plug_egui::resizable_window::ResizableWindow;
use nice_plug_egui::{create_egui_editor, EguiEditor, EguiEditorState, EguiNiceSettings, NiceEguiApp};
use std::collections::HashSet;
use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::time::{Duration, Instant};

const DESIGN: egui::Vec2 = vec2(1200.0, 880.0);
const TOOLBAR: f32 = 30.0;

/// Strip geometry (design units).
const STRIP_X: f32 = 10.0;
const STRIP_W: f32 = 176.0;
const STRIP_STEP: f32 = 182.0;
const STRIP_TOP: f32 = 8.0;
const STRIP_H: f32 = 864.0;
const MASTER_X: f32 = 924.0;

const NAMES: [&str; 5] = ["PRE", "GATE", "DS", "EQ", "COMP"];

/// The parameter lists of the given sides for one field (`pk!(sides, sat)`).
macro_rules! pk {
    ($sides:expr, $($f:tt)+) => {
        $sides.iter().map(|s| &s.$($f)+).collect::<Vec<_>>()
    };
}

pub fn default_state() -> Arc<EguiEditorState> {
    craft_gui::window::editor_state(DESIGN, TOOLBAR)
}

pub fn create(params: Arc<SChannelParams>, shared: Arc<Shared>, state: Arc<EguiEditorState>) -> Option<EguiEditor<SChannelEditor>> {
    let mut hint = ResizeHint::default();
    hint.can_resize = true;
    hint.can_resize_horizontally = true;
    hint.can_resize_vertically = true;
    let repaint = shared.repaint.clone();
    let undo = UndoHistory::new(params.as_ref());
    create_egui_editor(
        state,
        repaint,
        EguiNiceSettings::new().with_tile("S-Channel").with_resize_hint(hint),
        SChannelEditor {
            params,
            shared,
            gui: None,
            undo,
            presets: PresetBrowser::new(crate::factory::PLUGIN, env!("CARGO_PKG_VERSION"), crate::factory::FACTORY, crate::factory::NOT_IN_PRESETS),
            meters: Meters::default(),
            // Debug builds only: open a module's expanded view at startup, for screenshots
            expanded: if cfg!(debug_assertions) { std::env::var("FP_EXPAND").ok().and_then(|v| v.parse().ok()).filter(|m: &usize| *m < 5) } else { None },
            dragging: None,
            focus_on: false,
            focus_name: None,
            focus: HashSet::new(),
            last_frame: Instant::now(),
        },
    )
}

/// Meter levels with fall-back (reductions in dB, levels in dB) and peak holds.
struct Meters {
    gate: [f32; 2],
    ds: [f32; 4],
    comp: [f32; 2],
    limiter: f32,
    input: [f32; 2],
    output: [f32; 2],
    input_hold: f32,
    output_hold: f32,
    input_clip: [bool; 2],
    output_clip: [bool; 2],
    input_rms: [f32; 2],
    output_rms: [f32; 2],
    needles: [Needle; 2],
    /// Seconds since a side chain was last heard.
    listening: f32,
}

impl Default for Meters {
    fn default() -> Self {
        Self {
            gate: [0.0; 2],
            ds: [0.0; 4],
            comp: [0.0; 2],
            limiter: 0.0,
            input: [-150.0; 2],
            output: [-150.0; 2],
            input_hold: -150.0,
            output_hold: -150.0,
            input_clip: [false; 2],
            output_clip: [false; 2],
            input_rms: [-150.0; 2],
            output_rms: [-150.0; 2],
            needles: [Needle::vu(); 2],
            listening: 10.0,
        }
    }
}

pub struct SChannelEditor {
    params: Arc<SChannelParams>,
    shared: Arc<Shared>,
    gui: Option<GuiContext>,
    undo: UndoHistory,
    presets: PresetBrowser,
    meters: Meters,
    /// The module (index into MODULES) shown in the expanded view.
    expanded: Option<usize>,
    /// A strip being dragged to a new position: the module and the pointer's design x.
    dragging: Option<(usize, f32)>,
    focus_on: bool,
    /// The preset whose focus list is loaded, and that list as parameters.
    focus_name: Option<String>,
    focus: HashSet<ParamPtr>,
    last_frame: Instant,
}

/// What every drawing helper needs.
struct Ctx<'a> {
    panel: &'a Panel,
    painter: &'a Painter,
    setter: &'a ParamSetter<'a>,
    focus: &'a HashSet<ParamPtr>,
    focus_on: bool,
    mono: bool,
}

#[allow(clippy::too_many_arguments)]
impl Ctx<'_> {
    fn f<P: Param>(&self, params: &[&P]) -> bool {
        self.focus_on && params.iter().any(|p| self.focus.contains(&p.as_ptr()))
    }

    fn caption(&self, x: f32, y: f32, text: &str) {
        self.panel.text(self.painter, x, y, Align2::CENTER_CENTER, text, self.panel.font(10.5), ss::LABEL);
    }

    fn knob(&self, ui: &mut Ui, ps: &[&FloatParam], x: f32, y: f32, r: f32, min: &str, max: &str, tip: &str) -> egui::Response {
        ss::knob(ui, self.panel, self.painter, self.setter, ps, x, y, r, min, max, self.f(ps), tip)
    }

    fn toggle(&self, ui: &mut Ui, ps: &[&BoolParam], area: Rect, text: &str, look: Look) -> egui::Response {
        ss::toggle(ui, self.panel, self.painter, self.setter, ps, area, text, look, self.f(ps))
    }

    fn choose<E: Enum + PartialEq + Copy + 'static>(&self, ui: &mut Ui, ps: &[&EnumParam<E>], value: E, area: Rect, text: &str, look: Look) -> egui::Response {
        ss::choose(ui, self.panel, self.painter, self.setter, ps, value, area, text, look, self.f(ps))
    }

    /// A selector position drawn as an icon.
    fn choose_icon<E: Enum + PartialEq + Copy + 'static>(&self, ui: &mut Ui, ps: &[&EnumParam<E>], value: E, area: Rect, icon: Icon, tip: &str) -> egui::Response {
        let lit = ps[0].value() == value;
        let resp = ss::choose(ui, self.panel, self.painter, self.setter, ps, value, area, "", Look::Text, self.f(ps));
        ss::icon_shape(self.painter, self.panel, area.shrink2(vec2(area.width() * 0.2, area.height() * 0.25)), icon, if lit { ss::AMBER } else { ss::LABEL });
        resp.on_hover_text(tip)
    }

    /// A switch drawn as an icon.
    fn toggle_icon(&self, ui: &mut Ui, ps: &[&BoolParam], area: Rect, icon: Icon, tip: &str) -> egui::Response {
        let lit = ps[0].value();
        let resp = ss::toggle(ui, self.panel, self.painter, self.setter, ps, area, "", Look::Fill, self.f(ps));
        ss::icon_shape(self.painter, self.panel, area.shrink2(vec2(area.width() * 0.22, area.height() * 0.25)), icon, if lit { Color32::from_rgb(40, 22, 10) } else { ss::LABEL });
        resp.on_hover_text(tip)
    }

    fn set_bool(&self, p: &BoolParam, v: bool) {
        self.setter.begin_set_parameter(p);
        self.setter.set_parameter(p, v);
        self.setter.end_set_parameter(p);
    }
}

/// Two faders' parameter lists: each drives the other too when linked.
fn pair<'a>(a: &'a FloatParam, b: &'a FloatParam, link: bool) -> [Vec<&'a FloatParam>; 2] {
    if link { [vec![a, b], vec![b, a]] } else { [vec![a], vec![b]] }
}

fn r(x: f32, y: f32, w: f32, h: f32) -> Rect {
    Rect::from_min_size(pos2(x, y), vec2(w, h))
}

/// While a frequency knob is dragged with Ctrl held, its listen switches stay on (a sweep to
/// find the frequency); they go off again when the drag ends.
fn ctrl_sweep(ui: &Ui, ctx: &Ctx, resp: &egui::Response, listen: &[&BoolParam]) {
    let id = resp.id.with("ctrl_sweep");
    if resp.drag_started() && ui.input(|i| i.modifiers.command) {
        listen.iter().for_each(|p| ctx.set_bool(p, true));
        ui.ctx().data_mut(|d| d.insert_temp(id, true));
    }
    if resp.drag_stopped() && ui.ctx().data(|d| d.get_temp::<bool>(id).unwrap_or(false)) {
        listen.iter().for_each(|p| ctx.set_bool(p, false));
        ui.ctx().data_mut(|d| d.insert_temp(id, false));
    }
}

impl NiceEguiApp for SChannelEditor {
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
        self.update_focus();

        let params = self.params.clone();
        ResizableWindow::new("s_channel").min_size(DESIGN * 0.55 + vec2(0.0, TOOLBAR)).show(ui, |ui| {
            let setter = gui.param_setter();
            let full = ui.max_rect();
            let bar = Rect::from_min_max(full.min, pos2(full.max.x, full.min.y + TOOLBAR));
            let area = Rect::from_min_max(pos2(full.min.x, bar.max.y), full.max);
            toolbar::show(ui, bar, &mut self.undo, &mut self.presets, &gui, params.as_ref());
            let panel = Panel::fit(area, DESIGN);
            ui.painter().rect_filled(area, 0.0, ss::BG);
            self.panel(ui, &panel, &setter, &params);
            toolbar::track_undo(ui, &mut self.undo);
        });
        keep_aspect(ui, DESIGN, TOOLBAR);
        if active || self.undo.is_pending() || self.dragging.is_some() {
            ui.ctx().request_repaint_after(Duration::from_millis(16));
        }
    }
}

impl SChannelEditor {
    fn read_meters(&mut self, dt: f32) -> bool {
        let s = &self.shared;
        let m = &mut self.meters;
        let r = Ordering::Relaxed;
        let to_db = |v: f32| 20.0 * (v + 1e-9).log10();
        let fall = 20.0 * dt;
        for c in 0..2 {
            m.gate[c] = s.gate[c].swap(0.0, r).max(m.gate[c] - fall);
            m.comp[c] = s.comp[c].swap(0.0, r).max(m.comp[c] - fall);
            let i = to_db(s.input[c].swap(0.0, r));
            m.input[c] = i.max(m.input[c] - 30.0 * dt);
            m.input_hold = m.input_hold.max(i);
            m.input_clip[c] |= i >= -0.01;
            let o = to_db(s.output[c].swap(0.0, r));
            m.output[c] = o.max(m.output[c] - 30.0 * dt);
            m.output_hold = m.output_hold.max(o);
            m.output_clip[c] |= o >= -0.01;
            let ir = to_db(s.input_rms[c].swap(0.0, r));
            m.input_rms[c] = if ir > m.input_rms[c] { ir } else { m.input_rms[c] - 20.0 * dt };
            let or = to_db(s.output_rms[c].swap(0.0, r));
            m.output_rms[c] = if or > m.output_rms[c] { or } else { m.output_rms[c] - 20.0 * dt };
        }
        for k in 0..4 {
            m.ds[k] = s.ds[k].swap(0.0, r).max(m.ds[k] - fall);
        }
        m.limiter = s.limiter.swap(0.0, r).max(m.limiter - fall);
        m.listening = if s.listening.swap(false, r) { 0.0 } else { m.listening + dt };
        // VU needles
        let p = &self.params;
        let trim = p.vu_trim.value();
        for c in 0..2 {
            let pos = match p.vu_source.value() {
                VuSource::Input => vu_position(m.input_rms[c] + trim),
                VuSource::Output => vu_position(m.output_rms[c] + trim),
                VuSource::Gr => {
                    let gr = m.gate[c] + m.comp[c] + m.ds[c].max(m.ds[2 + c]) + m.limiter;
                    vu_position(-gr)
                }
            };
            m.needles[c].update(pos, dt);
        }
        m.input.iter().chain(&m.output).any(|v| *v > -100.0) || m.gate.iter().chain(&m.comp).any(|g| *g > 0.01) || m.needles.iter().any(|n| n.position() > 0.01)
    }

    /// Loads the focus list of the current preset when it changes.
    fn update_focus(&mut self) {
        let name = self.presets.current().filter(|e| e.is_factory()).map(|e| e.name.clone());
        if name != self.focus_name {
            self.focus.clear();
            if let Some(list) = name.as_ref().and_then(|n| crate::factory::FOCUS.iter().find(|(p, _)| p == n)) {
                let map: std::collections::HashMap<String, ParamPtr> = self.params.param_map().into_iter().map(|(id, p, _)| (id, p)).collect();
                self.focus.extend(list.1.iter().filter_map(|id| map.get(*id).copied()));
            }
            self.focus_name = name;
        }
    }

    fn panel(&mut self, ui: &mut Ui, panel: &Panel, setter: &ParamSetter, p: &SChannelParams) {
        let painter = ui.painter_at(panel.rect);
        let mono = self.shared.mono.load(Ordering::Relaxed);
        let focus = self.focus.clone();
        let ctx = Ctx { panel, painter: &painter, setter, focus: &focus, focus_on: self.focus_on, mono };
        let order = order_from_index(p.order.value().max(0) as usize);
        let sides: Vec<&SideParams> = if mono { vec![&p.a] } else { vec![&p.a, &p.b] };

        // While the expanded view is open, the strips underneath don't respond
        let mut strips = ui.new_child(egui::UiBuilder::new().max_rect(ui.max_rect()));
        if self.expanded.is_some() {
            strips.disable();
        }
        for (slot, &module) in order.iter().enumerate() {
            let x = STRIP_X + slot as f32 * STRIP_STEP;
            ss::strip(&painter, panel, r(x, STRIP_TOP, STRIP_W, STRIP_H));
            if let Some(m) = self.strip_header(&mut strips, &ctx, p, module, x) {
                self.expanded = Some(m);
            }
            self.module_body(&mut strips, &ctx, p, module, &sides, x, true);
        }
        self.reorder(&ctx);
        self.master(ui, &ctx, p);

        if let Some(m) = self.expanded {
            if !self.expanded_view(ui, &ctx, p, m) {
                self.expanded = None;
            }
        }
    }

    /// The reorder handle, name, stereo modes and expand button. Returns a module to expand.
    fn strip_header(&mut self, ui: &mut Ui, ctx: &Ctx, p: &SChannelParams, module: usize, x: f32) -> Option<usize> {
        let mp = p.modules()[module];
        let panel = ctx.panel;
        // Reorder handle
        let handle = ui.allocate_rect(panel.rect(x + 8.0, STRIP_TOP + 6.0, 60.0, 24.0), Sense::drag()).on_hover_text("Drag to move the module in the signal chain");
        let held = handle.dragged() || self.dragging.map(|d| d.0) == Some(module);
        ss::arrows(ctx.painter, panel, x + 36.0, STRIP_TOP + 18.0, if handle.hovered() || held { ss::AMBER } else { ss::DIM });
        if handle.dragged() {
            if let Some(pos) = handle.interact_pointer_pos() {
                self.dragging = Some((module, (pos.x - panel.rect.left()) / panel.scale));
            }
        }
        if handle.drag_stopped() {
            if let Some((m, px)) = self.dragging.take() {
                let mut order = order_from_index(p.order.value().max(0) as usize).to_vec();
                let slot = (((px - STRIP_X) / STRIP_STEP).floor() as isize).clamp(0, 4) as usize;
                order.retain(|&o| o != m);
                order.insert(slot.min(order.len()), m);
                let index = index_from_order([order[0], order[1], order[2], order[3], order[4]]);
                ctx.setter.begin_set_parameter(&p.order);
                ctx.setter.set_parameter(&p.order, index as i32);
                ctx.setter.end_set_parameter(&p.order);
            }
        }
        // Expand
        let icon = r(x + STRIP_W - 34.0, STRIP_TOP + 8.0, 22.0, 20.0);
        let expand = ui.allocate_rect(panel.rect(icon.left(), icon.top(), icon.width(), icon.height()), Sense::click()).on_hover_text("Expanded view: separate settings for each side");
        ss::window_icon(ctx.painter, panel, icon, if expand.hovered() { ss::AMBER } else { ss::DIM });
        // Name (module on/off) and stereo modes
        ss::toggle(ui, panel, ctx.painter, ctx.setter, &[&mp.on], r(x + 8.0, STRIP_TOP + 34.0, STRIP_W - 16.0, 30.0), "", Look::Text, ctx.f(&[&mp.on]))
            .on_hover_text("Module on/off");
        panel.text(ctx.painter, x + STRIP_W / 2.0, STRIP_TOP + 49.0, Align2::CENTER_CENTER, NAMES[module], panel.font(17.0), if mp.on.value() { ss::AMBER } else { ss::LABEL });
        self.mode_buttons(ui, ctx, mp, x + 8.0, STRIP_TOP + 70.0, STRIP_W - 16.0);
        expand.clicked().then_some(module)
    }

    fn mode_buttons(&self, ui: &mut Ui, ctx: &Ctx, mp: &crate::params::ModuleParams, x: f32, y: f32, w: f32) {
        let bw = w / 3.0;
        for (i, (mode, text)) in [(StereoMode::Stereo, "ST"), (StereoMode::Duo, "DUO"), (StereoMode::MidSide, "MS")].into_iter().enumerate() {
            let area = r(x + i as f32 * bw + 1.0, y, bw - 2.0, 24.0);
            if ctx.mono {
                ss::button(ui, ctx.panel, ctx.painter, area, text, false, Look::Text, false, 11.0).on_hover_text("Stereo modes need a stereo track");
            } else {
                ctx.choose(ui, &[&mp.mode], mode, area, text, Look::Text).on_hover_text(match mode {
                    StereoMode::Stereo => "Stereo: left and right, one detector for both",
                    StereoMode::Duo => "Duo: left and right detected separately",
                    StereoMode::MidSide => "M/S: mid and side processed and detected separately",
                });
            }
        }
    }

    /// Shows where a dragged strip will land and the strip's name under the pointer.
    fn reorder(&self, ctx: &Ctx) {
        if let Some((m, px)) = self.dragging {
            let slot = (((px - STRIP_X) / STRIP_STEP).floor()).clamp(0.0, 4.0);
            let x = STRIP_X + slot * STRIP_STEP;
            let panel = ctx.panel;
            ctx.painter.rect_stroke(panel.rect(x - 2.0, STRIP_TOP - 2.0, STRIP_W + 4.0, STRIP_H + 4.0), 4.0, Stroke::new(panel.len(2.0), ss::AMBER), egui::StrokeKind::Outside);
            panel.text(ctx.painter, px, STRIP_TOP + 18.0, Align2::CENTER_CENTER, NAMES[m], panel.font(14.0), ss::AMBER);
        }
    }

    /// A module's controls in a strip-wide column at `x`. `full` adds the module-wide controls
    /// (side-chain switches, DS output) that the expanded view has in its header instead.
    #[allow(clippy::too_many_arguments)]
    fn module_body(&self, ui: &mut Ui, ctx: &Ctx, p: &SChannelParams, module: usize, sides: &[&SideParams], x: f32, full: bool) {
        match module {
            0 => self.pre(ui, ctx, sides, x),
            1 => self.gate(ui, ctx, p, sides, x, full),
            2 => self.ds(ui, ctx, p, sides, x, full),
            3 => self.eq(ui, ctx, sides, x),
            _ => self.comp(ui, ctx, p, sides, x, full),
        }
    }

    fn pre(&self, ui: &mut Ui, ctx: &Ctx, s: &[&SideParams], x: f32) {
        let cx = x + STRIP_W / 2.0;
        ctx.toggle(ui, &pk!(s, sat_on), r(x + 28.0, 112.0, STRIP_W - 56.0, 24.0), "SATURATION", Look::Fill).on_hover_text("Saturation on/off");
        ctx.knob(ui, &pk!(s, sat), cx, 190.0, 32.0, "0", "100", "Saturation amount (the level stays about the same)");
        for (i, (t, text, tip)) in [
            (SatType::Odd, "ODD", "Odd harmonics: a symmetric curve"),
            (SatType::Even, "EVEN", "Even harmonics: an asymmetric curve"),
            (SatType::Heavy, "HEAVY", "A clipper with a rounded corner"),
            (SatType::Crush, "CRUSH", "Pedal-style distortion"),
        ]
        .into_iter()
        .enumerate()
        {
            ctx.choose(ui, &pk!(s, sat_type), t, r(cx - 34.0, 248.0 + i as f32 * 28.0, 68.0, 24.0), text, Look::Fill).on_hover_text(tip);
        }
        ss::section(ctx.painter, ctx.panel, x + 10.0, x + STRIP_W - 10.0, 378.0, "FILTERS");
        let cols = [(x + 44.0, true), (x + STRIP_W - 44.0, false)];
        for (col, hp) in cols {
            if hp {
                ctx.toggle_icon(ui, &pk!(s, hp_on), r(col - 20.0, 394.0, 40.0, 24.0), Icon::HighPass, "High-pass on/off");
                ctx.knob(ui, &pk!(s, hp_freq), col, 452.0, 16.0, "20", "20K", "High-pass frequency");
            } else {
                ctx.toggle_icon(ui, &pk!(s, lp_on), r(col - 20.0, 394.0, 40.0, 24.0), Icon::LowPass, "Low-pass on/off");
                ctx.knob(ui, &pk!(s, lp_freq), col, 452.0, 16.0, "20", "20K", "Low-pass frequency");
            }
            for (i, (slope, text)) in [(Slope::S6, "6"), (Slope::S12, "12"), (Slope::S18, "18"), (Slope::S24, "24")].into_iter().enumerate() {
                let area = r(col - 20.0, 494.0 + i as f32 * 28.0, 40.0, 24.0);
                if hp {
                    ctx.choose(ui, &pk!(s, hp_slope), slope, area, text, Look::Text).on_hover_text("High-pass slope (dB/oct); 24 is resonant");
                } else {
                    ctx.choose(ui, &pk!(s, lp_slope), slope, area, text, Look::Text).on_hover_text("Low-pass slope (dB/oct); 24 is resonant");
                }
            }
            ctx.caption(col, 626.0, "RES");
            if hp {
                ctx.knob(ui, &pk!(s, hp_res), col, 656.0, 14.0, "0.1", "4", "High-pass resonance (1 = flat)");
            } else {
                ctx.knob(ui, &pk!(s, lp_res), col, 656.0, 14.0, "0.1", "4", "Low-pass resonance (1 = flat)");
            }
        }
        ctx.toggle(ui, &pk!(s, thump_on), r(x + 40.0, 716.0, STRIP_W - 80.0, 26.0), "THUMP", Look::Fill).on_hover_text("Thump: a wide low resonance for body and warmth");
        ctx.choose(ui, &pk!(s, thump), Thump::Two, r(x + 22.0, 752.0, 62.0, 26.0), "2 dB", Look::Fill);
        ctx.choose(ui, &pk!(s, thump), Thump::Four, r(x + STRIP_W - 84.0, 752.0, 62.0, 26.0), "4 dB", Look::Fill);
    }

    #[allow(clippy::too_many_arguments)]
    fn gate(&self, ui: &mut Ui, ctx: &Ctx, p: &SChannelParams, s: &[&SideParams], x: f32, full: bool) {
        let cx = x + STRIP_W / 2.0;
        ctx.choose(ui, &pk!(s, gate_mode), GateMode::Gate, r(x + 20.0, 112.0, 66.0, 26.0), "GATE", Look::Fill).on_hover_text("Gate: closes to the floor below the threshold");
        ctx.choose(ui, &pk!(s, gate_mode), GateMode::Exp, r(x + 90.0, 112.0, 66.0, 26.0), "EXP", Look::Fill).on_hover_text("Expander: 1:2 downward expansion below the threshold");
        ctx.knob(ui, &pk!(s, gate_threshold), cx, 196.0, 32.0, "-INF", "0", "Threshold: the gate opens above it (-INF: off)");
        ctx.caption(cx, 252.0, "THRESHOLD");
        let atten = if s.len() > 1 { self.meters.gate[0].max(self.meters.gate[1]) } else { self.meters.gate[0] };
        ctx.caption(x + 46.0, 304.0, "ATTEN");
        ss::leds(ctx.painter, ctx.panel, cx + 14.0, 272.0, 16.0, &[("-6", 6.0), ("-12", 12.0), ("-28", 28.0), ("-44", 44.0), ("-60", 59.0)], atten, ss::BLUE);
        let kx = cx + 30.0;
        for (i, (label, y)) in [("FLOOR", 400.0), ("CLOSE", 490.0), ("ATK", 580.0), ("REL", 670.0)].into_iter().enumerate() {
            ctx.caption(x + 44.0, y, label);
            match i {
                0 => ctx.knob(ui, &pk!(s, gate_floor), kx, y, 20.0, "-60", "0", "Floor: the most the gate turns down"),
                1 => ctx.knob(ui, &pk!(s, gate_close), kx, y, 20.0, "-48", "0", "Close: a second, lower threshold for closing (0: close at the threshold)"),
                2 => ctx.knob(ui, &pk!(s, gate_attack), kx, y, 20.0, "0.1ms", "1s", "Attack: how quickly the gate opens"),
                _ => ctx.knob(ui, &pk!(s, gate_release), kx, y, 20.0, "1ms", "10s", "Release: how quickly the gate closes"),
            };
        }
        if full {
            ss::section(ctx.painter, ctx.panel, x + 10.0, x + STRIP_W - 10.0, 822.0, "SIDE CHAIN");
            ctx.toggle(ui, &[&p.gate_ext], r(x + 12.0, 836.0, 72.0, 24.0), "EXT SC", Look::Text).on_hover_text("External side chain");
            ctx.toggle(ui, &[&p.gate_filters], r(x + 92.0, 836.0, 72.0, 24.0), "FILTERS", Look::Text).on_hover_text("Side-chain filters on/off (set them in the expanded view)");
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn ds(&self, ui: &mut Ui, ctx: &Ctx, p: &SChannelParams, s: &[&SideParams], x: f32, full: bool) {
        let cx = x + STRIP_W / 2.0;
        for b in 0..2 {
            let yb = 108.0 + b as f32 * 340.0;
            let (on, shape, freq, thr, listen) = if b == 0 { (pk!(s, ds1.on), pk!(s, ds1.shape), pk!(s, ds1.freq), pk!(s, ds1.threshold), pk!(s, ds1.listen)) } else { (pk!(s, ds2.on), pk!(s, ds2.shape), pk!(s, ds2.freq), pk!(s, ds2.threshold), pk!(s, ds2.listen)) };
            for (i, (v, icon, tip)) in [
                (DsShape::LowShelf, Icon::LowShelf, "Low shelf: turns down the lows"),
                (DsShape::Bell, Icon::WideCut, "Bell: turns down a band around the frequency"),
                (DsShape::Narrow, Icon::NarrowCut, "Narrow: turns down a narrow band"),
                (DsShape::HighShelf, Icon::HighShelf, "High shelf: turns down the highs (de-essing)"),
            ]
            .into_iter()
            .enumerate()
            {
                ctx.choose_icon(ui, &shape, v, r(x + 12.0 + i as f32 * 38.5, yb + 4.0, 36.0, 22.0), icon, tip);
            }
            ctx.toggle(ui, &on, r(x + 12.0, yb + 36.0, 24.0, 24.0), if b == 0 { "1" } else { "2" }, Look::Fill).on_hover_text("Band on/off");
            let resp = ctx.knob(ui, &freq, cx + 8.0, yb + 92.0, 32.0, "20Hz", "20K", "Frequency (Ctrl+drag to listen while sweeping)");
            ctrl_sweep(ui, ctx, &resp, &listen);
            ctx.caption(cx + 8.0, yb + 148.0, "FREQ");
            let gr = (0..s.len()).map(|k| self.meters.ds[b * 2 + k]).fold(0.0, f32::max);
            ss::leds(ctx.painter, ctx.panel, x + 22.0, yb + 168.0, 16.0, &[("3", 3.0), ("6", 6.0), ("9", 9.0), ("12", 12.0)], gr, ss::BLUE);
            ctx.knob(ui, &thr, x + STRIP_W - 50.0, yb + 196.0, 20.0, "-48", "0", "Threshold: how far the region must stand out before it's turned down");
            ctx.caption(x + STRIP_W - 50.0, yb + 236.0, "THRESH");
            ctx.toggle(ui, &listen, r(x + 12.0, yb + 250.0, 66.0, 22.0), "LISTEN", Look::Fill).on_hover_text("Hear only what this band listens to");
            ctx.panel.line(ctx.painter, (x + 8.0, yb + 330.0), (x + STRIP_W - 8.0, yb + 330.0), 1.0, Color32::from_rgb(14, 14, 16));
        }
        if full {
            ctx.caption(x + 50.0, 790.0, "OUTPUT");
            ctx.knob(ui, &[&p.ds_output], x + STRIP_W - 50.0, 786.0, 16.0, "-12", "12", "DS module output level");
            ss::section(ctx.painter, ctx.panel, x + 10.0, x + STRIP_W - 10.0, 822.0, "SIDE CHAIN");
            ctx.toggle(ui, &[&p.ds_ext], r(cx - 36.0, 836.0, 72.0, 24.0), "EXT SC", Look::Text).on_hover_text("External side chain for both bands");
        }
    }

    fn eq(&self, ui: &mut Ui, ctx: &Ctx, s: &[&SideParams], x: f32) {
        let bands: [(&str, bool, fn(&SideParams) -> &crate::params::EqBandParams); 4] = [
            ("HIGH", true, |s| &s.eq_high),
            ("MID", false, |s| &s.eq_mid),
            ("TONE", false, |s| &s.eq_tone),
            ("LOW", true, |s| &s.eq_low),
        ];
        for (i, (name, shelf, get)) in bands.into_iter().enumerate() {
            let yb = 108.0 + i as f32 * 183.0;
            let b: Vec<&crate::params::EqBandParams> = s.iter().map(|s| get(s)).collect();
            let on: Vec<&BoolParam> = b.iter().map(|b| &b.on).collect();
            let gain: Vec<&FloatParam> = b.iter().map(|b| &b.gain).collect();
            let freq: Vec<&FloatParam> = b.iter().map(|b| &b.freq).collect();
            let q: Vec<&FloatParam> = b.iter().map(|b| &b.q).collect();
            let kind: Vec<&IntParam> = b.iter().map(|b| &b.kind).collect();
            ctx.toggle(ui, &on, r(x + 12.0, yb + 8.0, 58.0, 26.0), name, Look::Fill).on_hover_text("Band on/off");
            ctx.knob(ui, &gain, x + 46.0, yb + 82.0, 22.0, "-18", "18", "Gain");
            ctx.caption(x + 46.0, yb + 122.0, "GAIN");
            ctx.caption(x + STRIP_W - 76.0, yb + 30.0, "F");
            ctx.knob(ui, &freq, x + STRIP_W - 44.0, yb + 30.0, 15.0, "20", "20K", "Frequency");
            ctx.caption(x + STRIP_W - 76.0, yb + 92.0, "Q");
            ctx.knob(ui, &q, x + STRIP_W - 44.0, yb + 92.0, 15.0, "0.2", "10", "Q (parametric only)");
            let types: [(Option<Icon>, &str); 3] = if shelf {
                let (res, plain) = if name == "HIGH" { (Icon::HighResShelf, Icon::HighShelf) } else { (Icon::LowResShelf, Icon::LowShelf) };
                [(Some(res), "Resonant shelf"), (Some(plain), "Shelf"), (None, "P")]
            } else {
                [(Some(Icon::WideBell), "Wide"), (Some(Icon::NarrowBell), "Narrow"), (None, "P")]
            };
            for (k, (icon, text)) in types.into_iter().enumerate() {
                let area = r(x + 12.0 + k as f32 * 52.0, yb + 134.0, 48.0, 24.0);
                ss::choose_int(ui, ctx.panel, ctx.painter, ctx.setter, &kind, k as i32, area, if icon.is_none() { "P" } else { text }, icon, ctx.f(&kind));
            }
            if i < 3 {
                ctx.panel.line(ctx.painter, (x + 8.0, yb + 178.0), (x + STRIP_W - 8.0, yb + 178.0), 1.0, Color32::from_rgb(14, 14, 16));
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn comp(&self, ui: &mut Ui, ctx: &Ctx, p: &SChannelParams, s: &[&SideParams], x: f32, full: bool) {
        let cx = x + STRIP_W / 2.0;
        for (t, text, area, tip) in [
            (CompType::Vca, "VCA", r(x + 20.0, 112.0, 66.0, 24.0), "VCA: fast, clean, feed-forward"),
            (CompType::Fet, "FET", r(x + 90.0, 112.0, 66.0, 24.0), "FET: feedback, peaky, adds color"),
            (CompType::Opt, "OPT", r(x + 20.0, 140.0, 66.0, 24.0), "OPT: slow and smooth, with a long memory"),
            (CompType::Soft, "SOFT", r(x + 90.0, 140.0, 66.0, 24.0), "SOFT: compression eases in above the threshold"),
        ] {
            ctx.choose(ui, &pk!(s, comp_type), t, area, text, Look::Fill).on_hover_text(tip);
        }
        ctx.knob(ui, &pk!(s, comp_threshold), cx, 222.0, 32.0, "-50", "0", "Threshold");
        ctx.caption(cx, 278.0, "THRESHOLD");
        let gr = if s.len() > 1 { self.meters.comp[0].max(self.meters.comp[1]) } else { self.meters.comp[0] };
        ctx.caption(cx - 36.0, 324.0, "GR");
        ss::leds(ctx.painter, ctx.panel, cx + 4.0, 292.0, 16.0, &[("1", 1.0), ("3", 3.0), ("6", 6.0), ("9", 9.0), ("15", 15.0)], gr, ss::BLUE);
        ss::plate(ctx.painter, ctx.panel, r(x + 22.0, 384.0, STRIP_W - 44.0, 336.0), Color32::from_rgb(78, 80, 86), 14.0);
        ctx.knob(ui, &pk!(s, comp_ratio), cx, 436.0, 25.0, "1:1", "INF", "Ratio");
        ctx.caption(cx, 482.0, "RATIO");
        ctx.knob(ui, &pk!(s, comp_attack), cx, 542.0, 25.0, "0.4", "150", "Attack (ms)");
        ctx.caption(cx, 588.0, "ATTACK");
        ctx.knob(ui, &pk!(s, comp_release), cx, 648.0, 25.0, "50ms", "5s", "Release");
        ctx.caption(cx, 694.0, "RELEASE");
        ctx.knob(ui, &pk!(s, comp_mix), x + 50.0, 760.0, 16.0, "0", "100", "Mix: compressed against dry signal (parallel compression)");
        ctx.caption(x + 50.0, 796.0, "MIX");
        ctx.knob(ui, &pk!(s, comp_output), x + STRIP_W - 50.0, 760.0, 16.0, "-12", "12", "Compressor output level");
        ctx.caption(x + STRIP_W - 50.0, 796.0, "OUTPUT");
        if full {
            ss::section(ctx.painter, ctx.panel, x + 10.0, x + STRIP_W - 10.0, 822.0, "SIDE CHAIN");
            ctx.toggle(ui, &[&p.comp_ext], r(x + 12.0, 836.0, 72.0, 24.0), "EXT SC", Look::Text).on_hover_text("External side chain");
            ctx.toggle(ui, &[&p.comp_filters], r(x + 92.0, 836.0, 72.0, 24.0), "FILTERS", Look::Text).on_hover_text("Side-chain filters on/off (set them in the expanded view)");
        }
    }

    /// The expanded view of a module. Returns false when it was closed.
    fn expanded_view(&mut self, ui: &mut Ui, ctx: &Ctx, p: &SChannelParams, module: usize) -> bool {
        let panel = ctx.panel;
        let mp = p.modules()[module];
        let has_sc = module == 1 || module == 4;
        let columns = if ctx.mono { 1.0 } else { 2.0 };
        let width = 20.0 + columns * (STRIP_W + 14.0) + if has_sc { columns * 172.0 + 16.0 } else { 0.0 } + 6.0;
        let ox = STRIP_X + (5.0 * STRIP_STEP - 6.0 - width) / 2.0;
        // Dim the strips; a click on the dimmed area closes the view
        let cover = panel.rect(STRIP_X, STRIP_TOP, 5.0 * STRIP_STEP - 6.0, STRIP_H);
        let bg = ui.allocate_rect(cover, Sense::click_and_drag());
        ctx.painter.rect_filled(cover, 0.0, Color32::from_black_alpha(170));
        let boxr = r(ox, STRIP_TOP, width, STRIP_H);
        let box_screen = panel.rect(boxr.left(), boxr.top(), boxr.width(), boxr.height());
        let _ = ui.allocate_rect(box_screen, Sense::click_and_drag());
        ss::strip(ctx.painter, panel, boxr);
        ctx.painter.rect_stroke(box_screen, 4.0, Stroke::new(panel.len(1.0), ss::DIM), egui::StrokeKind::Outside);

        // Header: name, link, modes, side-chain switches, close
        let hy = STRIP_TOP + 8.0;
        ss::toggle(ui, panel, ctx.painter, ctx.setter, &[&mp.on], r(ox + 12.0, hy, 96.0, 28.0), "", Look::Text, false);
        panel.text(ctx.painter, ox + 60.0, hy + 14.0, Align2::CENTER_CENTER, NAMES[module], panel.font(16.0), if mp.on.value() { ss::AMBER } else { ss::LABEL });
        let mut hx = ox + 116.0;
        if !ctx.mono {
            ctx.toggle(ui, &[&mp.link], r(hx, hy + 2.0, 56.0, 24.0), "LINK", Look::Fill).on_hover_text("Link: both sides move together (offsets are kept)");
            hx += 64.0;
            self.mode_buttons(ui, ctx, mp, hx, hy + 2.0, 150.0);
            hx += 158.0;
        }
        match module {
            1 => {
                ctx.toggle(ui, &[&p.gate_filters], r(hx, hy + 2.0, 84.0, 24.0), "SC FILTERS", Look::Text);
                ctx.toggle(ui, &[&p.gate_ext], r(hx + 90.0, hy + 2.0, 64.0, 24.0), "EXT SC", Look::Text);
            }
            2 => {
                ctx.toggle(ui, &[&p.ds_ext], r(hx, hy + 2.0, 64.0, 24.0), "EXT SC", Look::Text);
            }
            4 => {
                ctx.toggle(ui, &[&p.comp_filters], r(hx, hy + 2.0, 84.0, 24.0), "SC FILTERS", Look::Text);
                ctx.toggle(ui, &[&p.comp_ext], r(hx + 90.0, hy + 2.0, 64.0, 24.0), "EXT SC", Look::Text);
            }
            _ => {}
        }
        let close = r(ox + width - 34.0, hy + 4.0, 22.0, 20.0);
        let close_resp = ui.allocate_rect(panel.rect(close.left(), close.top(), close.width(), close.height()), Sense::click()).on_hover_text("Back to the strips");
        ss::window_icon(ctx.painter, panel, close, if close_resp.hovered() { ss::AMBER } else { ss::LABEL });

        // A column per side
        let ms = mp.mode.value() == StereoMode::MidSide;
        let link = mp.link.value();
        let names = if ms { ["M", "S"] } else { ["L", "R"] };
        let n = if ctx.mono { 1 } else { 2 };
        for k in 0..n {
            let x = ox + 20.0 + k as f32 * (STRIP_W + 14.0);
            let own = if k == 0 { &p.a } else { &p.b };
            let other = if k == 0 { &p.b } else { &p.a };
            let sides: Vec<&SideParams> = if link && !ctx.mono { vec![own, other] } else { vec![own] };
            if !ctx.mono {
                panel.text(ctx.painter, x + STRIP_W / 2.0, STRIP_TOP + 62.0, Align2::CENTER_CENTER, names[k], panel.font(20.0), ss::AMBER);
            }
            ss::plate(ctx.painter, panel, r(x, 96.0, STRIP_W, STRIP_H - 96.0 + STRIP_TOP - 6.0), ss::STRIP, 4.0);
            // The body draws from y 108; the column plate starts just above it
            self.module_body(ui, ctx, p, module, &sides, x, false);
        }
        if has_sc {
            let sx = ox + 20.0 + n as f32 * (STRIP_W + 14.0) + 2.0;
            ss::section(ctx.painter, panel, sx, sx + n as f32 * 172.0 - 10.0, STRIP_TOP + 62.0, "SIDE CHAIN");
            for k in 0..n {
                let x = sx + k as f32 * 172.0;
                let own = if k == 0 { &p.a } else { &p.b };
                let other = if k == 0 { &p.b } else { &p.a };
                let sides: Vec<&SideParams> = if link && !ctx.mono { vec![own, other] } else { vec![own] };
                ss::plate(ctx.painter, panel, r(x, 96.0, 162.0, 420.0), ss::STRIP_DARK, 6.0);
                if !ctx.mono {
                    panel.text(ctx.painter, x + 81.0, 112.0, Align2::CENTER_CENTER, names[k], panel.font(14.0), ss::AMBER);
                }
                if module == 1 {
                    self.gate_sc(ui, ctx, p, &sides, x);
                } else {
                    self.comp_sc(ui, ctx, p, &sides, x);
                }
            }
        }
        !(close_resp.clicked() || bg.clicked())
    }

    fn gate_sc(&self, ui: &mut Ui, ctx: &Ctx, p: &SChannelParams, s: &[&SideParams], x: f32) {
        // With the band link on, either knob sweeps both (a band-pass of fixed width)
        let band = p.gate_sc_link.value();
        let mut hp = pk!(s, gate_sc_hp);
        let mut lp = pk!(s, gate_sc_lp);
        if band {
            let (h0, l0) = (hp.clone(), lp.clone());
            hp.extend(l0.iter());
            lp.extend(h0.iter());
        }
        ctx.caption(x + 44.0, 150.0, "HP");
        let a = ctx.knob(ui, &hp, x + 44.0, 196.0, 24.0, "20", "15K", "Side-chain high-pass");
        ctx.caption(x + 118.0, 150.0, "LP");
        let b = ctx.knob(ui, &lp, x + 118.0, 196.0, 24.0, "20", "15K", "Side-chain low-pass");
        ctx.toggle(ui, &[&p.gate_sc_link], r(x + 36.0, 262.0, 90.0, 24.0), "LINK HP/LP", Look::Fill).on_hover_text("Keep the distance between HP and LP: either knob sweeps a band-pass");
        if (a.drag_started() || b.drag_started()) && !p.gate_filters.value() {
            ctx.set_bool(&p.gate_filters, true);
        }
    }

    fn comp_sc(&self, ui: &mut Ui, ctx: &Ctx, p: &SChannelParams, s: &[&SideParams], x: f32) {
        let mut touched = false;
        ctx.toggle(ui, &pk!(s, comp_listen), r(x + 40.0, 130.0, 82.0, 24.0), "LISTEN", Look::Fill).on_hover_text("Hear only the side chain (Ctrl+drag a frequency to sweep)");
        let listen = pk!(s, comp_listen);
        for (row, (name, y)) in [("LOW SHELF", 176.0), ("BELL", 290.0), ("HIGH PASS", 404.0)].into_iter().enumerate() {
            ss::section(ctx.painter, ctx.panel, x + 8.0, x + 154.0, y, name);
            let (on, gain, freq) = match row {
                0 => (pk!(s, comp_ls_on), Some(pk!(s, comp_ls_gain)), pk!(s, comp_ls_freq)),
                1 => (pk!(s, comp_bell_on), Some(pk!(s, comp_bell_gain)), pk!(s, comp_bell_freq)),
                _ => (pk!(s, comp_hp_on), None, pk!(s, comp_hp_freq)),
            };
            touched |= ctx.toggle(ui, &on, r(x + 12.0, y + 16.0, 40.0, 22.0), "ON", Look::Fill).clicked();
            if let Some(g) = gain {
                touched |= ctx.knob(ui, &g, x + 82.0, y + 54.0, 16.0, "-18", "18", "Side-chain gain").drag_started();
                ctx.caption(x + 82.0, y + 84.0, "GAIN");
            }
            let fr = ctx.knob(ui, &freq, x + 132.0, y + 54.0, 16.0, "20", "20K", "Side-chain frequency (Ctrl+drag to listen while sweeping)");
            ctrl_sweep(ui, ctx, &fr, &listen);
            touched |= fr.drag_started();
            ctx.caption(x + 132.0, y + 84.0, "FREQ");
        }
        if touched && !p.comp_filters.value() {
            ctx.set_bool(&p.comp_filters, true);
        }
    }

    fn master(&mut self, ui: &mut Ui, ctx: &Ctx, p: &SChannelParams) {
        let panel = ctx.panel;
        let x = MASTER_X;
        ss::strip(ctx.painter, panel, r(x, STRIP_TOP, 266.0, STRIP_H));
        // VU meters and their source
        for c in 0..2 {
            let vu = VuMeter { legend: if p.vu_source.value() == VuSource::Gr { "GR" } else { "VU" }, ..VuMeter::default() };
            vu.paint(ctx.painter, panel.rect(x + 8.0 + c as f32 * 128.0, 16.0, 122.0, 92.0), self.meters.needles[c].position());
        }
        for (i, (v, text)) in [(VuSource::Input, "IN"), (VuSource::Gr, "GR"), (VuSource::Output, "OUT")].into_iter().enumerate() {
            ctx.choose(ui, &[&p.vu_source], v, r(x + 22.0 + i as f32 * 60.0, 120.0, 56.0, 26.0), text, Look::Fill).on_hover_text("What the VU meters show");
        }
        ctx.knob(ui, &[&p.vu_trim], x + 228.0, 133.0, 11.0, "", "", "VU trim: the level (dB below full scale) that reads 0 VU");
        // Title
        panel.series_badge(ctx.painter, x + 133.0, 172.0, &crate::SERIES, 8.0, ss::DIM);
        panel.text(ctx.painter, x + 133.0, 196.0, Align2::CENTER_CENTER, "S-CHANNEL", panel.font(24.0), ss::TEXT);
        panel.line(ctx.painter, (x + 40.0, 214.0), (x + 226.0, 214.0), 1.5, Color32::from_rgb(200, 70, 90));
        panel.line(ctx.painter, (x + 52.0, 219.0), (x + 238.0, 219.0), 1.5, Color32::from_rgb(80, 110, 220));
        // Focus and bypass
        let f = ss::button(ui, panel, ctx.painter, r(x + 14.0, 230.0, 76.0, 24.0), "FOCUS", self.focus_on, Look::Fill, false, 11.0).on_hover_text("Focus: ring the controls the loaded factory preset expects you to adjust first");
        if f.clicked() {
            self.focus_on = !self.focus_on;
        }
        ss::toggle(ui, panel, ctx.painter, ctx.setter, &[&p.bypass], r(x + 176.0, 230.0, 76.0, 24.0), "BYPASS", Look::Fill, false);
        // Monitor modes
        ss::plate(ctx.painter, panel, r(x + 8.0, 264.0, 138.0, 74.0), ss::STRIP_DARK, 5.0);
        let mons = [(Monitor::Left, "L", 0.0, 0.0, 30.0), (Monitor::Stereo, "STEREO", 34.0, 0.0, 62.0), (Monitor::Right, "R", 100.0, 0.0, 30.0), (Monitor::Mid, "M", 0.0, 34.0, 30.0), (Monitor::Mono, "MONO", 34.0, 34.0, 62.0), (Monitor::Side, "S", 100.0, 34.0, 30.0)];
        for (v, text, dx, dy, w) in mons {
            let area = r(x + 12.0 + dx, 268.0 + dy, w, 30.0);
            if ctx.mono {
                ss::button(ui, panel, ctx.painter, area, text, v == Monitor::Stereo, Look::Fill, false, 10.0);
            } else {
                ctx.choose(ui, &[&p.monitor], v, area, text, Look::Fill).on_hover_text("Monitor: how the output is heard (not saved in presets)");
            }
        }
        // Limiter
        ss::plate(ctx.painter, panel, r(x + 152.0, 264.0, 106.0, 74.0), ss::STRIP_DARK, 5.0);
        let lit = (self.meters.limiter / 6.0).clamp(0.0, 1.0);
        breakers_kit::controls::led(ctx.painter, panel.pos(x + 183.0, 276.0), panel.len(4.0), Color32::from_rgb(80, 230, 110), if p.limit_on.value() && self.meters.limiter > 0.05 { 0.4 + 0.6 * lit } else { 0.0 });
        ctx.toggle(ui, &[&p.limit_on], r(x + 158.0, 292.0, 50.0, 26.0), "LIMIT", Look::Fill).on_hover_text("Brickwall limiter at the output");
        ctx.knob(ui, &[&p.limit], x + 232.0, 298.0, 13.0, "", "", "Limiter threshold and ceiling (-30 to 0 dB)");
        panel.text(ctx.painter, x + 232.0, 326.0, Align2::CENTER_CENTER, "THRESH", panel.font(8.5), ss::LABEL);

        // Phase, faders and meters
        let (ft, fb) = (392.0, 772.0);
        panel.text(ctx.painter, x + 66.0, 378.0, Align2::CENTER_CENTER, "INPUT", panel.font(11.0), ss::LABEL);
        panel.text(ctx.painter, x + 200.0, 378.0, Align2::CENTER_CENTER, if self.meters.listening < 0.3 { "SC LISTEN" } else { "OUTPUT" }, panel.font(11.0), if self.meters.listening < 0.3 { ss::AMBER } else { ss::LABEL });
        ctx.toggle(ui, &[&p.phase_l], r(x + 6.0, 346.0, 28.0, 22.0), "\u{00D8}", Look::Fill).on_hover_text("Input phase invert (left)");
        if !ctx.mono {
            ctx.toggle(ui, &[&p.phase_r], r(x + 100.0, 346.0, 28.0, 22.0), "\u{00D8}", Look::Fill).on_hover_text("Input phase invert (right)");
        }
        let link = p.fader_link.value() && !ctx.mono;
        let ins = pair(&p.input_l, &p.input_r, link);
        let outs = pair(&p.output_l, &p.output_r, link);
        ss::fader(ui, panel, ctx.painter, ctx.setter, &ins[0], r(x + 8.0, ft, 24.0, fb - ft), "Input level (left)");
        if !ctx.mono {
            ss::fader(ui, panel, ctx.painter, ctx.setter, &ins[1], r(x + 102.0, ft, 24.0, fb - ft), "Input level (right)");
        }
        ss::fader(ui, panel, ctx.painter, ctx.setter, &outs[0], r(x + 140.0, ft, 24.0, fb - ft), "Output level (left)");
        if !ctx.mono {
            ss::fader(ui, panel, ctx.painter, ctx.setter, &outs[1], r(x + 234.0, ft, 24.0, fb - ft), "Output level (right)");
        }
        let m = &self.meters;
        ss::dot_meter(ctx.painter, panel, x + 46.0, ft, fb, m.input[0], m.input_clip[0]);
        ss::dot_meter(ctx.painter, panel, x + 88.0, ft, fb, m.input[1], m.input_clip[1]);
        ss::dot_meter_labels(ctx.painter, panel, x + 67.0, ft, fb);
        ss::dot_meter(ctx.painter, panel, x + 178.0, ft, fb, m.output[0], m.output_clip[0]);
        ss::dot_meter(ctx.painter, panel, x + 220.0, ft, fb, m.output[1], m.output_clip[1]);
        ss::dot_meter_labels(ctx.painter, panel, x + 199.0, ft, fb);
        let peak = |db: f32| if db < -99.0 { "-INF".to_owned() } else { format!("{db:.1}") };
        ss::readout(ctx.painter, panel, x + 67.0, 790.0, 60.0, &peak(m.input_hold));
        ss::readout(ctx.painter, panel, x + 199.0, 790.0, 60.0, &peak(m.output_hold));
        // Clicking a meter clears the holds and clip lights
        let reset = ui.allocate_rect(panel.rect(x + 36.0, ft, 62.0, fb - ft + 30.0), Sense::click()).on_hover_text("Click to clear the peak hold and clip lights");
        let reset2 = ui.allocate_rect(panel.rect(x + 168.0, ft, 62.0, fb - ft + 30.0), Sense::click()).on_hover_text("Click to clear the peak hold and clip lights");
        if reset.clicked() || reset2.clicked() {
            let m = &mut self.meters;
            m.input_hold = -150.0;
            m.output_hold = -150.0;
            m.input_clip = [false; 2];
            m.output_clip = [false; 2];
        }
        if !ctx.mono {
            ctx.toggle(ui, &[&p.fader_link], r(x + 108.0, 812.0, 50.0, 24.0), "LINK", Look::Fill).on_hover_text("Link the left and right faders (offsets are kept)");
        }
    }
}
