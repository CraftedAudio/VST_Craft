//! The V-Tape 37 front panel: the tape deck with its reels on top (they turn while audio runs,
//! faster at 15 ips), the transport and level controls on the cream plate below it, and the
//! slate control panel at the bottom with wow, flutter, noise and saturation, the two VU meters
//! and the delay section.
//!
//! The panel is drawn in design units (see `DESIGN`) and scales with the window. The toolbar
//! above it holds presets, undo/redo and A/B.

use crate::params::{DelayMode, DelayType, MeterSource, Speed, Tracks, VTape37Params};
use crate::Shared;
use breakers_kit::controls::{led, set_once, vu_position, DialScale, Needle, SegmentDisplay, SegmentReadout};
use breakers_kit::panel::keep_aspect;
use breakers_kit::{toolbar, Faceplate, Finish, HwKnob, KnobLook, LampButton, Panel, Toggle, VuMeter};
use craft_gui::history::History as UndoHistory;
use craft_gui::presets::PresetBrowser;
use craft_gui::theme;
use egui::{pos2, vec2, Align2, Color32, CornerRadius, Mesh, Painter, Pos2, Rect, Response, Stroke, StrokeKind, Ui, Vec2};
use nice_plug::context::gui::GuiContext;
use nice_plug::prelude::*;
use nice_plug_egui::resizable_window::ResizableWindow;
use nice_plug_egui::{create_egui_editor, EguiEditor, EguiEditorState, EguiNiceSettings, NiceEguiApp};
use std::f32::consts::TAU;
use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::time::{Duration, Instant};

/// The panel's design size (its proportions are kept when the window is resized).
const DESIGN: Vec2 = vec2(1160.0, 760.0);
const TOOLBAR: f32 = 30.0;
/// Where the deck ends and the two control plates begin (design y).
const DECK_BOTTOM: f32 = 330.0;
const UPPER_BOTTOM: f32 = 500.0;

const DECK: Faceplate = Faceplate { base: Color32::from_rgb(44, 46, 48), ink: Color32::from_rgb(214, 210, 198), accent: Color32::from_rgb(232, 170, 70), finish: Finish::Brushed, corner: 8.0 };
const UPPER: Faceplate = Faceplate { base: Color32::from_rgb(212, 206, 190), ink: Color32::from_rgb(38, 36, 34), accent: Color32::from_rgb(170, 52, 36), finish: Finish::Satin, corner: 4.0 };
const LOWER: Faceplate = Faceplate { base: Color32::from_rgb(46, 58, 74), ink: Color32::from_rgb(226, 220, 202), accent: Color32::from_rgb(240, 176, 70), finish: Finish::Satin, corner: 8.0 };
const AMBER: Color32 = Color32::from_rgb(244, 182, 70);
const RED: Color32 = Color32::from_rgb(236, 74, 52);
const TAPE: Color32 = Color32::from_rgb(78, 52, 36);

/// The reels' turns per second at 15 ips with a full pack (half that at 7.5 ips).
const REEL_RPS: f32 = 0.33;
/// How full each reel is (pack radius over reel radius): the supply reel on the left.
const PACKS: [f32; 2] = [0.86, 0.56];

pub fn default_state() -> Arc<EguiEditorState> {
    craft_gui::window::editor_state(DESIGN, TOOLBAR)
}

pub fn create(params: Arc<VTape37Params>, shared: Arc<Shared>, state: Arc<EguiEditorState>) -> Option<EguiEditor<VTape37Editor>> {
    let mut hint = ResizeHint::default();
    hint.can_resize = true;
    hint.can_resize_horizontally = true;
    hint.can_resize_vertically = true;
    let repaint = shared.repaint.clone();
    let undo = UndoHistory::new(params.as_ref());
    let links = Links::new(&params);
    create_egui_editor(
        state,
        repaint,
        EguiNiceSettings::new().with_tile("V-Tape 37").with_resize_hint(hint),
        VTape37Editor {
            params,
            shared,
            gui: None,
            undo,
            presets: PresetBrowser::new(crate::factory::PLUGIN, env!("CARGO_PKG_VERSION"), crate::factory::FACTORY, crate::factory::NOT_IN_PRESETS),
            needles: [Needle::vu(); 2],
            vu_db: [-150.0; 2],
            clip_hold: 0.0,
            reels: [0.0, 0.4],
            links,
            last_frame: Instant::now(),
        },
    )
}

