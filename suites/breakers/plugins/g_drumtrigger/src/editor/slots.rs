//! The eight slot strips: what each plays (load, articulation, status) and either its mixer
//! (volume, pan, tune, solo, mute, phase) or its curves (attack / sustain / release envelope,
//! dynamics, velocity and the velocity range it plays). The third view, PRE-HIT, is drawn by
//! `prehit.rs`.
//!
//! Loading: the LOAD menu (WAV files, a folder, a built-in drum), a double-click in the browser
//! (into the selected slot, the one with the blinking light), or dragging from the browser or
//! from Explorer onto a strip. Several WAV files dropped together become one instrument.

use super::browser::Dragged;
use super::widgets::*;
use crate::model::{Channel, Slot, Source, SLOTS};
use crate::session::{lock, Member, SlotStatus};
use breakers_dsp::trigger::synth::Drum;
use breakers_kit::Panel;
use egui::{pos2, Align2, Color32, CornerRadius, FontId, Rect, Sense, Shape, Stroke, StrokeKind, Ui};
use std::path::PathBuf;

pub const TOP: f32 = 454.0;
const STRIP_W: f32 = 128.0;

pub enum Action {
    /// Select a slot (the browser's double-click target).
    Select(usize),
    /// Load a source into a slot (records an undo step).
    Load(usize, Source),
    PickFiles(usize),
    PickFolder(usize),
    /// The same for a pre-hit layer.
    SelectPre(usize),
    LoadPre(usize, Source),
    PickPreFile(usize),
}

/// What the slot panel shows.
#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub enum View {
    #[default]
    Mixer,
    Curves,
    PreHit,
}

/// The articulation names and loaded sizes of a member's slots.
pub fn slot_info(member: &Member) -> Vec<(Vec<String>, usize, usize)> {
    let loaded = lock(&member.loaded);
    (0..SLOTS)
        .map(|i| match &loaded[i] {
            Some(inst) => {
                let art = member.art[i].load(std::sync::atomic::Ordering::Relaxed).min(inst.articulations.len().saturating_sub(1));
                let a = &inst.articulations[art];
                (inst.names(), a.layers.len(), a.layers.iter().map(|l| l.takes.len()).max().unwrap_or(0))
            }
            None => (Vec::new(), 0, 0),
        })
        .collect()
}

/// Sources from files dropped from the system: a folder becomes an instrument, WAV files a set
/// of one-shots.
pub fn dropped_source(paths: &[PathBuf]) -> Option<Source> {
    if let Some(dir) = paths.iter().find(|p| p.is_dir()) {
        return Some(Source::Folder { path: dir.to_string_lossy().into_owned() });
    }
    let wavs: Vec<String> = paths.iter().filter(|p| crate::library::is_wav(p)).map(|p| p.to_string_lossy().into_owned()).collect();
    (!wavs.is_empty()).then_some(Source::Files { paths: wavs })
}

