//! The B-Fader front panel: a portrait unit laid out like the spec's. The detector section on
//! top (the Target strip showing the vocal level against the target window, Ride/Idle lights,
//! Attack, Live with Spill, Vocal and Music Sensitivity, the music and clip lights) over the fader
//! deck: input meter, the Range fader (Min and Max caps with the Idle arrow), the Rider fader,
//! Output and the output meter, with the automation mode buttons underneath.
//!
//! Automation Write is driven from here: while the window is open in Write mode, the Rider's
//! position is sent to the host as one long gesture, as if someone were riding the fader.

use crate::params::{AutoMode, BFaderParams};
use crate::Shared;
use breakers_dsp::rider::{RANGE_MIN_GAP, RIDE_MAX};
use breakers_kit::controls::{led, set_once, DialScale, HwKnob, KnobLook, SegmentDisplay, SegmentReadout};
use breakers_kit::panel::keep_aspect;
use breakers_kit::{toolbar, Fader, Faceplate, Finish, LampButton, Panel, Toggle};
use craft_gui::history::History as UndoHistory;
use craft_gui::presets::PresetBrowser;
use craft_gui::theme;
use egui::{pos2, vec2, Align2, Color32, CornerRadius, Painter, Rect, Sense, Shape, Stroke, StrokeKind, Ui};
use nice_plug::context::gui::GuiContext;
use nice_plug::prelude::*;
use nice_plug_egui::resizable_window::ResizableWindow;
use nice_plug_egui::{create_egui_editor, EguiEditor, EguiEditorState, EguiNiceSettings, NiceEguiApp};
use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::time::{Duration, Instant};

const DESIGN: egui::Vec2 = vec2(560.0, 620.0);
const TOOLBAR: f32 = 30.0;

const FACEPLATE: Faceplate = Faceplate { base: Color32::from_rgb(28, 30, 35), ink: Color32::from_rgb(228, 224, 216), accent: ORANGE, finish: Finish::Brushed, corner: 6.0 };
const DECK: Faceplate = Faceplate { base: Color32::from_rgb(60, 56, 52), ink: Color32::from_rgb(228, 224, 216), accent: ORANGE, finish: Finish::Satin, corner: 6.0 };
const ORANGE: Color32 = Color32::from_rgb(255, 146, 54);
const DIM: Color32 = Color32::from_rgb(140, 136, 128);
const WELL: Color32 = Color32::from_rgb(17, 18, 22);
const GREEN: Color32 = Color32::from_rgb(90, 230, 120);
const RED: Color32 = Color32::from_rgb(255, 70, 46);
const AMBER: Color32 = Color32::from_rgb(250, 190, 60);
const LEVEL: Color32 = Color32::from_rgb(236, 206, 70);
const READOUT: SegmentDisplay = SegmentDisplay { on: Color32::from_rgb(255, 170, 84), ghost: 0.06, background: Color32::from_rgb(14, 9, 6), digits: 5, slant: 0.0 };

/// The Target strip: its bar and the level span it shows (dBFS).
const STRIP: (f32, f32, f32, f32) = (92.0, 72.0, 376.0, 20.0);
const STRIP_MIN: f32 = -48.0;
/// The target window is drawn this far either side of the target (dB).
const WINDOW_DB: f32 = 3.0;

/// The fader deck: top and height of the fader travel, and the inset at each end (half a cap
/// of the output fader, so every scale lines up).
const FADER_TOP: f32 = 304.0;
const FADER_H: f32 = 216.0;
const INSET: f32 = 8.25;
/// Column centres.
const IN_X: f32 = 48.0;
const RANGE_X: f32 = 140.0;
const RIDER_X: f32 = 282.0;
const OUT_X: f32 = 420.0;
const METER_X: f32 = 506.0;
/// Meters cover 48 dB in 24 segments.
const METER_RANGE: f32 = 48.0;

pub fn default_state() -> Arc<EguiEditorState> {
    craft_gui::window::editor_state(DESIGN, TOOLBAR)
}

pub fn create(params: Arc<BFaderParams>, shared: Arc<Shared>, state: Arc<EguiEditorState>) -> Option<EguiEditor<BFaderEditor>> {
    let mut hint = ResizeHint::default();
    hint.can_resize = true;
    hint.can_resize_horizontally = true;
    hint.can_resize_vertically = true;
    let repaint = shared.repaint.clone();
    // The Rider fader moves by itself, so undo and A/B leave it alone
    let undo = UndoHistory::excluding(params.as_ref(), &["rider"]);
    create_egui_editor(
        state,
        repaint,
        EguiNiceSettings::new().with_tile("B-Fader").with_resize_hint(hint),
        BFaderEditor {
            params,
            shared,
            gui: None,
            undo,
            presets: PresetBrowser::new(crate::factory::PLUGIN, env!("CARGO_PKG_VERSION"), crate::factory::FACTORY, crate::factory::NOT_IN_PRESETS),
            input: -150.0,
            output: -150.0,
            vocal_level: -150.0,
            clip_until: None,
            writing: false,
            grab: None,
            last_frame: Instant::now(),
        },
    )
}