/// The normalized values of linked control pairs last frame, to see which one the user moved.
struct Links {
    levels: [f32; 2],
    delay_level: [f32; 2],
    delay_time: [f32; 2],
    delay_note: [f32; 2],
}

impl Links {
    fn new(p: &VTape37Params) -> Self {
        fn n<P: Param>(a: &P, b: &P) -> [f32; 2] {
            [a.unmodulated_normalized_value(), b.unmodulated_normalized_value()]
        }
        Self {
            levels: n(&p.input, &p.output),
            delay_level: n(&p.delay_level_l, &p.delay_level_r),
            delay_time: n(&p.delay_time_l, &p.delay_time_r),
            delay_note: n(&p.delay_note_l, &p.delay_note_r),
        }
    }
}

/// Keeps a linked pair together: when the user moves one control in the editor, the other moves
/// by the same amount (`sign` 1) or the opposite amount (`sign` -1), so their offset is kept.
#[allow(clippy::too_many_arguments)]
fn follow<P: Param>(setter: &ParamSetter, a: &P, b: &P, ra: &Response, rb: &Response, last: &mut [f32; 2], sign: f32, linked: bool) {
    let (na, nb) = (a.unmodulated_normalized_value(), b.unmodulated_normalized_value());
    let touched = |r: &Response| r.dragged() || r.hovered() || r.has_focus();
    if linked {
        let (da, db) = (na - last[0], nb - last[1]);
        if da.abs() > 1e-5 && touched(ra) && !touched(rb) {
            set_once(setter, b, (nb + sign * da).clamp(0.0, 1.0));
        } else if db.abs() > 1e-5 && touched(rb) && !touched(ra) {
            set_once(setter, a, (na + sign * db).clamp(0.0, 1.0));
        }
    }
    *last = [a.unmodulated_normalized_value(), b.unmodulated_normalized_value()];
}

pub struct VTape37Editor {
    params: Arc<VTape37Params>,
    shared: Arc<Shared>,
    gui: Option<GuiContext>,
    undo: UndoHistory,
    presets: PresetBrowser,
    needles: [Needle; 2],
    /// Held VU levels, dBFS.
    vu_db: [f32; 2],
    /// Seconds the clip light stays on.
    clip_hold: f32,
    /// Reel angles, radians.
    reels: [f32; 2],
    links: Links,
    last_frame: Instant,
}

impl NiceEguiApp for VTape37Editor {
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
        let params = self.params.clone();
        let moving = self.update_meters(dt);
        let spinning = self.shared.running.load(Ordering::Relaxed) && !params.bypass.value();
        if spinning {
            let rps = REEL_RPS * if params.speed.value() == Speed::High { 1.0 } else { 0.5 };
            for (angle, pack) in self.reels.iter_mut().zip(PACKS) {
                // A smaller pack turns faster for the same tape speed
                *angle = (*angle + dt * TAU * rps * PACKS[0] / pack).rem_euclid(TAU);
            }
        }

        ResizableWindow::new("v_tape_37").min_size(DESIGN * 0.5 + vec2(0.0, TOOLBAR)).show(ui, |ui| {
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
        if moving || spinning || self.clip_hold > 0.0 || self.undo.is_pending() {
            ui.ctx().request_repaint_after(Duration::from_millis(16));
        }
    }
}

impl VTape37Editor {
    /// Reads the levels into the needles and the clip light. Returns whether anything moves.
    fn update_meters(&mut self, dt: f32) -> bool {
        let s = &self.shared;
        let p = &self.params;
        let r = Ordering::Relaxed;
        let input = p.meter.value() == MeterSource::Input;
        let mut moving = false;
        for c in 0..2 {
            let fresh_in = s.input_ms[c].swap(0.0, r);
            let fresh_out = s.output_ms[c].swap(0.0, r);
            let ms = if input { fresh_in } else { fresh_out };
            let db = 10.0 * (ms + 1e-15).log10();
            self.vu_db[c] = db.max(self.vu_db[c] - 40.0 * dt);
            let pos = self.needles[c].update(vu_position(self.vu_db[c] + p.vu_cal.value()), dt);
            moving |= pos > 0.005 || self.vu_db[c] > -100.0;
        }
        if s.clip.swap(false, r) {
            self.clip_hold = 1.5;
        }
        self.clip_hold = (self.clip_hold - dt).max(0.0);
        moving
    }

