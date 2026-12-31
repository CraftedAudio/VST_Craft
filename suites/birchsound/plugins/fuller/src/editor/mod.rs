//! The Fuller editor: main controls on the left, the four tone pads and the processing graph on
//! the right, a strip with range and stereo controls between them, and a footer for monitoring,
//! levels and quality. Everything scales with the window.

mod graph;
mod pads;

use crate::global::{on, GLOBAL};
use crate::params::{FullerParams, QualityParam, StereoMode, View};
use crate::Shared;
use birchsound_dsp::balance::SQUASH_FROM;
use birchsound_kit::theme;
use birchsound_kit::widgets::{self, Knob};
use craft_gui::history::History;
use craft_gui::presets::{PresetBrowser, PresetColors};
use egui::{pos2, vec2, Align, Align2, FontId, Layout, Rect, Shape, Stroke, Ui, UiBuilder, Vec2};
use nice_plug::context::gui::GuiContext;
use nice_plug::prelude::*;
use nice_plug_egui::resizable_window::ResizableWindow;
use nice_plug_egui::{create_egui_editor, EguiEditor, EguiEditorState, EguiNiceSettings, NiceEguiApp};
use std::f32::consts::PI;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

const DESIGN: Vec2 = vec2(1040.0, 690.0);
pub const MIN_SIZE: Vec2 = vec2(780.0, 517.0);
const TOP: f32 = 46.0;
const FOOTER: f32 = 60.0;
const MAIN: f32 = 214.0;
const PADS: f32 = 214.0;
const STRIP: f32 = 34.0;

mod tips {
    pub const AMOUNT: &str = "How far the tone is moved toward balance. Up to 7 the level of the sound doesn't matter; above 7 it is squashed as well";
    pub const ATTACK: &str = "How quickly Fuller reacts when a part of the sound gets louder. Low is fast";
    pub const RELEASE: &str = "How quickly Fuller reacts when a part of the sound gets quieter. Low is fast";
    pub const MAX_BOOST: &str = "The highest boost allowed anywhere";
    pub const MAX_CUT: &str = "The deepest cut allowed anywhere";
    pub const GUARD: &str = "Keeps boosts away from hiss, room noise and bleed. Higher values protect louder noise";
    pub const TRANSIENTS: &str = "Eases the correction off for a moment on every hit, so it keeps its punch";
    pub const BYPASS: &str = "Hear the unprocessed sound, lined up in time and without clicks";
    pub const DELTA: &str = "Hear only the change that Fuller makes";
    pub const LEARN: &str = "Play a typical passage, then click again: the average correction becomes a fixed curve and Freeze turns on";
    pub const FREEZE: &str = "Hold the learned curve instead of reacting. Amount, the limits and Mix still work";
    pub const FREEZE_EMPTY: &str = "Use Learn first";
    pub const CAL: &str = "Level into the squash range: higher squashes more. Only matters with Amount above 7";
    pub const CAL_SET: &str = "Play the loudest part, then click or hold: matches Squash Cal to the input level";
    pub const TRIM: &str = "Level of the processed signal, before Mix";
    pub const TRIM_SET: &str = "Click or hold while playing: makes the processed sound as loud as the input";
    pub const AUTO_GAIN: &str = "Keeps the processed sound as loud as the input all the time, before Wet Trim";
    pub const MIX: &str = "Processed against unprocessed sound";
    pub const OUT: &str = "Final level, after Mix";
    pub const QUALITY: &str = "Normal suits most sounds. High resolves more detail, for pianos, buses and mixes. Low Latency adds no delay, for recording and live use";
    pub const LOCK: &str = "Keep this setting when loading presets";
    pub const SC: &str = "React to the side chain input instead of the track itself";
    pub const SC_LISTEN: &str = "Hear the side chain input";
    pub const RANGE: [&str; 2] = ["Process what is between the two edges on the graph", "Process what is outside the two edges on the graph"];
    pub const STEREO: &str = "Linked treats both channels the same. The split modes treat left and right, or mid and side, separately";
    pub const LINK: &str = "How much the two channels are measured together. 0 %: each on its own. 100 %: both get the same measurement";
    pub const FOCUS: &str = "Moves the processing toward one channel: drag down for left or mid, up for right or side";
    pub const TOGETHER: &str = "Move the two handles of a tone control together. Hold Ctrl while dragging to do the opposite for a moment";
    pub const SHOW: [&str; 2] = ["Show the left or mid channel on the graph", "Show the right or side channel on the graph"];
}

