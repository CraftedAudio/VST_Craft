//! The module panel around the wave editor: bands, mix, lanes, LFO timing, the envelope
//! follower, wave presets and the wave palette.

use super::widgets::{self as w, chip, dropdown, icon_button, menu_item, toggle, value_box, Icon, Map};
use super::{kind_color, Frame, Overlay, SculptEditor, BAND_COLORS};
use crate::params::BAND_NAMES;
use audiocrew_dsp::sculpt::fx::{self, crush, drive, filter, flow, noise};
use audiocrew_dsp::sculpt::patch::{Feel, Kind, LfoMode, Module, PaletteSlot, Patch, Trigger, LENGTHS, THRESHOLD_OFF};
use audiocrew_dsp::sculpt::presets::wave_presets;
use audiocrew_dsp::sculpt::wave::Wave;
use audiocrew_kit::theme::{mix, with_alpha, Palette};
use audiocrew_kit::widgets::{self as kit, Knob};
use craft_dsp::units;
use egui::{pos2, vec2, Align2, Color32, CornerRadius, FontId, Pos2, Rect, Sense, Shape, Stroke, StrokeKind, Ui};
use nice_plug::context::gui::GuiContext;
use nice_plug::prelude::*;
use std::sync::atomic::Ordering;

pub fn module_panel(ed: &mut SculptEditor, ui: &mut Ui, f: Frame, gui: &GuiContext, p: &mut Patch, k: Kind) {
    bands_section(ed, ui, f, p, k, f.r(12.0, 114.0, 352.0, 292.0));
    super::settings::module_settings(ed, ui, f, gui, p, k, f.r(360.0, 114.0, 930.0, 292.0));
    mix_section(ed, ui, f, gui, p, k, f.r(938.0, 114.0, 1168.0, 292.0));
    lane_tiles(ed, ui, f, gui, p, k, f.r(12.0, 300.0, 352.0, 352.0));
    lfo_row(ed, ui, f, p, k, f.r(360.0, 300.0, 1168.0, 352.0));
    super::wave_editor::show(ed, ui, f, gui, p, k);
    envelope_panel(ed, ui, f, p, k, f.r(892.0, 358.0, 1168.0, 614.0));
    wave_presets_panel(ed, ui, f, p, k, f.r(12.0, 620.0, 640.0, 712.0));
    palette_panel(ed, ui, f, p, k, f.r(648.0, 620.0, 1168.0, 712.0));
}

// ----- Value text of lanes -----

fn fmt_db(g: f32) -> String {
    if g <= 1e-5 {
        "-inf dB".into()
    } else {
        format!("{:+.1} dB", 20.0 * g.log10())
    }
}

/// A lane value (0..1) in the lane's own units.
pub fn lane_text(ed: &SculptEditor, k: Kind, lane: usize, v: f32, period_s: f32) -> String {
    let bpm = ed.shared.display.bpm.load(Ordering::Relaxed).max(1.0);
    match (k, lane) {
        (Kind::Time, _) => {
            let range_s = match ed.params.time_set.range.value().to_index() {
                0 => period_s,
                1 => 4.0 * 60.0 / bpm,
                2 => 8.0 * 60.0 / bpm,
                3 => 16.0 * 60.0 / bpm,
                4 => 32.0 * 60.0 / bpm,
                5 => 0.0025,
                6 => 0.010,
                _ => 0.020,
            };
            let off = (1.0 - v) * range_s;
            if range_s < 0.05 {
                format!("{:.2} ms", off * 1000.0)
            } else {
                format!("{:.2} beats", off * bpm / 60.0)
            }
        }
        (Kind::Pitch, _) | (Kind::Noise, 1) => format!("{:+.2} st", fx::semitones(v)),
        (Kind::Drive, _) => format!("{:.1} dB", v * drive::DRIVE_DB),
        (Kind::Noise, _) => fmt_db(noise::level(v)),
        (Kind::Reverb, _) => fmt_db(v),
        (Kind::Filter, 0) => units::format_freq(filter::cutoff(v) as f64),
        (Kind::Filter, _) => format!("{:.0} %", v * 100.0),
        (Kind::Flow, 0) => units::format_freq(flow::center(v) as f64),
        (Kind::Crush, 0) => {
            if v >= 0.999 {
                "Max".into()
            } else {
                format!("{:.1} bits", crush::bits(v))
            }
        }
        (Kind::Crush, _) => {
            if v >= 0.999 {
                "44.1 kHz".into()
            } else {
                units::format_freq(crush::rate(v) as f64)
            }
        }
        (Kind::Pan, _) => {
            let pan = (2.0 * v - 1.0) * 100.0;
            if pan.abs() < 0.5 {
                "C".into()
            } else if pan < 0.0 {
                format!("L {:.0}", -pan)
            } else {
                format!("R {:.0}", pan)
            }
        }
        (Kind::Width, _) => format!("{:.0} %", v * 200.0),
        _ => format!("{:.0} %", v * 100.0),
    }
}

// ----- Bands -----

const F_LO: f32 = 20.0;
const F_HI: f32 = 20000.0;

fn x_of(r: Rect, hz: f32) -> f32 {
    r.left() + r.width() * ((hz.clamp(F_LO, F_HI) / F_LO).ln() / (F_HI / F_LO).ln())
}

fn hz_of(r: Rect, x: f32) -> f32 {
    F_LO * (F_HI / F_LO).powf(((x - r.left()) / r.width()).clamp(0.0, 1.0))
}

