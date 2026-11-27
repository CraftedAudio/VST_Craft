//! The LFO wave editor: the selected lane's wave over the oscilloscope trace, with the tool
//! strip (pointer, snap, select all, pens) on its left and the control strip below.
//!
//! Pointer: click to add a point, drag a point to move it, drag a line to bend it, click a
//! point to toggle line/curve, Shift-click to soften it, double-click to delete, Ctrl-click to
//! add a soft point, drag in empty space to select (then drag the box or its handles).
//! Pens: click to add a line, arc or S-curve; click again to repeat it; drag to size it.

use super::panels::lane_text;
use super::widgets::{chip, dropdown, icon_button, menu_item, Icon};
use super::{kind_color, Drag, Frame, SculptEditor, Tool};
use audiocrew_dsp::sculpt::patch::{Kind, Patch, Trigger};
use audiocrew_dsp::sculpt::shared::BINS;
use audiocrew_dsp::sculpt::util::Rng;
use audiocrew_dsp::sculpt::wave::{Point, PointKind, Wave};
use audiocrew_kit::theme::{mix, with_alpha};
use egui::{pos2, vec2, Align2, Color32, CornerRadius, FontId, Order, Pos2, Rect, Sense, Shape, Stroke, StrokeKind, Ui};
use nice_plug::context::gui::GuiContext;
use std::sync::atomic::Ordering;

const POINT_R: f32 = 4.5;

struct View {
    r: Rect,
}

impl View {
    fn pos(&self, x: f32, y: f32) -> Pos2 {
        pos2(self.r.left() + x * self.r.width(), self.r.bottom() - y * self.r.height())
    }

    fn xy(&self, p: Pos2) -> (f32, f32) {
        (((p.x - self.r.left()) / self.r.width()).clamp(0.0, 1.0), ((self.r.bottom() - p.y) / self.r.height()).clamp(0.0, 1.0))
    }
}

fn snap_to(v: f32, n: u32) -> f32 {
    (v * n as f32).round() / n as f32
}

/// Rows the vertical snap uses: semitones for pitch, eighths otherwise.
fn rows(k: Kind, lane: usize) -> u32 {
    match (k, lane) {
        (Kind::Pitch, _) | (Kind::Noise, 1) => 48,
        _ => 8,
    }
}