/// The header row above the strips: the view switch, Curve Link and the all-slot buttons
/// (the pre-hit's own controls in the PRE-HIT view).
pub fn header(ui: &mut Ui, p: &Panel, c: &mut Channel, member: &Member, view: &mut View) -> Change {
    let mut ch = Change::default();
    let painter = ui.painter().clone();
    painter.text(p.pos(14.0, TOP + 12.0), Align2::LEFT_CENTER, "SLOTS", p.font(9.5), TEAL);
    if button(ui, p.rect(58.0, TOP + 4.0, 54.0, 16.0), "MIXER", *view == View::Mixer, TEAL, p.len(8.5), "Show each slot's volume, pan, tune, solo, mute and phase").clicked() {
        *view = View::Mixer;
    }
    if button(ui, p.rect(114.0, TOP + 4.0, 54.0, 16.0), "CURVES", *view == View::Curves, TEAL, p.len(8.5), "Show each slot's envelope, dynamics, velocity curve and velocity range").clicked() {
        *view = View::Curves;
    }
    if button(ui, p.rect(170.0, TOP + 4.0, 62.0, 16.0), "   PRE-HIT", *view == View::PreHit, ORANGE, p.len(8.5), "Pre-hit: up to two sounds that end on each hit (a reversed sample builds up into it)").clicked() {
        *view = View::PreHit;
    }
    // Lit while a pre-hit plays (and adds latency)
    led(&painter, p.pos(180.0, TOP + 12.0), p.len(3.0), ORANGE, if super::prehit::active(c) { 1.0 } else { 0.0 });
    if *view == View::PreHit {
        return super::prehit::header(ui, p, c, member);
    }
    if *view == View::Curves {
        painter.text(p.pos(242.0, TOP + 12.0), Align2::LEFT_CENTER, "CURVE LINK", p.font(8.5), LABEL);
        let items: [(&str, &str); 6] = [("A", "attack"), ("S", "sustain"), ("R", "release"), ("DYN", "dynamics"), ("VEL", "velocity"), ("RANGE", "range")];
        let mut x = 302.0;
        for (label, what) in items {
            let w = if label.len() > 2 { 40.0 } else { 22.0 };
            let lit = match what {
                "attack" => c.link.attack,
                "sustain" => c.link.sustain,
                "release" => c.link.release,
                "dynamics" => c.link.dynamics,
                "velocity" => c.link.velocity,
                _ => c.link.range,
            };
            if button(ui, p.rect(x, TOP + 4.0, w, 16.0), label, lit, TEAL, p.len(8.0), &format!("Link {what}: moving it on one slot moves it on all eight")).clicked() {
                ch.discrete = true;
                ch.changed = true;
                match what {
                    "attack" => c.link.attack = !lit,
                    "sustain" => c.link.sustain = !lit,
                    "release" => c.link.release = !lit,
                    "dynamics" => c.link.dynamics = !lit,
                    "velocity" => c.link.velocity = !lit,
                    _ => c.link.range = !lit,
                }
            }
            x += w + 3.0;
        }
    }
    if button(ui, p.rect(842.0, TOP + 4.0, 92.0, 16.0), "FLIP ALL PHASES", false, TEAL, p.len(8.0), "Invert the polarity of all eight slots (when blending them with the original)").clicked() {
        let all = c.slots.iter().all(|s| s.phase);
        for s in c.slots.iter_mut() {
            s.phase = !all;
        }
        ch.discrete = true;
        ch.changed = true;
    }
    if button(ui, p.rect(938.0, TOP + 4.0, 94.0, 16.0), "CLEAR ALL SLOTS", false, TEAL, p.len(8.0), "Empty all eight slots (Alt+click a slot's X does the same)").clicked() {
        for s in c.slots.iter_mut() {
            s.source = Source::Empty;
            s.articulation.clear();
        }
        ch.discrete = true;
        ch.changed = true;
    }
    ch
}

/// Applies a slot edit to the slot, and to all slots for linked curve controls.
fn linked(c: &mut Channel, i: usize, link: bool, f: impl Fn(&mut Slot)) {
    if link {
        c.slots.iter_mut().for_each(&f);
    } else {
        f(&mut c.slots[i]);
    }
}