pub struct BFaderEditor {
    params: Arc<BFaderParams>,
    shared: Arc<Shared>,
    gui: Option<GuiContext>,
    undo: UndoHistory,
    presets: PresetBrowser,
    /// Meter levels (dBFS) with fall-back, and the detector level for the Target strip.
    input: f32,
    output: f32,
    vocal_level: f32,
    /// The clip light stays on until then (or a click).
    clip_until: Option<Instant>,
    /// A Write-mode automation gesture is open on the Rider.
    writing: bool,
    /// The Rider fader is held: the value it was grabbed at and the drag so far (dB).
    grab: Option<(f32, f32)>,
    last_frame: Instant,
}

/// What a drag on the Range fader moves.
#[derive(Clone, Copy, PartialEq)]
enum RangePart {
    Max,
    Min,
    /// Both caps, keeping the range.
    Both,
    Idle,
}

impl NiceEguiApp for BFaderEditor {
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
        let s = &self.shared;
        let to_db = |v: f32| 20.0 * (v + 1e-9).log10();
        let input_peak = s.input_peak.swap(0.0, Ordering::Relaxed);
        let output_peak = s.output_peak.swap(0.0, Ordering::Relaxed);
        self.input = to_db(input_peak).max(self.input - 30.0 * dt);
        self.output = to_db(output_peak).max(self.output - 30.0 * dt);
        if output_peak >= 1.0 {
            self.clip_until = Some(now + Duration::from_millis(1500));
        }
        let level = s.vocal_level.load(Ordering::Relaxed);
        self.vocal_level = level.max(self.vocal_level - 30.0 * dt);
        let active = self.input > -100.0 || self.output > -100.0;

        let params = self.params.clone();
        ResizableWindow::new("b_fader").min_size(DESIGN * 0.6 + vec2(0.0, TOOLBAR)).show(ui, |ui| {
            let setter = gui.param_setter();
            let full = ui.max_rect();
            let bar = Rect::from_min_max(full.min, pos2(full.max.x, full.min.y + TOOLBAR));
            let area = Rect::from_min_max(pos2(full.min.x, bar.max.y), full.max);
            toolbar::show(ui, bar, &mut self.undo, &mut self.presets, &gui, params.as_ref());
            let panel = Panel::fit(area, DESIGN);
            ui.painter().rect_filled(area, 0.0, Color32::from_gray(8));
            self.panel(ui, &panel, &setter, &params);
            self.write_automation(&setter, &params);
            toolbar::track_undo(ui, &mut self.undo);
        });
        keep_aspect(ui, DESIGN, TOOLBAR);
        if active || self.writing || self.undo.is_pending() || self.clip_until.is_some() {
            ui.ctx().request_repaint_after(Duration::from_millis(16));
        }
    }
}

/// A dark well behind a group of controls.
fn well(painter: &Painter, panel: &Panel, x: f32, y: f32, w: f32, h: f32) {
    painter.rect_filled(panel.rect(x, y, w, h), CornerRadius::same((6.0 * panel.scale) as u8), WELL);
}

/// The y position (design units) of a fader value, -12 to +12 dB.
fn fader_y(db: f32) -> f32 {
    FADER_TOP + INSET + (FADER_H - 2.0 * INSET) * (RIDE_MAX - db.clamp(-RIDE_MAX, RIDE_MAX)) / (2.0 * RIDE_MAX)
}

/// dB per design unit of fader travel.
const DB_PER_UNIT: f32 = 2.0 * RIDE_MAX / (FADER_H - 2.0 * INSET);

/// The fader scale: +12, +6, 0, -6, -12 on one or both sides of a column.
fn fader_scale(panel: &Panel, painter: &Painter, x: f32, half: f32, sides: &[f32]) {
    for db in [12.0f32, 6.0, 0.0, -6.0, -12.0] {
        let y = fader_y(db);
        let text = if db > 0.0 { format!("+{db:.0}") } else { format!("{db:.0}") };
        for side in sides {
            let edge = x + side * half;
            panel.line(painter, (edge, y), (edge + side * 6.0, y), 1.0, DIM);
            let align = if *side < 0.0 { Align2::RIGHT_CENTER } else { Align2::LEFT_CENTER };
            panel.text(painter, edge + side * 9.0, y, align, &text, panel.font(6.5), DIM);
        }
    }
}