pub fn show(ed: &mut SculptEditor, ui: &mut Ui, f: Frame, gui: &GuiContext, p: &mut Patch, k: Kind) {
    let s = f.s;
    let pal = ed.pal;
    let color = kind_color(k);
    let m = p.module(k).clone();
    let b = m.band as usize;
    let li = (m.lane as usize).min(k.lanes().len().saturating_sub(1));
    if k.lanes().is_empty() {
        return;
    }
    let lane_key = (k, b as u8, li as u8);
    if ed.st.sel_lane != Some(lane_key) {
        ed.st.sel_lane = Some(lane_key);
        ed.st.sel.clear();
        ed.st.drag = Drag::None;
        ed.st.pen_last = None;
    }
    let lane = m.bands[b].lanes[li].clone();
    let cells = lane.grid.max(1) as u32;
    let snap_pref = if k == Kind::Pitch { ed.st.prefs.snap_pitch } else { ed.st.prefs.snap };
    let shift = ui.input(|i| i.modifiers.shift);
    let ctrl = ui.input(|i| i.modifiers.command);
    let alt = ui.input(|i| i.modifiers.alt);

    tool_strip(ed, ui, f, p, k, b, li);

    let v = View { r: f.r(48.0, 358.0, 884.0, 588.0) };
    let painter = ui.painter().with_clip_rect(v.r.expand(2.0));
    painter.rect_filled(v.r, CornerRadius::same((6.0 * s) as u8), pal.display);

    // Oscilloscope trace behind the wave
    let trace = ed.shared.display.trace.lock().ok().map(|t| (**t).clone());
    if let Some(t) = trace.as_ref().filter(|t| t.kind as usize == k.index()) {
        let view = match ed.st.prefs.scope_view {
            0 => if k == Kind::Volume { 3 } else { 2 },
            v => v,
        };
        let bw = v.r.width() / BINS as f32;
        let mid = v.r.center().y;
        let h = v.r.height();
        let draw_band = |lo: &[f32; BINS], hi: &[f32; BINS], col: Color32, top: f32, scale: f32, magnitude: bool| {
            for i in 0..BINS {
                if lo[i] > hi[i] {
                    continue;
                }
                let x = v.r.left() + i as f32 * bw;
                let (y0, y1) = if magnitude {
                    let a = lo[i].abs().max(hi[i].abs()).min(1.0);
                    (v.r.bottom(), v.r.bottom() - a * h)
                } else {
                    (top - hi[i].clamp(-1.0, 1.0) * scale, top - lo[i].clamp(-1.0, 1.0) * scale)
                };
                painter.rect_filled(Rect::from_min_max(pos2(x, y0.min(y1)), pos2(x + bw.max(1.0), y0.max(y1).max(y0.min(y1) + 1.0))), CornerRadius::ZERO, col);
            }
        };
        let gray = with_alpha(pal.muted, 0.22);
        let out_col = with_alpha(color, 0.28);
        match view {
            1 => {
                draw_band(&t.in_lo[0], &t.in_hi[0], gray, mid - h * 0.25, h * 0.24, false);
                draw_band(&t.out_lo[0], &t.out_hi[0], out_col, mid - h * 0.25, h * 0.24, false);
                draw_band(&t.in_lo[1], &t.in_hi[1], gray, mid + h * 0.25, h * 0.24, false);
                draw_band(&t.out_lo[1], &t.out_hi[1], out_col, mid + h * 0.25, h * 0.24, false);
            }
            3 => {
                draw_band(&t.in_lo[0], &t.in_hi[0], gray, mid, 0.0, true);
                draw_band(&t.out_lo[0], &t.out_hi[0], out_col, mid, 0.0, true);
            }
            _ => {
                draw_band(&t.in_lo[0], &t.in_hi[0], gray, mid, h * 0.48, false);
                draw_band(&t.out_lo[0], &t.out_hi[0], out_col, mid, h * 0.48, false);
            }
        }
        if m.show_sc && k == Kind::Volume {
            for i in 0..BINS {
                let a = t.sc[i].min(1.0);
                if a > 0.0 {
                    let x = v.r.left() + i as f32 * bw;
                    painter.rect_filled(Rect::from_min_max(pos2(x, v.r.bottom() - a * h), pos2(x + bw.max(1.0), v.r.bottom())), CornerRadius::ZERO, with_alpha(pal.warn, 0.18));
                }
            }
        }
    }

    // Grid
    for c in 0..=cells {
        let x = v.r.left() + v.r.width() * c as f32 / cells as f32;
        let strong = c % 4 == 0 || cells <= 4;
        painter.line_segment([pos2(x, v.r.top()), pos2(x, v.r.bottom())], Stroke::new(1.0, if strong { pal.border } else { pal.grid }));
    }
    let def = k.lanes()[li];
    if matches!((k, li), (Kind::Pitch, _) | (Kind::Noise, 1)) {
        for st in [-17.0, -12.0, -5.0, 0.0, 7.0, 12.0, 19.0f32] {
            let y = v.pos(0.0, 0.5 + st / 48.0).y;
            painter.line_segment([pos2(v.r.left(), y), pos2(v.r.right(), y)], Stroke::new(1.0, if st == 0.0 { pal.border } else { with_alpha(pal.grid, 1.0) }));
            painter.text(pos2(v.r.right() - 4.0 * s, y - 6.0 * s), Align2::RIGHT_CENTER, format!("{st:+}"), FontId::proportional(8.5 * s), pal.faint);
        }
    } else {
        for r in 1..4 {
            let y = v.pos(0.0, r as f32 / 4.0).y;
            painter.line_segment([pos2(v.r.left(), y), pos2(v.r.right(), y)], Stroke::new(1.0, if def.centered && r == 2 { pal.border } else { pal.grid }));
        }
    }
    if k == Kind::Time {
        // The start of the cycle: parallel to it, playback stands still
        painter.line_segment([v.pos(0.0, 1.0), v.pos(1.0, 0.0)], Stroke::new(1.2 * s, with_alpha(pal.muted, 0.45)));
    }
    if k == Kind::Filter && li == 1 && ed.params.filter_set.flavor.value() == crate::params::Flavor::Warm && !ed.params.filter_set.safe.value() {
        let y = v.pos(0.0, audiocrew_dsp::sculpt::fx::filter::OSC_ZONE).y;
        painter.rect_filled(Rect::from_min_max(v.r.min, pos2(v.r.right(), y)), CornerRadius::ZERO, with_alpha(audiocrew_kit::theme::accents::ORANGE, 0.12));
    }

    // Chance bars
    let show_chance = ed.st.chance_edit || lane.chance_active();
    if show_chance {
        for c in 0..cells.min(64) {
            let ch = lane.chance.get(c as usize).copied().unwrap_or(100) as f32 / 100.0;
            let x0 = v.r.left() + v.r.width() * c as f32 / cells as f32;
            let x1 = v.r.left() + v.r.width() * (c + 1) as f32 / cells as f32;
            let h = v.r.height() * 0.22 * ch;
            let a = if ed.st.chance_edit { 0.45 } else { 0.18 };
            painter.rect_filled(Rect::from_min_max(pos2(x0 + 2.0, v.r.bottom() - h), pos2(x1 - 2.0, v.r.bottom())), CornerRadius::same(2), with_alpha(pal.accent, a));
            if ed.st.chance_edit {
                painter.text(pos2((x0 + x1) * 0.5, v.r.bottom() - h - 7.0 * s), Align2::CENTER_CENTER, format!("{:.0}", ch * 100.0), FontId::proportional(8.5 * s), pal.muted);
            }
        }
    }

    // Modulation trace
    if let Some(t) = trace.as_ref().filter(|t| t.kind as usize == k.index()) {
        let vals = &t.value[li];
        let mut seg: Vec<Pos2> = Vec::new();
        for (i, &val) in vals.iter().enumerate() {
            if val.is_finite() {
                seg.push(v.pos((i as f32 + 0.5) / BINS as f32, val));
            } else if seg.len() > 1 {
                painter.add(Shape::line(std::mem::take(&mut seg), Stroke::new(3.0 * s, with_alpha(color, 0.30))));
            } else {
                seg.clear();
            }
        }
        if seg.len() > 1 {
            painter.add(Shape::line(seg, Stroke::new(3.0 * s, with_alpha(color, 0.30))));
        }
    }

    // The wave (after the control's shift, clipped)
    let shift_v = ed.params.module(k).bands[b].shift(li).value();
    let mut table = vec![0.0; 600];
    lane.wave.render(&mut table);
    let pts: Vec<Pos2> = table.iter().enumerate().map(|(i, y)| v.pos(i as f32 / (table.len() - 1) as f32, y + 0.0)).collect();
    if shift_v.abs() > 1e-4 {
        let shifted: Vec<Pos2> = table.iter().enumerate().map(|(i, y)| v.pos(i as f32 / (table.len() - 1) as f32, (y + shift_v).clamp(0.0, 1.0))).collect();
        painter.add(Shape::line(pts.clone(), Stroke::new(1.0 * s, with_alpha(color, 0.35))));
        painter.add(Shape::line(shifted, Stroke::new(2.4 * s, color)));
    } else {
        painter.add(Shape::line(pts, Stroke::new(2.4 * s, color)));
    }

    // Playhead
    let phase = ed.shared.display.phase[b].load(Ordering::Relaxed);
    if phase.is_finite() {
        let x = v.r.left() + phase.clamp(0.0, 1.0) * v.r.width();
        painter.line_segment([pos2(x, v.r.top()), pos2(x, v.r.bottom())], Stroke::new(1.2 * s, with_alpha(pal.text, 0.6)));
        let val = ed.shared.display.value[b][li].load(Ordering::Relaxed);
        if val.is_finite() {
            painter.circle_filled(pos2(x, v.pos(0.0, val).y), 3.5 * s, pal.text);
        }
    }

    // End marker (one-shot)
    let timing = m.bands[m.timing_band(b)].timing;
    let mut end_drag = None;
    if timing.trigger != Trigger::Sync && !timing.looping {
        let x = v.r.left() + timing.end * v.r.width();
        painter.line_segment([pos2(x, v.r.top()), pos2(x, v.r.bottom())], Stroke::new(1.5 * s, pal.warn));
        let handle = Rect::from_center_size(pos2(x, v.r.bottom() - 7.0 * s), vec2(12.0 * s, 14.0 * s));
        painter.rect_filled(handle, CornerRadius::same(2), pal.warn);
        let hr = ui.interact(handle.expand(3.0), ui.scope_id().with("end_marker"), Sense::drag());
        if hr.dragged() {
            if let Some(pos) = ui.input(|i| i.pointer.interact_pos()) {
                end_drag = Some(v.xy(pos).0);
            }
        }
        ed.hint(&hr, "End marker: where a one-shot LFO stops and holds");
    }
    if let Some(e) = end_drag {
        let mm = p.module_mut(k);
        let tb = mm.timing_band(b);
        if mm.link {
            for band in &mut mm.bands {
                band.timing.end = e;
            }
        } else {
            mm.bands[tb].timing.end = e;
        }
    }

    // Points
    let wave = &lane.wave;
    let pointer = ui.input(|i| i.pointer.hover_pos());
    let hovered_point = pointer.filter(|pp| v.r.expand(6.0).contains(*pp)).and_then(|pp| {
        wave.points.iter().enumerate().map(|(i, q)| (i, v.pos(q.x, q.y).distance(pp))).filter(|(_, d)| *d < 8.0 * s).min_by(|a, b| a.1.total_cmp(&b.1)).map(|(i, _)| i)
    });
    for (i, q) in wave.points.iter().enumerate() {
        let c = v.pos(q.x, q.y);
        let sel = ed.st.sel.contains(&i);
        let hov = hovered_point == Some(i);
        let r = POINT_R * s * if hov { 1.3 } else { 1.0 };
        let fill = if sel { pal.text } else { color };
        match q.kind {
            PointKind::Hard => {
                painter.circle_filled(c, r, fill);
            }
            PointKind::Medium => {
                painter.circle_filled(c, r, pal.display);
                painter.circle_stroke(c, r, Stroke::new(1.6 * s, fill));
                painter.circle_filled(c, r * 0.45, fill);
            }
            PointKind::Soft => {
                painter.circle_filled(c, r, pal.display);
                painter.circle_stroke(c, r, Stroke::new(1.6 * s, fill));
            }
        }
    }

    // Selection box
    let sel_bounds = if ed.st.sel.len() >= 2 {
        let xs: Vec<f32> = ed.st.sel.iter().filter_map(|&i| wave.points.get(i)).map(|q| q.x).collect();
        let ys: Vec<f32> = ed.st.sel.iter().filter_map(|&i| wave.points.get(i)).map(|q| q.y).collect();
        if xs.is_empty() {
            None
        } else {
            Some([xs.iter().copied().fold(1.0, f32::min), xs.iter().copied().fold(0.0, f32::max), ys.iter().copied().fold(1.0, f32::min), ys.iter().copied().fold(0.0, f32::max)])
        }
    } else {
        None
    };
    let handles = sel_bounds.map(|bb| {
        let rr = Rect::from_min_max(v.pos(bb[0], bb[3]), v.pos(bb[1], bb[2])).expand(6.0 * s);
        painter.rect_stroke(rr, CornerRadius::ZERO, Stroke::new(1.0, with_alpha(pal.text, 0.6)), StrokeKind::Outside);
        let hs = 7.0 * s;
        let hr = [
            Rect::from_center_size(rr.left_center(), vec2(hs, hs)),
            Rect::from_center_size(rr.right_center(), vec2(hs, hs)),
            Rect::from_center_size(rr.center_top(), vec2(hs, hs)),
            Rect::from_center_size(rr.center_bottom(), vec2(hs, hs)),
        ];
        for h in &hr {
            painter.rect_filled(*h, CornerRadius::ZERO, pal.text);
        }
        (rr, hr)
    });

    // ----- Interaction -----
    let resp = ui.interact(v.r, ui.scope_id().with("wave_area"), Sense::click_and_drag());
    let mut new_wave: Option<Wave> = None;
    let mut new_chance: Option<Vec<u8>> = None;
    let tool = if shift && ed.st.tool != Tool::Pointer { Tool::Pointer } else { ed.st.tool };
    let snap = snap_pref != shift || ed.st.tool != Tool::Pointer;
    let nrows = rows(k, li);
    let snap_xy = |x: f32, y: f32, on: bool| if on { (snap_to(x, cells), snap_to(y, nrows)) } else { (x, y) };

    if resp.drag_started() {
        let start = resp.interact_pointer_pos().unwrap_or_default();
        if ed.st.chance_edit {
            ed.st.drag = Drag::Chance;
        } else if tool != Tool::Pointer {
            let (x, y) = v.xy(start);
            let x0 = (x * cells as f32).floor() / cells as f32;
            let (_, y0) = snap_xy(x0, y, true);
            ed.st.drag = Drag::Pen { x0, y0, x1: x0 + ed.st.pen_cells as f32 / cells as f32, y1: (y0 + ed.st.pen_dy).clamp(0.0, 1.0) };
        } else if let Some((i, _)) = handles.and_then(|(_, hr)| hr.iter().enumerate().find(|(_, h)| h.expand(3.0).contains(start)).map(|(i, h)| (i, *h))) {
            let start_pts = ed.st.sel.iter().filter_map(|&j| wave.points.get(j).map(|q| (j, q.x, q.y))).collect();
            ed.st.drag = Drag::Scale { side: i as u8, start: start_pts, bounds: sel_bounds.unwrap_or([0.0, 1.0, 0.0, 1.0]), from: start };
        } else if let Some(i) = hovered_point {
            if !ed.st.sel.contains(&i) {
                if ctrl {
                    ed.st.sel.push(i);
                } else {
                    ed.st.sel = vec![i];
                }
            }
            let start_pts = ed.st.sel.iter().filter_map(|&j| wave.points.get(j).map(|q| (j, q.x, q.y))).collect();
            ed.st.drag = Drag::Points { start: start_pts, from: start };
        } else if handles.is_some_and(|(rr, _)| rr.contains(start)) {
            let start_pts = ed.st.sel.iter().filter_map(|&j| wave.points.get(j).map(|q| (j, q.x, q.y))).collect();
            ed.st.drag = Drag::Points { start: start_pts, from: start };
        } else {
            // On the line: bend that segment; elsewhere: select
            let (x, y) = v.xy(start);
            let near = (wave.raw_at(x) - y).abs() * v.r.height() < 8.0 * s;
            let seg = wave.points.iter().rposition(|q| q.x <= x).unwrap_or(0).min(wave.points.len().saturating_sub(2));
            if near && wave.points.len() >= 2 && (wave.points[seg + 1].x - wave.points[seg].x) > 1e-4 {
                ed.st.drag = Drag::Curve { point: seg, start: wave.points[seg].curve, from: start.y };
            } else {
                ed.st.drag = Drag::Select { from: start };
                ed.st.sel.clear();
            }
        }
    }
    if resp.dragged() {
        let pos = resp.interact_pointer_pos().unwrap_or_default();
        match ed.st.drag.clone() {
            Drag::Points { start, from } => {
                let mut dx = (pos.x - from.x) / v.r.width();
                let mut dy = (from.y - pos.y) / v.r.height();
                if alt && ctrl {
                    dy = 0.0;
                } else if alt {
                    dx = 0.0;
                }
                let mut wv = wave.clone();
                let mut order: Vec<&(usize, f32, f32)> = start.iter().collect();
                order.sort_by(|a, b| if dx > 0.0 { b.0.cmp(&a.0) } else { a.0.cmp(&b.0) });
                for &&(i, x, y) in &order {
                    let (nx, ny) = snap_xy(x + dx, y + dy, snap);
                    wv.move_point(i, nx, ny.clamp(0.0, 1.0));
                }
                new_wave = Some(wv);
            }
            Drag::Curve { point, start, from } => {
                let mut wv = wave.clone();
                if let Some(q) = wv.points.get_mut(point) {
                    let rising = wave.points.get(point + 1).is_some_and(|n| n.y >= q.y);
                    let d = (pos.y - from) / v.r.height() * 2.5;
                    q.curve = (start + if rising { d } else { -d }).clamp(-1.0, 1.0);
                }
                new_wave = Some(wv);
            }
            Drag::Scale { side, start, bounds, from } => {
                let mut wv = wave.clone();
                let [x0, x1, y0, y1] = bounds;
                let (cx, cy) = (0.5 * (x0 + x1), 0.5 * (y0 + y1));
                let dxn = (pos.x - from.x) / v.r.width();
                let dyn_ = (from.y - pos.y) / v.r.height();
                for &(i, x, y) in &start {
                    let (mut nx, mut ny) = (x, y);
                    match side {
                        0 | 1 if ctrl => {
                            // Skew: shift vertically in proportion to the position across
                            let t = if x1 > x0 { (x - x0) / (x1 - x0) } else { 0.5 };
                            let w = if side == 0 { 1.0 - t } else { t };
                            ny = y + dyn_ * w;
                        }
                        0 => {
                            let anchor = if alt { cx } else { x1 };
                            let span = x1 - x0;
                            let ns = (span - dxn * if alt { 2.0 } else { 1.0 }).max(0.001);
                            nx = anchor + (x - anchor) * ns / span.max(1e-4);
                        }
                        1 => {
                            let anchor = if alt { cx } else { x0 };
                            let span = x1 - x0;
                            let ns = (span + dxn * if alt { 2.0 } else { 1.0 }).max(0.001);
                            nx = anchor + (x - anchor) * ns / span.max(1e-4);
                        }
                        2 => {
                            let anchor = if alt { cy } else { y0 };
                            let span = (y1 - y0).max(1e-4);
                            let ns = span + dyn_ * if alt { 2.0 } else { 1.0 };
                            ny = anchor + (y - anchor) * ns / span;
                        }
                        _ => {
                            let anchor = if alt { cy } else { y1 };
                            let span = (y1 - y0).max(1e-4);
                            let ns = span - dyn_ * if alt { 2.0 } else { 1.0 };
                            ny = anchor + (y - anchor) * ns / span;
                        }
                    }
                    if let Some(q) = wv.points.get_mut(i) {
                        if i != 0 && i + 1 != wave.points.len() {
                            q.x = nx.clamp(0.0, 1.0);
                        }
                        q.y = ny.clamp(0.0, 1.0);
                    }
                }
                // Keep the order without losing the selection's indices
                let mut idx: Vec<usize> = (0..wv.points.len()).collect();
                idx.sort_by(|a, b| wv.points[*a].x.total_cmp(&wv.points[*b].x).then(a.cmp(b)));
                if idx.iter().enumerate().any(|(n, &i)| n != i) {
                    let sorted: Vec<Point> = idx.iter().map(|&i| wv.points[i]).collect();
                    ed.st.sel = ed.st.sel.iter().filter_map(|&old| idx.iter().position(|&i| i == old)).collect();
                    wv.points = sorted;
                    if let Drag::Scale { start, .. } = &mut ed.st.drag {
                        for e in start.iter_mut() {
                            if let Some(np) = idx.iter().position(|&i| i == e.0) {
                                e.0 = np;
                            }
                        }
                    }
                }
                new_wave = Some(wv);
            }
            Drag::Select { from } => {
                let rr = Rect::from_two_pos(from, pos);
                painter.rect_filled(rr, CornerRadius::ZERO, with_alpha(pal.accent, 0.08));
                painter.rect_stroke(rr, CornerRadius::ZERO, Stroke::new(1.0, with_alpha(pal.accent, 0.6)), StrokeKind::Inside);
                ed.st.sel = wave.points.iter().enumerate().filter(|(_, q)| rr.contains(v.pos(q.x, q.y))).map(|(i, _)| i).collect();
            }
            Drag::Pen { x0, y0, .. } => {
                let (x, y) = v.xy(pos);
                let w_cells = ((x - x0) * cells as f32).round() as i32;
                let w_cells = if w_cells == 0 { 1 } else { w_cells };
                let (_, y1) = snap_xy(x, y, true);
                ed.st.drag = Drag::Pen { x0, y0, x1: x0 + w_cells as f32 / cells as f32, y1 };
            }
            Drag::Chance => {
                let (x, y) = v.xy(pos);
                let c = ((x * cells as f32) as usize).min(cells as usize - 1);
                let mut ch = lane.chance.clone();
                ch.resize(cells as usize, 100);
                ch[c] = ((y / 0.22).clamp(0.0, 1.0) * 100.0).round() as u8;
                new_chance = Some(ch);
            }
            Drag::None => {}
        }
    }
    if resp.drag_stopped() {
        if let Drag::Pen { x0, y0, x1, y1 } = ed.st.drag {
            let wv = pen_shape(wave, ed.st.tool, x0, y0, x1, y1);
            ed.st.pen_cells = ((x1 - x0) * cells as f32).round() as i32;
            ed.st.pen_dy = y1 - y0;
            ed.st.pen_last = Some((x1.max(x0), y0));
            new_wave = Some(wv);
        }
        ed.st.drag = Drag::None;
    }
    if resp.clicked() && !ed.st.chance_edit {
        let pos = resp.interact_pointer_pos().unwrap_or_default();
        let (x, y) = v.xy(pos);
        if tool == Tool::Pointer {
            if let Some(i) = hovered_point {
                let mut wv = wave.clone();
                let q = &mut wv.points[i];
                q.kind = if shift {
                    PointKind::Medium
                } else if q.kind == PointKind::Hard {
                    PointKind::Soft
                } else {
                    PointKind::Hard
                };
                ed.st.sel = vec![i];
                new_wave = Some(wv);
            } else {
                let (nx, ny) = snap_xy(x, y, snap);
                let mut wv = wave.clone();
                let i = wv.insert(Point::new(nx, ny).with_kind(if ctrl { PointKind::Soft } else { PointKind::Hard }));
                ed.st.sel = vec![i];
                new_wave = Some(wv);
            }
        } else {
            // Pens: a click adds the shape; clicking again in place repeats it after the last
            let x0 = match ed.st.pen_last {
                Some((last_x, _)) if (snap_to(x, cells) - last_x).abs() < 0.5 / cells as f32 || ((x * cells as f32).floor() / cells as f32 - (last_x - ed.st.pen_cells.unsigned_abs() as f32 / cells as f32)).abs() < 1e-4 => last_x,
                _ => (x * cells as f32).floor() / cells as f32,
            };
            let (_, y0) = match ed.st.pen_last {
                Some((last_x, ly)) if (x0 - last_x).abs() < 1e-5 => (0.0, ly),
                _ => snap_xy(x, y, true),
            };
            let x1 = (x0 + ed.st.pen_cells as f32 / cells as f32).clamp(0.0, 1.0);
            let y1 = (y0 + ed.st.pen_dy).clamp(0.0, 1.0);
            new_wave = Some(pen_shape(wave, ed.st.tool, x0, y0, x1, y1));
            ed.st.pen_last = Some((x1.max(x0), y0));
        }
    }
    if resp.double_clicked() && tool == Tool::Pointer {
        if let Some(i) = hovered_point {
            let mut wv = wave.clone();
            wv.remove(i);
            ed.st.sel.clear();
            new_wave = Some(wv);
        }
    }
    if resp.secondary_clicked() {
        let pos = resp.interact_pointer_pos().unwrap_or_default();
        match hovered_point {
            Some(i) => ed.st.point_menu = Some((i, pos)),
            None => ed.st.wave_menu = Some(pos),
        }
    }

    // Pen preview
    if tool != Tool::Pointer && !ed.st.chance_edit {
        let preview = match ed.st.drag {
            Drag::Pen { x0, y0, x1, y1 } => Some((x0, y0, x1, y1)),
            _ => pointer.filter(|pp| v.r.contains(*pp)).map(|pp| {
                let (x, y) = v.xy(pp);
                let x0 = (x * cells as f32).floor() / cells as f32;
                let (_, y0) = snap_xy(x, y, true);
                (x0, y0, (x0 + ed.st.pen_cells as f32 / cells as f32).clamp(0.0, 1.0), (y0 + ed.st.pen_dy).clamp(0.0, 1.0))
            }),
        };
        if let Some((x0, y0, x1, y1)) = preview {
            let shape = pen_points(ed.st.tool, x0, y0, x1, y1);
            let mut tw = Wave::flat(0.0);
            tw.points = shape.clone();
            let n = 40;
            let (a, z) = (x0.min(x1), x0.max(x1));
            let pts: Vec<Pos2> = (0..=n).map(|i| {
                let x = a + (z - a) * i as f32 / n as f32;
                v.pos(x, seg_value(&shape, x))
            }).collect();
            painter.add(Shape::line(pts, Stroke::new(2.0 * s, with_alpha(pal.text, 0.8))));
        }
    }

    // Hover help: the point's position and value
    if let Some(i) = hovered_point {
        let q = wave.points[i];
        let period = ed.period_s(&m, b);
        let txt = format!("Point at {:.2} of the cycle ({:.0} ms): {}", q.x, q.x * period * 1000.0, lane_text(ed, k, li, (q.y + shift_v).clamp(0.0, 1.0), period));
        ed.st.help = txt;
    } else {
        ed.hint(&resp, match tool {
            Tool::Pointer => "Click: add a point. Drag a point: move. Drag the line: bend. Click a point: line/curve. Double-click: delete. Right-click: menu",
            _ => "Click: add the shape. Click again: repeat it. Drag: size it. Shift: pointer",
        });
    }

    // Axis labels
    let period = ed.period_s(&m, b);
    let top = lane_text(ed, k, li, 1.0, period);
    let bottom = lane_text(ed, k, li, 0.0, period);
    painter.text(pos2(v.r.left() + 4.0 * s, v.r.top() + 8.0 * s), Align2::LEFT_CENTER, top, FontId::proportional(9.5 * s), pal.faint);
    painter.text(pos2(v.r.left() + 4.0 * s, v.r.bottom() - 8.0 * s), Align2::LEFT_CENTER, bottom, FontId::proportional(9.5 * s), pal.faint);

    if let Some(wv) = new_wave {
        p.module_mut(k).bands[b].lanes[li].wave = wv;
    }
    if let Some(ch) = new_chance {
        p.module_mut(k).bands[b].lanes[li].chance = ch;
    }

    control_strip(ed, ui, f, gui, p, k, b, li, cells);
    menus(ed, ui, f, p, k, b, li, cells);
    let _ = mix(pal.panel, pal.text, 0.0);
}

