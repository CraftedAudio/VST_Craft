//! The PowerDown editor: one screen. Mode on the left, the big Pitch knob in the middle (with
//! the beat ring and the output scope inside) and Lock and Stop under it, Shape, Mix, Tape and
//! Low Cut on the right; below, the Stop/Start lengths and Backspin.
//!
//! The Stop button and the spring-back move the Pitch parameter itself, as one long gesture,
//! so a DAW in automation write mode records every stop as an editable curve.

#![allow(clippy::needless_range_loop)]

use crate::params::{Length, LoopLen, Mode, PowerParams, Segment};
use crate::{Shared, COLS};
use audiocrew_dsp::stop::{self, LENGTHS};
use audiocrew_kit::theme::{self, accents, brand, mix, with_alpha, Palette};
use audiocrew_kit::widgets::{self as kit, Knob};
use craft_gui::history::History;
use craft_gui::presets::{PresetBrowser, PresetColors};
use egui::{pos2, vec2, Align2, Color32, CornerRadius, FontId, Mesh, Pos2, Rect, Sense, Shape, Stroke, StrokeKind, Ui, UiBuilder, Vec2};
use nice_plug::context::gui::GuiContext;
use nice_plug::prelude::*;
use nice_plug_egui::resizable_window::ResizableWindow;
use nice_plug_egui::{create_egui_editor, EguiEditor, EguiEditorState, EguiNiceSettings, NiceEguiApp};
use std::f32::consts::{PI, TAU};
use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::time::Duration;

const DW: f32 = 900.0;
const DH: f32 = 520.0;
pub const MIN_SIZE: Vec2 = vec2(675.0, 390.0);
const START: f32 = PI * 0.75;
const SWEEP: f32 = PI * 1.5;

pub fn default_state() -> Arc<EguiEditorState> {
    craft_gui::window::editor_state(vec2(DW, DH), 0.0)
}

pub fn create(params: Arc<PowerParams>, shared: Arc<Shared>, state: Arc<EguiEditorState>) -> Option<EguiEditor<PowerEditor>> {
    let hint = ResizeHint { can_resize: true, can_resize_horizontally: true, can_resize_vertically: true, ..Default::default() };
    let repaint = shared.repaint.clone();
    let undo = History::excluding(params.as_ref(), crate::factory::NOT_IN_PRESETS);
    let help = cfg!(debug_assertions) && std::env::var("FP_SHOT").is_ok_and(|v| v == "help");
    create_egui_editor(
        state,
        repaint,
        EguiNiceSettings::new().with_tile("PowerDown").with_resize_hint(hint),
        PowerEditor {
            params,
            shared,
            gui: None,
            undo,
            presets: PresetBrowser::new(crate::factory::PLUGIN, env!("CARGO_PKG_VERSION"), crate::factory::FACTORY, crate::factory::NOT_IN_PRESETS),
            pal: Palette::navy(),
            applied: false,
            help,
            tip: String::new(),
            motion: Motion::Idle,
            gesture: false,
            knob_down: false,
            drag_start: 100.0,
            drag_acc: 0.0,
            stop_down: false,
            spin_down: false,
            shape_hover: false,
        },
    )
}

/// The Pitch knob moving by itself: down while Stop is held, back up after a release.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Motion {
    Idle,
    /// From `from` to 0 % over `dur` seconds; `home` is where it returns.
    Stop { from: f32, home: f32, t0: f64, dur: f64 },
    Return { from: f32, to: f32, t0: f64, dur: f64 },
}

