//! The F-Channel front panel, in the Florence Series' ivory and navy.
//!
//! Top, the EQ display: the curve, the band markers, the side-chain filter curves (lapis for
//! the gate, terracotta for the compressor) and the post-EQ analyzer. Under it the band
//! controls, for the selected band or all four. Bottom, the gate and compressor (threshold
//! handles on their detector meters), the side-chain strip for either one, the signal path,
//! the total attenuation meter and the output section.
//!
//! On the display: drag a marker for frequency and gain (Shift locks to the first direction,
//! Alt drags Q), mouse wheel for Q, double-click a marker to switch the band on or off,
//! right-click it to step through its filter types.

use crate::params::{BandParams, CompMode, FChannelParams, GateMode, Order, ScParams, ScSource, ScType};
use crate::Shared;
use breakers_dsp::florence::{BandFilter, BandSettings, ScFilter, ScSettings, MINUS_INF_DB};
use breakers_kit::florence::{self as fl, DbScale};
use breakers_kit::panel::keep_aspect;
use breakers_kit::{toolbar, HwKnob, KnobLook, Panel};
use craft_gui::history::History as UndoHistory;
use craft_gui::presets::PresetBrowser;
use craft_gui::spectrum::{AnalysisSettings, Analyzer};
use craft_gui::theme;
use egui::{pos2, vec2, Align2, Color32, Pos2, Rect, Sense, Shape, Stroke, Ui};
use nice_plug::context::gui::GuiContext;
use nice_plug::prelude::*;
use nice_plug_egui::resizable_window::ResizableWindow;
use nice_plug_egui::{create_egui_editor, EguiEditor, EguiEditorState, EguiNiceSettings, NiceEguiApp};
use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::time::{Duration, Instant};

const DESIGN: egui::Vec2 = vec2(760.0, 660.0);
const TOOLBAR: f32 = 30.0;
const INK: Color32 = fl::FACEPLATE.ink;
const CURVE: Color32 = Color32::from_rgb(236, 206, 84);
const BAND_COLORS: [Color32; 4] = [Color32::from_rgb(214, 104, 96), Color32::from_rgb(226, 204, 72), Color32::from_rgb(96, 186, 104), Color32::from_rgb(76, 146, 226)];

/// The EQ graph (design units): frequency and gain ranges.
const GRAPH: Rect = Rect { min: Pos2::new(70.0, 96.0), max: Pos2::new(700.0, 262.0) };
const F_MIN: f32 = 16.0;
const F_MAX: f32 = 21_357.0;
const G_RANGE: f32 = 18.0;
/// The analyzer covers 0 to -84 dB (pink-weighted).
const RTA_RANGE: f32 = 84.0;

const GATE_SCALE: DbScale = DbScale { top: 452.0, height: 112.0, max_db: 18.0, min_db: -72.0 };
const COMP_SCALE: DbScale = DbScale { top: 452.0, height: 112.0, max_db: 18.0, min_db: -60.0 };
const ATTEN_SCALE: DbScale = DbScale { top: 460.0, height: 128.0, max_db: 0.0, min_db: -36.0 };
const METER_SCALE: DbScale = DbScale { top: 452.0, height: 136.0, max_db: 0.0, min_db: -48.0 };
const FADER_SCALE: DbScale = DbScale { top: 452.0, height: 136.0, max_db: 30.0, min_db: -30.0 };

pub fn default_state() -> Arc<EguiEditorState> {
    craft_gui::window::editor_state(DESIGN, TOOLBAR)
}

pub fn create(params: Arc<FChannelParams>, shared: Arc<Shared>, state: Arc<EguiEditorState>) -> Option<EguiEditor<FChannelEditor>> {
    let mut hint = ResizeHint::default();
    hint.can_resize = true;
    hint.can_resize_horizontally = true;
    hint.can_resize_vertically = true;
    let repaint = shared.repaint.clone();
    let undo = UndoHistory::new(params.as_ref());
    create_egui_editor(
        state,
        repaint,
        EguiNiceSettings::new().with_tile("F-Channel").with_resize_hint(hint),
        FChannelEditor {
            params,
            shared,
            gui: None,
            undo,
            presets: PresetBrowser::new(crate::factory::PLUGIN, env!("CARGO_PKG_VERSION"), crate::factory::FACTORY, crate::factory::NOT_IN_PRESETS),
            analyzer: Analyzer::default(),
            sample_rate: 48_000.0,
            selected: 1,
            all_bands: false,
            rta: true,
            sc_tab: 1,
            drag: None,
            hover_freq: None,
            gate_level: -150.0,
            comp_level: -150.0,
            gr: 0.0,
            limit: 0.0,
            over: 0.0,
            output: [-150.0; 2],
            gr_hold: 0.0,
            output_hold: [-150.0; 2],
            last_frame: Instant::now(),
        },
    )
}

/// A marker being dragged on the display.
#[derive(Clone, Copy)]
struct MarkerDrag {
    band: usize,
    start: Pos2,
    start_freq: f32,
    start_gain: f32,
    start_q: f32,
    /// Shift: 0 undecided, 1 horizontal, 2 vertical.
    lock: u8,
}

pub struct FChannelEditor {
    params: Arc<FChannelParams>,
    shared: Arc<Shared>,
    gui: Option<GuiContext>,
    undo: UndoHistory,
    presets: PresetBrowser,
    analyzer: Analyzer,
    sample_rate: f32,
    selected: usize,
    all_bands: bool,
    rta: bool,
    /// Which side chain the strip shows: 0 gate, 1 compressor.
    sc_tab: usize,
    drag: Option<MarkerDrag>,
    hover_freq: Option<f32>,
    gate_level: f32,
    comp_level: f32,
    gr: f32,
    limit: f32,
    over: f32,
    output: [f32; 2],
    gr_hold: f32,
    output_hold: [f32; 2],
    last_frame: Instant,
}

