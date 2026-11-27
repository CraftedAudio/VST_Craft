//! The track list (left), the track controls beside each lane, the gutter (waveform height and
//! the vertical scroll bar), and the track popups (group, level, transpose / formant panel).

use super::*;
use crate::model::{group_color, Algorithm, Denoise, PitchMode, Role, MAX_REFS};
use crate::session::write;
use crate::settings::SoloMode;
use egui::{CornerRadius, CursorIcon, Sense, Stroke, StrokeKind, UiBuilder};

/// Shows an egui area at `pos` with a popup frame. Returns false once the user clicks
/// elsewhere (close it).
pub(super) fn popup_area(ctx: &egui::Context, id: &str, pos: egui::Pos2, add: impl FnOnce(&mut egui::Ui)) -> bool {
    let resp = egui::Area::new(egui::Id::unique(id)).order(egui::Order::Foreground).fixed_pos(pos).constrain(true).show(ctx, |ui| {
        egui::Frame::popup(ui.style()).show(ui, |ui| {
            ui.set_min_width(150.0);
            add(ui);
        });
    });
    let clicked_outside = ctx.input(|i| i.pointer.any_pressed()) && !ctx.input(|i| i.pointer.interact_pos().is_some_and(|p| resp.response.rect.contains(p)));
    !clicked_outside
}

/// Records an undo step when an egui value widget starts changing.
fn undo_step(reg: &Registry, r: &egui::Response) {
    if r.drag_started() || (r.changed() && !r.dragged()) {
        reg.checkpoint();
    }
}

impl SStackEditor {
    pub(super) fn track_list(&mut self, ui: &mut egui::Ui, rect: Rect, rows: &[Row]) {
        let p = ui.painter().clone();
        p.rect_filled(rect, 0.0, Color32::from_rgb(16, 16, 19));
        p.line_segment([rect.right_top(), rect.right_bottom()], Stroke::new(1.0, Color32::from_black_alpha(220)));
        let mut ui = ui.new_child(UiBuilder::new().max_rect(rect).id_salt("track_list"));
        ui.set_clip_rect(rect);
        let mut y = rect.top() + 8.0;
        let alt = ui.input(|i| i.modifiers.alt);
        for r in rows {
            let st = &r.st;
            let color = group_color(st.group);
            let indent = if st.is_ref() { 6.0 } else { 18.0 };
            let item = Rect::from_min_size(pos2(rect.left() + indent, y), vec2(rect.width() - indent - 8.0, 26.0));
            let resp = ui.allocate_rect(item, Sense::click());
            let pnt = ui.painter();
            let selected = self.selected_track == Some(st.uid);
            if st.is_ref() {
                pnt.rect_filled(item, CornerRadius::same(3), if st.on { color } else { shade(color, 0.6) });
            } else {
                pnt.rect_filled(item, CornerRadius::same(3), Color32::from_rgb(20, 20, 24));
                pnt.rect_stroke(item, CornerRadius::same(3), Stroke::new(1.0, alpha(color, 0.8)), StrokeKind::Inside);
            }
            if selected {
                pnt.rect_stroke(item.expand(1.5), CornerRadius::same(4), Stroke::new(1.5, TEXT), StrokeKind::Outside);
            }
            let ink = if st.is_ref() { ink_on(color) } else { TEXT };
            // On/off (the track's processing)
            let sq = Rect::from_center_size(pos2(item.left() + 12.0, item.center().y), vec2(11.0, 11.0));
            let sq_resp = tip_if(ui.allocate_rect(sq.expand(3.0), Sense::click()), "Processing on/off for this track (off: it plays unprocessed)");
            let pnt = ui.painter();
            if st.on {
                pnt.rect_filled(sq, CornerRadius::same(2), if st.is_ref() { ink } else { color });
            } else {
                pnt.rect_stroke(sq, CornerRadius::same(2), Stroke::new(1.2, ink), StrokeKind::Inside);
            }
            let mut name = st.name.clone();
            if r.own {
                name.push_str("  \u{2022}");
            }
            pnt.text(pos2(item.left() + 24.0, item.center().y), Align2::LEFT_CENTER, name, font(11.5), if st.visible { ink } else { alpha(ink, 0.5) });
            let eye = Rect::from_center_size(pos2(item.right() - 14.0, item.center().y), vec2(22.0, 18.0));
            let eye_resp = tip_if(ui.allocate_rect(eye, Sense::click()), "Show/hide on the timeline (Alt: the whole group). Hidden tracks still play processed.");
            eye_icon(ui.painter(), eye.center(), 7.0, st.visible, ink);
            if sq_resp.clicked() {
                let on = !st.on;
                self.edit(st.uid, |s| s.on = on);
            } else if eye_resp.clicked() {
                let visible = !st.visible;
                if alt && st.group > 0 {
                    let group = st.group;
                    self.reg.checkpoint();
                    for s in self.reg.tracks() {
                        let mut t = write(&s.state);
                        if t.group == group {
                            t.visible = visible;
                        }
                    }
                    self.reg.touch();
                } else {
                    self.edit(st.uid, |s| s.visible = visible);
                }
            } else if resp.clicked() {
                self.selected_track = Some(st.uid);
            }
            y += 30.0;
        }
    }

