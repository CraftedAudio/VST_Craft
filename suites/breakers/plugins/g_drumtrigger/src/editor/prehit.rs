//! The PRE-HIT view of the slot panel: two layers, each a sound that ends on every hit.
//!
//! Each layer shows its rendered sound against the hit (the orange line), with Reverse, the
//! length (the sample's own, or stretched to a length without changing the pitch), pitch
//! (without changing the length), fades, an offset against the hit, and its mix. The header
//! holds the pre-hit's switch, what close hits do, and the latency it adds.

use super::browser::Dragged;
use super::slots::{Action, TOP};
use super::widgets::*;
use crate::model::{Channel, CloseHits, Source, PRE_LAYERS, PRE_MAX_MS, PRE_MIN_MS, PRE_OFFSET_MS};
use crate::prehit::Builtin;
use crate::session::{lock, Member, SlotStatus};
use breakers_dsp::trigger::synth::Drum;
use breakers_kit::Panel;
use egui::{pos2, Align2, Color32, CornerRadius, FontId, Rect, Sense, Shape, Stroke, StrokeKind, Ui};
use std::sync::atomic::Ordering;

const LAYER_W: f32 = 512.0;

/// Which layer a point in the panel (design units) is over.
pub fn layer_at(x: f32, y: f32) -> Option<usize> {
    ((TOP + 24.0..=692.0).contains(&y) && x >= 8.0).then(|| (((x - 8.0) / LAYER_W) as usize).min(PRE_LAYERS - 1))
}

/// Whether any pre-hit layer would play (for the tab's light).
pub fn active(c: &Channel) -> bool {
    (0..PRE_LAYERS).any(|k| c.pre_audible(k))
}

/// The header's pre-hit controls (right of the view tabs) and the latency it adds.
pub fn header(ui: &mut Ui, p: &Panel, c: &mut Channel, member: &Member) -> Change {
    let mut ch = Change::default();
    let painter = ui.painter().clone();
    let y = TOP + 4.0;
    let on = c.prehit.on;
    if button(ui, p.rect(246.0, y, 70.0, 16.0), if on { "PRE-HIT ON" } else { "PRE-HIT OFF" }, on, ORANGE, p.len(8.0), "Turn the pre-hit on or off (off: no pre-hit and none of its latency)").clicked() {
        c.prehit.on = !on;
        ch.changed = true;
        ch.discrete = true;
    }
    p.text(&painter, 326.0, y + 8.0, Align2::LEFT_CENTER, "CLOSE HITS", p.font(8.0), LABEL);
    let modes: [(CloseHits, &str, &str); 3] = [
        (CloseHits::Fit, "FIT", "When the hit before is closer than the pre-hit: start it at that hit, fading in, so it never plays over it"),
        (CloseHits::Full, "FULL", "When the hit before is closer than the pre-hit: play it whole, over that hit"),
        (CloseHits::Skip, "SKIP", "When the hit before is closer than the pre-hit: leave it out"),
    ];
    for (i, (mode, label, tip_text)) in modes.into_iter().enumerate() {
        if button(ui, p.rect(380.0 + i as f32 * 36.0, y, 34.0, 16.0), label, c.prehit.close == mode, TEAL, p.len(8.0), tip_text).clicked() && c.prehit.close != mode {
            c.prehit.close = mode;
            ch.changed = true;
            ch.discrete = true;
        }
    }
    // The latency it adds
    let sr = member.sample_rate.load(Ordering::Relaxed).max(1.0);
    let pre = member.pre_latency.load(Ordering::Relaxed);
    let text = if pre > 0 { format!("PRE-HIT LATENCY  +{:.1} ms", pre as f32 * 1000.0 / sr) } else { "PRE-HIT LATENCY  none".to_owned() };
    let r = p.rect(842.0, y, 190.0, 16.0);
    painter.rect_filled(r, CornerRadius::same(3), INSET);
    painter.text(r.center(), Align2::CENTER_CENTER, text, p.font(8.0), if pre > 0 { ORANGE } else { DIM });
    ui.interact(r, ui.scope_id().with("pre_latency"), Sense::hover())
        .on_hover_text("The pre-hit plays before each hit, so the plugin looks ahead by the longest heard layer's length (less its offset). The host makes up for it on playback; live input is heard that much later.");
    ch
}

