//! The B-Delay front panel.
//!
//! Laid out in design units (`DESIGN`) and scaled with the window. The toolbar above the
//! panel holds presets, undo/redo and A/B.

use crate::params::{nearest_note, note_ms, BDelayParams, SyncMode, NOTES};
use crate::Shared;
use breakers_kit::controls::{led, led_ladder, DialScale, SegmentDisplay, SegmentReadout};
use breakers_kit::panel::keep_aspect;
use breakers_kit::{Faceplate, Finish, HwKnob, KnobLook, LampButton, Panel};
use craft_gui::history::History as UndoHistory;
use craft_gui::meter::Ballistics;
use craft_gui::presets::PresetBrowser;
use craft_gui::theme;
use egui::{pos2, vec2, Align, Align2, Color32, CornerRadius, Layout, Rect, Sense, Stroke, StrokeKind, Ui, UiBuilder};
use nice_plug::context::gui::GuiContext;
use nice_plug::prelude::*;
use nice_plug_egui::resizable_window::ResizableWindow;
use nice_plug_egui::{create_egui_editor, EguiEditor, EguiEditorState, EguiNiceSettings, NiceEguiApp};
use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::time::{Duration, Instant};

const DESIGN: egui::Vec2 = vec2(880.0, 300.0);
const TOOLBAR: f32 = 30.0;

const FACEPLATE: Faceplate = Faceplate {
    base: Color32::from_rgb(34, 60, 52),
    ink: Color32::from_rgb(234, 228, 206),
    accent: Color32::from_rgb(240, 172, 64),
    finish: Finish::Satin,
    corner: 8.0,
};
const LAMP: Color32 = Color32::from_rgb(255, 176, 60);
const DISPLAY: SegmentDisplay = SegmentDisplay {
    on: Color32::from_rgb(255, 96, 40),
    ghost: 0.07,
    background: Color32::from_rgb(20, 9, 6),
    digits: 5,
    slant: 0.08,
};

pub fn default_state() -> Arc<EguiEditorState> {
    craft_gui::window::editor_state(DESIGN, TOOLBAR)
}

pub fn create(params: Arc<BDelayParams>, shared: Arc<Shared>, state: Arc<EguiEditorState>) -> Option<EguiEditor<BDelayEditor>> {
    let mut hint = ResizeHint::default();
    hint.can_resize = true;
    hint.can_resize_horizontally = true;
    hint.can_resize_vertically = true;
    let repaint = shared.repaint.clone();
    let undo = UndoHistory::new(params.as_ref());
    create_egui_editor(
        state,
        repaint,
        EguiNiceSettings::new().with_tile("B-Delay").with_resize_hint(hint),
        BDelayEditor {
            params,
            shared,
            gui: None,
            undo,
            presets: PresetBrowser::new(crate::factory::PLUGIN, env!("CARGO_PKG_VERSION"), crate::factory::FACTORY, crate::factory::NOT_IN_PRESETS),
            meters: [Ballistics::default(); 2],
            clip_timer: 0.0,
            last_tap: None,
            tap_flash: 0.0,
            started: Instant::now(),
            last_frame: Instant::now(),
        },
    )
}

pub struct BDelayEditor {
    params: Arc<BDelayParams>,
    shared: Arc<Shared>,
    gui: Option<GuiContext>,
    undo: UndoHistory,
    presets: PresetBrowser,
    meters: [Ballistics; 2],
    /// Seconds the peak lamp stays lit.
    clip_timer: f32,
    last_tap: Option<Instant>,
    tap_flash: f32,
    started: Instant,
    last_frame: Instant,
}