pub(super) fn bands_section(ed: &mut SculptEditor, ui: &mut Ui, f: Frame, p: &mut Patch, k: Kind, rect: Rect) {
    let s = f.s;
    let pal = ed.pal;
    let inner = kit::group(ui, rect, "BANDS", kind_color(k), &pal, s);
    let spec = Rect::from_min_max(pos2(inner.left() + 8.0 * s, inner.top() + 2.0 * s), pos2(inner.right() - 8.0 * s, inner.bottom() - 36.0 * s));
    let painter = ui.painter().clone();
    painter.rect_filled(spec, CornerRadius::same((4.0 * s) as u8), pal.display);
    // Spectrum of the input
    let sr = ed.shared.display.sample_rate.load(Ordering::Relaxed);
    let mut pts = Vec::new();
    let steps = 96;
    for i in 0..=steps {
        let x = spec.left() + spec.width() * i as f32 / steps as f32;
        let f0 = hz_of(spec, x - spec.width() / steps as f32 * 0.5);
        let f1 = hz_of(spec, x + spec.width() / steps as f32 * 0.5);
        let db = ed.analyzer.level_at(f0 as f64, f1 as f64, sr);
        let t = ((db + 84.0) / 84.0).clamp(0.0, 1.0);
        pts.push(pos2(x, spec.bottom() - t * spec.height()));
    }
    let mut fill = pts.clone();
    fill.push(spec.right_bottom());
    fill.push(spec.left_bottom());
    let m = p.module(k).clone();
    // Band regions
    let edges = [F_LO, if m.split_lo > 0.0 { m.split_lo } else { F_LO }, if m.split_hi > 0.0 { m.split_hi } else { F_HI }, F_HI];
    let regions = [(edges[0], edges[1]), (edges[1], edges[2]), (edges[2], edges[3])];
    for b in 0..3 {
        if !m.has_band(b) {
            continue;
        }
        let (a, z) = regions[b];
        let rr = Rect::from_min_max(pos2(x_of(spec, a), spec.top()), pos2(x_of(spec, z), spec.bottom()));
        let sel = m.band as usize == b;
        painter.rect_filled(rr, CornerRadius::ZERO, with_alpha(BAND_COLORS[b], if sel { 0.16 } else { 0.05 }));
        // The band's modulation level (lane 1)
        let v = ed.shared.display.value[b][0].load(Ordering::Relaxed);
        if p.selected == Some(k) && v.is_finite() {
            let h = 4.0 * s;
            let bar = Rect::from_min_max(pos2(rr.left() + 2.0, spec.bottom() - h), pos2(rr.left() + 2.0 + (rr.width() - 4.0).max(0.0) * v.clamp(0.0, 1.0), spec.bottom()));
            painter.rect_filled(bar, CornerRadius::ZERO, with_alpha(BAND_COLORS[b], 0.8));
        }
        let resp = ui.interact(rr, ui.scope_id().with(("band_region", b)), Sense::click());
        if resp.clicked() {
            p.module_mut(k).band = b as u8;
        }
    }
    painter.add(Shape::convex_polygon(Vec::new(), Color32::TRANSPARENT, Stroke::NONE));
    painter.add(Shape::line(pts, Stroke::new(1.2 * s, with_alpha(pal.muted, 0.7))));
    let _ = fill;
    // Frequency grid labels
    for (hz, label) in [(100.0, "100"), (1000.0, "1k"), (10000.0, "10k")] {
        let x = x_of(spec, hz);
        painter.line_segment([pos2(x, spec.top()), pos2(x, spec.bottom())], Stroke::new(1.0, with_alpha(pal.grid, 0.9)));
        painter.text(pos2(x + 2.0 * s, spec.top() + 6.0 * s), Align2::LEFT_CENTER, label, FontId::proportional(9.0 * s), pal.faint);
    }
    // Split handles
    for side in 0..2 {
        let split = if side == 0 { m.split_lo } else { m.split_hi };
        let on = split > 0.0;
        let x = if on { x_of(spec, split) } else if side == 0 { spec.left() + 3.0 * s } else { spec.right() - 3.0 * s };
        let hr = Rect::from_center_size(pos2(x, spec.center().y), vec2(12.0 * s, spec.height()));
        let resp = ui.interact(hr, ui.scope_id().with(("split", side)), Sense::drag());
        let col = if on { pal.text } else { pal.faint };
        painter.line_segment([pos2(x, spec.top()), pos2(x, spec.bottom())], Stroke::new(if resp.hovered() || resp.dragged() { 2.0 } else { 1.2 } * s, col));
        painter.circle_filled(pos2(x, spec.top() + 8.0 * s), 4.5 * s, if on { BAND_COLORS[side * 2] } else { pal.faint });
        if resp.dragged() {
            if let Some(pos) = ui.input(|i| i.pointer.interact_pos()) {
                let hz = hz_of(spec, pos.x);
                let mm = p.module_mut(k);
                if side == 0 {
                    mm.split_lo = if hz < 24.0 { 0.0 } else { hz.min(if mm.split_hi > 0.0 { mm.split_hi * 0.8 } else { 15000.0 }) };
                } else {
                    mm.split_hi = if hz > 18500.0 { 0.0 } else { hz.max(if mm.split_lo > 0.0 { mm.split_lo * 1.25 } else { 30.0 }) };
                }
                if !mm.has_band(mm.band as usize) {
                    mm.band = 1;
                }
            }
        }
        let txt = if on { format!("{} split at {}", if side == 0 { "Low" } else { "High" }, units::format_freq(split as f64)) } else { format!("Drag to add a {} band", if side == 0 { "low" } else { "high" }) };
        ed.hint(&resp, &txt);
        // Slope, shown while the mouse is over the spectrum
        if on && ui.rect_contains_pointer(spec) {
            let slope = if side == 0 { m.slope_lo } else { m.slope_hi };
            let cr = Rect::from_center_size(pos2(x, spec.bottom() - 14.0 * s), vec2(40.0 * s, 15.0 * s));
            let r = chip(ui, cr, ("slope", side), &format!("{} dB", [6, 12, 24][slope as usize]), true, BAND_COLORS[side * 2], &pal, s * 0.9);
            if r.clicked() {
                let mm = p.module_mut(k);
                let v = if side == 0 { &mut mm.slope_lo } else { &mut mm.slope_hi };
                *v = (*v + 1) % 3;
            }
            ed.hint(&r, "Crossover slope: 6, 12 or 24 dB per octave (click to change)");
        }
    }
    ed.hint_rect(ui, spec, "Bands: drag the handles from the edges to add low and high bands; click a band to edit it");
    // Band buttons and solo
    let row = Rect::from_min_max(pos2(inner.left() + 8.0 * s, inner.bottom() - 30.0 * s), pos2(inner.right() - 8.0 * s, inner.bottom() - 6.0 * s));
    let bw = row.width() / 3.0;
    for b in 0..3 {
        let r = Rect::from_min_size(pos2(row.left() + b as f32 * bw, row.top()), vec2(bw - 4.0 * s, row.height()));
        let has = m.has_band(b);
        if !has {
            ui.painter().text(r.center(), Align2::CENTER_CENTER, format!("({})", BAND_NAMES[b]), FontId::proportional(10.0 * s), pal.faint);
            continue;
        }
        let name_r = Rect::from_min_max(r.min, pos2(r.right() - 24.0 * s, r.bottom()));
        let resp = chip(ui, name_r, ("band_btn", b), BAND_NAMES[b], m.band as usize == b, BAND_COLORS[b], &pal, s);
        if resp.clicked() {
            p.module_mut(k).band = b as u8;
        }
        ed.hint(&resp, "Edit this band");
        if m.split_lo > 0.0 || m.split_hi > 0.0 {
            let solo_r = Rect::from_min_max(pos2(r.right() - 21.0 * s, r.top()), r.max);
            let solo = m.solo == Some(b as u8);
            let resp = icon_button(ui, solo_r, ("solo", b), Icon::Solo, solo, BAND_COLORS[b], &pal, s);
            if resp.clicked() {
                p.module_mut(k).solo = if solo { None } else { Some(b as u8) };
            }
            ed.hint(&resp, "Solo this band (the module's other bands are muted)");
        }
    }
}