impl NiceEguiApp for FChannelEditor {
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
        self.read_meters(dt);
        self.sample_rate = self.shared.sample_rate.load(Ordering::Relaxed);
        if let Ok(mut c) = self.shared.spectrum.try_lock() {
            if let Some(c) = c.as_mut() {
                self.analyzer.feed(c);
            }
        }
        self.analyzer.update(&AnalysisSettings { resolution: 4096, speed: 2, tilt: 3.0, freeze: false }, self.sample_rate, dt);
        let active = self.output.iter().any(|o| *o > -100.0) || self.gr > 0.01 || !self.analyzer.is_idle();

        let params = self.params.clone();
        ResizableWindow::new("f_channel").min_size(DESIGN * 0.6 + vec2(0.0, TOOLBAR)).show(ui, |ui| {
            let setter = gui.param_setter();
            let full = ui.max_rect();
            let bar = Rect::from_min_max(full.min, pos2(full.max.x, full.min.y + TOOLBAR));
            let area = Rect::from_min_max(pos2(full.min.x, bar.max.y), full.max);
            toolbar::show(ui, bar, &mut self.undo, &mut self.presets, &gui, params.as_ref());
            let panel = Panel::fit(area, DESIGN);
            ui.painter().rect_filled(area, 0.0, Color32::from_gray(16));
            self.panel(ui, &panel, &setter, &params);
            toolbar::track_undo(ui, &mut self.undo);
        });
        keep_aspect(ui, DESIGN, TOOLBAR);
        if active || self.undo.is_pending() {
            ui.ctx().request_repaint_after(Duration::from_millis(16));
        }
    }
}

fn x_of(f: f32) -> f32 {
    GRAPH.left() + GRAPH.width() * (f / F_MIN).ln() / (F_MAX / F_MIN).ln()
}

fn f_of(x: f32) -> f32 {
    F_MIN * (F_MAX / F_MIN).powf(((x - GRAPH.left()) / GRAPH.width()).clamp(0.0, 1.0))
}

fn y_of(db: f32) -> f32 {
    GRAPH.top() + (G_RANGE - db.clamp(-G_RANGE, G_RANGE)) / (2.0 * G_RANGE) * GRAPH.height()
}

fn db_of(y: f32) -> f32 {
    G_RANGE - (y - GRAPH.top()) / GRAPH.height() * 2.0 * G_RANGE
}

/// "440 Hz (A4 +0 cents)".
fn note_text(f: f32) -> String {
    const NAMES: [&str; 12] = ["C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B"];
    let midi = 69.0 + 12.0 * (f / 440.0).log2();
    let n = midi.round();
    let cents = ((midi - n) * 100.0).round() as i32;
    let idx = (n as i32).rem_euclid(12) as usize;
    let octave = (n as i32).div_euclid(12) - 1;
    format!("{f:.0} Hz ({}{octave} {cents:+} cents)", NAMES[idx])
}

fn band_settings(b: &BandParams) -> BandSettings {
    BandSettings { on: b.on.value(), kind: b.kind(), freq: b.freq.value() as f64, gain_db: b.gain.value() as f64, q: b.q.value() as f64 }
}

fn sc_settings(p: &ScParams) -> ScSettings {
    ScSettings { on: p.on.value(), kind: p.kind.value().dsp(), freq: p.freq.value() as f64, bw: p.bw.value() as f64 }
}

fn set<P: Param>(setter: &ParamSetter, p: &P, v: P::Plain) {
    setter.begin_set_parameter(p);
    setter.set_parameter(p, v);
    setter.end_set_parameter(p);
}

fn knob_look() -> KnobLook {
    KnobLook::knurled().colors(Color32::from_rgb(244, 240, 231), Color32::from_rgb(252, 250, 246), INK)
}

impl FChannelEditor {
    fn read_meters(&mut self, dt: f32) {
        let s = &self.shared;
        let to_db = |v: f32| 20.0 * (v + 1e-9).log10();
        let g = s.gate_level.swap(-150.0, Ordering::Relaxed);
        self.gate_level = g.max(self.gate_level - 30.0 * dt);
        let c = s.comp_level.swap(-150.0, Ordering::Relaxed);
        self.comp_level = c.max(self.comp_level - 30.0 * dt);
        let gr = s.total_gr.swap(0.0, Ordering::Relaxed);
        self.gr = gr.max(self.gr - 24.0 * dt);
        self.gr_hold = self.gr_hold.max(gr);
        let l = s.limit_gr.swap(0.0, Ordering::Relaxed);
        self.limit = l.max(self.limit - 6.0 * dt);
        let o = s.clip_over.swap(0.0, Ordering::Relaxed);
        self.over = self.over.max(o);
        for k in 0..2 {
            let v = to_db(s.output_peak[k].swap(0.0, Ordering::Relaxed));
            self.output[k] = v.max(self.output[k] - 24.0 * dt);
            self.output_hold[k] = self.output_hold[k].max(v);
        }
    }

