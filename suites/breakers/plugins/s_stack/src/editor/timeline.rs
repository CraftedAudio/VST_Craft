//! The timeline: the ruler, the lanes with their waveforms (sync tracks drawn as they'll play),
//! the reference overlay, ignored and bypassed stretches, regions and their menus, sync
//! markers, the selection, the playhead and the edit cursor, the horizontal scroll bar, and the
//! right-click menu.

use super::tracks::popup_area;
use super::*;
use crate::model::{add_span, group_color, marker_border};
use egui::{CornerRadius, CursorIcon, Mesh, Sense, Shape, Stroke, UiBuilder};

/// Grab distance (points) for edges, splits and marker handles.
const GRAB: f32 = 5.0;

impl SStackEditor {
    /// The grid step in seconds (Auto: about 80 points apart).
    fn grid_step(&self) -> f64 {
        let g = read(&self.reg.globals).grid.min(crate::model::GRIDS.len() - 1);
        if g > 0 {
            return crate::model::GRIDS[g].1;
        }
        const STEPS: [f64; 14] = [0.01, 0.025, 0.05, 0.1, 0.25, 0.5, 1.0, 2.0, 5.0, 10.0, 15.0, 30.0, 60.0, 120.0];
        STEPS.into_iter().find(|s| s / self.view.spp >= 80.0).unwrap_or(120.0)
    }

    pub(super) fn ruler(&mut self, ui: &mut egui::Ui, rect: Rect, lanes: Rect) {
        let resp = ui.allocate_rect(rect, Sense::click_and_drag());
        let p = ui.painter().with_clip_rect(rect);
        p.rect_filled(rect, 0.0, STRIP);
        let step = self.grid_step();
        let every = ((64.0 * self.view.spp / step).ceil() as i64).max(1);
        let first = (self.view.left / step).floor() as i64;
        let last = (self.t_of(rect.right(), lanes) / step).ceil() as i64;
        for k in first..=last.min(first + 4000) {
            let t = k as f64 * step;
            let x = self.x_of(t, lanes);
            let major = k % every == 0;
            p.line_segment([pos2(x, rect.bottom() - if major { 9.0 } else { 4.0 }), pos2(x, rect.bottom())], Stroke::new(1.0, if major { LABEL } else { DIM }));
            if major {
                p.text(pos2(x + 3.0, rect.top() + 9.0), Align2::LEFT_CENTER, clock(t), font(9.5), LABEL);
            }
        }
        // Playhead and cursor
        let ph = self.x_of(self.reg.playhead(), lanes);
        p.add(Shape::convex_polygon(vec![pos2(ph - 6.0, rect.bottom() - 10.0), pos2(ph + 6.0, rect.bottom() - 10.0), pos2(ph, rect.bottom())], TEXT, Stroke::NONE));
        if let Some(c) = self.cursor {
            let x = self.x_of(c, lanes);
            p.line_segment([pos2(x, rect.top() + 14.0), pos2(x, rect.bottom())], Stroke::new(1.5, AMBER));
        }
        // Show / hide sync markers
        let show = read(&self.reg.globals).show_markers;
        let btn = Rect::from_min_size(pos2(rect.right() - 22.0, rect.top() + 3.0), vec2(18.0, rect.height() - 6.0));
        if glyph_button(ui, btn, if show { Glyph::Down } else { Glyph::Right }, show, YELLOW, "Show/hide sync markers").clicked() {
            self.reg.edit_globals(|g| g.show_markers = !g.show_markers);
        }

        // Click: the cursor. Drag up/down: zoom around the pointer; sideways: scroll
        if resp.hovered() || resp.dragged() {
            ui.ctx().set_cursor_icon(CursorIcon::ZoomIn);
        }
        if let Some(pos) = resp.interact_pointer_pos() {
            if resp.drag_started() {
                self.drag = Some(Drag::Zoom { anchor: self.t_of(pos.x, lanes), x: pos.x });
            }
            if resp.clicked() {
                self.cursor = Some(self.t_of(pos.x, lanes).max(0.0));
            }
        }
        if let (Some(Drag::Zoom { anchor, x }), true) = (self.drag, resp.dragged()) {
            let d = resp.drag_delta();
            self.zoom((d.y as f64 * 0.01).exp(), anchor);
            // Keep the anchor under the pointer as it moves sideways
            let px = ui.input(|i| i.pointer.interact_pos()).map_or(x, |p| p.x);
            self.view.left = (anchor - (px - lanes.left()) as f64 * self.view.spp).max(0.0);
        }
        if resp.drag_stopped() {
            self.drag = None;
        }
    }

