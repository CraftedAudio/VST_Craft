//! The pitch editing graph: the waveform overview, the timeline ruler, the piano roll and the
//! pitch editor.
//!
//! The editor shows the detected pitch (orange), the correction (green) and the notes (light
//! blocks; selected ones orange, ones with natural vibrato red). The graphic tools:
//!
//! - **Note**: click a note to select it (Shift adds), drag across empty space to select
//!   several, drag selected notes up or down to other notes of the grid. At the border between
//!   two touching notes the pointer trims.
//! - **Zoom**: drag a box to zoom in, click to zoom in around a point, Alt+click to step back.
//! - **Slice**: click a note to cut it in two; drag across it to cut a piece out.
//! - **Merge**: click a note to join it to the next one (it takes the next note's target); with
//!   several selected, clicking one brings the whole selection to its target.
//! - **Pencil**: draw a correction curve freehand.
//! - **Curve**: drag the selected notes up or down smoothly (not to the grid); grabbed near an
//!   end, only that end moves, slanting the note into a slide.
//! - **Line**: click points, double-click to finish: straight correction lines.
//! - **Hand**: drag to move around.
//!
//! Ctrl selects Zoom for the moment, Alt zooms out, Ctrl+Alt is the Hand; right-click picks a
//! tool. The wheel scrolls (Shift: sideways), Ctrl+wheel zooms time, Alt+wheel zooms pitch.

use super::{BPitchEditor, Tool};
use crate::doc::TuneDoc;
use crate::engine::Published;
use crate::params::TimeDisplay;
use breakers_kit::Panel;
use breakers_pitch::look::{self, AMBER, CORRECTED, DETECTED, DIM, INK, SCREEN_LINE, SCREEN_TEXT, VIBRATO};
use craft_tune::grid::{Grid, Rule};
use craft_tune::notes::{midi_to_hz, note_name};
use craft_tune::segment::{self, Drawn};
use egui::{pos2, vec2, Align2, Color32, CursorIcon, FontId, Key, Painter, Pos2, Rect, Sense, Shape, Stroke, StrokeKind, Ui};
use std::sync::atomic::Ordering;
use std::sync::Arc;

/// What's in view: hops `t0..t1`, pitch `lo..hi` (MIDI).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct View {
    pub t0: f64,
    pub t1: f64,
    pub lo: f32,
    pub hi: f32,
}

impl Default for View {
    fn default() -> Self {
        Self { t0: 0.0, t1: 2700.0, lo: 45.0, hi: 77.0 }
    }
}

impl View {
    fn x(&self, r: Rect, t: f64) -> f32 {
        r.left() + ((t - self.t0) / (self.t1 - self.t0)) as f32 * r.width()
    }

    fn t(&self, r: Rect, x: f32) -> f64 {
        self.t0 + ((x - r.left()) / r.width()) as f64 * (self.t1 - self.t0)
    }

    fn y(&self, r: Rect, p: f32) -> f32 {
        r.bottom() - (p - self.lo) / (self.hi - self.lo) * r.height()
    }

    fn p(&self, r: Rect, y: f32) -> f32 {
        self.lo + (r.bottom() - y) / r.height() * (self.hi - self.lo)
    }

    fn clamp(&mut self) {
        let span = (self.t1 - self.t0).clamp(30.0, 400_000.0);
        self.t0 = self.t0.max(-span * 0.1);
        self.t1 = self.t0 + span;
        let ps = (self.hi - self.lo).clamp(3.0, 84.0);
        self.lo = self.lo.clamp(12.0, 120.0 - ps);
        self.hi = self.lo + ps;
    }

    /// Zooms time by `f` around hop `at`.
    fn zoom_time(&mut self, at: f64, f: f64) {
        self.t0 = at - (at - self.t0) * f;
        self.t1 = at + (self.t1 - at) * f;
        self.clamp();
    }

    fn zoom_pitch(&mut self, at: f32, f: f32) {
        self.lo = at - (at - self.lo) * f;
        self.hi = at + (self.hi - at) * f;
        self.clamp();
    }
}

/// A gesture in progress on the graph.
#[derive(Debug, Clone)]
pub enum Drag {
    /// Moving the selected notes to other grid notes: (id, note, pitch a, pitch b) at the start.
    Move { origin: f32, base: Vec<(u64, i32, f32, f32)> },
    Trim { id: u64, right: bool },
    /// A selection or zoom box from this point.
    Band { from: Pos2, zoom: bool },
    /// Smooth move of the selected notes: which end (0 both, 1 start, 2 end) and the targets at
    /// the start.
    Curve { origin: f32, which: u8, base: Vec<(u64, f32, f32)> },
    Pencil { pts: Vec<(f64, f32)> },
    Pan { origin: Pos2, view: View },
    Slice { from: f64 },
    /// A range border in the piano roll.
    Range { lo: bool },
}

/// The next target note `steps` targets away from `note` (legal or bypassed notes).
fn step_targets(grid: &Grid, note: i32, steps: i32) -> i32 {
    let mut n = note;
    let dir = steps.signum();
    for _ in 0..steps.abs() {
        let mut k = n + dir;
        while (0..128).contains(&k) && !grid.rules[k as usize].is_target() {
            k += dir;
        }
        if !(0..128).contains(&k) {
            break;
        }
        n = k;
    }
    if n == note && steps != 0 {
        note + steps
    } else {
        n
    }
}

fn fmt_time(t_s: f64, mode: TimeDisplay, tempo: f32, sig: u8, sr: f32) -> String {
    let t_s = if t_s.abs() < 1e-6 { 0.0 } else { t_s };
    match mode {
        TimeDisplay::MinSec => {
            let m = (t_s / 60.0).floor();
            format!("{}:{:06.3}", m, t_s - m * 60.0)
        }
        TimeDisplay::BarsBeats => {
            let beats = t_s * tempo as f64 / 60.0;
            let bar = (beats / sig as f64).floor();
            let beat = beats - bar * sig as f64;
            format!("{}.{}", bar as i64 + 1, beat.floor() as i64 + 1)
        }
        TimeDisplay::Samples => format!("{}", (t_s * sr as f64).round() as i64),
    }
}

