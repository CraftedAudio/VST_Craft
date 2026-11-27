//! The SoundSculptor editor.
//!
//! - Top bar: logo, undo/redo and A/B, presets, Master Mix, Bypass, menu and quick guide.
//! - Module bar: the chain, left to right; drag to reorder, click to edit, + to add.
//! - Module panel: bands, settings and mix on top; the lanes, LFO settings, wave editor and
//!   envelope follower in the middle; wave presets and the wave palette below.
//! - Help bar: what the control under the mouse does.
//!
//! Each frame works on a copy of the patch; when anything changed it's handed back (and on to
//! the audio thread) once, at the end.

mod chain;
mod overlays;
mod panels;
mod settings;
mod wave_editor;
mod widgets;

use crate::params::SculptParams;
use crate::state::PatchHandle;
use crate::Shared;
use audiocrew_dsp::sculpt::patch::{Kind, Patch};
use audiocrew_dsp::sculpt::shared::{lane_slot, LANE_SLOTS};
use audiocrew_dsp::sculpt::wave::Wave;
use audiocrew_kit::theme::{self, accents, Palette};
use craft_gui::history::History;
use craft_gui::presets::{ExtraState, PresetBrowser, PresetColors};
use craft_gui::spectrum::{AnalysisSettings, Analyzer};
use egui::{pos2, vec2, Align2, Color32, FontId, Mesh, Pos2, Rect, Response, Shape, Ui, Vec2};
use nice_plug::context::gui::GuiContext;
use nice_plug::prelude::*;
use nice_plug_egui::resizable_window::ResizableWindow;
use nice_plug_egui::{create_egui_editor, EguiEditor, EguiEditorState, EguiNiceSettings, NiceEguiApp};
use std::collections::VecDeque;
use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::time::{Duration, Instant};

/// Design size; everything is laid out in these units and scaled to the window.
pub const DW: f32 = 1180.0;
pub const DH: f32 = 760.0;
pub const MIN_SIZE: Vec2 = vec2(900.0, 580.0);

pub fn default_state() -> Arc<EguiEditorState> {
    craft_gui::window::editor_state(vec2(DW, DH), 0.0)
}

pub fn create(params: Arc<SculptParams>, handle: Arc<PatchHandle>, shared: Arc<Shared>, state: Arc<EguiEditorState>) -> Option<EguiEditor<SculptEditor>> {
    let hint = ResizeHint { can_resize: true, can_resize_horizontally: true, can_resize_vertically: true, ..Default::default() };
    let repaint = shared.repaint.clone();
    let extra: Arc<dyn ExtraState> = handle.clone();
    let undo = History::excluding(params.as_ref(), crate::factory::NOT_IN_PRESETS).with_extra(extra.clone());
    let presets = PresetBrowser::new(crate::factory::PLUGIN, env!("CARGO_PKG_VERSION"), crate::factory::FACTORY, crate::factory::NOT_IN_PRESETS)
        .with_extra(extra, Some(crate::factory::factory_state));
    let (spec_tx, spec_rx) = rtrb::RingBuffer::new(16384);
    let overlay = if cfg!(debug_assertions) {
        match std::env::var("FP_SHOT").as_deref() {
            Ok("select") => Overlay::Select,
            Ok("trigger") => Overlay::Trigger,
            Ok("midi") => Overlay::Midi,
            Ok("menu") => Overlay::Menu,
            Ok("guide") => Overlay::Guide,
            _ => Overlay::None,
        }
    } else {
        Overlay::None
    };
    create_egui_editor(
        state,
        repaint,
        EguiNiceSettings::new().with_tile("SoundSculptor").with_resize_hint(hint),
        SculptEditor {
            params,
            handle,
            shared,
            gui: None,
            undo,
            presets,
            pal: Palette::navy(),
            applied: false,
            st: UiState { overlay, env_open: cfg!(debug_assertions) && std::env::var("FP_SHOT").is_ok_and(|v| v == "env"), ..UiState::default() },
            analyzer: Analyzer::default(),
            spec_tx,
            spec_rx,
            last_frame: Instant::now(),
        },
    )
}

/// Design-unit placement inside the window.
#[derive(Clone, Copy)]
pub struct Frame {
    pub origin: Pos2,
    pub s: f32,
}

impl Frame {
    pub fn r(&self, x0: f32, y0: f32, x1: f32, y1: f32) -> Rect {
        Rect::from_min_max(self.origin + vec2(x0, y0) * self.s, self.origin + vec2(x1, y1) * self.s)
    }
}

