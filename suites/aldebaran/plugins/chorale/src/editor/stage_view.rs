//! The stage, seen from above: the back wall at the top, the audience at the bottom, every
//! singer a light in their section's color that glows as they sing. Drag a singer (or, in
//! Section mode, their whole section) to move them; right-click one to change their section.
//! The faint outline shows how wide the choir is heard: Stereo Spread scales it, and further
//! back the stage looks narrower.

use super::{section_strips, Ctx, SECTION_COLORS};
use crate::params::SECTION_NAMES;
use crate::stage::{Layout, SIZES};
use aldebaran_kit::draw::{panel, pill};
use aldebaran_kit::theme::{self, with_alpha};
use craft_tune::choir::{Place, SECTIONS};
use egui::{pos2, vec2, Align2, Pos2, Rect, Sense, Shape, Stroke, StrokeKind, Ui};
use nice_plug::prelude::*;
use std::sync::atomic::Ordering;

#[derive(Default)]
pub struct StageState {
    /// Dragging moves the whole section.
    section_mode: bool,
    dragging: Option<usize>,
    /// The singer whose menu is open.
    menu: Option<usize>,
    /// Each singer's light (smoothed level, 0..1).
    glow: Vec<f32>,
}

/// The stage area on the design canvas, and the singers' part of it.
const STAGE: Rect = Rect { min: pos2(284.0, 100.0), max: pos2(716.0, 440.0) };
const PAD: f32 = 20.0;

fn inner() -> Rect {
    STAGE.shrink(PAD)
}

/// A place on the stage in design coordinates, and back.
fn to_design(p: Place) -> Pos2 {
    let r = inner();
    pos2(r.center().x + p.x * r.width() / 2.0, r.bottom() - p.depth * r.height())
}

fn radius(depth: f32) -> f32 {
    8.0 - 2.5 * depth
}

