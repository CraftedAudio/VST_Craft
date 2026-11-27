//! The pitch display: the note coming out, the correction meter (with the Expression zone), the
//! output's vibrato trace, the sung note and the reference pitch.

use super::Ctx;
use aldebaran_dsp::notes::{FLAT_NAMES, NOTE_NAMES};
use aldebaran_dsp::tuner::TRACE_LEN;
use aldebaran_kit::theme::{self, with_alpha};
use aldebaran_kit::widgets::drag_param;
use egui::{pos2, vec2, Align2, Color32, Pos2, Rect, Sense, Shape, Stroke, Ui};
use nice_plug::prelude::*;
use std::sync::atomic::Ordering;

#[derive(Default)]
pub struct DisplayState {
    /// The meter's shown correction (cents), smoothed.
    cents: f32,
    /// The last note shown, and how long it has been unvoiced (the name lingers briefly).
    last_note: Option<i32>,
    quiet_s: f32,
    /// A message for the help bar and how long it stays (seconds).
    pub notice: Option<(&'static str, f32)>,
}

pub fn note_label(midi: i32, flats: bool) -> (&'static str, i32) {
    let names = if flats { &FLAT_NAMES } else { &NOTE_NAMES };
    (names[midi.rem_euclid(12) as usize], midi.div_euclid(12) - 2)
}

pub fn show(ui: &mut Ui, c: &mut Ctx, st: &mut DisplayState, detune_hz: bool) {
    let cv = c.cv;
    let p = c.params;
    let s = c.shared;
    let r = Ordering::Relaxed;
    if let Some((_, left)) = st.notice.as_mut() {
        *left -= c.dt;
        if *left <= 0.0 {
            st.notice = None;
        }
    }
    let detected = s.detected.load(r);
    let output = s.output.load(r);
    let target = s.target.load(r);
    let change = s.change_cents.load(r);
    let painter = ui.painter();
    let flats = p.scale.value().scale().prefers_flats(p.key.value().pitch_class());

    // Top left: what's being sung
    painter.text(cv.p(34.0, 84.0), Align2::LEFT_CENTER, "IN", cv.font(10.0), theme::TEXT_FAINT);
    if detected.is_finite() {
        let n = detected.round() as i32;
        let (name, oct) = note_label(n, flats);
        let off = ((detected - n as f32) * 100.0).round();
        painter.text(cv.p(56.0, 84.0), Align2::LEFT_CENTER, format!("{name}{oct}  {off:+.0}c"), cv.mono(12.0), theme::INPUT);
    } else {
        painter.text(cv.p(56.0, 84.0), Align2::LEFT_CENTER, "–", cv.mono(12.0), theme::TEXT_FAINT);
    }
    painter.text(cv.p(34.0, 104.0), Align2::LEFT_CENTER, "KEY", cv.font(10.0), theme::TEXT_FAINT);
    let key_text = if p.midi.value() {
        "MIDI targets".to_owned()
    } else {
        let (k, _) = note_label(p.key.value().pitch_class() as i32, flats);
        format!("{k} {}", ScaleName(p.scale.value().to_index()))
    };
    painter.text(cv.p(56.0, 104.0), Align2::LEFT_CENTER, key_text, cv.font(12.0), theme::TEXT_DIM);

    // The note coming out (it lingers a moment after the voice stops)
    let shown = if target.is_finite() {
        Some(target as i32)
    } else if output.is_finite() {
        Some(output.round() as i32)
    } else {
        None
    };
    if shown.is_some() {
        st.last_note = shown;
        st.quiet_s = 0.0;
    } else {
        st.quiet_s += c.dt;
    }
    let lit = shown.is_some();
    if let Some(n) = shown.or(st.last_note.filter(|_| st.quiet_s < 0.6)) {
        let (name, oct) = note_label(n, flats);
        let col = if lit { theme::TEXT } else { theme::TEXT_FAINT };
        let center = cv.p(358.0, 132.0);
        if lit {
            painter.circle_filled(center, cv.len(46.0), with_alpha(theme::ACCENT, 0.05));
        }
        let (letter, accidental) = name.split_at(1);
        let galley = painter.layout_no_wrap(letter.to_owned(), cv.font(70.0), col);
        let w = galley.size().x;
        let origin = center - vec2(w / 2.0 + if accidental.is_empty() { 0.0 } else { cv.len(10.0) }, galley.size().y / 2.0);
        painter.galley(origin, galley, col);
        let right = origin.x + w;
        if !accidental.is_empty() {
            accidental_glyph(painter, pos2(right + cv.len(11.0), center.y - cv.len(18.0)), cv.len(13.0), accidental == "#", col);
        }
        painter.text(pos2(right + cv.len(4.0), center.y + cv.len(22.0)), Align2::LEFT_CENTER, oct.to_string(), cv.font(14.0), if lit { theme::TEXT_DIM } else { theme::TEXT_FAINT });
    }

    // Vibrato trace (top right): the output's pitch around its note
    let vr = cv.r(510.0, 74.0, 176.0, 50.0);
    painter.text(vr.right_top() + vec2(0.0, -cv.len(1.0)), Align2::RIGHT_TOP, "Vibrato", cv.font(9.5), theme::TEXT_FAINT);
    let pos = s.trace_pos.load(r);
    let n = 120usize;
    let pts: Vec<Pos2> = (0..n)
        .map(|k| {
            let i = (pos + TRACE_LEN - (n - 1 - k)) % TRACE_LEN;
            let v = s.trace[i].load(r).clamp(-1.0, 1.0);
            pos2(vr.left() + vr.width() * k as f32 / (n - 1) as f32, vr.center().y + cv.len(6.0) - v * vr.height() * 0.42)
        })
        .collect();
    painter.hline(vr.x_range(), vr.center().y + cv.len(6.0), Stroke::new(1.0, theme::GRID));
    painter.add(Shape::line(pts, Stroke::new(cv.len(1.6), theme::ACCENT)));

    // Reference pitch (drag, wheel, double-click to type)
    let detune = p.detune.value();
    let text = if detune_hz {
        format!("{:.1} Hz", aldebaran_dsp::notes::a4_for_detune(detune))
    } else {
        format!("{detune:+.1} c")
    };
    painter.text(cv.p(34.0, 192.0), Align2::LEFT_CENTER, "Reference A", cv.font(10.0), theme::TEXT_FAINT);
    let rr = cv.r(100.0, 182.0, 76.0, 20.0);
    let resp = ui.interact(rr, ui.scope_id().with("detune"), Sense::click_and_drag());
    drag_param(ui, &resp, c.setter, &p.detune, cv.len(600.0), true);
    let painter = ui.painter();
    painter.rect_filled(rr, cv.len(4.0), if resp.hovered() || resp.dragged() { theme::PANEL_HI } else { theme::DISPLAY_BG });
    painter.text(rr.center(), Align2::CENTER_CENTER, text, cv.mono(11.0), if detune.abs() > 0.05 { theme::GOLD } else { theme::TEXT_DIM });
    c.hint(&resp, "Reference pitch: tune to something other than A = 440 Hz (415.3 to 466.2 Hz, ±100 cents). Drag, or double-click to type.");

    // Correction meter: right when raising a flat note, left when lowering a sharp one
    let mr = cv.r(110.0, 214.0, 496.0, 22.0);
    let painter = ui.painter();
    painter.rect_filled(mr, cv.len(5.0), theme::DISPLAY_BG);
    let want = if output.is_finite() { change.clamp(-100.0, 100.0) } else { 0.0 };
    st.cents += (want - st.cents) * (1.0 - (-c.dt / 0.03).exp());
    let x_of = |cents: f32| mr.center().x + mr.width() / 2.0 * cents / 100.0;
    let (a, b) = (x_of(0.0).min(x_of(st.cents)), x_of(0.0).max(x_of(st.cents)));
    if b - a > 0.5 {
        let fill = Rect::from_min_max(pos2(a, mr.top() + cv.len(3.0)), pos2(b, mr.bottom() - cv.len(3.0)));
        painter.rect_filled(fill, cv.len(3.0), with_alpha(theme::ACCENT, 0.85));
    }
    painter.vline(x_of(0.0), mr.y_range(), Stroke::new(cv.len(1.5), theme::TEXT_DIM));
    // Expression zone brackets
    let zone = if c.modern() { 100.0 * (1.0 - p.expression.value() / 100.0) } else { 100.0 };
    for side in [-1.0f32, 1.0] {
        let x = x_of(side * zone.max(2.0));
        let br = Stroke::new(cv.len(2.0), theme::GOLD);
        let (top, bot) = (mr.top() - cv.len(3.0), mr.bottom() + cv.len(3.0));
        painter.vline(x, top..=bot, br);
        let inward = -side * cv.len(5.0);
        painter.hline(x..=x + inward, top, br);
        painter.hline(x..=x + inward, bot, br);
    }
    // Scale
    for k in -10..=10 {
        let x = x_of(k as f32 * 10.0);
        let long = k % 5 == 0;
        painter.vline(x, mr.bottom() + cv.len(6.0)..=mr.bottom() + cv.len(if long { 13.0 } else { 9.0 }), Stroke::new(1.0, if long { theme::TEXT_FAINT } else { theme::GRID_STRONG }));
        if long {
            let label = if k == 0 { "0".to_owned() } else { format!("{:+}", k * 10) };
            painter.text(pos2(x, mr.bottom() + cv.len(23.0)), Align2::CENTER_CENTER, label, cv.font(9.5), theme::TEXT_FAINT);
        }
    }
    painter.text(cv.p(358.0, 276.0), Align2::CENTER_CENTER, "correction (cents)", cv.font(9.5), Color32::from_gray(90));
    let meter = ui.interact(mr, ui.scope_id().with("meter"), Sense::hover());
    c.hint(&meter, "Correction meter: how far the pitch is being moved, in cents. Right when a flat note is raised, left when a sharp one is lowered. The gold brackets show the Expression zone.");
}

/// A sharp or flat sign drawn with lines (the default fonts don't all have them), centered at
/// `c`, `h` tall.
pub fn accidental_glyph(painter: &egui::Painter, c: Pos2, h: f32, sharp: bool, col: Color32) {
    let w = h * 0.12;
    if sharp {
        for dx in [-0.18, 0.18] {
            painter.line_segment([c + vec2(dx * h, -0.5 * h + 0.06 * h), c + vec2(dx * h, 0.5 * h + 0.06 * h)], Stroke::new(w * 0.8, col));
        }
        for dy in [-0.16, 0.16] {
            painter.line_segment([c + vec2(-0.36 * h, dy * h + 0.08 * h), c + vec2(0.36 * h, dy * h - 0.08 * h)], Stroke::new(w * 1.5, col));
        }
    } else {
        let x = c.x - 0.18 * h;
        painter.line_segment([pos2(x, c.y - 0.55 * h), pos2(x, c.y + 0.45 * h)], Stroke::new(w * 0.8, col));
        let bowl: Vec<Pos2> = (0..=16)
            .map(|i| {
                let t = i as f32 / 16.0;
                let a = -std::f32::consts::PI * 0.6 + std::f32::consts::PI * 1.2 * t;
                pos2(x + 0.3 * h * a.cos().max(0.0) * 1.2, c.y + 0.2 * h + 0.25 * h * a.sin())
            })
            .collect();
        painter.add(Shape::line(bowl, Stroke::new(w, col)));
    }
}

/// A scale's menu name.
struct ScaleName(usize);

impl std::fmt::Display for ScaleName {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(crate::params::ScaleParam::variants()[self.0])
    }
}
