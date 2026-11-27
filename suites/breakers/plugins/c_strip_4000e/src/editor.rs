//! The C-Strip 4000E front panel: a tall console channel strip with the filters and EQ down
//! the left and the dynamics, routing and gain section down the right, with color-coded knobs
//! per band as on a console.

use crate::params::{CStrip4000EParams, MeterSource};
use crate::Shared;
use breakers_kit::controls::{led, led_ladder, DialScale};
use breakers_kit::panel::keep_aspect;
use breakers_kit::{toolbar, Faceplate, Fader, Finish, HwKnob, KnobLook, LampButton, Panel, Toggle};
use craft_gui::history::History as UndoHistory;
use craft_gui::presets::PresetBrowser;
use craft_gui::theme;
use egui::{pos2, vec2, Align2, Color32, Painter, Rect, Ui};
use nice_plug::context::gui::GuiContext;
use nice_plug::prelude::*;
use nice_plug_egui::resizable_window::ResizableWindow;
use nice_plug_egui::{create_egui_editor, EguiEditor, EguiEditorState, EguiNiceSettings, NiceEguiApp};
use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::time::{Duration, Instant};

/// A tall strip like the console channel (a little wider than the hardware, so the toolbar
/// fits at the size it opens at).
const DESIGN: egui::Vec2 = vec2(680.0, 900.0);
/// The smallest scale the window shrinks to (the toolbar needs about 500 pixels across).
const MIN_SCALE: f32 = 0.74;
/// Every knob's footprint (its scale and labels included): one size throughout, as on the
/// console.
const KNOB: f32 = 104.0;
const TOOLBAR: f32 = 30.0;

const FACEPLATE: Faceplate = Faceplate { base: Color32::from_rgb(58, 60, 64), ink: Color32::from_rgb(232, 232, 228), accent: Color32::from_rgb(232, 232, 228), finish: Finish::Satin, corner: 6.0 };
const SECTION_BG: Color32 = Color32::from_rgb(48, 50, 54);
const WHITE: Color32 = Color32::from_rgb(232, 232, 226);
const RED: Color32 = Color32::from_rgb(200, 48, 44);
const GREEN: Color32 = Color32::from_rgb(52, 140, 82);
const BLUE: Color32 = Color32::from_rgb(52, 96, 176);
const BLACK: Color32 = Color32::from_rgb(30, 30, 32);
const LAMP: Color32 = Color32::from_rgb(244, 206, 96);

pub fn default_state() -> Arc<EguiEditorState> {
    craft_gui::window::editor_state(DESIGN, TOOLBAR)
}

pub fn create(params: Arc<CStrip4000EParams>, shared: Arc<Shared>, state: Arc<EguiEditorState>) -> Option<EguiEditor<CStrip4000EEditor>> {
    let mut hint = ResizeHint::default();
    hint.can_resize = true;
    hint.can_resize_horizontally = true;
    hint.can_resize_vertically = true;
    let repaint = shared.repaint.clone();
    let undo = UndoHistory::new(params.as_ref());
    create_egui_editor(
        state,
        repaint,
        EguiNiceSettings::new().with_tile("C-Strip 4000E").with_resize_hint(hint),
        CStrip4000EEditor {
            params,
            shared,
            gui: None,
            undo,
            presets: PresetBrowser::new(crate::factory::PLUGIN, env!("CARGO_PKG_VERSION"), crate::factory::FACTORY, crate::factory::NOT_IN_PRESETS),
            levels: [-150.0; 2],
            gr: [0.0; 2],
            peak_hold: [-150.0; 2],
            last_frame: Instant::now(),
        },
    )
}

pub struct CStrip4000EEditor {
    params: Arc<CStrip4000EParams>,
    shared: Arc<Shared>,
    gui: Option<GuiContext>,
    undo: UndoHistory,
    presets: PresetBrowser,
    /// Input and output levels (dBFS) with fall-back.
    levels: [f32; 2],
    /// Compressor and expander reduction (dB).
    gr: [f32; 2],
    /// Peak readouts (input, output).
    peak_hold: [f32; 2],
    last_frame: Instant,
}

fn colored(cap: Color32) -> KnobLook {
    // The indicator line is on the dark skirt, so it stays light whatever the cap's color
    KnobLook::skirted().colors(Color32::from_gray(20), cap, Color32::WHITE)
}