impl BPitchEditor {
    /// The overview, ruler, piano roll and graph in design area `area`.
    pub(super) fn graph(&mut self, ui: &mut Ui, panel: &Panel, area: Rect) {
        let painter = ui.painter().clone();
        let sr = self.shared.sample_rate.load(Ordering::Relaxed);
        let hop = self.shared.hop.load(Ordering::Relaxed).max(1) as f64;
        let hop_s = hop / sr as f64;
        let latest: Option<Arc<Published>> = self.shared.latest.lock().ok().and_then(|l| l.clone());
        let grid = self.params.scale.get().grid();
        let state = self.params.scale.get();

        // Areas (design units)
        let roll_w = 92.0;
        let over = Rect::from_min_max(pos2(area.left() + roll_w, area.top()), pos2(area.right(), area.top() + 46.0));
        let ruler = Rect::from_min_max(pos2(over.left(), over.bottom() + 2.0), pos2(area.right(), over.bottom() + 20.0));
        let g_d = Rect::from_min_max(pos2(over.left(), ruler.bottom() + 2.0), area.max);
        let roll_d = Rect::from_min_max(pos2(area.left(), g_d.top()), pos2(over.left() - 4.0, g_d.bottom()));
        let g = panel.rect(g_d.left(), g_d.top(), g_d.width(), g_d.height());
        let roll = panel.rect(roll_d.left(), roll_d.top(), roll_d.width(), roll_d.height());
        let over_r = panel.rect(over.left(), over.top(), over.width(), over.height());
        let ruler_r = panel.rect(ruler.left(), ruler.top(), ruler.width(), ruler.height());

        // Follow the playhead
        let playing = self.shared.playing.load(Ordering::Relaxed);
        let playhead = self.shared.playhead.load(Ordering::Relaxed) as f64 / hop;
        let follow = self.params.prefs.read().map(|p| p.follow).unwrap_or(true);
        if follow && playing && self.drag.is_none() && (playhead < self.view.t0 || playhead > self.view.t1) {
            let span = self.view.t1 - self.view.t0;
            self.view.t0 = playhead - span * 0.05;
            self.view.t1 = self.view.t0 + span;
        }

        let doc_lock = self.params.doc.clone();
        self.overview(ui, panel, over_r, &doc_lock, playhead);
        self.ruler(&painter, panel, ruler_r, hop_s, sr);
        self.piano_roll(ui, panel, roll, &grid, &state);

        // --- The graph --------------------------------------------------------------------
        look::screen(&painter, g, panel.scale);
        let painter = painter.with_clip_rect(g);
        let v = self.view;
        // Lanes: one per semitone, darker for black keys, tinted by rule
        for n in v.lo.floor() as i32..=v.hi.ceil() as i32 {
            let (y0, y1) = (v.y(g, n as f32 + 0.5), v.y(g, n as f32 - 0.5));
            let lane = Rect::from_min_max(pos2(g.left(), y0), pos2(g.right(), y1));
            let black = matches!(n.rem_euclid(12), 1 | 3 | 6 | 8 | 10);
            let rule = if (0..128).contains(&n) { grid.rules[n as usize] } else { Rule::Illegal };
            let fill = match rule {
                Rule::Legal => Color32::from_white_alpha(if black { 4 } else { 9 }),
                Rule::Bypass => Color32::from_rgba_unmultiplied(90, 160, 235, 14),
                _ => Color32::from_black_alpha(70),
            };
            painter.rect_filled(lane, 0.0, fill);
            painter.line_segment([pos2(g.left(), y1), pos2(g.right(), y1)], Stroke::new(1.0, if n.rem_euclid(12) == 0 { Color32::from_rgb(44, 50, 58) } else { SCREEN_LINE }));
            if rule == Rule::Legal && grid.cents[n.rem_euclid(12) as usize].abs() > 0.01 {
                let y = v.y(g, grid.pitch(n));
                painter.line_segment([pos2(g.left(), y), pos2(g.right(), y)], Stroke::new(1.0, Color32::from_rgba_unmultiplied(90, 222, 120, 50)));
            }
        }
        // Outside the range
        let (ylo, yhi) = (v.y(g, state.lo as f32 - 0.5), v.y(g, state.hi as f32 + 0.5));
        painter.rect_filled(Rect::from_min_max(pos2(g.left(), ylo), g.right_bottom()), 0.0, Color32::from_black_alpha(110));
        painter.rect_filled(Rect::from_min_max(g.left_top(), pos2(g.right(), yhi)), 0.0, Color32::from_black_alpha(110));
        // Time grid
        let step = nice_step((v.t1 - v.t0) * hop_s / 8.0);
        let mut ts = (v.t0 * hop_s / step).ceil() * step;
        while ts < v.t1 * hop_s {
            let x = v.x(g, ts / hop_s);
            painter.line_segment([pos2(x, g.top()), pos2(x, g.bottom())], Stroke::new(1.0, SCREEN_LINE));
            ts += step;
        }

        // Notes, curves and the correction
        {
            let doc = doc_lock.read().unwrap_or_else(|e| e.into_inner());
            let t = &doc.track;
            for nt in doc.notes.iter().filter(|n| (n.end as f64) > v.t0 && (n.start as f64) < v.t1) {
                let sel = self.selected.contains(&nt.id);
                let (xa, xb) = (v.x(g, nt.start as f64), v.x(g, nt.end as f64));
                let (ya, yb) = (v.y(g, nt.pitch_a), v.y(g, nt.pitch_b));
                let half = (v.y(g, 0.0) - v.y(g, 0.42)).abs();
                let pts = vec![pos2(xa, ya - half), pos2(xb, yb - half), pos2(xb, yb + half), pos2(xa, ya + half)];
                let fill = if sel {
                    Color32::from_rgba_unmultiplied(255, 150, 40, 70)
                } else if nt.vibrato {
                    Color32::from_rgba_unmultiplied(230, 60, 60, 50)
                } else {
                    Color32::from_white_alpha(22)
                };
                let edge = if sel { DETECTED } else if nt.vibrato { VIBRATO } else { Color32::from_white_alpha(70) };
                painter.add(Shape::convex_polygon(pts, fill, Stroke::new(1.0, edge)));
            }
            // The detected pitch
            draw_curve(&painter, g, &v, t.start, &t.pitch, DETECTED.gamma_multiply(0.85), 1.4);
            // The correction
            if let Some(pb) = &latest {
                draw_curve(&painter, g, &v, pb.render.start, &pb.render.output, CORRECTED, 1.8);
            }
            for d in doc.drawn.iter().filter(|d| self.selected_drawn.contains(&d.id)) {
                for &(ht, p) in &d.pts {
                    painter.circle_filled(pos2(v.x(g, ht), v.y(g, p)), 2.5, CORRECTED);
                }
            }
            if t.is_empty() {
                painter.text(g.center(), Align2::CENTER_CENTER, "Play the track to scan it.\nB-Pitch scans whatever plays that it hasn't heard yet; scanned stretches then play back corrected.", FontId::proportional(panel.len(11.0)), SCREEN_TEXT);
            }
        }
        // Playhead
        let px = v.x(g, playhead);
        if px >= g.left() && px <= g.right() {
            painter.line_segment([pos2(px, g.top()), pos2(px, g.bottom())], Stroke::new(1.5, Color32::from_white_alpha(200)));
        }

        self.graph_input(ui, panel, g, &grid, &painter);
    }