/// The value of a shape's points at `x` (straight or bent segments).
fn seg_value(pts: &[Point], x: f32) -> f32 {
    if pts.is_empty() {
        return 0.0;
    }
    let i = pts.iter().rposition(|q| q.x <= x).unwrap_or(0).min(pts.len().saturating_sub(2));
    if pts.len() < 2 {
        return pts[0].y;
    }
    let (a, b) = (pts[i], pts[i + 1]);
    let w = b.x - a.x;
    if w.abs() < 1e-7 {
        return b.y;
    }
    let t = ((x - a.x) / w).clamp(0.0, 1.0);
    a.y + (b.y - a.y) * audiocrew_dsp::sculpt::wave::bend(t, a.curve)
}

/// The points of a pen shape from (x0, y0) to (x1, y1), left to right.
fn pen_points(tool: Tool, x0: f32, y0: f32, x1: f32, y1: f32) -> Vec<Point> {
    let (xa, ya, xb, yb) = if x1 >= x0 { (x0, y0, x1, y1) } else { (x1, y1, x0, y0) };
    match tool {
        Tool::Line | Tool::Pointer => vec![Point::new(xa, ya), Point::new(xb, yb)],
        Tool::Arc => {
            // Bulging upward when rising, like a quarter of a circle
            let c = if yb >= ya { -0.6 } else { 0.6 };
            vec![Point::new(xa, ya).with_curve(c), Point::new(xb, yb)]
        }
        Tool::SCurve => {
            let xm = 0.5 * (xa + xb);
            let ym = 0.5 * (ya + yb);
            let c = if yb >= ya { 0.55 } else { -0.55 };
            vec![Point::new(xa, ya).with_curve(c), Point::new(xm, ym).with_curve(-c), Point::new(xb, yb)]
        }
    }
}