    pub(super) fn lanes(&mut self, ui: &mut egui::Ui, lanes: Rect, rows: &[Row]) {
        let mut ui = ui.new_child(UiBuilder::new().max_rect(lanes).id_salt("lanes"));
        ui.set_clip_rect(lanes);
        let rate = self.rate();
        let step = self.grid_step();
        let show_markers = read(&self.reg.globals).show_markers;
        for r in rows.iter().filter(|r| r.st.visible && r.rect.bottom() > lanes.top() && r.rect.top() < lanes.bottom()) {
            self.lane(&mut ui, lanes, r, rows, rate, step, show_markers);
        }
        // Playhead across the lanes
        let p = ui.painter();
        let ph = self.x_of(self.reg.playhead(), lanes);
        p.line_segment([pos2(ph, lanes.top()), pos2(ph, lanes.bottom())], Stroke::new(1.2, alpha(TEXT, 0.85)));
        if let Some(c) = self.cursor.filter(|_| !self.reg.playing.load(Ordering::Relaxed)) {
            let x = self.x_of(c, lanes);
            let mut y = lanes.top();
            while y < lanes.bottom() {
                p.line_segment([pos2(x, y), pos2(x, (y + 5.0).min(lanes.bottom()))], Stroke::new(1.0, AMBER));
                y += 9.0;
            }
        }
        self.wheel(&ui, lanes);
        self.drag_update(&ui, lanes, rows);
    }