// ----- Mix -----

pub(super) fn mix_section(ed: &mut SculptEditor, ui: &mut Ui, f: Frame, gui: &GuiContext, p: &mut Patch, k: Kind, rect: Rect) {
    let s = f.s;
    let pal = ed.pal;
    let inner = kit::group(ui, rect, "MIX", kind_color(k), &pal, s);
    let setter = gui.param_setter();
    let params = ed.params.clone();
    let mp = params.module(k);
    let m = p.module(k).clone();
    let present: Vec<usize> = (0..3).filter(|&b| m.has_band(b)).collect();
    let n = present.len().max(1) as f32;
    let kw = (inner.width() - 16.0 * s) / n;
    for (i, &b) in present.iter().enumerate() {
        let r = Rect::from_min_size(pos2(inner.left() + 8.0 * s + i as f32 * kw, inner.top() + 4.0 * s), vec2(kw, inner.height() - 40.0 * s));
        let label = if present.len() == 1 { "Mix" } else { BAND_NAMES[b] };
        let resp = Knob::new(&mp.bands[b].mix, &setter, label, &pal).color(BAND_COLORS[b]).scale(s).show_at(ui, r);
        ed.hint(&resp, match k {
            Kind::Volume | Kind::Pan | Kind::Width => "Mix: how much of the effect, like flattening the wave (0 % = untouched)",
            Kind::Comp => "Mix: parallel compression (blend of the dry and compressed signal)",
            _ => "Mix: dry/wet balance of this band (scaled by Master Mix)",
        });
    }
    let on = mp.on.value();
    let pr = Rect::from_min_max(pos2(inner.left() + 8.0 * s, inner.bottom() - 30.0 * s), pos2(inner.right() - 8.0 * s, inner.bottom() - 6.0 * s));
    let r = kit::button_colored(ui, pr, "module_on", if on { "Module On" } else { "Module Off" }, on, true, kind_color(k), &pal, s);
    if r.clicked() {
        kit::set(&setter, &mp.on, !on);
    }
    ed.hint(&r, "Turn the module on or off (smooth; can be automated)");
}

// ----- Lanes -----

fn lane_tiles(ed: &mut SculptEditor, ui: &mut Ui, f: Frame, gui: &GuiContext, p: &mut Patch, k: Kind, rect: Rect) {
    let s = f.s;
    let pal = ed.pal;
    let defs = k.lanes();
    if defs.is_empty() {
        return;
    }
    let setter = gui.param_setter();
    let m = p.module(k).clone();
    let b = m.band as usize;
    let tw = rect.width() / defs.len() as f32;
    let period = ed.period_s(&m, b);
    for (i, def) in defs.iter().enumerate() {
        let r = Rect::from_min_size(pos2(rect.left() + i as f32 * tw, rect.top()), vec2(tw - 6.0 * s, rect.height()));
        let sel = m.lane as usize == i;
        let color = kind_color(k);
        let bg = ui.interact(r, ui.scope_id().with(("lane_tile", i)), Sense::click());
        let painter = ui.painter();
        let cr = CornerRadius::same((6.0 * s) as u8);
        painter.rect_filled(r, cr, if sel { mix(pal.panel_hi, color, 0.16) } else { pal.panel });
        painter.rect_stroke(r, cr, Stroke::new(if sel { 1.5 } else { 1.0 }, if sel { color } else { pal.border }), StrokeKind::Inside);
        let lane = &m.bands[b].lanes[i];
        let shift = ed.params.module(k).bands[b].shift(i).value();
        let avg = lane.wave.average(shift);
        let modulated = {
            let (lo, hi) = lane.wave.min_max();
            hi - lo > 1e-3 || lane.env.on || lane.chance_active()
        };
        let kr = Rect::from_min_size(pos2(r.left() + 4.0 * s, r.top() + 2.0 * s), vec2(44.0 * s, r.height() - 4.0 * s));
        let text = lane_text(ed, k, i, avg, period);
        let resp = Knob::new(ed.params.module(k).bands[b].shift(i), &setter, "", &pal).color(color).bipolar().scale(s * 0.8).text(String::new()).show_at(ui, kr);
        ed.hint(&resp, "Moves the whole wave up or down (it clips at the top and bottom). The value shown is the wave's average");
        let painter = ui.painter();
        painter.text(pos2(r.left() + 52.0 * s, r.top() + 15.0 * s), Align2::LEFT_CENTER, def.name, FontId::proportional(12.0 * s), if sel { color } else { pal.text });
        painter.text(pos2(r.left() + 52.0 * s, r.top() + 34.0 * s), Align2::LEFT_CENTER, text, FontId::proportional(12.5 * s), pal.text);
        // Modulation symbol and the live value
        let sym = pos2(r.right() - 12.0 * s, r.top() + 12.0 * s);
        painter.circle_stroke(sym, 4.5 * s, Stroke::new(1.2 * s, if modulated { color } else { pal.faint }));
        if modulated {
            painter.circle_filled(sym, 2.5 * s, color);
        }
        let live = ed.shared.display.value[b][i].load(Ordering::Relaxed);
        let meter = Rect::from_min_max(pos2(r.right() - 8.0 * s, r.top() + 22.0 * s), pos2(r.right() - 5.0 * s, r.bottom() - 6.0 * s));
        painter.rect_filled(meter, CornerRadius::ZERO, pal.track);
        if live.is_finite() {
            let h = meter.height() * live.clamp(0.0, 1.0);
            painter.rect_filled(Rect::from_min_max(pos2(meter.left(), meter.bottom() - h), meter.max), CornerRadius::ZERO, color);
        }
        if bg.clicked() {
            p.module_mut(k).lane = i as u8;
        }
        ed.hint(&bg, "Click to edit this parameter's wave and envelope. The ring lights when it's modulated");
    }
}