impl NiceEguiApp for BDelayEditor {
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
            let p = self.shared.peak[c].swap(0.0, Ordering::Relaxed);
            if p > 1.0 {
                self.clip_timer = 1.5;
            }
            self.meters[c].update(20.0 * (p + 1e-9).log10(), dt);
        }
        self.clip_timer = (self.clip_timer - dt).max(0.0);
        self.tap_flash = (self.tap_flash - dt * 4.0).max(0.0);

        let params = self.params.clone();
        ResizableWindow::new("b_delay").min_size(DESIGN * 0.6 + vec2(0.0, TOOLBAR)).show(ui, |ui| {
            let setter = gui.param_setter();
            let full = ui.max_rect();
            let toolbar = Rect::from_min_max(full.min, pos2(full.max.x, full.min.y + TOOLBAR));
            let area = Rect::from_min_max(pos2(full.min.x, toolbar.max.y), full.max);
            self.toolbar(ui, toolbar, &gui, &params);
            let panel = Panel::fit(area, DESIGN);
            ui.painter().rect_filled(area, 0.0, Color32::from_gray(12));
            self.panel(ui, &panel, &setter, &params);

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
        keep_aspect(ui, DESIGN, TOOLBAR);
        // The tempo lamp blinks, so keep a modest frame rate even without audio
        ui.ctx().request_repaint_after(Duration::from_millis(33));
    }
}

impl BDelayEditor {
    fn toolbar(&mut self, ui: &mut Ui, rect: Rect, gui: &GuiContext, params: &BDelayParams) {
        ui.painter().rect_filled(rect, 0.0, theme::BG);
        let mut ui = ui.new_child(UiBuilder::new().max_rect(rect.shrink2(vec2(8.0, 3.0))).layout(Layout::left_to_right(Align::Center)));
        if ui.add_enabled(self.undo.can_undo(), egui::Button::new("Undo")).clicked() {
            self.undo.undo(gui);
        }
        if ui.add_enabled(self.undo.can_redo(), egui::Button::new("Redo")).clicked() {
            self.undo.redo(gui);
        }
        let ab = if self.undo.active_ab == 0 { "A/B: A" } else { "A/B: B" };
        if ui.button(ab).clicked() {
            self.undo.toggle_ab(gui);
        }
        if ui.add_enabled(!self.undo.states_equal(), egui::Button::new("Copy A>B")).on_hover_text("Copy the current setup to the other one").clicked() {
            self.undo.copy_to_other();
        }
        ui.add_space(12.0);
        if self.presets.ui(&mut ui, gui, params).loaded {
            self.undo.touch();
        }
    }

    /// The tempo the delay is running at.
    fn tempo(&self, params: &BDelayParams) -> f32 {
        match params.sync.value() {
            SyncMode::Host => {
                let bpm = self.shared.host_bpm.load(Ordering::Relaxed);
                if bpm > 0.0 { bpm } else { 120.0 }
            }
            _ => params.bpm.value(),
        }
    }

    fn delay_ms(&self, params: &BDelayParams) -> f32 {
        if params.sync.value().synced() {
            note_ms(params.time_note.value(), self.tempo(params))
        } else {
            params.time_ms.value()
        }
    }