    /// The controls beside each lane.
    pub(super) fn controls(&mut self, ui: &mut egui::Ui, area: Rect, rows: &[Row]) {
        let mut ui = ui.new_child(UiBuilder::new().max_rect(area).id_salt("controls"));
        ui.set_clip_rect(area);
        for r in rows.iter().filter(|r| r.st.visible) {
            let rect = Rect::from_min_max(pos2(area.left(), r.rect.top()), pos2(area.right(), r.rect.bottom()));
            if rect.bottom() < area.top() || rect.top() > area.bottom() {
                continue;
            }
            self.track_controls(&mut ui, rect, r, rows);
        }
        // Reordering: where the dragged track would land
        if let Some(Drag::Reorder { uid }) = self.drag {
            if let Some(pos) = ui.input(|i| i.pointer.interact_pos()) {
                let target = rows.iter().filter(|r| r.st.visible).find(|r| pos.y < r.rect.center().y);
                let y = target.map_or_else(|| rows.iter().filter(|r| r.st.visible).last().map_or(area.top(), |r| r.rect.bottom() + 2.0), |r| r.rect.top() - 2.0);
                ui.painter().line_segment([pos2(area.left(), y), pos2(area.right() + 4000.0, y)], Stroke::new(2.0, AMBER));
                if ui.input(|i| i.pointer.any_released()) {
                    self.drag = None;
                    let to = target.map(|t| t.st.uid);
                    self.move_track(uid, to);
                }
            }
        }
    }

    /// Moves track `uid` before `before` (None: to the end).
    fn move_track(&mut self, uid: u64, before: Option<u64>) {
        if before == Some(uid) {
            return;
        }
        let mut order: Vec<u64> = self.reg.tracks().iter().map(|s| read(&s.state).uid).collect();
        order.retain(|u| *u != uid);
        let at = before.and_then(|b| order.iter().position(|u| *u == b)).unwrap_or(order.len());
        order.insert(at, uid);
        self.reg.checkpoint();
        for s in self.reg.tracks() {
            let mut t = write(&s.state);
            t.order = order.iter().position(|u| *u == t.uid).unwrap_or(0) as u32;
        }
        self.reg.touch();
    }