    fn panel(&mut self, ui: &mut Ui, panel: &Panel, setter: &ParamSetter, p: &VTape37Params) {
        let painter = ui.painter_at(panel.rect);
        DECK.paint_area(&painter, panel, Rect::from_min_max(pos2(0.0, 0.0), pos2(DESIGN.x, DECK_BOTTOM)));
        UPPER.paint_area(&painter, panel, Rect::from_min_max(pos2(0.0, DECK_BOTTOM), pos2(DESIGN.x, UPPER_BOTTOM)));
        LOWER.paint_area(&painter, panel, Rect::from_min_max(pos2(0.0, UPPER_BOTTOM), DESIGN.to_pos2()));
        panel.screws(&painter, 12.0, 4.5);
        self.deck(&painter, panel, p);
        self.upper(ui, panel, setter, p);
        self.lower(ui, panel, setter, p);
    }

    /// The deck: reels, tape path, guides, the head cover and the capstan.
    fn deck(&self, painter: &Painter, panel: &Panel, p: &VTape37Params) {
        panel.series_badge(painter, 580.0, 18.0, &crate::SERIES, 8.0, DECK.ink.gamma_multiply(0.8));
        let centers = [(250.0, 160.0), (910.0, 160.0)];
        let radius = 132.0;
        // Tape path: off the bottom of each pack, around the guides, across the heads
        let guide_l = (410.0, 286.0);
        let guide_r = (750.0, 286.0);
        let capstan = (700.0, 300.0);
        let tape = Stroke::new(panel.len(3.0), TAPE);
        let left_off = (centers[0].0 + radius * PACKS[0] * 0.5, centers[0].1 + radius * PACKS[0] * 0.866);
        let right_off = (centers[1].0 - radius * PACKS[1] * 0.5, centers[1].1 + radius * PACKS[1] * 0.866);
        for (a, b) in [(left_off, guide_l), (guide_l, (470.0, 300.0)), ((470.0, 300.0), (690.0, 300.0)), ((690.0, 300.0), guide_r), (guide_r, right_off)] {
            painter.line_segment([panel.pos(a.0, a.1), panel.pos(b.0, b.1)], tape);
        }
        for (i, (cx, cy)) in centers.into_iter().enumerate() {
            reel(painter, panel, cx, cy, radius, PACKS[i], self.reels[i]);
        }
        for g in [guide_l, guide_r] {
            post(painter, panel, g.0, g.1, 13.0);
        }
        // Pinch roller pressing the tape against the capstan
        painter.circle_filled(panel.pos(capstan.0, capstan.1 + 14.0), panel.len(13.0), Color32::from_gray(18));
        painter.circle_stroke(panel.pos(capstan.0, capstan.1 + 14.0), panel.len(13.0), Stroke::new(panel.len(1.5), Color32::from_gray(60)));
        painter.circle_filled(panel.pos(capstan.0, capstan.1 + 14.0), panel.len(3.0), Color32::from_gray(110));
        post(painter, panel, capstan.0, capstan.1 - 1.0, 6.0);

        // The head cover with the name plate
        let cover = panel.rect(468.0, 170.0, 224.0, 124.0);
        painter.rect_filled(cover.translate(vec2(panel.len(3.0), panel.len(4.0))), CornerRadius::same(panel.len(10.0) as u8), Color32::from_black_alpha(90));
        painter.rect_filled(cover, CornerRadius::same(panel.len(10.0) as u8), Color32::from_rgb(150, 152, 150));
        painter.add(breakers_kit::panel::vertical_gradient(cover.shrink(panel.len(4.0)), Color32::from_white_alpha(40), Color32::from_black_alpha(40)));
        painter.rect_stroke(cover, CornerRadius::same(panel.len(10.0) as u8), Stroke::new(panel.len(1.2), Color32::from_black_alpha(120)), StrokeKind::Inside);
        let plate = panel.rect(510.0, 196.0, 140.0, 46.0);
        painter.rect_filled(plate, CornerRadius::same(panel.len(4.0) as u8), Color32::from_rgb(28, 30, 34));
        panel.text(painter, 580.0, 213.0, Align2::CENTER_CENTER, "V-TAPE 37", panel.font(20.0), Color32::from_rgb(226, 220, 202));
        panel.text(painter, 580.0, 233.0, Align2::CENTER_CENTER, "FOUR-TRACK TUBE RECORDER", panel.font(7.0), AMBER);
        for x in [480.0, 680.0] {
            panel.screw(painter, x, 182.0, 4.0);
        }
        let speed = if p.speed.value() == Speed::High { "15 IPS" } else { "7.5 IPS" };
        panel.text(painter, 580.0, 268.0, Align2::CENTER_CENTER, speed, panel.font(9.0), Color32::from_gray(40));
    }

