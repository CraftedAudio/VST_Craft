//! The F-Comp front panel: an ivory unit in the Florence style. Left, the input meters with the
//! Threshold handle and its value above; center, the gain-change display in a raised bezel with
//! the Ratio handle on it (1:1 at the zero line, compression below, expansion above) and the
//! peak reduction under it; right, the output meters with the Gain handle, its value and the
//! limiter light. Below, the Attack and Release sliders, the Mix and Trim knobs, and the tray
//! with the ARC, Opto and Warm switches. The readouts under the meters hold the peaks (click to
//! reset).

use crate::params::{Behavior, Character, FCompParams};
use crate::Shared;
use breakers_kit::controls::DialScale;
use breakers_kit::florence::{self as fl, DbScale, Track};
use breakers_kit::panel::keep_aspect;
use breakers_kit::{toolbar, HwKnob, KnobLook, LampButton, Panel};
use craft_gui::history::History as UndoHistory;
use craft_gui::presets::PresetBrowser;
use craft_gui::theme;
use egui::{pos2, vec2, Align2, Color32, CornerRadius, Rect, Stroke, StrokeKind, Ui};
use nice_plug::context::gui::GuiContext;
use nice_plug::prelude::*;
use nice_plug_egui::resizable_window::ResizableWindow;
use nice_plug_egui::{create_egui_editor, EguiEditor, EguiEditorState, EguiNiceSettings, NiceEguiApp};
use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::time::{Duration, Instant};

const DESIGN: egui::Vec2 = vec2(520.0, 590.0);
const TOOLBAR: f32 = 30.0;
const INK: Color32 = fl::FACEPLATE.ink;
const LABEL: Color32 = Color32::from_rgb(196, 204, 220);

/// The input and output meters cover 60 dB; the Gain handle +/- 30 dB along the same height.
const IO: DbScale = DbScale { top: 132.0, height: 200.0, max_db: 0.0, min_db: -60.0 };
const GAIN: DbScale = DbScale { top: 132.0, height: 200.0, max_db: 30.0, min_db: -30.0 };
/// The gain-change display: 6 dB of expansion above the zero line, 24 dB of reduction below.
const CHANGE: DbScale = DbScale { top: 112.0, height: 212.0, max_db: 6.0, min_db: -24.0 };
/// The Ratio handle's range below the zero line (logarithmic from 1:1) and above it (linear
/// down to the lowest expansion ratio).
const RATIO_MAX: f32 = 50.0;
const RATIO_MIN: f32 = 0.5;

pub fn default_state() -> Arc<EguiEditorState> {
    craft_gui::window::editor_state(DESIGN, TOOLBAR)
}

pub fn create(params: Arc<FCompParams>, shared: Arc<Shared>, state: Arc<EguiEditorState>) -> Option<EguiEditor<FCompEditor>> {
    let mut hint = ResizeHint::default();
    hint.can_resize = true;
    hint.can_resize_horizontally = true;
    hint.can_resize_vertically = true;
    let repaint = shared.repaint.clone();
    let undo = UndoHistory::new(params.as_ref());
    create_egui_editor(
        state,
        repaint,
        EguiNiceSettings::new().with_tile("F-Comp").with_resize_hint(hint),
        FCompEditor {
            params,
            shared,
            gui: None,
            undo,
            presets: PresetBrowser::new(crate::factory::PLUGIN, env!("CARGO_PKG_VERSION"), crate::factory::FACTORY, crate::factory::NOT_IN_PRESETS),
            input: [-150.0; 2],
            output: [-150.0; 2],
            reduction: 0.0,
            boost: 0.0,
            limiter: 0.0,
            input_hold: [-150.0; 2],
            output_hold: [-150.0; 2],
            reduction_hold: 0.0,
            boost_hold: 0.0,
            last_frame: Instant::now(),
        },
    )
}

