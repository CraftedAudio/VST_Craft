//! The G-Tube2 front panel: a warm-black box with two big knobs, a THD meter between them and
//! a pair of tubes that glow with the drive.
//!
//! The panel is drawn in design units (see `DESIGN`) and scales with the window. The toolbar
//! above it holds presets, undo/redo, A/B and the UpSample menu.

use crate::params::{GTube2Params, UpSample};
use crate::Shared;
use breakers_dsp::tubes::{LED_GREEN_DB, LED_RED_DB, LED_YELLOW_DB};
use breakers_kit::controls::{led, DialScale, Needle};
use breakers_kit::panel::{keep_aspect, vertical_gradient};
use breakers_kit::{toolbar, Faceplate, Finish, HwKnob, KnobLook, LampButton, Panel, Toggle};
use craft_gui::history::History as UndoHistory;
use craft_gui::presets::PresetBrowser;
use craft_gui::theme;
use egui::{pos2, vec2, Align, Align2, Color32, CornerRadius, FontId, Layout, Painter, Pos2, Rect, Shape, Stroke, StrokeKind, Ui, UiBuilder, Vec2};
use nice_plug::context::gui::GuiContext;
use nice_plug::prelude::*;
use nice_plug_egui::resizable_window::ResizableWindow;
use nice_plug_egui::{create_egui_editor, EguiEditor, EguiEditorState, EguiNiceSettings, NiceEguiApp};
use std::f32::consts::FRAC_PI_2;
use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::time::{Duration, Instant};

/// The panel's design size (its proportions are kept when the window is resized).
const DESIGN: Vec2 = vec2(1000.0, 450.0);
const TOOLBAR: f32 = 30.0;

const FACEPLATE: Faceplate = Faceplate { base: Color32::from_rgb(30, 26, 27), ink: Color32::from_rgb(232, 222, 204), accent: Color32::from_rgb(214, 132, 72), finish: Finish::Satin, corner: 8.0 };
const COPPER: Color32 = Color32::from_rgb(214, 132, 72);
const GLOW: Color32 = Color32::from_rgb(255, 150, 60);

pub fn default_state() -> Arc<EguiEditorState> {
    craft_gui::window::editor_state(DESIGN, TOOLBAR)
}

pub fn create(params: Arc<GTube2Params>, shared: Arc<Shared>, state: Arc<EguiEditorState>) -> Option<EguiEditor<GTube2Editor>> {
    let mut hint = ResizeHint::default();
    hint.can_resize = true;
    hint.can_resize_horizontally = true;
    hint.can_resize_vertically = true;
    let repaint = shared.repaint.clone();
    let undo = UndoHistory::new(params.as_ref());
    create_egui_editor(
        state,
        repaint,
        EguiNiceSettings::new().with_tile("G-Tube2").with_resize_hint(hint),
        GTube2Editor {
            params,
            shared,
            gui: None,
            undo,
            presets: PresetBrowser::new(crate::factory::PLUGIN, env!("CARGO_PKG_VERSION"), crate::factory::FACTORY, crate::factory::NOT_IN_PRESETS),
            needle: Needle::vu(),
            input_db: -120.0,
            activity: 0.0,
            last_frame: Instant::now(),
        },
    )
}

pub struct GTube2Editor {
    params: Arc<GTube2Params>,
    shared: Arc<Shared>,
    gui: Option<GuiContext>,
    undo: UndoHistory,
    presets: PresetBrowser,
    needle: Needle,
    /// Held input peak for the Sensitivity light (dB), and a smoothed level for the tube glow.
    input_db: f32,
    activity: f32,
    last_frame: Instant,
}

/// The THD meter's needle position (0..1) for a distortion ratio: a log scale from 0.1 % at
/// the left end to 100 % at the right.
fn thd_position(thd: f32) -> f32 {
    ((100.0 * thd).max(0.03).log10() + 1.0) / 3.0
}

impl NiceEguiApp for GTube2Editor {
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