/// Each module's color.
pub fn kind_color(k: Kind) -> Color32 {
    match k {
        Kind::Time => accents::TEAL,
        Kind::Pitch => accents::VIOLET,
        Kind::Drive => accents::CORAL,
        Kind::Noise => accents::SAND,
        Kind::Reverb => accents::SKY,
        Kind::Filter => accents::GOLD,
        Kind::Flow => accents::MINT,
        Kind::Crush => accents::ORANGE,
        Kind::Volume => accents::PINK,
        Kind::Pan => accents::LIME,
        Kind::Width => accents::PERIWINKLE,
        Kind::Echo => accents::ORCHID,
        Kind::Comp => accents::CREAM,
        Kind::Scope => accents::SLATE,
    }
}

/// Samples per input peak, and how many peaks are kept.
pub const PEAK_CHUNK: usize = 64;
const PEAKS: usize = 8192;

/// Band colors (low, mid, high).
pub const BAND_COLORS: [Color32; 3] = [accents::CORAL, accents::GOLD, accents::TEAL];

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Overlay {
    #[default]
    None,
    Select,
    Trigger,
    Midi,
    Menu,
    Guide,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Tool {
    #[default]
    Pointer,
    Line,
    Arc,
    SCurve,
}

/// What a drag in the wave editor is doing.
#[derive(Clone, Debug, Default)]
pub enum Drag {
    #[default]
    None,
    /// Moving the selected points from where they were.
    Points { start: Vec<(usize, f32, f32)>, from: Pos2 },
    /// Bending the segment that starts at a point.
    Curve { point: usize, start: f32, from: f32 },
    /// Rubber-band selection.
    Select { from: Pos2 },
    /// Scaling the selection with a handle: (which side, start points, box).
    Scale { side: u8, start: Vec<(usize, f32, f32)>, bounds: [f32; 4], from: Pos2 },
    /// Drawing with a pen: the shape's start (x, y) and its current end.
    Pen { x0: f32, y0: f32, x1: f32, y1: f32 },
    /// Painting chance bars.
    Chance,
}

/// Favorite waves, kept across instances (8 per module).
#[derive(Default, Clone, serde::Serialize, serde::Deserialize)]
pub struct Favorites {
    pub waves: std::collections::BTreeMap<String, Vec<Option<Wave>>>,
}

impl Favorites {
    fn path() -> Option<std::path::PathBuf> {
        crate::loader::user_dir("Favorites.json")
    }

    pub fn load() -> Self {
        Self::path().and_then(|p| std::fs::read_to_string(p).ok()).and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
    }

    pub fn save(&self) {
        if let Some(p) = Self::path() {
            if let Some(d) = p.parent() {
                let _ = std::fs::create_dir_all(d);
            }
            if let Ok(t) = serde_json::to_string_pretty(self) {
                let _ = std::fs::write(p, t);
            }
        }
    }

    pub fn slots(&mut self, k: Kind) -> &mut Vec<Option<Wave>> {
        let v = self.waves.entry(k.key().to_string()).or_default();
        v.resize(8, None);
        v
    }
}

/// Settings kept for all instances (snap defaults, scope view).
#[derive(Clone, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct Prefs {
    pub snap: bool,
    pub snap_pitch: bool,
    /// 0 = automatic, 1 = stereo, 2 = combined, 3 = magnitude.
    pub scope_view: u8,
}

impl Default for Prefs {
    fn default() -> Self {
        Self { snap: true, snap_pitch: true, scope_view: 0 }
    }
}

impl Prefs {
    fn path() -> Option<std::path::PathBuf> {
        crate::loader::user_dir("Settings.json")
    }

    pub fn load() -> Self {
        Self::path().and_then(|p| std::fs::read_to_string(p).ok()).and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
    }

    pub fn save(&self) {
        if let Some(p) = Self::path() {
            if let Some(d) = p.parent() {
                let _ = std::fs::create_dir_all(d);
            }
            if let Ok(t) = serde_json::to_string_pretty(self) {
                let _ = std::fs::write(p, t);
            }
        }
    }
}

