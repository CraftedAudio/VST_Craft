//! The target keyboard: 78 keys showing each note's state (included, removed, bypassed), the
//! note being sung and the note it's tuned to. Click a key to include or remove it; hover and use
//! the small button above it to bypass it. With All Octaves on, an edit applies to that note in
//! every octave. In MIDI mode the keys show the notes being held.

use super::draw::{icon, param_pill, Glyph};
use super::Ctx;
use crate::params::{FIRST_NOTE, KEYS};
use aldebaran_dsp::notes::{NoteState, Override};
use aldebaran_kit::theme::{self, mix, with_alpha};
use aldebaran_kit::widgets::set;
use egui::{pos2, vec2, Align2, Color32, Rect, Sense, Stroke, StrokeKind, Ui};
use nice_plug::prelude::*;
use std::sync::atomic::Ordering;

/// White key width (design units).
const WHITE_W: f32 = 24.0;
const VIEW_X: f32 = 28.0;
const VIEW_W: f32 = 660.0;
const KEYS_Y: f32 = 360.0;
const KEYS_H: f32 = 100.0;

#[derive(Default)]
pub struct KeyboardState {
    /// Scroll (design units from the left of the keyboard).
    scroll: f32,
    /// The range the view was last centered for.
    centered_for: Option<usize>,
    /// The key the bypass button is showing for.
    hover: Option<i32>,
}

fn is_white(n: i32) -> bool {
    matches!(n.rem_euclid(12), 0 | 2 | 4 | 5 | 7 | 9 | 11)
}

/// Whites before note `n` on the keyboard.
fn white_index(n: i32) -> i32 {
    (FIRST_NOTE..n).filter(|&m| is_white(m)).count() as i32
}

fn total_width() -> f32 {
    (FIRST_NOTE..FIRST_NOTE + KEYS as i32).filter(|&m| is_white(m)).count() as f32 * WHITE_W
}

/// The key's rect in keyboard coordinates (x from the keyboard's left edge).
fn key_rect(n: i32) -> (f32, f32, bool) {
    if is_white(n) {
        (white_index(n) as f32 * WHITE_W, WHITE_W, true)
    } else {
        let w = WHITE_W * 0.62;
        (white_index(n) as f32 * WHITE_W - w / 2.0, w, false)
    }
}

/// Sets a note's state through its override (relative to the scale).
fn set_state(c: &Ctx, n: i32, state: NoteState) {
    let p = c.params;
    let in_scale = p.scale.value().scale().mask(p.key.value().pitch_class()) & (1 << n.rem_euclid(12)) != 0;
    let ov = match state {
        NoteState::Included if in_scale => Override::Scale,
        NoteState::Removed if !in_scale => Override::Scale,
        NoteState::Included => Override::Included,
        NoteState::Removed => Override::Removed,
        NoteState::Bypassed => Override::Bypassed,
    };
    let i = (n - FIRST_NOTE) as usize;
    if p.notes[i].state.value() != ov.index() {
        set(c.setter, &p.notes[i].state, ov.index());
    }
}

/// The notes an edit of `n` applies to.
fn edit_group(c: &Ctx, n: i32) -> Vec<i32> {
    if c.params.octave_sync.value() {
        (FIRST_NOTE..FIRST_NOTE + KEYS as i32).filter(|m| (m - n).rem_euclid(12) == 0).collect()
    } else {
        vec![n]
    }
}

