//! The EraVerb editor: one wide row of controls (mix and pre-delay, the decay hero knob under the
//! envelope display, then the Damping / Shape / Diffusion / Modulation / EQ / Ducking groups) and
//! a bottom bar with the mode menu, the era color switch and the presets. Everything scales with
//! the window; the theme follows the era or is a plain light or dark one.

use crate::params::{EraVerbParams, Era, Mode};
use crate::Shared;
use craft_gui::history::History as UndoHistory;
use craft_gui::presets::{PresetBrowser, PresetColors};
use egui::{pos2, vec2, Align, Align2, CornerRadius, FontId, Layout, Mesh, Pos2, Rect, Sense, Shape, Stroke, StrokeKind, Ui, UiBuilder, Vec2};
use folkvang_dsp::vintage::{self, modes};
use folkvang_kit::theme::{self, with_alpha, Palette, ThemeChoice};
use folkvang_kit::widgets::{self, Knob};
use nice_plug::context::gui::GuiContext;
use nice_plug::prelude::*;
use nice_plug_egui::resizable_window::ResizableWindow;
use nice_plug_egui::{create_egui_editor, EguiEditor, EguiEditorState, EguiNiceSettings, NiceEguiApp};
use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::time::{Duration, Instant};

/// Design size; everything is laid out in these units and scaled to the window.
const DW: f32 = 1040.0;
const DH: f32 = 430.0;
pub const MIN_SIZE: Vec2 = vec2(780.0, 323.0);

pub fn default_state() -> Arc<EguiEditorState> {
    craft_gui::window::editor_state(vec2(DW, DH), 0.0)
}

pub fn create(params: Arc<EraVerbParams>, shared: Arc<Shared>, state: Arc<EguiEditorState>) -> Option<EguiEditor<EraVerbEditor>> {
    let mut hint = ResizeHint::default();
    hint.can_resize = true;
    hint.can_resize_horizontally = true;
    hint.can_resize_vertically = true;
    let repaint = shared.repaint.clone();
    let undo = UndoHistory::excluding(params.as_ref(), crate::factory::NOT_IN_PRESETS);
    let theme = initial_theme(&params);
    create_egui_editor(
        state,
        repaint,
        EguiNiceSettings::new().with_tile("EraVerb").with_resize_hint(hint),
        EraVerbEditor {
            params,
            shared,
            gui: None,
            undo,
            presets: PresetBrowser::new(crate::factory::PLUGIN, env!("CARGO_PKG_VERSION"), crate::factory::FACTORY, crate::factory::NOT_IN_PRESETS),
            theme,
            applied: None,
            // Debug builds: FP_SHOT=modes opens the mode menu, for screenshots
            mode_menu: cfg!(debug_assertions) && std::env::var("FP_SHOT").is_ok_and(|v| v == "modes"),
            wet_db: -90.0,
            duck_db: 0.0,
            last_frame: Instant::now(),
        },
    )
}

/// The file remembering the last theme chosen in any instance.
fn theme_file() -> Option<std::path::PathBuf> {
    crate::factory::PLUGIN.dir().map(|d| d.join("Theme.txt"))
}

fn initial_theme(params: &EraVerbParams) -> ThemeChoice {
    if cfg!(debug_assertions) {
        if let Ok(t) = std::env::var("FP_THEME") {
            return ThemeChoice::from_key(&t);
        }
    }
    let own = params.theme.read().map(|t| t.clone()).unwrap_or_default();
    if !own.is_empty() {
        return ThemeChoice::from_key(&own);
    }
    theme_file().and_then(|f| std::fs::read_to_string(f).ok()).map_or(ThemeChoice::Era, |t| ThemeChoice::from_key(t.trim()))
}

pub struct EraVerbEditor {
    params: Arc<EraVerbParams>,
    shared: Arc<Shared>,
    gui: Option<GuiContext>,
    undo: UndoHistory,
    presets: PresetBrowser,
    theme: ThemeChoice,
    applied: Option<Palette>,
    mode_menu: bool,
    wet_db: f32,
    /// Displayed ducking gain reduction, dB (positive).
    duck_db: f32,
    last_frame: Instant,
}