pub struct PowerEditor {
    params: Arc<PowerParams>,
    shared: Arc<Shared>,
    gui: Option<GuiContext>,
    undo: History,
    presets: PresetBrowser,
    pal: Palette,
    applied: bool,
    help: bool,
    tip: String,
    motion: Motion,
    /// A Pitch gesture is open with the host.
    gesture: bool,
    knob_down: bool,
    drag_start: f32,
    drag_acc: f32,
    stop_down: bool,
    spin_down: bool,
    shape_hover: bool,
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
    pub const PITCH: &str = "Pitch: the playback speed, 100 % (normal) down to 0 % (stopped). Without Lock it springs back when you let go, over the Start Length. Double-click the value below to type it";
    pub const STUTTER: &str = "Pitch (Loop mode): click and hold without moving for a stutter at full pitch; drag down to spiral the slices down";
    pub const LOCK: &str = "Lock: Pitch stays where you leave it, and Stop returns to that value instead of 100 %";
    pub const STOP: &str = "Stop: hold to turn Pitch down to 0 % over the Stop Length; let go and it comes back over the Start Length. Recorded as Pitch automation";
    pub const MODE: &str = "Mode: Classic slows pitch and time together; Modern drops the pitch but keeps the timing; Loop repeats a slice as the pitch drops";
    pub const SEGMENT: &str = "Segments (Modern): where the signal is cut so each part keeps its place in time. Auto cuts at transients (12 ms latency)";
    pub const LOOP: &str = "Loop Length: the slice captured when Pitch leaves 100 %";
    pub const FREE: &str = "Free: a slice finishes before the next one starts, so the timing drifts as it slows. Off: every slice restarts in time";
    pub const RESERVE: &str = "Reserve latency: always use the largest latency (12 ms) so switching modes doesn't click";
    pub const SHAPE: &str = "Shape: the curve of a stop. Negative holds the speed up and drops late (sharper), positive drops early (more gradual). The ticks round the Pitch knob show the curve";
    pub const MIX: &str = "Mix: blend of the original and the slowed signal";
    pub const TAPE: &str = "Tape: darkening that grows as the speed falls, plus wow and a little saturation";
    pub const LOW_CUT: &str = "Low Cut: a high-pass that rises as the speed falls, so deep stops don't turn to mud";
    pub const STOP_LEN: &str = "Stop Length: how long Stop takes to bring Pitch down to 0 %";
    pub const START_LEN: &str = "Start Length: how long Pitch takes to come back after Stop or after letting go of the knob";
    pub const SPIN: &str = "Backspin: hold to spin the audio backwards like a rewound record; let go to drop back in. Automatable";
    pub const SPIN_LEN: &str = "Backspin Length: how long the spin takes to reach full backwards speed";
    pub const SPIN_SPEED: &str = "Backspin Speed: how fast it runs backwards at full spin";
    pub const RING: &str = "The beat ring shows where the song is in the bar (not slowed). In Loop mode the orange arc is the looped slice. Inside: the output, with cut points in green";
}