    fn track_controls(&mut self, ui: &mut egui::Ui, rect: Rect, r: &Row, rows: &[Row]) {
        let st = &r.st;
        let uid = st.uid;
        let color = group_color(st.group);
        // The background takes drags (reorder) and clicks (select); the controls sit on top
        let bg = ui.allocate_rect(rect, Sense::click_and_drag());
        if bg.drag_started() {
            self.drag = Some(Drag::Reorder { uid });
        }
        if bg.clicked() {
            self.selected_track = Some(uid);
        }
        if bg.hovered() && self.drag.is_none() {
            ui.ctx().set_cursor_icon(CursorIcon::Grab);
        }
        let p = ui.painter().clone();
        let body = rect.shrink2(vec2(4.0, 0.0));
        p.rect_filled(body, CornerRadius::same(4), STRIP);
        let selected = self.selected_track == Some(uid);
        p.rect_stroke(body, CornerRadius::same(4), Stroke::new(if selected { 1.5 } else { 1.0 }, if selected { AMBER } else { alpha(color, 0.5) }), StrokeKind::Inside);

        // Group tab: REF n, or the REF a sync track follows
        // (it leaves room below for the capture and on/off buttons)
        let tab = Rect::from_min_size(body.min + vec2(3.0, 3.0), vec2(TAB_W - 4.0, (body.height() - 34.0).clamp(22.0, 54.0)));
        let tab_resp = tip_if(ui.allocate_rect(tab, Sense::click()), "Reference or sync track, and its group");
        let pnt = ui.painter();
        if st.is_ref() {
            pnt.rect_filled(tab, CornerRadius::same(3), color);
            let ink = ink_on(color);
            pnt.text(tab.center() - vec2(0.0, 8.0), Align2::CENTER_CENTER, "REF", font(9.0), ink);
            pnt.text(tab.center() + vec2(0.0, 7.0), Align2::CENTER_CENTER, st.group.to_string(), font(13.0), ink);
        } else {
            pnt.rect_filled(tab, CornerRadius::same(3), Color32::from_rgb(14, 14, 17));
            pnt.rect_stroke(tab, CornerRadius::same(3), Stroke::new(1.0, alpha(color, 0.7)), StrokeKind::Inside);
            pnt.text(tab.center(), Align2::CENTER_CENTER, if st.group == 0 { "\u{2013}".to_owned() } else { st.group.to_string() }, font(14.0), color);
            glyph(pnt, Rect::from_center_size(tab.center_top() + vec2(0.0, 7.0), vec2(14.0, 10.0)), Glyph::Up, DIM);
            glyph(pnt, Rect::from_center_size(tab.center_bottom() - vec2(0.0, 7.0), vec2(14.0, 10.0)), Glyph::Down, DIM);
        }
        if tab_resp.clicked() {
            self.popup = Some(Popup::Role(uid, tab.right_top()));
        }
        // Capture and on/off under the tab
        let below = tab.bottom() + 3.0;
        if below + 25.0 <= body.bottom() {
            let cap = Rect::from_min_size(pos2(tab.left(), below), vec2(tab.width(), 12.0));
            let cap_resp = tip_if(ui.allocate_rect(cap, Sense::click()), "Capture: record this track into the session while the host plays");
            ui.painter().circle(cap.center(), 4.5, if st.capture { RED } else { Color32::TRANSPARENT }, Stroke::new(1.2, if st.capture { RED } else { DIM }));
            if cap_resp.clicked() {
                let on = !st.capture;
                self.edit(uid, |s| s.capture = on);
            }
            let pw = Rect::from_min_size(pos2(tab.left(), below + 13.0), vec2(tab.width(), 12.0));
            let pw_resp = tip_if(ui.allocate_rect(pw, Sense::click()), "Processing on/off for this track");
            power_icon(ui.painter(), pw.center(), 5.0, if st.on { AMBER } else { DIM });
            if pw_resp.clicked() {
                let on = !st.on;
                self.edit(uid, |s| s.on = on);
            }
        }

        // Name, solo, mute, level
        let x0 = body.left() + TAB_W + 4.0;
        let name_rect = Rect::from_min_size(pos2(x0, body.top() + 4.0), vec2(body.right() - x0 - 74.0, 18.0));
        if let Some((ruid, text)) = &mut self.rename {
            if *ruid == uid {
                let mut child = ui.new_child(UiBuilder::new().max_rect(name_rect));
                let resp = child.add(egui::TextEdit::singleline(text).desired_width(name_rect.width()).font(egui::TextStyle::Body));
                resp.request_focus();
                let enter = child.input(|i| i.key_pressed(egui::Key::Enter));
                let escape = child.input(|i| i.key_pressed(egui::Key::Escape));
                if enter || resp.lost_focus() {
                    let name = text.trim().to_owned();
                    self.rename = None;
                    if !escape && !name.is_empty() {
                        self.edit(uid, |s| {
                            s.name = name;
                            s.name_edited = true;
                        });
                    }
                }
            }
        }
        if self.rename.as_ref().is_none_or(|(u, _)| *u != uid) {
            let name_resp = tip_if(ui.allocate_rect(name_rect, Sense::click()), "Double-click to rename (the host's track name is used until you do)");
            let mut name = st.name.clone();
            if r.missing {
                name.push_str("  (missing audio)");
            }
            ui.painter().text(name_rect.left_center(), Align2::LEFT_CENTER, name, font(12.0), if r.missing { RED } else { TEXT });
            if name_resp.double_clicked() {
                self.rename = Some((uid, st.name.clone()));
            } else if name_resp.clicked() {
                self.selected_track = Some(uid);
            }
        }
        let small = |i: f32| Rect::from_min_size(pos2(body.right() - 70.0 + i * 23.0, body.top() + 4.0), vec2(20.0, 17.0));
        let alt = ui.input(|i| i.modifiers.alt);
        if button(ui, small(0.0), "S", st.solo, YELLOW, "Solo (Alt: every track)").clicked() {
            let on = !st.solo;
            let exclusive = read(&self.reg.settings).solo == SoloMode::Exclusive;
            self.reg.checkpoint();
            for s in self.reg.tracks() {
                let mut t = write(&s.state);
                if t.uid == uid || alt {
                    t.solo = on;
                } else if exclusive && on {
                    t.solo = false;
                }
            }
            self.reg.touch();
        }
        if button(ui, small(1.0), "M", st.mute, Color32::from_rgb(90, 170, 255), "Mute (Alt: every track)").clicked() {
            let on = !st.mute;
            self.reg.checkpoint();
            for s in self.reg.tracks() {
                let mut t = write(&s.state);
                if t.uid == uid || alt {
                    t.mute = on;
                }
            }
            self.reg.touch();
        }
        let lv = small(2.0);
        if button(ui, lv, "", st.level_db.abs() > 0.05, AMBER, &format!("Level: {:+.1} dB", st.level_db)).clicked() {
            self.popup = Some(Popup::Level(uid, lv.left_bottom()));
        }
        speaker_icon(ui.painter(), lv.center(), 5.5, if st.level_db.abs() > 0.05 { Color32::from_rgb(28, 18, 10) } else { LABEL });

        let row_h = 20.0;
        let row = |i: f32| body.top() + 28.0 + i * (row_h + 4.0);
        let label_w = 18.0;
        let ctl = |i: f32, w: f32| Rect::from_min_size(pos2(x0 + label_w + 4.0, row(i)), vec2(w, row_h - 2.0));
        if row(1.0) + row_h > body.bottom() {
            return;
        }
        if st.is_ref() {
            ui.painter().text(pos2(x0, row(0.0) + row_h / 2.0 - 1.0), Align2::LEFT_CENTER, "DeNoise", font(10.0), LABEL);
            let seg = Rect::from_min_size(pos2(x0 + 52.0, row(0.0)), vec2(body.right() - x0 - 58.0, row_h - 2.0));
            let cur = match st.denoise {
                Denoise::Auto => 0,
                Denoise::Off => 1,
                Denoise::On => 2,
            };
            if let Some(i) = segments(ui, seg, &["Auto", "Off", "On"], cur, AMBER, "Noise reduction on this reference before matching (never on the audio you hear). Auto: when the reference is noisy.") {
                let d = [Denoise::Auto, Denoise::Off, Denoise::On][i];
                self.edit(uid, |s| s.denoise = d);
            }
            ui.painter().text(pos2(x0, row(1.0) + row_h / 2.0 - 1.0), Align2::LEFT_CENTER, "Overlay", font(10.0), LABEL);
            let ov = Rect::from_min_size(pos2(x0 + 52.0, row(1.0)), vec2(52.0, row_h - 2.0));
            if button(ui, ov, "", st.overlay, color, "Draw this reference's outline over its sync tracks").clicked() {
                let on = !st.overlay;
                self.edit(uid, |s| s.overlay = on);
            }
            wave_icon(ui.painter(), ov.shrink2(vec2(8.0, 3.0)), if st.overlay { ink_on(color) } else { LABEL });
        } else {
            let w = body.right() - x0 - label_w - 10.0;
            for (i, pitch) in [(0.0, false), (1.0, true)] {
                let (on, mut value) = if pitch { (st.pitch_on, st.pitch) } else { (st.time_on, st.time) };
                let lab = Rect::from_min_size(pos2(x0, row(i)), vec2(label_w, row_h - 2.0));
                if button(ui, lab, if pitch { "P" } else { "T" }, on, color, if pitch { "Pitch sync on/off for this track" } else { "Time sync on/off for this track" }).clicked() {
                    self.edit(uid, |s| if pitch { s.pitch_on = !s.pitch_on } else { s.time_on = !s.time_on });
                }
                let text = format!("{value:.0}");
                let ch = bar(ui, ctl(i, w), &mut value, 0.0, 100.0, 100.0, color, on, &text, if pitch { "Pitch tightness: how closely the pitch follows the reference (0: untouched)" } else { "Time tightness: how closely the timing follows the reference (0: untouched)" });
                if ch.started || ch.discrete {
                    self.reg.checkpoint();
                }
                if ch.changed {
                    self.reg.edit_track(uid, |s| if pitch { s.pitch = value } else { s.time = value });
                }
            }
            // The transpose / formant panel handle
            let handle = Rect::from_center_size(pos2(x0 + (body.right() - x0) / 2.0, (row(2.0) + 4.0).min(body.bottom() - 7.0)), vec2(30.0, 11.0));
            if handle.bottom() <= body.bottom() {
                let h = tip_if(ui.allocate_rect(handle, Sense::click()), "Transpose, formant, TimeWarp and pitch mode");
                let busy = st.transpose.abs() > 0.5 || st.formant.abs() > 0.5 || st.warp == Algorithm::B || st.pitch_mode == PitchMode::IgnoreVibrato;
                ui.painter().rect_filled(handle, CornerRadius::same(5), if h.hovered() { alpha(color, 0.9) } else { alpha(color, if busy { 0.8 } else { 0.45 }) });
                glyph(ui.painter(), handle.expand(4.0), Glyph::Down, Color32::from_rgb(20, 20, 24));
                if h.clicked() {
                    self.popup = Some(Popup::TrackPanel(uid, handle.left_bottom()));
                }
            }
        }
        let _ = rows;
    }