/// Design-unit placement inside the window.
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
    pub const MIX: &str = "Dry/wet balance (equal power). 0 % is the untouched input; 100 % is reverb only";
    pub const PREDELAY: &str = "Delay before the reverb starts (0 to 500 ms): separates the source from its space";
    pub const DECAY: &str = "Reverb time (RT60): how long the tail takes to fall by 60 dB";
    pub const DECAY_NONLIN: &str = "Not used in Nonlinear mode: Size sets the burst length";
    pub const HIGH_FREQ: &str = "Frequency above which High Shelf shortens the decay";
    pub const HIGH_SHELF: &str = "How much faster the highs decay than the mids (0 dB = no extra damping)";
    pub const BASS_FREQ: &str = "Crossover between the lows and the mids for Bass Mult";
    pub const BASS_MULT: &str = "Decay time of the lows relative to Decay: 2x rings twice as long, 0.5x half as long";
    pub const SIZE: &str = "Size of the space: scales every delay in the network. Large sizes can give audible echoes in some modes";
    pub const SIZE_NONLIN: &str = "Length of the nonlinear burst";
    pub const ATTACK: &str = "How the reverb builds up: low = immediate, high = a slow swell (more distant)";
    pub const ATTACK_AMBIENCE: &str = "Balance of early reflections (low) and late tail (high)";
    pub const ATTACK_NONLIN: &str = "Burst shape: truncated (low), gated (middle), reverse (high)";
    pub const EARLY: &str = "Density of the early echoes (diffusion of the input)";
    pub const LATE: &str = "Density of the tail (diffusion inside the network)";
    pub const RATE: &str = "Speed of the internal modulation";
    pub const DEPTH: &str = "Amount of internal modulation: chorus, wandering delays or tape drift, depending on the mode";
    pub const HIGH_CUT: &str = "Low pass filter on the reverb output";
    pub const LOW_CUT: &str = "High pass filter on the reverb output";
    pub const DUCKING: &str = "Lowers the reverb while the input plays, so the tail fills the gaps (up to 30 dB)";
    pub const DUCK_RELEASE: &str = "How fast the reverb comes back after the input stops";
    pub const OUTPUT: &str = "Level of the reverb signal, -24 to +12 dB (the dry signal is not changed)";
    pub const COLORS: [&str; 3] = [
        "1970s: reduced bandwidth, 12-bit converters, stepped modulation and an aperture filter",
        "1980s: full bandwidth but darker, 16-bit grain and noisy modulation",
        "Now: full bandwidth, clean modulation, no artifacts",
    ];
    pub const THEMES: [&str; 3] = ["Colors follow the era setting", "Light theme", "Dark theme"];
}