fn pen_shape(wave: &Wave, tool: Tool, x0: f32, y0: f32, x1: f32, y1: f32) -> Wave {
    let pts = pen_points(tool, x0.clamp(0.0, 1.0), y0, x1.clamp(0.0, 1.0), y1);
    let (a, z) = (x0.min(x1).clamp(0.0, 1.0), x0.max(x1).clamp(0.0, 1.0));
    let mut wv = wave.clone();
    // Keep the wave continuous up to the shape: a step into its start
    let before = wv.raw_at(a);
    let mut all = Vec::new();
    if a > 0.0 && (before - pts[0].y).abs() > 1e-4 {
        all.push(Point::new(a, before));
    }
    all.extend(pts);
    let after = wv.raw_at(z);
    if z < 1.0 && (after - all.last().map_or(after, |q| q.y)).abs() > 1e-4 {
        all.push(Point::new(z, after));
    }
    wv.replace_range(a, z, &all);
    wv
}

fn tool_strip(ed: &mut SculptEditor, ui: &mut Ui, f: Frame, p: &mut Patch, k: Kind, b: usize, li: usize) {
    let s = f.s;
    let pal = ed.pal;
    let color = kind_color(k);
    let x0 = 12.0;
    let mut y = 358.0;
    let mut btn = |ed: &mut SculptEditor, ui: &mut Ui, icon: Icon, on: bool, tip: &str| {
        let r = icon_button(ui, f.r(x0, y, x0 + 30.0, y + 30.0), ("tool", icon as u8), icon, on, color, &pal, s);
        ed.hint(&r, tip);
        y += 34.0;
        r.clicked()
    };
    if btn(ed, ui, Icon::Pointer, ed.st.tool == Tool::Pointer, "Pointer: add, move, bend and select points (no snapping unless Snap is on)") {
        ed.st.tool = Tool::Pointer;
    }
    let snap_on = if k == Kind::Pitch { ed.st.prefs.snap_pitch } else { ed.st.prefs.snap };
    if btn(ed, ui, Icon::Snap, snap_on, "Snap to grid (Pitch has its own setting, to stay on semitones). Hold Shift for the opposite") {
        if k == Kind::Pitch {
            ed.st.prefs.snap_pitch = !snap_on;
        } else {
            ed.st.prefs.snap = !snap_on;
        }
        ed.st.prefs.save();
    }
    if btn(ed, ui, Icon::SelectAll, !ed.st.sel.is_empty(), "Select all points (then drag the box or its handles to move and scale)") {
        let n = p.module(k).bands[b].lanes[li].wave.points.len();
        ed.st.sel = (0..n).collect();
        ed.st.tool = Tool::Pointer;
    }
    y += 6.0;
    for (icon, tool, tip) in [
        (Icon::Line, Tool::Line, "Line pen: click to add a line, again to repeat, drag to size. Always snaps"),
        (Icon::Arc, Tool::Arc, "Arc pen: curved ramps"),
        (Icon::SCurve, Tool::SCurve, "S-curve pen: smooth steps"),
    ] {
        let r = icon_button(ui, f.r(x0, y, x0 + 30.0, y + 30.0), ("pen", icon as u8), icon, ed.st.tool == tool, color, &pal, s);
        if r.clicked() {
            ed.st.tool = tool;
            ed.st.pen_last = None;
        }
        ed.hint(&r, tip);
        y += 34.0;
    }
}