    fn panel(&mut self, ui: &mut Ui, panel: &Panel, setter: &ParamSetter, p: &FChannelParams) {
        let painter = ui.painter_at(panel.rect);
        fl::FACEPLATE.paint(&painter, panel);
        panel.screws(&painter, 10.0, 4.0);
        panel.series_badge(&painter, 380.0, 16.0, &crate::SERIES, 8.5, fl::MUTED);
        panel.text(&painter, 28.0, 38.0, Align2::LEFT_CENTER, "F-CHANNEL", panel.font(20.0), INK);
        panel.text(&painter, 168.0, 40.0, Align2::LEFT_CENTER, "CHANNEL STRIP", panel.font(8.5), fl::TERRACOTTA);

        self.eq_display(ui, panel, &painter, setter, p);
        if self.all_bands {
            self.all_band_controls(ui, panel, &painter, setter, p);
        } else {
            self.band_controls(ui, panel, &painter, setter, p);
        }
        self.gate_section(ui, panel, &painter, setter, p);
        self.comp_section(ui, panel, &painter, setter, p);
        self.sc_strip(ui, panel, &painter, setter, p);
        self.output_section(ui, panel, &painter, setter, p);
    }

    // --- EQ display ---------------------------------------------------------------------

    fn eq_display(&mut self, ui: &mut Ui, panel: &Panel, painter: &egui::Painter, setter: &ParamSetter, p: &FChannelParams) {
        let well = fl::bezel(painter, panel, Rect::from_min_size(pos2(20.0, 56.0), vec2(720.0, 248.0)), 12.0);
        let grid_color = fl::WELL_GRID;
        let label = Color32::from_rgb(150, 164, 188);

        // Top bar
        let eq_on = p.eq_on.value();
        fl::step_button(ui, panel, painter, setter, &p.eq_on, Rect::from_min_size(pos2(44.0, 74.0), vec2(40.0, 16.0)), "EQ", CURVE.gamma_multiply(0.85), eq_on).on_hover_text("The EQ section on or off");
        if let Some(f) = self.hover_freq {
            panel.text(painter, 100.0, 82.0, Align2::LEFT_CENTER, &note_text(f), panel.font(9.0), label);
        }
        panel.text(painter, 566.0, 82.0, Align2::RIGHT_CENTER, "VIEW", panel.font(8.0), label);
        for (k, (text, x)) in [("ONE", 572.0), ("ALL", 616.0)].into_iter().enumerate() {
            let r = panel.rect(x, 74.0, 40.0, 16.0);
            let resp = ui.allocate_rect(r, Sense::click()).on_hover_text(if k == 0 { "Controls of the selected band" } else { "Controls of all four bands" });
            if resp.clicked() {
                self.all_bands = k == 1;
            }
            fl::pill(painter, panel, r, text, fl::LAPIS, self.all_bands == (k == 1), resp.hovered());
        }
        let r = panel.rect(668.0, 74.0, 46.0, 16.0);
        let resp = ui.allocate_rect(r, Sense::click()).on_hover_text("Analyzer of the signal after the EQ (pink-weighted)");
        if resp.clicked() {
            self.rta = !self.rta;
        }
        fl::pill(painter, panel, r, "RTA", fl::LAPIS, self.rta, resp.hovered());

        // Grid
        for f in [31.5f32, 63.0, 125.0, 250.0, 500.0, 1000.0, 2000.0, 4000.0, 8000.0, 16_000.0] {
            let x = x_of(f);
            panel.line(painter, (x, GRAPH.top()), (x, GRAPH.bottom()), 1.0, grid_color.gamma_multiply(0.6));
            let t = if f >= 1000.0 { format!("{}K", (f / 1000.0) as i32) } else { format!("{}", f as i32) };
            panel.text(painter, x, GRAPH.bottom() + 12.0, Align2::CENTER_CENTER, &t, panel.font(8.0), label);
        }
        for db in [-12.0f32, -6.0, 0.0, 6.0, 12.0] {
            let y = y_of(db);
            panel.line(painter, (GRAPH.left(), y), (GRAPH.right(), y), 1.0, if db == 0.0 { grid_color.gamma_multiply(1.5) } else { grid_color.gamma_multiply(0.6) });
            panel.text(painter, GRAPH.left() - 6.0, y, Align2::RIGHT_CENTER, &format!("{}", db.abs() as i32), panel.font(8.0), label);
        }
        if self.rta {
            for k in 1..4 {
                let db = -(k as f32) * 24.0;
                let y = GRAPH.top() + (-db / RTA_RANGE) * GRAPH.height();
                panel.text(painter, GRAPH.right() + 6.0, y, Align2::LEFT_CENTER, &format!("{}", -db as i32), panel.font(7.5), label.gamma_multiply(0.7));
            }
        }
        let clip = painter.with_clip_rect(panel.rect(GRAPH.left(), GRAPH.top(), GRAPH.width(), GRAPH.height()));
        let steps = 240;
        let xs: Vec<f32> = (0..=steps).map(|i| GRAPH.left() + GRAPH.width() * i as f32 / steps as f32).collect();
        let sr = self.sample_rate as f64;

        // Analyzer
        if self.rta {
            let mut pts = vec![panel.pos(GRAPH.left(), GRAPH.bottom())];
            for (i, &x) in xs.iter().enumerate() {
                let f0 = f_of(x) as f64;
                let f1 = f_of(xs[(i + 1).min(steps)]) as f64;
                let db = self.analyzer.level_at(f0, f1.max(f0), self.sample_rate);
                let y = GRAPH.top() + (-db / RTA_RANGE).clamp(0.0, 1.0) * GRAPH.height();
                pts.push(panel.pos(x, y));
            }
            pts.push(panel.pos(GRAPH.right(), GRAPH.bottom()));
            let line: Vec<Pos2> = pts[1..pts.len() - 1].to_vec();
            for w in line.windows(2) {
                let quad = vec![w[0], w[1], pos2(w[1].x, panel.pos(0.0, GRAPH.bottom()).y), pos2(w[0].x, panel.pos(0.0, GRAPH.bottom()).y)];
                clip.add(Shape::convex_polygon(quad, Color32::from_rgba_unmultiplied(120, 140, 170, 70), Stroke::NONE));
            }
            clip.add(Shape::line(line, Stroke::new(panel.len(1.0), Color32::from_rgb(120, 140, 170))));
        }

        // Side-chain filter curves, shaded below
        for (sc, color) in [(&p.gate_sc, fl::LAPIS), (&p.comp_sc, fl::TERRACOTTA)] {
            if !sc.on.value() {
                continue;
            }
            let s = sc_settings(sc);
            let pts: Vec<Pos2> = xs.iter().map(|&x| panel.pos(x, y_of(20.0 * (ScFilter::magnitude(&s, f_of(x) as f64, sr) as f32 + 1e-6).log10()))).collect();
            let bottom = panel.pos(0.0, GRAPH.bottom()).y;
            for w in pts.windows(2) {
                clip.add(Shape::convex_polygon(vec![w[0], w[1], pos2(w[1].x, bottom), pos2(w[0].x, bottom)], color.gamma_multiply(0.28), Stroke::NONE));
            }
            clip.add(Shape::line(pts, Stroke::new(panel.len(1.5), color)));
        }

        // The EQ curve
        let filters: Vec<BandFilter> = p.bands.iter().map(|b| BandFilter::design(&band_settings(b), sr)).collect();
        let total = |f: f64| -> f32 { 20.0 * (filters.iter().map(|b| b.magnitude(f, sr)).product::<f64>() as f32 + 1e-9).log10() };
        let curve: Vec<Pos2> = xs.iter().map(|&x| panel.pos(x, y_of(total(f_of(x) as f64)))).collect();
        clip.add(Shape::line(curve, Stroke::new(panel.len(2.0), if eq_on { CURVE } else { CURVE.gamma_multiply(0.35) })));

        // Markers and their interaction
        let marker_pos = |k: usize| -> (f32, f32) {
            let b = &p.bands[k];
            let x = x_of(b.freq.value());
            let y = if b.kind().has_gain() { y_of(b.gain.value()) } else { y_of(20.0 * (filters[k].magnitude(b.freq.value() as f64, sr) as f32 + 1e-9).log10()) };
            (x, y)
        };
        let area = panel.rect(GRAPH.left() - 8.0, GRAPH.top() - 8.0, GRAPH.width() + 16.0, GRAPH.height() + 16.0);
        let resp = ui.allocate_rect(area, Sense::click_and_drag());
        let to_design = |pos: Pos2| pos2((pos.x - panel.rect.left()) / panel.scale, (pos.y - panel.rect.top()) / panel.scale);
        let nearest = |pos: Pos2| -> Option<usize> {
            let d = to_design(pos);
            (0..4)
                .map(|k| {
                    let (x, y) = marker_pos(k);
                    (k, (x - d.x).hypot(y - d.y))
                })
                .filter(|(_, dist)| *dist < 12.0)
                .min_by(|a, b| a.1.total_cmp(&b.1))
                .map(|(k, _)| k)
        };
        self.hover_freq = resp.hover_pos().map(|pos| f_of(to_design(pos).x));
        let mods = ui.input(|i| i.modifiers);
        if resp.drag_started() {
            if let Some(k) = resp.interact_pointer_pos().and_then(nearest) {
                let b = &p.bands[k];
                self.selected = k;
                for q in [&b.freq, &b.gain, &b.q] {
                    setter.begin_set_parameter(q);
                }
                self.drag = Some(MarkerDrag { band: k, start: resp.interact_pointer_pos().unwrap_or_default(), start_freq: b.freq.value(), start_gain: b.gain.value(), start_q: b.q.value(), lock: 0 });
            }
        }
        if let (Some(mut d), Some(pos)) = (self.drag, resp.interact_pointer_pos()) {
            if resp.dragged() {
                let b = &p.bands[d.band];
                let delta = (pos - d.start) / panel.scale;
                if mods.alt {
                    // Q: right narrows
                    setter.set_parameter(&b.q, (d.start_q * 2f32.powf(delta.x / 60.0)).clamp(0.1, 10.0));
                } else {
                    if mods.shift && d.lock == 0 && delta.length() > 4.0 {
                        d.lock = if delta.x.abs() > delta.y.abs() { 1 } else { 2 };
                    }
                    if !mods.shift {
                        d.lock = 0;
                    }
                    if d.lock != 2 {
                        setter.set_parameter(&b.freq, f_of(x_of(d.start_freq) + delta.x).clamp(F_MIN, F_MAX));
                    }
                    if d.lock != 1 && b.kind().has_gain() {
                        setter.set_parameter(&b.gain, (db_of(y_of(d.start_gain) + delta.y) * 10.0).round() / 10.0);
                    }
                }
                self.drag = Some(d);
            }
        }
        if resp.drag_stopped() {
            if let Some(d) = self.drag.take() {
                let b = &p.bands[d.band];
                for q in [&b.freq, &b.gain, &b.q] {
                    setter.end_set_parameter(q);
                }
            }
        }
        if let Some(pos) = resp.interact_pointer_pos() {
            if resp.clicked() {
                if let Some(k) = nearest(pos) {
                    self.selected = k;
                }
            }
            if resp.double_clicked() {
                if let Some(k) = nearest(pos) {
                    self.toggle_band(setter, p, k);
                }
            }
            if resp.secondary_clicked() {
                if let Some(k) = nearest(pos) {
                    let b = &p.bands[k];
                    let n = b.kind.range().step_count() as i32 + 1;
                    set(setter, &b.kind, (b.kind.value() + 1) % n);
                    self.selected = k;
                }
            }
        }
        if resp.hovered() {
            let scroll = ui.input(|i| i.smooth_scroll_delta.y);
            if scroll.abs() > 0.0 {
                let k = resp.hover_pos().and_then(nearest).unwrap_or(self.selected);
                let b = &p.bands[k];
                set(setter, &b.q, (b.q.value() * 2f32.powf(scroll.signum() * if mods.shift { 0.02 } else { 0.1 })).clamp(0.1, 10.0));
            }
        }
        for k in 0..4 {
            let (x, y) = marker_pos(k);
            let on = p.bands[k].on.value();
            let c = panel.pos(x, y.clamp(GRAPH.top(), GRAPH.bottom()));
            let r = panel.len(8.0);
            if k == self.selected {
                painter.circle_stroke(c, r + panel.len(3.0), Stroke::new(panel.len(1.2), Color32::WHITE.gamma_multiply(0.7)));
            }
            if on {
                painter.circle_filled(c, r, BAND_COLORS[k]);
            } else {
                painter.circle_filled(c, r, Color32::from_rgb(30, 40, 60));
                painter.circle_stroke(c, r, Stroke::new(panel.len(1.5), BAND_COLORS[k].gamma_multiply(0.7)));
            }
            painter.text(c, Align2::CENTER_CENTER, &format!("{}", k + 1), panel.font(9.0), if on { Color32::from_gray(25) } else { BAND_COLORS[k] });
        }
        let _ = well;
    }