/// An LED bar meter filling from the bottom (0 dBFS at the top, -48 at the bottom).
fn meter_bar(painter: &Painter, panel: &Panel, x: f32, db: f32) {
    let w = 14.0;
    let segments = 24;
    let seg_h = FADER_H / segments as f32;
    painter.rect_filled(panel.rect(x - w / 2.0 - 2.0, FADER_TOP - 2.0, w + 4.0, FADER_H + 4.0), 2.0, Color32::from_rgb(10, 9, 8));
    for k in 0..segments {
        let top_db = -(k as f32) * METER_RANGE / segments as f32;
        let lit = db > top_db - METER_RANGE / segments as f32;
        let color = if k == 0 { RED } else if k < 4 { AMBER } else { GREEN };
        let r = panel.rect(x - w / 2.0, FADER_TOP + k as f32 * seg_h + 0.6, w, seg_h - 1.2);
        painter.rect_filled(r, 1.0, if lit { color } else { color.gamma_multiply(0.09) });
    }
}

/// A fader cap: a raised block with grip lines and a center mark.
fn paint_cap(painter: &Painter, rect: Rect, body: Color32, mark: Color32, s: f32) {
    painter.rect_filled(rect.translate(vec2(1.5, 2.5) * s), CornerRadius::same((3.0 * s) as u8), Color32::from_black_alpha(120));
    painter.rect_filled(rect, CornerRadius::same((3.0 * s) as u8), body);
    painter.rect_filled(Rect::from_min_size(rect.min, vec2(rect.width(), rect.height() * 0.4)).shrink(s), CornerRadius::same((2.0 * s) as u8), Color32::from_white_alpha(40));
    let h = rect.height();
    for k in [-0.32f32, -0.18, 0.18, 0.32] {
        let y = rect.center().y + k * h;
        painter.line_segment([pos2(rect.left() + 4.0 * s, y), pos2(rect.right() - 4.0 * s, y)], Stroke::new(s, Color32::from_black_alpha(60)));
    }
    painter.line_segment([pos2(rect.left() + 2.0 * s, rect.center().y), pos2(rect.right() - 2.0 * s, rect.center().y)], Stroke::new(2.0 * s, mark));
    painter.rect_stroke(rect, CornerRadius::same((3.0 * s) as u8), Stroke::new(s, Color32::from_black_alpha(150)), StrokeKind::Inside);
}

/// A fader slot running the full travel.
fn slot(painter: &Painter, panel: &Panel, x: f32, w: f32) {
    painter.rect_filled(panel.rect(x - w / 2.0, FADER_TOP, w, FADER_H), CornerRadius::same(2), Color32::from_gray(10));
}

/// Formats a dB value with its sign.
fn signed(db: f32) -> String {
    if db.abs() < 0.05 {
        "0.0".to_owned()
    } else {
        format!("{db:+.1}")
    }
}

impl BFaderEditor {
    fn panel(&mut self, ui: &mut Ui, panel: &Panel, setter: &ParamSetter, p: &BFaderParams) {
        let painter = ui.painter_at(panel.rect);
        let ink = FACEPLATE.ink;
        FACEPLATE.paint(&painter, panel);
        panel.screws(&painter, 10.0, 4.0);
        panel.series_badge(&painter, 280.0, 14.0, &crate::SERIES, 9.0, ORANGE);
        panel.text(&painter, 26.0, 36.0, Align2::LEFT_CENTER, "B-FADER", panel.font(22.0), ink);
        panel.text(&painter, 134.0, 40.0, Align2::LEFT_CENTER, "VOCAL GAIN RIDER", panel.font(9.0), ORANGE);
        LampButton::new(&p.bypass, setter).lamp(RED).text("BYPASS").show(ui, panel.rect(458.0, 24.0, 80.0, 24.0));

        self.detector(ui, panel, &painter, setter, p);
        DECK.paint_area(&painter, panel, Rect::from_min_size(pos2(14.0, 262.0), vec2(532.0, 346.0)));
        self.meters(ui, panel, &painter);
        self.range(ui, panel, &painter, setter, p);
        self.rider(ui, panel, &painter, setter, p);
        self.output(ui, panel, &painter, setter, p);
        self.automation(ui, panel, &painter, setter, p);
    }