    /// The waveform height faders and the vertical scroll bar.
    pub(super) fn gutter(&mut self, ui: &mut egui::Ui, rect: Rect, rows: &[Row], lanes: Rect) {
        let p = ui.painter().clone();
        p.rect_filled(rect, 0.0, Color32::from_rgb(16, 16, 19));
        let mut ui = ui.new_child(UiBuilder::new().max_rect(rect).id_salt("gutter"));
        ui.set_clip_rect(rect);
        for r in rows.iter().filter(|r| r.st.visible && r.rect.bottom() > rect.top() && r.rect.top() < rect.bottom()) {
            let track = Rect::from_min_max(pos2(rect.left() + 3.0, r.rect.top() + 8.0), pos2(rect.left() + 9.0, r.rect.bottom() - 8.0));
            let resp = tip_if(ui.allocate_rect(track.expand2(vec2(3.0, 0.0)), Sense::click_and_drag()), "Waveform height (double-click: reset)");
            let pnt = ui.painter();
            pnt.rect_filled(Rect::from_center_size(track.center(), vec2(2.0, track.height())), 1.0, Color32::from_rgb(6, 6, 8));
            let t = ((r.st.wave_zoom.log2() + 2.0) / 5.0).clamp(0.0, 1.0);
            let y = track.bottom() - t * track.height();
            pnt.rect_filled(Rect::from_center_size(pos2(track.center().x, y), vec2(9.0, 5.0)), 1.0, Color32::from_rgb(190, 192, 196));
            if resp.drag_started() {
                self.reg.checkpoint();
            }
            if resp.dragged() {
                let nt = (t - resp.drag_delta().y / track.height()).clamp(0.0, 1.0);
                self.reg.edit_track(r.st.uid, |s| s.wave_zoom = 2f32.powf(nt * 5.0 - 2.0));
            }
            if resp.double_clicked() {
                self.edit(r.st.uid, |s| s.wave_zoom = 1.0);
            }
        }
        // Vertical scroll bar
        let total: f32 = rows.iter().filter(|r| r.st.visible).map(|r| r.st.height + LANE_GAP).sum();
        if total > lanes.height() {
            let bar = Rect::from_min_max(pos2(rect.right() - 7.0, rect.top()), pos2(rect.right() - 2.0, rect.bottom()));
            let frac = lanes.height() / total;
            let thumb_h = (bar.height() * frac).max(20.0);
            let top = bar.top() + (bar.height() - thumb_h) * (self.view.scroll_y / (total - lanes.height()).max(1.0));
            let thumb = Rect::from_min_size(pos2(bar.left(), top), vec2(bar.width(), thumb_h));
            let resp = ui.allocate_rect(bar, Sense::click_and_drag());
            ui.painter().rect_filled(thumb, CornerRadius::same(2), if resp.hovered() || resp.dragged() { LABEL } else { DIM });
            if resp.dragged() {
                self.view.scroll_y += resp.drag_delta().y / bar.height() * total;
            }
        }
    }