    fn panel(&mut self, ui: &mut Ui, panel: &Panel, setter: &ParamSetter, params: &BDelayParams) {
        let painter = ui.painter_at(panel.rect);
        let ink = FACEPLATE.ink;
        FACEPLATE.paint(&painter, panel);
        panel.screws(&painter, 12.0, 4.5);
        panel.series_badge(&painter, 410.0, 22.0, &crate::SERIES, 9.0, FACEPLATE.accent);

        // Name plate
        panel.text(&painter, 34.0, 250.0, Align2::LEFT_CENTER, "B-DELAY", panel.font(24.0), ink);
        panel.text(&painter, 35.0, 274.0, Align2::LEFT_CENTER, "BREAKERS AUDIO", panel.font(9.0), FACEPLATE.accent);

        self.tap_pad(ui, panel, setter, params);
        LampButton::new(&params.lofi, setter).lamp(LAMP).text("LO-FI").show(ui, panel.rect(36.0, 176.0, 80.0, 26.0));

        let synced = params.sync.value().synced();
        let big = |look: KnobLook| look.colors(Color32::from_gray(20), Color32::from_gray(60), Color32::from_rgb(250, 240, 220));

        // Delay
        let scale = DialScale::ticks(if synced { 0 } else { 11 }, ink).labels(if synced { &["1/64", "2/1"] } else { &["1", "3500"] });
        if synced {
            HwKnob::new(&params.time_note, setter).look(big(KnobLook::skirted())).scale(scale).show(ui, panel.square(232.0, 106.0, 170.0));
        } else {
            HwKnob::new(&params.time_ms, setter).look(big(KnobLook::skirted())).scale(scale).show(ui, panel.square(232.0, 106.0, 170.0));
        }
        panel.label(&painter, 232.0, 202.0, "DELAY", 12.0, ink);

        // Display, with the stereo buttons above and the sync buttons below
        let stereo = self.shared.stereo.load(Ordering::Relaxed);
        let linked = self.shared.mono_to_stereo.load(Ordering::Relaxed);
        if stereo {
            let l = LampButton::new(&params.phase_l, setter).lamp(LAMP).text("ØL").show(ui, panel.rect(330.0, 44.0, 36.0, 24.0));
            LampButton::new(&params.ping_pong, setter).lamp(LAMP).text("PING PONG").show(ui, panel.rect(372.0, 44.0, 76.0, 24.0));
            let r = LampButton::new(&params.phase_r, setter).lamp(LAMP).text("ØR").show(ui, panel.rect(454.0, 44.0, 36.0, 24.0));
            // Mono to stereo: the phase switches work as a pair
            if linked {
                let flip = |from: &BoolParam, to: &BoolParam| {
                    setter.begin_set_parameter(to);
                    setter.set_parameter(to, !from.value());
                    setter.end_set_parameter(to);
                };
                if l.clicked() {
                    flip(&params.phase_l, &params.phase_r);
                }
                if r.clicked() {
                    flip(&params.phase_r, &params.phase_l);
                }
            }
        }
        let display = panel.rect(330.0, 78.0, 160.0, 60.0);
        if synced {
            SegmentReadout::new(&params.time_note, setter, DISPLAY).show(ui, display);
        } else {
            let ms = params.time_ms.value();
            let text = if ms < 100.0 { format!("{ms:.1}") } else { format!("{ms:.0}") };
            SegmentReadout::new(&params.time_ms, setter, DISPLAY).text(text).show(ui, display);
        }
        let mode = params.sync.value();
        let modes = [(SyncMode::Bpm, "BPM"), (SyncMode::Host, "HOST"), (SyncMode::Ms, "MS")];
        for (i, (m, text)) in modes.iter().enumerate() {
            let index = match m {
                SyncMode::Host => 0,
                SyncMode::Bpm => 1,
                SyncMode::Ms => 2,
            };
            let r = LampButton::new(&params.sync, setter).lamp(LAMP).text(text).selects(index).show(ui, panel.rect(330.0 + i as f32 * 56.0, 148.0, 48.0, 24.0));
            if r.clicked() && *m != mode {
                self.convert_time(setter, params, mode, *m);
            }
        }
        // Tempo readout: the host's tempo, or the manual one (adjustable) in BPM mode
        let tempo_rect = panel.rect(370.0, 180.0, 80.0, 26.0);
        let small = SegmentDisplay { digits: 5, ..DISPLAY };
        match mode {
            SyncMode::Bpm => {
                SegmentReadout::new(&params.bpm, setter, small).text(format!("{:.1}", params.bpm.value())).show(ui, tempo_rect);
            }
            SyncMode::Host => {
                let bpm = self.shared.host_bpm.load(Ordering::Relaxed);
                small.paint(&painter, tempo_rect, &if bpm > 0.0 { format!("{bpm:.1}") } else { "---".into() });
            }
            SyncMode::Ms => small.paint(&painter, tempo_rect, ""),
        }
        panel.text(&painter, 364.0, 193.0, Align2::RIGHT_CENTER, "BPM", panel.font(9.0), ink);

        // Feedback
        HwKnob::new(&params.feedback, setter)
            .look(big(KnobLook::skirted()))
            .scale(DialScale::ticks(11, ink).labels(&["0", "100", "200"]))
            .show(ui, panel.square(600.0, 106.0, 170.0));
        panel.label(&painter, 600.0, 202.0, "FEEDBACK", 12.0, ink);

        // Modulation
        let small_knob = KnobLook::skirted().colors(Color32::from_gray(22), Color32::from_gray(70), Color32::WHITE);
        panel.section(&painter, Rect::from_min_size(pos2(180.0, 214.0), vec2(186.0, 78.0)), "MODULATION", 9.0, ink, FACEPLATE.base);
        HwKnob::new(&params.depth, setter).look(small_knob.clone()).scale(DialScale::ticks(11, ink).labels(&["0", "100"])).show(ui, panel.square(232.0, 246.0, 58.0));
        panel.label(&painter, 232.0, 287.0, "DEPTH", 8.0, ink);
        if synced {
            HwKnob::new(&params.rate_note, setter).look(small_knob.clone()).scale(DialScale::ticks(11, ink).labels(&["1/64", "2/1"])).show(ui, panel.square(314.0, 246.0, 58.0));
        } else {
            HwKnob::new(&params.rate_hz, setter).look(small_knob.clone()).scale(DialScale::ticks(11, ink).labels(&["0.1", "6K"])).show(ui, panel.square(314.0, 246.0, 58.0));
        }
        panel.label(&painter, 314.0, 287.0, "RATE", 8.0, ink);

        // Filters
        panel.section(&painter, Rect::from_min_size(pos2(386.0, 214.0), vec2(250.0, 78.0)), "FILTERS", 9.0, ink, FACEPLATE.base);
        let freq_labels: &[&str] = &["OFF", "20K"];
        HwKnob::new(&params.hp, setter).look(small_knob.clone()).scale(DialScale::ticks(11, ink).labels(freq_labels)).show(ui, panel.square(436.0, 246.0, 58.0));
        panel.label(&painter, 436.0, 287.0, "HIPASS", 8.0, ink);
        self.link_knob(ui, panel, setter, params);
        HwKnob::new(&params.lp, setter).look(small_knob.clone()).scale(DialScale::ticks(11, ink).labels(&["20", "OFF"])).show(ui, panel.square(586.0, 246.0, 58.0));
        panel.label(&painter, 586.0, 287.0, "LOPASS", 8.0, ink);

        // Meter
        self.meter(ui, panel);

        // Output section
        HwKnob::new(&params.mix, setter).look(small_knob.clone()).scale(DialScale::ticks(11, ink)).show(ui, panel.square(815.0, 66.0, 76.0));
        panel.label(&painter, 815.0, 108.0, "DRY/WET", 9.0, ink);
        HwKnob::new(&params.output, setter).look(small_knob).scale(DialScale::ticks(13, ink).labels(&["-18", "0", "+18"])).show(ui, panel.square(815.0, 148.0, 76.0));
        panel.label(&painter, 815.0, 190.0, "OUTPUT", 9.0, ink);
        HwKnob::new(&params.analog, setter)
            .look(KnobLook::chicken_head().colors(Color32::from_gray(18), Color32::from_gray(28), Color32::from_rgb(250, 240, 220)))
            .scale(DialScale::ticks(0, ink).step_labels())
            .show(ui, panel.square(815.0, 236.0, 76.0));
        panel.label(&painter, 815.0, 282.0, "ANALOG", 9.0, ink);
    }