    /// The cream plate: formula, speed, input and output levels, bias and the delay levels and times.
    fn upper(&mut self, ui: &mut Ui, panel: &Panel, setter: &ParamSetter, p: &VTape37Params) {
        let painter = ui.painter_at(panel.rect);
        let ink = UPPER.ink;
        let mono = self.shared.mono.load(Ordering::Relaxed);

        // Formula and speed
        heading(&painter, panel, 30.0, 206.0, 356.0, "TAPE FORMULA", ink);
        for (i, text) in ["F62", "F67", "F72"].iter().enumerate() {
            LampButton::new(&p.formula, setter).selects(i).lamp(AMBER).text(text).show(ui, panel.rect(30.0 + 60.0 * i as f32, 378.0, 54.0, 42.0));
        }
        panel.text(&painter, 118.0, 440.0, Align2::CENTER_CENTER, "EARLY 60s  ·  LATE 60s  ·  EARLY 70s", panel.font(7.5), ink.gamma_multiply(0.7));
        heading(&painter, panel, 228.0, 344.0, 356.0, "SPEED", ink);
        for (i, text) in ["7.5", "15"].iter().enumerate() {
            LampButton::new(&p.speed, setter).selects(i).lamp(RED).text(text).show(ui, panel.rect(228.0 + 60.0 * i as f32, 378.0, 54.0, 42.0));
        }
        panel.text(&painter, 286.0, 440.0, Align2::CENTER_CENTER, "IPS", panel.font(8.0), ink.gamma_multiply(0.7));

        // Input and output levels
        let big = KnobLook::skirted().colors(Color32::from_gray(26), Color32::from_gray(52), Color32::WHITE);
        let levels: &[&str] = &["-18", "0", "+18"];
        panel.label(&painter, 420.0, 356.0, "INPUT", 10.0, ink);
        let ri = HwKnob::new(&p.input, setter).look(big.clone()).scale(DialScale::ticks(13, ink).labels(levels)).show(ui, panel.square(420.0, 420.0, 96.0));
        panel.label(&painter, 620.0, 356.0, "OUTPUT", 10.0, ink);
        let ro = HwKnob::new(&p.output, setter).look(big).scale(DialScale::ticks(13, ink).labels(levels)).show(ui, panel.square(620.0, 420.0, 96.0));
        LampButton::new(&p.level_link, setter).lamp(AMBER).text("LEVEL LINK").show(ui, panel.rect(474.0, 404.0, 92.0, 26.0)).on_hover_text("Input and Output move in opposite directions, so the level stays about the same");
        panel.text(&painter, 520.0, 448.0, Align2::CENTER_CENTER, "0 / 0 = THE CLASSIC LEVELS", panel.font(6.5), ink.gamma_multiply(0.6));
        follow(setter, &p.input, &p.output, &ri, &ro, &mut self.links.levels, -1.0, p.level_link.value());

        // Bias
        heading(&painter, panel, 690.0, 870.0, 356.0, "BIAS", ink);
        for (i, text) in ["NOM", "+3", "+5"].iter().enumerate() {
            LampButton::new(&p.bias, setter).selects(i).lamp(AMBER).text(text).show(ui, panel.rect(690.0 + 62.0 * i as f32, 378.0, 56.0, 42.0));
        }
        panel.text(&painter, 780.0, 440.0, Align2::CENTER_CENTER, "dB OVER", panel.font(8.0), ink.gamma_multiply(0.7));

        // Delay levels and times
        heading(&painter, panel, 900.0, 1130.0, 344.0, "DELAY", ink);
        let slap = p.delay_type.value() == DelayType::Slap;
        let small = KnobLook::skirted().colors(Color32::from_gray(30), Color32::from_gray(56), Color32::WHITE);
        let scale: &[&str] = if slap { &["OFF", "0"] } else { &["OFF", "100"] };
        panel.text(&painter, 912.0, 382.0, Align2::CENTER_CENTER, "L", panel.font(9.0), ink);
        let rll = HwKnob::new(&p.delay_level_l, setter).look(small.clone()).scale(DialScale::ticks(9, ink).labels(scale)).show(ui, panel.square(948.0, 382.0, 52.0));
        panel.text(&painter, 912.0, 446.0, Align2::CENTER_CENTER, "R", panel.font(9.0), ink);
        let rlr = HwKnob::new(&p.delay_level_r, setter).look(small).scale(DialScale::ticks(9, ink).labels(scale)).enabled(!mono).show(ui, panel.square(948.0, 446.0, 52.0));
        panel.text(&painter, 948.0, 484.0, Align2::CENTER_CENTER, if slap { "LEVEL [dB]" } else { "LEVEL [%]" }, panel.font(7.5), ink);
        let link = p.delay_link.value() && !mono;
        follow(setter, &p.delay_level_l, &p.delay_level_r, &rll, &rlr, &mut self.links.delay_level, 1.0, link);

        let display = SegmentDisplay { digits: 4, ..SegmentDisplay::default() };
        let bpm = self.shared.bpm.load(Ordering::Relaxed);
        if p.delay_sync.value() {
            let note = |n: &EnumParam<crate::params::Note>| n.to_string().to_ascii_lowercase();
            let rl = SegmentReadout::new(&p.delay_note_l, setter, display).text(note(&p.delay_note_l)).show(ui, panel.rect(1016.0, 366.0, 100.0, 32.0));
            let rl = rl.on_hover_text(format!("{:.0} ms at {bpm:.0} BPM (2 s at most)", p.delay_note_l.value().ms(bpm)));
            let rr = if mono {
                display.paint(&painter, panel.rect(1016.0, 430.0, 100.0, 32.0), "");
                rl.clone()
            } else {
                let r = SegmentReadout::new(&p.delay_note_r, setter, display).text(note(&p.delay_note_r)).show(ui, panel.rect(1016.0, 430.0, 100.0, 32.0));
                r.on_hover_text(format!("{:.0} ms at {bpm:.0} BPM (2 s at most)", p.delay_note_r.value().ms(bpm)))
            };
            follow(setter, &p.delay_note_l, &p.delay_note_r, &rl, &rr, &mut self.links.delay_note, 1.0, link);
        } else {
            let ms = |v: f32| format!("{:.0}", v);
            let rl = SegmentReadout::new(&p.delay_time_l, setter, display).text(ms(p.delay_time_l.value())).show(ui, panel.rect(1016.0, 366.0, 100.0, 32.0)).on_hover_text("Delay time, left (ms): drag, scroll or double-click");
            let rr = if mono {
                display.paint(&painter, panel.rect(1016.0, 430.0, 100.0, 32.0), "");
                rl.clone()
            } else {
                SegmentReadout::new(&p.delay_time_r, setter, display).text(ms(p.delay_time_r.value())).show(ui, panel.rect(1016.0, 430.0, 100.0, 32.0)).on_hover_text("Delay time, right (ms)")
            };
            follow(setter, &p.delay_time_l, &p.delay_time_r, &rl, &rr, &mut self.links.delay_time, 1.0, link);
        }
        panel.text(&painter, 1066.0, 484.0, Align2::CENTER_CENTER, if p.delay_sync.value() { "TIME [NOTE]" } else { "TIME [ms]" }, panel.font(7.5), ink);
        LampButton::new(&p.delay_link, setter).lamp(AMBER).text("LINK").show(ui, panel.rect(986.0, 403.0, 44.0, 20.0)).on_hover_text("Left and right move together, keeping their offset");
        LampButton::new(&p.delay_sync, setter).lamp(AMBER).text("SYNC").show(ui, panel.rect(1040.0, 403.0, 52.0, 20.0)).on_hover_text("Delay times in note values at the host tempo");
    }