    #[allow(clippy::too_many_arguments)]
    fn lane(&mut self, ui: &mut egui::Ui, lanes: Rect, r: &Row, rows: &[Row], rate: f64, step: f64, show_markers: bool) {
        let st = &r.st;
        let uid = st.uid;
        let rect = r.rect;
        let color = group_color(st.group);
        // The lane itself: click for the cursor, drag to select, right-click for the menu
        let bg = ui.allocate_rect(rect, Sense::click_and_drag());
        if let Some(pos) = bg.interact_pointer_pos() {
            let t = self.t_of(pos.x, lanes).max(0.0);
            if bg.drag_started() {
                self.drag = Some(Drag::Select { uid, from: t });
                self.selected_track = Some(uid);
                self.item = None;
            } else if bg.clicked() {
                self.cursor = Some(t);
                self.selected_track = Some(uid);
                self.selection = None;
                self.item = None;
            } else if bg.secondary_clicked() {
                self.selected_track = Some(uid);
                self.popup = Some(Popup::Context { uid, t, at: pos });
            }
        }
        let p = ui.painter().clone();
        p.rect_filled(rect, CornerRadius::same(3), LANE);
        p.rect_filled(rect, CornerRadius::same(3), alpha(color, if st.is_ref() { 0.10 } else { 0.06 }));
        p.rect_stroke(rect, CornerRadius::same(3), Stroke::new(1.0, alpha(color, if st.is_ref() { 0.8 } else { 0.35 })), egui::StrokeKind::Inside);
        // Grid
        let first = (self.view.left / step).floor() as i64;
        let last = (self.t_of(rect.right(), lanes) / step).ceil() as i64;
        for k in first..=last.min(first + 2000) {
            let x = self.x_of(k as f64 * step, lanes);
            p.line_segment([pos2(x, rect.top()), pos2(x, rect.bottom())], Stroke::new(1.0, Color32::from_white_alpha(6)));
        }

        // The waveform: REF tracks as captured, sync tracks as they'll play (aligned)
        let mid = rect.center().y;
        let amp = (rect.height() / 2.0 - 4.0) * st.wave_zoom;
        let (peaks, wave_color) = if st.is_ref() {
            (r.take.clone(), color)
        } else if r.out.is_some() && st.on {
            (r.out.clone(), Color32::from_rgb(226, 228, 232))
        } else {
            (r.take.clone(), Color32::from_rgb(120, 122, 128))
        };
        let x0 = rect.left().max(lanes.left());
        let x1 = rect.right().min(lanes.right());
        if let Some(pk) = &peaks {
            let mut mesh = Mesh::default();
            let mut x = x0;
            while x < x1 {
                let (a, b) = (self.t_of(x, lanes) * rate, self.t_of(x + 1.0, lanes) * rate);
                let (lo, hi) = pk.range(a, b);
                if hi - lo > 1e-4 {
                    let top = mid - (hi * amp).min(rect.height() / 2.0);
                    let bottom = mid - (lo * amp).max(-rect.height() / 2.0);
                    let q = Rect::from_min_max(pos2(x, top), pos2(x + 1.0, bottom.max(top + 1.0)));
                    mesh.add_colored_rect(q, wave_color);
                }
                x += 1.0;
            }
            p.add(Shape::mesh(mesh));
        } else {
            let text = if r.missing { "MISSING AUDIO: play with Capture on, or import (settings)" } else if st.capture { "Not captured yet: play the host" } else { "Not captured (Capture is off)" };
            p.text(pos2(lanes.left().max(rect.left()) + 12.0, mid), Align2::LEFT_CENTER, text, font(11.0), if r.missing { RED } else { DIM });
        }
        p.line_segment([pos2(x0, mid), pos2(x1, mid)], Stroke::new(1.0, alpha(wave_color, 0.35)));

        // The reference's outline over its sync tracks
        if !st.is_ref() {
            if let Some(reference) = rows.iter().find(|x| x.st.is_ref() && x.st.group == st.group && x.st.overlay) {
                if let Some(pk) = &reference.take {
                    let (mut top, mut bottom) = (Vec::new(), Vec::new());
                    let mut x = x0;
                    while x < x1 {
                        let (lo, hi) = pk.range(self.t_of(x, lanes) * rate, self.t_of(x + 2.0, lanes) * rate);
                        top.push(pos2(x, mid - (hi * amp).min(rect.height() / 2.0)));
                        bottom.push(pos2(x, mid - (lo * amp).max(-rect.height() / 2.0)));
                        x += 2.0;
                    }
                    let c = group_color(st.group);
                    p.add(Shape::line(top, Stroke::new(1.3, c)));
                    p.add(Shape::line(bottom, Stroke::new(1.3, c)));
                }
            }
        }

        // Ignored (REF) and bypassed (sync) stretches
        let (kind, spans) = if st.is_ref() { (SpanKind::Ignore, &st.ignore) } else { (SpanKind::Bypass, &st.bypass) };
        for (i, s) in spans.iter().enumerate() {
            let (sx0, sx1) = (self.x_of(s.start, lanes), self.x_of(s.end, lanes));
            if sx1 < lanes.left() || sx0 > lanes.right() {
                continue;
            }
            let area = Rect::from_min_max(pos2(sx0, rect.top() + 1.0), pos2(sx1.max(sx0 + 2.0), rect.bottom() - 1.0));
            let item = if kind == SpanKind::Ignore { Item::Ignore(uid, i) } else { Item::Bypass(uid, i) };
            let selected = self.item == Some(item);
            if kind == SpanKind::Ignore {
                p.rect_filled(area, 0.0, Color32::from_rgba_unmultiplied(150, 150, 156, 70));
                hatch(&p.with_clip_rect(area), area, Color32::from_white_alpha(28));
            } else {
                p.rect_filled(area, 0.0, Color32::from_black_alpha(140));
            }
            p.rect_stroke(area, 0.0, Stroke::new(if selected { 1.5 } else { 1.0 }, if selected { AMBER } else { Color32::from_white_alpha(60) }), egui::StrokeKind::Inside);
            p.text(area.left_top() + vec2(5.0, 9.0), Align2::LEFT_CENTER, if kind == SpanKind::Ignore { "IGNORED" } else { "BYPASSED" }, font(9.0), LABEL);
            // Edges first (narrow), then the body
            for start in [true, false] {
                let ex = if start { sx0 } else { sx1 };
                let edge = Rect::from_min_max(pos2(ex - GRAB, area.top()), pos2(ex + GRAB, area.bottom()));
                let e = ui.allocate_rect(edge, Sense::drag());
                if e.hovered() {
                    ui.ctx().set_cursor_icon(CursorIcon::ResizeHorizontal);
                }
                if e.drag_started() {
                    self.reg.checkpoint();
                    self.drag = Some(Drag::SpanEdge { uid, kind, idx: i, start });
                    self.item = Some(item);
                }
            }
            let body = ui.allocate_rect(area.shrink2(vec2(GRAB, 0.0)), Sense::click_and_drag());
            if body.drag_started() {
                if let Some(pos) = body.interact_pointer_pos() {
                    self.reg.checkpoint();
                    self.drag = Some(Drag::SpanMove { uid, kind, idx: i, grab: self.t_of(pos.x, lanes) - s.start });
                    self.item = Some(item);
                }
            }
            if body.clicked() {
                self.item = Some(item);
                self.selected_track = Some(uid);
            }
            if body.secondary_clicked() {
                if let Some(pos) = body.interact_pointer_pos() {
                    self.popup = Some(Popup::Context { uid, t: self.t_of(pos.x, lanes), at: pos });
                }
            }
        }

        // The selection
        if let Some((suid, s)) = self.selection {
            if suid == uid {
                let area = Rect::from_min_max(pos2(self.x_of(s.start, lanes), rect.top()), pos2(self.x_of(s.end, lanes), rect.bottom()));
                p.rect_filled(area, 0.0, Color32::from_white_alpha(30));
                p.rect_stroke(area, 0.0, Stroke::new(1.0, Color32::from_white_alpha(90)), egui::StrokeKind::Inside);
            }
        }

        if st.is_ref() {
            return;
        }

        // Regions: split lines, and each region's menus (left: time, right: pitch)
        if !st.splits.is_empty() {
            for (i, sp) in st.splits.iter().enumerate() {
                let x = self.x_of(*sp, lanes);
                let selected = self.item == Some(Item::Split(uid, i));
                let mut y = rect.top();
                while y < rect.bottom() {
                    p.line_segment([pos2(x, y), pos2(x, (y + 4.0).min(rect.bottom()))], Stroke::new(if selected { 2.0 } else { 1.2 }, if selected { AMBER } else { color }));
                    y += 7.0;
                }
                let grab = ui.allocate_rect(Rect::from_min_max(pos2(x - 3.0, rect.top() + 26.0), pos2(x + 3.0, rect.bottom())), Sense::click_and_drag());
                if grab.hovered() {
                    ui.ctx().set_cursor_icon(CursorIcon::ResizeHorizontal);
                }
                if grab.drag_started() {
                    self.reg.checkpoint();
                    self.drag = Some(Drag::Split { uid, idx: i });
                }
                if grab.clicked() {
                    self.item = Some(Item::Split(uid, i));
                }
            }
            let take_span = r.take.as_ref().map(|pk| (pk.start as f64 / rate, (pk.start + pk.len) as f64 / rate));
            for i in 0..st.regions.len() {
                let (a, b) = st.region_span(i);
                let a = if a.is_finite() { a } else { take_span.map_or(self.view.left, |s| s.0) };
                let b = if b.is_finite() { b } else { take_span.map_or(self.view.left, |s| s.1) };
                let busy = st.regions[i] != crate::model::Region::default();
                for right in [false, true] {
                    let x = if right { self.x_of(b, lanes) - 12.0 } else { self.x_of(a, lanes) + 2.0 };
                    let tab = Rect::from_min_size(pos2(x, rect.top() + 3.0), vec2(10.0, 20.0));
                    let resp = tip_if(ui.allocate_rect(tab, Sense::click()), if right { "Region pitch: transpose, formant" } else { "Region time and pitch tightness, TimeWarp" });
                    p.rect_filled(tab, CornerRadius::same(2), if resp.hovered() { alpha(color, 0.9) } else if busy { alpha(color, 0.75) } else { Color32::from_rgb(54, 55, 60) });
                    dots(&p, tab.center(), if busy || resp.hovered() { Color32::from_rgb(20, 20, 24) } else { LABEL });
                    if resp.clicked() {
                        self.popup = Some(Popup::Region { uid, idx: i, right, at: tab.left_bottom() });
                    }
                }
            }
        }

        // Sync markers
        if show_markers {
            for m in &st.markers {
                let x = self.x_of(m.at, lanes);
                let (xl, xr) = (self.x_of(m.at - m.left, lanes), self.x_of(m.at + m.right, lanes));
                if xr < lanes.left() || xl > lanes.right() {
                    continue;
                }
                let selected = self.item == Some(Item::Marker(uid, m.id));
                p.rect_filled(Rect::from_min_max(pos2(xl, rect.top()), pos2(xr, rect.bottom())), 0.0, alpha(YELLOW, 0.07));
                p.line_segment([pos2(x, rect.top()), pos2(x, rect.bottom())], Stroke::new(if selected { 2.2 } else { 1.5 }, YELLOW));
                for (fx, left) in [(xl, true), (xr, false)] {
                    let dir = if left { 1.0 } else { -1.0 };
                    p.add(Shape::convex_polygon(vec![pos2(fx, rect.top()), pos2(fx + dir * 7.0, rect.top()), pos2(fx, rect.top() + 7.0)], LABEL, Stroke::NONE));
                    p.line_segment([pos2(fx, rect.top()), pos2(fx, rect.top() + 12.0)], Stroke::new(1.0, LABEL));
                    let flag = ui.allocate_rect(Rect::from_center_size(pos2(fx, rect.top() + 6.0), vec2(10.0, 12.0)), Sense::drag());
                    if flag.hovered() {
                        ui.ctx().set_cursor_icon(CursorIcon::ResizeHorizontal);
                    }
                    if flag.drag_started() {
                        self.reg.checkpoint();
                        self.drag = Some(Drag::MarkerBorder { uid, id: m.id, left });
                    }
                }
                let handle = Rect::from_center_size(pos2(x, rect.top() + 18.0), vec2(10.0, 12.0));
                p.rect_filled(handle, CornerRadius::same(2), YELLOW);
                let h = tip_if(ui.allocate_rect(handle.expand(2.0), Sense::click_and_drag()), "Sync marker: drag to move this moment of the take; Alt+click: back to where it was; right-click: remove");
                if h.hovered() {
                    ui.ctx().set_cursor_icon(CursorIcon::ResizeHorizontal);
                }
                if h.drag_started() {
                    self.reg.checkpoint();
                    self.drag = Some(Drag::Marker { uid, id: m.id });
                    self.item = Some(Item::Marker(uid, m.id));
                }
                if h.clicked() {
                    if ui.input(|i| i.modifiers.alt) {
                        let id = m.id;
                        self.edit(uid, |s| {
                            if let Some(m) = s.markers.iter_mut().find(|m| m.id == id) {
                                m.at = m.home;
                                m.left = marker_border(0.0);
                                m.right = m.left;
                            }
                        });
                    }
                    self.item = Some(Item::Marker(uid, m.id));
                }
                if h.secondary_clicked() {
                    self.item = Some(Item::Marker(uid, m.id));
                    self.popup = Some(Popup::Context { uid, t: m.at, at: handle.right_bottom() });
                }
            }
        }

        // Lane height: drag the gap below the lane (Alt: every lane)
        let gap = Rect::from_min_max(pos2(rect.left(), rect.bottom()), pos2(rect.right(), rect.bottom() + LANE_GAP));
        let g = ui.allocate_rect(gap, Sense::drag());
        if g.hovered() || g.dragged() {
            ui.ctx().set_cursor_icon(CursorIcon::ResizeVertical);
            ui.painter().line_segment([gap.left_center(), gap.right_center()], Stroke::new(2.0, AMBER));
        }
        if g.drag_started() {
            self.reg.checkpoint();
            self.drag = Some(Drag::Height { uid, all: ui.input(|i| i.modifiers.alt) });
        }
    }