    fn toggle_band(&self, setter: &ParamSetter, p: &FChannelParams, k: usize) {
        let on = !p.bands[k].on.value();
        set(setter, &p.bands[k].on, on);
        // Switching a band on engages the EQ section
        if on && !p.eq_on.value() {
            set(setter, &p.eq_on, true);
        }
    }

    /// The band number button: lit when on, click to switch.
    fn band_button(&mut self, ui: &mut Ui, panel: &Panel, painter: &egui::Painter, setter: &ParamSetter, p: &FChannelParams, k: usize, area: Rect) {
        let r = panel.rect(area.left(), area.top(), area.width(), area.height());
        let resp = ui.allocate_rect(r, Sense::click()).on_hover_text("Band on/off");
        if resp.clicked() {
            self.toggle_band(setter, p, k);
            self.selected = k;
        }
        fl::pill(painter, panel, r, &format!("{}", k + 1), BAND_COLORS[k].gamma_multiply(0.85), p.bands[k].on.value(), resp.hovered());
    }

    fn band_controls(&mut self, ui: &mut Ui, panel: &Panel, painter: &egui::Painter, setter: &ParamSetter, p: &FChannelParams) {
        let k = self.selected;
        let b = &p.bands[k];
        self.band_button(ui, panel, painter, setter, p, k, Rect::from_min_size(pos2(36.0, 340.0), vec2(48.0, 22.0)));
        fl::step_button(ui, panel, painter, setter, &b.kind, Rect::from_min_size(pos2(94.0, 340.0), vec2(124.0, 22.0)), &crate::params::kind_name(b.kind()).to_uppercase(), INK, false).on_hover_text("Filter type: click for the next, right-click for the previous");
        let has_gain = b.kind().has_gain();
        for (param, label, cx, enabled) in [(&b.gain, "GAIN", 290.0, has_gain), (&b.freq, "FREQ", 390.0, true), (&b.q, "Q", 490.0, true)] {
            panel.text(painter, cx, 322.0, Align2::CENTER_CENTER, label, panel.font(8.0), INK);
            HwKnob::new(param, setter).look(knob_look()).enabled(enabled).show(ui, panel.square(cx, 350.0, 38.0));
            fl::value_box(ui, panel, painter, setter, param, Rect::from_center_size(pos2(cx, 382.0), vec2(74.0, 16.0)), &param.to_string(), BAND_COLORS[k], enabled);
        }
        panel.text(painter, 662.0, 326.0, Align2::CENTER_CENTER, "BAND", panel.font(8.0), INK);
        for j in 0..4 {
            let r = panel.rect(604.0 + j as f32 * 30.0, 340.0, 26.0, 22.0);
            let resp = ui.allocate_rect(r, Sense::click());
            if resp.clicked() {
                self.selected = j;
            }
            fl::pill(painter, panel, r, &format!("{}", j + 1), BAND_COLORS[j].gamma_multiply(0.85), j == k, resp.hovered());
        }
    }