    fn detector(&mut self, ui: &mut Ui, panel: &Panel, painter: &Painter, setter: &ParamSetter, p: &BFaderParams) {
        let ink = FACEPLATE.ink;
        let s = &self.shared;
        well(painter, panel, 16.0, 58.0, 528.0, 196.0);

        // The Target strip: the vocal level against the target window; drag to set the target
        let (sx, sy, sw, sh) = STRIP;
        let x_of = |db: f32| sx + (db.clamp(STRIP_MIN, 0.0) - STRIP_MIN) / -STRIP_MIN * sw;
        panel.text(painter, 30.0, sy + sh / 2.0, Align2::LEFT_CENTER, "TARGET", panel.font(8.5), ink);
        let strip = panel.rect(sx, sy, sw, sh);
        painter.rect_filled(strip, CornerRadius::same(2), Color32::from_rgb(8, 8, 10));
        if self.vocal_level > STRIP_MIN {
            painter.rect_filled(panel.rect(sx + 2.0, sy + 5.0, x_of(self.vocal_level) - sx - 2.0, sh - 10.0), CornerRadius::same(1), LEVEL.gamma_multiply(0.85));
        }
        let target = p.target.value();
        let window = panel.rect(x_of(target - WINDOW_DB), sy - 3.0, x_of(target + WINDOW_DB) - x_of(target - WINDOW_DB), sh + 6.0);
        painter.rect_filled(window, CornerRadius::same(3), Color32::from_white_alpha(46));
        painter.rect_stroke(window, CornerRadius::same(3), Stroke::new(panel.len(1.0), Color32::from_white_alpha(120)), StrokeKind::Inside);
        panel.line(painter, (x_of(target), sy - 2.0), (x_of(target), sy + sh + 2.0), 1.5, ORANGE);
        for db in (0..=48).step_by(6) {
            let x = x_of(-(db as f32));
            panel.line(painter, (x, sy + sh + 4.0), (x, sy + sh + 7.0), 1.0, DIM);
            panel.text(painter, x, sy + sh + 13.0, Align2::CENTER_CENTER, &format!("{}", -db), panel.font(6.0), DIM);
        }
        let resp = ui.allocate_rect(strip.expand(panel.len(3.0)), Sense::click_and_drag()).on_hover_text("Target: the vocal level the rider aims for (the bar shows the vocal's level). Drag the window, or click to place it; Ctrl+click resets to -21");
        let span = |dx: f32| dx / panel.scale / sw * -STRIP_MIN;
        if ui.input(|i| i.modifiers.command) && resp.clicked() {
            set_once(setter, &p.target, p.target.default_normalized_value());
        } else if resp.clicked() {
            if let Some(pos) = resp.interact_pointer_pos() {
                let db = STRIP_MIN + span(pos.x - strip.left());
                set_once(setter, &p.target, p.target.preview_normalized(db.round()));
            }
        }
        let id = resp.id.with("target_drag");
        if resp.drag_started() {
            setter.begin_set_parameter(&p.target);
            ui.data_mut(|d| d.insert_temp(id, (target, 0.0f32)));
        }
        if resp.dragged() {
            let (start, mut moved) = ui.data(|d| d.get_temp::<(f32, f32)>(id)).unwrap_or((target, 0.0));
            let fine = if ui.input(|i| i.modifiers.shift) { 0.15 } else { 1.0 };
            moved += span(resp.drag_delta().x) * fine;
            setter.set_parameter(&p.target, start + moved);
            ui.data_mut(|d| d.insert_temp(id, (start, moved)));
        }
        if resp.drag_stopped() {
            setter.end_set_parameter(&p.target);
        }
        SegmentReadout::new(&p.target, setter, READOUT).text(format!("{target:.1}")).show(ui, panel.rect(478.0, sy - 1.0, 58.0, 22.0)).on_hover_text("Target (dBFS): drag or double-click to type");

        // Ride/Idle
        let ride = s.active.load(Ordering::Relaxed);
        for (k, (label, on)) in [("RIDE", ride), ("IDLE", !ride)].into_iter().enumerate() {
            let y = 128.0 + k as f32 * 18.0;
            led(painter, panel.pos(34.0, y), panel.len(4.0), GREEN, if on { 1.0 } else { 0.0 });
            panel.text(painter, 44.0, y, Align2::LEFT_CENTER, label, panel.font(7.5), if on { ink } else { DIM });
        }
        ui.allocate_rect(panel.rect(26.0, 120.0, 50.0, 34.0), Sense::hover()).on_hover_text("Vocal activity: RIDE while the vocal is detected, IDLE between phrases (the rider heads for the Idle arrow)");

        // Attack
        panel.text(painter, 30.0, 172.0, Align2::LEFT_CENTER, "ATTACK", panel.font(7.5), ink);
        let fast = p.attack.value() == crate::params::Attack::Fast;
        Toggle::new(&p.attack, setter).show(ui, panel.rect(30.0, 182.0, 22.0, 46.0)).on_hover_text("Attack: how quickly the detector and the rider react. Slow for smooth riding, Fast for quick delivery and speech");
        panel.text(painter, 58.0, 190.0, Align2::LEFT_CENTER, "FAST", panel.font(7.0), if fast { ORANGE } else { DIM });
        panel.text(painter, 58.0, 220.0, Align2::LEFT_CENTER, "SLOW", panel.font(7.0), if fast { DIM } else { ORANGE });

        // Live and Spill
        let live = p.live.value();
        LampButton::new(&p.live, setter).lamp(ORANGE).text("LIVE").show(ui, panel.rect(120.0, 118.0, 60.0, 20.0)).on_hover_text("Live mode: turns on Spill, so stage noise and other instruments leaking into the microphone don't count as vocal");
        let knob = KnobLook::skirted().colors(Color32::from_gray(26), Color32::from_gray(52), ORANGE);
        HwKnob::new(&p.spill, setter).look(knob.clone()).enabled(live).scale(DialScale::ticks(7, DIM).labels(&["-48", "", "", "", "", "", "-12"])).show(ui, panel.square(150.0, 188.0, 64.0)).on_hover_text("Spill (Live mode): signals below this level (dBFS) never count as vocal. Raise it until the rider stops reacting to the stage when nobody sings");
        panel.text(painter, 150.0, 238.0, Align2::CENTER_CENTER, "SPILL", panel.font(7.5), if live { ink } else { DIM });

        // Sensitivity
        panel.line(painter, (226.0, 128.0), (290.0, 128.0), 1.0, DIM);
        panel.line(painter, (346.0, 128.0), (410.0, 128.0), 1.0, DIM);
        panel.text(painter, 318.0, 128.0, Align2::CENTER_CENTER, "SENSITIVITY", panel.font(7.0), DIM);
        HwKnob::new(&p.vocal_sens, setter).look(knob.clone()).scale(DialScale::ticks(9, DIM).labels(&["-", "", "", "", "0", "", "", "", "+"])).show(ui, panel.square(262.0, 186.0, 80.0)).on_hover_text("Vocal Sensitivity: the threshold for vocal activity. Signals above it light RIDE and are ridden; below it (breaths, dead air, bleed) the rider returns to the Idle arrow. Turn it up for soft singing, down if breaths and room noise light RIDE");
        panel.text(painter, 262.0, 238.0, Align2::CENTER_CENTER, "VOCAL", panel.font(7.5), ink);
        HwKnob::new(&p.music_sens, setter).look(knob).scale(DialScale::ticks(9, DIM).labels(&["-", "", "", "", "0", "", "", "", "+"])).show(ui, panel.square(374.0, 186.0, 80.0)).on_hover_text("Music Sensitivity: how much the vocal follows the music. When the music gets louder the target rises with it: dB for dB at 0, not at all at fully left, twice as much at fully right. Needs the music bus on the side chain");
        panel.text(painter, 374.0, 238.0, Align2::CENTER_CENTER, "MUSIC", panel.font(7.5), ink);

        // Music lift, side chain and clip lights
        let connected = s.sc_connected.load(Ordering::Relaxed);
        let lift = s.music_activity.load(Ordering::Relaxed);
        led(painter, panel.pos(458.0, 140.0), panel.len(5.0), GREEN, if connected { 0.25 + 0.75 * lift } else { 0.0 });
        panel.text(painter, 458.0, 154.0, Align2::CENTER_CENTER, "MUSIC", panel.font(6.5), if connected { ink } else { DIM });
        ui.allocate_rect(panel.rect(444.0, 128.0, 28.0, 32.0), Sense::hover()).on_hover_text(if connected {
            "Music: soft green when the music isn't affecting the rider, brighter as louder music lifts the vocal"
        } else {
            "Music: no side chain connected. Send the instrumental bus to B-Fader's side chain input to use Music Sensitivity"
        });
        let clipping = self.clip_until.is_some_and(|t| Instant::now() < t);
        if self.clip_until.is_some_and(|t| Instant::now() >= t) {
            self.clip_until = None;
        }
        led(painter, panel.pos(510.0, 140.0), panel.len(5.0), RED, if clipping { 1.0 } else { 0.0 });
        panel.text(painter, 510.0, 154.0, Align2::CENTER_CENTER, "CLIP", panel.font(6.5), if clipping { ink } else { DIM });
        if ui.allocate_rect(panel.rect(496.0, 128.0, 28.0, 32.0), Sense::click()).on_hover_text("Clip: the output reached 0 dBFS (click to clear). Lower the Output fader").clicked() {
            self.clip_until = None;
        }
        panel.text(painter, 484.0, 196.0, Align2::CENTER_CENTER, if connected { "SIDE CHAIN IN" } else { "NO SIDE CHAIN" }, panel.font(6.5), if connected { GREEN.gamma_multiply(0.8) } else { DIM });
    }