pub struct FCompEditor {
    params: Arc<FCompParams>,
    shared: Arc<Shared>,
    gui: Option<GuiContext>,
    undo: UndoHistory,
    presets: PresetBrowser,
    /// Meter levels with fall-back (dB) and their peak holds.
    input: [f32; 2],
    output: [f32; 2],
    reduction: f32,
    boost: f32,
    /// The limiter light's level (dB of limiting, fading out).
    limiter: f32,
    input_hold: [f32; 2],
    output_hold: [f32; 2],
    reduction_hold: f32,
    boost_hold: f32,
    last_frame: Instant,
}

impl NiceEguiApp for FCompEditor {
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
            self.input[c] = i.max(self.input[c] - 24.0 * dt);
            self.input_hold[c] = self.input_hold[c].max(i);
            let o = to_db(s.output_peak[c].swap(0.0, Ordering::Relaxed));
            self.output[c] = o.max(self.output[c] - 24.0 * dt);
            self.output_hold[c] = self.output_hold[c].max(o);
        }
        let r = s.reduction.swap(0.0, Ordering::Relaxed);
        self.reduction = r.max(self.reduction - 24.0 * dt);
        self.reduction_hold = self.reduction_hold.max(r);
        let b = s.boost.swap(0.0, Ordering::Relaxed);
        self.boost = b.max(self.boost - 24.0 * dt);
        self.boost_hold = self.boost_hold.max(b);
        let l = s.limiter.swap(0.0, Ordering::Relaxed);
        self.limiter = l.max(self.limiter - 4.0 * dt);
        let active = self.input.iter().chain(&self.output).any(|v| *v > -100.0) || self.reduction > 0.01 || self.boost > 0.01 || self.limiter > 0.01;

        let params = self.params.clone();
        ResizableWindow::new("f_comp").min_size(DESIGN * 0.6 + vec2(0.0, TOOLBAR)).show(ui, |ui| {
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

/// The Ratio handle's position (design y) for a ratio: 1:1 on the zero line, compression
/// below it (logarithmic to 50:1 at the bottom), expansion above (to 0.5:1 at the top).
fn ratio_y(r: f32) -> f32 {
    let zero = CHANGE.y(0.0);
    let bottom = CHANGE.top + CHANGE.height;
    if r >= 1.0 {
        zero + (r.ln() / RATIO_MAX.ln()).clamp(0.0, 1.0) * (bottom - zero)
    } else {
        zero - ((1.0 - r) / (1.0 - RATIO_MIN)).clamp(0.0, 1.0) * (zero - CHANGE.top)
    }
}

fn ratio_at(y: f32) -> f32 {
    let zero = CHANGE.y(0.0);
    let bottom = CHANGE.top + CHANGE.height;
    if y >= zero {
        (((y - zero) / (bottom - zero)).clamp(0.0, 1.0) * RATIO_MAX.ln()).exp()
    } else {
        1.0 - ((zero - y) / (zero - CHANGE.top)).clamp(0.0, 1.0) * (1.0 - RATIO_MIN)
    }
}

fn ratio_text(r: f32) -> String {
    if r < 10.0 { format!("{r:.2}") } else { format!("{r:.1}") }
}

fn ms_text(v: f32) -> String {
    if v < 10.0 { format!("{v:.1}") } else { format!("{v:.0}") }
}

impl FCompEditor {
    fn panel(&mut self, ui: &mut Ui, panel: &Panel, setter: &ParamSetter, p: &FCompParams) {
        let painter = ui.painter_at(panel.rect);
        fl::FACEPLATE.paint(&painter, panel);
        panel.screws(&painter, 12.0, 4.0);
        panel.series_badge(&painter, 260.0, 16.0, &crate::SERIES, 8.0, fl::MUTED);
        panel.text(&painter, 260.0, 38.0, Align2::CENTER_CENTER, "F-COMP", panel.font(22.0), INK);
        panel.text(&painter, 260.0, 57.0, Align2::CENTER_CENTER, "PROGRAM COMPRESSOR", panel.font(8.0), fl::TERRACOTTA);

        self.input_section(ui, panel, &painter, setter, p);
        self.change_section(ui, panel, &painter, setter, p);
        self.output_section(ui, panel, &painter, setter, p);
        self.lower_section(ui, panel, &painter, setter, p);
    }

    /// Left: the threshold value over the input meters with the threshold on them.
    fn input_section(&mut self, ui: &mut Ui, panel: &Panel, painter: &egui::Painter, setter: &ParamSetter, p: &FCompParams) {
        let cx = 70.0;
        panel.text(painter, cx, 86.0, Align2::CENTER_CENTER, "THRESH", panel.font(10.0), INK);
        panel.text(painter, cx, 104.0, Align2::CENTER_CENTER, &format!("{:.1}", p.threshold.value()), panel.font(15.0), INK);
        fl::well(painter, panel, Rect::from_min_size(pos2(cx - 24.0, IO.top - 8.0), vec2(48.0, IO.height + 16.0)));
        fl::ticks(painter, panel, &IO, cx - 30.0, 12.0, false, INK, None, true);
        fl::bar(painter, panel, cx - 17.0, 15.0, &IO, self.input[0], fl::LAPIS, false);
        fl::bar(painter, panel, cx + 2.0, 15.0, &IO, self.input[1], fl::LAPIS, false);
        fl::handle(ui, panel, painter, setter, &p.threshold, &[], &IO, cx - 26.0, 52.0, 18.0, fl::TERRACOTTA, &format!("{:.0}", p.threshold.value()), "Threshold (dBFS): the level around which compression or expansion acts. The knee is soft: it starts 9 dB below and reaches the full ratio 9 dB above");
        panel.text(painter, cx, 356.0, Align2::CENTER_CENTER, "INPUT", panel.font(10.0), INK);
        for (c, x) in [(0usize, cx - 15.0), (1, cx + 15.0)] {
            if fl::readout(ui, painter, panel, x, 374.0, &fl::peak_text(self.input_hold[c]), 11.0, INK, "Peak input: click to reset").clicked() {
                self.input_hold = [-150.0; 2];
            }
        }
    }

    /// Center: the gain change (reduction down from the zero line, expansion up) with the
    /// ratio on it.
    fn change_section(&mut self, ui: &mut Ui, panel: &Panel, painter: &egui::Painter, setter: &ParamSetter, p: &FCompParams) {
        let inner = fl::bezel(painter, panel, Rect::from_min_size(pos2(150.0, 72.0), vec2(220.0, 300.0)), 24.0);
        panel.text(painter, 260.0, 84.0, Align2::CENTER_CENTER, "RATIO", panel.font(10.0), INK);
        let zero = CHANGE.y(0.0);
        let (bx, bw) = (inner.left() + 30.0, inner.width() - 40.0);
        // The track, tinted blue for expansion and amber for reduction
        let corner = CornerRadius::same(panel.len(4.0) as u8);
        painter.rect_filled(panel.rect(bx, CHANGE.top, bw, CHANGE.height), corner, Color32::from_rgb(12, 18, 32));
        painter.rect_filled(panel.rect(bx, CHANGE.top, bw, zero - CHANGE.top), corner, fl::LAPIS.gamma_multiply(0.14));
        painter.rect_filled(panel.rect(bx, zero, bw, CHANGE.top + CHANGE.height - zero), corner, fl::GOLD.gamma_multiply(0.06));
        let mut db = CHANGE.max_db;
        while db >= CHANGE.min_db - 0.01 {
            let y = CHANGE.y(db);
            panel.line(painter, (bx, y), (bx + bw, y), 1.0, fl::WELL_GRID.gamma_multiply(if db.abs() < 0.01 { 2.4 } else { 0.8 }));
            let text = if db > 0.0 { format!("+{}", db.round() as i32) } else { format!("{}", db.round() as i32) };
            panel.text(painter, bx - 5.0, y, Align2::RIGHT_CENTER, &text, panel.font(8.0), LABEL);
            db -= 3.0;
        }
        if self.reduction >= self.boost {
            let bottom = CHANGE.y(-self.reduction);
            if bottom - zero > 0.5 {
                painter.rect_filled(panel.rect(bx, zero, bw, bottom - zero), corner, fl::GOLD);
                painter.rect_filled(panel.rect(bx, bottom - 2.0, bw, 2.0), 0.0, Color32::from_white_alpha(90));
            }
        } else {
            let top = CHANGE.y(self.boost);
            if zero - top > 0.5 {
                painter.rect_filled(panel.rect(bx, top, bw, zero - top), corner, fl::LAPIS);
                painter.rect_filled(panel.rect(bx, top, bw, 2.0), 0.0, Color32::from_white_alpha(90));
            }
        }

        let ratio = p.ratio.value();
        let track = Track {
            top: CHANGE.top,
            height: CHANGE.height,
            y_of: &ratio_y,
            value_at: &ratio_at,
            round: 0.01,
            nudge: &|r, d| if r >= 1.0 { (r * 1.05f32.powf(d)).max(1.0) } else { r + 0.02 * d },
            floor_below: false,
        };
        fl::handle_on(ui, panel, painter, setter, &p.ratio, &[], &track, bx + 4.0, bw - 8.0, 24.0, fl::TERRACOTTA, &ratio_text(ratio), "Ratio: 1:1 at the zero line; drag down for compression (to 50:1), up for expansion (to 0.5:1)");

        let text = if self.reduction_hold >= 0.05 {
            format!("{:.1}", -self.reduction_hold)
        } else if self.boost_hold >= 0.05 {
            format!("+{:.1}", self.boost_hold)
        } else {
            "0.0".to_owned()
        };
        if fl::readout(ui, painter, panel, 260.0, 359.0, &text, 14.0, INK, "Peak gain change: reduction (compressor and limiter), or expansion when there is none. Click to reset").clicked() {
            self.reduction_hold = 0.0;
            self.boost_hold = 0.0;
        }
    }

    /// Right: the gain value and the limiter light over the output meters with the gain on
    /// them.
    fn output_section(&mut self, ui: &mut Ui, panel: &Panel, painter: &egui::Painter, setter: &ParamSetter, p: &FCompParams) {
        let cx = 450.0;
        panel.text(painter, cx, 86.0, Align2::CENTER_CENTER, "GAIN", panel.font(10.0), INK);
        panel.text(painter, cx, 104.0, Align2::CENTER_CENTER, &format!("{:.1}", p.gain.value()), panel.font(15.0), INK);

        // The limiter light: amber when limiting, brighter with more, red from about 6 dB
        let light = panel.rect(cx - 12.0, 113.0, 24.0, 7.0);
        let lc = CornerRadius::same(panel.len(3.5) as u8);
        painter.rect_filled(light, lc, Color32::from_rgb(52, 46, 42));
        if self.limiter > 0.01 {
            let level = (self.limiter * 2.0).min(1.0) * (0.45 + 0.55 * (self.limiter / 6.0).min(1.0));
            let color = if self.limiter >= 6.0 { fl::CRIMSON } else { fl::GOLD };
            painter.rect_filled(light, lc, color.gamma_multiply(level));
        }
        ui.allocate_rect(light.expand(panel.len(2.0)), egui::Sense::hover()).on_hover_text("Limiter: lights when the output would pass 0 dBFS (red at about 6 dB of limiting)");

        fl::well(painter, panel, Rect::from_min_size(pos2(cx - 24.0, IO.top - 8.0), vec2(48.0, IO.height + 16.0)));
        fl::ticks(painter, panel, &IO, cx + 30.0, 12.0, true, INK, None, true);
        fl::bar(painter, panel, cx - 17.0, 15.0, &IO, self.output[0], fl::GOLD, false);
        fl::bar(painter, panel, cx + 2.0, 15.0, &IO, self.output[1], fl::GOLD, false);
        fl::handle(ui, panel, painter, setter, &p.gain, &[], &GAIN, cx - 26.0, 52.0, 18.0, fl::TERRACOTTA, "", "Gain: makeup for the compressed signal, +/- 30 dB (0 at the middle of the scale). The limiter keeps the output under 0 dBFS; push into it for more loudness");
        panel.text(painter, cx, 356.0, Align2::CENTER_CENTER, "OUTPUT", panel.font(10.0), INK);
        for (c, x) in [(0usize, cx - 15.0), (1, cx + 15.0)] {
            if fl::readout(ui, painter, panel, x, 374.0, &fl::peak_text(self.output_hold[c]), 11.0, INK, "Peak output: click to reset").clicked() {
                self.output_hold = [-150.0; 2];
            }
        }
    }

    /// Below: attack and release, mix and trim, the switch tray and bypass.
    fn lower_section(&mut self, ui: &mut Ui, panel: &Panel, painter: &egui::Painter, setter: &ParamSetter, p: &FCompParams) {
        let arc = p.arc.value();
        for (param, label, y, tip) in [
            (&p.attack, "ATTACK", 410.0, "Attack (ms): how quickly the compression (or expansion) sets in, 0.5 ms to 5 s"),
            (&p.release, "RELEASE", 456.0, "Release (ms): how quickly the gain recovers. With ARC on, the scale the automatic release works around"),
        ] {
            panel.text(painter, 120.0, y, Align2::RIGHT_CENTER, label, panel.font(10.0), INK);
            fl::hslider(ui, panel, painter, setter, param, 130.0, 300.0, y, 24.0, 24.0, fl::TERRACOTTA, "", tip);
            panel.text(painter, 352.0, y, Align2::RIGHT_CENTER, &ms_text(param.value()), panel.font(14.0), INK);
        }

        // Mix and trim
        let look = KnobLook::knurled().colors(Color32::from_rgb(214, 208, 194), Color32::from_rgb(248, 245, 238), fl::TERRACOTTA);
        panel.text(painter, 450.0, 392.0, Align2::CENTER_CENTER, "MIX", panel.font(10.0), INK);
        HwKnob::new(&p.mix, setter).look(look.clone()).scale(DialScale::ticks(11, INK).labels(&["0", "100"])).show(ui, panel.rect(422.0, 400.0, 56.0, 56.0)).on_hover_text("Mix: the compressed signal against the dry one, for parallel compression");
        panel.text(painter, 450.0, 476.0, Align2::CENTER_CENTER, "TRIM", panel.font(10.0), INK);
        HwKnob::new(&p.trim, setter).look(look).scale(DialScale::ticks(13, INK).labels(&["-18", "0", "+18"])).show(ui, panel.rect(422.0, 486.0, 56.0, 56.0)).on_hover_text("Trim: output level after the mix, +/- 18 dB");

        // The switch tray
        let tray = panel.rect(40.0, 494.0, 320.0, 50.0);
        let tc = CornerRadius::same(panel.len(16.0) as u8);
        painter.rect_filled(tray, tc, Color32::from_rgb(216, 209, 192));
        painter.rect_stroke(tray, tc, Stroke::new(panel.len(1.0), Color32::from_black_alpha(25)), StrokeKind::Inside);
        fl::step_button(ui, panel, painter, setter, &p.arc, Rect::from_min_size(pos2(58.0, 507.0), vec2(88.0, 24.0)), "ARC", fl::TERRACOTTA, arc)
            .on_hover_text("ARC: automatic release, quick after peaks and slower on sustained reduction, scaled by Release. Off: manual release");
        let opto = p.behavior.value() == Behavior::Opto;
        fl::step_button(ui, panel, painter, setter, &p.behavior, Rect::from_min_size(pos2(156.0, 507.0), vec2(88.0, 24.0)), "OPTO", fl::TERRACOTTA, opto)
            .on_hover_text("Opto: the release slows down as the reduction returns to zero (smooth, vintage). Off: Electro, where it speeds up below 3 dB and slows down above (loud, dense)");
        let warm = p.character.value() == Character::Warm;
        fl::step_button(ui, panel, painter, setter, &p.character, Rect::from_min_size(pos2(254.0, 507.0), vec2(88.0, 24.0)), "WARM", fl::TERRACOTTA, warm)
            .on_hover_text("Warm: low harmonics that grow with the reduction. Off: Smooth, nothing added");

        LampButton::new(&p.bypass, setter).lamp(fl::CRIMSON).text("BYPASS").show(ui, panel.rect(40.0, 558.0, 64.0, 20.0));
    }
}
