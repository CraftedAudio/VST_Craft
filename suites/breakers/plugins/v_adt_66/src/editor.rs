//! The V-ADT 66 front panel: a dark display with the tape heads on a millisecond ruler, the
//! input and output meters, a strip per path (SRC, ADT, ADT 2) and the Varispeed and LFO in
//! the middle.
//!
//! The panel is drawn in design units (see `DESIGN`) and scales with the window. The toolbar
//! above it holds presets, undo/redo and A/B.

use crate::params::{LfoShape, StripParams, VAdt66Params, VarispeedMode};
use crate::Shared;
use breakers_dsp::adt::{Adt, MAX_RANGE_MS, POSITION_RANGE_MS};
use breakers_kit::controls::{led_ladder, set_once, DialScale};
use breakers_kit::panel::keep_aspect;
use breakers_kit::{toolbar, Faceplate, Fader, Finish, HwKnob, KnobLook, LampButton, Panel};
use craft_gui::history::History as UndoHistory;
use craft_gui::presets::PresetBrowser;
use craft_gui::theme;
use egui::{pos2, vec2, Align2, Color32, CornerRadius, Painter, Rect, Sense, Shape, Stroke, StrokeKind, Ui, Vec2};
use nice_plug::context::gui::GuiContext;
use nice_plug::prelude::*;
use nice_plug_egui::resizable_window::ResizableWindow;
use nice_plug_egui::{create_egui_editor, EguiEditor, EguiEditorState, EguiNiceSettings, NiceEguiApp};
use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::time::{Duration, Instant};

/// The panel's design size (its proportions are kept when the window is resized).
const DESIGN: Vec2 = vec2(1240.0, 600.0);
const TOOLBAR: f32 = 30.0;

const FACEPLATE: Faceplate = Faceplate { base: Color32::from_rgb(54, 64, 62), ink: Color32::from_rgb(232, 226, 208), accent: Color32::from_rgb(232, 170, 70), finish: Finish::Satin, corner: 8.0 };
const AMBER: Color32 = Color32::from_rgb(240, 176, 70);
const ADT2_COLOR: Color32 = Color32::from_rgb(120, 200, 230);
const SRC_COLOR: Color32 = Color32::from_rgb(225, 225, 215);

/// The display ruler: ms at its ends and their x positions (design units).
const RULER_MS: (f32, f32) = (-40.0, 80.0);
const RULER_X: (f32, f32) = (90.0, 1150.0);
const RULER_Y: f32 = 150.0;

fn ms_x(ms: f32) -> f32 {
    RULER_X.0 + (ms - RULER_MS.0) / (RULER_MS.1 - RULER_MS.0) * (RULER_X.1 - RULER_X.0)
}

fn x_ms(x: f32) -> f32 {
    RULER_MS.0 + (x - RULER_X.0) / (RULER_X.1 - RULER_X.0) * (RULER_MS.1 - RULER_MS.0)
}

pub fn default_state() -> Arc<EguiEditorState> {
    craft_gui::window::editor_state(DESIGN, TOOLBAR)
}

pub fn create(params: Arc<VAdt66Params>, shared: Arc<Shared>, state: Arc<EguiEditorState>) -> Option<EguiEditor<VAdt66Editor>> {
    let mut hint = ResizeHint::default();
    hint.can_resize = true;
    hint.can_resize_horizontally = true;
    hint.can_resize_vertically = true;
    let repaint = shared.repaint.clone();
    let undo = UndoHistory::new(params.as_ref());
    create_egui_editor(
        state,
        repaint,
        EguiNiceSettings::new().with_tile("V-ADT 66").with_resize_hint(hint),
        VAdt66Editor {
            params,
            shared,
            gui: None,
            undo,
            presets: PresetBrowser::new(crate::factory::PLUGIN, env!("CARGO_PKG_VERSION"), crate::factory::FACTORY, crate::factory::NOT_IN_PRESETS),
            input_db: [-120.0; 2],
            output_db: [-120.0; 2],
            last_frame: Instant::now(),
        },
    )
}

pub struct VAdt66Editor {
    params: Arc<VAdt66Params>,
    shared: Arc<Shared>,
    gui: Option<GuiContext>,
    undo: UndoHistory,
    presets: PresetBrowser,
    /// Held meter peaks, dB.
    input_db: [f32; 2],
    output_db: [f32; 2],
    last_frame: Instant,
}