pub fn show(ui: &mut Ui, c: &Ctx, st: &mut StageState) {
    let cv = c.cv;
    let p = c.params;
    panel(ui, &cv, Rect::from_min_size(pos2(268.0, 64.0), vec2(464.0, 560.0)));
    let painter = ui.painter();
    painter.text(cv.p(284.0, 82.0), Align2::LEFT_CENTER, "STAGE", cv.font(10.5), theme::TEXT_DIM);

    let size = p.size.value().to_index().min(SIZES - 1);
    let n = p.size.value().singers();
    let (places, layout, seed) = match p.stage.read() {
        Ok(s) => (s.places(size), s.sizes.get(size).map_or(Layout::Arc, |a| a.layout), s.seed),
        Err(_) => (craft_tune::choir::default_places(), Layout::Arc, 1),
    };

    // Drag mode
    painter.text(cv.p(534.0, 82.0), Align2::RIGHT_CENTER, "Drag moves", cv.font(10.0), theme::TEXT_FAINT);
    let r = pill(ui, &cv, 542.0, 70.0, 82.0, 24.0, !st.section_mode, "a Singer", theme::ACCENT, true);
    if r.clicked() {
        st.section_mode = false;
    }
    c.tip(r, "Dragging moves one singer.");
    let r = pill(ui, &cv, 630.0, 70.0, 86.0, 24.0, st.section_mode, "a Section", theme::ACCENT, true);
    if r.clicked() {
        st.section_mode = true;
    }
    c.tip(r, "Dragging any singer moves their whole section (row) together.");

    // The floor
    let stage = cv.r(STAGE.min.x, STAGE.min.y, STAGE.width(), STAGE.height());
    let painter = ui.painter();
    painter.rect_filled(stage, cv.len(8.0), theme::DISPLAY_BG);
    painter.rect_stroke(stage, cv.len(8.0), Stroke::new(1.0, theme::GRID), StrokeKind::Inside);
    let ir = inner();
    for d in [0.25f32, 0.5, 0.75] {
        let y = ir.bottom() - d * ir.height();
        painter.line_segment([cv.p(ir.left(), y), cv.p(ir.right(), y)], Stroke::new(1.0, with_alpha(theme::GRID, 0.6)));
    }
    painter.line_segment([cv.p(STAGE.left() + 10.0, STAGE.top() + 8.0), cv.p(STAGE.right() - 10.0, STAGE.top() + 8.0)], Stroke::new(cv.len(2.0), theme::GRID_STRONG));
    painter.text(cv.p(STAGE.center().x, STAGE.top() + 16.0), Align2::CENTER_CENTER, "back of the stage", cv.font(9.0), theme::TEXT_FAINT);
    painter.text(cv.p(STAGE.center().x, STAGE.bottom() + 12.0), Align2::CENTER_CENTER, "AUDIENCE", cv.font(9.5), theme::TEXT_FAINT);

    // How wide the choir is heard
    let stereo = c.stereo();
    let spread = if stereo { p.spread.value() / 100.0 } else { 0.0 };
    let depth_amt = p.depth.value() / 100.0;
    let half = |d: f32| spread * (1.0 - 0.3 * d * depth_amt) * ir.width() / 2.0;
    let cx = ir.center().x;
    let outline = vec![cv.p(cx - half(0.0), ir.bottom()), cv.p(cx - half(1.0), ir.top()), cv.p(cx + half(1.0), ir.top()), cv.p(cx + half(0.0), ir.bottom()), cv.p(cx - half(0.0), ir.bottom())];
    painter.add(Shape::line(outline, Stroke::new(1.0, with_alpha(theme::ACCENT, 0.22))));
    painter.text(cv.p(cx - half(0.0) - 2.0, STAGE.bottom() - 8.0), Align2::RIGHT_CENTER, "L", cv.font(9.0), with_alpha(theme::ACCENT, 0.6));
    painter.text(cv.p(cx + half(0.0) + 2.0, STAGE.bottom() - 8.0), Align2::LEFT_CENTER, "R", cv.font(9.0), with_alpha(theme::ACCENT, 0.6));

    // Lights: each singer's level, smoothed
    st.glow.resize(craft_tune::choir::MAX_SINGERS, 0.0);
    for (i, g) in st.glow.iter_mut().enumerate() {
        let peak = c.shared.peaks[i].swap(0.0, Ordering::Relaxed);
        let level = ((20.0 * peak.max(1e-6).log10() + 48.0) / 42.0).clamp(0.0, 1.0);
        *g = if level > *g { level } else { *g * 0.85 + level * 0.15 };
    }
    let gains = p.section_gains();

    // Interaction: one area for the whole stage, singers found by distance
    let resp = ui.interact(stage, ui.scope_id().with("stage"), Sense::click_and_drag());
    let pointer = ui.input(|i| i.pointer.interact_pos()).map(|q| cv.to_design(q));
    let nearest = |at: Pos2| -> Option<usize> {
        (0..n).map(|i| (i, to_design(places[i]).distance(at))).filter(|&(i, d)| d <= radius(places[i].depth) + 5.0).min_by(|a, b| a.1.total_cmp(&b.1)).map(|(i, _)| i)
    };
    let hovered = if resp.hovered() || resp.dragged() { st.dragging.or_else(|| pointer.and_then(nearest)) } else { None };
    if resp.drag_started() {
        st.dragging = pointer.and_then(nearest);
    }
    if resp.dragged() {
        if let Some(i) = st.dragging {
            let d = resp.drag_delta() / cv.scale;
            let (dx, dd) = (d.x / (ir.width() / 2.0), -d.y / ir.height());
            if dx != 0.0 || dd != 0.0 {
                move_singers(c, size, i, st.section_mode, dx, dd);
            }
        }
    }
    if resp.drag_stopped() {
        st.dragging = None;
    }
    if resp.secondary_clicked() {
        st.menu = pointer.and_then(nearest);
    }

    // The singers, back ones first so the front ones sit on top
    let mut order: Vec<usize> = (0..n).collect();
    order.sort_by(|&a, &b| places[b].depth.total_cmp(&places[a].depth));
    let painter = ui.painter();
    let moving_section = st.dragging.filter(|_| st.section_mode).map(|i| places[i].section);
    for i in order {
        let pl = places[i];
        let sec = (pl.section as usize).min(SECTIONS - 1);
        let at = cv.p(to_design(pl).x, to_design(pl).y);
        let r = cv.len(radius(pl.depth));
        let col = SECTION_COLORS[sec];
        let heard = gains[sec] > 0.0;
        let g = if heard { st.glow[i] } else { 0.0 };
        if g > 0.02 {
            painter.circle_filled(at, r * (1.3 + 1.1 * g), with_alpha(col, 0.28 * g));
        }
        if heard {
            painter.circle_filled(at, r, with_alpha(col, 0.5 + 0.5 * g));
        } else {
            painter.circle_stroke(at, r * 0.85, Stroke::new(cv.len(1.2), with_alpha(col, 0.4)));
        }
        let lit = hovered == Some(i) || moving_section == Some(pl.section);
        if lit {
            painter.circle_stroke(at, r + cv.len(2.0), Stroke::new(cv.len(1.5), theme::TEXT));
        }
    }
    // Who a singer is (shown whether or not tooltips are on: it's the stage's own information)
    if let (Some(i), None) = (hovered, st.dragging) {
        resp.clone().on_hover_text(describe(seed, i, places[i]));
    }
    resp.context_menu(|ui| {
        let Some(i) = st.menu else {
            ui.label("Right-click a singer to change their section.");
            return;
        };
        ui.label(egui::RichText::new(format!("Singer {}", i + 1)).strong());
        for (s, name) in SECTION_NAMES.iter().enumerate() {
            if ui.selectable_label(places[i].section as usize == s, *name).clicked() {
                set_section(c, size, i, s as u8);
                ui.close();
            }
        }
    });

    // Layouts
    let painter = ui.painter();
    painter.text(cv.p(284.0, 478.0), Align2::LEFT_CENTER, "LAYOUT", cv.font(10.0), theme::TEXT_DIM);
    for (k, l) in Layout::BUTTONS.iter().enumerate() {
        let r = pill(ui, &cv, 340.0 + k as f32 * 84.0, 466.0, 78.0, 24.0, layout == *l, l.name(), theme::ACCENT, true);
        if r.clicked() {
            if let Ok(mut s) = p.stage.write() {
                s.set_layout(size, *l);
            }
            c.shared.stage_changed();
        }
        let text = match l {
            Layout::Arc => "Arc: curved rows around the conductor, the ends brought forward.",
            Layout::Rows => "Rows: straight rows, each staggered behind the one in front.",
            Layout::Line => "Line: every singer in one line across the front.",
            _ => "Cluster: a loose crowd, scattered over the stage.",
        };
        c.tip(r, text);
    }
    if layout == Layout::Custom {
        ui.painter().text(cv.p(716.0, 478.0), Align2::RIGHT_CENTER, "custom", cv.font(10.0), theme::GOLD);
    }

    // Sections
    let mut counts = [0usize; SECTIONS];
    for pl in &places[..n] {
        counts[(pl.section as usize).min(SECTIONS - 1)] += 1;
    }
    painter_line(ui, &cv, 502.0);
    section_strips(ui, c, 284.0, 512.0, counts);
}