    /// Wheel: scroll the tracks; Shift: scroll the time; Ctrl: zoom around the pointer.
    fn wheel(&mut self, ui: &egui::Ui, lanes: Rect) {
        let Some(pos) = ui.input(|i| i.pointer.hover_pos()).filter(|p| lanes.contains(*p)) else { return };
        let (delta, zoom, shift) = ui.input(|i| (i.smooth_scroll_delta, i.zoom_delta(), i.modifiers.shift));
        if (zoom - 1.0).abs() > 1e-4 {
            self.zoom(1.0 / zoom as f64, self.t_of(pos.x, lanes));
            return;
        }
        if shift || delta.x.abs() > delta.y.abs() {
            let d = if delta.x.abs() > 0.0 { delta.x } else { delta.y };
            self.view.left = (self.view.left - d as f64 * self.view.spp).max(0.0);
        } else {
            self.view.scroll_y -= delta.y;
        }
    }

    /// Applies the drag in progress.
    fn drag_update(&mut self, ui: &egui::Ui, lanes: Rect, rows: &[Row]) {
        let Some(drag) = self.drag else { return };
        let (pos, down, released, delta) = ui.input(|i| (i.pointer.interact_pos(), i.pointer.primary_down(), i.pointer.any_released(), i.pointer.delta()));
        let Some(pos) = pos else { return };
        let t = self.t_of(pos.x, lanes).max(0.0);
        let min_len = 0.01;
        match drag {
            Drag::Select { uid, from } => {
                if (t - from).abs() * (1.0 / self.view.spp) > 2.0 {
                    self.selection = Some((uid, Span::new(from, t)));
                }
            }
            Drag::SpanEdge { uid, kind, idx, start } => self.reg.edit_track(uid, |s| {
                let list = if kind == SpanKind::Ignore { &mut s.ignore } else { &mut s.bypass };
                if let Some(sp) = list.get_mut(idx) {
                    if start {
                        sp.start = t.min(sp.end - min_len);
                    } else {
                        sp.end = t.max(sp.start + min_len);
                    }
                }
            }),
            Drag::SpanMove { uid, kind, idx, grab } => self.reg.edit_track(uid, |s| {
                let list = if kind == SpanKind::Ignore { &mut s.ignore } else { &mut s.bypass };
                if let Some(sp) = list.get_mut(idx) {
                    let len = sp.len();
                    sp.start = (t - grab).max(0.0);
                    sp.end = sp.start + len;
                }
            }),
            Drag::Marker { uid, id } => self.reg.edit_track(uid, |s| {
                if let Some(m) = s.markers.iter_mut().find(|m| m.id == id) {
                    m.at = t;
                    // Borders reset whenever the marker moves, to keep the stretch gentle
                    m.left = marker_border(m.at - m.home);
                    m.right = m.left;
                }
            }),
            Drag::MarkerBorder { uid, id, left } => self.reg.edit_track(uid, |s| {
                if let Some(m) = s.markers.iter_mut().find(|m| m.id == id) {
                    if left {
                        m.left = (m.at - t).max(0.02);
                    } else {
                        m.right = (t - m.at).max(0.02);
                    }
                }
            }),
            Drag::Split { uid, idx } => self.reg.edit_track(uid, |s| {
                let lo = if idx == 0 { 0.0 } else { s.splits[idx - 1] + 0.05 };
                let hi = s.splits.get(idx + 1).map_or(f64::INFINITY, |x| x - 0.05);
                if let Some(sp) = s.splits.get_mut(idx) {
                    *sp = t.clamp(lo, hi.max(lo));
                }
            }),
            Drag::Height { uid, all } => {
                let dy = delta.y;
                if all {
                    for s in self.reg.tracks() {
                        let mut st = crate::session::write(&s.state);
                        st.height = (st.height + dy).clamp(44.0, 400.0);
                    }
                    self.reg.touch();
                } else {
                    self.reg.edit_track(uid, |s| s.height = (s.height + dy).clamp(44.0, 400.0));
                }
            }
            Drag::HScroll { grab } => {
                if let Some((a, b)) = self.extent(rows) {
                    let width = lanes.width() as f64 * self.view.spp;
                    let span = (b - a).max(width) * 1.1;
                    let frac = ((pos.x - lanes.left()) / lanes.width()) as f64;
                    self.view.left = (a - span * 0.05 + frac * span - grab).max(0.0);
                }
            }
            Drag::Zoom { .. } | Drag::Reorder { .. } => {}
        }
        if released || !down {
            // Tidy up: overlapping stretches merge
            if let Drag::SpanEdge { uid, .. } | Drag::SpanMove { uid, .. } = drag {
                let mut merged = false;
                self.reg.edit_track(uid, |s| {
                    for list in [&mut s.ignore, &mut s.bypass] {
                        let old = std::mem::take(list);
                        for sp in old {
                            merged |= add_span(list, sp);
                        }
                    }
                });
                if merged && read(&self.reg.settings).overlap_warning {
                    self.reg.notify("overlap", "Overlapping selections were merged into one.");
                }
            }
            if !matches!(drag, Drag::Reorder { .. } | Drag::Zoom { .. }) {
                self.drag = None;
            }
        }
    }