/// Tooltip text, unless tooltips are turned off.
fn tip(text: &'static str) -> Option<&'static str> {
    on(&GLOBAL.tooltips).then_some(text)
}

pub fn default_state() -> Arc<EguiEditorState> {
    craft_gui::window::editor_state(DESIGN, 0.0)
}

pub fn create(params: Arc<FullerParams>, shared: Arc<Shared>, state: Arc<EguiEditorState>) -> Option<EguiEditor<FullerEditor>> {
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
        EguiNiceSettings::new().with_tile("Fuller").with_resize_hint(hint).with_graphics_config(graphics),
        FullerEditor {
            graph: graph::Graph::default(),
            pads: pads::Pads::default(),
            params,
            shared,
            gui: None,
            undo,
            presets: PresetBrowser::new(crate::factory::PLUGIN, env!("CARGO_PKG_VERSION"), crate::factory::FACTORY, crate::factory::NOT_IN_PRESETS),
            learn_started: None,
            freeze_when_ready: None,
            squash: 0.0,
            last_frame: Instant::now(),
        },
    )
}

pub struct FullerEditor {
    params: Arc<FullerParams>,
    shared: Arc<Shared>,
    gui: Option<GuiContext>,
    undo: History,
    presets: PresetBrowser,
    graph: graph::Graph,
    pads: pads::Pads,
    learn_started: Option<Instant>,
    /// Learning just ended: turn Freeze on once the audio thread has stored the curve.
    freeze_when_ready: Option<Instant>,
    /// Smoothed squash meter, in dB.
    squash: f32,
    last_frame: Instant,
}