impl NiceEguiApp for EraVerbEditor {
    fn build(
        &mut self,
        _egui_ctx: egui::Context,
        nice_gui_ctx: GuiContext,
        _frame: &mut nice_plug_egui::Frame,
    ) -> Result<(), nice_plug_egui::baseview::HandlerError> {
        self.gui = Some(nice_gui_ctx);
        Ok(())
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut nice_plug_egui::Frame) {
        let Some(gui) = self.gui.clone() else { return };
        let now = Instant::now();
        let dt = now.duration_since(self.last_frame).as_secs_f32().min(0.1);
        self.last_frame = now;
        let wet = 20.0 * (self.shared.wet_rms.load(Ordering::Relaxed) + 1e-9).log10();
        // Meter ballistics: fast up, slow down
        self.wet_db = if wet > self.wet_db { wet } else { (self.wet_db - 20.0 * dt).max(wet) };
        // Gain reduction: the largest value since the last frame, falling back at 40 dB/s
        let gr = self.shared.duck_db.swap(0.0, Ordering::Relaxed);
        self.duck_db = if gr > self.duck_db { gr } else { (self.duck_db - 40.0 * dt).max(gr) };

        let params = self.params.clone();
        let pal = Palette::new(self.theme, params.color.value().theme());
        if self.applied != Some(pal) {
            theme::apply(ui.ctx(), &pal);
            self.presets.set_colors(PresetColors { text: pal.text, dim: pal.muted, accent: pal.accent });
            self.applied = Some(pal);
        }

        ResizableWindow::new("eraverb").min_size(MIN_SIZE).show(ui, |ui| {
            let full = ui.max_rect();
            paint_background(ui, full, &pal);
            let s = (full.width() / DW).min(full.height() / DH);
            let origin = full.center() - vec2(DW, DH) * s * 0.5;
            let f = Frame { origin, s };

            self.top_bar(ui, f, &gui, &pal);
            self.body(ui, f, &gui, &pal);
            self.bottom_bar(ui, f, &gui, &pal);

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

        if self.wet_db > -80.0 || self.duck_db > 0.0 || self.undo.is_pending() {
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

impl EraVerbEditor {
    fn set_theme(&mut self, choice: ThemeChoice) {
        self.theme = choice;
        if let Ok(mut t) = self.params.theme.write() {
            *t = choice.key().to_string();
        }
        if let Some(file) = theme_file() {
            if let Some(dir) = file.parent() {
                let _ = std::fs::create_dir_all(dir);
            }
            let _ = std::fs::write(file, choice.key());
        }
    }

    fn top_bar(&mut self, ui: &mut Ui, f: Frame, gui: &GuiContext, pal: &Palette) {
        let s = f.s;
        let painter = ui.painter();
        let mark = f.r(16.0, 11.0, 58.0, 53.0);
        folkvang_kit::mark::draw_mark(ui.ctx(), painter, mark);
        folkvang_kit::mark::draw_wordmark(ui.ctx(), painter, f.r(67.0, 11.0, 300.0, 22.0).left_center(), 10.0 * s, pal.muted);
        let title = f.r(64.0, 22.0, 400.0, 56.0);
        let era = painter.text(title.left_center(), Align2::LEFT_CENTER, "Era", FontId::proportional(30.0 * s), pal.accent);
        painter.text(pos2(era.right(), title.center().y), Align2::LEFT_CENTER, "Verb", FontId::proportional(30.0 * s), pal.text);

        // Undo, redo, A/B and the theme
        let y0 = 20.0;
        let y1 = 44.0;
        if widgets::button(ui, f.r(560.0, y0, 616.0, y1), "undo", "Undo", false, self.undo.can_undo(), pal, s).on_hover_text("Undo the last change").clicked() {
            self.undo.undo(gui);
        }
        if widgets::button(ui, f.r(622.0, y0, 678.0, y1), "redo", "Redo", false, self.undo.can_redo(), pal, s).on_hover_text("Redo").clicked() {
            self.undo.redo(gui);
        }
        let ab = if self.undo.active_ab == 0 { "A/B: A" } else { "A/B: B" };
        if widgets::button(ui, f.r(684.0, y0, 754.0, y1), "ab", ab, self.undo.active_ab == 1, true, pal, s)
            .on_hover_text("Switch between two settings to compare them")
            .clicked()
        {
            self.undo.toggle_ab(gui);
        }
        ui.painter().text(f.r(790.0, y0, 840.0, y1).right_center(), Align2::RIGHT_CENTER, "THEME", FontId::proportional(11.0 * s), pal.muted);
        let names: Vec<&str> = ThemeChoice::ALL.iter().map(|t| t.name()).collect();
        let current = ThemeChoice::ALL.iter().position(|&t| t == self.theme).unwrap_or(0);
        if let Some(i) = widgets::segmented(ui, f.r(848.0, y0, 1022.0, y1), "theme", &names, &tips::THEMES, current, pal.accent, pal, s) {
            self.set_theme(ThemeChoice::ALL[i]);
        }
    }

    fn body(&mut self, ui: &mut Ui, f: Frame, gui: &GuiContext, pal: &Palette) {
        let s = f.s;
        let setter = gui.param_setter();
        let p = self.params.clone();
        let mode = p.mode.value();
        let nonlin = mode == Mode::Nonlinear;
        let def = &modes::MODES[mode.to_index()];
        let (top, bottom) = (64.0, 360.0);

        // Mix, pre-delay and output
        let third = (bottom - top) / 3.0;
        let row = |k: f32| f.r(16.0, top + k * third + 2.0, 112.0, top + (k + 1.0) * third - 2.0);
        Knob::new(&p.mix, &setter, "MIX", pal).scale(s).tip(tips::MIX).show_at(ui, row(0.0));
        Knob::new(&p.predelay, &setter, "PREDELAY", pal).scale(s).tip(tips::PREDELAY).show_at(ui, row(1.0));
        Knob::new(&p.output, &setter, "OUTPUT", pal).scale(s).bipolar_at(24.0 / 36.0).tip(tips::OUTPUT).show_at(ui, row(2.0));

        // Envelope display above the decay knob
        let display = f.r(124.0, top, 314.0, 150.0);
        self.envelope(ui, display, pal, s);
        Knob::new(&p.decay, &setter, "DECAY", pal)
            .scale(s)
            .hero()
            .enabled(!nonlin)
            .tip(if nonlin { tips::DECAY_NONLIN } else { tips::DECAY })
            .show_at(ui, f.r(120.0, 156.0, 318.0, bottom));

        // The groups
        let groups: [(&str, f32, f32); 6] = [
            ("DAMPING", 328.0, 512.0),
            ("SHAPE", 522.0, 614.0),
            ("DIFFUSION", 624.0, 716.0),
            ("MOD", 726.0, 818.0),
            ("EQ", 828.0, 920.0),
            ("DUCKING", 930.0, 1022.0),
        ];
        let mut inner = [Rect::NOTHING; 6];
        for (k, (title, x0, x1)) in groups.iter().enumerate() {
            inner[k] = widgets::group(ui, f.r(*x0, top, *x1, bottom), title, pal.groups[k], pal, s);
        }
        let cells = |r: Rect, cols: usize| -> Vec<Rect> {
            let w = r.width() / cols as f32;
            let h = r.height() / 2.0;
            (0..2)
                .flat_map(|row| (0..cols).map(move |col| (row, col)))
                .map(|(row, col)| Rect::from_min_size(pos2(r.left() + col as f32 * w, r.top() + row as f32 * h), vec2(w, h)).shrink2(vec2(6.0 * s, 5.0 * s)))
                .collect()
        };
        let c = pal.groups;
        let d = cells(inner[0], 2);
        Knob::new(&p.high_freq, &setter, "High Freq", pal).scale(s).color(c[0]).tip(tips::HIGH_FREQ).enabled(!nonlin).show_at(ui, d[0]);
        Knob::new(&p.high_shelf, &setter, "High Shelf", pal).scale(s).color(c[0]).tip(tips::HIGH_SHELF).enabled(!nonlin).show_at(ui, d[1]);
        Knob::new(&p.bass_xover, &setter, "Bass Freq", pal).scale(s).color(c[0]).tip(tips::BASS_FREQ).enabled(!nonlin).show_at(ui, d[2]);
        Knob::new(&p.bass_mult, &setter, "Bass Mult", pal).scale(s).color(c[0]).tip(tips::BASS_MULT).enabled(!nonlin).show_at(ui, d[3]);

        let shape = cells(inner[1], 1);
        let attack_tip = match (nonlin, def.early) {
            (true, _) => tips::ATTACK_NONLIN,
            (false, modes::Early::Wandering) => tips::ATTACK_AMBIENCE,
            _ => tips::ATTACK,
        };
        Knob::new(&p.size, &setter, "Size", pal).scale(s).color(c[1]).tip(if nonlin { tips::SIZE_NONLIN } else { tips::SIZE }).show_at(ui, shape[0]);
        Knob::new(&p.attack, &setter, "Attack", pal).scale(s).color(c[1]).tip(attack_tip).show_at(ui, shape[1]);

        let diff = cells(inner[2], 1);
        Knob::new(&p.early, &setter, "Early", pal).scale(s).color(c[2]).tip(tips::EARLY).show_at(ui, diff[0]);
        Knob::new(&p.late, &setter, "Late", pal).scale(s).color(c[2]).tip(tips::LATE).show_at(ui, diff[1]);

        let m = cells(inner[3], 1);
        Knob::new(&p.mod_rate, &setter, "Rate", pal).scale(s).color(c[3]).tip(tips::RATE).enabled(!nonlin).show_at(ui, m[0]);
        Knob::new(&p.mod_depth, &setter, "Depth", pal).scale(s).color(c[3]).tip(tips::DEPTH).enabled(!nonlin).show_at(ui, m[1]);

        let eq = cells(inner[4], 1);
        Knob::new(&p.high_cut, &setter, "High Cut", pal).scale(s).color(c[4]).tip(tips::HIGH_CUT).show_at(ui, eq[0]);
        Knob::new(&p.low_cut, &setter, "Low Cut", pal).scale(s).color(c[4]).tip(tips::LOW_CUT).show_at(ui, eq[1]);

        // Ducking, with its gain reduction under the knobs
        let gr_h = 26.0 * s;
        let knobs = Rect::from_min_max(inner[5].min, pos2(inner[5].right(), inner[5].bottom() - gr_h));
        let duck = cells(knobs, 1);
        Knob::new(&p.ducking, &setter, "Amount", pal).scale(s).color(c[5]).tip(tips::DUCKING).show_at(ui, duck[0]);
        Knob::new(&p.duck_release, &setter, "Release", pal).scale(s).color(c[5]).tip(tips::DUCK_RELEASE).show_at(ui, duck[1]);
        let gr = Rect::from_min_max(pos2(inner[5].left() + 10.0 * s, knobs.bottom()), pos2(inner[5].right() - 10.0 * s, inner[5].bottom() - 8.0 * s));
        self.gain_reduction(ui, gr, p.ducking.value() > 0.0, c[5], pal, s);
    }

    /// The ducker's gain reduction: a bar filling from the left over 0 to 30 dB, and its value.
    fn gain_reduction(&self, ui: &Ui, rect: Rect, active: bool, color: egui::Color32, pal: &Palette, s: f32) {
        let painter = ui.painter();
        let font = FontId::proportional(9.5 * s);
        let text_color = if active { pal.muted } else { pal.faint };
        painter.text(rect.left_top(), Align2::LEFT_TOP, "GR", font.clone(), text_color);
        let value = if active && self.duck_db >= 0.05 { format!("-{:.1} dB", self.duck_db) } else { "0.0 dB".to_string() };
        painter.text(rect.right_top(), Align2::RIGHT_TOP, value, font, if active && self.duck_db >= 0.05 { pal.text } else { text_color });
        let bar = Rect::from_min_max(pos2(rect.left(), rect.bottom() - 5.0 * s), rect.max);
        painter.rect_filled(bar, CornerRadius::same(2), pal.track);
        let norm = if active { (self.duck_db / 30.0).clamp(0.0, 1.0) } else { 0.0 };
        if norm > 0.0 {
            let fill = Rect::from_min_max(bar.min, pos2(bar.left() + norm * bar.width(), bar.bottom()));
            painter.rect_filled(fill, CornerRadius::same(2), color);
        }
        // Ticks at 10 and 20 dB
        for k in [1.0, 2.0] {
            let x = bar.left() + bar.width() * k / 3.0;
            painter.vline(x, bar.y_range(), Stroke::new(1.0, with_alpha(pal.panel, 0.9)));
        }
        ui.interact(rect, ui.scope_id().with("duck_gr"), Sense::hover())
            .on_hover_text("Gain reduction: how far Ducking is lowering the reverb right now (up to 30 dB)");
    }

    /// The reverb's envelope over time for the current settings, plus the live wet level.
    fn envelope(&self, ui: &Ui, rect: Rect, pal: &Palette, s: f32) {
        let painter = ui.painter_at(rect.expand(1.0));
        let rounding = CornerRadius::same((8.0 * s) as u8);
        painter.rect_filled(rect, rounding, pal.display);
        painter.rect_stroke(rect, rounding, Stroke::new(1.0, pal.border), StrokeKind::Inside);
        let settings = crate::settings(&self.params, 0);
        let span = vintage::envelope_span(&settings);
        let meter_w = 8.0 * s;
        let plot = Rect::from_min_max(rect.min + vec2(8.0 * s, 18.0 * s), rect.max - vec2(14.0 * s + meter_w, 14.0 * s));
        let floor = -60.0;
        let to_screen = |t: f32, db: f32| pos2(plot.left() + t / span * plot.width(), plot.top() + (db / floor).clamp(0.0, 1.0) * plot.height());

        // Grid: a line per second (or per 100 ms on short spans)
        let step = if span > 6.0 { 2.0 } else if span > 1.5 { 1.0 } else { 0.1 };
        let mut t = step;
        while t < span {
            let x = to_screen(t, 0.0).x;
            painter.vline(x, plot.y_range(), Stroke::new(1.0, with_alpha(pal.border, 0.7)));
            t += step;
        }
        for db in [-20.0, -40.0] {
            painter.hline(plot.x_range(), to_screen(0.0, db).y, Stroke::new(1.0, with_alpha(pal.border, 0.5)));
        }

        // The curve, filled underneath
        let n = 120;
        let points: Vec<Pos2> = (0..=n)
            .map(|i| {
                let t = span * i as f32 / n as f32;
                to_screen(t, vintage::envelope_db(&settings, t).max(floor))
            })
            .collect();
        let accent = pal.accent;
        let base = plot.bottom();
        for w in points.windows(2) {
            let mut mesh = Mesh::default();
            let fill = with_alpha(accent, 0.22);
            mesh.colored_vertex(w[0], fill);
            mesh.colored_vertex(w[1], fill);
            mesh.colored_vertex(pos2(w[1].x, base), with_alpha(accent, 0.02));
            mesh.colored_vertex(pos2(w[0].x, base), with_alpha(accent, 0.02));
            mesh.add_triangle(0, 1, 2);
            mesh.add_triangle(0, 2, 3);
            painter.add(Shape::mesh(mesh));
        }
        painter.add(Shape::line(points, Stroke::new(2.0 * s, accent)));

        // Captions
        let mode = self.params.mode.value();
        let small = FontId::proportional(10.5 * s);
        painter.text(rect.left_top() + vec2(8.0 * s, 4.0 * s), Align2::LEFT_TOP, modes::MODES[mode.to_index()].name, small.clone(), pal.text);
        let length = if mode == Mode::Nonlinear {
            format!("{:.0} ms", modes::size_scale(&modes::MODES[mode.to_index()], settings.size) * 1000.0)
        } else {
            self.params.decay.to_string()
        };
        painter.text(pos2(plot.right(), rect.top() + 4.0 * s), Align2::RIGHT_TOP, length, small.clone(), pal.muted);
        let span_text = if span >= 1.0 { format!("{span:.1} s") } else { format!("{:.0} ms", span * 1000.0) };
        painter.text(pos2(plot.right(), rect.bottom() - 2.0 * s), Align2::RIGHT_BOTTOM, span_text, FontId::proportional(9.0 * s), pal.faint);
        painter.text(pos2(plot.left(), rect.bottom() - 2.0 * s), Align2::LEFT_BOTTOM, "0", FontId::proportional(9.0 * s), pal.faint);

        // Live wet level
        let meter = Rect::from_min_max(pos2(rect.right() - 8.0 * s - meter_w, plot.top()), pos2(rect.right() - 8.0 * s, plot.bottom()));
        painter.rect_filled(meter, CornerRadius::same(2), pal.track);
        let norm = ((self.wet_db + 60.0) / 60.0).clamp(0.0, 1.0);
        if norm > 0.0 {
            let fill = Rect::from_min_max(pos2(meter.left(), meter.bottom() - norm * meter.height()), meter.max);
            painter.rect_filled(fill, CornerRadius::same(2), with_alpha(accent, 0.8));
        }
    }

    fn bottom_bar(&mut self, ui: &mut Ui, f: Frame, gui: &GuiContext, pal: &Palette) {
        let s = f.s;
        let setter = gui.param_setter();
        let p = self.params.clone();
        let (y0, y1) = (378.0, 412.0);
        let label = |ui: &Ui, x: f32, text: &str| {
            ui.painter().text(f.r(x, y0, x + 10.0, y1).left_center(), Align2::LEFT_CENTER, text, FontId::proportional(13.0 * s), pal.muted);
        };

        // Mode menu
        label(ui, 18.0, "MODE");
        let mode = p.mode.value();
        let button = f.r(74.0, y0, 300.0, y1);
        let resp = ui.interact(button, ui.scope_id().with("mode_button"), Sense::click());
        let rounding = CornerRadius::same((6.0 * s) as u8);
        let fill = if resp.hovered() || self.mode_menu { theme::mix(pal.panel_hi, pal.accent, 0.12) } else { pal.panel_hi };
        ui.painter().rect_filled(button, rounding, fill);
        ui.painter().rect_stroke(button, rounding, Stroke::new(1.0, if self.mode_menu { pal.accent } else { pal.border }), StrokeKind::Inside);
        ui.painter().text(button.left_center() + vec2(10.0 * s, 0.0), Align2::LEFT_CENTER, Mode::variants()[mode.to_index()], FontId::proportional(15.0 * s), pal.accent);
        // Menu arrow (opens upward)
        let c = button.right_center() - vec2(16.0 * s, 0.0);
        let a = 5.0 * s;
        ui.painter().add(Shape::convex_polygon(vec![c + vec2(-a, a * 0.5), c + vec2(a, a * 0.5), c + vec2(0.0, -a * 0.6)], pal.muted, Stroke::NONE));
        let resp = resp.on_hover_text(modes::MODES[mode.to_index()].tip);
        if resp.clicked() {
            self.mode_menu = !self.mode_menu;
        }
        if self.mode_menu {
            self.mode_popup(ui, button, &setter, pal);
        }

        // Era color
        label(ui, 330.0, "COLOR");
        let current = p.color.value().to_index();
        if let Some(i) = widgets::segmented(ui, f.r(392.0, y0, 612.0, y1), "color", &["1970s", "1980s", "Now"], &tips::COLORS, current, pal.accent, pal, s) {
            widgets::set(&setter, &p.color, Era::from_index(i));
            self.undo.touch();
        }

        // Presets
        label(ui, 650.0, "PRESETS");
        let area = f.r(730.0, y0, 1022.0, y1);
        let mut child = ui.new_child(UiBuilder::new().max_rect(area).layout(Layout::left_to_right(Align::Center)));
        if self.presets.ui(&mut child, gui, p.as_ref()).loaded {
            self.undo.touch();
        }
    }

    /// The mode menu: one column per family group, with each mode's description on hover.
    fn mode_popup(&mut self, ui: &mut Ui, button: Rect, setter: &ParamSetter, pal: &Palette) {
        let columns: [&[usize]; 4] = [&[0], &[1, 2], &[3, 4], &[5, 6]];
        let current = self.params.mode.value().to_index();
        let mut chosen = None;
        let area = egui::Area::new(ui.scope_id().with("mode_menu"))
            .order(egui::Order::Foreground)
            .pivot(Align2::LEFT_BOTTOM)
            .fixed_pos(button.left_top() - vec2(0.0, 6.0))
            .show(ui.ctx(), |ui| {
                egui::Frame::popup(ui.style()).fill(pal.panel).stroke(Stroke::new(1.0, pal.border)).show(ui, |ui| {
                    ui.horizontal_top(|ui| {
                        for families in columns {
                            ui.vertical(|ui| {
                                ui.set_width(150.0);
                                for &fi in families {
                                    let (family, list) = modes::FAMILIES[fi];
                                    ui.label(egui::RichText::new(family.to_uppercase()).size(10.5).color(pal.muted));
                                    for &m in list {
                                        let def = &modes::MODES[m];
                                        let text = egui::RichText::new(def.name).color(if m == current { pal.accent } else { pal.text });
                                        if ui.selectable_label(m == current, text).on_hover_text(def.tip).clicked() {
                                            chosen = Some(m);
                                        }
                                    }
                                    ui.add_space(6.0);
                                }
                            });
                        }
                    });
                });
            });
        if let Some(m) = chosen {
            widgets::set(setter, &self.params.mode, Mode::from_index(m));
            self.undo.touch();
            self.mode_menu = false;
        }
        let menu = area.response.rect;
        let clicked_outside = ui.input(|i| i.pointer.any_pressed()) && ui.input(|i| i.pointer.interact_pos()).is_some_and(|p| !menu.contains(p) && !button.contains(p));
        if clicked_outside || ui.input(|i| i.key_pressed(egui::Key::Escape)) {
            self.mode_menu = false;
        }
    }
}