    pub(super) fn hscroll(&mut self, ui: &mut egui::Ui, rect: Rect, rows: &[Row], lanes: Rect) {
        let p = ui.painter().clone();
        p.rect_filled(rect, 0.0, Color32::from_rgb(16, 16, 19));
        let Some((a, b)) = self.extent(rows) else { return };
        let width = lanes.width() as f64 * self.view.spp;
        let span = (b - a).max(width) * 1.1;
        let start = a - span * 0.05;
        let x = |t: f64| rect.left() + ((t - start) / span) as f32 * rect.width();
        let thumb = Rect::from_min_max(pos2(x(self.view.left).max(rect.left()), rect.top() + 3.0), pos2(x(self.view.left + width).min(rect.right()).max(x(self.view.left).max(rect.left()) + 16.0), rect.bottom() - 3.0));
        let resp = ui.allocate_rect(rect, Sense::click_and_drag());
        p.rect_filled(thumb, CornerRadius::same(4), if resp.hovered() || resp.dragged() { LABEL } else { DIM });
        if resp.drag_started() {
            if let Some(pos) = resp.interact_pointer_pos() {
                let at = start + ((pos.x - rect.left()) / rect.width()) as f64 * span;
                let grab = if thumb.contains(pos) { at - self.view.left } else { width / 2.0 };
                self.drag = Some(Drag::HScroll { grab });
            }
        }
    }