/// Draws the two layers. Changes go into `c`; loading and selecting come back as actions.
#[allow(clippy::too_many_arguments)]
pub fn layers(ui: &mut Ui, p: &Panel, c: &mut Channel, member: &Member, selected: usize, blink: bool, file_hover: Option<egui::Pos2>, actions: &mut Vec<Action>) -> Change {
    let mut ch = Change::default();
    let status = lock(&member.pre_status).clone();
    let loaded = lock(&member.pre_loaded).clone();
    let any_solo = c.any_solo();
    let merge = |ch: &mut Change, k: Change| {
        ch.started |= k.started;
        ch.changed |= k.changed;
        ch.discrete |= k.discrete;
    };
    for k in 0..PRE_LAYERS {
        let x = 8.0 + k as f32 * LAYER_W;
        let w = LAYER_W - 4.0;
        let y0 = TOP + 24.0;
        let painter = ui.painter().clone();
        let panel = p.rect(x, y0, w, 692.0 - y0);
        let round = CornerRadius::same(p.len(4.0) as u8);
        painter.rect_filled(panel, round, PANEL);
        painter.rect_stroke(panel, round, Stroke::new(1.0, if k == selected { alpha(ORANGE, 0.6) } else { Color32::from_black_alpha(160) }), StrokeKind::Inside);

        // Drops: from the browser, and files from the system
        let drop = ui.interact(panel, ui.scope_id().with(("pre_drop", k)), Sense::hover());
        if drop.dnd_hover_payload::<Dragged>().is_some() {
            painter.rect_stroke(panel, round, Stroke::new(2.0, ORANGE), StrokeKind::Inside);
        }
        if let Some(payload) = drop.dnd_release_payload::<Dragged>() {
            actions.push(Action::LoadPre(k, payload.0.clone()));
        }
        if file_hover.is_some_and(|q| panel.contains(q)) {
            painter.rect_filled(panel, round, alpha(ORANGE, 0.10));
            painter.rect_stroke(panel, round, Stroke::new(2.0, ORANGE), StrokeKind::Inside);
        }

        // Header: number and selection light, the sound's name and status, load and clear
        let sel = p.rect(x + 4.0, y0 + 4.0, 22.0, 16.0);
        let sel_resp = tip(ui.interact(sel, ui.scope_id().with(("pre_sel", k)), Sense::click()), "Select this layer: double-clicking in the browser loads into it");
        led(&painter, p.pos(x + 10.0, y0 + 12.0), p.len(3.2), ORANGE, if k == selected { if blink { 1.0 } else { 0.35 } } else { 0.0 });
        painter.text(p.pos(x + 20.0, y0 + 12.0), Align2::CENTER_CENTER, format!("{}", k + 1), p.font(10.0), TEXT);
        if sel_resp.clicked() {
            actions.push(Action::SelectPre(k));
        }
        let l = c.prehit.layers[k].clone();
        let name_rect = p.rect(x + 28.0, y0 + 4.0, w - 140.0, 16.0);
        let name_resp = tip(ui.interact(name_rect, ui.scope_id().with(("pre_name", k)), Sense::click()), &l.source.paths().join("\n"));
        if name_resp.clicked() {
            actions.push(Action::SelectPre(k));
        }
        let (text, color, italic) = match (&status[k], l.source.is_empty()) {
            (_, true) => ("(empty)".to_owned(), DIM, false),
            (SlotStatus::Loading, _) => (format!("{}...", l.source.name()), LABEL, true),
            (SlotStatus::Missing(n), _) => (format!("Missing: {n}"), RED, true),
            (SlotStatus::Error(e), _) => (format!("Error: {e}"), RED, true),
            _ => (l.source.name(), TEXT, false),
        };
        let galley = painter.layout_no_wrap(text, FontId::proportional(p.len(9.5)), color);
        let clip = painter.with_clip_rect(name_rect);
        let pos = pos2(name_rect.left(), name_rect.center().y - galley.size().y / 2.0);
        clip.galley(pos, galley, color);
        if italic {
            clip.line_segment([pos2(name_rect.left(), name_rect.bottom() - 1.0), pos2(name_rect.right(), name_rect.bottom() - 1.0)], Stroke::new(1.0, alpha(color, 0.4)));
        }
        let load_resp = button(ui, p.rect(x + w - 106.0, y0 + 4.0, 78.0, 16.0), "LOAD", false, ORANGE, p.len(8.5), "Load a WAV file, a built-in pre-hit or a built-in drum (Reverse turns a hit into a build-up)");
        egui::Popup::menu(&load_resp).show(|ui| {
            ui.set_min_width(p.len(170.0));
            if ui.button("WAV file...").clicked() {
                actions.push(Action::PickPreFile(k));
            }
            ui.separator();
            ui.menu_button("Built-in pre-hits", |ui| {
                for b in Builtin::ALL {
                    if ui.button(b.name()).clicked() {
                        actions.push(Action::LoadPre(k, Source::Builtin { id: b.id().into() }));
                    }
                }
            });
            ui.menu_button("Built-in drums", |ui| {
                for d in Drum::ALL {
                    if ui.button(d.name()).clicked() {
                        actions.push(Action::LoadPre(k, Source::Builtin { id: d.id().into() }));
                    }
                }
            });
        });
        if button(ui, p.rect(x + w - 24.0, y0 + 4.0, 20.0, 16.0), "X", false, RED, p.len(8.5), "Clear this layer").clicked() && !l.source.is_empty() {
            c.prehit.layers[k].source = Source::Empty;
            ch.changed = true;
            ch.discrete = true;
        }

        // The sound against the hit
        let sample = loaded[k].clone();
        let wave = p.rect(x + 6.0, y0 + 24.0, w - 12.0, 62.0);
        waveform(&painter, p, wave, sample.as_deref(), l.offset_ms, c.prehit.on && !c.listen_only);
        if l.source.is_empty() {
            painter.text(wave.center(), Align2::CENTER_CENTER, "Drop a WAV here, or LOAD a built-in pre-hit", p.font(9.0), DIM);
        }

        // Switches
        let enabled = !l.source.is_empty();
        let by = y0 + 92.0;
        if button(ui, p.rect(x + 6.0, by, 70.0, 18.0), "REVERSE", l.reverse, ORANGE, p.len(8.5), "Play the sample backwards: a hit becomes a build-up that ends on the hit").clicked() {
            c.prehit.layers[k].reverse = !l.reverse;
            ch.changed = true;
            ch.discrete = true;
        }
        p.text(&painter, x + 88.0, by + 9.0, Align2::LEFT_CENTER, "LENGTH", p.font(8.0), LABEL);
        if button(ui, p.rect(x + 126.0, by, 52.0, 18.0), "AS IS", !l.stretch, TEAL, p.len(8.0), "Use the sample's own length").clicked() && l.stretch {
            c.prehit.layers[k].stretch = false;
            ch.changed = true;
            ch.discrete = true;
        }
        if button(ui, p.rect(x + 180.0, by, 60.0, 18.0), "STRETCH", l.stretch, TEAL, p.len(8.0), "Stretch or squeeze the sample to the LENGTH knob, keeping its pitch").clicked() && !l.stretch {
            let own = sample.as_ref().map(|s| s.natural_ms).unwrap_or(l.length_ms);
            let layer = &mut c.prehit.layers[k];
            layer.stretch = true;
            // Start from the sample's own length
            layer.length_ms = own.clamp(PRE_MIN_MS, PRE_MAX_MS);
            ch.changed = true;
            ch.discrete = true;
        }
        let bw = 34.0;
        let bx = x + w - 6.0 - 3.0 * bw - 8.0;
        if button(ui, p.rect(bx, by, bw, 18.0), "S", l.solo, YELLOW, p.len(9.5), "Solo this layer (with the slots: soloing anything mutes what isn't soloed)").clicked() {
            c.prehit.layers[k].solo = !l.solo;
            ch.changed = true;
            ch.discrete = true;
        }
        if button(ui, p.rect(bx + bw + 4.0, by, bw, 18.0), "M", l.mute, RED, p.len(9.5), "Mute this layer (its latency goes too)").clicked() {
            c.prehit.layers[k].mute = !l.mute;
            ch.changed = true;
            ch.discrete = true;
        }
        if button(ui, p.rect(bx + 2.0 * (bw + 4.0), by, bw, 18.0), "PHASE", l.phase, TEAL, p.len(7.5), "Invert this layer's polarity").clicked() {
            c.prehit.layers[k].phase = !l.phase;
            ch.changed = true;
            ch.discrete = true;
        }

        // Knobs
        let ky = y0 + 146.0;
        let step = (w - 12.0) / 8.0;
        let kx = |i: usize| x + 6.0 + step * (i as f32 + 0.5);
        let ms = |v: f32| if v < 100.0 { format!("{v:.1} ms") } else { format!("{v:.0} ms") };
        let mut v = if l.stretch { l.length_ms } else { sample.as_ref().map(|s| s.ms()).unwrap_or(l.length_ms) };
        let kk = knob(ui, p, kx(0), ky, 12.0, "LENGTH", &mut v, Spec::log(PRE_MIN_MS, PRE_MAX_MS, 250.0), &ms, enabled && l.stretch, "The pre-hit's length (STRETCH on): longer or shorter without changing its pitch. The latency follows it.");
        if kk.changed {
            c.prehit.layers[k].length_ms = v;
        }
        merge(&mut ch, kk);
        let mut v = l.pitch;
        let kk = knob(ui, p, kx(1), ky, 12.0, "PITCH", &mut v, Spec::lin(-24.0, 24.0, 0.0), &|v| format!("{v:+.1} st"), enabled, "Pitch in semitones, without changing the length");
        if kk.changed {
            c.prehit.layers[k].pitch = v;
        }
        merge(&mut ch, kk);
        let mut v = l.fade_in;
        let kk = knob(ui, p, kx(2), ky, 12.0, "FADE IN", &mut v, Spec::lin(0.0, 100.0, 0.0), &|v| format!("{v:.0} %"), enabled, "Fade in over this share of the length");
        if kk.changed {
            c.prehit.layers[k].fade_in = v;
        }
        merge(&mut ch, kk);
        let mut v = l.fade_out;
        let kk = knob(ui, p, kx(3), ky, 12.0, "FADE OUT", &mut v, Spec::lin(0.0, 100.0, 0.0), &|v| format!("{v:.0} %"), enabled, "Fade out over this share of the length (softens the end into the hit)");
        if kk.changed {
            c.prehit.layers[k].fade_out = v;
        }
        merge(&mut ch, kk);
        let mut v = l.offset_ms;
        let kk = knob(ui, p, kx(4), ky, 12.0, "OFFSET", &mut v, Spec::lin(-PRE_OFFSET_MS, PRE_OFFSET_MS, 0.0), &|v| format!("{v:+.1} ms"), enabled, "Where it ends against the hit: negative ends before it (adds that much latency), positive runs on into it");
        if kk.changed {
            c.prehit.layers[k].offset_ms = v;
        }
        merge(&mut ch, kk);
        let mut v = l.volume_db;
        let kk = knob(ui, p, kx(5), ky, 12.0, "VOL", &mut v, Spec::lin(-60.0, 12.0, 0.0), &|v| format!("{v:+.1} dB"), enabled, "Layer volume (dB)");
        if kk.changed {
            c.prehit.layers[k].volume_db = v;
        }
        merge(&mut ch, kk);
        let mut v = l.pan;
        let pan_text = |v: f32| if v.abs() < 0.5 { "C".to_owned() } else if v < 0.0 { format!("L{:.0}", -v) } else { format!("R{v:.0}") };
        let kk = knob(ui, p, kx(6), ky, 12.0, "PAN", &mut v, Spec::lin(-100.0, 100.0, 0.0), &pan_text, enabled, "Layer pan");
        if kk.changed {
            c.prehit.layers[k].pan = v;
        }
        merge(&mut ch, kk);
        let mut v = l.dynamics;
        let kk = knob(ui, p, kx(7), ky, 12.0, "DYN", &mut v, Spec::lin(0.0, 200.0, 100.0), &|v| format!("{v:.0}"), enabled, "Dynamics: how much the hit's velocity sets the level (0: always full, 100: like the slots)");
        if kk.changed {
            c.prehit.layers[k].dynamics = v;
        }
        merge(&mut ch, kk);

        // A status line
        let heard = c.pre_audible(k);
        let line = if !enabled {
            String::new()
        } else if !c.prehit.on {
            "PRE-HIT OFF".to_owned()
        } else if c.listen_only {
            "LISTEN ONLY: no pre-hit".to_owned()
        } else if l.mute {
            "MUTED".to_owned()
        } else if any_solo && !l.solo {
            "NOT SOLOED".to_owned()
        } else {
            match &sample {
                Some(s) if l.stretch => format!("{:.0} ms (its own {:.0} ms), ends on the hit{}", s.ms(), s.natural_ms, offset_note(l.offset_ms)),
                Some(s) => format!("{:.0} ms, ends on the hit{}", s.ms(), offset_note(l.offset_ms)),
                None => String::new(),
            }
        };
        painter.text(p.pos(x + w / 2.0, y0 + 198.0), Align2::CENTER_CENTER, line, p.font(8.5), if heard { DIM } else { ORANGE });
    }
    ch
}