    pub(super) fn popups(&mut self, ui: &mut egui::Ui, rows: &[Row]) {
        let Some(popup) = self.popup.clone() else { return };
        let ctx = ui.ctx().clone();
        let find = |uid: u64| rows.iter().find(|r| r.st.uid == uid).map(|r| r.st.clone());
        let keep = match popup {
            Popup::Role(uid, at) => {
                let Some(st) = find(uid) else { return self.popup = None };
                let mut choice = None;
                let keep = popup_area(&ctx, "role", at, |ui| {
                    ui.label(RichText::new("REFERENCE").color(AMBER).small());
                    for g in 1..=MAX_REFS {
                        let taken = rows.iter().any(|r| r.st.is_ref() && r.st.group == g && r.st.uid != uid);
                        let current = st.is_ref() && st.group == g;
                        if ui.add_enabled(!taken, egui::Button::selectable(current, format!("REF {g}"))).on_disabled_hover_text("Another track is this reference").clicked() {
                            choice = Some((Role::Ref, g));
                        }
                    }
                    ui.separator();
                    ui.label(RichText::new("SYNC TO").color(AMBER).small());
                    for g in 1..=MAX_REFS {
                        let exists = rows.iter().any(|r| r.st.is_ref() && r.st.group == g);
                        let current = !st.is_ref() && st.group == g;
                        let label = if exists { format!("REF {g}") } else { format!("REF {g} (none yet)") };
                        if ui.selectable_label(current, label).clicked() {
                            choice = Some((Role::Sync, g));
                        }
                    }
                    if ui.selectable_label(!st.is_ref() && st.group == 0, "None (not synced)").clicked() {
                        choice = Some((Role::Sync, 0));
                    }
                });
                if let Some((role, g)) = choice {
                    self.reg.checkpoint();
                    self.reg.set_role(uid, role, g);
                    false
                } else {
                    keep
                }
            }
            Popup::Level(uid, at) => {
                let Some(st) = find(uid) else { return self.popup = None };
                let mut db = st.level_db;
                popup_area(&ctx, "level", at, |ui| {
                    ui.label(RichText::new("LEVEL").color(AMBER).small());
                    let r = ui.add(egui::Slider::new(&mut db, -36.0..=12.0).suffix(" dB").step_by(0.1));
                    undo_step(&self.reg, &r);
                    if r.changed() {
                        self.reg.edit_track(uid, |s| s.level_db = db);
                    }
                    if ui.button("0 dB").clicked() {
                        self.edit(uid, |s| s.level_db = 0.0);
                    }
                })
            }
            Popup::TrackPanel(uid, at) => {
                let Some(st) = find(uid) else { return self.popup = None };
                popup_area(&ctx, "track_panel", at, |ui| self.pitch_panel(ui, uid, &st, None))
            }
            Popup::Region { uid, idx, right, at } => {
                let Some(st) = find(uid) else { return self.popup = None };
                if idx >= st.regions.len() {
                    return self.popup = None;
                }
                popup_area(&ctx, "region", at, |ui| {
                    if right {
                        self.pitch_panel(ui, uid, &st, Some(idx));
                    } else {
                        self.region_time_panel(ui, uid, &st, idx);
                    }
                })
            }
            Popup::Context { uid, t, at } => self.context_menu(&ctx, uid, t, at, rows),
            Popup::Grid(at) => {
                let mut choice = None;
                let current = read(&self.reg.globals).grid;
                let keep = popup_area(&ctx, "grid", at, |ui| {
                    for (i, (name, _)) in crate::model::GRIDS.iter().enumerate() {
                        if ui.selectable_label(i == current, *name).clicked() {
                            choice = Some(i);
                        }
                    }
                });
                if let Some(i) = choice {
                    self.reg.edit_globals(|g| g.grid = i);
                    false
                } else {
                    keep
                }
            }
        };
        if !keep && self.popup.as_ref() == Some(&popup) {
            self.popup = None;
        }
    }