impl NiceEguiApp for FullerEditor {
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
        self.graph = Default::default();
        self.pads = Default::default();
    }

    fn ui(&mut self, ui: &mut Ui, _frame: &mut nice_plug_egui::Frame) {
        let Some(gui) = self.gui.clone() else { return };
        let now = Instant::now();
        let dt = now.duration_since(self.last_frame).as_secs_f32().min(0.1);
        self.last_frame = now;
        let params = self.params.clone();
        let mut view = params.view.read().map(|v| *v).unwrap_or_default();
        let before = view;

        ResizableWindow::new("fuller").min_size(MIN_SIZE).show(ui, |ui| {
            let full = ui.max_rect();
            ui.painter().rect_filled(full, 0.0, theme::BG);
            let s = (full.width() / DESIGN.x).min(full.height() / DESIGN.y);
            let top = Rect::from_min_max(full.min, pos2(full.right(), full.top() + TOP * s));
            let footer = Rect::from_min_max(pos2(full.left(), full.bottom() - FOOTER * s), full.max);
            let main = Rect::from_min_max(top.left_bottom(), pos2(full.left() + MAIN * s, footer.top()));
            let right = Rect::from_min_max(main.right_top() + vec2(4.0 * s, 0.0), pos2(full.right() - 10.0 * s, footer.top()));
            let pads = Rect::from_min_size(right.min, vec2(right.width(), PADS * s));
            let strip = Rect::from_min_size(pads.left_bottom(), vec2(right.width(), STRIP * s));
            let plot = Rect::from_min_max(strip.left_bottom(), right.max);

            let overlay = self.top_bar(ui, top, &gui, &view, s);
            self.main_controls(ui, main, &gui, dt, s);
            let setter = gui.param_setter();
            let hovered = self.pads.show(ui, pads, &setter, &params, &self.shared, &view, overlay, s);
            self.strip(ui, strip, &setter, &mut view, s);
            self.graph.show(ui, plot, &setter, &params, &self.shared, &mut view, hovered, dt, s);
            self.footer(ui, footer, &setter, &mut view, s);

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
        if self.graph.animating() || self.pads.animating() || self.undo.is_pending() || self.learn_started.is_some() || self.freeze_when_ready.is_some() || self.squash > 0.02 {
            ui.ctx().request_repaint_after(Duration::from_millis(16));
        }
    }
}

fn spaced(r: Rect, x: f32, w: f32, h: f32) -> Rect {
    Rect::from_center_size(pos2(r.left() + x + w * 0.5, r.center().y), vec2(w, h))
}

impl FullerEditor {
    fn refresh(&mut self) {
        self.graph.refresh();
        self.pads.refresh();
    }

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
        for (id, text, enabled) in [("undo", "Undo", self.undo.can_undo()), ("redo", "Redo", self.undo.can_redo())] {
            if widgets::button(ui, place(46.0), id, text, false, enabled, theme::FOREST, s).clicked() {
                if id == "undo" {
                    self.undo.undo(gui);
                } else {
                    self.undo.redo(gui);
                }
                self.refresh();
            }
        }
        if widgets::segmented(ui, place(58.0), "ab", &["A", "B"], None, self.undo.active_ab, s).is_some() {
            self.undo.toggle_ab(gui);
            self.refresh();
        }
        let copy = widgets::button(ui, place(46.0), "copy", "Copy", false, true, theme::FOREST, s);
        if widgets::with_tip(copy, tip("Copy these settings to the other one of A and B")).clicked() {
            self.undo.copy_to_other();
        }

        // Presets
        let area = Rect::from_min_max(pos2(place(0.0).left() + 8.0 * s, rect.center().y - 13.0), pos2(rect.right() - 236.0 * s, rect.center().y + 13.0));
        self.presets.set_locked(match (view.lock_quality, view.lock_calibration) {
            (false, false) => None,
            (true, false) => Some(&["quality"]),
            (false, true) => Some(&["squash_cal"]),
            (true, true) => Some(&["quality", "squash_cal"]),
        });
        let mut presets = ui.new_child(UiBuilder::new().max_rect(area).layout(Layout::left_to_right(Align::Center)));
        let response = self.presets.ui(&mut presets, gui, p.as_ref());
        if response.loaded {
            self.refresh();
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

    fn holding(&self) -> bool {
        self.params.freeze.value() && self.params.frozen.0.ready.load(Ordering::Relaxed)
    }

    fn main_controls(&mut self, ui: &mut Ui, rect: Rect, gui: &GuiContext, dt: f32, s: f32) {
        let setter = gui.param_setter();
        let p = self.params.clone();
        let live = !self.holding();
        let c = rect.center().x;
        ui.painter().text(pos2(c, rect.top() + 20.0 * s), Align2::CENTER_CENTER, "Fuller", FontId::proportional(29.0 * s), theme::TEXT);
        let row = |y: f32, w: f32, h: f32| Rect::from_min_size(pos2(c - w * 0.5 * s, rect.top() + y * s), vec2(w, h) * s);

        let knob = row(46.0, 158.0, 200.0);
        Knob::new(&p.amount, &setter, "Amount").hero().scale(s).tip(tip(tips::AMOUNT)).show_at(ui, knob);
        // The squash range: an outer arc over the last three tenths of the knob, filled by its meter
        let to = (0..2).map(|c| self.shared.squash_db[c].load(Ordering::Relaxed)).fold(0.0, f32::max);
        let to = if live { to } else { 0.0 };
        self.squash += (to - self.squash) * (1.0 - (-dt / 0.12).exp());
        // The same geometry as the knob: label above, value below
        let center = pos2(knob.center().x, 0.5 * (knob.top() + 15.0 * 1.45 * s + knob.bottom() - 15.0 * 1.5 * s));
        let r = knob.width() * 0.5 + 5.0 * s;
        let angle = |t: f32| PI * 0.75 + PI * 1.5 * t;
        let arc = |a: f32, b: f32| -> Vec<egui::Pos2> { (0..=24).map(|i| center + r * Vec2::angled(a + (b - a) * i as f32 / 24.0)).collect() };
        let (from, end) = (angle(SQUASH_FROM / 10.0), angle(1.0));
        let squashing = p.amount.value() > SQUASH_FROM && live;
        let painter = ui.painter();
        painter.add(Shape::line(arc(from, end), Stroke::new(4.0 * s, theme::with_alpha(theme::BARK, if squashing { 0.35 } else { 0.2 }))));
        if self.squash > 0.05 {
            painter.add(Shape::line(arc(end - (end - from) * (self.squash / 12.0).min(1.0), end), Stroke::new(4.0 * s, theme::BARK)));
        }
        let text = if squashing { format!("Squash {:.1}", self.squash) } else { "Squash".into() };
        painter.text(pos2(rect.right() - 6.0 * s, knob.bottom() - 6.0 * s), Align2::RIGHT_CENTER, text, FontId::proportional(11.0 * s), if squashing { theme::BARK } else { theme::FAINT });

        let half = |side: f32, y: f32, w: f32, h: f32| Rect::from_center_size(pos2(c + side * 47.0 * s, rect.top() + (y + h * 0.5) * s), vec2(w, h) * s);
        Knob::new(&p.attack, &setter, "Attack").scale(s).enabled(live).tip(tip(tips::ATTACK)).show_at(ui, half(-1.0, 262.0, 82.0, 104.0));
        Knob::new(&p.release, &setter, "Release").scale(s).enabled(live).tip(tip(tips::RELEASE)).show_at(ui, half(1.0, 262.0, 82.0, 104.0));

        let caption = |ui: &Ui, side: f32, y: f32, text: &str| widgets::label(ui, half(side, y, 86.0, 14.0).center(), Align2::CENTER_CENTER, text, 11.5 * s, theme::MUTED);
        widgets::heading(ui, row(386.0, 180.0, 16.0), "Limits", s);
        caption(ui, -1.0, 408.0, "Max Boost");
        caption(ui, 1.0, 408.0, "Max Cut");
        widgets::field(ui, half(-1.0, 424.0, 86.0, 24.0), &setter, &p.max_boost, true, false, tip(tips::MAX_BOOST), s);
        widgets::field(ui, half(1.0, 424.0, 86.0, 24.0), &setter, &p.max_cut, true, false, tip(tips::MAX_CUT), s);
        widgets::heading(ui, row(470.0, 180.0, 16.0), "Protect", s);
        caption(ui, -1.0, 492.0, "Noise Guard");
        caption(ui, 1.0, 492.0, "Transients");
        widgets::field(ui, half(-1.0, 508.0, 86.0, 24.0), &setter, &p.noise_guard, live, false, tip(tips::GUARD), s);
        widgets::field(ui, half(1.0, 508.0, 86.0, 24.0), &setter, &p.protect_transients, live, false, tip(tips::TRANSIENTS), s);
    }

    /// Range mode and stereo controls between the pads and the graph.
    fn strip(&mut self, ui: &mut Ui, rect: Rect, setter: &ParamSetter, view: &mut View, s: f32) {
        let p = self.params.clone();
        let live = !self.holding();
        let h = 22.0 * s;
        let at = |x: f32, w: f32| spaced(rect, x * s, w * s, h);
        let label = |ui: &Ui, x: f32, text: &str| widgets::label(ui, at(x, 1.0).left_center(), Align2::LEFT_CENTER, text, 12.0 * s, theme::MUTED);
        label(ui, 2.0, "Range");
        let tips_on = on(&GLOBAL.tooltips);
        if let Some(i) = widgets::segmented(ui, at(42.0, 128.0), "range", &["Inside", "Outside"], tips_on.then_some(&tips::RANGE[..]), p.range_exclude.value() as usize, s) {
            widgets::set(setter, &p.range_exclude, i == 1);
            // With the edges at the ends, nothing would be left to process
            let r = p.range();
            if i == 1 && r.low < 25.0 && r.high > 16_000.0 {
                widgets::set(setter, &p.range_low, 250.0);
                widgets::set(setter, &p.range_high, 3000.0);
            }
            self.graph.refresh();
        }

        if !self.shared.stereo.load(Ordering::Relaxed) {
            return;
        }
        label(ui, 194.0, "Stereo");
        let mode = p.stereo_mode.value();
        let names = ["Linked", "L/R Split", "M/S Split"];
        let menu = widgets::menu_button(ui, at(236.0, 92.0), "stereo", names[mode.to_index()], true, s);
        egui::Popup::menu(&menu).show(|ui| {
            for (i, name) in names.iter().enumerate() {
                if ui.selectable_label(i == mode.to_index(), *name).clicked() && i != mode.to_index() {
                    if mode == StereoMode::Linked {
                        // Start the second channel where the first one is
                        for t in &p.tones {
                            widgets::set(setter, &t.level_b, t.level.value());
                        }
                        self.pads.refresh();
                    }
                    widgets::set(setter, &p.stereo_mode, StereoMode::from_index(i));
                }
            }
        });
        widgets::with_tip(menu, tip(tips::STEREO));
        if !p.split() {
            return;
        }
        label(ui, 342.0, "Link");
        widgets::field(ui, at(368.0, 58.0), setter, &p.link, live, false, tip(tips::LINK), s);
        label(ui, 438.0, "Focus");
        widgets::field(ui, at(476.0, 70.0), setter, &p.focus, live, true, tip(tips::FOCUS), s);
        let together = widgets::button(ui, at(558.0, 98.0), "together", "Move Together", view.together, true, theme::LEAF_TEXT, s);
        if widgets::with_tip(together, tip(tips::TOGETHER)).clicked() {
            view.together = !view.together;
        }
        let channels = if mode == StereoMode::MidSide { ["Mid", "Side"] } else { ["Left", "Right"] };
        label(ui, 672.0, "Show");
        if let Some(i) = widgets::segmented(ui, at(708.0, 102.0), "channel", &channels, tips_on.then_some(&tips::SHOW[..]), view.channel.min(1), s) {
            view.channel = i;
        }
    }

    fn footer(&mut self, ui: &mut Ui, rect: Rect, setter: &ParamSetter, view: &mut View, s: f32) {
        let p = self.params.clone();
        let h = 25.0 * s;
        let bottom = Rect::from_min_max(pos2(rect.left(), rect.top() + 18.0 * s), rect.max);
        let left = |x: f32, w: f32| spaced(bottom, x * s, w * s, h);
        let caption = |ui: &Ui, x: f32, text: &str| widgets::label(ui, pos2(rect.left() + x * s, rect.top() + 14.0 * s), Align2::LEFT_CENTER, text, 11.5 * s, theme::MUTED);
        widgets::toggle(ui, left(14.0, 60.0), setter, &p.bypass, "Bypass", true, theme::WARN, tip(tips::BYPASS), s);
        widgets::toggle(ui, left(79.0, 52.0), setter, &p.delta, "Delta", true, theme::BARK, tip(tips::DELTA), s);

        // Learn and Freeze
        let frozen = &p.frozen.0;
        let learning = self.learn_started.map(|t| t.elapsed().as_secs());
        let text = learning.map_or("Learn".to_string(), |t| format!("Stop {t} s"));
        let learn = widgets::button(ui, left(147.0, 60.0), "learn", &text, learning.is_some(), true, theme::BARK, s);
        if widgets::with_tip(learn, tip(tips::LEARN)).clicked() {
            if learning.is_some() {
                self.learn_started = None;
                self.shared.learn.store(false, Ordering::Relaxed);
                self.freeze_when_ready = Some(Instant::now());
            } else {
                if p.freeze.value() {
                    widgets::set(setter, &p.freeze, false);
                }
                frozen.ready.store(false, Ordering::Release);
                self.shared.learn.store(true, Ordering::Relaxed);
                self.learn_started = Some(Instant::now());
            }
        }
        let ready = frozen.ready.load(Ordering::Acquire);
        widgets::toggle(ui, left(212.0, 60.0), setter, &p.freeze, "Freeze", ready, theme::LEAF_TEXT, tip(if ready { tips::FREEZE } else { tips::FREEZE_EMPTY }), s);

        // Levels
        let set_button = |ui: &mut Ui, x: f32, id: &str, to: &atomic_float::AtomicF32, param: &FloatParam, enabled: bool, text: Option<&str>| {
            let value = to.load(Ordering::Relaxed);
            let b = widgets::with_tip(widgets::button(ui, left(x, 34.0), id, "Set", false, enabled && value.is_finite(), theme::FOREST, s), text);
            if b.is_pointer_button_down_on() && value.is_finite() && (param.value() - value.clamp(-24.0, 24.0)).abs() > 0.05 {
                widgets::set(setter, param, value.clamp(-24.0, 24.0));
            }
        };
        let squashes = p.amount.value() > SQUASH_FROM && !self.holding();
        caption(ui, 292.0, "Squash Cal");
        let lock = Rect::from_center_size(pos2(rect.left() + 362.0 * s, rect.top() + 12.0 * s), vec2(16.0, 16.0) * s);
        widgets::lock(ui, lock, "lock_cal", &mut view.lock_calibration, tip(tips::LOCK), s);
        set_button(ui, 292.0, "set_cal", &self.shared.set_calibration, &p.squash_cal, squashes, tip(tips::CAL_SET));
        widgets::field(ui, left(329.0, 62.0), setter, &p.squash_cal, squashes, true, tip(tips::CAL), s);
        caption(ui, 408.0, "Wet Trim");
        let auto = p.auto_gain.value();
        set_button(ui, 408.0, "set_trim", &self.shared.set_trim, &p.wet_trim, !auto, tip(tips::TRIM_SET));
        widgets::field(ui, left(445.0, 62.0), setter, &p.wet_trim, true, true, tip(tips::TRIM), s);
        let text = if auto { format!("Auto {:+.1}", self.shared.auto_gain_db.load(Ordering::Relaxed)) } else { "Auto Gain".into() };
        widgets::toggle(ui, left(512.0, 74.0), setter, &p.auto_gain, &text, true, theme::LEAF_TEXT, tip(tips::AUTO_GAIN), s);
        for (x, name, param, bipolar, text) in [(604.0, "Mix", &p.mix, false, tips::MIX), (676.0, "Out", &p.out_gain, true, tips::OUT)] {
            caption(ui, x, name);
            widgets::field(ui, left(x, 66.0), setter, param, true, bipolar, tip(text), s);
        }

        // Quality and latency, from the right
        let right = |x: f32, w: f32| Rect::from_center_size(pos2(rect.right() - (x + w * 0.5) * s, bottom.center().y), vec2(w * s, h));
        let everywhere = on(&GLOBAL.low_latency_everywhere);
        let latency = self.shared.latency.load(Ordering::Relaxed) as f32 / self.shared.sample_rate.load(Ordering::Relaxed).max(1.0) * 1000.0;
        widgets::label(ui, right(12.0, 50.0).right_center(), Align2::RIGHT_CENTER, &format!("{latency:.1} ms"), 11.0 * s, theme::MUTED);
        widgets::lock(ui, right(64.0, 18.0), "lock_quality", &mut view.lock_quality, tip(tips::LOCK), s);
        let names = ["Normal", "High", "Low Latency"];
        let current = if everywhere { 2 } else { p.quality.value().to_index() };
        let menu = widgets::menu_button(ui, right(86.0, 108.0), "quality", names[current], !everywhere, s);
        widgets::label(ui, pos2(menu.rect.left(), rect.top() + 14.0 * s), Align2::LEFT_CENTER, "Quality", 11.5 * s, theme::MUTED);
        egui::Popup::menu(&menu).show(|ui| {
            for (i, name) in names.iter().enumerate() {
                if ui.selectable_label(i == current, *name).clicked() {
                    widgets::set(setter, &p.quality, QualityParam::from_index(i));
                }
            }
        });
        widgets::with_tip(menu, tip(if everywhere { "Low latency is on for every Fuller: see Settings" } else { tips::QUALITY }));
    }
}

fn settings_menu(button: &egui::Response) {
    egui::Popup::menu(button).close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside).show(|ui| {
        ui.set_max_width(330.0);
        ui.label(egui::RichText::new("For every Fuller").color(theme::LEAF_TEXT).strong());
        let g = &*GLOBAL;
        let mut changed = false;
        let rows: [(&AtomicBool, &str); 3] =
            [(&g.tooltips, "Show tooltips"), (&g.high_on_render, "Use High quality when rendering"), (&g.low_latency_everywhere, "Low latency everywhere")];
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
        ui.label(egui::RichText::new(format!("Fuller {} by birchsound", env!("CARGO_PKG_VERSION"))).color(theme::MUTED).small());
    });
}