// ----- LFO timing -----

fn lfo_row(ed: &mut SculptEditor, ui: &mut Ui, f: Frame, p: &mut Patch, k: Kind, rect: Rect) {
    let s = f.s;
    let pal = ed.pal;
    ui.painter().rect_filled(rect, CornerRadius::same((8.0 * s) as u8), pal.panel);
    let color = kind_color(k);
    let m = p.module(k).clone();
    let b = m.band as usize;
    let tb = m.timing_band(b);
    let t = m.bands[tb].timing;
    let y0 = rect.top() + 4.0 * s;
    let y1 = rect.top() + 26.0 * s;
    let x = rect.left() + 8.0 * s;
    let r = |x0: f32, x1: f32, top: f32| Rect::from_min_max(pos2(x0, top), pos2(x1, top + 21.0 * s));

    // Mode
    let modes = ["Beats", "Hertz", "Pitch"];
    let mi = t.mode as usize;
    let set_timing = |p: &mut Patch, f: &dyn Fn(&mut audiocrew_dsp::sculpt::patch::Timing)| {
        let mm = p.module_mut(k);
        if mm.link {
            for band in &mut mm.bands {
                f(&mut band.timing);
            }
        } else {
            f(&mut mm.bands[b].timing);
        }
    };
    if let Some(i) = kit::segmented(ui, r(x, x + 150.0 * s, y0), "lfo_mode", &modes, &["Synced to the host's tempo", "Free running, in Hertz", "Follows the MIDI note played"], mi, color, &pal, s) {
        let mode = [LfoMode::Beats, LfoMode::Hertz, LfoMode::Pitch][i];
        set_timing(p, &|t| {
            t.mode = mode;
            if mode == LfoMode::Pitch {
                t.trigger = Trigger::Midi;
            }
        });
    }
    let mut cx = x + 158.0 * s;
    match t.mode {
        LfoMode::Beats => {
            let rl = icon_button(ui, r(cx, cx + 20.0 * s, y0), "len_prev", Icon::Left, false, color, &pal, s);
            if rl.clicked() {
                set_timing(p, &|t| t.length = t.length.saturating_sub(1));
            }
            let mut chosen = None;
            let resp = dropdown(ui, r(cx + 22.0 * s, cx + 112.0 * s, y0), "len_menu", &t.length_name(), color, &pal, s, 180.0 * s, |ui| {
                let mut picked = false;
                ui.horizontal(|ui| {
                    for (fi, name) in ["Straight", "Triplet", "Dotted"].iter().enumerate() {
                        let feel = [Feel::Straight, Feel::Triplet, Feel::Dotted][fi];
                        if ui.selectable_label(t.feel == feel, *name).clicked() {
                            chosen = Some((t.length, feel));
                            picked = true;
                        }
                    }
                });
                ui.separator();
                for (i, l) in LENGTHS.iter().enumerate() {
                    if menu_item(ui, l.1, t.length as usize == i, color) {
                        chosen = Some((i as u8, t.feel));
                        picked = true;
                    }
                }
                picked
            });
            if let Some((len, feel)) = chosen {
                set_timing(p, &|t| {
                    t.length = len;
                    t.feel = feel;
                });
            }
            ed.hint(&resp, "Loop length of the LFO, in bars and beats (straight, triplet or dotted)");
            let rn = icon_button(ui, r(cx + 114.0 * s, cx + 134.0 * s, y0), "len_next", Icon::Right, false, color, &pal, s);
            if rn.clicked() {
                set_timing(p, &|t| t.length = (t.length + 1).min(LENGTHS.len() as u8 - 1));
            }
            cx += 140.0 * s;
            for (label, name) in [("1/4", "1/4"), ("1/2", "1/2"), ("1", "1 Bar")] {
                let idx = LENGTHS.iter().position(|l| l.1 == name).unwrap_or(7) as u8;
                let rq = chip(ui, r(cx, cx + 30.0 * s, y0), ("quick", label), label, t.length == idx && t.feel == Feel::Straight, color, &pal, s);
                if rq.clicked() {
                    set_timing(p, &|t| {
                        t.length = idx;
                        t.feel = Feel::Straight;
                    });
                }
                ed.hint(&rq, "Quick loop lengths: a quarter, a half, one bar");
                cx += 33.0 * s;
            }
        }
        LfoMode::Hertz => {
            let mut hz = t.hz;
            let txt = if hz >= 1000.0 { format!("{:.2} kHz", hz / 1000.0) } else if hz >= 10.0 { format!("{hz:.1} Hz") } else { format!("{hz:.3} Hz") };
            let resp = value_box(ui, r(cx, cx + 100.0 * s, y0), "hz", &mut hz, Map::Log(0.02, 5240.0), 1.0, &txt, &pal, s);
            if hz != t.hz {
                set_timing(p, &|t| t.hz = hz);
            }
            ed.hint(&resp, "LFO speed, 0.02 Hz to 5.24 kHz (drag; double-click for 1 Hz). Audio rates make tones");
            cx += 108.0 * s;
        }
        LfoMode::Pitch => {
            let mut tr = t.transpose as f32;
            let resp = value_box(ui, r(cx, cx + 100.0 * s, y0), "transpose", &mut tr, Map::Lin(-3.0, 3.0), 0.0, &format!("{:+} oct", t.transpose), &pal, s);
            let tr = tr.round() as i8;
            if tr != t.transpose {
                set_timing(p, &|t| t.transpose = tr);
            }
            ed.hint(&resp, "Transpose the played note by up to three octaves");
            cx += 108.0 * s;
        }
    }
    // Smooth (not for Time), swing
    let lane_i = (m.lane as usize).min(k.lanes().len().saturating_sub(1));
    if k != Kind::Time {
        let mut sm = m.bands[b].lanes[lane_i].smooth;
        let txt = format!("{:.0} %", sm * 100.0);
        let resp = w::slider(ui, r(cx + 6.0 * s, cx + 110.0 * s, y0 - 1.0 * s).expand2(vec2(0.0, 1.0 * s)), "smooth", "Smooth", &mut sm, Map::Lin(0.0, 1.0), 0.0, &txt, color, &pal, s, false);
        if sm != m.bands[b].lanes[lane_i].smooth {
            p.module_mut(k).bands[b].lanes[lane_i].smooth = sm;
        }
        ed.hint(&resp, "Smooth: softens hard corners in the modulation (the trace shows the result)");
    }

    // Second row: trigger, loop, swing, link
    let trig = ["Sync", "MIDI", "Audio"];
    let ti = t.trigger as usize;
    let tips = ["Loops in sync with the host", "Every MIDI note restarts the LFO", "Transients in the audio restart the LFO"];
    if let Some(i) = kit::segmented(ui, r(x, x + 150.0 * s, y1), "trigger", &trig, &tips, ti, color, &pal, s) {
        if t.mode != LfoMode::Pitch || i == 1 {
            let tr = [Trigger::Sync, Trigger::Midi, Trigger::Audio][i];
            set_timing(p, &|t| t.trigger = tr);
        }
    }
    let mut cx = x + 154.0 * s;
    if t.trigger != Trigger::Sync {
        let rc = icon_button(ui, r(cx, cx + 21.0 * s, y1), "trig_cog", Icon::Cog, false, color, &pal, s);
        if rc.clicked() {
            ed.st.overlay = if t.trigger == Trigger::Audio { Overlay::Trigger } else { Overlay::Midi };
        }
        ed.hint(&rc, "Trigger setup");
        cx += 26.0 * s;
        let mut looping = t.looping;
        let rl = toggle(ui, r(cx, cx + 64.0 * s, y1), "looping", if looping { "Loop" } else { "1-Shot" }, &mut looping, color, &pal, s);
        if looping != t.looping {
            set_timing(p, &|t| t.looping = looping);
        }
        ed.hint(&rl, "Loop: keeps cycling after a trigger. 1-Shot: plays once and stops at the end marker (drag it in the wave)");
        cx += 70.0 * s;
    }
    let mut swing = m.bands[b].lanes[lane_i].swing;
    if !k.lanes().is_empty() {
        let txt = format!("{:.0} %", swing * 100.0);
        let resp = w::slider(ui, r(cx + 6.0 * s, cx + 110.0 * s, y1 - 1.0 * s).expand2(vec2(0.0, 1.0 * s)), "swing", "Swing", &mut swing, Map::Lin(0.0, 1.0), 0.0, &txt, color, &pal, s, false);
        if swing != m.bands[b].lanes[lane_i].swing {
            p.module_mut(k).bands[b].lanes[lane_i].swing = swing;
        }
        ed.hint(&resp, "Swing: every second grid step comes later, for shuffled rhythms");
        cx += 116.0 * s;
    }
    if m.split_lo > 0.0 || m.split_hi > 0.0 {
        let mut link = m.link;
        let rl = toggle(ui, r(cx + 4.0 * s, cx + 74.0 * s, y1), "link", "Link LFO", &mut link, color, &pal, s);
        if link != m.link {
            p.module_mut(k).link = link;
        }
        ed.hint(&rl, "Link: every band uses the Mid band's LFO mode, length and trigger");
    }
}