    /// Switching between milliseconds and note values keeps the delay as close as possible.
    fn convert_time(&self, setter: &ParamSetter, params: &BDelayParams, from: SyncMode, to: SyncMode) {
        let bpm_for = |m: SyncMode| match m {
            SyncMode::Host => {
                let b = self.shared.host_bpm.load(Ordering::Relaxed);
                if b > 0.0 { b } else { 120.0 }
            }
            _ => params.bpm.value(),
        };
        let ms = if from.synced() { note_ms(params.time_note.value(), bpm_for(from)) } else { params.time_ms.value() };
        let set_int = |p: &IntParam, v: i32| {
            setter.begin_set_parameter(p);
            setter.set_parameter(p, v);
            setter.end_set_parameter(p);
        };
        if to.synced() {
            set_int(&params.time_note, nearest_note(ms, bpm_for(to)));
            let rate_beats = 1.0 / params.rate_hz.value() * bpm_for(to) / 60.0;
            let rate_note = NOTES.iter().enumerate().min_by(|a, b| (a.1 .1 / rate_beats).log2().abs().total_cmp(&(b.1 .1 / rate_beats).log2().abs())).map_or(0, |(i, _)| i as i32);
            set_int(&params.rate_note, rate_note);
        } else {
            setter.begin_set_parameter(&params.time_ms);
            setter.set_parameter(&params.time_ms, ms);
            setter.end_set_parameter(&params.time_ms);
            let hz = bpm_for(from) / 60.0 / NOTES[params.rate_note.value().clamp(0, NOTES.len() as i32 - 1) as usize].1;
            setter.begin_set_parameter(&params.rate_hz);
            setter.set_parameter(&params.rate_hz, hz);
            setter.end_set_parameter(&params.rate_hz);
        }
    }