impl NiceEguiApp for PowerEditor {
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
        ResizableWindow::new("powerdown").min_size(MIN_SIZE).show(ui, |ui| {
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
        if self.motion != Motion::Idle || self.knob_down || self.stop_down || self.spin_down {
            ui.ctx().request_repaint();
        } else {
            ui.ctx().request_repaint_after(Duration::from_millis(33));
        }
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

fn angle(v: f32) -> f32 {
    START + SWEEP * v.clamp(0.0, 1.0)
}

/// The color of the slowdown: teal at full speed, coral when stopped.
fn speed_color(speed: f32) -> Color32 {
    mix(brand::CORAL, brand::TEAL, speed.abs().min(1.0))
}

impl PowerEditor {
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

    /// A length in seconds at the current tempo.
    fn seconds(&self, i: usize) -> f64 {
        let bpm = self.shared.bpm.load(Ordering::Relaxed).max(1.0);
        let bpb = self.shared.beats_per_bar.load(Ordering::Relaxed);
        stop::beats(LENGTHS[i.min(LENGTHS.len() - 1)], bpb) * 60.0 / bpm
    }

    fn begin_pitch(&mut self, setter: &ParamSetter) {
        if !self.gesture {
            setter.begin_set_parameter(&self.params.pitch);
            self.gesture = true;
        }
    }

    fn end_pitch(&mut self, setter: &ParamSetter) {
        if self.gesture {
            setter.end_set_parameter(&self.params.pitch);
            self.gesture = false;
        }
    }

    /// Lets go of Pitch: it stays (Lock), or returns to `to` over `dur` seconds.
    fn release_pitch(&mut self, setter: &ParamSetter, to: f32, dur: f64, now: f64) {
        let from = self.params.pitch.unmodulated_plain_value();
        if dur <= 0.0 || (from - to).abs() < 0.001 {
            setter.set_parameter(&self.params.pitch, to);
            self.end_pitch(setter);
            self.motion = Motion::Idle;
        } else {
            self.motion = Motion::Return { from, to, t0: now, dur };
        }
    }

    /// Moves Pitch along the running Stop or return.
    fn drive(&mut self, setter: &ParamSetter, now: f64) {
        match self.motion {
            Motion::Idle => {}
            Motion::Stop { from, t0, dur, .. } => {
                let f = if dur <= 0.0 { 1.0 } else { ((now - t0) / dur).clamp(0.0, 1.0) as f32 };
                setter.set_parameter(&self.params.pitch, from * (1.0 - f));
            }
            Motion::Return { from, to, t0, dur } => {
                let f = ((now - t0) / dur).clamp(0.0, 1.0) as f32;
                setter.set_parameter(&self.params.pitch, from + (to - from) * f);
                if f >= 1.0 {
                    self.end_pitch(setter);
                    self.motion = Motion::Idle;
                }
            }
        }
    }

    fn top_bar(&mut self, ui: &mut Ui, f: Frame, gui: &GuiContext) {
        let s = f.s;
        let pal = self.pal;
        let painter = ui.painter();
        audiocrew_kit::mark::draw_mark(ui.ctx(), painter, f.r(14.0, 8.0, 54.0, 48.0));
        audiocrew_kit::mark::draw_wordmark(ui.ctx(), painter, f.r(64.0, 10.0, 200.0, 22.0).left_center(), 11.0 * s, pal.muted);
        painter.text(f.r(63.0, 24.0, 240.0, 48.0).left_center(), Align2::LEFT_CENTER, "PowerDown", FontId::proportional(19.0 * s), pal.text);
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
        let now = ui.input(|i| i.time);
        self.drive(&setter, now);
        let accent = pal.accent;

        // Mode
        let inner = kit::group(ui, f.r(16.0, 62.0, 290.0, 390.0), "MODE", accent, &pal, s);
        let mode = p.mode.value();
        let mr = Rect::from_min_max(pos2(inner.left() + 10.0 * s, inner.top() + 2.0 * s), pos2(inner.right() - 10.0 * s, inner.top() + 32.0 * s));
        if let Some(i) = kit::segmented(ui, mr, "mode", Mode::variants(), &[], mode.to_index(), accent, &pal, s) {
            kit::set(&setter, &p.mode, Mode::from_index(i));
        }
        self.hint_rect(ui, mr, tips::MODE);
        let about = match mode {
            Mode::Classic => "Pitch and time fall together: the classic tape stop and vinyl spin-down.",
            Mode::Modern => "The pitch drops but the timing holds: each segment starts in its own place on the timeline.",
            Mode::Loop => "A slice of the input repeats as the pitch drops. At 100\u{a0}%, click and hold the knob for a stutter.",
        };
        let galley = ui.painter().layout(about.to_string(), FontId::proportional(10.5 * s), pal.muted, inner.width() - 20.0 * s);
        ui.painter().galley(pos2(inner.left() + 10.0 * s, inner.top() + 42.0 * s), galley, pal.muted);
        let grid_top = inner.top() + 104.0 * s;
        let cell = |i: usize| {
            let cw = (inner.width() - 20.0 * s) / 4.0;
            let (row, col) = (i / 4, i % 4);
            Rect::from_min_size(pos2(inner.left() + 10.0 * s + col as f32 * cw, grid_top + 18.0 * s + row as f32 * 32.0 * s), vec2(cw - 3.0 * s, 28.0 * s))
        };
        match mode {
            Mode::Classic => {}
            Mode::Modern => {
                ui.painter().text(pos2(inner.left() + 10.0 * s, grid_top + 6.0 * s), Align2::LEFT_CENTER, "SEGMENTS", FontId::proportional(11.0 * s), accent);
                let cur = p.segment.value().to_index();
                for (i, name) in Segment::variants().iter().enumerate() {
                    let resp = kit::button_colored(ui, cell(i), &format!("seg{i}"), name, i == cur, true, accent, &pal, s);
                    if resp.clicked() {
                        kit::set(&setter, &p.segment, Segment::from_index(i));
                    }
                    self.hint(&resp, tips::SEGMENT);
                }
            }
            Mode::Loop => {
                ui.painter().text(pos2(inner.left() + 10.0 * s, grid_top + 6.0 * s), Align2::LEFT_CENTER, "LOOP LENGTH", FontId::proportional(11.0 * s), accent);
                let cur = p.loop_len.value().to_index();
                for (i, name) in LoopLen::variants().iter().enumerate() {
                    let resp = kit::button_colored(ui, cell(i), &format!("loop{i}"), name, i == cur, true, accent, &pal, s);
                    if resp.clicked() {
                        kit::set(&setter, &p.loop_len, LoopLen::from_index(i));
                    }
                    self.hint(&resp, tips::LOOP);
                }
                let fr = Rect::from_min_size(pos2(inner.left() + 10.0 * s, grid_top + 88.0 * s), vec2(inner.width() - 20.0 * s, 28.0 * s));
                let free = p.loop_free.value();
                let resp = kit::button_colored(ui, fr, "free", if free { "Free: slices play through" } else { "Synced: slices restart in time" }, free, true, accent, &pal, s);
                if resp.clicked() {
                    kit::set(&setter, &p.loop_free, !free);
                }
                self.hint(&resp, tips::FREE);
            }
        }
        let rr = Rect::from_min_max(pos2(inner.left() + 10.0 * s, inner.bottom() - 34.0 * s), pos2(inner.left() + 150.0 * s, inner.bottom() - 8.0 * s));
        let reserve = p.reserve.value();
        let resp = kit::button_colored(ui, rr, "reserve", "Reserve 12 ms", reserve, true, accent, &pal, s);
        if resp.clicked() {
            kit::set(&setter, &p.reserve, !reserve);
        }
        self.hint(&resp, tips::RESERVE);
        let lat = self.shared.latency_ms.load(Ordering::Relaxed);
        ui.painter().text(pos2(inner.right() - 10.0 * s, rr.center().y), Align2::RIGHT_CENTER, format!("Latency {lat:.0} ms"), FontId::proportional(10.5 * s), pal.faint);

        self.pitch_knob(ui, f, &setter, now);

        // Shape, Mix, Tape, Low Cut
        let right = kit::group(ui, f.r(610.0, 62.0, 884.0, 390.0), "SOUND", accent, &pal, s);
        let sr = Rect::from_center_size(pos2(right.center().x, right.top() + 72.0 * s), vec2(130.0 * s, 140.0 * s));
        let r = Knob::new(&p.shape, &setter, "Shape", &pal).color(accent).bipolar().scale(s * 1.3).show_at(ui, sr);
        self.shape_hover = r.hovered() || r.dragged();
        self.hint(&r, tips::SHAPE);
        let kw = (right.width() - 20.0 * s) / 3.0;
        let kr = |i: usize| Rect::from_min_size(pos2(right.left() + 10.0 * s + i as f32 * kw, right.top() + 162.0 * s), vec2(kw, 110.0 * s));
        let r = Knob::new(&p.mix, &setter, "Mix", &pal).color(accent).scale(s).show_at(ui, kr(0));
        self.hint(&r, tips::MIX);
        let r = Knob::new(&p.tape, &setter, "Tape", &pal).color(accent).scale(s).show_at(ui, kr(1));
        self.hint(&r, tips::TAPE);
        let r = Knob::new(&p.low_cut, &setter, "Low Cut", &pal).color(accent).scale(s).show_at(ui, kr(2));
        self.hint(&r, tips::LOW_CUT);

        self.lengths(ui, f, &setter);
        self.backspin(ui, f, &setter);

        // Help bar
        let hb = f.r(16.0, 496.0, 884.0, 514.0);
        let text = if self.tip.is_empty() { "Hover over a control to see what it does." } else { self.tip.as_str() };
        ui.painter().text(hb.left_center(), Align2::LEFT_CENTER, text, FontId::proportional(10.5 * s), if self.tip.is_empty() { pal.faint } else { pal.muted });
    }

    fn pitch_knob(&mut self, ui: &mut Ui, f: Frame, setter: &ParamSetter, now: f64) {
        let s = f.s;
        let pal = self.pal;
        let p = self.params.clone();
        let sh = self.shared.clone();
        let pc = f.origin + vec2(450.0, 186.0) * s;
        let rad = 112.0 * s;
        let mode = p.mode.value();
        let lock = p.lock.value();

        // Interaction: drag up and down; let go to spring back (unless locked)
        let kr = Rect::from_center_size(pc, vec2(rad * 2.0, rad * 2.0));
        let resp = ui.interact(kr, ui.scope_id().with("pitch"), Sense::click_and_drag());
        let down = resp.is_pointer_button_down_on() && !self.stop_down;
        if down && !self.knob_down {
            self.knob_down = true;
            self.motion = Motion::Idle;
            self.begin_pitch(setter);
            self.drag_start = p.pitch.unmodulated_plain_value();
            self.drag_acc = 0.0;
            if mode == Mode::Loop && self.drag_start >= 99.995 {
                // The stutter: loops a slice at full pitch while held
                setter.set_parameter(&p.pitch, stop::STUTTER * 100.0);
                self.drag_start = stop::STUTTER * 100.0;
            }
        }
        if self.knob_down {
            let dy = -ui.input(|i| i.pointer.delta().y);
            if dy != 0.0 {
                let fine = if ui.input(|i| i.modifiers.shift) { 0.15 } else { 1.0 };
                self.drag_acc += dy / (240.0 * s) * 100.0 * fine;
                setter.set_parameter(&p.pitch, (self.drag_start + self.drag_acc).clamp(0.0, 100.0));
            }
        }
        if !down && self.knob_down {
            self.knob_down = false;
            if lock {
                self.end_pitch(setter);
            } else {
                let dur = self.seconds(p.start_len.value().to_index());
                self.release_pitch(setter, 100.0, dur, now);
            }
        }
        self.hint(&resp, if mode == Mode::Loop { tips::STUTTER } else { tips::PITCH });

        let value = p.pitch.unmodulated_plain_value() / 100.0;
        let speed = sh.speed.load(Ordering::Relaxed);
        let playing = sh.playing.load(Ordering::Relaxed);
        let shown = if playing { speed } else { stop::speed_of(value, p.shape.value() / 100.0) };
        let col = speed_color(shown);
        let painter = ui.painter();
        painter.circle_filled(pc, rad * 0.9, pal.display);
        painter.add(Shape::line(kit::arc(pc, rad, START, START + SWEEP), Stroke::new(9.0 * s, pal.track)));
        if value > 0.001 {
            painter.add(Shape::line(kit::arc(pc, rad, START, angle(value)), Stroke::new(9.0 * s, col)));
        }
        painter.circle_filled(pc + Vec2::angled(angle(value)) * rad, 8.0 * s, pal.text);
        // The shape ticks: where each tenth of the speed falls on the knob
        if self.shape_hover {
            let shape = p.shape.value() / 100.0;
            for k in 0..=10 {
                let a = angle(stop::pitch_of(k as f32 / 10.0, shape));
                let d = Vec2::angled(a);
                painter.line_segment([pc + d * (rad + 8.0 * s), pc + d * (rad + 16.0 * s)], Stroke::new(2.0 * s, pal.muted));
            }
        } else {
            for k in 0..=4 {
                let d = Vec2::angled(angle(k as f32 / 4.0));
                painter.line_segment([pc + d * (rad + 8.0 * s), pc + d * (rad + 13.0 * s)], Stroke::new(1.0, pal.faint));
            }
        }

        // The beat ring
        let rb = rad * 0.8;
        painter.circle_stroke(pc, rb, Stroke::new(5.0 * s, pal.grid));
        let bpb = sh.beats_per_bar.load(Ordering::Relaxed).max(1.0);
        let beats = bpb.round().max(1.0) as usize;
        for b in 0..beats {
            let a = -PI / 2.0 + TAU * b as f32 / bpb as f32;
            let d = Vec2::angled(a);
            painter.line_segment([pc + d * (rb - 5.0 * s), pc + d * (rb + 5.0 * s)], Stroke::new(if b == 0 { 2.5 * s } else { 1.5 * s }, pal.faint));
        }
        if sh.loop_active.load(Ordering::Relaxed) {
            let st = sh.loop_start.load(Ordering::Relaxed);
            let ln = sh.loop_len.load(Ordering::Relaxed).min(1.0);
            let a0 = -PI / 2.0 + TAU * st;
            let pts: Vec<Pos2> = (0..=32).map(|i| pc + Vec2::angled(a0 + TAU * ln * i as f32 / 32.0) * rb).collect();
            painter.add(Shape::line(pts, Stroke::new(5.0 * s, accents::ORANGE)));
        }
        if playing {
            let a = -PI / 2.0 + TAU * sh.bar_phase.load(Ordering::Relaxed);
            painter.circle_filled(pc + Vec2::angled(a) * rb, 6.0 * s, pal.text);
        }

        // The scope
        let sc = Rect::from_center_size(pc + vec2(0.0, -6.0 * s), vec2(rad * 1.2, rad * 0.62));
        let scope = sh.scope.lock().map(|mut g| g.take_latest()).ok().flatten().unwrap_or_default();
        let w = sc.width() / COLS as f32;
        let h = sc.height() * 0.5;
        painter.line_segment([pos2(sc.left(), sc.center().y), pos2(sc.right(), sc.center().y)], Stroke::new(1.0, pal.grid));
        for k in 0..COLS {
            let x = sc.left() + k as f32 * w;
            let (lo, hi) = (scope.min[k].clamp(-1.0, 1.0), scope.max[k].clamp(-1.0, 1.0));
            if hi >= lo {
                let fade = 0.25 + 0.75 * k as f32 / COLS as f32;
                painter.rect_filled(Rect::from_min_max(pos2(x, sc.center().y - hi * h), pos2(x + w.max(1.0), sc.center().y - lo * h + 1.0)), CornerRadius::ZERO, with_alpha(col, fade));
            }
            if scope.mark[k] {
                painter.line_segment([pos2(x, sc.top()), pos2(x, sc.bottom())], Stroke::new(1.0, with_alpha(accents::MINT, 0.8)));
            }
        }

        // The readout
        let semis = if shown > 0.001 { 12.0 * shown.abs().log2() } else { f32::NEG_INFINITY };
        let big = if p.spin.value() && playing { "Backspin".to_string() } else { format!("{:.1} %", shown.abs() * 100.0) };
        let rr = Rect::from_center_size(pos2(pc.x, pc.y + rad * 0.55), vec2(rad * 0.9, 22.0 * s));
        let painter = ui.painter();
        painter.text(rr.center(), Align2::CENTER_CENTER, big, FontId::proportional(17.0 * s), pal.text);
        let sub = if shown < -0.001 {
            format!("{:.1}x backwards", -shown)
        } else if semis.is_finite() {
            format!("{semis:+.1} st")
        } else {
            "stopped".into()
        };
        painter.text(pos2(pc.x, rr.bottom() + 6.0 * s), Align2::CENTER_CENTER, sub, FontId::proportional(10.0 * s), pal.muted);
        let rresp = ui.interact(rr, ui.scope_id().with("pitch_entry"), Sense::click());
        let mut child = ui.new_child(UiBuilder::new().max_rect(rr));
        craft_gui::knob::value_entry(&mut child, &rresp, &[&p.pitch], setter);
        let status = if !playing {
            Some(("Works only while the host plays".to_string(), pal.faint))
        } else if sh.limit.load(Ordering::Relaxed) {
            Some(("Buffer full: bring Pitch back to 100 %".to_string(), pal.warn))
        } else if sh.loop_active.load(Ordering::Relaxed) {
            Some((format!("Looping {}", LoopLen::variants()[p.loop_len.value().to_index()]), accents::ORANGE))
        } else {
            None
        };
        if let Some((text, c)) = status {
            ui.painter().text(pos2(pc.x, f.origin.y + 324.0 * s), Align2::CENTER_CENTER, text, FontId::proportional(10.5 * s), c);
        }
        self.hint_rect(ui, sc, tips::RING);

        // Lock and Stop
        let lr = f.r(310.0, 340.0, 390.0, 384.0);
        let resp = kit::button_colored(ui, lr, "lock", "Lock", lock, true, pal.accent, &pal, s);
        if resp.clicked() {
            kit::set(setter, &p.lock, !lock);
        }
        self.hint(&resp, tips::LOCK);
        let st = f.r(400.0, 340.0, 590.0, 384.0);
        let resp = ui.interact(st, ui.scope_id().with("stop"), Sense::click_and_drag());
        let held = resp.is_pointer_button_down_on() && !self.knob_down;
        if held && !self.stop_down {
            self.stop_down = true;
            self.begin_pitch(setter);
            let from = p.pitch.unmodulated_plain_value();
            let home = if lock { if let Motion::Return { to, .. } = self.motion { to } else { from } } else { 100.0 };
            let dur = self.seconds(p.stop_len.value().to_index());
            // Always the full Stop Length from where it starts down to 0 %
            self.motion = Motion::Stop { from, home, t0: now, dur };
            self.drive(setter, now);
        }
        if !held && self.stop_down {
            self.stop_down = false;
            if let Motion::Stop { home, t0, dur, .. } = self.motion {
                let progress = if dur <= 0.0 { 1.0 } else { ((now - t0) / dur).clamp(0.0, 1.0) };
                let start = self.seconds(p.start_len.value().to_index());
                self.release_pitch(setter, home, start * progress, now);
            }
        }
        let painter = ui.painter();
        let fill = if self.stop_down { brand::CORAL } else if resp.hovered() { pal.panel_hi } else { pal.panel };
        painter.rect_filled(st, CornerRadius::same((6.0 * s) as u8), fill);
        painter.rect_stroke(st, CornerRadius::same((6.0 * s) as u8), Stroke::new(1.5 * s, brand::CORAL), StrokeKind::Inside);
        let tc = if self.stop_down { pal.bg_low } else { pal.text };
        painter.rect_filled(Rect::from_center_size(pos2(st.left() + 26.0 * s, st.center().y), vec2(12.0 * s, 12.0 * s)), CornerRadius::same(2), if self.stop_down { pal.bg_low } else { brand::CORAL });
        painter.text(pos2(st.center().x + 8.0 * s, st.center().y), Align2::CENTER_CENTER, "STOP", FontId::proportional(15.0 * s), tc);
        self.hint(&resp, tips::STOP);
    }

    /// An enum stepper: < value >, the value cycles on click.
    fn stepper<E: Enum + PartialEq + 'static>(&mut self, ui: &mut Ui, r: Rect, id: &str, param: &EnumParam<E>, setter: &ParamSetter, tip: &str) {
        let pal = self.pal;
        let s = r.height() / 24.0;
        let cur = param.value().to_index();
        let names = E::variants();
        let prev = Rect::from_min_size(r.min, vec2(22.0 * s, r.height()));
        let next = Rect::from_min_size(pos2(r.right() - 22.0 * s, r.top()), vec2(22.0 * s, r.height()));
        let rp = kit::button(ui, prev, &format!("{id}_prev"), "<", false, cur > 0, &pal, s);
        if rp.clicked() && cur > 0 {
            kit::set(setter, param, E::from_index(cur - 1));
        }
        let rn = kit::button(ui, next, &format!("{id}_next"), ">", false, cur + 1 < names.len(), &pal, s);
        if rn.clicked() && cur + 1 < names.len() {
            kit::set(setter, param, E::from_index(cur + 1));
        }
        let label = Rect::from_min_max(pos2(prev.right(), r.top()), pos2(next.left(), r.bottom()));
        let resp = ui.interact(label, ui.scope_id().with((id, "label")), Sense::click());
        ui.painter().rect_filled(label.shrink2(vec2(2.0 * s, 0.0)), CornerRadius::same((4.0 * s) as u8), pal.display);
        ui.painter().text(label.center(), Align2::CENTER_CENTER, names[cur], FontId::proportional(11.5 * s), pal.text);
        if resp.clicked() {
            kit::set(setter, param, E::from_index((cur + 1) % names.len()));
        }
        if resp.secondary_clicked() {
            kit::set(setter, param, E::from_index((cur + names.len() - 1) % names.len()));
        }
        for rr in [&rp, &rn, &resp] {
            self.hint(rr, tip);
        }
    }

    fn lengths(&mut self, ui: &mut Ui, f: Frame, setter: &ParamSetter) {
        let s = f.s;
        let pal = self.pal;
        let p = self.params.clone();
        let r = f.r(16.0, 400.0, 444.0, 488.0);
        ui.painter().rect_filled(r, CornerRadius::same((6.0 * s) as u8), pal.panel);
        let (si, ei) = (p.stop_len.value().to_index(), p.start_len.value().to_index());
        let (sn, en) = (Length::variants()[si], Length::variants()[ei]);
        let summary = match (si == 0, ei == 0) {
            (false, false) => format!("{sn} | {en}"),
            (false, true) => sn.to_string(),
            (true, false) => format!("\u{25B6} {en}"),
            (true, true) => "Instant".into(),
        };
        ui.painter().text(pos2(r.left() + 10.0 * s, r.top() + 13.0 * s), Align2::LEFT_CENTER, "STOP | START", FontId::proportional(11.0 * s), pal.accent);
        ui.painter().text(pos2(r.left() + 200.0 * s, r.top() + 13.0 * s), Align2::RIGHT_CENTER, summary, FontId::proportional(11.0 * s), pal.muted);
        let row = |y: f32| Rect::from_min_size(pos2(r.left() + 60.0 * s, r.top() + y * s), vec2(140.0 * s, 24.0 * s));
        ui.painter().text(pos2(r.left() + 10.0 * s, r.top() + 42.0 * s), Align2::LEFT_CENTER, "Stop", FontId::proportional(11.0 * s), pal.muted);
        ui.painter().text(pos2(r.left() + 10.0 * s, r.top() + 70.0 * s), Align2::LEFT_CENTER, "Start", FontId::proportional(11.0 * s), pal.muted);
        self.stepper(ui, row(30.0), "stop_len", &p.stop_len, setter, tips::STOP_LEN);
        self.stepper(ui, row(58.0), "start_len", &p.start_len, setter, tips::START_LEN);

        // The curve of a full stop and start at these lengths and this Shape
        let c = Rect::from_min_max(pos2(r.left() + 216.0 * s, r.top() + 10.0 * s), pos2(r.right() - 12.0 * s, r.bottom() - 10.0 * s));
        let painter = ui.painter();
        painter.rect_filled(c, CornerRadius::same((4.0 * s) as u8), pal.display);
        let shape = p.shape.value() / 100.0;
        let (ds, de) = (stop::beats(LENGTHS[si], 4.0), stop::beats(LENGTHS[ei], 4.0));
        let total = (ds + de).max(0.001);
        let gap = 0.18;
        let ws = if total > 0.0 { (1.0 - gap) * (ds / total) as f32 } else { 0.0 };
        let we = (1.0 - gap) - ws;
        let inner = c.shrink(5.0 * s);
        let x = |t: f32| inner.left() + inner.width() * t;
        let y = |v: f32| inner.bottom() - inner.height() * v;
        let mut pts = vec![pos2(x(0.0), y(1.0))];
        for i in 0..=40 {
            let t = i as f32 / 40.0;
            pts.push(pos2(x(0.04 + ws * t), y(stop::speed_of(1.0 - t, shape))));
        }
        let hold = 0.04 + ws + gap - 0.08;
        pts.push(pos2(x(hold), y(0.0)));
        for i in 0..=40 {
            let t = i as f32 / 40.0;
            pts.push(pos2(x(hold + we * t), y(stop::speed_of(t, shape))));
        }
        pts.push(pos2(x(1.0), y(1.0)));
        painter.add(Shape::line(pts, Stroke::new(2.0 * s, pal.accent)));
        painter.text(pos2(inner.left() + 2.0 * s, inner.top() + 6.0 * s), Align2::LEFT_CENTER, "speed", FontId::proportional(9.0 * s), pal.faint);
        self.hint_rect(ui, c, tips::SHAPE);
    }

    fn backspin(&mut self, ui: &mut Ui, f: Frame, setter: &ParamSetter) {
        let s = f.s;
        let pal = self.pal;
        let p = self.params.clone();
        let r = f.r(456.0, 400.0, 884.0, 488.0);
        ui.painter().rect_filled(r, CornerRadius::same((6.0 * s) as u8), pal.panel);
        ui.painter().text(pos2(r.left() + 10.0 * s, r.top() + 13.0 * s), Align2::LEFT_CENTER, "BACKSPIN", FontId::proportional(11.0 * s), accents::VIOLET);
        let br = Rect::from_min_max(pos2(r.left() + 10.0 * s, r.top() + 26.0 * s), pos2(r.left() + 150.0 * s, r.bottom() - 10.0 * s));
        let resp = ui.interact(br, ui.scope_id().with("spin"), Sense::click_and_drag());
        let held = resp.is_pointer_button_down_on();
        if held && !self.spin_down {
            self.spin_down = true;
            kit::set(setter, &p.spin, true);
        }
        if !held && self.spin_down {
            self.spin_down = false;
            kit::set(setter, &p.spin, false);
        }
        let on = p.spin.value();
        let painter = ui.painter();
        let fill = if on { accents::VIOLET } else if resp.hovered() { pal.panel_hi } else { pal.display };
        painter.rect_filled(br, CornerRadius::same((6.0 * s) as u8), fill);
        painter.rect_stroke(br, CornerRadius::same((6.0 * s) as u8), Stroke::new(1.5 * s, accents::VIOLET), StrokeKind::Inside);
        // A rewind symbol
        let c = pos2(br.left() + 28.0 * s, br.center().y);
        let ic = if on { pal.bg_low } else { accents::VIOLET };
        for dx in [0.0, 11.0] {
            let o = c + vec2(dx * s, 0.0);
            painter.add(Shape::convex_polygon(vec![o + vec2(-7.0 * s, 0.0), o + vec2(4.0 * s, -7.0 * s), o + vec2(4.0 * s, 7.0 * s)], ic, Stroke::NONE));
        }
        painter.text(pos2(br.center().x + 16.0 * s, br.center().y), Align2::CENTER_CENTER, "HOLD", FontId::proportional(13.0 * s), if on { pal.bg_low } else { pal.text });
        self.hint(&resp, tips::SPIN);

        ui.painter().text(pos2(r.left() + 166.0 * s, r.top() + 42.0 * s), Align2::LEFT_CENTER, "Length", FontId::proportional(11.0 * s), pal.muted);
        let lr = Rect::from_min_size(pos2(r.left() + 220.0 * s, r.top() + 30.0 * s), vec2(140.0 * s, 24.0 * s));
        self.stepper(ui, lr, "spin_len", &p.spin_len, setter, tips::SPIN_LEN);
        let sr = Rect::from_min_max(pos2(r.left() + 166.0 * s, r.top() + 58.0 * s), pos2(r.right() - 12.0 * s, r.bottom() - 8.0 * s));
        let resp = kit::slider(ui, sr, setter, &p.spin_speed, "Speed", accents::VIOLET, &pal, s, true);
        self.hint(&resp, tips::SPIN_SPEED);
    }

    fn help_overlay(&mut self, ui: &mut Ui, f: Frame) {
        let s = f.s;
        let pal = self.pal;
        let painter = ui.painter();
        painter.rect_filled(f.r(0.0, 56.0, DW, DH), CornerRadius::ZERO, with_alpha(pal.bg_low, 0.78));
        let notes: [(f32, f32, f32, &str); 8] = [
            (20.0, 76.0, 260.0, "MODE: Classic slows pitch and time together. Modern drops the pitch but stays in time. Loop repeats a slice as it drops."),
            (20.0, 230.0, 260.0, "Modern: the segment grid (Auto cuts at transients). Loop: the slice length, and Free to let slices drift."),
            (310.0, 70.0, 280.0, "PITCH: drag down to slow, let go to spring back (over the Start Length). Works only while the host plays; record it as automation."),
            (310.0, 250.0, 280.0, "Ring: the bar position; orange = the looped slice. Inside: the output, cut points in green."),
            (310.0, 340.0, 280.0, "LOCK keeps Pitch where you leave it. Hold STOP to stop over the Stop Length."),
            (620.0, 76.0, 260.0, "SHAPE: negative = sharper stops, positive = more gradual. Hover it to see the curve on the Pitch knob."),
            (620.0, 236.0, 260.0, "MIX: original vs effect. TAPE: darker and wobblier as it slows. LOW CUT: rises as it slows."),
            (20.0, 410.0, 860.0, "STOP | START: how long the Stop button takes to stop, and Pitch to come back.   BACKSPIN: hold to rewind; Length is the time to full speed backwards."),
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