/// Draws the strips. Changes go into `c`; loading and selecting come back as actions.
#[allow(clippy::too_many_arguments)]
pub fn strips(ui: &mut Ui, p: &Panel, c: &mut Channel, member: &Member, selected: usize, curves: bool, blink: bool, file_hover: Option<egui::Pos2>, actions: &mut Vec<Action>) -> Change {
    let mut ch = Change::default();
    let status = lock(&member.status).clone();
    let info = slot_info(member);
    let any_solo = c.any_solo();
    for i in 0..SLOTS {
        let x = 8.0 + i as f32 * STRIP_W;
        let w = STRIP_W - 4.0;
        let y0 = TOP + 24.0;
        let painter = ui.painter().clone();
        let strip = p.rect(x, y0, w, 692.0 - y0);
        painter.rect_filled(strip, CornerRadius::same(p.len(4.0) as u8), PANEL);
        painter.rect_stroke(strip, CornerRadius::same(p.len(4.0) as u8), Stroke::new(1.0, if i == selected { alpha(TEAL, 0.6) } else { Color32::from_black_alpha(160) }), StrokeKind::Inside);

        // Drops: from the browser, and files from the system
        let drop = ui.interact(strip, ui.scope_id().with(("strip_drop", i)), Sense::hover());
        if let Some(payload) = drop.dnd_hover_payload::<Dragged>() {
            let _ = payload;
            painter.rect_stroke(strip, CornerRadius::same(p.len(4.0) as u8), Stroke::new(2.0, TEAL), StrokeKind::Inside);
        }
        if let Some(payload) = drop.dnd_release_payload::<Dragged>() {
            actions.push(Action::Load(i, payload.0.clone()));
        }
        if file_hover.is_some_and(|q| strip.contains(q)) {
            painter.rect_filled(strip, CornerRadius::same(p.len(4.0) as u8), alpha(TEAL, 0.12));
            painter.rect_stroke(strip, CornerRadius::same(p.len(4.0) as u8), Stroke::new(2.0, TEAL), StrokeKind::Inside);
        }

        // Header: number and selection light, the sound's name and status
        let sel = p.rect(x + 4.0, y0 + 4.0, 22.0, 16.0);
        let sel_resp = tip(ui.interact(sel, ui.scope_id().with(("slot_sel", i)), Sense::click()), "Select this slot: double-clicking in the browser loads into it");
        led(&painter, p.pos(x + 10.0, y0 + 12.0), p.len(3.2), TEAL, if i == selected { if blink { 1.0 } else { 0.35 } } else { 0.0 });
        painter.text(p.pos(x + 20.0, y0 + 12.0), Align2::CENTER_CENTER, format!("{}", i + 1), p.font(10.0), TEXT);
        if sel_resp.clicked() {
            actions.push(Action::Select(i));
        }
        let s = &c.slots[i];
        let name_rect = p.rect(x + 28.0, y0 + 4.0, w - 32.0, 16.0);
        let name_resp = tip(ui.interact(name_rect, ui.scope_id().with(("slot_name", i)), Sense::click()), &match &s.source {
            Source::Folder { path } => path.clone(),
            Source::Files { paths } => paths.join("\n"),
            _ => String::new(),
        });
        if name_resp.clicked() {
            actions.push(Action::Select(i));
        }
        let (text, color, italic) = match (&status[i], s.source.is_empty()) {
            (_, true) => ("(empty)".to_owned(), DIM, false),
            (SlotStatus::Loading, _) => (format!("{}...", s.source.name()), LABEL, true),
            (SlotStatus::Missing(n), _) => (format!("Missing: {n}"), RED, true),
            (SlotStatus::Error(_), _) => (format!("Error: {}", s.source.name()), RED, true),
            _ => (s.source.name(), TEXT, false),
        };
        let galley = painter.layout_no_wrap(text, FontId::proportional(p.len(9.5)), color);
        let clip = painter.with_clip_rect(name_rect);
        let pos = pos2(name_rect.left(), name_rect.center().y - galley.size().y / 2.0);
        clip.galley(pos, galley, color);
        if italic {
            clip.line_segment([pos2(name_rect.left(), name_rect.bottom() - 1.0), pos2(name_rect.right(), name_rect.bottom() - 1.0)], Stroke::new(1.0, alpha(color, 0.4)));
        }

        // Articulation
        let art_rect = p.rect(x + 4.0, y0 + 22.0, w - 8.0, 15.0);
        let names = &info[i].0;
        if names.len() > 1 {
            let current = names.iter().position(|n| *n == s.articulation).unwrap_or(0);
            let mut ui_art = ui.new_child(egui::UiBuilder::new().max_rect(art_rect));
            ui_art.style_mut().override_font_id = Some(FontId::proportional(p.len(9.0)));
            ui_art.spacing_mut().interact_size.y = art_rect.height();
            egui::ComboBox::from_id_salt(("art", i)).width(art_rect.width() - p.len(14.0)).selected_text(names[current].clone()).show_ui(&mut ui_art, |ui| {
                for (k, n) in names.iter().enumerate() {
                    if ui.selectable_label(k == current, n).clicked() && k != current {
                        c.slots[i].articulation = n.clone();
                        ch.changed = true;
                        ch.discrete = true;
                    }
                }
            });
        } else {
            painter.rect_filled(art_rect, CornerRadius::same(3), INSET);
            let t = if s.source.is_empty() { "" } else { "single articulation" };
            painter.text(art_rect.center(), Align2::CENTER_CENTER, t, p.font(8.0), DIM);
        }

        // Load and clear
        let load = p.rect(x + 4.0, y0 + 40.0, w - 30.0, 15.0);
        let load_resp = button(ui, load, "LOAD", false, TEAL, p.len(8.5), "Load WAV files, a folder of samples or a built-in drum into this slot");
        egui::Popup::menu(&load_resp).show(|ui| {
            ui.set_min_width(p.len(160.0));
            if ui.button("WAV files (one-shots)...").clicked() {
                actions.push(Action::PickFiles(i));
            }
            if ui.button("Sample folder (instrument)...").clicked() {
                actions.push(Action::PickFolder(i));
            }
            ui.separator();
            for group in ["Kicks", "Snares", "Toms"] {
                ui.menu_button(group, |ui| {
                    for d in Drum::ALL.into_iter().filter(|d| d.group() == group) {
                        if ui.button(d.name()).clicked() {
                            actions.push(Action::Load(i, Source::Builtin { id: d.id().into() }));
                        }
                    }
                });
            }
        });
        let clear = p.rect(x + w - 24.0, y0 + 40.0, 20.0, 15.0);
        if button(ui, clear, "X", false, RED, p.len(8.5), "Clear this slot (Alt+click: clear all slots)").clicked() {
            if ui.input(|i| i.modifiers.alt) {
                for s in c.slots.iter_mut() {
                    s.source = Source::Empty;
                    s.articulation.clear();
                }
            } else {
                c.slots[i].source = Source::Empty;
                c.slots[i].articulation.clear();
            }
            ch.changed = true;
            ch.discrete = true;
        }

        let cx = x + w / 2.0;
        let enabled = !c.slots[i].source.is_empty();
        let merge = |ch: &mut Change, k: Change| {
            ch.started |= k.started;
            ch.changed |= k.changed;
            ch.discrete |= k.discrete;
        };
        if !curves {
            // Mixer
            let ky = y0 + 86.0;
            let mut v = c.slots[i].volume_db;
            let k = knob(ui, p, cx - 40.0, ky, 12.0, "VOL", &mut v, Spec::lin(-60.0, 12.0, 0.0), &|v| format!("{v:+.1}"), enabled, "Slot volume (dB)");
            if k.changed {
                c.slots[i].volume_db = v;
            }
            merge(&mut ch, k);
            let mut v = c.slots[i].pan;
            let pan_text = |v: f32| if v.abs() < 0.5 { "C".to_owned() } else if v < 0.0 { format!("L{:.0}", -v) } else { format!("R{v:.0}") };
            let k = knob(ui, p, cx, ky, 12.0, "PAN", &mut v, Spec::lin(-100.0, 100.0, 0.0), &pan_text, enabled, "Slot pan");
            if k.changed {
                c.slots[i].pan = v;
            }
            merge(&mut ch, k);
            let mut v = c.slots[i].tune;
            let k = knob(ui, p, cx + 40.0, ky, 12.0, "TUNE", &mut v, Spec::lin(-24.0, 24.0, 0.0), &|v| format!("{v:+.1}"), enabled, "Slot tuning in semitones (also changes the length)");
            if k.changed {
                c.slots[i].tune = v;
            }
            merge(&mut ch, k);
            let by = y0 + 124.0;
            let bw = (w - 16.0) / 3.0;
            let s = c.slots[i].clone();
            if button(ui, p.rect(x + 4.0, by, bw, 18.0), "S", s.solo, YELLOW, p.len(9.5), "Solo this slot").clicked() {
                c.slots[i].solo = !s.solo;
                ch.changed = true;
                ch.discrete = true;
            }
            if button(ui, p.rect(x + 8.0 + bw, by, bw, 18.0), "M", s.mute, RED, p.len(9.5), "Mute this slot").clicked() {
                c.slots[i].mute = !s.mute;
                ch.changed = true;
                ch.discrete = true;
            }
            if button(ui, p.rect(x + 12.0 + 2.0 * bw, by, bw, 18.0), "PHASE", s.phase, TEAL, p.len(8.0), "Invert this slot's polarity").clicked() {
                c.slots[i].phase = !s.phase;
                ch.changed = true;
                ch.discrete = true;
            }
            let heard = !s.mute && (!any_solo || s.solo);
            let (layers, rr) = (info[i].1, info[i].2);
            let line = if layers > 0 { format!("{layers} layer{}  x  {rr} RR", if layers == 1 { "" } else { "s" }) } else { String::new() };
            painter.text(p.pos(cx, y0 + 158.0), Align2::CENTER_CENTER, line, p.font(8.5), DIM);
            if enabled && !heard {
                painter.text(p.pos(cx, y0 + 178.0), Align2::CENTER_CENTER, if s.mute { "MUTED" } else { "NOT SOLOED" }, p.font(8.5), ORANGE);
            }
        } else {
            // Curves: the envelope
            let s = c.slots[i].clone();
            let g = p.rect(x + 6.0, y0 + 58.0, w - 12.0, 22.0);
            envelope_graph(&painter, g, &s);
            let ky = y0 + 101.0;
            let mut v = s.attack_ms;
            let k = knob(ui, p, cx - 40.0, ky, 10.0, "A", &mut v, Spec::lin(0.0, 500.0, 0.0), &|v| if v < 10.0 { format!("{v:.1}ms") } else { format!("{v:.0}ms") }, enabled, "Attack: how long the sample takes to reach full level");
            if k.changed {
                linked(c, i, c.link.attack, |s| s.attack_ms = v);
            }
            merge(&mut ch, k);
            let mut v = s.sustain_s;
            let k = knob(ui, p, cx, ky, 10.0, "S", &mut v, Spec::lin(0.0, 10.0, 5.0), &|v| format!("{v:.2}s"), enabled, "Sustain: how long the sample stays at full level before the release");
            if k.changed {
                linked(c, i, c.link.sustain, |s| s.sustain_s = v);
            }
            merge(&mut ch, k);
            let mut v = s.release_s;
            let k = knob(ui, p, cx + 40.0, ky, 10.0, "R", &mut v, Spec::log(0.01, 10.0, 10.0), &|v| format!("{v:.2}s"), enabled, "Release: how long the sample takes to fade out after the sustain");
            if k.changed {
                linked(c, i, c.link.release, |s| s.release_s = v);
            }
            merge(&mut ch, k);
            // Velocity
            let s = c.slots[i].clone();
            let g = p.rect(x + 6.0, y0 + 133.0, w - 12.0, 20.0);
            velocity_graph(&painter, g, &s);
            let ky = y0 + 176.0;
            let mut v = s.dynamics;
            let k = knob(ui, p, cx - 40.0, ky, 10.0, "DYN", &mut v, Spec::lin(0.0, 200.0, 100.0), &|v| format!("{v:.0}"), enabled, "Dynamics: lower makes soft hits louder (less range), higher makes them softer");
            if k.changed {
                linked(c, i, c.link.dynamics, |s| s.dynamics = v);
            }
            merge(&mut ch, k);
            let mut v = s.velocity;
            let k = knob(ui, p, cx, ky, 10.0, "VEL", &mut v, Spec::lin(0.0, 100.0, 50.0), &|v| format!("{v:.0}"), enabled, "Velocity curve: 50 is linear, higher plays soft hits harder, lower plays hard hits softer");
            if k.changed {
                linked(c, i, c.link.velocity, |s| s.velocity = v);
            }
            merge(&mut ch, k);
            // Range: two small values
            painter.text(p.pos(cx + 40.0, ky - 19.0), Align2::CENTER_CENTER, "RANGE", p.font(8.5), if enabled { LABEL } else { DIM });
            let mut lo = s.range_lo;
            let mut hi = s.range_hi;
            let k1 = drag_value(ui, p, cx + 26.0, ky - 10.0, &mut lo, 0.0, 127.0, enabled, ("lo", i), "The softest velocity this slot plays (after its velocity curve)");
            let k2 = drag_value(ui, p, cx + 26.0, ky + 8.0, &mut hi, 0.0, 127.0, enabled, ("hi", i), "The hardest velocity this slot plays (after its velocity curve)");
            if k1.changed || k2.changed {
                let (lo, hi) = (lo.min(hi), hi.max(lo));
                linked(c, i, c.link.range, |s| {
                    s.range_lo = lo;
                    s.range_hi = hi;
                });
            }
            merge(&mut ch, k1);
            merge(&mut ch, k2);
        }
    }
    ch
}

