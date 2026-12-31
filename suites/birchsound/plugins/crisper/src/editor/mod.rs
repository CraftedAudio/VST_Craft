//! The Crisper editor: main controls on the left, the graph of changes with the depth curve and a
//! strip for the stereo controls above it, a footer for monitoring, levels and quality, and the
//! toolbar. Everything scales with the window.

mod graph;

use crate::global::{on, GLOBAL};
use crate::params::{CrisperParams, Mode, QualityParam, StereoMode, View, WindowParam};
use crate::Shared;
use birchsound_kit::theme;
use birchsound_kit::widgets::{self, Knob};
use craft_gui::history::History;
use craft_gui::presets::{PresetBrowser, PresetColors};
use egui::{pos2, vec2, Align, Align2, FontId, Layout, Rect, Ui, UiBuilder, Vec2};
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
const STRIP: f32 = 32.0;

mod tips {
    pub const MODES: [&str; 2] = ["Turn transients down", "Raise transients"];
    pub const DEPTH: &str = "How strongly transients are changed. The graph shows the actual change";
    pub const SENSITIVITY: &str = "Higher finds more and smaller transients. Turn on Delta to hear what is found";
    pub const SHARPNESS: &str = "Low: broad changes, natural on drums. High: narrow changes, for sounds with clear notes";
    pub const DECAY: &str = "How long a change lasts. At 0, only the very start of a transient is changed";
    pub const DECAY_TILT: &str = "Makes changes last longer in the lows (down) or in the highs (up)";
    pub const IGNORE_NOTES: &str = "Leaves the start of sung and played notes alone, and acts on clicks and hits only";
    pub const STEREO: [&str; 2] = ["Process left and right", "Process mid and side"];
    pub const LINK: &str = "100 %: both channels get the same changes, from both together. 0 %: each channel is on its own";
    pub const FOCUS: &str = "Moves the processing toward one channel: drag down for left or mid, up for right or side";
    pub const TRIM: &str = "Level of the processed signal, before Mix";
    pub const BYPASS: &str = "Hear the unprocessed sound, lined up in time and without clicks";
    pub const DELTA: &str = "Hear only the change: what is taken away, or what is added. Mix blends the dry sound in";
    pub const AUTO_GAIN: &str = "Keeps the processed sound as loud as the input, before Wet Trim and Mix";
    pub const MIX: &str = "Processed against unprocessed sound";
    pub const OUT: &str = "Final level, after Mix";
    pub const CLIP_SAFE: &str = "Rounds off peaks at the output, starting at -3 dB, so that raised hits never clip";
    pub const WINDOW: &str = "Short: fastest, for clicks. Medium: for most sounds. Long: smoother and finer in frequency, for piano and full mixes";
    pub const QUALITY: &str = "How often the filters are updated: Normal, High (twice) or Ultra (four times). Uses more CPU";
    pub const LINEAR: &str = "No phase shift: best for precise cuts with a short window. Can be heard ahead of low hits. Adds latency";
    pub const LOW_LATENCY: &str = "No added latency at any sample rate, for recording and live use. Changes come a little late, so the very start of a hit passes";
    pub const LOCK: &str = "Keep the window, quality, phase and latency settings when loading presets";
}

/// Tooltip text, unless tooltips are turned off.
fn tip(text: &'static str) -> Option<&'static str> {
    on(&GLOBAL.tooltips).then_some(text)
}

pub fn default_state() -> Arc<EguiEditorState> {
    craft_gui::window::editor_state(DESIGN, 0.0)
}

pub fn create(params: Arc<CrisperParams>, shared: Arc<Shared>, state: Arc<EguiEditorState>) -> Option<EguiEditor<CrisperEditor>> {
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
        EguiNiceSettings::new().with_tile("Crisper").with_resize_hint(hint).with_graphics_config(graphics),
        CrisperEditor {
            graph: graph::Graph::new(&shared),
            params,
            shared,
            gui: None,
            undo,
            presets: PresetBrowser::new(crate::factory::PLUGIN, env!("CARGO_PKG_VERSION"), crate::factory::FACTORY, crate::factory::NOT_IN_PRESETS),
            last_frame: Instant::now(),
        },
    )
}

