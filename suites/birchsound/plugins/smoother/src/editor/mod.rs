//! The Smoother editor: main controls on the left, a side panel that folds away, the reduction
//! graph with the depth curve, a footer for monitoring and quality, and the toolbar. Everything
//! scales with the window.

mod graph;

use crate::global::{on, GLOBAL};
use crate::params::{Mode, QualityParam, SmootherParams, StereoMode, View};
use crate::Shared;
use birchsound_kit::theme;
use birchsound_kit::widgets::{self, Knob};
use craft_gui::history::History;
use craft_gui::presets::{PresetBrowser, PresetColors};
use egui::{pos2, vec2, Align, Align2, FontId, Layout, Pos2, Rect, Sense, Shape, Stroke, Ui, UiBuilder, Vec2};
use nice_plug::context::gui::GuiContext;
use nice_plug::prelude::*;
use nice_plug_egui::resizable_window::ResizableWindow;
use nice_plug_egui::{create_egui_editor, EguiEditor, EguiEditorState, EguiNiceSettings, NiceEguiApp};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

const DESIGN: Vec2 = vec2(1040.0, 640.0);
pub const MIN_SIZE: Vec2 = vec2(780.0, 480.0);
const TOP: f32 = 46.0;
const FOOTER: f32 = 48.0;
const MAIN: f32 = 196.0;
const SIDE: f32 = 126.0;
const SIDE_FOLDED: f32 = 20.0;

mod tips {
    pub const MODES: [&str; 2] = [
        "Soft: looks for peaks relative to their surroundings, so it works the same at any level. Clean and stable",
        "Hard: only acts on peaks above a threshold that Depth sets. Firmer, and depends on the input level",
    ];
    pub const DEPTH: &str = "How strongly resonances are reduced. The graph shows the actual reduction";
    pub const DETAIL: &str = "Low: broad cuts for build-ups. High: narrow, deep cuts for single resonances";
    pub const ATTACK: &str = "How quickly cuts appear. Higher lets more transients through. Faster at high frequencies";
    pub const RELEASE: &str = "How quickly cuts disappear once the resonance has gone";
    pub const STEREO: [&str; 2] = ["Process left and right", "Process mid and side"];
    pub const LINK: &str = "100 %: both channels get the same cuts, from their sum. 0 %: each channel is on its own";
    pub const FOCUS: &str = "Moves the processing toward one channel: drag down for left or mid, up for right or side";
    pub const DETAIL_TILT: [&str; 2] = ["Changes Detail below about 500 Hz", "Changes Detail above about 2 kHz"];
    pub const ATTACK_TILT: [&str; 2] = ["Changes Attack below about 500 Hz", "Changes Attack above about 2 kHz"];
    pub const RELEASE_TILT: [&str; 2] = ["Changes Release below about 500 Hz", "Changes Release above about 2 kHz"];
    pub const MAX_CUT: &str = "The deepest cut allowed anywhere. Each node can set its own limit as well";
    pub const WET_TRIM: &str = "Level of the processed signal, before Mix";
    pub const HARMONICS: &str = "Follows the note and spares its harmonics unless one sticks out from its neighbors. For single voices and instruments";
    pub const TRANSIENTS: &str = "Eases the cuts off for a moment on every hit, so it keeps its punch";
    pub const BYPASS: &str = "Hear the unprocessed sound, lined up in time and without clicks";
    pub const DELTA: &str = "Hear only what is being removed";
    pub const LEARN: &str = "Play a typical passage, then click again: the average cuts become a fixed curve and Freeze turns on";
    pub const FREEZE: &str = "Hold the learned curve instead of reacting. Depth, Max Cut and Mix still work";
    pub const FREEZE_EMPTY: &str = "Use Learn first";
    pub const AUTO_GAIN: &str = "Makes up the loudness lost to the cuts, before Wet Trim and Mix";
    pub const MIX: &str = "Processed against unprocessed sound";
    pub const OUT: &str = "Final level, after Mix";
    pub const QUALITY: &str = "How often the filters are updated: Normal, High (twice) or Ultra (four times). Uses more CPU";
    pub const LINEAR: &str = "Cuts without phase shift, for parallel use and unlinked mid/side. Adds latency";
    pub const LOW_LATENCY: &str = "No added latency at any sample rate, for recording and live use. Cuts react a little later; Quality is Normal, minimum phase";
    pub const LOCK: &str = "Keep this setting when loading presets";
    pub const SC: &str = "React to the side chain input instead of the track itself";
    pub const SC_LISTEN: &str = "Hear the side chain input";
    pub const FOLD: &str = "Show or hide the side panel";
}

