//! The DragTime editor: one screen. Loop and Mode on the left, the big Power button in the
//! middle, Smooth, Mix and Tape on the right; below, the loop display, the Band Split bar and
//! the Fade In / Fade Out ramps. The controls light up from gray (dry) to teal (wet) with the
//! fade. The ? button lays a quick guide over the panel.

#![allow(clippy::needless_range_loop)]

use crate::params::{DragParams, Fade, LoopLen, Mode, Quantize};
use crate::{Shared, BINS};
use audiocrew_dsp::drag::MODES;
use audiocrew_kit::theme::{self, brand, mix, with_alpha, Palette};
use audiocrew_kit::widgets::{self as kit, Knob};
use craft_dsp::units;
use craft_gui::history::History;
use craft_gui::presets::{PresetBrowser, PresetColors};
use egui::{pos2, vec2, Align2, Color32, CornerRadius, FontId, Mesh, Pos2, Rect, Sense, Shape, Stroke, StrokeKind, Ui, UiBuilder, Vec2};
use nice_plug::context::gui::GuiContext;
use nice_plug::prelude::*;
use nice_plug_egui::resizable_window::ResizableWindow;
use nice_plug_egui::{create_egui_editor, EguiEditor, EguiEditorState, EguiNiceSettings, NiceEguiApp};
use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::time::Duration;

const DW: f32 = 900.0;
const DH: f32 = 520.0;
pub const MIN_SIZE: Vec2 = vec2(675.0, 390.0);

pub fn default_state() -> Arc<EguiEditorState> {
    craft_gui::window::editor_state(vec2(DW, DH), 0.0)
}

pub fn create(params: Arc<DragParams>, shared: Arc<Shared>, state: Arc<EguiEditorState>) -> Option<EguiEditor<DragEditor>> {
    let hint = ResizeHint { can_resize: true, can_resize_horizontally: true, can_resize_vertically: true, ..Default::default() };
    let repaint = shared.repaint.clone();
    let undo = History::excluding(params.as_ref(), crate::factory::NOT_IN_PRESETS);
    let help = cfg!(debug_assertions) && std::env::var("FP_SHOT").is_ok_and(|v| v == "help");
    create_egui_editor(
        state,
        repaint,
        EguiNiceSettings::new().with_tile("DragTime").with_resize_hint(hint),
        DragEditor {
            params,
            shared,
            gui: None,
            undo,
            presets: PresetBrowser::new(crate::factory::PLUGIN, env!("CARGO_PKG_VERSION"), crate::factory::FACTORY, crate::factory::NOT_IN_PRESETS),
            pal: Palette::navy(),
            applied: false,
            help,
            tip: String::new(),
        },
    )
}

pub struct DragEditor {
    params: Arc<DragParams>,
    shared: Arc<Shared>,
    gui: Option<GuiContext>,
    undo: History,
    presets: PresetBrowser,
    pal: Palette,
    applied: bool,
    help: bool,
    tip: String,
}

#[derive(Clone, Copy)]
struct Frame {
    origin: Pos2,
    s: f32,
}

impl Frame {
    fn r(&self, x0: f32, y0: f32, x1: f32, y1: f32) -> Rect {
        Rect::from_min_max(self.origin + vec2(x0, y0) * self.s, self.origin + vec2(x1, y1) * self.s)
    }
}

mod tips {
    pub const LOOP: &str = "Loop: how often the read point resets, in time with the song. Each loop plays the start of its own input slowed down";
    pub const MODE: &str = "Mode: how slow. 2x is half speed and an octave down; 1.5x a fifth down (straight beats become triplets); 3x, 4x and 8x slower still";
    pub const POWER: &str = "Power: switch the effect on and off, with the Fade In and Fade Out times (works only while the host plays)";
    pub const QUANTIZE: &str = "Power Quantize: Power waits for the next beat or bar before switching";
    pub const SMOOTH: &str = "Smooth: clockwise crossfades the loop points (Sustain, then audible Swell); anticlockwise fades the dry signal in before them (Perc keeps transients, FX flutters). Center is off";
    pub const MIX: &str = "Mix: blend of the original and the slowed signal";
    pub const TAPE: &str = "Tape: wow and a darkening that grows with the slowdown, like a slowed tape";
    pub const BAND: &str = "Band Split: only this frequency range is slowed. Drag the handles or the bar (Shift: fine); double-click to reset";
    pub const SOLO: &str = "Band Solo: hear only the slowed band (Mix blends it with the dry signal)";
    pub const FADE_IN: &str = "Fade In: how long Power takes to fade the effect in";
    pub const FADE_OUT: &str = "Fade Out: how long Power takes to fade the effect out";
    pub const DISPLAY: &str = "The loop: input in gray, output in color. The bright part of the input is what the loop plays; the white line is now, the red line what plays";
}

