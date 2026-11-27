//! The performance scope (the last three seconds: the voice's pitch with each double drawn
//! where and when it sings, then each double's pitch and timing against the voice, and the
//! sibilance tamer at work), and the stereo field with the voice and the doubles as dots to
//! drag.

use super::{titled, Ctx, DOUBLE_COLORS, VOICE_COLOR};
use crate::params::IntervalChoice;
use aldebaran_kit::theme::{self, with_alpha};
use aldebaran_kit::widgets::set;
use craft_tune::doubler::{EARLY_MAX_S, LATE_MAX_S, MAX_DOUBLES};
use craft_tune::notes::note_name;
use egui::{pos2, vec2, Align2, Pos2, Rect, Sense, Shape, Stroke, Ui};
use nice_plug::prelude::*;

/// Hops shown (3 ms each).
const VIEW: u64 = 1000;
const HOP_MS: f32 = 3.0;
/// The scope's plot area (design coordinates).
const LEFT: f32 = 316.0;
const RIGHT: f32 = 712.0;
const PITCH: (f32, f32) = (96.0, 250.0);
const CENTS: (f32, f32) = (270.0, 340.0);
const TIMING: (f32, f32) = (360.0, 430.0);
const SIB: (f32, f32) = (440.0, 450.0);
const CENTS_RANGE: f32 = 50.0;
/// The timing lane: from this early to this late (ms).
const TIMING_LO: f32 = -EARLY_MAX_S * 1000.0 - 5.0;
const TIMING_HI: f32 = LATE_MAX_S * 1000.0 + 5.0;

/// The stereo field's track.
const FIELD_L: f32 = 372.0;
const FIELD_R: f32 = 700.0;
const VOICE_ROW: f32 = 530.0;
const DOUBLE_ROW: f32 = 576.0;

pub struct ScopeState {
    /// The pitch lane's range (MIDI), easing toward what's being sung.
    lo: f32,
    hi: f32,
}

impl Default for ScopeState {
    fn default() -> Self {
        Self { lo: 52.0, hi: 64.0 }
    }
}

/// Draws a polyline that breaks wherever a point is missing.
fn polyline(painter: &egui::Painter, points: impl Iterator<Item = Option<Pos2>>, stroke: Stroke) {
    let mut run: Vec<Pos2> = Vec::new();
    for p in points {
        match p {
            Some(p) => run.push(p),
            None => {
                if run.len() > 1 {
                    painter.add(Shape::line(std::mem::take(&mut run), stroke));
                } else {
                    run.clear();
                }
            }
        }
    }
    if run.len() > 1 {
        painter.add(Shape::line(run, stroke));
    }
}

fn lane_box(ui: &Ui, c: &Ctx, (top, bottom): (f32, f32), title: &str) {
    let cv = c.cv;
    let painter = ui.painter();
    painter.rect_filled(cv.r(LEFT, top, RIGHT - LEFT, bottom - top), cv.len(4.0), theme::DISPLAY_BG);
    painter.text(cv.p(LEFT + 6.0, top + 8.0), Align2::LEFT_CENTER, title, cv.font(8.5), theme::TEXT_FAINT);
}