    fn overview(&mut self, ui: &mut Ui, panel: &Panel, r: Rect, doc_lock: &Arc<std::sync::RwLock<TuneDoc>>, playhead: f64) {
        let painter = ui.painter().clone();
        look::screen(&painter, r, panel.scale);
        let field = self.params.prefs.read().map(|p| p.field_of_view).unwrap_or(false);
        let doc = doc_lock.read().unwrap_or_else(|e| e.into_inner());
        let t = &doc.track;
        let (a, b) = if field || t.is_empty() { (self.view.t0, self.view.t1) } else { (t.start as f64, (t.end() as f64).max(self.view.t1).max(t.start as f64 + 100.0)) };
        let x_of = |h: f64| r.left() + ((h - a) / (b - a)) as f32 * r.width();
        let mid = r.center().y;
        let cols = r.width().max(1.0) as usize;
        for c in 0..cols {
            let h0 = a + (b - a) * c as f64 / cols as f64;
            let h1 = a + (b - a) * (c + 1) as f64 / cols as f64;
            let (i0, i1) = ((h0 as i64 - t.start).max(0) as usize, ((h1.ceil() as i64 - t.start).max(0) as usize).min(t.lo.len()));
            if i0 >= i1 {
                continue;
            }
            let lo = t.lo[i0..i1].iter().copied().fold(0.0f32, f32::min);
            let hi = t.hi[i0..i1].iter().copied().fold(0.0f32, f32::max);
            let x = r.left() + c as f32 + 0.5;
            painter.line_segment([pos2(x, mid - hi * r.height() * 0.48), pos2(x, mid - lo * r.height() * 0.48)], Stroke::new(1.0, Color32::from_rgb(120, 140, 160)));
        }
        drop(doc);
        // Scanning: an orange wash
        let scanning = self.shared.scanning.load(Ordering::Relaxed);
        if scanning {
            painter.rect_filled(r, 0.0, Color32::from_rgba_unmultiplied(255, 150, 40, 40));
            painter.text(r.right_top() + vec2(-6.0, 4.0), Align2::RIGHT_TOP, "SCANNING...", FontId::proportional(panel.len(9.0)), DETECTED);
        }
        // The view window (whole-track mode) and the playhead
        if !field {
            let vr = Rect::from_x_y_ranges(x_of(self.view.t0).max(r.left())..=x_of(self.view.t1).min(r.right()), r.y_range());
            painter.rect_stroke(vr, 2.0, Stroke::new(1.2, AMBER), StrokeKind::Inside);
        }
        let px = x_of(playhead);
        if px >= r.left() && px <= r.right() {
            painter.line_segment([pos2(px, r.top()), pos2(px, r.bottom())], Stroke::new(1.0, Color32::WHITE));
        }
        let resp = ui.interact(r, ui.scope_id().with("overview"), Sense::click_and_drag()).on_hover_text("Click or drag to move the view. Right-click: track overview or field of view");
        if !field && (resp.clicked() || resp.dragged()) {
            if let Some(p) = resp.interact_pointer_pos() {
                let at = a + ((p.x - r.left()) / r.width()) as f64 * (b - a);
                let span = self.view.t1 - self.view.t0;
                self.view.t0 = at - span / 2.0;
                self.view.t1 = at + span / 2.0;
                self.view.clamp();
            }
        }
        resp.context_menu(|ui| {
            let mut prefs = self.params.prefs.write().unwrap_or_else(|e| e.into_inner());
            if ui.radio(!prefs.field_of_view, "Track Overview").clicked() {
                prefs.field_of_view = false;
                ui.close();
            }
            if ui.radio(prefs.field_of_view, "Field of View").clicked() {
                prefs.field_of_view = true;
                ui.close();
            }
        });
    }