#[allow(clippy::too_many_arguments)]
fn control_strip(ed: &mut SculptEditor, ui: &mut Ui, f: Frame, gui: &GuiContext, p: &mut Patch, k: Kind, b: usize, li: usize, cells: u32) {
    let s = f.s;
    let pal = ed.pal;
    let color = kind_color(k);
    let shift = ui.input(|i| i.modifiers.shift);
    let wave = p.module(k).bands[b].lanes[li].wave.clone();
    let sel: Option<Vec<usize>> = if ed.st.sel.is_empty() { None } else { Some(ed.st.sel.clone()) };
    let sel_ref = sel.as_deref();
    let mut x = 48.0;
    let y0 = 592.0;
    let y1 = 614.0;
    let mut out: Option<Wave> = None;
    let mut button = |ed: &mut SculptEditor, ui: &mut Ui, icon: Icon, tip: &str| {
        let r = icon_button(ui, f.r(x, y0, x + 26.0, y1), ("ctl", icon as u8), icon, false, color, &pal, s);
        ed.hint(&r, tip);
        x += 29.0;
        r.clicked()
    };
    if button(ed, ui, Icon::Delete, "Delete the selected points, or all of them (back to a flat line)") {
        let mut wv = wave.clone();
        match sel_ref {
            Some(sl) => {
                let mut idx = sl.to_vec();
                idx.sort_unstable_by(|a, b| b.cmp(a));
                for i in idx {
                    wv.remove(i);
                }
            }
            None => wv = Wave::flat(k.lanes()[li].neutral),
        }
        ed.st.sel.clear();
        out = Some(wv);
    }
    if button(ed, ui, Icon::Random, "Randomize the points (or the selection). Shift: up and down only, keeping the rhythm") {
        let mut wv = wave.clone();
        let seed = ui.input(|i| i.time.to_bits() as u32) | 1;
        let mut rng = Rng::new(seed);
        let snap = if k == Kind::Pitch { ed.st.prefs.snap_pitch } else { ed.st.prefs.snap };
        wv.randomize(sel_ref, shift, snap.then_some(cells), &mut rng);
        out = Some(wv);
    }
    if button(ed, ui, Icon::Double, "Double time (Shift: triple)") {
        let mut wv = wave.clone();
        wv.repeat(if shift { 3 } else { 2 }, sel_ref);
        ed.st.sel.clear();
        out = Some(wv);
    }
    let step = 1.0 / cells as f32 * if shift { 1.0 / 16.0 } else { 1.0 };
    if button(ed, ui, Icon::Left, "Move the wave (or the selection) one grid step left (Shift: 1/16 step)") {
        let mut wv = wave.clone();
        wv.shift(-step, sel_ref);
        out = Some(wv);
    }
    if button(ed, ui, Icon::Right, "Move the wave (or the selection) one grid step right (Shift: 1/16 step)") {
        let mut wv = wave.clone();
        wv.shift(step, sel_ref);
        out = Some(wv);
    }
    if button(ed, ui, Icon::Undo, "Undo") && ed.undo.can_undo() {
        ed.undo.undo(gui);
    }
    if button(ed, ui, Icon::Redo, "Redo") && ed.undo.can_redo() {
        ed.undo.redo(gui);
    }
    if button(ed, ui, Icon::More, "Wave and oscilloscope menu (also right-click in the editor)") {
        let pos = f.r(x - 29.0, y1, x, y1 + 1.0).left_top();
        ed.st.wave_menu = Some(pos);
    }
    // Grid
    x += 10.0;
    let lane = p.module(k).bands[b].lanes[li].clone();
    let mut grid = None;
    let resp = dropdown(ui, f.r(x, y0, x + 96.0, y1), "grid", &format!("Grid {}", lane.grid), color, &pal, s, 110.0 * s, |ui| {
        for g in [1u8, 2, 3, 4, 6, 8, 12, 16, 24, 32, 48, 64] {
            if menu_item(ui, &format!("{g} steps"), lane.grid == g, color) {
                grid = Some(g);
                return true;
            }
        }
        false
    });
    ed.hint(&resp, "Grid steps per cycle: for snapping, pens, swing and chance (12, 24 and 48 give triplets)");
    if let Some(g) = grid {
        p.module_mut(k).bands[b].lanes[li].grid = g;
    }
    x += 102.0;
    let r = chip(ui, f.r(x, y0, x + 70.0, y1), "chance_edit", "Chance", ed.st.chance_edit, pal.accent, &pal, s);
    if r.clicked() {
        ed.st.chance_edit = !ed.st.chance_edit;
    }
    ed.hint(&r, "Chance: paint how likely each grid step is to play (below 100 %, a step sometimes rests at the neutral value)");
    x += 74.0;
    if lane.chance_active() {
        let r = chip(ui, f.r(x, y0, x + 64.0, y1), "chance_reset", "All 100", false, pal.accent, &pal, s);
        if r.clicked() {
            p.module_mut(k).bands[b].lanes[li].chance.clear();
        }
        ed.hint(&r, "Every step plays again");
    }
    if let Some(wv) = out {
        p.module_mut(k).bands[b].lanes[li].wave = wv;
    }
}