    fn all_band_controls(&mut self, ui: &mut Ui, panel: &Panel, painter: &egui::Painter, setter: &ParamSetter, p: &FChannelParams) {
        for k in 0..4 {
            let x = 28.0 + k as f32 * 178.0;
            let b = &p.bands[k];
            self.band_button(ui, panel, painter, setter, p, k, Rect::from_min_size(pos2(x, 324.0), vec2(30.0, 20.0)));
            fl::step_button(ui, panel, painter, setter, &b.kind, Rect::from_min_size(pos2(x, 352.0), vec2(30.0, 20.0)), short_kind(b.kind()), INK, false).on_hover_text(crate::params::kind_name(b.kind()));
            let has_gain = b.kind().has_gain();
            for (row, (param, label, enabled)) in [(&b.gain, "G", has_gain), (&b.freq, "F", true), (&b.q, "Q", true)].into_iter().enumerate() {
                let y = 324.0 + row as f32 * 24.0;
                panel.text(painter, x + 44.0, y + 9.0, Align2::CENTER_CENTER, label, panel.font(8.0), INK);
                fl::value_box(ui, panel, painter, setter, param, Rect::from_min_size(pos2(x + 54.0, y), vec2(96.0, 18.0)), &param.to_string(), BAND_COLORS[k], enabled);
            }
            if k == self.selected {
                panel.line(painter, (x, 398.0), (x + 150.0, 398.0), 2.0, BAND_COLORS[k]);
            }
        }
    }

