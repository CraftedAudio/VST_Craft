//! The scale keyboard: two octaves with the notes outside the key greyed out, every note in it
//! labeled and the root in bold. Clicking a key lights it blue and plays the note.

use super::Ctx;
use crate::params::KeyScale;
use aldebaran_kit::keybus::BusScale;
use aldebaran_kit::theme::{self, with_alpha};
use egui::{pos2, Align2, Rect, Sense, Stroke, StrokeKind, Ui};
use std::sync::atomic::Ordering;
use std::time::Instant;

pub const NOTE_NAMES: [&str; 12] = ["C", "C#", "D", "Eb", "E", "F", "F#", "G", "Ab", "A", "Bb", "B"];
/// Names that read better in sharp keys.
const SHARP_NAMES: [&str; 12] = ["C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B"];

/// The lowest note shown (C3) and the number of octaves.
const LOW: i32 = 48;
const OCTAVES: i32 = 2;

#[derive(Default)]
pub struct KeyboardState {
    /// The key last clicked, and when.
    pressed: Option<(i32, Instant)>,
}

/// The notes of a key (bit per pitch class, C first).
pub fn scale_mask(key: KeyScale) -> u16 {
    let (root, scale) = key.parts();
    let steps: &[u8] = match scale {
        BusScale::Major => &[0, 2, 4, 5, 7, 9, 11],
        // Natural minor
        BusScale::Minor => &[0, 2, 3, 5, 7, 8, 10],
        BusScale::Chromatic => return 0xfff,
    };
    steps.iter().fold(0, |m, s| m | 1 << ((root + s) % 12))
}

/// Whether a key reads better with sharps (G, D, A, E, B, F# major and their relative minors).
fn sharp_key(key: KeyScale) -> bool {
    let (root, scale) = key.parts();
    let major_root = match scale {
        BusScale::Minor => (root + 3) % 12,
        _ => root,
    };
    matches!(major_root, 7 | 2 | 9 | 4 | 11 | 6)
}

fn is_black(pc: i32) -> bool {
    matches!(pc, 1 | 3 | 6 | 8 | 10)
}

