//! The wave display: the channel's input as the detector sees it, scrolling right to left.
//!
//! - Blue: the input. Where the gate is closing it turns dark blue (removed by the gate).
//! - Orange: the ReTrigger time after each hit, when the detector isn't looking for hits.
//! - Red outline: the detection envelope after Leakage Suppression (with Suppression on). Its
//!   peaks should stay a little above the bleed's.
//! - Yellow lines: detected hits (green: hits played from MIDI input).
//! - The dashed teal line is Detail: drag it to the edge of the bleed.
//!
//! The scale is logarithmic (-60 to 0 dBFS) or linear; the wheel zooms the time span.

use super::widgets::*;
use crate::model::Channel;
use crate::session::{Member, COLS, FLAG_BLIND, FLAG_HIT, FLAG_MIDI};
use breakers_kit::Panel;
use egui::{pos2, vec2, Align2, Color32, CornerRadius, FontId, Rect, Sense, Shape, Stroke, Ui};
use std::sync::atomic::Ordering;

pub struct View {
    pub log: bool,
    /// Display columns (64 samples each) per screen point.
    pub zoom: u32,
}

impl Default for View {
    fn default() -> Self {
        Self { log: true, zoom: 3 }
    }
}

fn height(a: f32, log: bool) -> f32 {
    if log {
        ((breakers_dsp::trigger::db(a) + 60.0) / 60.0).clamp(0.0, 1.0)
    } else {
        a.clamp(0.0, 1.0)
    }
}

fn level(h: f32, log: bool) -> f32 {
    if log {
        breakers_dsp::trigger::gain(h.clamp(0.0, 1.0) * 60.0 - 60.0)
    } else {
        h.clamp(0.0, 1.0)
    }
}