    // --- Dynamics -----------------------------------------------------------------------

    fn section_plate(painter: &egui::Painter, panel: &Panel, area: Rect, color: Color32) {
        let r = panel.rect(area.left(), area.top(), area.width(), area.height());
        let corner = egui::CornerRadius::same(panel.len(10.0) as u8);
        painter.rect_filled(r, corner, fl::BEZEL);
        painter.rect_stroke(r, corner, Stroke::new(panel.len(1.2), color.gamma_multiply(0.6)), egui::StrokeKind::Inside);
    }

    fn gate_section(&mut self, ui: &mut Ui, panel: &Panel, painter: &egui::Painter, setter: &ParamSetter, p: &FChannelParams) {
        Self::section_plate(painter, panel, Rect::from_min_size(pos2(20.0, 410.0), vec2(236.0, 168.0)), fl::LAPIS);
        panel.text(painter, 34.0, 425.0, Align2::LEFT_CENTER, "GATE", panel.font(10.0), INK);
        fl::step_button(ui, panel, painter, setter, &p.gate_on, Rect::from_min_size(pos2(80.0, 417.0), vec2(36.0, 16.0)), "ON", fl::LAPIS, p.gate_on.value());
        let mode = if p.gate_mode.value() == GateMode::Gate { "GATE" } else { "EXP" };
        fl::step_button(ui, panel, painter, setter, &p.gate_mode, Rect::from_min_size(pos2(122.0, 417.0), vec2(48.0, 16.0)), mode, fl::LAPIS, true).on_hover_text("Gate (closes to the floor) or Expander (gentle 1:2 downward expansion)");
        fl::well(painter, panel, Rect::from_min_size(pos2(40.0, GATE_SCALE.top - 6.0), vec2(30.0, GATE_SCALE.height + 12.0)));
        fl::bar(painter, panel, 47.0, 16.0, &GATE_SCALE, self.gate_level, fl::LAPIS, false);
        let t = p.gate_threshold.value();
        let text = if t <= MINUS_INF_DB + 0.01 { "-INF".to_owned() } else { format!("{t:.1}") };
        fl::handle(ui, panel, painter, setter, &p.gate_threshold, &[], &GATE_SCALE, 34.0, 42.0, 16.0, fl::LAPIS, &text, "Gate threshold, on the gate's input meter (drag below the scale for minus infinity)");
        for (param, label, cx) in [(&p.gate_floor, "FLOOR", 128.0), (&p.gate_release, "RELEASE", 206.0)] {
            panel.text(painter, cx, 456.0, Align2::CENTER_CENTER, label, panel.font(8.0), INK);
            HwKnob::new(param, setter).look(knob_look()).enabled(p.gate_on.value()).show(ui, panel.square(cx, 488.0, 42.0));
            panel.text(painter, cx, 520.0, Align2::CENTER_CENTER, &param.to_string(), panel.font(8.5), INK);
        }
        self.sc_tab_button(ui, panel, painter, 0, Rect::from_min_size(pos2(132.0, 548.0), vec2(70.0, 18.0)), &p.gate_sc);
    }

    fn comp_section(&mut self, ui: &mut Ui, panel: &Panel, painter: &egui::Painter, setter: &ParamSetter, p: &FChannelParams) {
        Self::section_plate(painter, panel, Rect::from_min_size(pos2(264.0, 410.0), vec2(256.0, 168.0)), fl::TERRACOTTA);
        panel.text(painter, 278.0, 425.0, Align2::LEFT_CENTER, "COMP", panel.font(10.0), INK);
        fl::step_button(ui, panel, painter, setter, &p.comp_on, Rect::from_min_size(pos2(326.0, 417.0), vec2(36.0, 16.0)), "ON", fl::TERRACOTTA, p.comp_on.value());
        let vox = p.comp_mode.value() == CompMode::Vox;
        fl::step_button(ui, panel, painter, setter, &p.comp_mode, Rect::from_min_size(pos2(368.0, 417.0), vec2(52.0, 16.0)), if vox { "VOX" } else { "COMP" }, fl::TERRACOTTA, true).on_hover_text("Comp: threshold, ratio, attack and release. Vox: the ratio follows the threshold, made for vocals");
        fl::well(painter, panel, Rect::from_min_size(pos2(284.0, COMP_SCALE.top - 6.0), vec2(30.0, COMP_SCALE.height + 12.0)));
        fl::bar(painter, panel, 291.0, 16.0, &COMP_SCALE, self.comp_level, fl::TERRACOTTA, false);
        fl::handle(ui, panel, painter, setter, &p.comp_threshold, &[], &COMP_SCALE, 278.0, 42.0, 16.0, fl::TERRACOTTA, &format!("{:.1}", p.comp_threshold.value()), "Compressor threshold, on the compressor's input meter");
        let on = p.comp_on.value();
        let ratio_text = if vox { { let r = breakers_dsp::florence::vox_local_ratio(self.comp_level - p.comp_threshold.value()); if r.is_infinite() { "AUTO INF".to_owned() } else { format!("AUTO {r:.1}") } } } else { p.comp_ratio.to_string() };
        for (param, label, cx, enabled, text) in [
            (&p.comp_ratio, "RATIO", 356.0, on && !vox, ratio_text),
            (&p.comp_attack, "ATTACK", 422.0, on, p.comp_attack.to_string()),
            (&p.comp_release, "RELEASE", 488.0, on && !p.comp_arc.value(), if p.comp_arc.value() { "ARC".to_owned() } else { p.comp_release.to_string() }),
        ] {
            panel.text(painter, cx, 456.0, Align2::CENTER_CENTER, label, panel.font(8.0), INK);
            HwKnob::new(param, setter).look(knob_look()).enabled(enabled).show(ui, panel.square(cx, 488.0, 40.0));
            panel.text(painter, cx, 520.0, Align2::CENTER_CENTER, &text, panel.font(8.5), INK);
        }
        fl::step_button(ui, panel, painter, setter, &p.comp_arc, Rect::from_min_size(pos2(462.0, 532.0), vec2(48.0, 16.0)), "ARC", fl::TERRACOTTA, p.comp_arc.value()).on_hover_text("Automatic release: quick after short peaks, slow on sustained level");
        self.sc_tab_button(ui, panel, painter, 1, Rect::from_min_size(pos2(376.0, 552.0), vec2(70.0, 18.0)), &p.comp_sc);
    }