        // Meters: the light holds peaks and falls 24 dB/s, the needle has VU ballistics
        let peak = self.shared.input_peak.swap(0.0, Ordering::Relaxed);
        let peak_db = 20.0 * (peak + 1e-9).log10();
        self.input_db = peak_db.max(self.input_db - 24.0 * dt);
        let level = ((self.input_db + 40.0) / 34.0).clamp(0.0, 1.0);
        self.activity += (level - self.activity) * (1.0 - (-dt / 0.12).exp());
        let target = thd_position(self.shared.thd.load(Ordering::Relaxed));
        let before = self.needle.position();
        let pos = self.needle.update(target, dt);
        let moving = (pos - before).abs() > 1e-4 || (pos - target).abs() > 1e-3 || self.input_db > -100.0;

        let params = self.params.clone();
        ResizableWindow::new("g_tube2").min_size(DESIGN * 0.6 + vec2(0.0, TOOLBAR)).show(ui, |ui| {
            let setter = gui.param_setter();
            let full = ui.max_rect();
            let bar = Rect::from_min_max(full.min, pos2(full.max.x, full.min.y + TOOLBAR));
            let area = Rect::from_min_max(pos2(full.min.x, bar.max.y), full.max);
            toolbar::show(ui, bar, &mut self.undo, &mut self.presets, &gui, params.as_ref());
            self.upsample_menu(ui, bar, &setter, &params);
            let panel = Panel::fit(area, DESIGN);
            ui.painter().rect_filled(area, 0.0, Color32::from_gray(10));
            self.panel(ui, &panel, &setter, &params);
            toolbar::track_undo(ui, &mut self.undo);
        });
        keep_aspect(ui, DESIGN, TOOLBAR);
        if moving || self.undo.is_pending() {
            ui.ctx().request_repaint_after(Duration::from_millis(16));
        }
    }
}

impl GTube2Editor {
    /// The UpSample menu at the right end of the toolbar.
    fn upsample_menu(&self, ui: &mut Ui, bar: Rect, setter: &ParamSetter, p: &GTube2Params) {
        let right = Rect::from_min_max(pos2(bar.max.x - 230.0, bar.min.y), bar.max).shrink2(vec2(8.0, 3.0));
        let mut ui = ui.new_child(UiBuilder::new().max_rect(right).layout(Layout::right_to_left(Align::Center)));
        let current = p.upsample.value();
        let factor = self.shared.factor.load(Ordering::Relaxed) as usize;
        let text = match current {
            UpSample::Off => "Off".to_owned(),
            _ => format!("{}x", 1usize << current.stages()),
        };
        let response = egui::ComboBox::from_id_salt("g_tube2_upsample")
            .width(64.0)
            .selected_text(text)
            .show_ui(&mut ui, |ui| {
                for (value, name) in [(UpSample::Off, "Off"), (UpSample::X2, "2x"), (UpSample::X4, "4x"), (UpSample::X8, "8x")] {
                    if ui.selectable_label(current == value, name).clicked() && current != value {
                        setter.begin_set_parameter(&p.upsample);
                        setter.set_parameter(&p.upsample, value);
                        setter.end_set_parameter(&p.upsample);
                    }
                }
            });
        let rate = self.shared.sample_rate.load(Ordering::Relaxed);
        response.response.on_hover_text(format!(
            "Oversampling of the tube engine: more is cleaner at the top end but adds latency and CPU.\nIn use: {factor}x at {:.1} kHz (at most 384 kHz inside)",
            rate / 1000.0
        ));
        if factor < (1 << current.stages()) {
            ui.label(egui::RichText::new(format!("({factor}x)")).color(theme::TEXT_DIM));
        }
        ui.label("UpSample");
    }