    fn ruler(&self, painter: &Painter, panel: &Panel, r: Rect, hop_s: f64, sr: f32) {
        painter.rect_filled(r, 2.0, look::INSET);
        let mode = self.params.prefs.read().map(|p| p.time).unwrap_or_default();
        let tempo = self.shared.tempo.load(Ordering::Relaxed).max(20.0);
        let sig = self.shared.sig_num.load(Ordering::Relaxed).max(1);
        let v = self.view;
        let span_s = (v.t1 - v.t0) * hop_s;
        let step = match mode {
            TimeDisplay::BarsBeats => {
                let beat = 60.0 / tempo as f64;
                let mut s = beat;
                while span_s / s > 16.0 {
                    s *= 2.0;
                }
                s
            }
            _ => nice_step(span_s / 8.0),
        };
        let mut ts = (v.t0 * hop_s / step).ceil() * step;
        let rx = |t: f64| r.left() + (((t / hop_s) - v.t0) / (v.t1 - v.t0)) as f32 * r.width();
        while ts < v.t1 * hop_s {
            let x = rx(ts);
            painter.line_segment([pos2(x, r.bottom() - panel.len(5.0)), pos2(x, r.bottom())], Stroke::new(1.0, DIM));
            painter.text(pos2(x + 3.0, r.center().y), Align2::LEFT_CENTER, fmt_time(ts, mode, tempo, sig, sr), FontId::proportional(panel.len(8.0)), SCREEN_TEXT);
            ts += step;
        }
    }

    fn piano_roll(&mut self, ui: &mut Ui, panel: &Panel, r: Rect, grid: &Grid, state: &craft_tune::grid::ScaleState) {
        let painter = ui.painter().with_clip_rect(r.expand(1.0));
        painter.rect_filled(r, 2.0, look::INSET);
        let v = self.view;
        let keys_w = r.width() * if self.edit_scale { 0.5 } else { 0.72 };
        let rules_x = r.left() + keys_w;
        let group = self.params.group_octaves.load(Ordering::Relaxed);
        let pointer = ui.input(|i| i.pointer.interact_pos());
        let mut tone: Option<i32> = None;
        let down = ui.input(|i| i.pointer.primary_down());
        for n in v.lo.floor() as i32..=v.hi.ceil() as i32 {
            if !(0..128).contains(&n) {
                continue;
            }
            let (y0, y1) = (v.y(r, n as f32 + 0.5), v.y(r, n as f32 - 0.5));
            let key = Rect::from_min_max(pos2(r.left(), y0), pos2(rules_x - 1.0, y1));
            let black = matches!(n.rem_euclid(12), 1 | 3 | 6 | 8 | 10);
            // White keys run the full width; black keys are shorter, over a white background
            painter.rect_filled(key, 0.0, Color32::from_gray(215));
            if black {
                let k = Rect::from_min_max(key.min, pos2(key.left() + key.width() * 0.62, key.bottom()));
                painter.rect_filled(k.shrink2(vec2(0.0, 0.5)), 1.5, Color32::from_gray(28));
            } else if matches!(n.rem_euclid(12), 4 | 11) {
                // E and B: the border to the white key above
                painter.line_segment([key.left_top(), key.right_top()], Stroke::new(1.0, Color32::from_gray(140)));
            }
            if key.height() > 9.0 && (n.rem_euclid(12) == 0 || self.edit_scale) {
                painter.text(pos2(key.right() - 3.0, key.center().y), Align2::RIGHT_CENTER, note_name(n), FontId::proportional((key.height() * 0.7).min(panel.len(9.0))), if black { Color32::from_gray(170) } else { Color32::from_gray(80) });
            }
            // The rule cell
            let cell = Rect::from_min_max(pos2(rules_x, y0), pos2(r.right(), y1));
            let resp = ui.interact(cell, ui.scope_id().with(("roll_rule", n)), Sense::click_and_drag());
            if self.edit_scale {
                // Edit Scale: the rule mark, then the note's tuning in cents (drag to change)
                let mark = Rect::from_min_size(cell.min, vec2(cell.height().min(cell.width() * 0.3), cell.height()));
                look::rule_mark(&painter, mark.shrink(1.0), state.rule(n), resp.hovered());
                let cents = state.cents(n);
                painter.text(pos2(cell.right() - 3.0, cell.center().y), Align2::RIGHT_CENTER, format!("{cents:+.1}"), FontId::monospace((cell.height() * 0.55).min(panel.len(10.0))), if cents.abs() > 0.01 { CORRECTED } else { DIM });
                if resp.dragged() {
                    let fine = ui.input(|i| i.modifiers.shift);
                    let d = -resp.drag_delta().y * if fine { 0.1 } else { 0.5 };
                    self.params.scale.edit(|s| s.set_cents(n, ((s.cents(n) + d) * 10.0).round() / 10.0));
                }
                if resp.double_clicked() {
                    self.params.scale.edit(|s| s.set_cents(n, 0.0));
                }
                if resp.clicked() && pointer.is_some_and(|p| mark.contains(p)) {
                    self.params.scale.edit(|s| s.set_rule(n, s.rule(n).next(), group));
                }
                if resp.secondary_clicked() {
                    self.params.scale.edit(|s| s.set_rule(n, s.rule(n).prev(), group));
                }
                if resp.hovered() {
                    resp.on_hover_text(format!("{}: {}\nDrag the cents to tune it (Shift: fine), double-click: equal temperament.\nClick the mark: next rule, right-click: back", note_name(n), state.rule(n).name()));
                }
            } else {
                look::rule_mark(&painter, cell.shrink(1.0), state.rule(n), resp.hovered());
                if resp.clicked() || resp.secondary_clicked() {
                    let next = if resp.clicked() { state.rule(n).next() } else { state.rule(n).prev() };
                    self.params.scale.edit(|s| s.set_rule(n, next, group));
                }
                if resp.hovered() {
                    resp.on_hover_text(format!("{}: {}\nClick: next rule, right-click: back{}", note_name(n), state.rule(n).name(), if group { " (every octave)" } else { "" }));
                }
            }
            if down && pointer.is_some_and(|p| key.contains(p)) && self.drag.is_none() {
                tone = Some(n);
                painter.rect_stroke(key, 1.0, Stroke::new(1.5, AMBER), StrokeKind::Inside);
            }
        }
        // Range: gray outside, borders to drag
        let (ylo, yhi) = (v.y(r, state.lo as f32 - 0.5), v.y(r, state.hi as f32 + 0.5));
        painter.rect_filled(Rect::from_min_max(pos2(r.left(), ylo), pos2(rules_x, r.bottom())), 0.0, Color32::from_black_alpha(150));
        painter.rect_filled(Rect::from_min_max(pos2(r.left(), r.top()), pos2(rules_x, yhi)), 0.0, Color32::from_black_alpha(150));
        let near = |y: f32| pointer.is_some_and(|p| (p.y - y).abs() < 4.0 && p.x >= r.left() && p.x <= rules_x);
        let edge = if near(ylo) { Some(true) } else if near(yhi) { Some(false) } else { None };
        for (y, lo) in [(ylo, true), (yhi, false)] {
            let hot = edge == Some(lo) || matches!(self.drag, Some(Drag::Range { lo: l }) if l == lo);
            painter.line_segment([pos2(r.left(), y), pos2(rules_x, y)], Stroke::new(if hot { 3.0 } else { 2.0 }, if hot { Color32::WHITE } else { AMBER }));
        }
        if edge.is_some() || matches!(self.drag, Some(Drag::Range { .. })) {
            ui.ctx().set_cursor_icon(CursorIcon::ResizeVertical);
        }
        if ui.input(|i| i.pointer.primary_pressed()) && edge.is_some() && self.drag.is_none() {
            self.drag = Some(Drag::Range { lo: edge == Some(true) });
            tone = None;
        }
        if let (Some(Drag::Range { lo }), Some(p)) = (&self.drag, pointer) {
            let lo = *lo;
            let n = if lo { v.p(r, p.y).round() as i32 } else { v.p(r, p.y).round() as i32 };
            self.params.scale.edit(|s| if lo { s.set_range(n.min(s.hi - 1), s.hi) } else { s.set_range(s.lo, n.max(s.lo + 1)) });
            if !down {
                self.drag = None;
            }
            tone = None;
        }
        // A key held plays its pitch
        let key_tone = self.params.prefs.read().map(|p| p.key_tone).unwrap_or(true);
        let a4 = self.params.reference.value();
        let hz = match tone.filter(|_| key_tone) {
            Some(n) => midi_to_hz(grid.pitch(n), a4),
            None => f32::NAN,
        };
        self.shared.tone_hz.store(hz, Ordering::Relaxed);
        // Scroll the roll like the graph
        let roll_resp = ui.interact(Rect::from_min_max(r.min, pos2(rules_x, r.max.y)), ui.scope_id().with("roll_keys"), Sense::hover());
        if roll_resp.hovered() {
            let scroll = ui.input(|i| i.smooth_scroll_delta.y);
            if scroll.abs() > 0.0 {
                let d = scroll / r.height() * (v.hi - v.lo);
                self.view.lo += d;
                self.view.hi += d;
                self.view.clamp();
            }
        }
    }