pub struct CrisperEditor {
    params: Arc<CrisperParams>,
    shared: Arc<Shared>,
    gui: Option<GuiContext>,
    undo: History,
    presets: PresetBrowser,
    graph: graph::Graph,
    last_frame: Instant,
}

impl NiceEguiApp for CrisperEditor {
    fn build(&mut self, egui_ctx: egui::Context, nice_gui_ctx: GuiContext, _frame: &mut nice_plug_egui::Frame) -> Result<(), nice_plug_egui::baseview::HandlerError> {
        theme::apply(&egui_ctx);
        self.presets.set_colors(PresetColors { text: theme::TEXT, dim: theme::MUTED, accent: theme::LEAF_TEXT });
        self.gui = Some(nice_gui_ctx);
        Ok(())
    }

    fn editor_closed(&mut self) {
        self.shared.listen.store(-1, Ordering::Relaxed);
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

        ResizableWindow::new("crisper").min_size(MIN_SIZE).show(ui, |ui| {
            let full = ui.max_rect();
            ui.painter().rect_filled(full, 0.0, theme::BG);
            let s = (full.width() / DESIGN.x).min(full.height() / DESIGN.y);
            let top = Rect::from_min_max(full.min, pos2(full.right(), full.top() + TOP * s));
            let footer = Rect::from_min_max(pos2(full.left(), full.bottom() - FOOTER * s), full.max);
            let main = Rect::from_min_max(top.left_bottom(), pos2(full.left() + MAIN * s, footer.top()));
            let strip = Rect::from_min_max(main.right_top() + vec2(6.0 * s, 0.0), pos2(full.right() - 10.0 * s, main.top() + STRIP * s));
            let plot = Rect::from_min_max(strip.left_bottom(), pos2(strip.right(), footer.top()));

            let overlay = self.top_bar(ui, top, &gui, &view, s);
            self.main_controls(ui, main, &gui, s);
            self.strip(ui, strip, &gui, s);
            self.graph.show(ui, plot, &gui, &params, &self.shared, &mut view, overlay, dt, s);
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
        if self.graph.animating() || self.undo.is_pending() {
            ui.ctx().request_repaint_after(Duration::from_millis(16));
        }
    }
}

fn spaced(r: Rect, x: f32, w: f32, h: f32) -> Rect {
    Rect::from_center_size(pos2(r.left() + x + w * 0.5, r.center().y), vec2(w, h))
}

impl CrisperEditor {
    /// Returns the area the preset browser covers, if it is open.
    fn top_bar(&mut self, ui: &mut Ui, rect: Rect, gui: &GuiContext, view: &View, s: f32) -> Option<Rect> {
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
        let area = Rect::from_min_max(pos2(place(0.0).left() + 8.0 * s, rect.center().y - 13.0), pos2(rect.right() - 90.0 * s, rect.center().y + 13.0));
        self.presets.set_locked(view.lock_quality.then_some(&["window", "quality", "linear_phase", "low_latency"]));
        let mut presets = ui.new_child(UiBuilder::new().max_rect(area).layout(Layout::left_to_right(Align::Center)));
        let response = self.presets.ui(&mut presets, gui, p.as_ref());
        if response.loaded {
            self.graph.refresh();
            self.undo.touch();
        }

        let from_right = |x: f32, w: f32| Rect::from_center_size(pos2(rect.right() - (x + w * 0.5) * s, rect.center().y), vec2(w * s, h));
        let settings = widgets::button(ui, from_right(12.0, 66.0), "settings", "Settings", false, true, theme::FOREST, s);
        settings_menu(&settings);
        response.overlay
    }

    fn main_controls(&mut self, ui: &mut Ui, rect: Rect, gui: &GuiContext, s: f32) {
        let setter = gui.param_setter();
        let p = self.params.clone();
        let c = rect.center().x;
        ui.painter().text(pos2(c, rect.top() + 20.0 * s), Align2::CENTER_CENTER, "Crisper", FontId::proportional(29.0 * s), theme::TEXT);
        let row = |y: f32, w: f32, h: f32| Rect::from_min_size(pos2(c - w * 0.5 * s, rect.top() + y * s), vec2(w, h) * s);
        let tips = on(&GLOBAL.tooltips).then_some(&tips::MODES[..]);
        if let Some(i) = widgets::segmented(ui, row(48.0, 132.0, 28.0), "mode", &["Cut", "Boost"], tips, p.mode.value().to_index(), s) {
            widgets::set(&setter, &p.mode, Mode::from_index(i));
        }
        Knob::new(&p.depth, &setter, "Depth").hero().scale(s).tip(tip(tips::DEPTH)).show_at(ui, row(86.0, 170.0, 200.0));
        let half = |x: f32, y: f32| Rect::from_min_size(pos2(c + x * s, rect.top() + y * s), vec2(86.0, 100.0) * s);
        Knob::new(&p.sensitivity, &setter, "Sensitivity").scale(s).tip(tip(tips::SENSITIVITY)).show_at(ui, half(-88.0, 294.0));
        Knob::new(&p.sharpness, &setter, "Sharpness").scale(s).tip(tip(tips::SHARPNESS)).show_at(ui, half(2.0, 294.0));
        Knob::new(&p.decay, &setter, "Decay").scale(s).tip(tip(tips::DECAY)).show_at(ui, half(-88.0, 400.0));
        Knob::new(&p.decay_tilt, &setter, "Decay L/H").bipolar().scale(s).tip(tip(tips::DECAY_TILT)).show_at(ui, half(2.0, 400.0));
        let line = row(511.0, 170.0, 22.0);
        widgets::label(ui, line.left_center(), Align2::LEFT_CENTER, "Ignore Notes", 12.5 * s, theme::TEXT);
        let value = Rect::from_min_max(pos2(line.right() - 78.0 * s, line.top()), line.max);
        widgets::field(ui, value, &setter, &p.ignore_notes, true, false, tip(tips::IGNORE_NOTES), s);
    }

    /// The stereo controls above the graph.
    fn strip(&mut self, ui: &mut Ui, rect: Rect, gui: &GuiContext, s: f32) {
        let setter = gui.param_setter();
        let p = self.params.clone();
        let stereo = self.shared.stereo.load(Ordering::Relaxed);
        let at = |x: f32, w: f32| spaced(rect, x * s, w * s, 24.0 * s);
        widgets::label(ui, at(2.0, 40.0).left_center(), Align2::LEFT_CENTER, "Stereo", 12.0 * s, theme::MUTED);
        let tips_on = on(&GLOBAL.tooltips).then_some(&tips::STEREO[..]);
        if let Some(i) = widgets::segmented(ui, at(46.0, 96.0), "stereo", &["L/R", "M/S"], tips_on, p.stereo_mode.value().to_index(), s) {
            widgets::set(&setter, &p.stereo_mode, StereoMode::from_index(i));
        }
        for (x, w, name, param, bipolar, text) in [(158.0, 28.0, "Link", &p.link, false, tips::LINK), (270.0, 38.0, "Focus", &p.focus, true, tips::FOCUS)] {
            widgets::label(ui, at(x, w).left_center(), Align2::LEFT_CENTER, name, 12.0 * s, theme::MUTED);
            widgets::field(ui, at(x + w, 70.0), &setter, param, stereo, bipolar, tip(text), s);
        }
    }

    fn footer(&mut self, ui: &mut Ui, rect: Rect, gui: &GuiContext, view: &mut View, s: f32) {
        let setter = gui.param_setter();
        let p = self.params.clone();
        let h = 26.0 * s;
        let left = |x: f32, w: f32| spaced(rect, x * s, w * s, h);
        widgets::toggle(ui, left(14.0, 66.0), &setter, &p.bypass, "Bypass", true, theme::WARN, tip(tips::BYPASS), s);
        widgets::toggle(ui, left(85.0, 58.0), &setter, &p.delta, "Delta", true, theme::BARK, tip(tips::DELTA), s);

        // Levels
        let auto = if p.auto_gain.value() { format!("Auto {:+.1}", self.shared.auto_gain_db.load(Ordering::Relaxed)) } else { "Auto Gain".into() };
        widgets::toggle(ui, left(161.0, 74.0), &setter, &p.auto_gain, &auto, true, theme::LEAF_TEXT, tip(tips::AUTO_GAIN), s);
        for (x, w, name, param, bipolar, text) in [
            (245.0, 28.0, "Trim", &p.trim, true, tips::TRIM),
            (342.0, 25.0, "Mix", &p.mix, false, tips::MIX),
            (436.0, 25.0, "Out", &p.out_gain, true, tips::OUT),
        ] {
            widgets::label(ui, left(x, w).left_center(), Align2::LEFT_CENTER, name, 12.0 * s, theme::MUTED);
            widgets::field(ui, left(x + w, 60.0), &setter, param, true, bipolar, tip(text), s);
        }
        let taken = self.shared.clipped_db.load(Ordering::Relaxed);
        let text = if p.clip_safe.value() && taken > 0.1 { format!("Safe -{taken:.1}") } else { "Clip Safe".into() };
        widgets::toggle(ui, left(534.0, 72.0), &setter, &p.clip_safe, &text, true, theme::LEAF_TEXT, tip(tips::CLIP_SAFE), s);

        // Quality and latency, from the right
        let right = |x: f32, w: f32| Rect::from_center_size(pos2(rect.right() - (x + w * 0.5) * s, rect.center().y), vec2(w * s, h));
        let everywhere = on(&GLOBAL.low_latency_everywhere);
        let low = p.low_latency.value() || everywhere;
        let latency = self.shared.latency.load(Ordering::Relaxed) as f32 / self.shared.sample_rate.load(Ordering::Relaxed).max(1.0) * 1000.0;
        widgets::label(ui, right(12.0, 50.0).right_center(), Align2::RIGHT_CENTER, &format!("{latency:.1} ms"), 11.0 * s, theme::MUTED);
        widgets::lock(ui, right(64.0, 18.0), "lock_quality", &mut view.lock_quality, tip(tips::LOCK), s);
        if everywhere {
            let b = widgets::button(ui, right(84.0, 84.0), "low_all", "Low Latency", true, true, theme::LEAF_TEXT, s);
            widgets::with_tip(b, tip("On for every Crisper: see Settings"));
        } else {
            widgets::toggle(ui, right(84.0, 84.0), &setter, &p.low_latency, "Low Latency", true, theme::LEAF_TEXT, tip(tips::LOW_LATENCY), s);
        }
        widgets::toggle(ui, right(173.0, 58.0), &setter, &p.linear_phase, "Linear", !low, theme::LEAF_TEXT, tip(tips::LINEAR), s);
        let names = ["Normal", "High", "Ultra"];
        let current = p.quality.value().to_index();
        let quality = widgets::menu_button(ui, right(236.0, 76.0), "quality", names[current], true, s);
        egui::Popup::menu(&quality).show(|ui| {
            for (i, name) in names.iter().enumerate() {
                if ui.selectable_label(i == current, *name).clicked() {
                    widgets::set(&setter, &p.quality, QualityParam::from_index(i));
                }
            }
        });
        widgets::with_tip(quality, tip(tips::QUALITY));
        let names = ["Short", "Medium", "Long"];
        let current = p.window_length.value().to_index();
        let window = widgets::menu_button(ui, right(317.0, 80.0), "window", names[current], true, s);
        egui::Popup::menu(&window).show(|ui| {
            for (i, name) in names.iter().enumerate() {
                if ui.selectable_label(i == current, *name).clicked() {
                    widgets::set(&setter, &p.window_length, WindowParam::from_index(i));
                }
            }
        });
        widgets::with_tip(window, tip(tips::WINDOW));
    }
}

fn settings_menu(button: &egui::Response) {
    egui::Popup::menu(button).close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside).show(|ui| {
        ui.set_max_width(330.0);
        ui.label(egui::RichText::new("For every Crisper").color(theme::LEAF_TEXT).strong());
        let g = &*GLOBAL;
        let mut changed = false;
        let rows: [(&AtomicBool, &str); 6] = [
            (&g.tooltips, "Show tooltips"),
            (&g.ultra_on_render, "Use Ultra quality when rendering"),
            (&g.low_latency_everywhere, "Low latency everywhere"),
            (&g.listen_on_drag, "Listen to a node while dragging it"),
            (&g.listen_delta, "Listening to a node plays the change there"),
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
        ui.label(egui::RichText::new(format!("Crisper {} by birchsound", env!("CARGO_PKG_VERSION"))).color(theme::MUTED).small());
    });
}