// ----- Envelope follower -----

fn envelope_panel(ed: &mut SculptEditor, ui: &mut Ui, f: Frame, p: &mut Patch, k: Kind, rect: Rect) {
    let s = f.s;
    let pal = ed.pal;
    let color = kind_color(k);
    let inner = kit::group(ui, rect, "ENVELOPE", color, &pal, s);
    if !k.has_env() {
        super::settings::no_env_panel(ed, ui, f, p, k, inner);
        return;
    }
    let m = p.module(k).clone();
    let b = m.band as usize;
    let li = (m.lane as usize).min(k.lanes().len() - 1);
    let mut e = m.bands[b].lanes[li].env;
    let before = e;
    let x0 = inner.left() + 10.0 * s;
    let x1 = inner.right() - 10.0 * s;
    let row = |y: f32, h: f32| Rect::from_min_max(pos2(x0, inner.top() + y * s), pos2(x1, inner.top() + (y + h) * s));
    let split = |r: Rect, i: usize, n: usize| {
        let w = r.width() / n as f32;
        Rect::from_min_size(pos2(r.left() + i as f32 * w, r.top()), vec2(w - 4.0 * s, r.height()))
    };
    let rp = icon_button(ui, Rect::from_min_size(pos2(inner.right() - 30.0 * s, rect.top() + 3.0 * s), vec2(20.0 * s, 18.0 * s)), "env_power", Icon::Power, e.on, color, &pal, s);
    if rp.clicked() {
        e.on = !e.on;
    }
    ed.hint(&rp, "Envelope follower on/off: the parameter follows the input's level");
    ui.painter().text(pos2(x0, inner.top() + 6.0 * s), Align2::LEFT_CENTER, k.lanes()[li].name, FontId::proportional(10.5 * s), pal.muted);

    let range = e.depth.max(1) as f32 * 100.0;
    let amt_txt = format!("{:+.0} %", e.amount * range);
    let r = w::slider(ui, row(14.0, 22.0), "env_amount", "Amount", &mut e.amount, Map::Lin(-1.0, 1.0), 0.5, &amt_txt, color, &pal, s, true);
    ed.hint(&r, "How strongly the envelope moves the parameter (negative moves it down)");
    let rr = row(42.0, 20.0);
    for (i, d) in [2u8, 4, 8].iter().enumerate() {
        let r = chip(ui, split(Rect::from_min_max(rr.min, pos2(rr.left() + rr.width() * 0.45, rr.bottom())), i, 3), ("depth", i), &format!("x{d}"), e.depth == *d, color, &pal, s);
        if r.clicked() {
            e.depth = *d;
        }
        ed.hint(&r, "Depth: the Amount range, +-200 %, 400 % or 800 %");
    }
    let mode_r = Rect::from_min_max(pos2(rr.left() + rr.width() * 0.48, rr.top()), rr.max);
    if k.env_follow_duck() {
        for (i, (name, duck)) in [("Follow", false), ("Duck", true)].iter().enumerate() {
            let r = chip(ui, split(mode_r, i, 2), ("envmode", i), name, e.duck == *duck, color, &pal, s);
            if r.clicked() {
                e.duck = *duck;
            }
            ed.hint(&r, "Follow: rises with the input. Duck: drops while the input plays, comes back in the gaps");
        }
    } else {
        for (i, (name, mul)) in [("Add", false), ("Multiply", true)].iter().enumerate() {
            let r = chip(ui, split(mode_r, i, 2), ("envmode", i), name, e.multiply == *mul, color, &pal, s);
            if r.clicked() {
                e.multiply = *mul;
            }
            ed.hint(&r, "Add: the envelope adds to the wave. Multiply: the wave sets how much the envelope moves it");
        }
    }
    // Attack, hold, release
    let kr = row(68.0, 56.0);
    let fmt_ms = |v: f32| if v < 10.0 { format!("{v:.2} ms") } else if v < 1000.0 { format!("{v:.0} ms") } else { format!("{:.2} s", v / 1000.0) };
    let t = fmt_ms(e.attack_ms);
    let r = w::knob(ui, split(kr, 0, 4), "env_att", "Attack", &mut e.attack_ms, Map::Log(0.01, 500.0), 5.0, &t, color, &pal, s, false, true);
    ed.hint(&r, "How fast the envelope rises to meet peaks");
    let t = fmt_ms(e.hold_ms);
    let mut hold = e.hold_ms.max(0.1);
    let r = w::knob(ui, split(kr, 1, 4), "env_hold", "Hold", &mut hold, Map::Log(0.1, 1000.0), 0.1, &t, color, &pal, s, false, true);
    e.hold_ms = if hold <= 0.11 { 0.0 } else { hold };
    ed.hint(&r, "How long the envelope stays at a peak before releasing (0 = off)");
    let t = fmt_ms(e.release_ms);
    let r = w::knob(ui, split(kr, 2, 4), "env_rel", "Release", &mut e.release_ms, Map::Log(5.0, 4000.0), 150.0, &t, color, &pal, s, false, true);
    ed.hint(&r, "How long the envelope takes to fall back");
    let ar = split(kr, 3, 4);
    let r = toggle(ui, Rect::from_center_size(ar.center(), vec2(ar.width().min(40.0 * s), 20.0 * s)), "env_adaptive", "A", &mut e.adaptive, color, &pal, s);
    ed.hint(&r, "Adaptive release: short transients release faster, less pumping");
    // Threshold and shift
    let thr_txt = if e.threshold_db <= THRESHOLD_OFF { "-inf dB".to_string() } else { format!("{:.1} dB", e.threshold_db) };
    let r = w::slider(ui, row(128.0, 22.0), "env_thr", "Threshold", &mut e.threshold_db, Map::Lin(THRESHOLD_OFF, 0.0), THRESHOLD_OFF, &thr_txt, color, &pal, s, false);
    ed.hint(&r, "Only levels above the threshold are followed (a gate)");
    let shift_txt = format!("{:+.0} %", e.shift * 100.0);
    let r = w::slider(ui, row(154.0, 22.0), "env_shift", "Shift", &mut e.shift, Map::Lin(-1.0, 1.0), 0.0, &shift_txt, color, &pal, s, true);
    ed.hint(&r, "Moves the whole envelope modulation up or down");
    // Detection filter and side chain
    let fr = row(182.0, 20.0);
    for (i, (name, free)) in [("Band", false), ("Free", true)].iter().enumerate() {
        let r = chip(ui, split(Rect::from_min_max(fr.min, pos2(fr.left() + fr.width() * 0.5, fr.bottom())), i, 2), ("envfree", i), name, e.free == *free, color, &pal, s);
        if r.clicked() {
            e.free = *free;
        }
        ed.hint(&r, "Band: the envelope hears this band. Free: set its range with Low and High");
    }
    let sc_r = Rect::from_min_max(pos2(fr.left() + fr.width() * 0.52, fr.top()), pos2(fr.left() + fr.width() * 0.78, fr.bottom()));
    let r = toggle(ui, sc_r, "env_sc", "SC", &mut e.sidechain, color, &pal, s);
    ed.hint(&r, "Side chain: follow the side chain input (another track) instead");
    let mut solo = m.solo_sc;
    let r = toggle(ui, Rect::from_min_max(pos2(fr.left() + fr.width() * 0.8, fr.top()), fr.max), "env_solo", "Solo", &mut solo, color, &pal, s);
    if solo != m.solo_sc {
        p.module_mut(k).solo_sc = solo;
    }
    ed.hint(&r, "Hear what the envelope hears (bypasses the chain)");
    if e.free {
        let lr = row(206.0, 22.0);
        let lo_t = units::format_freq(e.lo_hz as f64);
        let r = w::slider(ui, split(lr, 0, 2), "env_lo", "Low", &mut e.lo_hz, Map::Log(20.0, 20000.0), 20.0, &lo_t, color, &pal, s, false);
        ed.hint(&r, "Lowest frequency the envelope hears");
        let hi_t = units::format_freq(e.hi_hz as f64);
        let r = w::slider(ui, split(lr, 1, 2), "env_hi", "High", &mut e.hi_hz, Map::Log(20.0, 20000.0), 20000.0, &hi_t, color, &pal, s, false);
        ed.hint(&r, "Highest frequency the envelope hears");
        if e.hi_hz < e.lo_hz * 1.1 {
            e.hi_hz = (e.lo_hz * 1.1).min(20000.0);
        }
    }
    if !e.on {
        // Off: the settings stay editable, shown faded
        let fade = Rect::from_min_max(pos2(inner.left() + 2.0 * s, inner.top() + 12.0 * s), pos2(inner.right() - 2.0 * s, inner.bottom() - 2.0 * s));
        ui.painter().rect_filled(fade, CornerRadius::ZERO, with_alpha(pal.panel, 0.55));
    }
    if e != before {
        // Envelope settings follow the selected lane in the selected band (every band when linked)
        p.module_mut(k).bands[b].lanes[li].env = e;
    }
    let _ = (Pos2::ZERO, Color32::WHITE);
}