pub struct UiState {
    pub overlay: Overlay,
    pub tool: Tool,
    pub prefs: Prefs,
    /// Snap overridden by holding Shift.
    pub sel: Vec<usize>,
    pub sel_lane: Option<(Kind, u8, u8)>,
    pub drag: Drag,
    /// The last pen shape's width in grid cells (negative = drawn leftwards) and end height.
    pub pen_cells: i32,
    pub pen_dy: f32,
    /// Where the last pen click put its shape (for repeats).
    pub pen_last: Option<(f32, f32)>,
    pub env_open: bool,
    pub chance_edit: bool,
    pub clipboard: Option<Wave>,
    pub favorites: Favorites,
    pub help: String,
    pub palette_seen: [u64; LANE_SLOTS],
    pub drag_module: Option<(Kind, f32)>,
    pub wave_menu: Option<Pos2>,
    pub point_menu: Option<(usize, Pos2)>,
    /// Recent plugin input and output frames (for the vectorscope).
    pub frames: VecDeque<[f32; 4]>,
    /// Input peaks of [`PEAK_CHUNK`]-sample chunks, about 11 s at 48 kHz (the Time display).
    pub peaks: VecDeque<f32>,
    peak_acc: f32,
    peak_n: usize,
    pub gr: [f32; 3],
    pub drive_peak: f32,
    pub transients_seen: u32,
    pub flash: f32,
}

impl Default for UiState {
    fn default() -> Self {
        Self {
            overlay: Overlay::None,
            tool: Tool::Pointer,
            prefs: Prefs::load(),
            sel: Vec::new(),
            sel_lane: None,
            drag: Drag::None,
            pen_cells: 1,
            pen_dy: -0.5,
            pen_last: None,
            env_open: false,
            chance_edit: false,
            clipboard: None,
            favorites: Favorites::load(),
            help: String::new(),
            palette_seen: [0; LANE_SLOTS],
            drag_module: None,
            wave_menu: None,
            point_menu: None,
            frames: VecDeque::with_capacity(4096),
            peaks: VecDeque::with_capacity(PEAKS),
            peak_acc: 0.0,
            peak_n: 0,
            gr: [0.0; 3],
            drive_peak: 0.0,
            transients_seen: 0,
            flash: 0.0,
        }
    }
}

pub struct SculptEditor {
    pub params: Arc<SculptParams>,
    pub handle: Arc<PatchHandle>,
    pub shared: Arc<Shared>,
    gui: Option<GuiContext>,
    pub undo: History,
    pub presets: PresetBrowser,
    pub pal: Palette,
    applied: bool,
    pub st: UiState,
    pub analyzer: Analyzer,
    spec_tx: rtrb::Producer<f32>,
    spec_rx: rtrb::Consumer<f32>,
    last_frame: Instant,
}