    fn panel(&mut self, ui: &mut Ui, panel: &Panel, setter: &ParamSetter, p: &GTube2Params) {
        let painter = ui.painter_at(panel.rect);
        let ink = FACEPLATE.ink;
        let dim = ink.gamma_multiply(0.7);
        FACEPLATE.paint(&painter, panel);
        panel.screws(&painter, 13.0, 5.0);
        panel.series_badge(&painter, 500.0, 22.0, &crate::SERIES, 9.0, COPPER);

        // Name plate and bypass
        panel.text(&painter, 40.0, 30.0, Align2::LEFT_CENTER, "G-TUBE2", panel.font(22.0), COPPER);
        panel.text(&painter, 40.0, 52.0, Align2::LEFT_CENTER, "DUAL-STAGE TUBE SATURATOR", panel.font(8.0), dim);
        LampButton::new(&p.bypass, setter).lamp(Color32::from_rgb(255, 80, 50)).text("BYPASS").show(ui, panel.rect(892.0, 26.0, 66.0, 26.0));

        let small = KnobLook::skirted().colors(Color32::from_gray(20), Color32::from_gray(34), ink);
        let big = KnobLook::skirted().colors(Color32::from_gray(14), Color32::from_gray(26), COPPER);
        let zero_ten = ["0", "1", "2", "3", "4", "5", "6", "7", "8", "9", "10"];

        // Sensitivity with its light, and Bass Relief
        let (color, lit) = if self.input_db >= LED_RED_DB {
            (Color32::from_rgb(255, 60, 40), 1.0)
        } else if self.input_db >= LED_YELLOW_DB {
            (Color32::from_rgb(255, 210, 60), 1.0)
        } else if self.input_db >= LED_GREEN_DB {
            (Color32::from_rgb(80, 230, 90), 1.0)
        } else {
            (Color32::from_rgb(80, 230, 90), 0.0)
        };
        led(&painter, panel.pos(95.0, 90.0), panel.len(6.0), color, lit);
        HwKnob::new(&p.sensitivity, setter).look(small.clone()).scale(DialScale::ticks(9, dim).labels(&["-12", "", "", "", "", "", "", "", "+12"])).show(ui, panel.square(95.0, 150.0, 86.0));
        panel.label(&painter, 95.0, 204.0, "SENSITIVITY", 10.0, ink);
        HwKnob::new(&p.bass_relief, setter).look(small.clone()).scale(DialScale::ticks(11, dim).labels(&["0", "", "", "", "", "", "", "", "", "", "100"])).show(ui, panel.square(95.0, 275.0, 80.0));
        panel.label(&painter, 95.0, 326.0, "BASS RELIEF", 10.0, ink);

        // The two stages
        HwKnob::new(&p.beauty, setter).look(big.clone()).scale(DialScale::ticks(21, dim).labels(&zero_ten)).show(ui, panel.square(290.0, 200.0, 210.0));
        panel.label(&painter, 290.0, 326.0, "BEAUTY", 20.0, ink);
        panel.label(&painter, 290.0, 346.0, "EVEN HARMONICS", 8.0, dim);
        HwKnob::new(&p.beast, setter).look(big).scale(DialScale::ticks(21, dim).labels(&zero_ten)).show(ui, panel.square(710.0, 200.0, 210.0));
        panel.label(&painter, 710.0, 326.0, "BEAST", 20.0, ink);
        panel.label(&painter, 710.0, 346.0, "ODD HARMONICS", 8.0, dim);

        // Beast tube type
        panel.label(&painter, 836.0, 168.0, "TYPE A", 9.0, ink);
        Toggle::new(&p.tube_type, setter).inverted().show(ui, panel.square(836.0, 200.0, 42.0));
        panel.label(&painter, 836.0, 232.0, "TYPE B", 9.0, ink);

        // Meter, with the tubes glowing below it
        let bezel = panel.rect(400.0, 78.0, 200.0, 146.0);
        let r = CornerRadius::same(panel.len(12.0) as u8);
        painter.rect_filled(bezel, r, Color32::from_gray(12));
        painter.rect_stroke(bezel, r, Stroke::new(panel.len(1.5), COPPER.gamma_multiply(0.6)), StrokeKind::Inside);
        let glow = |knob: f32| 0.12 + 0.88 * (knob / 10.0).sqrt() * (0.35 + 0.65 * self.activity);
        let (g_beauty, g_beast) = (glow(p.beauty.value()), glow(p.beast.value()));
        thd_meter(&painter, panel.rect(414.0, 92.0, 172.0, 104.0), self.needle.position(), 0.5 * (g_beauty + g_beast));
        panel.label(&painter, 500.0, 212.0, "DISTORTION", 8.0, dim);
        tube(&painter, panel, 462.0, 290.0, g_beauty);
        tube(&painter, panel, 538.0, 290.0, g_beast);

        // Tone
        panel.section(&painter, Rect::from_min_size(pos2(878.0, 84.0), vec2(96.0, 266.0)), "TONE", 10.0, COPPER, FACEPLATE.base);
        let tone = DialScale::ticks(7, dim).labels(&["-9", "", "", "", "", "", "+9"]);
        HwKnob::new(&p.tone_pre, setter).look(small.clone()).scale(tone.clone()).show(ui, panel.square(926.0, 150.0, 72.0));
        panel.label(&painter, 926.0, 196.0, "PRE", 10.0, ink);
        HwKnob::new(&p.tone_post, setter).look(small.clone()).scale(tone).show(ui, panel.square(926.0, 270.0, 72.0));
        panel.label(&painter, 926.0, 316.0, "POST", 10.0, ink);

        // Bottom rail: Transformer -> Out -> Mix
        let rail = Stroke::new(panel.len(2.0), COPPER.gamma_multiply(0.55));
        for (a, b) in [(140.0, 462.0), (538.0, 884.0)] {
            painter.line_segment([panel.pos(a, 392.0), panel.pos(b, 392.0)], rail);
            let tip = panel.pos(b - 4.0, 392.0);
            let s = panel.len(5.0);
            painter.add(Shape::convex_polygon(vec![tip + vec2(s, 0.0), tip + vec2(-s, -s * 0.7), tip + vec2(-s, s * 0.7)], rail.color, Stroke::NONE));
        }
        panel.label(&painter, 58.0, 392.0, "OFF", 8.0, dim);
        Toggle::new(&p.transformer, setter).horizontal().show(ui, panel.square(95.0, 392.0, 40.0));
        panel.label(&painter, 132.0, 392.0, "ON", 8.0, dim);
        panel.label(&painter, 95.0, 426.0, "TRANSFORMER", 10.0, ink);
        HwKnob::new(&p.out, setter).look(small.clone()).scale(DialScale::ticks(7, dim).labels(&["-18", "", "", "", "", "", "+18"])).show(ui, panel.square(500.0, 392.0, 66.0));
        panel.label(&painter, 500.0, 432.0, "OUT", 10.0, ink);
        HwKnob::new(&p.mix, setter).look(small).scale(DialScale::ticks(11, dim)).show(ui, panel.square(926.0, 392.0, 66.0));
        panel.label(&painter, 886.0, 412.0, "DRY", 8.0, dim);
        panel.label(&painter, 966.0, 412.0, "WET", 8.0, dim);
        panel.label(&painter, 926.0, 432.0, "MIX", 10.0, ink);
    }
}