// ----- Wave presets -----

pub fn mini_wave(painter: &egui::Painter, r: Rect, wave: &Wave, color: Color32, s: f32) {
    let mut t = vec![0.0; 64];
    wave.render(&mut t);
    let pts: Vec<Pos2> = t.iter().enumerate().map(|(i, v)| pos2(r.left() + r.width() * i as f32 / 63.0, r.bottom() - r.height() * v)).collect();
    painter.add(Shape::line(pts, Stroke::new(1.3 * s, color)));
}

fn wave_presets_panel(ed: &mut SculptEditor, ui: &mut Ui, f: Frame, p: &mut Patch, k: Kind, rect: Rect) {
    let s = f.s;
    let pal = ed.pal;
    let color = kind_color(k);
    let inner = kit::group(ui, rect, "WAVE PRESETS", color, &pal, s);
    let list = wave_presets(k);
    let mut cats: Vec<&str> = Vec::new();
    for pr in &list {
        if !cats.contains(&pr.category) {
            cats.push(pr.category);
        }
    }
    cats.push("Favorites");
    let id = egui::Id::unique(("wave_cat", k.key()));
    let mut cat = ui.ctx().data(|d| d.get_temp::<usize>(id)).unwrap_or(0).min(cats.len() - 1);
    // Category chips in the title row
    let mut cx = rect.left() + 120.0 * s;
    for (i, c) in cats.iter().enumerate() {
        let wdt = (c.len() as f32 * 6.5 + 14.0) * s;
        let r = chip(ui, Rect::from_min_size(pos2(cx, rect.top() + 3.0 * s), vec2(wdt, 16.0 * s)), ("cat", i), c, cat == i, color, &pal, s * 0.95);
        if r.clicked() {
            cat = i;
        }
        cx += wdt + 4.0 * s;
    }
    ui.ctx().data_mut(|d| d.insert_temp(id, cat));
    let shift = ui.input(|i| i.modifiers.shift);
    let m = p.module(k).clone();
    let (b, li) = (m.band as usize, (m.lane as usize).min(k.lanes().len().saturating_sub(1)));
    let current = m.bands[b].lanes[li].wave.clone();
    let apply = |p: &mut Patch, mut wv: Wave, shift: bool| {
        if shift {
            let (lo, hi) = current.min_max();
            wv.fit_to(lo, hi);
        }
        set_lane_wave(p.module_mut(k), b, li, wv);
    };
    let slot_w = 62.0 * s;
    let slot_h = inner.height() - 10.0 * s;
    let x0 = inner.left() + 8.0 * s;
    let y0 = inner.top() + 3.0 * s;
    if cats[cat] == "Favorites" {
        let favs = ed.st.favorites.slots(k).clone();
        let mut changed = false;
        for (i, slot) in favs.iter().enumerate() {
            let r = Rect::from_min_size(pos2(x0 + i as f32 * (slot_w + 6.0 * s), y0), vec2(slot_w, slot_h));
            let resp = ui.interact(r, ui.scope_id().with(("fav", i)), Sense::click());
            let painter = ui.painter();
            painter.rect_filled(r, CornerRadius::same((4.0 * s) as u8), if resp.hovered() { pal.panel_hi } else { pal.display });
            match slot {
                Some(wv) => {
                    mini_wave(painter, r.shrink(5.0 * s), wv, color, s);
                    if resp.clicked() {
                        apply(p, wv.clone(), shift);
                    }
                }
                None => {
                    painter.text(r.center(), Align2::CENTER_CENTER, "empty", FontId::proportional(9.5 * s), pal.faint);
                }
            }
            if resp.hovered() {
                let sr = Rect::from_min_size(pos2(r.right() - 16.0 * s, r.top() + 1.0 * s), vec2(15.0 * s, 15.0 * s));
                let st = icon_button(ui, sr, ("fav_store", i), Icon::Store, false, color, &pal, s * 0.8);
                if st.clicked() {
                    ed.st.favorites.slots(k)[i] = Some(current.clone());
                    changed = true;
                }
                if slot.is_some() {
                    let rr = Rect::from_min_size(pos2(r.left() + 1.0 * s, r.top() + 1.0 * s), vec2(15.0 * s, 15.0 * s));
                    let rm = icon_button(ui, rr, ("fav_rm", i), Icon::Close, false, pal.warn, &pal, s * 0.8);
                    if rm.clicked() {
                        ed.st.favorites.slots(k)[i] = None;
                        changed = true;
                    }
                }
            }
            ed.hint(&resp, "Favorite waves (kept for every instance): the arrow stores the current wave, click to load (Shift keeps the current height)");
        }
        if changed {
            ed.st.favorites.save();
        }
        return;
    }
    let items: Vec<_> = list.iter().filter(|pr| pr.category == cats[cat]).collect();
    for (i, pr) in items.iter().enumerate() {
        let r = Rect::from_min_size(pos2(x0 + i as f32 * (slot_w + 6.0 * s), y0), vec2(slot_w, slot_h));
        if r.right() > inner.right() {
            break;
        }
        let resp = ui.interact(r, ui.scope_id().with(("wp", cat, i)), Sense::click());
        let wv = (pr.build)();
        let painter = ui.painter();
        painter.rect_filled(r, CornerRadius::same((4.0 * s) as u8), if resp.hovered() { pal.panel_hi } else { pal.display });
        mini_wave(painter, r.shrink(5.0 * s), &wv, if resp.hovered() { color } else { with_alpha(color, 0.75) }, s);
        if resp.clicked() {
            apply(p, wv, shift);
        }
        let tip = format!("{} (Shift keeps the current wave's height)", pr.name);
        ed.hint(&resp, &tip);
    }
}