    /// The slate panel: tracks and HQ, wow, flutter, noise, saturation, the VU meters and the
    /// delay filters, type and mode.
    fn lower(&mut self, ui: &mut Ui, panel: &Panel, setter: &ParamSetter, p: &VTape37Params) {
        let painter = ui.painter_at(panel.rect);
        let ink = LOWER.ink;
        let dim = ink.gamma_multiply(0.7);
        let mono = self.shared.mono.load(Ordering::Relaxed);

        // Modeled tracks and HQ
        heading(&painter, panel, 30.0, 190.0, 528.0, "MODELED TRACKS", ink);
        let tracks: &[(usize, &str)] = if mono { &[(0, "2"), (2, "3")] } else { &[(0, "2"), (1, "2+3"), (2, "3")] };
        let w = 160.0 / tracks.len() as f32;
        for (k, &(i, text)) in tracks.iter().enumerate() {
            let r = LampButton::new(&p.tracks, setter).selects(i).lamp(AMBER).text(text).show(ui, panel.rect(30.0 + w * k as f32, 548.0, w - 6.0, 34.0));
            if mono && i == 0 && p.tracks.value() == Tracks::TwoThree {
                // A mono machine plays 2+3 as track 2: light it
                led(&painter, r.rect.center_top() + vec2(0.0, -panel.len(6.0)), panel.len(2.5), AMBER, 1.0);
            }
        }
        panel.text(&painter, 110.0, 600.0, Align2::CENTER_CENTER, if mono { "MONO: ONE TRACK" } else { "LEFT / RIGHT" }, panel.font(7.5), dim);
        heading(&painter, panel, 30.0, 190.0, 638.0, "QUALITY", ink);
        LampButton::new(&p.hq, setter).lamp(Color32::from_rgb(120, 220, 120)).text("HQ").show(ui, panel.rect(66.0, 656.0, 88.0, 32.0)).on_hover_text("Oversample the saturation 4x: cleaner when driven hard, a little more CPU (no added latency)");
        panel.text(&painter, 110.0, 704.0, Align2::CENTER_CENTER, "4x OVERSAMPLING", panel.font(7.5), dim);

        // Wow, flutter, noise and saturation
        let knob = KnobLook::chicken_head().colors(Color32::from_gray(18), Color32::from_gray(34), ink);
        let rows: [(f32, &str, &FloatParam, &[&str], &str); 6] = [
            (250.0, "RATE", &p.wow_rate, &["-50", "+50"], "Wow rate around the modeled machine's"),
            (322.0, "DEPTH", &p.wow_depth, &["OFF", "+50"], "Wow depth: slow speed drift (-50: off)"),
            (410.0, "RATE", &p.flutter_rate, &["-50", "+50"], "Flutter rate around the modeled machine's"),
            (482.0, "DEPTH", &p.flutter_depth, &["OFF", "+50"], "Flutter depth: fast speed and level wobble (-50: off)"),
            (570.0, "LEVEL", &p.noise, &["OFF", "+24"], "Hiss and modulation noise, relative to the modeled machine"),
            (650.0, "AMOUNT", &p.sat, &["0", "30"], "Tube saturation before the tape (a different color from driving the input)"),
        ];
        heading(&painter, panel, 220.0, 352.0, 528.0, "WOW", ink);
        heading(&painter, panel, 380.0, 512.0, 528.0, "FLUTTER", ink);
        heading(&painter, panel, 540.0, 600.0, 528.0, "NOISE", ink);
        heading(&painter, panel, 620.0, 680.0, 528.0, "SAT", ink);
        for (x, label, param, ends, tip) in rows {
            HwKnob::new(param, setter).look(knob.clone()).scale(DialScale::ticks(11, dim).labels(ends)).show(ui, panel.square(x, 590.0, 66.0)).on_hover_text(tip);
            panel.label(&painter, x, 636.0, label, 8.0, ink);
        }
        panel.text(&painter, 435.0, 700.0, Align2::CENTER_CENTER, "0 = THE MODELED MACHINE  ·  SPEED CHANGES BOTH", panel.font(7.5), dim);

        // VU meters, calibration, source and clip
        let well = panel.rect(704.0, 520.0, 300.0, 140.0);
        painter.rect_filled(well, CornerRadius::same(panel.len(8.0) as u8), Color32::from_rgb(22, 26, 32));
        for c in 0..2 {
            let vu = VuMeter { face: Color32::from_rgb(240, 228, 196), ..VuMeter::default() };
            vu.paint(&painter, panel.rect(714.0 + 146.0 * c as f32, 530.0, 134.0, 96.0), self.needles[if mono { 0 } else { c }].position());
        }
        panel.text(&painter, 786.0, 644.0, Align2::CENTER_CENTER, "L", panel.font(8.0), dim);
        panel.text(&painter, 932.0, 644.0, Align2::CENTER_CENTER, "R", panel.font(8.0), dim);
        HwKnob::new(&p.vu_cal, setter).look(KnobLook::knurled().colors(Color32::from_gray(150), Color32::from_gray(184), Color32::from_gray(40))).show(ui, panel.square(730.0, 680.0, 20.0)).on_hover_text("VU calibration: the headroom above 0 VU (18 dB: 0 VU = -18 dBFS)");
        panel.text(&painter, 830.0, 680.0, Align2::RIGHT_CENTER, "IN", panel.font(8.0), ink);
        Toggle::new(&p.meter, setter).horizontal().show(ui, panel.square(856.0, 680.0, 28.0));
        panel.text(&painter, 882.0, 680.0, Align2::LEFT_CENTER, "OUT", panel.font(8.0), ink);
        led(&painter, panel.pos(980.0, 680.0), panel.len(5.0), RED, if self.clip_hold > 0.0 { 1.0 } else { 0.0 });
        panel.text(&painter, 980.0, 698.0, Align2::CENTER_CENTER, "CLIP", panel.font(7.0), dim);

        // Delay filters, type and mode
        heading(&painter, panel, 1022.0, 1140.0, 528.0, "DELAY", ink);
        let fknob = KnobLook::chicken_head().colors(Color32::from_gray(18), Color32::from_gray(34), ink);
        HwKnob::new(&p.delay_hp, setter).look(fknob.clone()).scale(DialScale::ticks(9, dim)).show(ui, panel.square(1046.0, 572.0, 50.0)).on_hover_text("High-pass on the delay only");
        panel.label(&painter, 1046.0, 604.0, "HP", 8.0, ink);
        HwKnob::new(&p.delay_lp, setter).look(fknob).scale(DialScale::ticks(9, dim)).show(ui, panel.square(1046.0, 652.0, 50.0)).on_hover_text("Low-pass on the delay only");
        panel.label(&painter, 1046.0, 684.0, "LP", 8.0, ink);
        let types: &[(usize, &str)] = if mono { &[(0, "SLAP"), (1, "FDBK")] } else { &[(0, "SLAP"), (1, "FDBK"), (2, "PING")] };
        for (k, &(i, text)) in types.iter().enumerate() {
            LampButton::new(&p.delay_type, setter).selects(i).lamp(AMBER).text(text).show(ui, panel.rect(1080.0, 548.0 + 28.0 * k as f32, 62.0, 24.0));
        }
        let was = p.delay_mode.value();
        let mut clicked_return = false;
        for (i, text) in ["INSERT", "SEND/RET"].iter().enumerate() {
            let r = LampButton::new(&p.delay_mode, setter).selects(i).lamp(AMBER).text(text).show(ui, panel.rect(1080.0, 648.0 + 28.0 * i as f32, 62.0, 24.0));
            clicked_return |= i == 1 && r.clicked();
        }
        // A slap switched to Send/Return comes back at full level (0 dB)
        if clicked_return && was == DelayMode::Insert && p.delay_type.value() == DelayType::Slap {
            for level in [&p.delay_level_l, &p.delay_level_r] {
                set_once(setter, level, level.preview_normalized(100.0));
            }
            self.links.delay_level = [1.0, 1.0];
        }
        panel.text(&painter, 1111.0, 712.0, Align2::CENTER_CENTER, "MODE", panel.font(7.0), dim);
    }
}

/// A group title with a rule under it from `x0` to `x1` (design units).
fn heading(painter: &Painter, panel: &Panel, x0: f32, x1: f32, y: f32, text: &str, ink: Color32) {
    panel.text(painter, (x0 + x1) / 2.0, y, Align2::CENTER_CENTER, text, panel.font(9.0), ink);
    panel.line(painter, (x0, y + 9.0), (x1, y + 9.0), 1.0, ink.gamma_multiply(0.5));
}

/// A tape guide or capstan post.
fn post(painter: &Painter, panel: &Panel, x: f32, y: f32, r: f32) {
    let c = panel.pos(x, y);
    painter.circle_filled(c + vec2(panel.len(2.0), panel.len(3.0)), panel.len(r), Color32::from_black_alpha(80));
    painter.circle_filled(c, panel.len(r), Color32::from_gray(176));
    painter.circle_filled(c - vec2(panel.len(r * 0.25), panel.len(r * 0.3)), panel.len(r * 0.5), Color32::from_gray(214));
    painter.circle_stroke(c, panel.len(r), Stroke::new(panel.len(1.0), Color32::from_gray(70)));
}

/// A filled ring segment between radii `r0` and `r1` and angles `a0` to `a1` (screen units).
fn ring_segment(painter: &Painter, c: Pos2, r0: f32, r1: f32, a0: f32, a1: f32, color: Color32) {
    let mut mesh = Mesh::default();
    let n = 16;
    for i in 0..=n {
        let a = a0 + (a1 - a0) * i as f32 / n as f32;
        let d = Vec2::angled(a);
        mesh.colored_vertex(c + d * r0, color);
        mesh.colored_vertex(c + d * r1, color);
    }
    for i in 0..n as u32 {
        let k = 2 * i;
        mesh.add_triangle(k, k + 1, k + 2);
        mesh.add_triangle(k + 1, k + 3, k + 2);
    }
    painter.add(mesh);
}

/// A ten-and-a-half-inch style reel: a tape pack behind a metal flange with three windows, at
/// rotation `angle`.
fn reel(painter: &Painter, panel: &Panel, x: f32, y: f32, radius: f32, pack: f32, angle: f32) {
    let c = panel.pos(x, y);
    let r = panel.len(radius);
    painter.circle_filled(c + vec2(panel.len(4.0), panel.len(6.0)), r, Color32::from_black_alpha(90));
    painter.circle_filled(c, r, Color32::from_rgb(178, 180, 182));
    painter.circle_stroke(c, r * 0.97, Stroke::new(panel.len(1.0), Color32::from_white_alpha(70)));
    painter.circle_stroke(c, r, Stroke::new(panel.len(1.5), Color32::from_gray(80)));
    // The windows show the tape pack (brown) and, past it, the deck below
    let span = 70f32.to_radians();
    for k in 0..3 {
        let a0 = angle + k as f32 * TAU / 3.0;
        let a1 = a0 + span;
        ring_segment(painter, c, r * 0.3, r * 0.88, a0, a1, Color32::from_rgb(26, 26, 28));
        ring_segment(painter, c, r * 0.24, r * pack.min(0.88), a0 + 0.02, a1 - 0.02, TAPE);
        // Pack layers catch a little light
        for layer in [0.45, 0.62, 0.78] {
            if layer < pack {
                let pts: Vec<Pos2> = (0..=12).map(|i| c + Vec2::angled(a0 + 0.02 + (span - 0.04) * i as f32 / 12.0) * r * layer).collect();
                painter.add(egui::Shape::line(pts, Stroke::new(panel.len(0.6), Color32::from_rgb(104, 72, 52))));
            }
        }
        // Rolled window edges
        let edge = Stroke::new(panel.len(1.2), Color32::from_gray(120));
        let d0 = Vec2::angled(a0);
        let d1 = Vec2::angled(a1);
        painter.line_segment([c + d0 * r * 0.3, c + d0 * r * 0.88], edge);
        painter.line_segment([c + d1 * r * 0.3, c + d1 * r * 0.88], edge);
    }
    // Hub with its three drive teeth
    painter.circle_filled(c, r * 0.2, Color32::from_gray(150));
    painter.circle_stroke(c, r * 0.2, Stroke::new(panel.len(1.0), Color32::from_gray(90)));
    painter.circle_filled(c, r * 0.08, Color32::from_gray(40));
    for k in 0..3 {
        let d = Vec2::angled(angle + 0.6 + k as f32 * TAU / 3.0);
        painter.line_segment([c + d * r * 0.08, c + d * r * 0.17], Stroke::new(panel.len(4.0), Color32::from_gray(60)));
    }
}