    fn meters(&mut self, ui: &mut Ui, panel: &Panel, painter: &Painter) {
        let ink = DECK.ink;
        for (x, label, db, tip) in [(IN_X, "IN", self.input, "Input level (peak, dBFS)"), (METER_X, "OUT", self.output, "Output level (peak, dBFS)")] {
            panel.text(painter, x, 286.0, Align2::CENTER_CENTER, label, panel.font(8.0), ink);
            meter_bar(painter, panel, x, db);
            for k in (0..=48).step_by(12) {
                let y = FADER_TOP + k as f32 / METER_RANGE * FADER_H;
                let side = if x < RIDER_X { 1.0 } else { -1.0 };
                let edge = x + side * 10.0;
                panel.text(painter, edge + side * 2.0, y, if side > 0.0 { Align2::LEFT_CENTER } else { Align2::RIGHT_CENTER }, &format!("{}", -k), panel.font(5.5), DIM);
            }
            let text = if db < -99.0 { "-INF".to_owned() } else { format!("{db:.0}") };
            SegmentDisplay { digits: 4, ..READOUT }.paint(painter, panel.rect(x - 20.0, 530.0, 40.0, 20.0), &text);
            ui.allocate_rect(panel.rect(x - 10.0, FADER_TOP, 20.0, FADER_H), Sense::hover()).on_hover_text(tip);
        }
    }