/// The distortion meter: a dark, backlit face with a log scale from 0.1 % to 100 %.
fn thd_meter(painter: &Painter, rect: Rect, position: f32, backlight: f32) {
    let h = rect.height();
    let corner = CornerRadius::same((h * 0.05) as u8);
    let cream = Color32::from_rgb(240, 222, 186);
    let red = Color32::from_rgb(235, 80, 50);
    painter.rect_filled(rect, corner, Color32::from_rgb(26, 20, 16));
    painter.add(vertical_gradient(rect.shrink(h * 0.04), Color32::from_rgba_unmultiplied(255, 150, 60, (18.0 + 40.0 * backlight) as u8), Color32::TRANSPARENT));
    let painter = painter.with_clip_rect(rect);
    let pivot = pos2(rect.center().x, rect.bottom() + h * 0.32);
    let radius = h * 1.12;
    let half = 0.8f32.min((rect.width() * 0.44 / radius).asin());
    let angle = |pos: f32| -FRAC_PI_2 - half + pos.clamp(-0.04, 1.04) * 2.0 * half;
    let at = |pos: f32, r: f32| pivot + Vec2::angled(angle(pos)) * r;
    let arc = |from: f32, to: f32, r: f32| -> Vec<Pos2> { (0..=24).map(|i| at(from + (to - from) * i as f32 / 24.0, r)).collect() };
    let red_from = thd_position(0.1);
    painter.add(Shape::line(arc(0.0, red_from, radius * 0.78), Stroke::new(h * 0.012, cream)));
    painter.add(Shape::line(arc(red_from, 1.0, radius * 0.78), Stroke::new(h * 0.045, red)));
    let font = FontId::proportional((h * 0.11).max(7.0));
    for pct in [0.2f32, 0.5, 2.0, 5.0, 20.0, 50.0] {
        let p = thd_position(pct / 100.0);
        painter.line_segment([at(p, radius * 0.76), at(p, radius * 0.81)], Stroke::new(h * 0.01, if pct >= 10.0 { red } else { cream }));
    }
    for (pct, text) in [(0.1f32, ".1"), (0.3, ".3"), (1.0, "1"), (3.0, "3"), (10.0, "10"), (30.0, "30"), (100.0, "100")] {
        let p = thd_position(pct / 100.0);
        let color = if pct >= 10.0 { red } else { cream };
        painter.line_segment([at(p, radius * 0.76), at(p, radius * 0.86)], Stroke::new(h * 0.014, color));
        painter.text(at(p, radius * 0.95), Align2::CENTER_CENTER, text, font.clone(), color);
    }
    painter.text(pos2(rect.center().x, rect.bottom() - h * 0.24), Align2::CENTER_CENTER, "THD %", FontId::proportional(h * 0.13), cream);
    let base = at(position, radius * 0.3);
    let tip = at(position, radius * 0.94);
    painter.line_segment([base + vec2(h * 0.02, h * 0.03), tip + vec2(h * 0.02, h * 0.03)], Stroke::new(h * 0.014, Color32::from_black_alpha(120)));
    painter.line_segment([base, tip], Stroke::new(h * 0.014, Color32::from_rgb(255, 196, 120)));
    painter.rect_stroke(rect, corner, Stroke::new(h * 0.02, Color32::from_black_alpha(160)), StrokeKind::Inside);
}