    /// Mouse and keys on the graph.
    fn graph_input(&mut self, ui: &mut Ui, panel: &Panel, g: Rect, grid: &Grid, painter: &Painter) {
        let resp = ui.interact(g, ui.scope_id().with("graph"), Sense::click_and_drag());
        let (mods, pointer, pressed, released, down, double) = ui.input(|i| (i.modifiers, i.pointer.interact_pos(), i.pointer.primary_pressed(), i.pointer.primary_released(), i.pointer.primary_down(), i.pointer.button_double_clicked(egui::PointerButton::Primary)));
        let v = self.view;
        let tool = if mods.command && mods.alt {
            Tool::Hand
        } else if mods.command {
            Tool::Zoom
        } else {
            self.tool
        };
        let doc_lock = self.params.doc.clone();

        // Wheel: scroll and zoom
        if resp.hovered() {
            let (scroll, zoom) = ui.input(|i| (i.smooth_scroll_delta, i.zoom_delta()));
            let at = pointer.unwrap_or(g.center());
            if (zoom - 1.0).abs() > 1e-3 {
                self.view.zoom_time(v.t(g, at.x), 1.0 / zoom as f64);
            } else if scroll != egui::Vec2::ZERO {
                if mods.alt {
                    self.view.zoom_pitch(v.p(g, at.y), (1.0 - scroll.y * 0.002).clamp(0.5, 2.0));
                } else if mods.shift || scroll.x.abs() > scroll.y.abs() {
                    let d = -(scroll.x + if mods.shift { scroll.y } else { 0.0 }) as f64 / g.width() as f64 * (v.t1 - v.t0);
                    self.view.t0 += d;
                    self.view.t1 += d;
                    self.view.clamp();
                } else {
                    let d = scroll.y / g.height() * (v.hi - v.lo);
                    self.view.lo += d;
                    self.view.hi += d;
                    self.view.clamp();
                }
            }
        }

        // Right-click: pick a tool
        resp.context_menu(|ui| {
            for t in Tool::ALL {
                if ui.radio(self.tool == t, t.name()).clicked() {
                    self.tool = t;
                    ui.close();
                }
            }
        });

        // Keys
        if resp.hovered() || self.drag.is_some() {
            let (del, esc, sel_all) = ui.input(|i| (i.key_pressed(Key::Delete) || i.key_pressed(Key::Backspace), i.key_pressed(Key::Escape), i.modifiers.command && i.key_pressed(Key::A)));
            if esc {
                self.line_pts.clear();
                self.drag = None;
            }
            if del && !self.selected_drawn.is_empty() {
                let mut doc = doc_lock.write().unwrap_or_else(|e| e.into_inner());
                self.history.record(&doc, "Delete Curve", None);
                doc.drawn.retain(|d| !self.selected_drawn.contains(&d.id));
                doc.touch();
                self.selected_drawn.clear();
            }
            if sel_all {
                self.select_all();
            }
        }

        let at_t = pointer.map(|p| v.t(g, p.x));
        let at_p = pointer.map(|p| v.p(g, p.y));
        // What's under the pointer: a note, and whether near a border it shares with a neighbor
        let (hit, border) = {
            let doc = doc_lock.read().unwrap_or_else(|e| e.into_inner());
            let hit = match (at_t, at_p) {
                (Some(t), Some(p)) if g.contains(pointer.unwrap_or_default()) => doc.notes.iter().find(|n| t >= n.start as f64 && t < n.end as f64 && (n.target_at(t) - p).abs() < 0.5).map(|n| n.id),
                _ => None,
            };
            let px_hops = (v.t1 - v.t0) / g.width() as f64;
            let border = match (at_t, at_p) {
                (Some(t), Some(p)) => doc.notes.windows(2).find_map(|w| {
                    let (a, b) = (&w[0], &w[1]);
                    let touching = a.end == b.start;
                    let near = (t - a.end as f64).abs() < 4.0 * px_hops;
                    let in_pitch = (a.target_at(t) - p).abs() < 0.6 || (b.target_at(t) - p).abs() < 0.6;
                    (touching && near && in_pitch).then_some(a.id)
                }),
                _ => None,
            };
            (hit, border)
        };
        let drawn_hit = match (at_t, at_p) {
            (Some(t), Some(p)) if hit.is_none() => {
                let doc = doc_lock.read().unwrap_or_else(|e| e.into_inner());
                doc.drawn.iter().rev().find(|d| d.at(t).is_some_and(|q| (q - p).abs() < 0.35)).map(|d| d.id)
            }
            _ => None,
        };

        // Cursor
        if resp.hovered() {
            let icon = match tool {
                Tool::Note if border.is_some() => CursorIcon::ResizeHorizontal,
                Tool::Note => CursorIcon::Default,
                Tool::Zoom => {
                    if mods.alt {
                        CursorIcon::ZoomOut
                    } else {
                        CursorIcon::ZoomIn
                    }
                }
                Tool::Slice => CursorIcon::VerticalText,
                Tool::Merge => CursorIcon::Alias,
                Tool::Pencil | Tool::Line => CursorIcon::Crosshair,
                Tool::Curve => CursorIcon::ResizeVertical,
                Tool::Hand => CursorIcon::Grab,
            };
            ui.ctx().set_cursor_icon(icon);
        }

        // Press: start a gesture
        if pressed && resp.hovered() && self.drag.is_none() {
            if let (Some(p), Some(t), Some(pp)) = (pointer, at_t, at_p) {
                match tool {
                    Tool::Note => {
                        if let Some(id) = border {
                            let doc = doc_lock.read().unwrap_or_else(|e| e.into_inner());
                            self.history.record(&doc, "Trim", None);
                            self.drag = Some(Drag::Trim { id, right: true });
                        } else if let Some(id) = hit {
                            if mods.shift {
                                if let Some(i) = self.selected.iter().position(|&s| s == id) {
                                    self.selected.remove(i);
                                } else {
                                    self.selected.push(id);
                                }
                            } else if !self.selected.contains(&id) {
                                self.selected = vec![id];
                                self.selected_drawn.clear();
                            }
                            let doc = doc_lock.read().unwrap_or_else(|e| e.into_inner());
                            let base = doc.notes.iter().filter(|n| self.selected.contains(&n.id)).map(|n| (n.id, n.note, n.pitch_a, n.pitch_b)).collect();
                            self.drag = Some(Drag::Move { origin: pp, base });
                        } else if let Some(id) = drawn_hit {
                            self.selected_drawn = vec![id];
                            self.selected.clear();
                        } else {
                            self.drag = Some(Drag::Band { from: p, zoom: false });
                        }
                    }
                    Tool::Zoom => {
                        if mods.alt {
                            if let Some(prev) = self.zoom_stack.pop() {
                                self.view = prev;
                            } else {
                                self.view.zoom_time(t, 2.0);
                                self.view.zoom_pitch(pp, 1.5);
                            }
                        } else {
                            self.drag = Some(Drag::Band { from: p, zoom: true });
                        }
                    }
                    Tool::Slice => self.drag = Some(Drag::Slice { from: t }),
                    Tool::Merge => {
                        if let Some(id) = hit {
                            let mut doc = doc_lock.write().unwrap_or_else(|e| e.into_inner());
                            self.history.record(&doc, "Merge", None);
                            if self.selected.len() > 1 && self.selected.contains(&id) {
                                let sel = self.selected.clone();
                                self.selected = segment::merge_selection(&mut doc.notes, &sel, id);
                            } else if let Some(m) = segment::merge_next(&mut doc.notes, id) {
                                self.selected = vec![m];
                            }
                            doc.touch();
                        }
                    }
                    Tool::Pencil => self.drag = Some(Drag::Pencil { pts: vec![(t, pp)] }),
                    Tool::Curve => {
                        if let Some(id) = hit {
                            if !self.selected.contains(&id) {
                                self.selected = vec![id];
                            }
                            let doc = doc_lock.read().unwrap_or_else(|e| e.into_inner());
                            // Grabbed near an end: only that end moves
                            let which = doc.notes.iter().find(|n| n.id == id).map_or(0, |n| {
                                let f = (t - n.start as f64) / (n.len().max(1) as f64);
                                if f < 0.15 {
                                    1
                                } else if f > 0.85 {
                                    2
                                } else {
                                    0
                                }
                            });
                            let base = doc.notes.iter().filter(|n| self.selected.contains(&n.id)).map(|n| (n.id, n.pitch_a, n.pitch_b)).collect();
                            self.history.record(&doc, "Curve", None);
                            self.drag = Some(Drag::Curve { origin: pp, which, base });
                        }
                    }
                    Tool::Line => {
                        if double && !self.line_pts.is_empty() {
                            self.finish_line();
                        } else {
                            self.line_pts.push((t, pp));
                        }
                    }
                    Tool::Hand => self.drag = Some(Drag::Pan { origin: p, view: v }),
                }
            }
        }

        // During a gesture
        if let (Some(drag), Some(p)) = (self.drag.clone(), pointer) {
            let t = v.t(g, p.x);
            let pp = v.p(g, p.y);
            match drag {
                Drag::Move { origin, base } => {
                    let d = (pp - origin).round() as i32;
                    let mut doc = doc_lock.write().unwrap_or_else(|e| e.into_inner());
                    let moved = base.iter().any(|&(id, note, _, _)| doc.notes.iter().any(|n| n.id == id && n.note != step_targets(grid, note, d)));
                    if moved {
                        if d != 0 && base.iter().all(|&(id, note, _, _)| doc.notes.iter().any(|n| n.id == id && n.note == note)) {
                            self.history.record(&doc, "Move Notes", None);
                        }
                        for &(id, note, _, _) in &base {
                            if let Some(n) = doc.notes.iter_mut().find(|n| n.id == id) {
                                let to = step_targets(grid, note, d);
                                n.note = to;
                                n.pitch_a = grid.pitch(to);
                                n.pitch_b = n.pitch_a;
                            }
                        }
                        doc.touch();
                    }
                }
                Drag::Trim { id, right } => {
                    let mut doc = doc_lock.write().unwrap_or_else(|e| e.into_inner());
                    if segment::trim(&mut doc.notes, id, right, t.round() as i64) {
                        doc.touch();
                    }
                }
                Drag::Band { from, .. } => {
                    let r = Rect::from_two_pos(from, p);
                    painter.rect_filled(r, 0.0, Color32::from_white_alpha(14));
                    painter.rect_stroke(r, 0.0, Stroke::new(1.0, Color32::from_white_alpha(150)), StrokeKind::Inside);
                }
                Drag::Curve { origin, which, base } => {
                    let d = pp - origin;
                    let mut doc = doc_lock.write().unwrap_or_else(|e| e.into_inner());
                    for &(id, a, b) in &base {
                        if let Some(n) = doc.notes.iter_mut().find(|n| n.id == id) {
                            if which != 2 {
                                n.pitch_a = a + d;
                            }
                            if which != 1 {
                                n.pitch_b = b + d;
                            }
                        }
                    }
                    doc.touch();
                }
                Drag::Pencil { mut pts } => {
                    if pts.last().is_none_or(|l| (t - l.0).abs() >= 0.5) {
                        pts.push((t, pp));
                    }
                    let line: Vec<Pos2> = pts.iter().map(|&(a, b)| pos2(v.x(g, a), v.y(g, b))).collect();
                    painter.add(Shape::line(line, Stroke::new(2.0, CORRECTED)));
                    self.drag = Some(Drag::Pencil { pts });
                }
                Drag::Pan { origin, view } => {
                    let dt = -((p.x - origin.x) / g.width()) as f64 * (view.t1 - view.t0);
                    let dp = (p.y - origin.y) / g.height() * (view.hi - view.lo);
                    self.view = View { t0: view.t0 + dt, t1: view.t1 + dt, lo: view.lo + dp, hi: view.hi + dp };
                    self.view.clamp();
                    ui.ctx().set_cursor_icon(CursorIcon::Grabbing);
                }
                Drag::Slice { from } => {
                    let (x0, x1) = (v.x(g, from), p.x);
                    painter.rect_filled(Rect::from_x_y_ranges(x0.min(x1)..=x0.max(x1).max(x0.min(x1) + 1.0), g.y_range()), 0.0, Color32::from_white_alpha(18));
                }
                Drag::Range { .. } => {}
            }
        }

        // Release: finish
        if released || (!down && self.drag.is_some()) {
            if let Some(drag) = self.drag.take() {
                let end = pointer.unwrap_or_default();
                match drag {
                    Drag::Band { from, zoom } => {
                        let r = Rect::from_two_pos(from, end);
                        if zoom {
                            self.zoom_stack.push(self.view);
                            if r.width() > 6.0 && r.height() > 6.0 {
                                self.view = View { t0: v.t(g, r.left()), t1: v.t(g, r.right()), lo: v.p(g, r.bottom()), hi: v.p(g, r.top()) };
                            } else {
                                self.view.zoom_time(v.t(g, end.x), 0.5);
                                self.view.zoom_pitch(v.p(g, end.y), 0.75);
                            }
                            self.view.clamp();
                        } else if r.width() > 3.0 || r.height() > 3.0 {
                            let (ta, tb, pa, pb) = (v.t(g, r.left()), v.t(g, r.right()), v.p(g, r.bottom()), v.p(g, r.top()));
                            let doc = doc_lock.read().unwrap_or_else(|e| e.into_inner());
                            let found: Vec<u64> = doc.notes.iter().filter(|n| (n.end as f64) > ta && (n.start as f64) < tb && n.pitch_a.max(n.pitch_b) + 0.5 > pa && n.pitch_a.min(n.pitch_b) - 0.5 < pb).map(|n| n.id).collect();
                            if mods.shift {
                                for id in found {
                                    if !self.selected.contains(&id) {
                                        self.selected.push(id);
                                    }
                                }
                            } else {
                                self.selected = found;
                            }
                            self.selected_drawn.clear();
                        } else if !mods.shift {
                            self.selected.clear();
                            self.selected_drawn.clear();
                        }
                    }
                    Drag::Slice { from } => {
                        let to = v.t(g, end.x);
                        let mut doc = doc_lock.write().unwrap_or_else(|e| e.into_inner());
                        self.history.record(&doc, "Slice", None);
                        let mut id = doc.next_id;
                        let a = from.min(to).round() as i64;
                        let b = from.max(to).round() as i64;
                        let mut made = Vec::new();
                        if b - a > 2 {
                            if let Some(n) = segment::slice(&mut doc.notes, a, &mut id) {
                                made.push(n);
                            }
                            segment::slice(&mut doc.notes, b, &mut id);
                        } else if let Some(n) = segment::slice(&mut doc.notes, a, &mut id) {
                            made.push(n);
                        }
                        doc.next_id = id;
                        doc.touch();
                        if !made.is_empty() {
                            self.selected = made;
                        }
                    }
                    Drag::Pencil { pts } => self.add_drawn(pts),
                    _ => {}
                }
            }
        }

        // The line being drawn
        if !self.line_pts.is_empty() {
            let mut line: Vec<Pos2> = self.line_pts.iter().map(|&(a, b)| pos2(v.x(g, a), v.y(g, b))).collect();
            if let Some(p) = pointer.filter(|p| g.contains(*p)) {
                line.push(p);
            }
            painter.add(Shape::line(line.clone(), Stroke::new(1.5, CORRECTED)));
            for q in &line {
                painter.circle_filled(*q, 3.0, CORRECTED);
            }
            if tool != Tool::Line {
                self.line_pts.clear();
            }
        }

        // The position window: the note and cents under the pointer
        let pos_r = Rect::from_min_size(g.right_bottom() - vec2(panel.len(112.0), panel.len(26.0)), vec2(panel.len(106.0), panel.len(20.0)));
        painter.rect_filled(pos_r, 3.0, Color32::from_black_alpha(190));
        let text = match (pointer.filter(|p| g.contains(*p)), at_p) {
            (Some(_), Some(p)) => {
                let n = p.round();
                format!("{}  {:+.0} ct", note_name(n as i32), (p - n) * 100.0)
            }
            _ => "--".to_owned(),
        };
        painter.text(pos_r.center(), Align2::CENTER_CENTER, text, FontId::monospace(panel.len(10.0)), INK);
    }