pub fn show(ui: &mut Ui, c: &Ctx, state: &mut KeyboardState) {
    let cv = c.cv;
    let area = cv.r(16.0, 432.0, 888.0, 96.0);
    let key = c.session.key(c.params.key.value());
    let mask = key.map_or(0, scale_mask);
    let root = key.filter(|&k| k != KeyScale::Chromatic).map(|k| k.parts().0 as i32);
    let names = if key.is_some_and(sharp_key) { SHARP_NAMES } else { NOTE_NAMES };
    let lit = state.pressed.filter(|(_, at)| at.elapsed().as_secs_f32() < 0.5).map(|(n, _)| n);

    let whites: Vec<i32> = (LOW..LOW + 12 * OCTAVES).filter(|n| !is_black(n % 12)).collect();
    let ww = area.width() / whites.len() as f32;
    let white_rect = |i: usize| Rect::from_min_max(pos2(area.left() + ww * i as f32, area.top()), pos2(area.left() + ww * (i + 1) as f32, area.bottom()));
    let black_rect = |note: i32| {
        // A black key sits on the line after the white key below it
        let below = whites.iter().position(|&w| w == note - 1).unwrap_or(0);
        let x = area.left() + ww * (below + 1) as f32;
        Rect::from_min_max(pos2(x - ww * 0.32, area.top()), pos2(x + ww * 0.32, area.top() + area.height() * 0.6))
    };

    // Which key is under the pointer (black keys first: they're on top)
    let resp = ui.interact(area, ui.scope_id().with("keyboard"), Sense::click());
    let hit = resp.interact_pointer_pos().or(resp.hover_pos()).and_then(|p| {
        (LOW..LOW + 12 * OCTAVES).filter(|n| is_black(n % 12)).find(|&n| black_rect(n).contains(p)).or_else(|| whites.iter().enumerate().find(|(i, _)| white_rect(*i).contains(p)).map(|(_, &n)| n))
    });
    if resp.clicked() {
        if let Some(n) = hit {
            state.pressed = Some((n, Instant::now()));
            c.shared.audition_note.store(n, Ordering::Relaxed);
            c.shared.audition_seq.fetch_add(1, Ordering::Relaxed);
            ui.ctx().request_repaint();
        }
    }
    if lit.is_some() {
        ui.ctx().request_repaint();
    }

    let painter = ui.painter();
    let label = |note: i32| {
        let pc = (note % 12) as usize;
        let in_key = mask & (1 << pc) != 0;
        (in_key, root == Some(pc as i32), names[pc])
    };
    for (i, &n) in whites.iter().enumerate() {
        let r = white_rect(i).shrink2(egui::vec2(cv.len(1.0), 0.0));
        let (in_key, is_root, name) = label(n);
        let fill = if lit == Some(n) {
            theme::INPUT
        } else if in_key {
            egui::Color32::from_rgb(0xe8, 0xea, 0xf4)
        } else {
            egui::Color32::from_rgb(0x6a, 0x6e, 0x8c)
        };
        painter.rect_filled(r, cv.len(4.0), fill);
        if in_key || lit == Some(n) {
            let font = if is_root { egui::FontId::new(cv.len(14.0), egui::FontFamily::Proportional) } else { cv.font(11.0) };
            let col = if is_root { theme::ACCENT } else { theme::BG };
            painter.text(pos2(r.center().x, r.bottom() - cv.len(13.0)), Align2::CENTER_CENTER, name, font.clone(), col);
            if is_root {
                // Bold: drawn twice, a hair apart
                painter.text(pos2(r.center().x + cv.len(0.6), r.bottom() - cv.len(13.0)), Align2::CENTER_CENTER, name, font, col);
            }
        }
        if n % 12 == 0 {
            painter.text(pos2(r.left() + cv.len(5.0), r.bottom() - cv.len(30.0)), Align2::LEFT_CENTER, format!("C{}", n / 12 - 1), cv.font(8.0), with_alpha(theme::BG, 0.5));
        }
    }
    for n in (LOW..LOW + 12 * OCTAVES).filter(|n| is_black(n % 12)) {
        let r = black_rect(n);
        let (in_key, is_root, name) = label(n);
        let fill = if lit == Some(n) {
            theme::INPUT
        } else if in_key {
            egui::Color32::from_rgb(0x14, 0x17, 0x30)
        } else {
            egui::Color32::from_rgb(0x3a, 0x3e, 0x5a)
        };
        painter.rect_filled(r, cv.len(3.0), fill);
        painter.rect_stroke(r, cv.len(3.0), Stroke::new(1.0, theme::BG), StrokeKind::Inside);
        if in_key || lit == Some(n) {
            let font = if is_root { egui::FontId::new(cv.len(12.0), egui::FontFamily::Proportional) } else { cv.font(9.5) };
            painter.text(pos2(r.center().x, r.bottom() - cv.len(11.0)), Align2::CENTER_CENTER, name, font, if is_root { theme::ACCENT } else { theme::TEXT });
        }
    }
    c.tip(resp, "The scale's notes: those outside the key are greyed out, the root is in bold. Click a key to hear it (some hosts only play it while the transport runs).");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scale_masks_hold_the_key_s_notes() {
        // C major: C D E F G A B
        assert_eq!(scale_mask(KeyScale::CMaj), 0b1010_1011_0101);
        // A minor has the same notes
        assert_eq!(scale_mask(KeyScale::AMin), scale_mask(KeyScale::CMaj));
        assert_eq!(scale_mask(KeyScale::Chromatic), 0xfff);
        assert!(sharp_key(KeyScale::EMin));
        assert!(!sharp_key(KeyScale::FMaj));
    }
}