/// A small glass tube on a socket; `glow` 0..1 lights its heater and plate.
fn tube(painter: &Painter, panel: &Panel, cx: f32, cy: f32, glow: f32) {
    let s = panel.scale;
    let c = panel.pos(cx, cy);
    let glow = glow.clamp(0.0, 1.0);
    // Halo behind the glass
    for i in 0..10 {
        let r = 40.0 - 3.2 * i as f32;
        painter.circle_filled(c - vec2(0.0, 6.0 * s), r * s, GLOW.gamma_multiply(0.035 * glow));
    }
    // Socket and pins
    let socket = Rect::from_center_size(c + vec2(0.0, 40.0 * s), vec2(40.0, 12.0) * s);
    painter.rect_filled(socket, CornerRadius::same((3.0 * s) as u8), Color32::from_gray(38));
    painter.rect_stroke(socket, CornerRadius::same((3.0 * s) as u8), Stroke::new(s, Color32::from_gray(70)), StrokeKind::Inside);
    // Glass envelope
    let glass = Rect::from_center_size(c - vec2(0.0, 4.0 * s), vec2(32.0, 76.0) * s);
    let round = CornerRadius { nw: (16.0 * s) as u8, ne: (16.0 * s) as u8, sw: (4.0 * s) as u8, se: (4.0 * s) as u8 };
    painter.rect_filled(glass, round, Color32::from_rgba_unmultiplied(70, 72, 80, 90));
    // Plate, with the heater's glow showing through its slot
    let plate = Rect::from_center_size(c - vec2(0.0, 4.0 * s), vec2(18.0, 36.0) * s);
    painter.rect_filled(plate, CornerRadius::same((2.0 * s) as u8), Color32::from_gray(58));
    let slot = Rect::from_center_size(plate.center(), vec2(4.0, 26.0) * s);
    let hot = Color32::from_rgb(255, (110.0 + 120.0 * glow) as u8, (40.0 + 60.0 * glow) as u8);
    painter.rect_filled(slot, CornerRadius::same((2.0 * s) as u8), Color32::from_gray(20));
    painter.rect_filled(slot.shrink(0.5 * s), CornerRadius::same((2.0 * s) as u8), hot.gamma_multiply(0.25 + 0.75 * glow));
    // Getter flash at the top and highlights on the glass
    painter.rect_filled(Rect::from_center_size(glass.center_top() + vec2(0.0, 9.0 * s), vec2(20.0, 6.0) * s), CornerRadius::same((3.0 * s) as u8), Color32::from_rgba_unmultiplied(150, 150, 160, 70));
    painter.rect_stroke(glass, round, Stroke::new(1.2 * s, Color32::from_white_alpha(60)), StrokeKind::Inside);
    painter.line_segment([glass.left_top() + vec2(6.0, 18.0) * s, glass.left_bottom() + vec2(6.0, -8.0) * s], Stroke::new(2.0 * s, Color32::from_white_alpha(40)));
}