    /// Transpose, formant and fine for a track (`region` None) or one of its regions; for the
    /// track also its TimeWarp and pitch mode.
    fn pitch_panel(&mut self, ui: &mut egui::Ui, uid: u64, st: &TrackState, region: Option<usize>) {
        let (mut transpose, mut formant, mut fine) = match region {
            Some(i) => (st.regions[i].transpose, st.regions[i].formant, st.regions[i].fine),
            None => (st.transpose, st.formant, st.fine),
        };
        ui.label(RichText::new(if region.is_some() { "REGION PITCH" } else { "TRACK PITCH" }).color(AMBER).small());
        let mut changed = false;
        egui::Grid::new("pitch_panel").num_columns(2).show(ui, |ui| {
            for (label, v) in [("Transpose", &mut transpose), ("Formant", &mut formant)] {
                ui.label(label);
                let r = if fine {
                    ui.add(egui::DragValue::new(v).range(-1200.0..=1200.0).speed(1.0).suffix(" cents"))
                } else {
                    let mut st_v = *v / 100.0;
                    let r = ui.add(egui::DragValue::new(&mut st_v).range(-12.0..=12.0).speed(0.05).fixed_decimals(0).suffix(" st"));
                    if r.changed() {
                        *v = st_v.round() * 100.0;
                    }
                    r
                };
                undo_step(&self.reg, &r);
                changed |= r.changed();
                ui.end_row();
            }
            ui.label("");
            let r = ui.checkbox(&mut fine, "Fine (cents)");
            undo_step(&self.reg, &r);
            changed |= r.changed();
            ui.end_row();
        });
        if changed {
            self.reg.edit_track(uid, |s| match region {
                Some(i) => {
                    s.regions[i].transpose = transpose;
                    s.regions[i].formant = formant;
                    s.regions[i].fine = fine;
                }
                None => {
                    s.transpose = transpose;
                    s.formant = formant;
                    s.fine = fine;
                }
            });
        }
        if region.is_none() {
            ui.separator();
            ui.label(RichText::new("TIMEWARP").color(AMBER).small());
            for a in [Algorithm::A, Algorithm::B] {
                let tip = if a == Algorithm::A { "Best for most takes" } else { "For artifacts on breathy or raspy voices and big stretches" };
                if ui.selectable_label(st.warp == a, a.label()).on_hover_text(tip).clicked() {
                    self.edit(uid, |s| s.warp = a);
                }
            }
            ui.label(RichText::new("PITCH").color(AMBER).small());
            for m in [PitchMode::Absolute, PitchMode::IgnoreVibrato] {
                let tip = if m == PitchMode::Absolute { "Follows the reference's pitch everywhere" } else { "Leaves vibrato alone (no glitches there; the vibrato may differ from the reference)" };
                if ui.selectable_label(st.pitch_mode == m, m.label()).on_hover_text(tip).clicked() {
                    self.edit(uid, |s| s.pitch_mode = m);
                }
            }
        }
    }