    /// The tap pad: the delay becomes the time between the last two taps (rounded to the
    /// nearest note value in the synced modes). Its lamp blinks at the delay time.
    fn tap_pad(&mut self, ui: &mut Ui, panel: &Panel, setter: &ParamSetter, params: &BDelayParams) {
        let rect = panel.rect(30.0, 48.0, 92.0, 92.0);
        let response = ui.allocate_rect(rect, Sense::click()).on_hover_text("Tap twice or more to set the delay");
        let pressed = response.is_pointer_button_down_on();
        if ui.input(|i| i.pointer.primary_pressed()) && response.hovered() {
            let now = Instant::now();
            if let Some(last) = self.last_tap {
                let ms = now.duration_since(last).as_secs_f32() * 1000.0;
                if (crate::params::MIN_DELAY_MS..=crate::params::MAX_DELAY_MS).contains(&ms) {
                    if params.sync.value().synced() {
                        let note = nearest_note(ms, self.tempo(params));
                        setter.begin_set_parameter(&params.time_note);
                        setter.set_parameter(&params.time_note, note);
                        setter.end_set_parameter(&params.time_note);
                    } else {
                        setter.begin_set_parameter(&params.time_ms);
                        setter.set_parameter(&params.time_ms, ms);
                        setter.end_set_parameter(&params.time_ms);
                    }
                }
            }
            self.last_tap = Some(now);
            self.tap_flash = 1.0;
        }

        let painter = ui.painter_at(rect.expand(panel.len(6.0)));
        let s = panel.scale;
        let corner = CornerRadius::same((10.0 * s) as u8);
        painter.rect_filled(rect.translate(vec2(2.0, 3.0) * s), corner, Color32::from_black_alpha(120));
        painter.rect_filled(rect, corner, Color32::from_gray(26));
        let pad = rect.shrink(if pressed { 7.0 } else { 5.0 } * s);
        painter.rect_filled(pad, corner, Color32::from_gray(if pressed { 44 } else { 52 }));
        painter.rect_filled(Rect::from_min_size(pad.min, vec2(pad.width(), pad.height() * 0.4)).shrink(3.0 * s), corner, Color32::from_white_alpha(10));
        painter.rect_stroke(pad, corner, Stroke::new(1.0 * s, Color32::from_black_alpha(150)), StrokeKind::Inside);
        // Tempo lamp in the pad
        let ms = self.delay_ms(params).max(1.0);
        let phase = (self.started.elapsed().as_secs_f32() * 1000.0 / ms).fract();
        let beat: f32 = if phase < 0.12 { 1.0 } else { 0.0 };
        led(&painter, pad.center(), 6.0 * s, LAMP, beat.max(self.tap_flash));
        panel.label(&ui.painter_at(panel.rect), 76.0, 156.0, "TAP", 12.0, FACEPLATE.ink);
    }