/// A small number dragged sideways (screen box at the design point, 28 x 14).
#[allow(clippy::too_many_arguments)]
fn drag_value(ui: &mut Ui, p: &Panel, x: f32, y: f32, v: &mut f32, lo: f32, hi: f32, enabled: bool, salt: (&str, usize), tip_text: &str) -> Change {
    let r = p.rect(x, y, 28.0, 14.0);
    let resp = tip(ui.interact(r, ui.scope_id().with(("dv", salt.0, salt.1)), if enabled { Sense::click_and_drag() } else { Sense::hover() }), tip_text);
    let mut ch = Change::default();
    if resp.drag_started() {
        ch.started = true;
    }
    if resp.dragged() {
        let d = (resp.drag_delta().x - resp.drag_delta().y) * 0.5;
        let n = (*v + d).clamp(lo, hi);
        if n != *v {
            *v = n;
            ch.changed = true;
        }
    }
    if resp.hovered() {
        let s = ui.input(|i| i.smooth_scroll_delta.y);
        if s.abs() > 0.5 {
            *v = (*v + s.signum()).clamp(lo, hi).round();
            ch.changed = true;
            ch.discrete = true;
        }
    }
    let painter = ui.painter();
    painter.rect_filled(r, CornerRadius::same(3), INSET);
    painter.text(r.center(), Align2::CENTER_CENTER, format!("{:.0}", v.round()), FontId::proportional(p.len(9.0)), if enabled { TEXT } else { DIM });
    ch
}