    fn region_time_panel(&mut self, ui: &mut egui::Ui, uid: u64, st: &TrackState, i: usize) {
        let r = st.regions[i];
        let color = group_color(st.group);
        ui.label(RichText::new("REGION TIME AND PITCH").color(AMBER).small());
        ui.set_min_width(200.0);
        for pitch in [false, true] {
            let mut v = if pitch { r.pitch } else { r.time };
            let (rect, _) = ui.allocate_exact_size(vec2(190.0, 18.0), Sense::hover());
            let label = format!("{} {v:.0}", if pitch { "Pitch" } else { "Time" });
            let ch = bar(ui, rect, &mut v, 0.0, 100.0, 100.0, color, true, &label, "Multiplies the track's and the global tightness");
            if ch.started || ch.discrete {
                self.reg.checkpoint();
            }
            if ch.changed {
                self.reg.edit_track(uid, |s| if pitch { s.regions[i].pitch = v } else { s.regions[i].time = v });
            }
            ui.add_space(4.0);
        }
        ui.label(RichText::new("TIMEWARP").color(AMBER).small());
        for (label, w) in [(format!("Track's ({})", st.warp.label()), None), ("TimeWarp A".into(), Some(Algorithm::A)), ("TimeWarp B".into(), Some(Algorithm::B))] {
            if ui.selectable_label(r.warp == w, label).clicked() {
                self.edit(uid, |s| s.regions[i].warp = w);
            }
        }
    }
}

use egui::RichText;