    /// The right-click menu of a lane at time `t`. Returns false to close it.
    pub(super) fn context_menu(&mut self, ctx: &egui::Context, uid: u64, t: f64, at: egui::Pos2, rows: &[Row]) -> bool {
        let Some(r) = rows.iter().find(|r| r.st.uid == uid) else { return false };
        let st = r.st.clone();
        let sel = self.selection.filter(|(u, _)| *u == uid).map(|(_, s)| s);
        let mut action: Option<Box<dyn FnOnce(&mut Self)>> = None;
        let keep = popup_area(ctx, "context", at, |ui| {
            let near = |x: f64| ((x - t) / self.view.spp).abs() < 8.0;
            if st.is_ref() {
                if ui.add_enabled(sel.is_some(), egui::Button::new("Ignore Selection").frame(false)).clicked() {
                    action = Some(Box::new(|e: &mut Self| e.span_from_selection_owned(SpanKind::Ignore)));
                }
                if let Some(i) = st.ignore.iter().position(|s| s.contains(t)) {
                    if ui.add(egui::Button::new("Remove Ignored Stretch").frame(false)).clicked() {
                        action = Some(Box::new(move |e: &mut Self| e.edit(uid, |s| {
                            s.ignore.remove(i);
                        })));
                    }
                }
            } else {
                if ui.add_enabled(sel.is_some(), egui::Button::new("Bypass Selection").frame(false)).clicked() {
                    action = Some(Box::new(|e: &mut Self| e.span_from_selection_owned(SpanKind::Bypass)));
                }
                if let Some(i) = st.bypass.iter().position(|s| s.contains(t)) {
                    if ui.add(egui::Button::new("Remove Bypass").frame(false)).clicked() {
                        action = Some(Box::new(move |e: &mut Self| e.edit(uid, |s| {
                            s.bypass.remove(i);
                        })));
                    }
                }
                ui.separator();
                if let Some(m) = st.markers.iter().find(|m| near(m.at)) {
                    let id = m.id;
                    if ui.add(egui::Button::new("Remove Sync Marker").frame(false)).clicked() {
                        action = Some(Box::new(move |e: &mut Self| e.edit(uid, |s| s.markers.retain(|m| m.id != id))));
                    }
                } else if ui.add_enabled(r.map.is_some(), egui::Button::new("Add a Sync Marker").frame(false)).on_disabled_hover_text("The track needs to be in sync first").clicked() {
                    let row = r.clone();
                    action = Some(Box::new(move |e: &mut Self| e.add_marker(&row, t)));
                }
                if ui.add(egui::Button::new("Split Region").frame(false)).clicked() {
                    action = Some(Box::new(move |e: &mut Self| e.edit(uid, |s| {
                        s.split_at(t);
                    })));
                }
                if let Some(i) = st.splits.iter().position(|x| near(*x)) {
                    if ui.add(egui::Button::new("Remove Split").frame(false)).clicked() {
                        action = Some(Box::new(move |e: &mut Self| e.edit(uid, |s| s.remove_split(i))));
                    }
                }
            }
        });
        if let Some(f) = action {
            f(self);
            return false;
        }
        keep
    }

    /// [`SStackEditor::span_from_selection`] without a rows list (from a menu).
    fn span_from_selection_owned(&mut self, kind: SpanKind) {
        let rows = self.rows();
        self.span_from_selection(&rows, kind);
    }
}