    fn range(&mut self, ui: &mut Ui, panel: &Panel, painter: &Painter, setter: &ParamSetter, p: &BFaderParams) {
        panel.text(painter, RANGE_X, 286.0, Align2::CENTER_CENTER, "RANGE", panel.font(8.0), DECK.ink);
        fader_scale(panel, painter, RANGE_X, 22.0, &[1.0]);
        slot(painter, panel, RANGE_X, 6.0);
        let (lo, hi) = (p.range_min.value(), p.range_max.value());
        let idle = p.idle.value().clamp(lo, hi.max(lo + RANGE_MIN_GAP));
        // The riding range, shaded between the caps
        let band = panel.rect(RANGE_X - 16.0, fader_y(hi), 32.0, fader_y(lo) - fader_y(hi));
        painter.rect_filled(band, CornerRadius::same(2), ORANGE.gamma_multiply(0.14));
        for db in [hi, lo] {
            let r = panel.rect(RANGE_X - 17.0, fader_y(db) - 8.0, 34.0, 16.0);
            paint_cap(painter, r, Color32::from_gray(40), Color32::from_gray(210), panel.scale);
        }
        // The idle arrow, left of the slot
        let (ax, ay) = (RANGE_X - 26.0, fader_y(idle));
        painter.add(Shape::convex_polygon(vec![panel.pos(ax - 9.0, ay - 6.0), panel.pos(ax, ay), panel.pos(ax - 9.0, ay + 6.0)], ORANGE, Stroke::NONE));
        painter.line_segment([panel.pos(RANGE_X - 16.0, ay), panel.pos(RANGE_X + 16.0, ay)], Stroke::new(panel.len(1.0), ORANGE.gamma_multiply(0.6)));

        let area = panel.rect(RANGE_X - 38.0, FADER_TOP, 60.0, FADER_H);
        let resp = ui.allocate_rect(area, Sense::click_and_drag()).on_hover_text("Range: drag the top cap for the most gain the rider may add, the bottom cap for the most it may take away, between them to move both, and the arrow for the Idle position (where the rider rests between phrases). Ctrl+click resets");
        let all = [&p.range_min, &p.range_max, &p.idle];
        if resp.clicked() && ui.input(|i| i.modifiers.command) {
            for param in all {
                set_once(setter, param, param.default_normalized_value());
            }
        }
        let id = resp.id.with("range_drag");
        if resp.drag_started() {
            let at = resp.interact_pointer_pos().unwrap_or_default();
            let (x, y) = ((at.x - panel.rect.left()) / panel.scale, (at.y - panel.rect.top()) / panel.scale);
            let part = if x < RANGE_X - 18.0 {
                RangePart::Idle
            } else if (y - fader_y(hi)).abs() <= 9.0 {
                RangePart::Max
            } else if (y - fader_y(lo)).abs() <= 9.0 {
                RangePart::Min
            } else if y > fader_y(hi) && y < fader_y(lo) {
                RangePart::Both
            } else if y < fader_y(hi) {
                RangePart::Max
            } else {
                RangePart::Min
            };
            for param in all {
                setter.begin_set_parameter(param);
            }
            ui.data_mut(|d| d.insert_temp(id, (part, lo, hi, p.idle.value(), 0.0f32)));
        }
        if resp.dragged() {
            if let Some((part, lo0, hi0, idle0, mut moved)) = ui.data(|d| d.get_temp::<(RangePart, f32, f32, f32, f32)>(id)) {
                let fine = if ui.input(|i| i.modifiers.shift) { 0.15 } else { 1.0 };
                moved -= resp.drag_delta().y / panel.scale * DB_PER_UNIT * fine;
                let snap = |v: f32| (v * 10.0).round() / 10.0;
                match part {
                    RangePart::Max => {
                        let hi = snap(hi0 + moved).clamp(-RIDE_MAX + RANGE_MIN_GAP, RIDE_MAX);
                        setter.set_parameter(&p.range_max, hi);
                        // Pushing the top cap down past the bottom one takes it along
                        setter.set_parameter(&p.range_min, lo0.min(hi - RANGE_MIN_GAP));
                    }
                    RangePart::Min => {
                        let lo = snap(lo0 + moved).clamp(-RIDE_MAX, RIDE_MAX - RANGE_MIN_GAP);
                        setter.set_parameter(&p.range_min, lo);
                        setter.set_parameter(&p.range_max, hi0.max(lo + RANGE_MIN_GAP));
                    }
                    RangePart::Both => {
                        let shift = snap(moved).clamp(-RIDE_MAX - lo0, RIDE_MAX - hi0);
                        setter.set_parameter(&p.range_min, lo0 + shift);
                        setter.set_parameter(&p.range_max, hi0 + shift);
                        setter.set_parameter(&p.idle, (idle0 + shift).clamp(-RIDE_MAX, RIDE_MAX));
                    }
                    RangePart::Idle => setter.set_parameter(&p.idle, snap(idle0 + moved).clamp(lo0, hi0)),
                }
                ui.data_mut(|d| d.insert_temp(id, (part, lo0, hi0, idle0, moved)));
            }
        }
        if resp.drag_stopped() {
            for param in all {
                setter.end_set_parameter(param);
            }
        }
        let (lo, hi) = (p.range_min.value(), p.range_max.value());
        SegmentDisplay { digits: 4, ..READOUT }.paint(painter, panel.rect(RANGE_X - 26.0, 530.0, 52.0, 20.0), &format!("{:.1}", (hi - lo).max(RANGE_MIN_GAP)));
        ui.allocate_rect(panel.rect(RANGE_X - 26.0, 530.0, 52.0, 20.0), Sense::hover()).on_hover_text(format!("Effective range: {:.1} dB in all ({} to {} dB), idle {} dB", hi - lo, signed(lo), signed(hi), signed(p.idle.value())));
    }