    /// Adds a drawn curve (pencil or line), cutting away the parts of curves it covers.
    pub(super) fn add_drawn(&mut self, mut pts: Vec<(f64, f32)>) {
        pts.sort_by(|a, b| a.0.total_cmp(&b.0));
        pts.dedup_by(|a, b| (a.0 - b.0).abs() < 0.25);
        if pts.len() < 2 {
            return;
        }
        let (a, b) = (pts[0].0, pts[pts.len() - 1].0);
        let doc_lock = self.params.doc.clone();
        let mut doc = doc_lock.write().unwrap_or_else(|e| e.into_inner());
        self.history.record(&doc, "Draw", None);
        let mut kept = Vec::new();
        for d in std::mem::take(&mut doc.drawn) {
            if d.end() < a || d.start() > b {
                kept.push(d);
                continue;
            }
            let before: Vec<(f64, f32)> = d.pts.iter().copied().filter(|p| p.0 < a).collect();
            let after: Vec<(f64, f32)> = d.pts.iter().copied().filter(|p| p.0 > b).collect();
            for part in [before, after] {
                if part.len() >= 2 {
                    doc.next_id += 1;
                    kept.push(Drawn { id: doc.next_id, pts: part, speed_ms: d.speed_ms });
                }
            }
        }
        doc.next_id += 1;
        let id = doc.next_id;
        kept.push(Drawn { id, pts, speed_ms: 0.0 });
        doc.drawn = kept;
        doc.touch();
        self.selected_drawn = vec![id];
        self.selected.clear();
    }