/// Draws the display. `detail` is changed when the Detail line is dragged.
pub fn show(ui: &mut Ui, p: &Panel, rect: Rect, member: &Member, ch: &Channel, view: &mut View, detail: &mut f32) -> Change {
    let mut change = Change::default();
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, CornerRadius::same(4), INSET);
    let mid = rect.center().y;
    let half = rect.height() * 0.5 - p.len(6.0);
    // Grid: -6, -12, -24, -48 dB (or quarters)
    let marks: &[f32] = if view.log { &[0.5, 0.25, 0.063, 0.004] } else { &[0.75, 0.5, 0.25] };
    for m in marks {
        let h = height(*m, view.log) * half;
        for y in [mid - h, mid + h] {
            painter.line_segment([pos2(rect.left(), y), pos2(rect.right(), y)], Stroke::new(1.0, Color32::from_white_alpha(9)));
        }
    }
    painter.line_segment([pos2(rect.left(), mid), pos2(rect.right(), mid)], Stroke::new(1.0, Color32::from_white_alpha(16)));

    let d = &member.display;
    let head = d.head.load(Ordering::Acquire).min(d.gate_head.load(Ordering::Acquire).max(1)).max(1) - 1;
    let px = rect.width().floor() as u64;
    let zoom = view.zoom.max(1) as u64;
    let span = (px * zoom).min(COLS as u64 - 8);
    let have = d.head.load(Ordering::Acquire) > 0;
    let suppress = ch.suppression > 0.0 && !ch.listen_only;
    let mut top_line = Vec::with_capacity(px as usize);
    let mut bottom_line = Vec::with_capacity(px as usize);
    if have {
        for x in 0..px {
            let mut lv = 0.0f32;
            let mut sv = 0.0f32;
            let mut flags = 0u32;
            let mut gate = 1.0f32;
            let mut any = false;
            for k in 0..zoom {
                let back = (px - 1 - x) * zoom + (zoom - 1 - k);
                if back > span || back > head {
                    continue;
                }
                let (l, s, f, g) = d.column(head - back);
                lv = lv.max(l);
                sv = sv.max(s);
                flags |= f;
                gate = gate.min(g);
                any = true;
            }
            if !any {
                continue;
            }
            let sx = rect.left() + x as f32 + 0.5;
            let h = height(lv, view.log) * half;
            let mut color = if ch.gate && !ch.listen_only { mix(DEEP_BLUE, BLUE, gate) } else { BLUE };
            if flags & FLAG_BLIND != 0 && !ch.listen_only {
                color = mix(color, ORANGE, 0.6);
            }
            if h > 0.5 {
                painter.line_segment([pos2(sx, mid - h), pos2(sx, mid + h)], Stroke::new(1.0, color));
            }
            if suppress {
                let hs = height(sv, view.log) * half;
                top_line.push(pos2(sx, mid - hs));
                bottom_line.push(pos2(sx, mid + hs));
            }
            if flags & FLAG_HIT != 0 {
                painter.line_segment([pos2(sx, rect.top() + p.len(2.0)), pos2(sx, rect.bottom() - p.len(2.0))], Stroke::new(1.0, alpha(YELLOW, 0.7)));
                let s = p.len(4.0);
                painter.add(Shape::convex_polygon(vec![pos2(sx - s, rect.top() + 1.0), pos2(sx + s, rect.top() + 1.0), pos2(sx, rect.top() + 1.0 + s * 1.4)], YELLOW, Stroke::NONE));
            }
            if flags & FLAG_MIDI != 0 {
                painter.line_segment([pos2(sx, rect.top() + p.len(2.0)), pos2(sx, rect.bottom() - p.len(2.0))], Stroke::new(1.0, alpha(GREEN, 0.7)));
            }
        }
    }
    if suppress && top_line.len() > 1 {
        painter.add(Shape::line(top_line, Stroke::new(1.2, alpha(RED, 0.9))));
        painter.add(Shape::line(bottom_line, Stroke::new(1.2, alpha(RED, 0.9))));
    }

    // Detail: a dashed line on both sides, draggable
    if !ch.listen_only {
        let h = height(*detail, view.log) * half;
        for y in [mid - h, mid + h] {
            let mut x = rect.left();
            while x < rect.right() {
                painter.line_segment([pos2(x, y), pos2((x + p.len(6.0)).min(rect.right()), y)], Stroke::new(1.3, TEAL));
                x += p.len(10.0);
            }
        }
        let grab = p.len(5.0);
        let upper = Rect::from_min_max(pos2(rect.left(), mid - h - grab), pos2(rect.right(), mid - h + grab));
        let lower = Rect::from_min_max(pos2(rect.left(), mid + h - grab), pos2(rect.right(), mid + h + grab));
        for (i, zone) in [upper, lower].into_iter().enumerate() {
            let resp = tip(ui.interact(zone, ui.scope_id().with(("detail_line", i)), Sense::drag()), "Detail: drag the line to the edge of the bleed (hits must cross it)");
            if resp.hovered() || resp.dragged() {
                ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeVertical);
            }
            if resp.drag_started() {
                change.started = true;
            }
            if resp.dragged() {
                if let Some(q) = resp.interact_pointer_pos() {
                    let hh = ((mid - q.y).abs() / half).clamp(0.0, 1.0);
                    let v = level(hh, view.log).clamp(0.0, 1.0);
                    if v != *detail {
                        *detail = v;
                        change.changed = true;
                    }
                }
            }
        }
        painter.text(rect.left_top() + vec2(p.len(6.0), p.len(5.0)), Align2::LEFT_TOP, format!("DETAIL {:.3}  ({:.1} dB)", *detail, breakers_dsp::trigger::db(*detail)), FontId::proportional(p.len(8.5)), TEAL);
    } else {
        painter.text(rect.left_top() + vec2(p.len(6.0), p.len(5.0)), Align2::LEFT_TOP, "LISTEN ONLY: this track shares its audio as a bleed source", FontId::proportional(p.len(8.5)), LABEL);
    }
    if !have {
        painter.text(rect.center(), Align2::CENTER_CENTER, "Waiting for audio...", FontId::proportional(p.len(11.0)), DIM);
    }

    // Scale and zoom
    let b = Rect::from_min_size(pos2(rect.right() - p.len(34.0), rect.top() + p.len(4.0)), vec2(p.len(30.0), p.len(13.0)));
    if button(ui, b, if view.log { "LOG" } else { "LIN" }, false, TEAL, p.len(8.0), "Display scale: logarithmic (-60 to 0 dBFS) or linear").clicked() {
        view.log = !view.log;
    }
    let area = ui.interact(rect, ui.scope_id().with("wave_zoom"), Sense::hover());
    if area.hovered() {
        let s = ui.input(|i| i.smooth_scroll_delta.y);
        if s > 0.5 {
            view.zoom = (view.zoom.saturating_sub(1)).max(1);
        } else if s < -0.5 {
            view.zoom = (view.zoom + 1).min(6);
        }
    }
    let sr = member.sample_rate.load(Ordering::Relaxed).max(1.0);
    let secs = (px * zoom) as f32 * crate::session::COL as f32 / sr;
    painter.text(rect.right_bottom() - vec2(p.len(6.0), p.len(4.0)), Align2::RIGHT_BOTTOM, format!("{secs:.1} s"), FontId::proportional(p.len(8.0)), DIM);
    change
}