    fn rider(&mut self, ui: &mut Ui, panel: &Panel, painter: &Painter, setter: &ParamSetter, p: &BFaderParams) {
        let mode = p.automation.value();
        panel.text(painter, RIDER_X, 286.0, Align2::CENTER_CENTER, "RIDER", panel.font(8.0), DECK.ink);
        fader_scale(panel, painter, RIDER_X, 40.0, &[-1.0, 1.0]);
        for k in 0..=24 {
            let y = fader_y(-RIDE_MAX + k as f32);
            let w = if k % 6 == 0 { 30.0 } else { 22.0 };
            panel.line(painter, (RIDER_X - w, y), (RIDER_X - 14.0, y), 1.0, Color32::from_black_alpha(90));
            panel.line(painter, (RIDER_X + 14.0, y), (RIDER_X + w, y), 1.0, Color32::from_black_alpha(90));
        }
        slot(painter, panel, RIDER_X, 8.0);
        // The calibration line at 0: the target
        panel.line(painter, (RIDER_X - 36.0, fader_y(0.0)), (RIDER_X + 36.0, fader_y(0.0)), 1.0, ORANGE.gamma_multiply(0.5));

        let value = match self.grab {
            Some((start, moved)) => (start + moved).clamp(-RIDE_MAX, RIDE_MAX),
            None => self.shared.rider_db.load(Ordering::Relaxed),
        };
        let cap = panel.rect(RIDER_X - 30.0, fader_y(value) - 14.0, 60.0, 28.0);
        paint_cap(painter, cap, Color32::from_rgb(226, 220, 206), ORANGE, panel.scale);

        let area = panel.rect(RIDER_X - 34.0, FADER_TOP, 68.0, FADER_H);
        let tip = match mode {
            AutoMode::Read => "Rider: following the host's automation lane. Grab it to override by hand",
            AutoMode::Write => "Rider: riding automatically and writing its moves to the host's automation (while this window is open). Grab it to ride by hand",
            AutoMode::Off => "Rider: rides automatically. Grab it to ride by hand; automatic riding carries on from where you let go",
        };
        let resp = ui.allocate_rect(area, Sense::click_and_drag()).on_hover_text(tip);
        if resp.drag_started() {
            self.grab = Some((value, 0.0));
            self.shared.manual.store(true, Ordering::Relaxed);
            if !self.writing {
                setter.begin_set_parameter(&p.rider);
            }
            setter.set_parameter(&p.rider, value);
        }
        if resp.dragged() {
            if let Some((start, moved)) = &mut self.grab {
                let fine = if ui.input(|i| i.modifiers.shift) { 0.15 } else { 1.0 };
                *moved -= resp.drag_delta().y / panel.scale * DB_PER_UNIT * fine;
                let v = (*start + *moved).clamp(-RIDE_MAX, RIDE_MAX);
                if !self.writing {
                    setter.set_parameter(&p.rider, v);
                }
            }
        }
        if resp.drag_stopped() {
            if !self.writing {
                setter.end_set_parameter(&p.rider);
            }
            self.grab = None;
            self.shared.manual.store(false, Ordering::Relaxed);
        }
        let display = SegmentDisplay { digits: 5, ..READOUT };
        display.paint(painter, panel.rect(RIDER_X - 30.0, 530.0, 60.0, 20.0), &signed(value));
    }