    pub(super) fn finish_line(&mut self) {
        let pts = std::mem::take(&mut self.line_pts);
        self.add_drawn(pts);
    }
}

/// A pleasant time step (seconds) near `s`.
fn nice_step(s: f64) -> f64 {
    let p = 10f64.powf(s.max(1e-4).log10().floor());
    let m = s / p;
    p * if m < 1.5 {
        1.0
    } else if m < 3.5 {
        2.0
    } else if m < 7.5 {
        5.0
    } else {
        10.0
    }
}

/// A pitch line (NaN breaks it), thinned to about one point per pixel.
fn draw_curve(painter: &Painter, g: Rect, v: &View, start: i64, pitch: &[f32], color: Color32, width: f32) {
    let a = ((v.t0.floor() as i64 - start).max(0) as usize).min(pitch.len());
    let b = ((v.t1.ceil() as i64 + 1 - start).max(0) as usize).min(pitch.len());
    if a >= b {
        return;
    }
    let per_px = ((b - a) as f32 / g.width().max(1.0)).max(1.0) as usize;
    let mut line: Vec<Pos2> = Vec::new();
    let mut i = a;
    while i < b {
        let p = pitch[i];
        if p.is_finite() {
            line.push(pos2(v.x(g, (start + i as i64) as f64), v.y(g, p)));
        } else if line.len() > 1 {
            painter.add(Shape::line(std::mem::take(&mut line), Stroke::new(width, color)));
        } else {
            line.clear();
        }
        i += per_px;
    }
    if line.len() > 1 {
        painter.add(Shape::line(line, Stroke::new(width, color)));
    }
}