impl NiceEguiApp for VAdt66Editor {
    fn build(
        &mut self,
        egui_ctx: egui::Context,
        nice_gui_ctx: GuiContext,
        _frame: &mut nice_plug_egui::Frame,
    ) -> Result<(), nice_plug_egui::baseview::HandlerError> {
        theme::apply(&egui_ctx);
        self.gui = Some(nice_gui_ctx);
        Ok(())
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut nice_plug_egui::Frame) {
        let Some(gui) = self.gui.clone() else { return };
        let now = Instant::now();
        let dt = now.duration_since(self.last_frame).as_secs_f32().min(0.1);
        self.last_frame = now;
        for c in 0..2 {
            let fall = 30.0 * dt;
            let i = 20.0 * (self.shared.input_peak[c].swap(0.0, Ordering::Relaxed) + 1e-9).log10();
            self.input_db[c] = i.max(self.input_db[c] - fall);
            let o = 20.0 * (self.shared.output_peak[c].swap(0.0, Ordering::Relaxed) + 1e-9).log10();
            self.output_db[c] = o.max(self.output_db[c] - fall);
        }
        let active = self.input_db.iter().chain(&self.output_db).any(|&d| d > -90.0);

        let params = self.params.clone();
        ResizableWindow::new("v_adt_66").min_size(DESIGN * 0.5 + vec2(0.0, TOOLBAR)).show(ui, |ui| {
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
        // The heads move with the LFO even without signal, so keep drawing while it runs
        if active || params.lfo_on.value() || self.undo.is_pending() {
            ui.ctx().request_repaint_after(Duration::from_millis(16));
        }
    }
}

impl VAdt66Editor {
    fn panel(&mut self, ui: &mut Ui, panel: &Panel, setter: &ParamSetter, p: &VAdt66Params) {
        let painter = ui.painter_at(panel.rect);
        let ink = FACEPLATE.ink;
        let dim = ink.gamma_multiply(0.7);
        FACEPLATE.paint(&painter, panel);
        panel.screws(&painter, 12.0, 5.0);
        panel.series_badge(&painter, 620.0, 17.0, &crate::SERIES, 8.0, AMBER);

        self.display(ui, panel, setter, p);

        // Meters
        self.meter(&painter, panel, 70.0, "INPUT", self.input_db);
        self.meter(&painter, panel, 1182.0, "OUTPUT", self.output_db);

        // Input source (only for a stereo input) and monitor
        let mono_in = self.shared.mono_in.load(Ordering::Relaxed);
        panel.label(&painter, 70.0, 490.0, "IN SOURCE", 9.0, ink);
        for (i, text) in ["LEFT", "L+R", "RIGHT"].iter().enumerate() {
            let r = panel.rect(40.0, 502.0 + 26.0 * i as f32, 60.0, 21.0);
            LampButton::new(&p.input, setter).selects(i).lamp(AMBER).text(text).show(ui, r);
            if mono_in {
                painter.rect_filled(r.expand(panel.len(2.0)), 0.0, FACEPLATE.base.gamma_multiply(0.75));
            }
        }
        let mono_out = self.shared.mono_out.load(Ordering::Relaxed);
        panel.label(&painter, 1182.0, 490.0, "MONITOR", 9.0, ink);
        for (i, text) in ["STEREO", "MONO"].iter().enumerate() {
            let r = panel.rect(1150.0, 502.0 + 26.0 * i as f32, 64.0, 21.0);
            LampButton::new(&p.monitor, setter).selects(i).lamp(AMBER).text(text).show(ui, r);
            if mono_out {
                painter.rect_filled(r.expand(panel.len(2.0)), 0.0, FACEPLATE.base.gamma_multiply(0.75));
            }
        }

        // Strips
        self.strip(ui, panel, setter, 190.0, "SRC", SRC_COLOR, &p.src, true);
        self.strip(ui, panel, setter, 950.0, "ADT", AMBER, &p.adt, true);
        self.strip(ui, panel, setter, 1068.0, "ADT 2", ADT2_COLOR, &p.adt2_strip, p.adt2.value());

        // Center: Varispeed and LFO
        let center = Rect::from_min_size(pos2(262.0, 196.0), vec2(628.0, 394.0));
        let c = panel.rect(center.min.x, center.min.y, center.width(), center.height());
        painter.rect_filled(c, CornerRadius::same(panel.len(8.0) as u8), Color32::from_black_alpha(45));
        painter.rect_stroke(c, CornerRadius::same(panel.len(8.0) as u8), Stroke::new(panel.len(1.0), Color32::from_white_alpha(25)), StrokeKind::Inside);
        panel.label(&painter, 576.0, 214.0, "VARISPEED", 14.0, ink);
        LampButton::new(&p.live, setter).lamp(Color32::from_rgb(255, 90, 60)).text("LIVE").show(ui, panel.rect(282.0, 206.0, 56.0, 22.0));
        LampButton::new(&p.adt2, setter).lamp(ADT2_COLOR).text("ADT 2").show(ui, panel.rect(814.0, 206.0, 56.0, 22.0));

        let range = p.vs_range.value();
        let labels = [format!("-{range}"), "0".to_owned(), format!("+{range}")];
        let label_refs: Vec<&str> = labels.iter().map(String::as_str).collect();
        let big = KnobLook::knurled().colors(Color32::from_gray(150), Color32::from_gray(185), Color32::from_gray(30));
        let response = HwKnob::new(&p.varispeed, setter).look(big).scale(DialScale::ticks(41, dim).labels(&label_refs)).show(ui, panel.square(576.0, 345.0, 205.0));
        if p.vs_mode.value() == VarispeedMode::Touch && response.drag_stopped() {
            set_once(setter, &p.varispeed, p.varispeed.preview_normalized(0.0));
        }
        panel.label(&painter, 576.0, 462.0, "ms", 9.0, dim);
        LampButton::new(&p.vs_mode, setter).selects(0).lamp(AMBER).text("LATCH").show(ui, panel.rect(300.0, 430.0, 62.0, 22.0));
        LampButton::new(&p.vs_mode, setter).selects(1).lamp(AMBER).text("TOUCH").show(ui, panel.rect(366.0, 430.0, 62.0, 22.0));
        let small = KnobLook::skirted().colors(Color32::from_gray(24), Color32::from_gray(40), ink);
        HwKnob::new(&p.vs_range, setter).look(small.clone()).scale(DialScale::ticks(5, dim)).show(ui, panel.square(822.0, 425.0, 52.0));
        panel.label(&painter, 822.0, 460.0, &format!("RANGE +/-{range}"), 8.0, ink);

        // LFO row
        let lfo_on = p.lfo_on.value();
        panel.section(&painter, Rect::from_min_size(pos2(276.0, 488.0), vec2(600.0, 90.0)), "LFO", 10.0, ink, FACEPLATE.base);
        LampButton::new(&p.lfo_on, setter).lamp(Color32::from_rgb(120, 230, 100)).text("ON").show(ui, panel.rect(292.0, 520.0, 44.0, 24.0));
        HwKnob::new(&p.lfo_range, setter).look(small.clone()).scale(DialScale::ticks(5, dim)).enabled(lfo_on).show(ui, panel.square(380.0, 527.0, 46.0));
        panel.label(&painter, 380.0, 562.0, &format!("RANGE +/-{}", p.lfo_range.value()), 8.0, ink);
        let sync = p.lfo_sync.value();
        if sync {
            HwKnob::new(&p.lfo_bars, setter).look(small.clone()).scale(DialScale::ticks(14, dim)).enabled(lfo_on).show(ui, panel.square(462.0, 527.0, 46.0));
            panel.label(&painter, 462.0, 562.0, &format!("{} BARS", p.lfo_bars.to_string()), 8.0, ink);
        } else {
            HwKnob::new(&p.lfo_rate, setter).look(small).scale(DialScale::ticks(5, dim)).enabled(lfo_on).show(ui, panel.square(462.0, 527.0, 46.0));
            panel.label(&painter, 462.0, 562.0, &format!("RATE {:.2} Hz", p.lfo_rate.value()), 8.0, ink);
        }
        panel.label(&painter, 648.0, 506.0, "SHAPE", 8.0, dim);
        let current = p.lfo_shape.value();
        for (i, shape) in [LfoShape::Sine, LfoShape::Triangle, LfoShape::ReverseSine, LfoShape::ReverseTriangle, LfoShape::Random].iter().enumerate() {
            let r = panel.rect(522.0 + 52.0 * i as f32, 518.0, 46.0, 28.0);
            LampButton::new(&p.lfo_shape, setter).selects(i).lamp(AMBER).show(ui, r);
            let color = if current == *shape { Color32::from_gray(25) } else { Color32::from_gray(190) };
            shape_glyph(&painter, r.shrink(panel.len(8.0)), *shape, color, panel.len(1.6));
        }
        LampButton::new(&p.lfo_sync, setter).lamp(AMBER).text("SYNC").show(ui, panel.rect(796.0, 520.0, 60.0, 24.0));

        // Name plate
        panel.text(&painter, 1215.0, 586.0, Align2::RIGHT_CENTER, "TAPE DOUBLE TRACKER", panel.font(8.0), dim);
    }

    /// The display: the ruler, the source head and the draggable ADT heads, with the reach of
    /// the Varispeed and LFO and where each double is right now.
    fn display(&self, ui: &mut Ui, panel: &Panel, setter: &ParamSetter, p: &VAdt66Params) {
        let painter = ui.painter_at(panel.rect);
        let area = panel.rect(28.0, 30.0, 1184.0, 154.0);
        painter.rect_filled(area, CornerRadius::same(panel.len(6.0) as u8), Color32::from_rgb(16, 18, 18));
        painter.rect_stroke(area, CornerRadius::same(panel.len(6.0) as u8), Stroke::new(panel.len(2.0), Color32::from_black_alpha(160)), StrokeKind::Inside);
        let font = panel.font(9.0);
        panel.text(&painter, 44.0, 44.0, Align2::LEFT_CENTER, "V-ADT 66", panel.font(16.0), AMBER);
        let live = p.live.value();

        // What the doubles can reach
        let (lo, hi) = Adt::delay_limits(live);
        if lo > RULER_MS.0 {
            let r = Rect::from_min_max(panel.pos(ms_x(RULER_MS.0), 60.0), panel.pos(ms_x(lo), RULER_Y));
            painter.rect_filled(r, 0.0, Color32::from_black_alpha(120));
            painter.text(r.center(), Align2::CENTER_CENTER, "LIVE: AFTER THE SOURCE ONLY", font.clone(), Color32::from_rgb(255, 120, 90).gamma_multiply(0.8));
        }

        // Ruler
        let tick = Stroke::new(panel.len(1.0), Color32::from_gray(150));
        painter.line_segment([panel.pos(RULER_X.0, RULER_Y), panel.pos(RULER_X.1, RULER_Y)], tick);
        let mut ms = RULER_MS.0;
        while ms <= RULER_MS.1 + 0.01 {
            let x = ms_x(ms);
            let major = (ms as i32) % 10 == 0;
            painter.line_segment([panel.pos(x, RULER_Y), panel.pos(x, RULER_Y + if major { 8.0 } else { 4.0 })], tick);
            if major {
                let color = if ms < 0.0 { Color32::from_rgb(230, 110, 90) } else { Color32::from_gray(190) };
                panel.text(&painter, x, RULER_Y + 18.0, Align2::CENTER_CENTER, &format!("{}", ms as i32), font.clone(), color);
            }
            ms += 5.0;
        }
        panel.text(&painter, RULER_X.0 - 30.0, RULER_Y + 18.0, Align2::CENTER_CENTER, "[ms]", font.clone(), Color32::from_gray(150));
        panel.text(&painter, RULER_X.1 + 30.0, RULER_Y + 18.0, Align2::CENTER_CENTER, "[ms]", font.clone(), Color32::from_gray(150));

        // The source head, fixed at 0
        let src = panel.rect(ms_x(0.0) - 24.0, 36.0, 48.0, 24.0);
        painter.rect_filled(src, CornerRadius::same(panel.len(3.0) as u8), Color32::from_gray(200));
        painter.text(src.center(), Align2::CENTER_CENTER, "SRC", panel.font(10.0), Color32::from_gray(30));
        painter.line_segment([panel.pos(ms_x(0.0), 60.0), panel.pos(ms_x(0.0), RULER_Y)], Stroke::new(panel.len(1.0), Color32::from_white_alpha(60)));

        // The doubles
        let reach = p.vs_range.value() as f32 + if p.lfo_on.value() { p.lfo_range.value() as f32 } else { 0.0 };
        let doubles: Vec<(usize, &FloatParam, Color32, &str)> = if p.adt2.value() { vec![(1, &p.position2, ADT2_COLOR, "ADT 2"), (0, &p.position, AMBER, "ADT")] } else { vec![(0, &p.position, AMBER, "ADT")] };
        for (k, param, color, name) in doubles {
            let pos = param.value();
            let pos = if live { pos.abs() } else { pos };
            let row = 70.0 + 34.0 * k as f32;
            // Reach of the Varispeed and LFO around the position
            let (a, b) = ((pos - reach).max(lo).max(RULER_MS.0), (pos + reach).min(hi).min(RULER_MS.1));
            painter.rect_filled(Rect::from_min_max(panel.pos(ms_x(a), RULER_Y - 6.0), panel.pos(ms_x(b), RULER_Y)), 0.0, color.gamma_multiply(0.3));
            // Where the double is right now
            let now = self.shared.offsets[k].load(Ordering::Relaxed).clamp(RULER_MS.0, RULER_MS.1);
            painter.line_segment([panel.pos(ms_x(now), row + 26.0), panel.pos(ms_x(now), RULER_Y + 4.0)], Stroke::new(panel.len(2.0), color));
            // The head: drag it along the ruler to set the position
            let head = panel.rect(ms_x(pos) - 34.0, row, 68.0, 26.0);
            let response = ui.allocate_rect(head, Sense::click_and_drag());
            if response.drag_started() {
                setter.begin_set_parameter(param);
            }
            if response.dragged() {
                if let Some(at) = response.interact_pointer_pos() {
                    let x = (at.x - panel.rect.min.x) / panel.scale;
                    let mut ms = x_ms(x).clamp(-POSITION_RANGE_MS, POSITION_RANGE_MS);
                    if ui.input(|i| i.modifiers.shift) {
                        ms = (ms * 2.0).round() / 2.0;
                    }
                    setter.set_parameter(param, ms);
                }
            }
            if response.drag_stopped() {
                setter.end_set_parameter(param);
            }
            if response.clicked() && ui.input(|i| i.modifiers.command) {
                set_once(setter, param, param.default_normalized_value());
            }
            let fill = if response.hovered() || response.dragged() { color } else { color.gamma_multiply(0.85) };
            painter.rect_filled(head, CornerRadius::same(panel.len(3.0) as u8), fill);
            painter.text(head.center(), Align2::CENTER_CENTER, format!("{name} {pos:+.1}"), panel.font(9.5), Color32::from_gray(20));
            response.on_hover_text("Drag along the ruler to place the double (Shift: half-ms steps; Ctrl+click: default)");
        }
        panel.text(&painter, 1196.0, 44.0, Align2::RIGHT_CENTER, &format!("MAX RANGE +/-{} ms", MAX_RANGE_MS as i32), panel.font(8.0), Color32::from_gray(120));
    }

    fn meter(&self, painter: &Painter, panel: &Panel, cx: f32, title: &str, db: [f32; 2]) {
        let ink = FACEPLATE.ink;
        panel.label(painter, cx, 212.0, title, 9.0, ink);
        let well = panel.rect(cx - 28.0, 224.0, 56.0, 250.0);
        painter.rect_filled(well, CornerRadius::same(panel.len(4.0) as u8), Color32::from_rgb(14, 16, 16));
        let segs: Vec<(f32, Color32)> = (0..24)
            .map(|i| {
                let t = -46.0 + 2.0 * i as f32;
                let c = if t >= -2.0 { Color32::from_rgb(255, 70, 50) } else if t >= -12.0 { AMBER } else { Color32::from_rgb(110, 220, 90) };
                (t, c)
            })
            .collect();
        for c in 0..2 {
            led_ladder(painter, panel.rect(cx - 20.0 + 22.0 * c as f32, 232.0, 16.0, 234.0), db[c], &segs, true);
        }
        for (t, text) in [(0.0, "0"), (-12.0, "12"), (-24.0, "24"), (-36.0, "36")] {
            let y = 232.0 + 234.0 * (1.0 - (t + 47.0) / 48.0);
            panel.text(painter, cx + 34.0, y, Align2::LEFT_CENTER, text, panel.font(7.0), ink.gamma_multiply(0.7));
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn strip(&self, ui: &mut Ui, panel: &Panel, setter: &ParamSetter, cx: f32, title: &str, color: Color32, s: &StripParams, on: bool) {
        let painter = ui.painter_at(panel.rect);
        let ink = FACEPLATE.ink;
        let dim = ink.gamma_multiply(0.7);
        let frame = panel.rect(cx - 52.0, 196.0, 104.0, 394.0);
        painter.rect_filled(frame, CornerRadius::same(panel.len(8.0) as u8), Color32::from_black_alpha(35));
        panel.label(&painter, cx, 214.0, title, 14.0, color);
        let small = KnobLook::chicken_head().colors(Color32::from_gray(20), Color32::from_gray(36), ink);
        panel.label(&painter, cx, 238.0, "PAN", 8.0, dim);
        HwKnob::new(&s.pan, setter).look(small.clone()).scale(DialScale::ticks(11, dim).labels(&["L", "C", "R"])).enabled(on).show(ui, panel.square(cx, 272.0, 62.0));
        panel.label(&painter, cx, 310.0, "DRIVE", 8.0, dim);
        HwKnob::new(&s.drive, setter).look(small).scale(DialScale::ticks(7, dim).labels(&["0", "30"])).enabled(on).show(ui, panel.square(cx, 344.0, 62.0));
        LampButton::new(&s.mute, setter).lamp(Color32::from_rgb(255, 80, 50)).text("MUTE").show(ui, panel.rect(cx - 46.0, 384.0, 44.0, 22.0));
        LampButton::new(&s.phase, setter).lamp(AMBER).text("\u{00D8}").show(ui, panel.rect(cx + 2.0, 384.0, 44.0, 22.0));
        Fader::new(&s.level, setter).cap(Color32::from_gray(210)).ticks(9, dim).show(ui, panel.rect(cx - 18.0, 418.0, 36.0, 162.0));
        let level_y = |db: f32| 418.0 + 162.0 - (162.0 * 0.12) / 2.0 - (162.0 - 162.0 * 0.12) * s.level.preview_normalized(db);
        for (db, text) in [(12.0, "+12"), (0.0, "0"), (-20.0, "-20"), (breakers_dsp::adt::LEVEL_OFF_DB, "-inf")] {
            panel.text(&painter, cx + 24.0, level_y(db), Align2::LEFT_CENTER, text, panel.font(7.0), dim);
        }
        if !on {
            painter.rect_filled(frame, CornerRadius::same(panel.len(8.0) as u8), FACEPLATE.base.gamma_multiply(0.6));
            painter.text(frame.center(), Align2::CENTER_CENTER, "ADT 2 OFF", panel.font(10.0), ink.gamma_multiply(0.6));
        }
    }
}

/// A small drawing of an LFO shape.
fn shape_glyph(painter: &Painter, r: Rect, shape: LfoShape, color: Color32, width: f32) {
    let pts: Vec<egui::Pos2> = (0..=32)
        .map(|i| {
            let t = i as f32 / 32.0;
            let tri = 1.0 - 4.0 * ((t - 0.25).rem_euclid(1.0) - 0.5).abs();
            let tri = -tri;
            let sine = (std::f32::consts::TAU * t).sin();
            let v = match shape {
                LfoShape::Sine => sine,
                LfoShape::Triangle => -tri,
                LfoShape::ReverseSine => -sine,
                LfoShape::ReverseTriangle => tri,
                LfoShape::Random => [0.2, 0.9, -0.4, 0.5, -0.9, 0.1][((t * 5.0) as usize).min(5)] * (1.0 - (t * 5.0).fract()) + [0.9, -0.4, 0.5, -0.9, 0.1, 0.6][((t * 5.0) as usize).min(5)] * (t * 5.0).fract(),
            };
            pos2(r.left() + t * r.width(), r.center().y - v * r.height() / 2.0)
        })
        .collect();
    painter.add(Shape::line(pts, Stroke::new(width, color)));
}