impl NiceEguiApp for DragEditor {
    fn build(&mut self, _egui_ctx: egui::Context, nice_gui_ctx: GuiContext, _frame: &mut nice_plug_egui::Frame) -> Result<(), nice_plug_egui::baseview::HandlerError> {
        self.gui = Some(nice_gui_ctx);
        Ok(())
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut nice_plug_egui::Frame) {
        let Some(gui) = self.gui.clone() else { return };
        if !self.applied {
            theme::apply(ui.ctx(), &self.pal);
            self.presets.set_colors(PresetColors { text: self.pal.text, dim: self.pal.muted, accent: self.pal.accent });
            self.applied = true;
        }
        self.tip.clear();
        ResizableWindow::new("dragtime").min_size(MIN_SIZE).show(ui, |ui| {
            let full = ui.max_rect();
            paint_background(ui, full, &self.pal);
            let s = (full.width() / DW).min(full.height() / DH);
            let origin = full.center() - vec2(DW, DH) * s * 0.5;
            let f = Frame { origin, s };
            self.top_bar(ui, f, &gui);
            self.main(ui, f, &gui);
            if self.help {
                self.help_overlay(ui, f);
            }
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
        ui.ctx().request_repaint_after(Duration::from_millis(33));
    }
}

fn paint_background(ui: &Ui, rect: Rect, pal: &Palette) {
    let mut mesh = Mesh::default();
    mesh.colored_vertex(rect.left_top(), pal.bg);
    mesh.colored_vertex(rect.right_top(), pal.bg);
    mesh.colored_vertex(rect.right_bottom(), pal.bg_low);
    mesh.colored_vertex(rect.left_bottom(), pal.bg_low);
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(0, 2, 3);
    ui.painter().add(Shape::mesh(mesh));
}

fn x_of(r: Rect, hz: f32) -> f32 {
    r.left() + r.width() * ((hz.clamp(20.0, 20000.0) / 20.0).ln() / 1000f32.ln())
}

fn hz_of(r: Rect, x: f32) -> f32 {
    20.0 * 1000f32.powf(((x - r.left()) / r.width()).clamp(0.0, 1.0))
}

impl DragEditor {
    fn hint(&mut self, resp: &egui::Response, text: &str) {
        if resp.hovered() && self.tip.is_empty() {
            self.tip = text.to_string();
        }
    }

    fn hint_rect(&mut self, ui: &Ui, r: Rect, text: &str) {
        if self.tip.is_empty() && ui.rect_contains_pointer(r) {
            self.tip = text.to_string();
        }
    }

    /// The color of the controls: gray when dry, teal when wet.
    fn live_color(&self) -> Color32 {
        let a = self.shared.amount.load(Ordering::Relaxed).clamp(0.0, 1.0);
        let playing = self.shared.playing.load(Ordering::Relaxed);
        let a = if playing { a } else { 0.0 };
        mix(self.pal.faint, self.pal.accent, a)
    }

    fn top_bar(&mut self, ui: &mut Ui, f: Frame, gui: &GuiContext) {
        let s = f.s;
        let pal = self.pal;
        let painter = ui.painter();
        audiocrew_kit::mark::draw_mark(ui.ctx(), painter, f.r(14.0, 8.0, 54.0, 48.0));
        audiocrew_kit::mark::draw_wordmark(ui.ctx(), painter, f.r(64.0, 10.0, 200.0, 22.0).left_center(), 11.0 * s, pal.muted);
        painter.text(f.r(63.0, 24.0, 240.0, 48.0).left_center(), Align2::LEFT_CENTER, "DragTime", FontId::proportional(19.0 * s), pal.text);
        let r = kit::button(ui, f.r(214.0, 16.0, 260.0, 40.0), "undo", "Undo", false, self.undo.can_undo(), &pal, s);
        if r.clicked() {
            self.undo.undo(gui);
        }
        let r2 = kit::button(ui, f.r(264.0, 16.0, 310.0, 40.0), "redo", "Redo", false, self.undo.can_redo(), &pal, s);
        if r2.clicked() {
            self.undo.redo(gui);
        }
        let r3 = kit::button(ui, f.r(314.0, 16.0, 350.0, 40.0), "ab", "A/B", false, true, &pal, s);
        if r3.clicked() {
            self.undo.toggle_ab(gui);
        }
        self.hint(&r3, "Switch between two complete settings to compare them");
        let pr = f.r(360.0, 12.0, 800.0, 44.0);
        let mut child = ui.new_child(UiBuilder::new().max_rect(pr).layout(egui::Layout::left_to_right(egui::Align::Center)));
        let params = self.params.clone();
        self.presets.ui(&mut child, gui, params.as_ref());
        let hr = kit::button(ui, f.r(852.0, 16.0, 884.0, 40.0), "help", "?", self.help, true, &pal, s);
        if hr.clicked() {
            self.help = !self.help;
        }
        self.hint(&hr, "Show what every control does");
    }

    fn main(&mut self, ui: &mut Ui, f: Frame, gui: &GuiContext) {
        let s = f.s;
        let pal = self.pal;
        let setter = gui.param_setter();
        let p = self.params.clone();
        let live = self.live_color();

        // Loop and Mode
        let inner = kit::group(ui, f.r(16.0, 62.0, 290.0, 300.0), "LOOP", live, &pal, s);
        let cur = p.loop_len.value().to_index();
        let names = LoopLen::variants();
        let cw = (inner.width() - 24.0 * s) / 3.0;
        for (i, name) in names.iter().enumerate() {
            let (row, col) = (i / 3, i % 3);
            let r = Rect::from_min_size(pos2(inner.left() + 10.0 * s + col as f32 * (cw + 2.0 * s), inner.top() + 2.0 * s + row as f32 * 32.0 * s), vec2(cw - 2.0 * s, 28.0 * s));
            let resp = kit::button_colored(ui, r, &format!("loop{i}"), name, i == cur, true, live, &pal, s);
            if resp.clicked() {
                kit::set(&setter, &p.loop_len, LoopLen::from_index(i));
            }
            self.hint(&resp, tips::LOOP);
        }
        let mode_top = inner.top() + 112.0 * s;
        ui.painter().text(pos2(inner.left() + 10.0 * s, mode_top + 6.0 * s), Align2::LEFT_CENTER, "MODE", FontId::proportional(11.5 * s), live);
        let mr = Rect::from_min_max(pos2(inner.left() + 10.0 * s, mode_top + 18.0 * s), pos2(inner.right() - 10.0 * s, mode_top + 46.0 * s));
        if let Some(i) = kit::segmented(ui, mr, "mode", Mode::variants(), &[], p.mode.value().to_index(), live, &pal, s) {
            kit::set(&setter, &p.mode, Mode::from_index(i));
        }
        self.hint_rect(ui, mr, tips::MODE);
        let ratio = MODES[p.mode.value().to_index()].1;
        let semis = -12.0 * (ratio as f32).log2();
        ui.painter().text(pos2(inner.left() + 10.0 * s, mode_top + 62.0 * s), Align2::LEFT_CENTER, format!("{:.0} % speed, {semis:+.1} semitones", 100.0 / ratio), FontId::proportional(10.5 * s), pal.muted);

        // Power
        let center = f.r(300.0, 62.0, 600.0, 300.0);
        let pc = pos2(center.center().x, center.top() + 104.0 * s);
        let radius = 74.0 * s;
        let pr = Rect::from_center_size(pc, vec2(radius * 2.0, radius * 2.0));
        let resp = ui.interact(pr, ui.scope_id().with("power"), Sense::click());
        if resp.clicked() {
            kit::set(&setter, &p.power, !p.power.value());
        }
        self.hint(&resp, tips::POWER);
        let painter = ui.painter();
        let on = p.power.value();
        let amount = self.shared.amount.load(Ordering::Relaxed);
        let ring = mix(pal.track, pal.accent, amount);
        painter.circle_filled(pc, radius, if resp.hovered() { mix(pal.panel_hi, pal.accent, 0.08) } else { pal.panel });
        painter.circle_stroke(pc, radius, Stroke::new(6.0 * s, ring));
        // The power symbol
        let sym = radius * 0.42;
        let pts: Vec<Pos2> = (0..=28).map(|i| {
            let a = -std::f32::consts::FRAC_PI_2 + 0.65 + (std::f32::consts::TAU - 1.3) * i as f32 / 28.0;
            pc + Vec2::angled(a) * sym
        }).collect();
        let sym_color = if on { pal.accent } else { pal.muted };
        painter.add(Shape::line(pts, Stroke::new(5.0 * s, sym_color)));
        painter.line_segment([pc - vec2(0.0, sym * 1.15), pc - vec2(0.0, sym * 0.25)], Stroke::new(5.0 * s, sym_color));
        let playing = self.shared.playing.load(Ordering::Relaxed);
        let applied = self.shared.power.load(Ordering::Relaxed);
        let status = if !playing {
            "Bypassed while playback is stopped".to_string()
        } else if applied != on {
            format!("Switching {} on the next {}", if on { "on" } else { "off" }, if p.quantize.value() == Quantize::Beat { "beat" } else { "bar" })
        } else if amount > 0.001 && amount < 0.999 {
            format!("Fading {}", if on { "in" } else { "out" })
        } else if on {
            "On".into()
        } else {
            "Off".into()
        };
        painter.text(pos2(pc.x, center.top() + 196.0 * s), Align2::CENTER_CENTER, status, FontId::proportional(11.5 * s), if playing { pal.text } else { pal.muted });
        let qr = Rect::from_center_size(pos2(pc.x, center.top() + 224.0 * s), vec2(170.0 * s, 24.0 * s));
        if let Some(i) = kit::segmented(ui, qr, "quantize", Quantize::variants(), &["Power switches at once", "Power waits for the next beat", "Power waits for the next bar"], p.quantize.value().to_index(), live, &pal, s) {
            kit::set(&setter, &p.quantize, Quantize::from_index(i));
        }
        self.hint_rect(ui, qr, tips::QUANTIZE);

        // Smooth, Mix, Tape
        let right = kit::group(ui, f.r(610.0, 62.0, 884.0, 300.0), "SOUND", live, &pal, s);
        let kw = (right.width() - 20.0 * s) / 3.0;
        let kr = |i: usize| Rect::from_min_size(pos2(right.left() + 10.0 * s + i as f32 * kw, right.top() + 30.0 * s), vec2(kw, 120.0 * s));
        let smooth_text = p.smooth.to_string();
        let r = Knob::new(&p.smooth, &setter, "Smooth", &pal).color(live).bipolar().scale(s * 1.1).text(smooth_text).show_at(ui, kr(0));
        self.hint(&r, tips::SMOOTH);
        let r = Knob::new(&p.mix, &setter, "Mix", &pal).color(live).scale(s * 1.1).show_at(ui, kr(1));
        self.hint(&r, tips::MIX);
        let r = Knob::new(&p.tape, &setter, "Tape", &pal).color(live).scale(s * 1.1).show_at(ui, kr(2));
        self.hint(&r, tips::TAPE);
        let labels = Rect::from_min_size(pos2(right.left() + 10.0 * s, right.top() + 162.0 * s), vec2(kw, 16.0 * s));
        ui.painter().text(labels.center(), Align2::CENTER_CENTER, "FX  Perc  |  Sust  Swell", FontId::proportional(9.0 * s), pal.faint);

        self.loop_display(ui, f.r(16.0, 310.0, 884.0, 380.0), s, ratio as f32, live);
        self.band_split(ui, f.r(16.0, 390.0, 884.0, 430.0), s, &setter, live);
        self.fades(ui, f, &setter, live);

        // Help bar
        let hb = f.r(16.0, 496.0, 884.0, 514.0);
        let text = if self.tip.is_empty() { "Hover over a control to see what it does." } else { self.tip.as_str() };
        ui.painter().text(hb.left_center(), Align2::LEFT_CENTER, text, FontId::proportional(10.5 * s), if self.tip.is_empty() { pal.faint } else { pal.muted });
    }

    fn loop_display(&mut self, ui: &mut Ui, r: Rect, s: f32, ratio: f32, live: Color32) {
        let pal = self.pal;
        let painter = ui.painter();
        painter.rect_filled(r, CornerRadius::same((6.0 * s) as u8), pal.display);
        let levels = self.shared.levels.lock().map(|mut l| l.take_latest()).ok().flatten().unwrap_or([[0.0; BINS]; 2]);
        let inner = r.shrink(6.0 * s);
        let bw = inner.width() / BINS as f32;
        let mid = inner.center().y;
        let h = inner.height() * 0.5;
        let captured = 1.0 / ratio;
        for i in 0..BINS {
            let x = inner.left() + i as f32 * bw;
            let a = levels[0][i].min(1.0) * h;
            let in_capture = (i as f32 + 0.5) / BINS as f32 <= captured;
            let col = if in_capture { with_alpha(pal.text, 0.35) } else { with_alpha(pal.muted, 0.15) };
            painter.rect_filled(Rect::from_min_max(pos2(x, mid - a), pos2(x + bw.max(1.0), mid + a)), CornerRadius::ZERO, col);
            let b = levels[1][i].min(1.0) * h;
            painter.rect_filled(Rect::from_min_max(pos2(x, mid - b * 0.6), pos2(x + bw.max(1.0), mid + b * 0.6)), CornerRadius::ZERO, with_alpha(live, 0.55));
        }
        // The captured part and the heads
        let cap_x = inner.left() + inner.width() * captured;
        painter.line_segment([pos2(cap_x, inner.top()), pos2(cap_x, inner.bottom())], Stroke::new(1.0, with_alpha(pal.text, 0.3)));
        if self.shared.playing.load(Ordering::Relaxed) {
            let ph = self.shared.phase.load(Ordering::Relaxed);
            let x = inner.left() + inner.width() * ph;
            painter.line_segment([pos2(x, inner.top()), pos2(x, inner.bottom())], Stroke::new(1.5 * s, pal.text));
            let rx = inner.left() + inner.width() * ph / ratio;
            painter.line_segment([pos2(rx, inner.top()), pos2(rx, inner.bottom())], Stroke::new(1.5 * s, pal.warn));
        }
        let name = self.params.loop_len.value();
        painter.text(pos2(inner.left() + 4.0 * s, inner.top() + 6.0 * s), Align2::LEFT_CENTER, format!("Loop {}", LoopLen::variants()[name.to_index()]), FontId::proportional(9.5 * s), pal.faint);
        self.hint_rect(ui, r, tips::DISPLAY);
    }

    fn band_split(&mut self, ui: &mut Ui, r: Rect, s: f32, setter: &ParamSetter, live: Color32) {
        let pal = self.pal;
        let p = self.params.clone();
        let bar = Rect::from_min_max(pos2(r.left() + 112.0 * s, r.top() + 8.0 * s), pos2(r.right() - 130.0 * s, r.bottom() - 8.0 * s));
        let painter = ui.painter();
        painter.text(pos2(r.left(), r.center().y), Align2::LEFT_CENTER, "BAND", FontId::proportional(11.5 * s), live);
        painter.rect_filled(bar, CornerRadius::same((4.0 * s) as u8), pal.track);
        let lo = p.band_lo.value();
        let hi = p.band_hi.value();
        let (xl, xh) = (x_of(bar, lo), x_of(bar, hi));
        let sel = Rect::from_min_max(pos2(xl, bar.top()), pos2(xh, bar.bottom()));
        painter.rect_filled(sel, CornerRadius::same((4.0 * s) as u8), with_alpha(live, 0.55));
        for hz in [100.0, 1000.0, 10000.0] {
            let x = x_of(bar, hz);
            painter.line_segment([pos2(x, bar.bottom() - 4.0 * s), pos2(x, bar.bottom())], Stroke::new(1.0, pal.faint));
        }
        let shift = ui.input(|i| i.modifiers.shift);
        let fine = if shift { 0.2 } else { 1.0 };
        let delta = ui.input(|i| i.pointer.delta().x) * fine;
        let drag_param = |id: &str, rr: Rect, param: &FloatParam, other: Option<(&FloatParam, f32)>| -> egui::Response {
            let resp = ui.interact(rr, ui.scope_id().with(id), Sense::click_and_drag());
            if resp.drag_started() {
                setter.begin_set_parameter(param);
                if let Some((o, _)) = other {
                    setter.begin_set_parameter(o);
                }
            }
            if resp.dragged() && delta != 0.0 {
                let to = |v: f32| hz_of(bar, x_of(bar, v) + delta);
                setter.set_parameter(param, to(param.value()));
                if let Some((o, _)) = other {
                    setter.set_parameter(o, to(o.value()));
                }
            }
            if resp.drag_stopped() {
                setter.end_set_parameter(param);
                if let Some((o, _)) = other {
                    setter.end_set_parameter(o);
                }
            }
            resp
        };
        let body = drag_param("band_body", sel.shrink2(vec2(8.0 * s, 0.0)), &p.band_lo, Some((&p.band_hi, 0.0)));
        let hl = drag_param("band_lo", Rect::from_center_size(pos2(xl, bar.center().y), vec2(14.0 * s, bar.height() + 8.0 * s)), &p.band_lo, None);
        let hh = drag_param("band_hi", Rect::from_center_size(pos2(xh, bar.center().y), vec2(14.0 * s, bar.height() + 8.0 * s)), &p.band_hi, None);
        if body.double_clicked() || hl.double_clicked() || hh.double_clicked() {
            kit::set(setter, &p.band_lo, p.band_lo.default_plain_value());
            kit::set(setter, &p.band_hi, p.band_hi.default_plain_value());
        }
        let painter = ui.painter();
        for x in [xl, xh] {
            painter.rect_filled(Rect::from_center_size(pos2(x, bar.center().y), vec2(5.0 * s, bar.height() + 6.0 * s)), CornerRadius::same(2), pal.text);
        }
        painter.text(pos2(bar.left() - 6.0 * s, bar.center().y), Align2::RIGHT_CENTER, units::format_freq(lo as f64), FontId::proportional(9.5 * s), pal.muted);
        painter.text(pos2(bar.right() + 6.0 * s, bar.center().y), Align2::LEFT_CENTER, units::format_freq(hi as f64), FontId::proportional(9.5 * s), pal.muted);
        for resp in [&body, &hl, &hh] {
            self.hint(resp, tips::BAND);
        }
        let solo = p.band_solo.value();
        let sr = Rect::from_min_max(pos2(r.right() - 56.0 * s, r.top() + 6.0 * s), pos2(r.right(), r.bottom() - 6.0 * s));
        let resp = kit::button_colored(ui, sr, "solo", "Solo", solo, true, live, &pal, s);
        if resp.clicked() {
            kit::set(setter, &p.band_solo, !solo);
        }
        self.hint(&resp, tips::SOLO);
    }

    fn fades(&mut self, ui: &mut Ui, f: Frame, setter: &ParamSetter, live: Color32) {
        let s = f.s;
        let pal = self.pal;
        let p = self.params.clone();
        let amount = self.shared.amount.load(Ordering::Relaxed);
        let applied = self.shared.power.load(Ordering::Relaxed);
        for (i, (param, title, tip)) in [(&p.fade_in, "FADE IN", tips::FADE_IN), (&p.fade_out, "FADE OUT", tips::FADE_OUT)].into_iter().enumerate() {
            let r = if i == 0 { f.r(16.0, 438.0, 444.0, 490.0) } else { f.r(456.0, 438.0, 884.0, 490.0) };
            let painter = ui.painter();
            painter.rect_filled(r, CornerRadius::same((6.0 * s) as u8), pal.panel);
            painter.text(pos2(r.left() + 10.0 * s, r.top() + 12.0 * s), Align2::LEFT_CENTER, title, FontId::proportional(11.0 * s), live);
            // The value with arrows
            let cur = param.value().to_index();
            let names = Fade::variants();
            let vr = Rect::from_min_size(pos2(r.left() + 10.0 * s, r.top() + 22.0 * s), vec2(120.0 * s, 24.0 * s));
            let prev = Rect::from_min_size(vr.min, vec2(22.0 * s, vr.height()));
            let next = Rect::from_min_size(pos2(vr.right() - 22.0 * s, vr.top()), vec2(22.0 * s, vr.height()));
            let rp = kit::button(ui, prev, &format!("fprev{i}"), "<", false, cur > 0, &pal, s);
            if rp.clicked() && cur > 0 {
                kit::set(setter, param, Fade::from_index(cur - 1));
            }
            let rn = kit::button(ui, next, &format!("fnext{i}"), ">", false, cur + 1 < names.len(), &pal, s);
            if rn.clicked() && cur + 1 < names.len() {
                kit::set(setter, param, Fade::from_index(cur + 1));
            }
            let label = Rect::from_min_max(pos2(prev.right(), vr.top()), pos2(next.left(), vr.bottom()));
            let resp = ui.interact(label, ui.scope_id().with(("fade_label", i)), Sense::click());
            ui.painter().text(label.center(), Align2::CENTER_CENTER, names[cur], FontId::proportional(11.5 * s), pal.text);
            if resp.clicked() {
                kit::set(setter, param, Fade::from_index((cur + 1) % names.len()));
            }
            for rr in [&rp, &rn, &resp] {
                self.hint(rr, tip);
            }
            // The ramp, with the playhead while it runs
            let ramp = Rect::from_min_max(pos2(r.left() + 150.0 * s, r.top() + 10.0 * s), pos2(r.right() - 12.0 * s, r.bottom() - 10.0 * s));
            let painter = ui.painter();
            let (a, b) = if i == 0 { (ramp.left_bottom(), ramp.right_top()) } else { (ramp.left_top(), ramp.right_bottom()) };
            painter.add(Shape::convex_polygon(if i == 0 { vec![a, b, ramp.right_bottom()] } else { vec![a, b, ramp.left_bottom()] }, with_alpha(live, 0.18), Stroke::NONE));
            painter.line_segment([a, b], Stroke::new(2.0 * s, live));
            let running = amount > 0.0005 && amount < 0.9995;
            let mine = (i == 0) == applied;
            if running && mine {
                let pos = if i == 0 { amount } else { 1.0 - amount };
                let x = ramp.left() + ramp.width() * pos;
                painter.line_segment([pos2(x, ramp.top()), pos2(x, ramp.bottom())], Stroke::new(2.0 * s, pal.text));
            }
            self.hint_rect(ui, ramp, tip);
        }
    }

    fn help_overlay(&mut self, ui: &mut Ui, f: Frame) {
        let s = f.s;
        let pal = self.pal;
        let painter = ui.painter();
        painter.rect_filled(f.r(0.0, 56.0, DW, DH), CornerRadius::ZERO, with_alpha(pal.bg_low, 0.78));
        let notes: [(f32, f32, f32, &str); 9] = [
            (20.0, 76.0, 280.0, "LOOP: how often the slowdown restarts, in time with the song. Use double a phrase's length to slow the whole phrase."),
            (20.0, 196.0, 280.0, "MODE: 2x = half speed, an octave down. 1.5x turns beats into triplets, a fifth down. 3x, 4x, 8x: slower."),
            (310.0, 96.0, 280.0, "POWER: on and off with the fades. Only works while the host plays. Quantize waits for the beat or bar."),
            (620.0, 76.0, 260.0, "SMOOTH: right = crossfades at the loop points (Sust., Swell). Left = dry fades in before them (Perc. keeps punch, FX flutters)."),
            (620.0, 196.0, 260.0, "MIX: original vs slowed. TAPE: wow and darkening like a slowed tape."),
            (20.0, 318.0, 600.0, "THE LOOP: gray is the input; its bright part is what gets played, slowed, over the whole loop (color)."),
            (20.0, 396.0, 600.0, "BAND: only this range is slowed. Drag the ends or the middle; Solo to hear the band."),
            (20.0, 444.0, 420.0, "FADE IN: how long Power takes to bring the effect in."),
            (460.0, 444.0, 420.0, "FADE OUT: how long it takes to go. Switching mid-fade reverses smoothly."),
        ];
        for (x, y, w, text) in notes {
            let galley = painter.layout(text.to_string(), FontId::proportional(11.0 * s), pal.text, w * s);
            let pos = f.origin + vec2(x, y) * s;
            let rr = Rect::from_min_size(pos, galley.size()).expand(6.0 * s);
            painter.rect_filled(rr, CornerRadius::same((5.0 * s) as u8), with_alpha(brand::CARD, 0.96));
            painter.rect_stroke(rr, CornerRadius::same((5.0 * s) as u8), Stroke::new(1.0, pal.accent), StrokeKind::Inside);
            painter.galley(pos, galley, pal.text);
        }
    }
}