    fn output(&mut self, ui: &mut Ui, panel: &Panel, painter: &Painter, setter: &ParamSetter, p: &BFaderParams) {
        panel.text(painter, OUT_X, 286.0, Align2::CENTER_CENTER, "OUTPUT", panel.font(8.0), DECK.ink);
        fader_scale(panel, painter, OUT_X, 18.0, &[-1.0]);
        let tip = "Output: trims the level after riding (-12 to +12 dB). Watch the clip light";
        Fader::new(&p.output, setter).cap(Color32::from_gray(205)).ticks(9, Color32::from_black_alpha(90)).show(ui, panel.rect(OUT_X - 15.0, FADER_TOP, 30.0, FADER_H)).on_hover_text(tip);
        SegmentReadout::new(&p.output, setter, SegmentDisplay { digits: 4, ..READOUT }).text(signed(p.output.value())).show(ui, panel.rect(OUT_X - 26.0, 530.0, 52.0, 20.0)).on_hover_text(tip);
    }

    fn automation(&mut self, ui: &mut Ui, panel: &Panel, painter: &Painter, setter: &ParamSetter, p: &BFaderParams) {
        panel.line(painter, (196.0, 568.0), (246.0, 568.0), 1.0, DIM);
        panel.line(painter, (318.0, 568.0), (368.0, 568.0), 1.0, DIM);
        panel.text(painter, RIDER_X, 568.0, Align2::CENTER_CENTER, "AUTOMATION", panel.font(7.0), DECK.ink);
        let buttons = [
            ("OFF", AMBER, "Off: the rider uses its own engine and neither sends nor reads automation"),
            ("WRITE", RED, "Write: every Rider move is sent to the host's automation lane (arm the Rider parameter and put the track in write, touch or latch mode). Writing needs this window open"),
            ("READ", GREEN, "Read: the Rider follows the host's automation lane instead of its own engine, so you can edit the written moves"),
        ];
        for (i, (text, color, tip)) in buttons.into_iter().enumerate() {
            LampButton::new(&p.automation, setter).lamp(color).text(text).selects(i).show(ui, panel.rect(204.0 + i as f32 * 54.0, 578.0, 50.0, 20.0)).on_hover_text(tip);
        }
    }

    /// Sends the Rider's position to the host while in Write mode, as one gesture.
    fn write_automation(&mut self, setter: &ParamSetter, p: &BFaderParams) {
        let write = p.automation.value() == AutoMode::Write;
        if write && !self.writing {
            // A by-hand gesture in progress becomes the write gesture
            if self.grab.is_none() {
                setter.begin_set_parameter(&p.rider);
            }
            self.writing = true;
        } else if !write && self.writing {
            if self.grab.is_none() {
                setter.end_set_parameter(&p.rider);
            }
            self.writing = false;
        }
        if self.writing {
            let value = match self.grab {
                Some((start, moved)) => (start + moved).clamp(-RIDE_MAX, RIDE_MAX),
                None => self.shared.rider_db.load(Ordering::Relaxed),
            };
            if (value - p.rider.value()).abs() > 0.01 {
                setter.set_parameter(&p.rider, value);
            }
        }
    }
}