/// The envelope's shape: attack up, sustain, release down (on a 15 s scale).
fn envelope_graph(painter: &egui::Painter, r: Rect, s: &Slot) {
    painter.rect_filled(r, CornerRadius::same(3), INSET);
    let total = 1.0 + 0.5 + 0.5;
    let a = (s.attack_ms / 500.0).sqrt() * 0.5 / total;
    let su = (s.sustain_s / 10.0) * 0.5 / total;
    let re = (s.release_s / 10.0).sqrt() * 1.0 / total;
    let w = r.width() - 4.0;
    let x0 = r.left() + 2.0;
    let top = r.top() + 3.0;
    let bottom = r.bottom() - 2.0;
    // The release falls 60 dB: a straight line on this (dB) picture
    let line = vec![pos2(x0, bottom), pos2(x0 + a * w, top), pos2(x0 + (a + su) * w, top), pos2(x0 + (a + su + re) * w, bottom)];
    painter.add(Shape::line(line, Stroke::new(1.4, ORANGE)));
}

/// The velocity curve (in to out) and the range it plays.
fn velocity_graph(painter: &egui::Painter, r: Rect, s: &Slot) {
    painter.rect_filled(r, CornerRadius::same(3), INSET);
    let x0 = r.left() + 2.0;
    let w = r.width() - 4.0;
    let top = r.top() + 2.0;
    let h = r.height() - 4.0;
    let lo = s.range_lo / 127.0;
    let hi = s.range_hi / 127.0;
    // The velocities this slot plays (on the output axis)
    painter.rect_filled(Rect::from_min_max(pos2(x0, top + h * (1.0 - hi)), pos2(x0 + w, top + h * (1.0 - lo))), 0.0, alpha(TEAL, 0.10));
    let pts: Vec<egui::Pos2> = (0..=24)
        .map(|k| {
            let v = k as f32 / 24.0;
            let o = breakers_dsp::trigger::velocity_curve(v, s.velocity);
            pos2(x0 + v * w, top + h * (1.0 - o))
        })
        .collect();
    painter.add(Shape::line(pts, Stroke::new(1.4, ORANGE)));
}
