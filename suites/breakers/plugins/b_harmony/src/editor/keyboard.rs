//! The keyboard strip (incoming and triggered notes, playable with the mouse) and the scale
//! editor.

use crate::music::{NoteRule, NOTE_NAMES};
use crate::params::{BHarmonyParams, Rule, CUSTOM_SCALE};
use egui::{pos2, vec2, Align2, Color32, CornerRadius, FontId, Rect, Sense, Stroke, StrokeKind, Ui};
use nice_plug::prelude::*;

pub const LOW: i32 = 36;
pub const HIGH: i32 = 96;
const INPUT: Color32 = Color32::from_rgb(255, 120, 140);
const TRIGGERED: Color32 = Color32::from_rgb(80, 210, 200);

fn is_black(n: i32) -> bool {
    matches!(n.rem_euclid(12), 1 | 3 | 6 | 8 | 10)
}

/// Draws the keyboard; returns the note under a held mouse button (for playing notes).
pub fn show(ui: &mut Ui, rect: Rect, input: u128, triggered: u128, detected: Option<f32>) -> Option<i32> {
    let painter = ui.painter_at(rect.expand(2.0));
    let whites: Vec<i32> = (LOW..=HIGH).filter(|n| !is_black(*n)).collect();
    let w = rect.width() / whites.len() as f32;
    let white_rect = |i: usize| Rect::from_min_size(pos2(rect.left() + i as f32 * w, rect.top()), vec2(w - 1.0, rect.height()));
    let mut key_rects: Vec<(i32, Rect)> = Vec::with_capacity(61);
    for (i, &n) in whites.iter().enumerate() {
        key_rects.push((n, white_rect(i)));
    }
    for (i, &n) in whites.iter().enumerate() {
        if n < HIGH && is_black(n + 1) {
            let r = white_rect(i);
            key_rects.push((n + 1, Rect::from_min_size(pos2(r.right() - w * 0.3, rect.top()), vec2(w * 0.6, rect.height() * 0.6))));
        }
    }
    let on = |set: u128, n: i32| (0..128).contains(&n) && set & (1u128 << n) != 0;
    for &(n, r) in &key_rects {
        let black = is_black(n);
        let mut fill = if black { Color32::from_gray(26) } else { Color32::from_gray(236) };
        if on(input, n) {
            fill = INPUT;
        }
        painter.rect_filled(r, CornerRadius::same(2), fill);
        if !black {
            painter.rect_stroke(r, CornerRadius::same(2), Stroke::new(1.0, Color32::from_gray(120)), StrokeKind::Inside);
            if n % 12 == 0 {
                painter.text(pos2(r.center().x, r.bottom() - 7.0), Align2::CENTER_CENTER, crate::music::note_name(n), FontId::proportional(8.0), Color32::from_gray(110));
            }
        }
        if on(triggered, n) {
            painter.circle_filled(pos2(r.center().x, r.bottom() - if black { 8.0 } else { 18.0 }), 4.0, TRIGGERED);
        }
    }
    // The detected pitch as a line across the keys
    if let Some(p) = detected.filter(|p| *p >= LOW as f32 && *p <= HIGH as f32) {
        let n = p.round() as i32;
        if let Some((_, r)) = key_rects.iter().find(|(k, _)| *k == n) {
            let x = r.center().x + (p - n as f32) * w;
            painter.line_segment([pos2(x, rect.top()), pos2(x, rect.top() + 14.0)], Stroke::new(3.0, INPUT));
            painter.circle_filled(pos2(x, rect.top() + 4.0), 4.0, INPUT);
        }
    }
    let response = ui.allocate_rect(rect, Sense::click_and_drag());
    if response.is_pointer_button_down_on() {
        if let Some(pos) = ui.input(|i| i.pointer.interact_pos()) {
            // Black keys sit on top
            return key_rects.iter().rev().find(|(_, r)| r.contains(pos)).map(|(n, _)| *n);
        }
    }
    None
}

/// The scale editor: one box per note; click to cycle Legal, Up (>) and Down (<). Editing a
/// preset scale turns it into the custom scale, starting from the preset's rules.
pub fn scale_editor(ui: &mut Ui, rect: Rect, setter: &ParamSetter, p: &BHarmonyParams, ink: Color32) {
    let painter = ui.painter_at(rect);
    painter.text(rect.left_center(), Align2::LEFT_CENTER, "SCALE RULES", FontId::proportional(10.0), ink);
    let key = p.key.value().clamp(0, 11) as usize;
    let current = crate::scale(p);
    let left = rect.left() + 110.0;
    let w = (rect.width() - 120.0) / 12.0;
    for pc in 0..12usize {
        let r = Rect::from_min_size(pos2(left + pc as f32 * w, rect.top() + 4.0), vec2(w - 6.0, rect.height() - 8.0));
        let rule = current.map_or(NoteRule::Legal, |s| s.rule(pc));
        let (fill, text) = match rule {
            NoteRule::Legal => (Color32::from_rgb(60, 70, 90), String::new()),
            NoteRule::Up => (Color32::from_rgb(110, 60, 80), ">".into()),
            NoteRule::Down => (Color32::from_rgb(110, 60, 80), "<".into()),
        };
        painter.rect_filled(r, CornerRadius::same(3), fill);
        painter.text(pos2(r.center().x, r.top() + 9.0), Align2::CENTER_CENTER, NOTE_NAMES[pc], FontId::proportional(9.0), ink);
        painter.text(pos2(r.center().x, r.bottom() - 10.0), Align2::CENTER_CENTER, text, FontId::proportional(13.0), Color32::WHITE);
        if ui.allocate_rect(r, Sense::click()).clicked() {
            // Start from what is heard now, then cycle the clicked note
            if p.scale.value() != CUSTOM_SCALE {
                if let Some(s) = current {
                    for i in 0..12 {
                        let r = match s.rule((key + i) % 12) {
                            NoteRule::Legal => Rule::Legal,
                            NoteRule::Up => Rule::Up,
                            NoteRule::Down => Rule::Down,
                        };
                        setter.begin_set_parameter(&p.rules[i].rule);
                        setter.set_parameter(&p.rules[i].rule, r);
                        setter.end_set_parameter(&p.rules[i].rule);
                    }
                }
                setter.begin_set_parameter(&p.scale);
                setter.set_parameter(&p.scale, CUSTOM_SCALE);
                setter.end_set_parameter(&p.scale);
            }
            let idx = (pc + 12 - key) % 12;
            let next = match rule {
                NoteRule::Legal => Rule::Up,
                NoteRule::Up => Rule::Down,
                NoteRule::Down => Rule::Legal,
            };
            setter.begin_set_parameter(&p.rules[idx].rule);
            setter.set_parameter(&p.rules[idx].rule, next);
            setter.end_set_parameter(&p.rules[idx].rule);
        }
    }
}