impl NiceEguiApp for SculptEditor {
    fn build(&mut self, _egui_ctx: egui::Context, nice_gui_ctx: GuiContext, _frame: &mut nice_plug_egui::Frame) -> Result<(), nice_plug_egui::baseview::HandlerError> {
        self.gui = Some(nice_gui_ctx);
        Ok(())
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut nice_plug_egui::Frame) {
        let Some(gui) = self.gui.clone() else { return };
        let now = Instant::now();
        let dt = now.duration_since(self.last_frame).as_secs_f32().min(0.1);
        self.last_frame = now;
        if !self.applied {
            theme::apply(ui.ctx(), &self.pal);
            self.presets.set_colors(PresetColors { text: self.pal.text, dim: self.pal.muted, accent: self.pal.accent });
            self.applied = true;
        }
        self.read_audio(dt);

        let mut p = self.handle.snapshot();
        let before = p.clone();
        self.sync_palette_loads(&mut p);
        let display = &self.shared.display;
        display.selected.store(p.selected.map_or(255, |k| k.index() as u32), Ordering::Relaxed);
        if let Some(k) = p.selected {
            let m = p.module(k);
            let band = if m.split_lo > 0.0 || m.split_hi > 0.0 { m.band } else { 1 };
            display.selected_band.store(band as u32, Ordering::Relaxed);
        }
        self.st.help.clear();

        ResizableWindow::new("soundsculptor").min_size(MIN_SIZE).show(ui, |ui| {
            let full = ui.max_rect();
            paint_background(ui, full, &self.pal);
            let s = (full.width() / DW).min(full.height() / DH);
            let origin = full.center() - vec2(DW, DH) * s * 0.5;
            let f = Frame { origin, s };

            chain::top_bar(self, ui, f, &gui, &mut p);
            chain::module_bar(self, ui, f, &mut p);
            match p.selected {
                Some(k) if k.is_tool() => settings::tool_panel(self, ui, f, &gui, &mut p, k),
                Some(k) => panels::module_panel(self, ui, f, &gui, &mut p, k),
                None => {
                    if self.st.overlay == Overlay::None {
                        self.st.overlay = Overlay::Select;
                    }
                }
            }
            overlays::show(self, ui, f, &gui, &mut p);
            self.help_bar(ui, f);

            let (interacted, busy) = ui.input(|i| {
                (
                    i.pointer.any_released() || i.smooth_scroll_delta != egui::Vec2::ZERO || i.events.iter().any(|e| matches!(e, egui::Event::Key { .. })),
                    i.pointer.any_down(),
                )
            });
            if p != before {
                self.handle.set(p.clone());
            }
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

impl SculptEditor {
    /// Sets the help bar text when `resp` is hovered.
    pub fn hint(&mut self, resp: &Response, text: &str) {
        if resp.hovered() && self.st.help.is_empty() {
            self.st.help = text.to_string();
        }
    }

    pub fn hint_rect(&mut self, ui: &Ui, rect: Rect, text: &str) {
        if self.st.help.is_empty() && ui.rect_contains_pointer(rect) {
            self.st.help = text.to_string();
        }
    }

    fn help_bar(&mut self, ui: &mut Ui, f: Frame) {
        let r = f.r(12.0, 720.0, DW - 12.0, 752.0);
        let painter = ui.painter();
        painter.rect_filled(r, egui::CornerRadius::same((6.0 * f.s) as u8), self.pal.panel);
        let text = if self.st.help.is_empty() { "Hover over a control to see what it does." } else { self.st.help.as_str() };
        painter.text(pos2(r.left() + 12.0 * f.s, r.center().y), Align2::LEFT_CENTER, text, FontId::proportional(11.5 * f.s), if self.st.help.is_empty() { self.pal.faint } else { self.pal.text });
        let lat = self.shared.display.latency.load(Ordering::Relaxed);
        let sr = self.shared.display.sample_rate.load(Ordering::Relaxed).max(1.0);
        if lat > 0 {
            painter.text(pos2(r.right() - 12.0 * f.s, r.center().y), Align2::RIGHT_CENTER, format!("Latency {:.1} ms", lat as f32 / sr * 1000.0), FontId::proportional(10.5 * f.s), self.pal.faint);
        }
    }

    /// Drains the audio stream (spectrum, vectorscope) and meter values.
    fn read_audio(&mut self, dt: f32) {
        if let Ok(mut guard) = self.shared.stream.lock() {
            if let Some(rx) = guard.as_mut() {
                while let Ok(fr) = rx.pop() {
                    let _ = self.spec_tx.push(0.5 * (fr[0] + fr[1]));
                    if self.st.frames.len() >= 4096 {
                        self.st.frames.pop_front();
                    }
                    self.st.frames.push_back(fr);
                    self.st.peak_acc = self.st.peak_acc.max(fr[0].abs()).max(fr[1].abs());
                    self.st.peak_n += 1;
                    if self.st.peak_n >= PEAK_CHUNK {
                        if self.st.peaks.len() >= PEAKS {
                            self.st.peaks.pop_front();
                        }
                        self.st.peaks.push_back(self.st.peak_acc);
                        self.st.peak_acc = 0.0;
                        self.st.peak_n = 0;
                    }
                }
            }
        }
        self.analyzer.feed(&mut self.spec_rx);
        let sr = self.shared.display.sample_rate.load(Ordering::Relaxed);
        self.analyzer.update(&AnalysisSettings { resolution: 4096, speed: 2, tilt: 4.5, freeze: false }, sr, dt);
        let d = &self.shared.display;
        for b in 0..3 {
            let g = d.gr[b].swap(0.0, Ordering::Relaxed);
            self.st.gr[b] = if g > self.st.gr[b] { g } else { (self.st.gr[b] - 40.0 * dt).max(g) };
        }
        let pk = d.drive_peak.swap(0.0, Ordering::Relaxed);
        self.st.drive_peak = if pk > self.st.drive_peak { pk } else { (self.st.drive_peak - 1.5 * dt).max(pk) };
        let t = d.transients.load(Ordering::Relaxed);
        if t != self.st.transients_seen {
            self.st.transients_seen = t;
            self.st.flash = 1.0;
        } else {
            self.st.flash = (self.st.flash - 6.0 * dt).max(0.0);
        }
    }

    /// Copies palette waves the audio thread loaded (MIDI, automation) into the patch.
    fn sync_palette_loads(&mut self, p: &mut Patch) {
        for k in Kind::ALL {
            for b in 0..3 {
                for l in 0..2 {
                    let slot = lane_slot(k.index(), b, l);
                    let v = self.shared.display.palette_loads[slot].load(Ordering::Relaxed);
                    if v != self.st.palette_seen[slot] {
                        self.st.palette_seen[slot] = v;
                        let pi = (v & 0xff) as usize;
                        if let Some(Some(w)) = p.palette.get(pi).map(|s| s.as_ref().map(|s| s.wave.clone())) {
                            if let Some(lane) = p.module_mut(k).bands[b].lanes.get_mut(l) {
                                lane.wave = w;
                            }
                        }
                    }
                }
            }
        }
    }
}