    fn sc_tab_button(&mut self, ui: &mut Ui, panel: &Panel, painter: &egui::Painter, tab: usize, area: Rect, sc: &ScParams) {
        let r = panel.rect(area.left(), area.top(), area.width(), area.height());
        let resp = ui.allocate_rect(r, Sense::click()).on_hover_text("Show this side chain's controls below");
        if resp.clicked() {
            self.sc_tab = tab;
        }
        let color = if tab == 0 { fl::LAPIS } else { fl::TERRACOTTA };
        let text = if sc.on.value() { "SC ON" } else { "SC" };
        fl::pill(painter, panel, r, text, color, self.sc_tab == tab, resp.hovered());
    }

    fn sc_strip(&mut self, ui: &mut Ui, panel: &Panel, painter: &egui::Painter, setter: &ParamSetter, p: &FChannelParams) {
        let (sc, color, name) = if self.sc_tab == 0 { (&p.gate_sc, fl::LAPIS, "GATE SIDE CHAIN") } else { (&p.comp_sc, fl::TERRACOTTA, "COMP SIDE CHAIN") };
        Self::section_plate(painter, panel, Rect::from_min_size(pos2(20.0, 586.0), vec2(500.0, 64.0)), color);
        panel.text(painter, 34.0, 600.0, Align2::LEFT_CENTER, name, panel.font(8.0), color);
        fl::step_button(ui, panel, painter, setter, &sc.on, Rect::from_min_size(pos2(34.0, 614.0), vec2(40.0, 22.0)), "ON", color, sc.on.value()).on_hover_text("The side-chain filter");
        let src = match sc.source.value() {
            ScSource::Int => "INT",
            ScSource::PreEq => "PRE-EQ",
            ScSource::Ext => "EXT",
        };
        fl::step_button(ui, panel, painter, setter, &sc.source, Rect::from_min_size(pos2(82.0, 614.0), vec2(66.0, 22.0)), src, color, true).on_hover_text("Internal (the dynamics' own input), Pre-EQ (the input before the EQ) or External (the side-chain input)");
        if sc.source.value() == ScSource::Ext && !self.shared.sc_connected.load(Ordering::Relaxed) {
            panel.text(painter, 115.0, 600.0, Align2::CENTER_CENTER, "NO INPUT", panel.font(7.5), fl::CRIMSON);
        }
        fl::step_button(ui, panel, painter, setter, &sc.listen, Rect::from_min_size(pos2(156.0, 614.0), vec2(60.0, 22.0)), "LISTEN", color, sc.listen.value()).on_hover_text("Hear the side chain, to find its frequency");
        let kind = match sc.kind.value() {
            ScType::Hpf => "HPF",
            ScType::Lpf => "LPF",
            ScType::Bpf => "BPF",
            ScType::Brf => "BRF",
        };
        fl::step_button(ui, panel, painter, setter, &sc.kind, Rect::from_min_size(pos2(226.0, 614.0), vec2(52.0, 22.0)), kind, color, false).on_hover_text("High-pass, low-pass, band-pass or band-reject");
        let band = matches!(sc.kind.value(), ScType::Bpf | ScType::Brf);
        panel.text(painter, 334.0, 602.0, Align2::CENTER_CENTER, "FREQ", panel.font(7.5), INK);
        fl::value_box(ui, panel, painter, setter, &sc.freq, Rect::from_min_size(pos2(292.0, 612.0), vec2(84.0, 22.0)), &sc.freq.to_string(), color, true);
        panel.text(painter, 422.0, 602.0, Align2::CENTER_CENTER, "BW (OCT)", panel.font(7.5), INK);
        fl::value_box(ui, panel, painter, setter, &sc.bw, Rect::from_min_size(pos2(390.0, 612.0), vec2(64.0, 22.0)), &sc.bw.to_string(), color, band);
        let other = if self.sc_tab == 0 { 1 } else { 0 };
        let r = panel.rect(466.0, 614.0, 44.0, 22.0);
        let resp = ui.allocate_rect(r, Sense::click()).on_hover_text("Show the other side chain");
        if resp.clicked() {
            self.sc_tab = other;
        }
        fl::pill(painter, panel, r, if other == 0 { "GATE" } else { "COMP" }, if other == 0 { fl::LAPIS } else { fl::TERRACOTTA }, false, resp.hovered());
    }

    // --- Output -------------------------------------------------------------------------