/// Sets a lane's wave in a band (and every band while the LFO is linked and the band is Mid).
pub fn set_lane_wave(m: &mut Module, band: usize, lane: usize, wave: Wave) {
    if let Some(l) = m.bands[band].lanes.get_mut(lane) {
        l.wave = wave;
    }
}

// ----- Wave palette -----

fn palette_panel(ed: &mut SculptEditor, ui: &mut Ui, f: Frame, p: &mut Patch, k: Kind, rect: Rect) {
    let s = f.s;
    let pal = ed.pal;
    let inner = kit::group(ui, rect, "WAVE PALETTE", pal.accent, &pal, s);
    let mut sw = p.midi_switch;
    let r = toggle(ui, Rect::from_min_size(pos2(rect.right() - 128.0 * s, rect.top() + 3.0 * s), vec2(92.0 * s, 16.0 * s)), "midi_switch", "MIDI Switch", &mut sw, pal.accent, &pal, s * 0.95);
    p.midi_switch = sw;
    ed.hint(&r, "MIDI Switch: notes C# to A load palette waves 1 to 9 into the lanes they came from (C still retriggers)");
    let rc = icon_button(ui, Rect::from_min_size(pos2(rect.right() - 32.0 * s, rect.top() + 2.0 * s), vec2(18.0 * s, 18.0 * s)), "midi_cog", Icon::Cog, false, pal.accent, &pal, s * 0.9);
    if rc.clicked() {
        ed.st.overlay = Overlay::Midi;
    }
    ed.hint(&rc, "MIDI setup");
    let m = p.module(k).clone();
    let (b, li) = (m.band as usize, (m.lane as usize).min(k.lanes().len().saturating_sub(1)));
    let current = m.bands[b].lanes.get(li).map(|l| l.wave.clone());
    let shift = ui.input(|i| i.modifiers.shift);
    let n = 9;
    let gap = 5.0 * s;
    let slot_w = (inner.width() - 16.0 * s - gap * (n - 1) as f32) / n as f32;
    let notes = ["C#", "D", "D#", "E", "F", "F#", "G", "G#", "A"];
    for i in 0..n {
        let r = Rect::from_min_size(pos2(inner.left() + 8.0 * s + i as f32 * (slot_w + gap), inner.top() + 3.0 * s), vec2(slot_w, inner.height() - 10.0 * s));
        let resp = ui.interact(r, ui.scope_id().with(("palette", i)), Sense::click());
        let slot = p.palette[i].clone();
        let painter = ui.painter();
        painter.rect_filled(r, CornerRadius::same((4.0 * s) as u8), if resp.hovered() { pal.panel_hi } else { pal.display });
        let label = if p.midi_switch { notes[i].to_string() } else { format!("{}", i + 1) };
        painter.text(pos2(r.left() + 4.0 * s, r.top() + 7.0 * s), Align2::LEFT_CENTER, label, FontId::proportional(9.5 * s), pal.faint);
        match &slot {
            Some(ps) => {
                let c = kind_color(ps.kind);
                mini_wave(painter, r.shrink2(vec2(4.0 * s, 12.0 * s)).translate(vec2(0.0, 4.0 * s)), &ps.wave, c, s);
                painter.text(pos2(r.right() - 3.0 * s, r.bottom() - 6.0 * s), Align2::RIGHT_CENTER, &BAND_NAMES[ps.band as usize][..1], FontId::proportional(8.5 * s), BAND_COLORS[ps.band as usize]);
                if resp.clicked() && k == ps.kind {
                    let mut wv = ps.wave.clone();
                    if shift {
                        if let Some(c) = &current {
                            let (lo, hi) = c.min_max();
                            wv.fit_to(lo, hi);
                        }
                    }
                    set_lane_wave(p.module_mut(k), b, li, wv);
                } else if resp.clicked() {
                    // A wave from another module: load it where it came from
                    let mm = p.module_mut(ps.kind);
                    set_lane_wave(mm, ps.band as usize, ps.lane as usize, ps.wave.clone());
                }
            }
            None => {
                painter.text(r.center(), Align2::CENTER_CENTER, "-", FontId::proportional(10.0 * s), pal.faint);
            }
        }
        if resp.hovered() && !k.lanes().is_empty() {
            let sr = Rect::from_min_size(pos2(r.right() - 16.0 * s, r.top() + 1.0 * s), vec2(15.0 * s, 15.0 * s));
            let st = icon_button(ui, sr, ("pal_store", i), Icon::Store, false, pal.accent, &pal, s * 0.8);
            if st.clicked() {
                if let Some(c) = &current {
                    p.palette[i] = Some(PaletteSlot { kind: k, band: b as u8, lane: li as u8, wave: c.clone() });
                }
            }
            ed.hint(&st, "Store the current wave in this slot (saved with the preset)");
            if slot.is_some() {
                let rr = Rect::from_min_size(pos2(r.left() + 1.0 * s, r.bottom() - 16.0 * s), vec2(15.0 * s, 15.0 * s));
                let rm = icon_button(ui, rr, ("pal_rm", i), Icon::Close, false, pal.warn, &pal, s * 0.8);
                if rm.clicked() {
                    p.palette[i] = None;
                }
            }
        }
        ed.hint(&resp, "Wave palette: up to nine waves saved with the preset, switched by click, MIDI or automation (Shift keeps the height)");
    }
}

impl SculptEditor {
    /// The LFO cycle (seconds) of a band.
    pub fn period_s(&self, m: &Module, band: usize) -> f32 {
        let t = m.bands[m.timing_band(band)].timing;
        let bpm = self.shared.display.bpm.load(Ordering::Relaxed).max(1.0) as f64;
        match t.mode {
            LfoMode::Beats => (t.beats(4.0) * 60.0 / bpm) as f32,
            LfoMode::Hertz => 1.0 / t.hz.max(0.001),
            LfoMode::Pitch => 1.0 / 261.6,
        }
    }

    pub fn palette(&self) -> Palette {
        self.pal
    }
}