#[allow(clippy::too_many_arguments)]
fn menus(ed: &mut SculptEditor, ui: &mut Ui, f: Frame, p: &mut Patch, k: Kind, b: usize, li: usize, cells: u32) {
    let s = f.s;
    let shift = ui.input(|i| i.modifiers.shift);
    let wave = p.module(k).bands[b].lanes[li].wave.clone();
    let sel: Option<Vec<usize>> = if ed.st.sel.is_empty() { None } else { Some(ed.st.sel.clone()) };
    if let Some((i, pos)) = ed.st.point_menu {
        let mut close = false;
        let area = egui::Area::new(egui::Id::unique("point_menu")).order(Order::Foreground).fixed_pos(pos).show(ui.ctx(), |ui| {
            egui::Frame::popup(ui.style()).show(ui, |ui| {
                ui.set_min_width(120.0 * s);
                let mut wv = wave.clone();
                if let Some(q) = wv.points.get_mut(i) {
                    for (name, kind) in [("Hard", PointKind::Hard), ("Medium", PointKind::Medium), ("Soft", PointKind::Soft)] {
                        if menu_item(ui, name, q.kind == kind, kind_color(k)) {
                            q.kind = kind;
                            p.module_mut(k).bands[b].lanes[li].wave = wv.clone();
                            close = true;
                            break;
                        }
                    }
                }
                ui.separator();
                if menu_item(ui, "Delete", false, kind_color(k)) {
                    let mut wv = wave.clone();
                    wv.remove(i);
                    p.module_mut(k).bands[b].lanes[li].wave = wv;
                    ed.st.sel.clear();
                    close = true;
                }
            });
        });
        if close || (ui.input(|i| i.pointer.any_pressed()) && !area.response.rect.contains(ui.input(|i| i.pointer.interact_pos().unwrap_or_default()))) {
            ed.st.point_menu = None;
        }
    }
    if let Some(pos) = ed.st.wave_menu {
        let mut close = false;
        let color = kind_color(k);
        let area = egui::Area::new(egui::Id::unique("wave_menu")).order(Order::Foreground).fixed_pos(pos).show(ui.ctx(), |ui| {
            egui::Frame::popup(ui.style()).show(ui, |ui| {
                ui.set_min_width(200.0 * s);
                ui.label(egui::RichText::new("Wave").strong());
                let set = |p: &mut Patch, wv: Wave| p.module_mut(k).bands[b].lanes[li].wave = wv;
                if menu_item(ui, "Select all points", false, color) {
                    ed.st.sel = (0..wave.points.len()).collect();
                    close = true;
                }
                if menu_item(ui, "Move points to grid", false, color) {
                    let mut wv = wave.clone();
                    wv.snap(cells, rows(k, li), sel.as_deref());
                    set(p, wv);
                    close = true;
                }
                if menu_item(ui, "Flip horizontal", false, color) {
                    let mut wv = wave.clone();
                    wv.flip_h(sel.as_deref());
                    ed.st.sel.clear();
                    set(p, wv);
                    close = true;
                }
                if menu_item(ui, "Flip vertical", false, color) {
                    let mut wv = wave.clone();
                    wv.flip_v(sel.as_deref());
                    set(p, wv);
                    close = true;
                }
                if menu_item(ui, "Copy wave", false, color) {
                    ed.st.clipboard = Some(wave.clone());
                    if let Ok(t) = serde_json::to_string(&wave) {
                        ui.ctx().copy_text(format!("SoundSculptorWave:{t}"));
                    }
                    close = true;
                }
                if menu_item(ui, "Paste wave (Shift: keep height)", false, color) {
                    if let Some(mut wv) = ed.st.clipboard.clone() {
                        if shift {
                            let (lo, hi) = wave.min_max();
                            wv.fit_to(lo, hi);
                        }
                        set(p, wv);
                    }
                    close = true;
                }
                ui.separator();
                ui.label(egui::RichText::new("Grid").strong());
                let lane = p.module(k).bands[b].lanes[li].clone();
                let triplet = lane.grid.is_multiple_of(3);
                if menu_item(ui, "Triplet", triplet, color) {
                    let g = if triplet { (lane.grid as u32 * 4 / 3).clamp(1, 64) } else { (lane.grid as u32 * 3 / 4).clamp(3, 48) };
                    p.module_mut(k).bands[b].lanes[li].grid = g as u8;
                    close = true;
                }
                let snap_default = if k == Kind::Pitch { ed.st.prefs.snap_pitch } else { ed.st.prefs.snap };
                let label = if k == Kind::Pitch { "Snap Pitch by default" } else { "Snap on by default" };
                if menu_item(ui, label, snap_default, color) {
                    if k == Kind::Pitch {
                        ed.st.prefs.snap_pitch = !snap_default;
                    } else {
                        ed.st.prefs.snap = !snap_default;
                    }
                    ed.st.prefs.save();
                    close = true;
                }
                ui.separator();
                ui.label(egui::RichText::new("Oscilloscope").strong());
                for (i, name) in ["Auto", "Stereo", "Combined", "Magnitude"].iter().enumerate() {
                    if menu_item(ui, name, ed.st.prefs.scope_view as usize == i, color) {
                        ed.st.prefs.scope_view = i as u8;
                        ed.st.prefs.save();
                        close = true;
                    }
                }
                if k == Kind::Volume {
                    let mut sc = p.module(k).show_sc;
                    if ui.checkbox(&mut sc, "Show side chain").changed() {
                        p.module_mut(k).show_sc = sc;
                    }
                }
            });
        });
        if close || (ui.input(|i| i.pointer.any_pressed()) && !area.response.rect.contains(ui.input(|i| i.pointer.interact_pos().unwrap_or_default())) && !ui.input(|i| i.pointer.secondary_pressed())) {
            ed.st.wave_menu = None;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pens_make_valid_waves() {
        let w = Wave::flat(0.5);
        for tool in [Tool::Line, Tool::Arc, Tool::SCurve] {
            let out = pen_shape(&w, tool, 0.25, 1.0, 0.5, 0.0);
            assert_eq!(out.points[0].x, 0.0);
            assert_eq!(out.points.last().unwrap().x, 1.0);
            assert!((out.raw_at(0.25) - 1.0).abs() < 1e-4 || (out.raw_at(0.2501) - 1.0).abs() < 0.02);
            assert!((out.raw_at(0.75) - 0.5).abs() < 1e-4);
            // Drawn leftwards too
            let back = pen_shape(&w, tool, 0.5, 0.0, 0.25, 1.0);
            assert!(back.points.windows(2).all(|p| p[0].x <= p[1].x));
        }
    }
}