pub fn show(ui: &mut Ui, c: &mut Ctx, st: &mut KeyboardState) {
    let cv = c.cv;
    let p = c.params;
    super::draw::panel(ui, &cv, Rect::from_min_size(pos2(16.0, 308.0), vec2(684.0, 172.0)));
    let midi = p.midi.value();

    // Toolbar
    ui.painter().text(cv.p(30.0, 326.0), Align2::LEFT_CENTER, "Target Notes", cv.font(12.0), theme::TEXT);
    let r = param_pill(ui, &cv, 124.0, 315.0, 98.0, 22.0, c.setter, &p.octave_sync, "All Octaves", theme::ACCENT, true);
    c.hint(&r, "All Octaves: a click on a key changes that note in every octave.");
    let r = icon(ui, &cv, 230.0, 315.0, 22.0, Glyph::Reset, false, theme::ACCENT, !midi);
    if r.clicked() {
        super::reset_notes(c.setter, p);
    }
    c.hint(&r, "Reset Notes: back to the notes of the selected key and scale.");
    // Legend
    let lp = ui.painter();
    for (k, (label, col)) in [("Included", theme::ACCENT), ("Removed", theme::TEXT_FAINT), ("Bypassed", theme::BYPASS)].into_iter().enumerate() {
        let x = 300.0 + k as f32 * 92.0;
        lp.circle_filled(cv.p(x, 326.0), cv.len(4.0), col);
        lp.text(cv.p(x + 9.0, 326.0), Align2::LEFT_CENTER, label, cv.font(10.5), theme::TEXT_DIM);
    }
    let r = param_pill(ui, &cv, 584.0, 315.0, 104.0, 22.0, c.setter, &p.midi, "MIDI Targets", theme::INPUT, true);
    c.hint(&r, "MIDI Targets: only the notes held on an incoming MIDI track or keyboard are targets. With no notes held, nothing is tuned.");

    // Center the view on the vocal range when it changes
    let range = p.range.value();
    let total = total_width();
    let max_scroll = (total - VIEW_W).max(0.0);
    if st.centered_for != Some(range.to_index()) {
        st.centered_for = Some(range.to_index());
        let (lo, hi) = range.range().hz();
        let mid = aldebaran_dsp::notes::hz_to_midi((lo * hi).sqrt() * 1.3, 440.0).round() as i32;
        let (x, _, _) = key_rect(mid.clamp(FIRST_NOTE, FIRST_NOTE + KEYS as i32 - 1));
        st.scroll = (x - VIEW_W / 2.0).clamp(0.0, max_scroll);
    }

    let view = cv.r(VIEW_X, KEYS_Y, VIEW_W, KEYS_H);
    let strip = cv.r(VIEW_X, KEYS_Y - 22.0, VIEW_W, KEYS_H + 22.0);
    let over = ui.interact(strip, ui.scope_id().with("kb_strip"), Sense::hover());
    if over.hovered() {
        let (sx, sy) = ui.input(|i| (i.smooth_scroll_delta.x, i.smooth_scroll_delta.y));
        let d = if sx.abs() > sy.abs() { sx } else { sy };
        if d.abs() > 0.1 {
            st.scroll = (st.scroll - d / cv.scale).clamp(0.0, max_scroll);
        }
    }

    let held = [c.shared.held[0].load(Ordering::Relaxed), c.shared.held[1].load(Ordering::Relaxed)];
    let targets = crate::targets(p, &held);
    let detected = c.shared.detected.load(Ordering::Relaxed);
    let sung = detected.is_finite().then(|| detected.round() as i32);
    let target = c.shared.target.load(Ordering::Relaxed);
    let tuned = target.is_finite().then_some(target as i32);
    let flats = p.scale.value().scale().prefers_flats(p.key.value().pitch_class());

    let painter = ui.painter().with_clip_rect(view.expand2(vec2(0.0, cv.len(24.0))));
    let to_screen = |x: f32, w: f32, white: bool| {
        let h = if white { KEYS_H } else { KEYS_H * 0.6 };
        cv.r(VIEW_X + x - st.scroll, KEYS_Y, w, h)
    };
    // Which key is under the pointer (black keys first, they sit on top)
    let pointer = ui.input(|i| i.pointer.hover_pos());
    let mut under = None;
    if let Some(pp) = pointer.filter(|pp| view.contains(*pp)) {
        for white in [false, true] {
            for n in FIRST_NOTE..FIRST_NOTE + KEYS as i32 {
                let (x, w, wh) = key_rect(n);
                if wh == white && under.is_none() && to_screen(x, w, wh).shrink2(vec2(0.5, 0.0)).contains(pp) {
                    under = Some(n);
                }
            }
        }
    }

    for white in [true, false] {
        for n in FIRST_NOTE..FIRST_NOTE + KEYS as i32 {
            let (x, w, wh) = key_rect(n);
            if wh != white {
                continue;
            }
            let rect = to_screen(x, w, wh).shrink2(vec2(cv.len(1.0), 0.0));
            if rect.right() < view.left() - 30.0 || rect.left() > view.right() + 30.0 {
                continue;
            }
            let state = targets.states[n as usize];
            let fill = match (white, state) {
                (true, NoteState::Included) => mix(theme::TEXT, theme::ACCENT, 0.2),
                (true, NoteState::Removed) => mix(theme::PANEL_HI, theme::TEXT_FAINT, 0.45),
                (true, NoteState::Bypassed) => mix(theme::TEXT, theme::BYPASS, 0.55),
                (false, NoteState::Included) => mix(theme::BG, theme::ACCENT, 0.7),
                (false, NoteState::Removed) => theme::PANEL_LO,
                (false, NoteState::Bypassed) => mix(theme::BG, theme::BYPASS, 0.7),
            };
            let hovered = under == Some(n) && !midi;
            let fill = if hovered { mix(fill, Color32::WHITE, 0.15) } else { fill };
            let round = cv.len(if white { 5.0 } else { 4.0 });
            painter.rect_filled(rect, egui::CornerRadius { nw: 0, ne: 0, sw: round as u8, se: round as u8 }, fill);
            painter.rect_stroke(rect, egui::CornerRadius { nw: 0, ne: 0, sw: round as u8, se: round as u8 }, Stroke::new(1.0, theme::BG), StrokeKind::Inside);
            if tuned == Some(n) {
                painter.rect_filled(Rect::from_min_size(rect.min, vec2(rect.width(), cv.len(4.0))), 0.0, theme::GOLD);
            }
            if sung == Some(n) {
                painter.rect_stroke(rect.shrink(cv.len(1.5)), round, Stroke::new(cv.len(2.5), theme::INPUT), StrokeKind::Inside);
            }
            if white {
                let (name, oct) = super::display::note_label(n, flats);
                let label = if n.rem_euclid(12) == 0 { format!("{name}{oct}") } else { name.to_owned() };
                let tc = if state == NoteState::Removed { theme::TEXT_DIM } else { theme::BG };
                painter.text(pos2(rect.center().x, rect.bottom() - cv.len(11.0)), Align2::CENTER_CENTER, label, cv.font(if n.rem_euclid(12) == 0 { 9.0 } else { 9.5 }), tc);
            }
        }
    }

    // Clicking a key includes or removes it
    let keys_resp = ui.interact(view, ui.scope_id().with("kb_keys"), if midi { Sense::hover() } else { Sense::click() });
    if keys_resp.clicked() {
        if let Some(n) = under {
            let now = targets.states[n as usize];
            let next = if now == NoteState::Included { NoteState::Removed } else { NoteState::Included };
            for m in edit_group(c, n) {
                set_state(c, m, next);
            }
        }
    }
    if !midi {
        c.hint(&keys_resp, "Click a key to include or remove it as a target. A voice near a removed note goes to the nearest note that isn't removed. Hover a key for its Bypass button.");
    }

    // The bypass button above the hovered key
    if !midi {
        if under.is_some() {
            st.hover = under;
        }
        if let Some(n) = st.hover {
            let (x, w, _) = key_rect(n);
            let bx = VIEW_X + x - st.scroll + w / 2.0 - 8.0;
            if (VIEW_X - 4.0..VIEW_X + VIEW_W - 12.0).contains(&bx) {
                let on = targets.states[n as usize] == NoteState::Bypassed;
                let r = icon(ui, &cv, bx, KEYS_Y - 20.0, 16.0, Glyph::Bypass, on, theme::BYPASS, true);
                if r.clicked() {
                    let next = if on { NoteState::Included } else { NoteState::Bypassed };
                    for m in edit_group(c, n) {
                        set_state(c, m, next);
                    }
                }
                c.hint(&r, "Bypass this note: a voice nearest to it is left completely uncorrected (shown pink). Click again to tune to it again.");
                let keep = r.hovered() || under.is_some();
                if !keep && !over.hovered() {
                    st.hover = None;
                }
            } else {
                st.hover = None;
            }
        }
    } else {
        st.hover = None;
    }

    // Scrollbar
    if max_scroll > 0.0 {
        let track = cv.r(VIEW_X, 466.0, VIEW_W, 6.0);
        let tr = ui.interact(track.expand(cv.len(3.0)), ui.scope_id().with("kb_scroll"), Sense::click_and_drag());
        if tr.dragged() {
            st.scroll = (st.scroll + tr.drag_delta().x / track.width() * total).clamp(0.0, max_scroll);
        } else if tr.clicked() {
            if let Some(pp) = tr.interact_pointer_pos() {
                let u = (pp.x - track.left()) / track.width();
                st.scroll = (u * total - VIEW_W / 2.0).clamp(0.0, max_scroll);
            }
        }
        let painter = ui.painter();
        painter.rect_filled(track, track.height() / 2.0, theme::DISPLAY_BG);
        let a = track.left() + track.width() * st.scroll / total;
        let b = track.left() + track.width() * (st.scroll + VIEW_W) / total;
        let thumb = Rect::from_min_max(pos2(a, track.top()), pos2(b, track.bottom()));
        painter.rect_filled(thumb, track.height() / 2.0, if tr.hovered() || tr.dragged() { with_alpha(theme::ACCENT, 0.7) } else { theme::GRID_STRONG });
    }
}