pub fn show(ui: &mut Ui, c: &Ctx, st: &mut ScopeState) {
    let cv = c.cv;
    let p = c.params;
    titled(ui, &cv, Rect::from_min_size(pos2(272.0, 64.0), vec2(456.0, 400.0)), "PERFORMANCE");
    let painter = ui.painter().clone();
    // Legend
    let pair = c.pair();
    let intervals = [p.interval_1.value(), p.interval_2.value()];
    let mut x = 712.0;
    for i in (0..MAX_DOUBLES).rev() {
        if i == 1 && !pair {
            continue;
        }
        let tag = match intervals[i] {
            IntervalChoice::Unison => "",
            IntervalChoice::OctaveDown => " (8vb)",
            IntervalChoice::OctaveUp => " (8va)",
        };
        let text = format!("Double {}{tag}", i + 1);
        let w = 12.0 + text.len() as f32 * 5.6;
        x -= w;
        painter.circle_filled(cv.p(x, 82.0), cv.len(3.5), DOUBLE_COLORS[i]);
        painter.text(cv.p(x + 7.0, 82.0), Align2::LEFT_CENTER, text, cv.font(9.5), theme::TEXT_DIM);
        x -= 10.0;
    }
    x -= 40.0;
    painter.circle_filled(cv.p(x, 82.0), cv.len(3.5), VOICE_COLOR);
    painter.text(cv.p(x + 7.0, 82.0), Align2::LEFT_CENTER, "Voice", cv.font(9.5), theme::TEXT_DIM);

    lane_box(ui, c, PITCH, "");
    lane_box(ui, c, CENTS, "PITCH AGAINST THE VOICE");
    lane_box(ui, c, TIMING, "TIMING AGAINST THE VOICE");
    let trace = &c.shared.trace;
    let written = trace.written();
    let first = written.saturating_sub(VIEW.min(crate::TRACE_LEN as u64 - 8));
    let frames: Vec<(u64, craft_tune::doubler::Frame)> = (first..written).map(|n| (n, trace.get(n))).collect();
    let px_per_hop = (RIGHT - LEFT) / VIEW as f32;
    let x_of = |n: u64, late_ms: f32| -> Option<f32> {
        let x = RIGHT - (written - 1 - n) as f32 * px_per_hop + late_ms / HOP_MS * px_per_hop;
        (LEFT..=RIGHT).contains(&x).then_some(x)
    };

    // The pitch lane follows what's being sung
    let (mut lo, mut hi) = (f32::MAX, f32::MIN);
    for (_, f) in &frames {
        if let Some(m) = f.pitch {
            lo = lo.min(m);
            hi = hi.max(m);
        }
    }
    if lo <= hi {
        let mid = 0.5 * (lo + hi);
        let half = (0.5 * (hi - lo) + 1.0).max(2.5);
        st.lo += (mid - half - st.lo) * 0.12;
        st.hi += (mid + half - st.hi) * 0.12;
    }
    let (plo, phi) = (st.lo, st.hi.max(st.lo + 1.0));
    let y_pitch = |m: f32| PITCH.1 - 6.0 - (m - plo) / (phi - plo) * (PITCH.1 - PITCH.0 - 12.0);
    for m in plo.ceil() as i32..=phi.floor() as i32 {
        let y = y_pitch(m as f32);
        let strong = m.rem_euclid(12) == 0;
        painter.hline(cv.p(LEFT, y).x..=cv.p(RIGHT, y).x, cv.p(0.0, y).y, Stroke::new(1.0, if strong { theme::GRID_STRONG } else { theme::GRID }));
        if (phi - plo) < 14.0 || m.rem_euclid(2) == 0 {
            painter.text(cv.p(LEFT - 6.0, y), Align2::RIGHT_CENTER, note_name(m), cv.font(8.5), theme::TEXT_FAINT);
        }
    }
    let line = |w: f32, col| Stroke::new(cv.len(w), col);
    // The doubles first, under the voice
    for i in (0..MAX_DOUBLES).rev() {
        let pts = frames.iter().map(|(n, f)| {
            let m = f.pitch.filter(|_| f.live[i])?;
            let x = x_of(*n, f.timing_ms[i])?;
            Some(cv.p(x, y_pitch(m + f.cents[i] / 100.0).clamp(PITCH.0, PITCH.1)))
        });
        polyline(&painter, pts, line(1.6, with_alpha(DOUBLE_COLORS[i], 0.85)));
    }
    polyline(&painter, frames.iter().map(|(n, f)| Some(cv.p(x_of(*n, 0.0)?, y_pitch(f.pitch?)))), line(2.0, VOICE_COLOR));

    // Pitch against the voice
    // Below the lane's title
    let y_cents = |cents: f32| {
        let (top, bottom) = (CENTS.0 + 16.0, CENTS.1 - 4.0);
        0.5 * (top + bottom) - (cents / CENTS_RANGE).clamp(-1.0, 1.0) * 0.5 * (bottom - top)
    };
    let mid = y_cents(0.0);
    painter.hline(cv.p(LEFT, mid).x..=cv.p(RIGHT, mid).x, cv.p(0.0, mid).y, Stroke::new(1.0, with_alpha(VOICE_COLOR, 0.5)));
    for (v, label) in [(CENTS_RANGE * 0.8, "+40 c"), (-CENTS_RANGE * 0.8, "-40 c")] {
        let y = y_cents(v);
        painter.hline(cv.p(LEFT, y).x..=cv.p(RIGHT, y).x, cv.p(0.0, y).y, Stroke::new(1.0, theme::GRID));
        painter.text(cv.p(LEFT - 6.0, y), Align2::RIGHT_CENTER, label, cv.font(8.0), theme::TEXT_FAINT);
    }
    painter.text(cv.p(LEFT - 6.0, mid), Align2::RIGHT_CENTER, "0", cv.font(8.0), theme::TEXT_FAINT);
    for i in (0..MAX_DOUBLES).rev() {
        let pts = frames.iter().map(|(n, f)| {
            f.pitch.filter(|_| f.live[i])?;
            Some(cv.p(x_of(*n, 0.0)?, y_cents(f.cents[i])))
        });
        polyline(&painter, pts, line(1.5, DOUBLE_COLORS[i]));
    }

    // Timing against the voice: late is up
    let y_ms = |ms: f32| TIMING.1 - 4.0 - (ms.clamp(TIMING_LO, TIMING_HI) - TIMING_LO) / (TIMING_HI - TIMING_LO) * (TIMING.1 - TIMING.0 - 20.0);
    for (v, label) in [(0.0, "0"), (-EARLY_MAX_S * 1000.0, "-15 ms"), (LATE_MAX_S * 1000.0, "+35 ms")] {
        let y = y_ms(v);
        let col = if v == 0.0 { with_alpha(VOICE_COLOR, 0.5) } else { theme::GRID };
        painter.hline(cv.p(LEFT, y).x..=cv.p(RIGHT, y).x, cv.p(0.0, y).y, Stroke::new(1.0, col));
        painter.text(cv.p(LEFT - 6.0, y), Align2::RIGHT_CENTER, label, cv.font(8.0), theme::TEXT_FAINT);
    }
    painter.text(cv.p(RIGHT - 6.0, TIMING.0 + 8.0), Align2::RIGHT_CENTER, "late", cv.font(8.5), theme::TEXT_FAINT);
    painter.text(cv.p(RIGHT - 6.0, TIMING.1 - 8.0), Align2::RIGHT_CENTER, "early", cv.font(8.5), theme::TEXT_FAINT);
    for i in (0..MAX_DOUBLES).rev() {
        let pts = frames.iter().map(|(n, f)| {
            if !f.live[i] {
                return None;
            }
            Some(cv.p(x_of(*n, 0.0)?, y_ms(f.timing_ms[i])))
        });
        polyline(&painter, pts, line(1.5, DOUBLE_COLORS[i]));
    }

    // The sibilance tamer at work
    painter.rect_filled(cv.r(LEFT, SIB.0, RIGHT - LEFT, SIB.1 - SIB.0), cv.len(2.0), theme::DISPLAY_BG);
    for (n, f) in &frames {
        if f.duck_db < -1.0 {
            if let Some(x) = x_of(*n, 0.0) {
                let a = (-f.duck_db / 30.0).clamp(0.15, 1.0);
                painter.rect_filled(cv.r(x, SIB.0, px_per_hop.max(0.6) + 0.4, SIB.1 - SIB.0), 0.0, with_alpha(theme::GOLD, a));
            }
        }
    }
    painter.text(cv.p(LEFT - 6.0, 0.5 * (SIB.0 + SIB.1)), Align2::RIGHT_CENTER, "S", cv.font(8.5), theme::GOLD);

    if written == 0 || frames.iter().all(|(_, f)| f.pitch.is_none()) {
        painter.text(cv.p(0.5 * (LEFT + RIGHT), 0.5 * (PITCH.0 + PITCH.1)), Align2::CENTER_CENTER, "Play a vocal to see the voice and its doubles", cv.font(11.0), theme::TEXT_FAINT);
    }
    let r = ui.interact(cv.r(LEFT, PITCH.0, RIGHT - LEFT, SIB.1 - PITCH.0), ui.scope_id().with("scope"), Sense::hover());
    c.tip(r, "The last three seconds. Top: the voice's pitch (blue) with each double drawn where and when it sings. Below: each double's pitch against the voice (cents) and its timing (ms, late is up). The gold strip lights where the sibilance tamer ducks the doubles.");
}