impl NiceEguiApp for CStrip4000EEditor {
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
        let fresh = [to_db(s.input_peak.swap(0.0, Ordering::Relaxed)), to_db(s.output_peak.swap(0.0, Ordering::Relaxed))];
        for c in 0..2 {
            self.levels[c] = fresh[c].max(self.levels[c] - 30.0 * dt);
            self.peak_hold[c] = self.peak_hold[c].max(fresh[c]);
        }
        let gr = [s.comp_gr.swap(0.0, Ordering::Relaxed), s.exp_gr.swap(0.0, Ordering::Relaxed)];
        for c in 0..2 {
            self.gr[c] = gr[c].max(self.gr[c] - 40.0 * dt);
        }
        let active = self.levels.iter().any(|l| *l > -100.0) || self.gr.iter().any(|g| *g > 0.05);

        let params = self.params.clone();
        ResizableWindow::new("c_strip_4000e").min_size(DESIGN * MIN_SCALE + vec2(0.0, TOOLBAR)).show(ui, |ui| {
            let setter = gui.param_setter();
            let full = ui.max_rect();
            let bar = Rect::from_min_max(full.min, pos2(full.max.x, full.min.y + TOOLBAR));
            let area = Rect::from_min_max(pos2(full.min.x, bar.max.y), full.max);
            toolbar::show(ui, bar, &mut self.undo, &mut self.presets, &gui, params.as_ref());
            let panel = Panel::fit(area, DESIGN);
            ui.painter().rect_filled(area, 0.0, Color32::from_gray(12));
            self.panel(ui, &panel, &setter, &params);
            toolbar::track_undo(ui, &mut self.undo);
        });
        keep_aspect(ui, DESIGN, TOOLBAR);
        if active || self.undo.is_pending() {
            ui.ctx().request_repaint_after(Duration::from_millis(16));
        }
    }
}

impl CStrip4000EEditor {
    fn box_(&self, painter: &Painter, panel: &Panel, x: f32, y: f32, w: f32, h: f32, title: &str) {
        painter.rect_filled(panel.rect(x, y, w, h), (6.0 * panel.scale) as u8, SECTION_BG);
        panel.text(painter, x + 10.0, y + 12.0, Align2::LEFT_CENTER, title, panel.font(10.0), FACEPLATE.ink);
    }

    /// A knob of the strip's one size. `under` puts the caption below the knob (dynamics);
    /// otherwise it sits in the gap at the foot of the scale, as on the console's EQ.
    #[allow(clippy::too_many_arguments)]
    fn knob(&self, ui: &mut Ui, panel: &Panel, painter: &Painter, setter: &ParamSetter, param: &FloatParam, at: (f32, f32), cap: Color32, label: &str, ends: &[&str], under: bool) {
        let ink = FACEPLATE.ink;
        HwKnob::new(param, setter).look(colored(cap)).scale(DialScale::ticks(11, ink).labels(ends)).show(ui, panel.square(at.0, at.1, KNOB));
        if !label.is_empty() {
            let y = if under { at.1 + KNOB * 0.5 + 4.0 } else { at.1 + KNOB * 0.42 };
            panel.label(painter, at.0, y, label, 8.0, ink);
        }
    }

    /// A band's name, between its knobs.
    fn band(&self, painter: &Painter, panel: &Panel, y: f32, name: &str) {
        panel.text(painter, 167.0, y, Align2::CENTER_CENTER, name, panel.font(13.0), FACEPLATE.ink);
    }