/// Tooltip text, unless tooltips are turned off.
fn tip(text: &'static str) -> Option<&'static str> {
    on(&GLOBAL.tooltips).then_some(text)
}

pub fn default_state() -> Arc<EguiEditorState> {
    craft_gui::window::editor_state(DESIGN, 0.0)
}

pub fn create(params: Arc<SmootherParams>, shared: Arc<Shared>, state: Arc<EguiEditorState>) -> Option<EguiEditor<SmootherEditor>> {
    let mut hint = ResizeHint::default();
    hint.can_resize = true;
    hint.can_resize_horizontally = true;
    hint.can_resize_vertically = true;
    let mut graphics = nice_plug_egui::GraphicsConfig::default();
    graphics.gl_config.samples = Some(4);
    let repaint = shared.repaint.clone();
    let undo = History::excluding(params.as_ref(), crate::factory::NOT_IN_PRESETS);
    create_egui_editor(
        state,
        repaint,
        EguiNiceSettings::new().with_tile("Smoother").with_resize_hint(hint).with_graphics_config(graphics),
        SmootherEditor {
            graph: graph::Graph::new(&shared),
            params,
            shared,
            gui: None,
            undo,
            presets: PresetBrowser::new(crate::factory::PLUGIN, env!("CARGO_PKG_VERSION"), crate::factory::FACTORY, crate::factory::NOT_IN_PRESETS),
            learn_started: None,
            freeze_when_ready: None,
            last_frame: Instant::now(),
        },
    )
}

pub struct SmootherEditor {
    params: Arc<SmootherParams>,
    shared: Arc<Shared>,
    gui: Option<GuiContext>,
    undo: History,
    presets: PresetBrowser,
    graph: graph::Graph,
    learn_started: Option<Instant>,
    /// Learning just ended: turn Freeze on once the audio thread has stored the curve.
    freeze_when_ready: Option<Instant>,
    last_frame: Instant,
}

impl NiceEguiApp for SmootherEditor {
    fn build(&mut self, egui_ctx: egui::Context, nice_gui_ctx: GuiContext, _frame: &mut nice_plug_egui::Frame) -> Result<(), nice_plug_egui::baseview::HandlerError> {
        theme::apply(&egui_ctx);
        self.presets.set_colors(PresetColors { text: theme::TEXT, dim: theme::MUTED, accent: theme::LEAF_TEXT });
        self.gui = Some(nice_gui_ctx);
        Ok(())
    }

    fn editor_closed(&mut self) {
        self.shared.listen.store(-1, Ordering::Relaxed);
        self.shared.learn.store(false, Ordering::Relaxed);
        self.learn_started = None;
        self.graph.closed();
    }

    fn ui(&mut self, ui: &mut Ui, _frame: &mut nice_plug_egui::Frame) {
        let Some(gui) = self.gui.clone() else { return };
        let now = Instant::now();
        let dt = now.duration_since(self.last_frame).as_secs_f32().min(0.1);
        self.last_frame = now;
        let params = self.params.clone();
        let mut view = params.view.read().map(|v| *v).unwrap_or_default();
        let before = view;

        ResizableWindow::new("smoother").min_size(MIN_SIZE).show(ui, |ui| {
            let full = ui.max_rect();
            ui.painter().rect_filled(full, 0.0, theme::BG);
            let s = (full.width() / DESIGN.x).min(full.height() / DESIGN.y);
            let top = Rect::from_min_max(full.min, pos2(full.right(), full.top() + TOP * s));
            let footer = Rect::from_min_max(pos2(full.left(), full.bottom() - FOOTER * s), full.max);
            let side_w = if view.side_panel { SIDE } else { SIDE_FOLDED } * s;
            let main = Rect::from_min_max(top.left_bottom(), pos2(full.left() + MAIN * s, footer.top()));
            let side = Rect::from_min_max(main.right_top(), pos2(main.right() + side_w, footer.top()));
            let plot = Rect::from_min_max(side.right_top() + vec2(6.0 * s, 0.0), pos2(full.right() - 10.0 * s, footer.top()));

            let overlay = self.top_bar(ui, top, &gui, &view, s);
            self.main_controls(ui, main, &gui, s);
            let tilt = self.side_panel(ui, side, &gui, &mut view, s);
            self.graph.show(ui, plot, &gui, &params, &self.shared, &mut view, tilt, overlay, dt, s);
            self.footer(ui, footer, &gui, &mut view, s);

            let (interacted, busy) = ui.input(|i| {
                (
                    i.pointer.any_released() || i.smooth_scroll_delta != Vec2::ZERO || i.events.iter().any(|e| matches!(e, egui::Event::Key { .. })),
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

        if view != before {
            if let Ok(mut v) = params.view.write() {
                *v = view;
            }
        }
        if let Some(t) = self.freeze_when_ready {
            if params.frozen.0.ready.load(Ordering::Acquire) {
                widgets::set(&gui.param_setter(), &params.freeze, true);
                self.freeze_when_ready = None;
            } else if t.elapsed() > Duration::from_secs(1) {
                self.freeze_when_ready = None;
            }
        }
        if self.graph.animating() || self.undo.is_pending() || self.learn_started.is_some() || self.freeze_when_ready.is_some() {
            ui.ctx().request_repaint_after(Duration::from_millis(16));
        }
    }
}

fn spaced(r: Rect, x: f32, w: f32, h: f32) -> Rect {
    Rect::from_center_size(pos2(r.left() + x + w * 0.5, r.center().y), vec2(w, h))
}

impl SmootherEditor {
    /// Returns the area the preset browser covers, if it is open.
    fn top_bar(&mut self, ui: &mut Ui, rect: Rect, gui: &GuiContext, view: &View, s: f32) -> Option<Rect> {
        let setter = gui.param_setter();
        let p = self.params.clone();
        let icon = Rect::from_center_size(pos2(rect.left() + 28.0 * s, rect.center().y), vec2(30.0, 30.0) * s);
        birchsound_kit::mark::draw_mark(ui.ctx(), ui.painter(), icon);
        birchsound_kit::mark::draw_wordmark(ui.ctx(), ui.painter(), pos2(icon.right() + 9.0 * s, rect.center().y), 17.0 * s, theme::TEXT);

        let h = 24.0 * s;
        let mut x = (MAIN + 4.0) * s;
        let mut place = |w: f32| {
            let r = spaced(rect, x, w * s, h);
            x += (w + 5.0) * s;
            r
        };
        let history = [("undo", "Undo", self.undo.can_undo()), ("redo", "Redo", self.undo.can_redo())];
        for (id, text, enabled) in history {
            if widgets::button(ui, place(46.0), id, text, false, enabled, theme::FOREST, s).clicked() {
                if id == "undo" {
                    self.undo.undo(gui);
                } else {
                    self.undo.redo(gui);
                }
                self.graph.refresh();
            }
        }
        if let Some(_i) = widgets::segmented(ui, place(58.0), "ab", &["A", "B"], None, self.undo.active_ab, s) {
            self.undo.toggle_ab(gui);
            self.graph.refresh();
        }
        let copy = widgets::button(ui, place(46.0), "copy", "Copy", false, true, theme::FOREST, s);
        if widgets::with_tip(copy, tip("Copy these settings to the other one of A and B")).clicked() {
            self.undo.copy_to_other();
        }

        // Presets
        let area = Rect::from_min_max(pos2(place(0.0).left() + 8.0 * s, rect.center().y - 13.0), pos2(rect.right() - 236.0 * s, rect.center().y + 13.0));
        self.presets.set_locked(match (view.lock_quality, view.lock_latency) {
            (false, false) => None,
            (true, false) => Some(&["quality", "linear_phase"]),
            (false, true) => Some(&["low_latency"]),
            (true, true) => Some(&["quality", "linear_phase", "low_latency"]),
        });
        let mut presets = ui.new_child(UiBuilder::new().max_rect(area).layout(Layout::left_to_right(Align::Center)));
        let response = self.presets.ui(&mut presets, gui, p.as_ref());
        if response.loaded {
            self.graph.refresh();
            self.undo.touch();
        }

        // Side chain and settings, from the right
        let from_right = |x: f32, w: f32| Rect::from_center_size(pos2(rect.right() - (x + w * 0.5) * s, rect.center().y), vec2(w * s, h));
        let settings = widgets::button(ui, from_right(12.0, 66.0), "settings", "Settings", false, true, theme::FOREST, s);
        settings_menu(&settings);
        let connected = self.shared.sidechain_connected.load(Ordering::Relaxed);
        let active = p.sidechain.value();
        widgets::toggle(ui, from_right(86.0, 52.0), &setter, &p.sidechain_listen, "Listen", active, theme::BARK, tip(tips::SC_LISTEN), s);
        widgets::toggle(ui, from_right(142.0, 74.0), &setter, &p.sidechain, "Side Chain", true, theme::LEAF_TEXT, tip(tips::SC), s);
        if active && !connected {
            let at = pos2(from_right(142.0, 74.0).center().x, rect.bottom() - 4.0 * s);
            widgets::label(ui, at, Align2::CENTER_CENTER, "not connected", 9.5 * s, theme::WARN);
        }
        response.overlay
    }

    fn main_controls(&mut self, ui: &mut Ui, rect: Rect, gui: &GuiContext, s: f32) {
        let setter = gui.param_setter();
        let p = self.params.clone();
        let c = rect.center().x;
        ui.painter().text(pos2(c, rect.top() + 20.0 * s), Align2::CENTER_CENTER, "Smoother", FontId::proportional(29.0 * s), theme::TEXT);
        let row = |y: f32, w: f32, h: f32| Rect::from_min_size(pos2(c - w * 0.5 * s, rect.top() + y * s), vec2(w, h) * s);
        let tips = on(&GLOBAL.tooltips).then_some(&tips::MODES[..]);
        if let Some(i) = widgets::segmented(ui, row(48.0, 132.0, 28.0), "mode", &["Soft", "Hard"], tips, p.mode.value().to_index(), s) {
            widgets::set(&setter, &p.mode, Mode::from_index(i));
        }
        let live = !p.freeze.value() || !p.frozen.0.ready.load(Ordering::Relaxed);
        Knob::new(&p.depth, &setter, "Depth").hero().scale(s).tip(tip(tips::DEPTH)).show_at(ui, row(88.0, 176.0, 208.0));
        Knob::new(&p.detail, &setter, "Detail").scale(s).enabled(live).tip(tip(tips::DETAIL)).show_at(ui, row(306.0, 100.0, 112.0));
        let half = |x: f32| Rect::from_min_size(pos2(c + x * s, rect.top() + 426.0 * s), vec2(82.0, 104.0) * s);
        Knob::new(&p.attack, &setter, "Attack").scale(s).enabled(live).tip(tip(tips::ATTACK)).show_at(ui, half(-86.0));
        Knob::new(&p.release, &setter, "Release").scale(s).enabled(live).tip(tip(tips::RELEASE)).show_at(ui, half(4.0));
    }

    /// Returns which tilt control is hovered: 0 for the lows, 1 for the highs.
    fn side_panel(&mut self, ui: &mut Ui, rect: Rect, gui: &GuiContext, view: &mut View, s: f32) -> Option<usize> {
        let setter = gui.param_setter();
        let p = self.params.clone();
        ui.painter().rect_filled(rect, 8.0 * s, theme::BG_LOW);
        // The fold handle runs along the right edge
        let handle = Rect::from_min_max(pos2(rect.right() - 12.0 * s, rect.top()), rect.max);
        let fold = widgets::with_tip(ui.interact(handle, ui.scope_id().with("fold"), Sense::click()), tip(tips::FOLD));
        let ink = if fold.hovered() { theme::LEAF_TEXT } else { theme::FAINT };
        let d = if view.side_panel { -3.0 } else { 3.0 } * s;
        let c = handle.center();
        ui.painter().add(Shape::line(vec![c + vec2(-d, -6.0 * s), c + vec2(d, 0.0), c + vec2(-d, 6.0 * s)], Stroke::new(2.0 * s, ink)));
        if fold.clicked() {
            view.side_panel = !view.side_panel;
        }
        if !view.side_panel {
            // Lights for the sections that aren't at their defaults
            let changed = |list: &[&FloatParam]| list.iter().any(|p| (p.value() - p.default_plain_value()).abs() > 1e-3);
            let lit = [
                p.stereo_mode.value() != StereoMode::LeftRight || changed(&[&p.link, &p.focus]),
                changed(&[&p.detail_low, &p.detail_high, &p.attack_low, &p.attack_high, &p.release_low, &p.release_high]),
                changed(&[&p.max_cut, &p.wet_trim]),
                changed(&[&p.protect_harmonics, &p.protect_transients]),
            ];
            for (k, lit) in lit.iter().enumerate() {
                let at = pos2(rect.left() + 6.0 * s, rect.top() + (20.0 + k as f32 * 16.0) * s);
                ui.painter().circle_filled(at, 3.0 * s, if *lit { theme::LEAF } else { theme::TRACK });
            }
            return None;
        }

        let x0 = rect.left() + 8.0 * s;
        let w = rect.width() - 22.0 * s;
        let row = |y: f32, h: f32| Rect::from_min_size(pos2(x0, rect.top() + y * s), vec2(w, h * s));
        let stereo = self.shared.stereo.load(Ordering::Relaxed);
        let live = !p.freeze.value() || !p.frozen.0.ready.load(Ordering::Relaxed);
        let caption = |ui: &Ui, y: f32, text: &str| widgets::label(ui, row(y, 14.0).center(), Align2::CENTER_CENTER, text, 11.5 * s, theme::MUTED);

        widgets::heading(ui, row(8.0, 16.0), "Stereo", s);
        let tips_on = on(&GLOBAL.tooltips).then_some(&tips::STEREO[..]);
        if let Some(i) = widgets::segmented(ui, row(29.0, 24.0), "stereo", &["L/R", "M/S"], tips_on, p.stereo_mode.value().to_index(), s) {
            widgets::set(&setter, &p.stereo_mode, StereoMode::from_index(i));
        }
        caption(ui, 57.0, "Link");
        widgets::field(ui, row(72.0, 22.0), &setter, &p.link, stereo && live, false, tip(tips::LINK), s);
        caption(ui, 98.0, "Focus");
        widgets::field(ui, row(113.0, 22.0), &setter, &p.focus, stereo && live, true, tip(tips::FOCUS), s);

        widgets::heading(ui, row(149.0, 16.0), "Tilt", s);
        let mut hovered = None;
        let tilts = [
            ("Detail", &p.detail_low, &p.detail_high, &tips::DETAIL_TILT),
            ("Attack", &p.attack_low, &p.attack_high, &tips::ATTACK_TILT),
            ("Release", &p.release_low, &p.release_high, &tips::RELEASE_TILT),
        ];
        for (k, (name, low, high, text)) in tilts.into_iter().enumerate() {
            let y = 168.0 + k as f32 * 41.0;
            caption(ui, y, name);
            let r = row(y + 15.0, 22.0);
            for (side, param) in [low, high].into_iter().enumerate() {
                let half = Rect::from_min_size(pos2(r.left() + side as f32 * (r.width() * 0.5 + 1.5 * s), r.top()), vec2(r.width() * 0.5 - 1.5 * s, r.height()));
                let resp = widgets::field(ui, half, &setter, param, live, true, tip(text[side]), s);
                if resp.hovered() || resp.dragged() {
                    hovered = Some(side);
                }
            }
        }

        widgets::heading(ui, row(303.0, 16.0), "Scale", s);
        caption(ui, 322.0, "Max Cut");
        widgets::field(ui, row(337.0, 22.0), &setter, &p.max_cut, true, false, tip(tips::MAX_CUT), s);
        caption(ui, 363.0, "Wet Trim");
        widgets::field(ui, row(378.0, 22.0), &setter, &p.wet_trim, true, true, tip(tips::WET_TRIM), s);

        widgets::heading(ui, row(414.0, 16.0), "Protect", s);
        let pitch = self.shared.pitch.load(Ordering::Relaxed);
        let following = p.protect_harmonics.value() > 0.0 && pitch > 0.0;
        let name = if following { format!("Harmonics: {}", craft_dsp::units::format_note(pitch as f64)) } else { "Harmonics".into() };
        caption(ui, 433.0, &name);
        widgets::field(ui, row(448.0, 22.0), &setter, &p.protect_harmonics, live, false, tip(tips::HARMONICS), s);
        caption(ui, 474.0, "Transients");
        widgets::field(ui, row(489.0, 22.0), &setter, &p.protect_transients, live, false, tip(tips::TRANSIENTS), s);
        hovered
    }

    fn footer(&mut self, ui: &mut Ui, rect: Rect, gui: &GuiContext, view: &mut View, s: f32) {
        let setter = gui.param_setter();
        let p = self.params.clone();
        let h = 26.0 * s;
        let left = |x: f32, w: f32| spaced(rect, x * s, w * s, h);
        widgets::toggle(ui, left(14.0, 66.0), &setter, &p.bypass, "Bypass", true, theme::WARN, tip(tips::BYPASS), s);
        widgets::toggle(ui, left(85.0, 58.0), &setter, &p.delta, "Delta", true, theme::BARK, tip(tips::DELTA), s);

        // Learn and Freeze
        let frozen = &p.frozen.0;
        let learning = self.learn_started.map(|t| t.elapsed().as_secs());
        let text = learning.map_or("Learn".to_string(), |t| format!("Stop {t} s"));
        let learn = widgets::button(ui, left(161.0, 62.0), "learn", &text, learning.is_some(), true, theme::BARK, s);
        if widgets::with_tip(learn, tip(tips::LEARN)).clicked() {
            if learning.is_some() {
                self.learn_started = None;
                self.shared.learn.store(false, Ordering::Relaxed);
                self.freeze_when_ready = Some(Instant::now());
            } else {
                if p.freeze.value() {
                    widgets::set(&setter, &p.freeze, false);
                }
                frozen.ready.store(false, Ordering::Release);
                self.shared.learn.store(true, Ordering::Relaxed);
                self.learn_started = Some(Instant::now());
            }
        }
        let ready = frozen.ready.load(Ordering::Acquire);
        let text = tip(if ready { tips::FREEZE } else { tips::FREEZE_EMPTY });
        widgets::toggle(ui, left(228.0, 62.0), &setter, &p.freeze, "Freeze", ready, theme::LEAF_TEXT, text, s);

        // Levels
        let auto = if p.auto_gain.value() { format!("Auto {:+.1}", self.shared.auto_gain_db.load(Ordering::Relaxed)) } else { "Auto Gain".into() };
        widgets::toggle(ui, left(308.0, 74.0), &setter, &p.auto_gain, &auto, true, theme::LEAF_TEXT, tip(tips::AUTO_GAIN), s);
        for (x, name, param, bipolar, text) in [(392.0, "Mix", &p.mix, false, tips::MIX), (498.0, "Out", &p.out_gain, true, tips::OUT)] {
            widgets::label(ui, left(x, 28.0).left_center(), Align2::LEFT_CENTER, name, 12.0 * s, theme::MUTED);
            widgets::field(ui, left(x + 27.0, 66.0), &setter, param, true, bipolar, tip(text), s);
        }

        // Quality and latency, from the right
        let right = |x: f32, w: f32| Rect::from_center_size(pos2(rect.right() - (x + w * 0.5) * s, rect.center().y), vec2(w * s, h));
        let everywhere = on(&GLOBAL.low_latency_everywhere);
        let low = p.low_latency.value() || everywhere;
        let latency = self.shared.latency.load(Ordering::Relaxed) as f32 / self.shared.sample_rate.load(Ordering::Relaxed).max(1.0) * 1000.0;
        widgets::label(ui, right(12.0, 50.0).right_center(), Align2::RIGHT_CENTER, &format!("{latency:.1} ms"), 11.0 * s, theme::MUTED);
        lock(ui, right(64.0, 18.0), "lock_latency", &mut view.lock_latency, s);
        if everywhere {
            let b = widgets::button(ui, right(84.0, 84.0), "low_all", "Low Latency", true, true, theme::LEAF_TEXT, s);
            widgets::with_tip(b, tip("On for every Smoother: see Settings"));
        } else {
            widgets::toggle(ui, right(84.0, 84.0), &setter, &p.low_latency, "Low Latency", true, theme::LEAF_TEXT, tip(tips::LOW_LATENCY), s);
        }
        lock(ui, right(176.0, 18.0), "lock_quality", &mut view.lock_quality, s);
        widgets::toggle(ui, right(196.0, 58.0), &setter, &p.linear_phase, "Linear", !low, theme::LEAF_TEXT, tip(tips::LINEAR), s);
        let names = ["Normal", "High", "Ultra"];
        let current = if low { 0 } else { p.quality.value().to_index() };
        let quality = widgets::menu_button(ui, right(258.0, 80.0), "quality", names[current], !low, s);
        egui::Popup::menu(&quality).show(|ui| {
            for (i, name) in names.iter().enumerate() {
                if ui.selectable_label(i == current, *name).clicked() {
                    widgets::set(&setter, &p.quality, QualityParam::from_index(i));
                }
            }
        });
        widgets::with_tip(quality, tip(tips::QUALITY));
    }
}

/// A small padlock that is closed when `locked`.
fn lock(ui: &mut Ui, rect: Rect, id: &str, locked: &mut bool, s: f32) {
    let resp = widgets::with_tip(ui.interact(rect, ui.scope_id().with(id), Sense::click()), tip(tips::LOCK));
    if resp.clicked() {
        *locked = !*locked;
    }
    let ink = if *locked { theme::LEAF_TEXT } else if resp.hovered() { theme::MUTED } else { theme::FAINT };
    let c = rect.center() + vec2(0.0, 2.0 * s);
    let painter = ui.painter();
    painter.rect_filled(Rect::from_center_size(c + vec2(0.0, 2.0 * s), vec2(10.0, 7.5) * s), 1.5 * s, ink);
    let dx = if *locked { 0.0 } else { 3.5 * s };
    let bow: Vec<Pos2> = (0..=10)
        .map(|i| {
            let a = std::f32::consts::PI * (1.0 + i as f32 / 10.0);
            c + vec2(dx, -2.0 * s) + vec2(a.cos() * 3.2, a.sin() * 4.2) * s
        })
        .collect();
    painter.add(Shape::line(bow, Stroke::new(1.6 * s, ink)));
}

fn settings_menu(button: &egui::Response) {
    egui::Popup::menu(button).close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside).show(|ui| {
        ui.set_max_width(330.0);
        ui.label(egui::RichText::new("For every Smoother").color(theme::LEAF_TEXT).strong());
        let g = &*GLOBAL;
        let mut changed = false;
        let rows: [(&AtomicBool, &str); 6] = [
            (&g.tooltips, "Show tooltips"),
            (&g.ultra_on_render, "Use Ultra quality when rendering"),
            (&g.low_latency_everywhere, "Low latency everywhere"),
            (&g.listen_on_drag, "Listen to a node while dragging it"),
            (&g.listen_delta, "Listening to a node plays what it removes"),
            (&g.frequency_at_cursor, "Show the frequency at the mouse pointer"),
        ];
        for (value, text) in rows {
            let mut v = on(value);
            if ui.checkbox(&mut v, text).changed() {
                value.store(v, Ordering::Relaxed);
                changed = true;
            }
        }
        if changed {
            g.save();
        }
        ui.separator();
        ui.label(egui::RichText::new(format!("Smoother {} by birchsound", env!("CARGO_PKG_VERSION"))).color(theme::MUTED).small());
    });
}