/// Which dot is being dragged.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Dot {
    Voice,
    Double(usize),
}

fn x_of_pan(v: f32) -> f32 {
    FIELD_L + (v / 100.0 + 1.0) * 0.5 * (FIELD_R - FIELD_L)
}

pub fn stereo(ui: &mut Ui, c: &Ctx) {
    let cv = c.cv;
    let p = c.params;
    let stereo = c.stereo();
    let pair = c.pair();
    titled(ui, &cv, Rect::from_min_size(pos2(272.0, 476.0), vec2(456.0, 148.0)), "STEREO FIELD");
    let painter = ui.painter().clone();
    for (x, label) in [(-100.0, "L"), (-50.0, "50"), (0.0, "C"), (50.0, "50"), (100.0, "R")] {
        let xx = x_of_pan(x);
        painter.text(cv.p(xx, 504.0), Align2::CENTER_CENTER, label, cv.font(9.0), theme::TEXT_FAINT);
        painter.vline(cv.p(xx, 0.0).x, cv.p(0.0, 514.0).y..=cv.p(0.0, 592.0).y, Stroke::new(1.0, if x == 0.0 { theme::GRID_STRONG } else { theme::GRID }));
    }
    for (y, label) in [(VOICE_ROW, "VOICE"), (DOUBLE_ROW, if pair { "DOUBLES" } else { "DOUBLE" })] {
        painter.text(cv.p(290.0, y), Align2::LEFT_CENTER, label, cv.font(9.0), theme::TEXT_DIM);
        painter.hline(cv.p(FIELD_L, 0.0).x..=cv.p(FIELD_R, 0.0).x, cv.p(0.0, y).y, Stroke::new(cv.len(3.0), theme::DISPLAY_BG));
    }
    let gain = |level: &FloatParam| crate::params::gain(level).min(2.0);
    let dots: Vec<(Dot, f32, f32, egui::Color32, &str, f32)> = {
        let mut d = vec![(Dot::Voice, p.original_pan.value(), VOICE_ROW, VOICE_COLOR, "V", gain(&p.original_level))];
        d.push((Dot::Double(0), p.double_pan.value(), DOUBLE_ROW, DOUBLE_COLORS[0], "1", gain(&p.double_level)));
        if pair {
            d.push((Dot::Double(1), -p.double_pan.value(), DOUBLE_ROW, DOUBLE_COLORS[1], "2", gain(&p.double2_level)));
        }
        d
    };
    for (dot, pan, y, color, label, level) in dots {
        let centre = cv.p(x_of_pan(pan), y);
        let id = ui.scope_id().with(("dot", dot == Dot::Voice, matches!(dot, Dot::Double(1))));
        let rect = Rect::from_center_size(centre, vec2(cv.len(24.0), cv.len(24.0)));
        let r = ui.interact(rect, id, if stereo { Sense::click_and_drag() } else { Sense::hover() });
        let param = if dot == Dot::Voice { &p.original_pan } else { &p.double_pan };
        let sign = if dot == Dot::Double(1) { -1.0 } else { 1.0 };
        if stereo {
            if r.drag_started() {
                c.setter.begin_set_parameter(param);
            }
            if r.dragged() {
                if let Some(pos) = ui.input(|i| i.pointer.interact_pos()) {
                    let x = cv.to_design(pos).x;
                    let v = ((x - FIELD_L) / (FIELD_R - FIELD_L) * 2.0 - 1.0).clamp(-1.0, 1.0) * 100.0 * sign;
                    c.setter.set_parameter(param, v.round());
                }
            }
            if r.drag_stopped() {
                c.setter.end_set_parameter(param);
            }
            if r.double_clicked() {
                set(c.setter, param, 0.0);
            }
        }
        let col = if stereo { color } else { theme::TEXT_FAINT };
        let active = r.hovered() || r.dragged();
        // A halo for the level
        painter.circle_filled(centre, cv.len(9.0 + 7.0 * level.sqrt()), with_alpha(col, 0.12 + 0.1 * level.min(1.0)));
        painter.circle_filled(centre, cv.len(9.0), if active { col } else { with_alpha(col, 0.85) });
        painter.text(centre, Align2::CENTER_CENTER, label, cv.font(10.0), theme::BG);
        let tip = match dot {
            Dot::Voice => "The voice: drag it left or right (Original Pan). Double-click to center it. The halo shows its level.",
            Dot::Double(_) if pair => "A double: drag it to widen or narrow the pair (Double Pan; the other double mirrors it). Double-click to center both.",
            Dot::Double(_) => "The double: drag it left or right (Double Pan). Double-click to center it.",
        };
        c.tip(r, tip);
    }
    if !stereo {
        painter.text(cv.p(500.0, 606.0), Align2::CENTER_CENTER, "Mono track: everything plays in the middle.", cv.font(10.0), theme::GOLD);
    } else {
        painter.text(cv.p(500.0, 606.0), Align2::CENTER_CENTER, format!("Voice {}   ·   Double {}", p.original_pan, p.double_pan), cv.font(10.0), theme::TEXT_FAINT);
    }
}