    /// The console strip, laid out as on the hardware: the filters and EQ bands down the left
    /// (HF at the top, LF at the foot), the dynamics down the right, then routing, analogue,
    /// input and the gain section at the bottom right.
    fn panel(&mut self, ui: &mut Ui, panel: &Panel, setter: &ParamSetter, p: &CStrip4000EParams) {
        let painter = ui.painter_at(panel.rect);
        let ink = FACEPLATE.ink;
        FACEPLATE.paint(&painter, panel);
        panel.screws(&painter, 10.0, 4.0);
        panel.series_badge(&painter, 340.0, 14.0, &crate::SERIES, 8.0, ink);
        let gains: &[&str] = &["-15", "0", "+15"];
        // Knob columns: EQ gain / frequency, dynamics left / right
        let (gl, fr) = (72.0, 262.0);
        let (dl, dr) = (420.0, 594.0);

        // ---- Left: filters and EQ, top to bottom ----
        self.box_(&painter, panel, 8.0, 26.0, 330.0, 142.0, "FILTERS");
        self.knob(ui, panel, &painter, setter, &p.lpf, (fr, 78.0), WHITE, "kHz", &["OUT", "22"], false);
        self.knob(ui, panel, &painter, setter, &p.hpf, (gl, 110.0), WHITE, "Hz", &["OUT", "350"], false);
        LampButton::new(&p.split, setter).lamp(LAMP).text("SPLIT").show(ui, panel.rect(140.0, 138.0, 58.0, 20.0));

        // HF: gain, Bell, frequency
        self.box_(&painter, panel, 8.0, 172.0, 330.0, 134.0, "");
        self.knob(ui, panel, &painter, setter, &p.hf_gain, (gl, 226.0), RED, "dB", gains, false);
        LampButton::new(&p.hf_bell, setter).lamp(LAMP).text("BELL").show(ui, panel.rect(140.0, 180.0, 58.0, 20.0));
        self.knob(ui, panel, &painter, setter, &p.hf_freq, (fr, 250.0), RED, "kHz", &["1.5", "16"], false);
        self.band(&painter, panel, 240.0, "HF");

        // HMF: gain, frequency, Q
        self.box_(&painter, panel, 8.0, 310.0, 330.0, 202.0, "");
        self.knob(ui, panel, &painter, setter, &p.hmf_gain, (gl, 362.0), GREEN, "dB", gains, false);
        self.knob(ui, panel, &painter, setter, &p.hmf_freq, (fr, 392.0), GREEN, "kHz", &[".6", "7"], false);
        self.knob(ui, panel, &painter, setter, &p.hmf_q, (gl, 458.0), GREEN, "Q", &["0.1", "3.5"], false);
        self.band(&painter, panel, 400.0, "HMF");

        // LMF: gain, EQ To, frequency, Q
        self.box_(&painter, panel, 8.0, 516.0, 330.0, 202.0, "");
        self.knob(ui, panel, &painter, setter, &p.lmf_gain, (gl, 568.0), BLUE, "dB", gains, false);
        panel.label(&painter, fr, 528.0, "EQ TO", 9.0, ink);
        LampButton::new(&p.eq_bypass, setter).lamp(LAMP).text("BYPASS").show(ui, panel.rect(fr - 54.0, 538.0, 52.0, 28.0));
        LampButton::new(&p.eq_dyn_sc, setter).lamp(LAMP).text("DYN S-C").show(ui, panel.rect(fr + 2.0, 538.0, 52.0, 28.0));
        self.knob(ui, panel, &painter, setter, &p.lmf_freq, (fr, 616.0), BLUE, "kHz", &[".2", "2.5"], false);
        self.knob(ui, panel, &painter, setter, &p.lmf_q, (gl, 664.0), BLUE, "Q", &["0.1", "3.5"], false);
        self.band(&painter, panel, 616.0, "LMF");

        // LF: frequency, gain, Bell, and the name plate at the foot
        self.box_(&painter, panel, 8.0, 722.0, 330.0, 172.0, "");
        self.knob(ui, panel, &painter, setter, &p.lf_freq, (fr, 774.0), BLACK, "Hz", &["30", "450"], false);
        self.knob(ui, panel, &painter, setter, &p.lf_gain, (gl, 800.0), BLACK, "dB", gains, false);
        LampButton::new(&p.lf_bell, setter).lamp(LAMP).text("BELL").show(ui, panel.rect(fr - 29.0, 834.0, 58.0, 20.0));
        self.band(&painter, panel, 790.0, "LF");
        panel.text(&painter, 20.0, 878.0, Align2::LEFT_CENTER, "C-STRIP 4000E", panel.font(15.0), ink);

        // ---- Right: dynamics ----
        self.box_(&painter, panel, 342.0, 26.0, 330.0, 248.0, "COMPRESS");
        self.knob(ui, panel, &painter, setter, &p.ratio, (dl, 92.0), WHITE, "RATIO", &["1", "INF"], true);
        self.knob(ui, panel, &painter, setter, &p.comp_threshold, (dr, 124.0), WHITE, "THRESHOLD", &["+10", "-20"], true);
        self.knob(ui, panel, &painter, setter, &p.comp_release, (dl, 206.0), WHITE, "RELEASE", &[".1", "4"], true);
        LampButton::new(&p.comp_fast, setter).lamp(LAMP).text("F.ATK").show(ui, panel.rect(dr - 29.0, 206.0, 58.0, 22.0));

        self.box_(&painter, panel, 342.0, 278.0, 330.0, 284.0, "EXPAND / GATE");
        self.knob(ui, panel, &painter, setter, &p.exp_threshold, (dr, 332.0), GREEN, "THRESHOLD", &["-30", "+10"], true);
        LampButton::new(&p.gate, setter).lamp(LAMP).text("GATE").show(ui, panel.rect(dr - 29.0, 398.0, 58.0, 22.0));
        self.knob(ui, panel, &painter, setter, &p.exp_range, (dl, 352.0), GREEN, "RANGE", &["0", "40"], true);
        self.knob(ui, panel, &painter, setter, &p.exp_release, (dl, 458.0), GREEN, "RELEASE", &[".1", "4"], true);
        LampButton::new(&p.exp_fast, setter).lamp(LAMP).text("F.ATK").show(ui, panel.rect(dl - 29.0, 528.0, 58.0, 22.0));

        // Gain reduction lamps: expander (green) and compressor (yellow to red)
        for (i, db) in [20.0f32, 14.0, 10.0, 6.0, 3.0].iter().enumerate() {
            let y = 440.0 + i as f32 * 22.0;
            panel.text(&painter, dr, y, Align2::CENTER_CENTER, &format!("{}", *db as i32), panel.font(8.0), ink);
            led(&painter, panel.pos(dr - 30.0, y), panel.len(6.0), Color32::from_rgb(80, 220, 90), if self.gr[1] >= *db { 1.0 } else { 0.0 });
            let c = if *db >= 14.0 { Color32::from_rgb(255, 70, 50) } else { Color32::from_rgb(250, 190, 60) };
            led(&painter, panel.pos(dr + 30.0, y), panel.len(6.0), c, if self.gr[0] >= *db { 1.0 } else { 0.0 });
        }
        panel.label(&painter, dr - 30.0, 548.0, "EXP", 7.0, ink);
        panel.label(&painter, dr + 30.0, 548.0, "COMP", 7.0, ink);

        // ---- Bottom right: Dyn To, analogue, phase and input; the gain section ----
        self.box_(&painter, panel, 342.0, 566.0, 162.0, 328.0, "");
        panel.label(&painter, 423.0, 580.0, "DYN TO", 9.0, ink);
        LampButton::new(&p.dyn_bypass, setter).lamp(LAMP).text("BYPASS").show(ui, panel.rect(369.0, 592.0, 52.0, 28.0));
        LampButton::new(&p.dyn_ch_out, setter).lamp(LAMP).text("CH OUT").show(ui, panel.rect(425.0, 592.0, 52.0, 28.0));
        panel.label(&painter, 423.0, 642.0, "ANALOGUE", 8.0, ink);
        Toggle::new(&p.analog, setter).horizontal().inverted().show(ui, panel.square(423.0, 668.0, 40.0));
        panel.label(&painter, 398.0, 694.0, "ON", 7.0, ink);
        panel.label(&painter, 448.0, 694.0, "OFF", 7.0, ink);
        LampButton::new(&p.phase, setter).lamp(Color32::from_rgb(230, 70, 60)).text("Ø").show(ui, panel.rect(352.0, 754.0, 30.0, 30.0));
        self.knob(ui, panel, &painter, setter, &p.input, (448.0, 774.0), Color32::from_gray(200), "IN", &["-18", "+18"], false);
        panel.text(&painter, 423.0, 874.0, Align2::CENTER_CENTER, "BREAKERS AUDIO", panel.font(9.0), ink);

        self.box_(&painter, panel, 508.0, 566.0, 164.0, 328.0, "GAIN");
        LampButton::new(&p.meter, setter).lamp(LAMP).text("INPUT").selects(MeterSource::Input as usize).show(ui, panel.rect(514.0, 590.0, 74.0, 22.0));
        LampButton::new(&p.meter, setter).lamp(LAMP).text("OUTPUT").selects(MeterSource::Output as usize).show(ui, panel.rect(592.0, 590.0, 74.0, 22.0));
        let which = p.meter.value() as usize;
        let segments: Vec<(f32, Color32)> = (0..11)
            .map(|i| {
                let db = -50.0 + i as f32 * 5.0;
                (db, if db >= 0.0 { Color32::from_rgb(255, 60, 40) } else if db >= -10.0 { Color32::from_rgb(240, 200, 60) } else { Color32::from_rgb(80, 220, 90) })
            })
            .collect();
        led_ladder(&painter, panel.rect(528.0, 624.0, 20.0, 232.0), self.levels[which], &segments, true);
        panel.label(&painter, 620.0, 622.0, "OUT", 7.0, ink);
        Fader::new(&p.output, setter).ticks(9, Color32::from_gray(150)).show(ui, panel.rect(596.0, 632.0, 48.0, 224.0));
        let peak = self.peak_hold[which];
        let readout = panel.rect(514.0, 866.0, 152.0, 20.0);
        painter.rect_filled(readout, 2.0, Color32::from_gray(16));
        painter.text(readout.center(), Align2::CENTER_CENTER, if peak < -99.0 { "-inf".to_owned() } else { format!("{peak:.1}") }, panel.font(9.0), ink);
        if ui.allocate_rect(readout, egui::Sense::click()).on_hover_text("Peak level; click to reset").clicked() {
            self.peak_hold = [-150.0; 2];
        }
    }
}