fn painter_line(ui: &Ui, cv: &aldebaran_kit::canvas::Canvas, y: f32) {
    ui.painter().line_segment([cv.p(284.0, y), cv.p(716.0, y)], Stroke::new(1.0, theme::GRID));
}

/// What a singer is like, in words.
fn describe(seed: u32, i: usize, place: Place) -> String {
    let [pitch, timing, timbre] = craft_tune::choir::describe(seed, i);
    let word = |v: f32, lo: &str, mid: &str, hi: &str| if v > 0.33 { hi.to_owned() } else if v < -0.33 { lo.to_owned() } else { mid.to_owned() };
    format!(
        "Singer {} · {}\n{} · {} · {}",
        i + 1,
        SECTION_NAMES[(place.section as usize).min(SECTIONS - 1)],
        word(pitch, "tends flat", "lands near the note", "tends sharp"),
        word(timing, "comes in early", "on time", "comes in late"),
        word(timbre, "deeper voice", "middle voice", "brighter voice"),
    )
}

/// Moves singer `i` (or their whole section) by `dx` across and `dd` deeper.
fn move_singers(c: &Ctx, size: usize, i: usize, section: bool, dx: f32, dd: f32) {
    let n = 4usize << size;
    if let Ok(mut s) = c.params.stage.write() {
        let a = s.arrangement(size);
        let sec = a.spots[i].section;
        // A section moves as a block: as far as its outermost singer can go
        let members: Vec<usize> = if section { (0..n).filter(|&k| a.spots[k].section == sec).collect() } else { vec![i] };
        let (mut dx, mut dd) = (dx, dd);
        for &k in &members {
            let sp = a.spots[k];
            dx = dx.clamp(-1.0 - sp.x, 1.0 - sp.x);
            dd = dd.clamp(-sp.depth, 1.0 - sp.depth);
        }
        for &k in &members {
            a.spots[k].x = (a.spots[k].x + dx).clamp(-1.0, 1.0);
            a.spots[k].depth = (a.spots[k].depth + dd).clamp(0.0, 1.0);
        }
        a.layout = Layout::Custom;
    }
    c.shared.stage_changed();
}

fn set_section(c: &Ctx, size: usize, i: usize, sec: u8) {
    if let Ok(mut s) = c.params.stage.write() {
        let a = s.arrangement(size);
        a.spots[i].section = sec;
        a.layout = Layout::Custom;
    }
    c.shared.stage_changed();
}