fn offset_note(offset_ms: f32) -> String {
    if offset_ms.abs() < 0.05 {
        String::new()
    } else if offset_ms < 0.0 {
        format!(" ({:.1} ms early)", -offset_ms)
    } else {
        format!(" ({offset_ms:.1} ms late)")
    }
}

/// The rendered sound placed against the hit (the orange line at time 0).
fn waveform(painter: &egui::Painter, p: &Panel, r: Rect, s: Option<&crate::prehit::PreSample>, offset_ms: f32, on: bool) {
    painter.rect_filled(r, CornerRadius::same(3), INSET);
    let len_ms = s.map_or(0.0, |s| s.ms());
    // From the pre-hit's start (or 100 ms) to a little after the hit
    let before = (len_ms - offset_ms).max(100.0) * 1.06;
    let after = offset_ms.max(0.0) + before * 0.12;
    let span = before + after;
    let x_of = |t: f32| r.left() + (t + before) / span * r.width();
    let mid = r.center().y;
    let half = r.height() / 2.0 - 3.0;
    // Time ticks every 100 ms before the hit (every 500 ms on long ones)
    let tick = if before > 1000.0 { 500.0 } else { 100.0 };
    let mut t = -tick;
    while t > -before {
        let x = x_of(t);
        painter.line_segment([pos2(x, r.top() + 2.0), pos2(x, r.bottom() - 2.0)], Stroke::new(1.0, alpha(LABEL, 0.08)));
        painter.text(pos2(x + p.len(2.0), r.bottom() - p.len(2.0)), Align2::LEFT_BOTTOM, format!("{:.0}", t), FontId::proportional(p.len(7.0)), alpha(LABEL, 0.4));
        t -= tick;
    }
    painter.line_segment([pos2(r.left(), mid), pos2(r.right(), mid)], Stroke::new(1.0, alpha(LABEL, 0.12)));
    if let Some(s) = s.filter(|s| !s.peaks.is_empty()) {
        let start = x_of(offset_ms - len_ms);
        let end = x_of(offset_ms);
        let col = if on { ORANGE } else { DIM };
        let n = s.peaks.len();
        let mut shape = Vec::with_capacity(n * 2);
        for (i, (lo, hi)) in s.peaks.iter().enumerate() {
            let x = start + (end - start) * i as f32 / (n - 1).max(1) as f32;
            shape.push((x, mid - hi.clamp(-1.0, 1.0) * half, mid - lo.clamp(-1.0, 1.0) * half));
        }
        for w in shape.windows(2) {
            let (x0, t0, b0) = w[0];
            let (x1, t1, b1) = w[1];
            painter.add(Shape::convex_polygon(vec![pos2(x0, t0), pos2(x1, t1), pos2(x1, b1), pos2(x0, b0)], alpha(col, 0.55), Stroke::NONE));
        }
    }
    // The hit
    let hx = x_of(0.0);
    painter.line_segment([pos2(hx, r.top()), pos2(hx, r.bottom())], Stroke::new(p.len(1.5), YELLOW));
    painter.text(pos2(hx + p.len(3.0), r.top() + p.len(2.0)), Align2::LEFT_TOP, "HIT", FontId::proportional(p.len(7.5)), YELLOW);
}