    /// The filter link: turning it moves both filters together, like a band pass.
    fn link_knob(&mut self, ui: &mut Ui, panel: &Panel, setter: &ParamSetter, params: &BDelayParams) {
        let rect = panel.square(511.0, 246.0, 40.0);
        let response = ui.allocate_rect(rect, Sense::drag()).on_hover_text("Drag to move both filters together");
        let (hp, lp) = (&params.hp, &params.lp);
        let id = response.id.with("link");
        if response.drag_started() {
            setter.begin_set_parameter(hp);
            setter.begin_set_parameter(lp);
            let start = (hp.unmodulated_normalized_value(), lp.unmodulated_normalized_value(), 0.0f32);
            ui.data_mut(|d| d.insert_temp(id, start));
        }
        if response.dragged() {
            if let Some((h0, l0, mut acc)) = ui.data(|d| d.get_temp::<(f32, f32, f32)>(id)) {
                let fine = if ui.input(|i| i.modifiers.shift) { 0.15 } else { 1.0 };
                acc -= response.drag_delta().y * fine / 250.0;
                // Keep the spacing: stop when either filter reaches its end
                let lo = (-h0).max(-l0);
                let hi = (1.0 - h0).min(1.0 - l0);
                acc = acc.clamp(lo, hi);
                setter.set_parameter_normalized(hp, h0 + acc);
                setter.set_parameter_normalized(lp, l0 + acc);
                ui.data_mut(|d| d.insert_temp(id, (h0, l0, acc)));
            }
        }
        if response.drag_stopped() {
            setter.end_set_parameter(hp);
            setter.end_set_parameter(lp);
        }
        let painter = ui.painter_at(rect.expand(panel.len(4.0)));
        let mid = 0.5 * (hp.unmodulated_normalized_value() + lp.unmodulated_normalized_value());
        let angle = breakers_kit::controls::dial_angle(mid, std::f32::consts::PI * 5.0 / 3.0);
        breakers_kit::controls::paint_knob(&painter, &KnobLook::knurled(), rect.center(), rect.width() * 0.45, angle, mid);
        panel.label(&ui.painter_at(panel.rect), 511.0, 287.0, "LINK", 8.0, FACEPLATE.ink);
    }

    fn meter(&mut self, ui: &mut Ui, panel: &Panel) {
        let painter = ui.painter_at(panel.rect);
        let ink = FACEPLATE.ink;
        let well = panel.rect(688.0, 46.0, 62.0, 200.0);
        painter.rect_filled(well, CornerRadius::same((4.0 * panel.scale) as u8), Color32::from_gray(14));
        let green = Color32::from_rgb(90, 230, 90);
        let yellow = Color32::from_rgb(240, 210, 60);
        let red = Color32::from_rgb(255, 60, 40);
        let segments: Vec<(f32, Color32)> = (0..17).map(|i| {
            let db = -48.0 + i as f32 * 3.0;
            (db, if db >= -3.0 { red } else if db >= -12.0 { yellow } else { green })
        }).collect();
        let stereo = self.shared.stereo.load(Ordering::Relaxed);
        let columns = if stereo { 2 } else { 1 };
        for c in 0..columns {
            let x = if stereo { 694.0 + c as f32 * 14.0 } else { 701.0 };
            led_ladder(&painter, panel.rect(x, 52.0, 10.0, 188.0), self.meters[c].level, &segments, true);
        }
        for db in [0, -6, -12, -24, -48] {
            let index = (db as f32 + 48.0) / 3.0;
            let y = 52.0 + 188.0 * (1.0 - (index + 0.5) / 17.0);
            panel.text(&painter, 724.0, y, Align2::LEFT_CENTER, &db.to_string(), panel.font(8.0), Color32::from_gray(200));
        }
        // Peak lamp: lit for a moment after the output clips; click to clear
        let lamp = panel.pos(719.0, 34.0);
        let lamp_rect = Rect::from_center_size(lamp, vec2(16.0, 16.0) * panel.scale);
        if ui.allocate_rect(lamp_rect, Sense::click()).on_hover_text("Peak: lights when the output goes over 0 dBFS").clicked() {
            self.clip_timer = 0.0;
        }
        led(&painter, lamp, 5.0 * panel.scale, red, if self.clip_timer > 0.0 { 1.0 } else { 0.0 });
        panel.label(&painter, 719.0, 258.0, "OUTPUT", 8.0, ink);
    }
}