    fn output_section(&mut self, ui: &mut Ui, panel: &Panel, painter: &egui::Painter, setter: &ParamSetter, p: &FChannelParams) {
        Self::section_plate(painter, panel, Rect::from_min_size(pos2(528.0, 410.0), vec2(212.0, 240.0)), INK);
        let eq_first = p.order.value() == Order::EqDyn;
        fl::step_button(ui, panel, painter, setter, &p.order, Rect::from_min_size(pos2(540.0, 418.0), vec2(72.0, 18.0)), if eq_first { "EQ > DYN" } else { "DYN > EQ" }, INK, false).on_hover_text("Signal path: the EQ before the dynamics (with the clip guard on the output) or after them");

        // Total attenuation
        panel.text(painter, 556.0, 444.0, Align2::CENTER_CENTER, "ATTEN", panel.font(7.5), INK);
        fl::well(painter, panel, Rect::from_min_size(pos2(542.0, ATTEN_SCALE.top - 4.0), vec2(28.0, ATTEN_SCALE.height + 8.0)));
        fl::bar(painter, panel, 548.0, 16.0, &ATTEN_SCALE, self.gr, fl::CRIMSON, true);
        for db in [6.0f32, 12.0, 24.0, 36.0] {
            let y = ATTEN_SCALE.y(-db);
            panel.text(painter, 574.0, y, Align2::LEFT_CENTER, &format!("{}", db as i32), panel.font(7.0), fl::MUTED);
        }
        let gr_text = if self.gr_hold < 0.05 { "0.0".to_owned() } else { format!("{:.1}", -self.gr_hold) };
        if fl::readout(ui, painter, panel, 556.0, 604.0, &gr_text, 9.5, INK, "Peak total attenuation (gate, compressor, clip guard): click to reset").clicked() {
            self.gr_hold = 0.0;
        }

        // Output meters with the fader on them
        panel.text(painter, 642.0, 426.0, Align2::CENTER_CENTER, "OUT", panel.font(8.0), INK);
        panel.text(painter, 642.0, 440.0, Align2::CENTER_CENTER, &format!("{:.1}", p.output.value()), panel.font(9.5), INK);
        // Clip guard light (EQ first) or clip indicator (EQ last, click to trim the fader)
        let light = panel.rect(668.0, 420.0, 26.0, 10.0);
        let (lamp, tip) = if eq_first {
            let c = if self.limit > 2.0 { fl::CRIMSON } else if self.limit > 0.05 { fl::GOLD } else { Color32::from_gray(30) };
            (c, format!("Clip guard: {:.1} dB of limiting (yellow is fine, red: lower the fader)", self.limit))
        } else {
            (if self.over > 0.05 { fl::CRIMSON } else { Color32::from_gray(30) }, format!("Clipping by {:.1} dB: click to lower the fader by that much", self.over))
        };
        painter.rect_filled(light, egui::CornerRadius::same(panel.len(4.0) as u8), lamp);
        let resp = ui.allocate_rect(light.expand(panel.len(3.0)), Sense::click()).on_hover_text(tip);
        if resp.clicked() {
            if !eq_first && self.over > 0.05 {
                set(setter, &p.output, (p.output.value() - self.over).max(-30.0));
            }
            self.over = 0.0;
        }
        fl::well(painter, panel, Rect::from_min_size(pos2(622.0, METER_SCALE.top - 4.0), vec2(40.0, METER_SCALE.height + 8.0)));
        fl::bar(painter, panel, 628.0, 13.0, &METER_SCALE, self.output[0], fl::GOLD, false);
        fl::bar(painter, panel, 643.0, 13.0, &METER_SCALE, self.output[1], fl::GOLD, false);
        for db in [30.0f32, 15.0, 0.0, -15.0, -30.0] {
            let y = FADER_SCALE.y(db);
            panel.line(painter, (664.0, y), (668.0, y), 1.0, fl::MUTED);
            panel.text(painter, 670.0, y, Align2::LEFT_CENTER, &format!("{}", db as i32), panel.font(7.0), fl::MUTED);
        }
        fl::handle(ui, panel, painter, setter, &p.output, &[], &FADER_SCALE, 618.0, 48.0, 14.0, fl::TERRACOTTA, "", "Output fader (also the makeup gain for the compression)");
        for (k, x) in [(0usize, 628.0), (1, 658.0)] {
            if fl::readout(ui, painter, panel, x, 604.0, &fl::peak_text(self.output_hold[k]), 8.5, INK, "Peak output: click to reset").clicked() {
                self.output_hold = [-150.0; 2];
            }
        }

        // Phase, image and bypass
        fl::step_button(ui, panel, painter, setter, &p.phase, Rect::from_min_size(pos2(540.0, 622.0), vec2(36.0, 18.0)), "\u{00D8}", INK, p.phase.value()).on_hover_text("Phase reverse");
        let mono_in = self.shared.mono_in.load(Ordering::Relaxed);
        panel.text(painter, 712.0, 460.0, Align2::CENTER_CENTER, if mono_in { "PAN" } else { "ROTATE" }, panel.font(7.5), INK);
        HwKnob::new(&p.rotate, setter).look(knob_look()).show(ui, panel.square(712.0, 488.0, 36.0)).on_hover_text(if mono_in { "Pan the mono source between the speakers" } else { "Rotate the stereo image (keeps its width; not a balance control)" });
        panel.text(painter, 712.0, 516.0, Align2::CENTER_CENTER, &p.rotate.to_string(), panel.font(8.0), INK);
        fl::step_button(ui, panel, painter, setter, &p.bypass, Rect::from_min_size(pos2(684.0, 622.0), vec2(48.0, 18.0)), "BYPASS", fl::CRIMSON, p.bypass.value());
    }
}

fn short_kind(k: breakers_dsp::florence::BandKind) -> &'static str {
    use breakers_dsp::florence::BandKind::*;
    match k {
        Bell => "BL",
        LowShelf => "LS",
        LowResShelf => "LR",
        HighPass => "HP",
        HighShelf => "HS",
        HighResShelf => "HR",
        LowPass => "LP",
    }
}
