//! The interactive multiband display: bands, crossovers with slope buttons, level buttons,
//! solo/mute, the "+" split button and the output spectrum.

use super::bands;
use crate::params::{KilnParams, Slope, LEVEL_MAX, LEVEL_MIN, MAX_BANDS, MAX_FREQ, MIN_FREQ};
use crate::targets::BAND_KEYS;
use craft_mod::ModUi;
use egui::{pos2, vec2, Align2, Color32, CornerRadius, FontId, Mesh, Pos2, Rect, Response, Sense, Stroke, StrokeKind, Ui};
use craft_dsp::units;
use craft_gui::spectrum::Analyzer;
use craft_gui::theme::{self, with_alpha};
use craft_gui::widgets::set_param;
use nice_plug::prelude::*;

const SCALE_HEIGHT: f32 = 18.0;
const TOP_STRIP: f32 = 26.0;
const DOT_RADIUS: f32 = 8.0;
const LINE_HIT: f32 = 5.0;
const VIEW_DB: f32 = 24.0;
const SPEC_RANGE: f32 = 90.0;

pub struct DisplayState {
    pub selected: [bool; MAX_BANDS],
    pub primary: usize,
    drag: Option<Drag>,
    hover_band: Option<usize>,
    /// Screen areas covered by popups; the display ignores the mouse there.
    pub overlays: Vec<Rect>,
}

impl Default for DisplayState {
    fn default() -> Self {
        let mut selected = [false; MAX_BANDS];
        selected[0] = true;
        Self {
            selected,
            primary: 0,
            drag: None,
            hover_band: None,
            overlays: Vec::new(),
        }
    }
}

impl DisplayState {
    pub fn selection(&self, count: usize) -> Vec<usize> {
        let v: Vec<usize> = (0..count).filter(|&k| self.selected[k]).collect();
        if v.is_empty() {
            vec![self.primary.min(count - 1)]
        } else {
            v
        }
    }

    pub fn select_only(&mut self, k: usize) {
        self.selected = [false; MAX_BANDS];
        self.selected[k] = true;
        self.primary = k;
    }

    pub fn is_busy(&self) -> bool {
        self.drag.is_some()
    }
}

enum DragKind {
    /// Level buttons: (band, level, drive, lo, hi) at the start.
    Level { starts: Vec<(usize, f32, f32, f32, f32)>, axis: Option<bool> },
    Crossover { index: usize, min: f32, max: f32 },
    Marquee { base: [bool; MAX_BANDS] },
}

struct Drag {
    kind: DragKind,
    origin: Pos2,
    current: Pos2,
}

#[derive(Clone, Copy)]
struct Coords {
    rect: Rect,
}

impl Coords {
    fn x(&self, f: f32) -> f32 {
        let t = (f / MIN_FREQ).ln() / (MAX_FREQ / MIN_FREQ).ln();
        self.rect.left() + t * self.rect.width()
    }

    fn freq(&self, x: f32) -> f32 {
        let t = ((x - self.rect.left()) / self.rect.width()).clamp(0.0, 1.0);
        MIN_FREQ * (MAX_FREQ / MIN_FREQ).powf(t)
    }

    fn y(&self, db: f32) -> f32 {
        let inner = self.rect.height() - TOP_STRIP - 16.0;
        let mid = self.rect.top() + TOP_STRIP + inner / 2.0;
        mid - db.clamp(-VIEW_DB, VIEW_DB) / VIEW_DB * inner / 2.0
    }

    fn db_per_px(&self) -> f32 {
        2.0 * VIEW_DB / (self.rect.height() - TOP_STRIP - 16.0)
    }

    fn spec_y(&self, db: f32) -> f32 {
        self.rect.top() + (-db / SPEC_RANGE).clamp(0.0, 1.0) * self.rect.height()
    }

    fn octaves_per_px(&self) -> f32 {
        (MAX_FREQ / MIN_FREQ).log2() / self.rect.width()
    }
}

fn band_color(k: usize) -> Color32 {
    theme::item_color([0, 4, 6, 8, 10, 1][k % MAX_BANDS])
}

fn dot_pos(c: &Coords, params: &KilnParams, k: usize) -> Pos2 {
    let (lo, hi) = bands::edges(params, k);
    let level = params.bands[k].level.value().max(-VIEW_DB);
    pos2(c.x((lo * hi).sqrt()), c.y(level))
}

fn solo_rect(c: &Coords, params: &KilnParams, k: usize) -> Rect {
    let x = c.x(bands::edges(params, k).0);
    Rect::from_min_size(pos2(x + 4.0, c.rect.top() + 5.0), vec2(16.0, 15.0))
}

fn mute_rect(c: &Coords, params: &KilnParams, k: usize) -> Rect {
    solo_rect(c, params, k).translate(vec2(18.0, 0.0))
}

fn slope_rect(c: &Coords, params: &KilnParams, j: usize) -> Rect {
    let x = c.x(params.crossovers[j].freq.value());
    Rect::from_center_size(pos2(x, c.rect.center().y + 40.0), vec2(24.0, 15.0))
}

fn plus_rect(c: &Coords, x: f32) -> Rect {
    Rect::from_center_size(pos2(x, c.rect.top() + 12.0), vec2(18.0, 18.0))
}

#[allow(clippy::too_many_arguments)]
pub fn show(ui: &mut Ui, setter: &ParamSetter, params: &KilnParams, st: &mut DisplayState, mods: &mut ModUi, analyzer: &Analyzer, sr: f64) {
    let full = ui.max_rect();
    let plot = Rect::from_min_max(full.min, pos2(full.max.x, full.max.y - SCALE_HEIGHT));
    let scale_rect = Rect::from_min_max(pos2(full.min.x, plot.max.y), full.max);
    let c = Coords { rect: plot };
    let n = bands::count(params);
    let response = ui.interact(plot, ui.scope_id().with("mb_display"), Sense::click_and_drag());
    let covered = |p: &Pos2| st.overlays.iter().chain(mods.overlays()).any(|r| r.contains(*p));
    let pointer = ui.input(|i| i.pointer.hover_pos()).filter(|p| plot.contains(*p) && !covered(p));
    let in_top = pointer.is_some_and(|p| p.y < plot.top() + TOP_STRIP);
    st.hover_band = pointer.map(|p| bands::band_at(params, c.freq(p.x)));

    if mods.is_dragging() {
        // Dragging a modulation source: hovering a band shows its controls to drop on
        if let Some(k) = st.hover_band {
            if !st.selected[k] || st.selection(n).len() > 1 {
                st.select_only(k);
            }
        }
    } else {
        handle_input(ui, setter, params, st, &c, n, &response, pointer, in_top, mods);
    }
    // Drop areas: the crossover lines and the level buttons
    for j in 0..n.saturating_sub(1) {
        let x = c.x(params.crossovers[j].freq.value());
        let r = Rect::from_x_y_ranges(egui::Rangef::new(x - LINE_HIT, x + LINE_HIT), egui::Rangef::new(plot.top() + TOP_STRIP, plot.bottom() - 20.0));
        mods.target(ui, &format!("xfreq_{}", j + 1), r);
    }
    for k in 0..n {
        mods.target(ui, &format!("level_{}", k + 1), Rect::from_center_size(dot_pos(&c, params, k), vec2(2.0 * DOT_RADIUS, 2.0 * DOT_RADIUS)));
    }

    // Painting
    let painter = ui.painter_at(full);
    painter.rect_filled(full, 0.0, theme::DISPLAY_BG);
    for k in 0..n {
        let (lo, hi) = bands::edges(params, k);
        let r = Rect::from_x_y_ranges(egui::Rangef::new(c.x(lo), c.x(hi)), plot.y_range());
        let alpha = if st.selected[k] { 0.14 } else if st.hover_band == Some(k) { 0.07 } else { 0.03 };
        painter.rect_filled(r, 0.0, with_alpha(band_color(k), alpha));
    }
    // Grid
    for d in [10.0f32, 100.0, 1000.0, 10_000.0] {
        for m in 1..10 {
            let f = d * m as f32;
            if !(MIN_FREQ..=MAX_FREQ).contains(&f) {
                continue;
            }
            let x = c.x(f);
            painter.vline(x, plot.y_range(), Stroke::new(1.0, if m == 1 { theme::GRID_STRONG } else { theme::GRID }));
            if matches!(m, 1 | 2 | 5) {
                let label = if f >= 1000.0 { format!("{}k", f / 1000.0) } else { format!("{f}") };
                painter.text(pos2(x, scale_rect.center().y), Align2::CENTER_CENTER, label, FontId::proportional(10.0), theme::TEXT_DIM);
            }
        }
    }
    painter.hline(plot.x_range(), c.y(0.0), Stroke::new(1.0, theme::GRID_STRONG));

    // Output spectrum
    if analyzer.active {
        let columns = (plot.width() / 2.0) as usize;
        let mut mesh = Mesh::default();
        let color = Color32::from_rgba_unmultiplied(150, 170, 210, 55);
        for k in 0..columns {
            let x = plot.left() + k as f32 * 2.0;
            let (f0, f1) = (c.freq(x) as f64, c.freq(x + 2.0) as f64);
            let y = c.spec_y(analyzer.level_at(f0, f1, sr as f32));
            mesh.colored_vertex(pos2(x, y), color);
            mesh.colored_vertex(pos2(x, plot.bottom()), color);
            if k > 0 {
                let i = (k * 2) as u32;
                mesh.add_triangle(i - 2, i - 1, i);
                mesh.add_triangle(i - 1, i, i + 1);
            }
        }
        painter.add(egui::Shape::mesh(mesh));
    }

    // Crossovers with their slope buttons (and where modulation moves them)
    for j in 0..n.saturating_sub(1) {
        let x = c.x(params.crossovers[j].freq.value());
        if let Some((off, color)) = mods.knob(&format!("xfreq_{}", j + 1)) {
            let f = params.crossovers[j].freq.preview_plain((params.crossovers[j].freq.unmodulated_normalized_value() + off).clamp(0.0, 1.0));
            let xm = c.x(f);
            painter.vline(xm, plot.y_range(), Stroke::new(1.5, with_alpha(color, 0.8)));
            painter.hline(egui::Rangef::new(x.min(xm), x.max(xm)), slope_rect(&c, params, j).center().y - 12.0, Stroke::new(2.0, color));
        }
        let hot = pointer.is_some_and(|p| (p.x - x).abs() <= LINE_HIT) || matches!(&st.drag, Some(Drag { kind: DragKind::Crossover { index, .. }, .. }) if *index == j);
        painter.vline(x, plot.y_range(), Stroke::new(if hot { 2.0 } else { 1.2 }, with_alpha(theme::TEXT, if hot { 0.8 } else { 0.4 })));
        let r = slope_rect(&c, params, j);
        painter.rect_filled(r, CornerRadius::same(3), theme::PANEL_HI);
        painter.text(r.center(), Align2::CENTER_CENTER, params.crossovers[j].slope.value().short(), FontId::proportional(9.5), theme::TEXT);
    }

    // Level buttons, style names, solo and mute
    for k in 0..n {
        let b = &params.bands[k];
        let p = dot_pos(&c, params, k);
        let color = if b.enabled.value() { band_color(k) } else { theme::TEXT_DIM };
        let (lo, hi) = bands::edges(params, k);
        let width = c.x(hi) - c.x(lo);
        if width > 46.0 {
            painter.text(
                pos2(p.x, plot.bottom() - 6.0),
                Align2::CENTER_BOTTOM,
                format!("{}  {:.0}%", b.style.value().name(), b.drive.value()),
                FontId::proportional(10.0),
                with_alpha(color, 0.9),
            );
        }
        if st.selected[k] {
            painter.circle_stroke(p, DOT_RADIUS + 3.0, Stroke::new(1.5, theme::TEXT));
        }
        // Modulated level: a line to where the level is now
        if let Some((off, mc)) = mods.knob(&format!("level_{}", k + 1)) {
            let lv = b.level.preview_plain((b.level.unmodulated_normalized_value() + off).clamp(0.0, 1.0));
            painter.line_segment([p, pos2(p.x, c.y(lv.max(-VIEW_DB)))], Stroke::new(2.0, mc));
        }
        painter.circle_filled(p, DOT_RADIUS, color);
        painter.text(p, Align2::CENTER_CENTER, (k + 1).to_string(), FontId::proportional(10.0), Color32::BLACK);
        // Something in this band is modulated
        let keys: Vec<String> = BAND_KEYS.iter().map(|b| format!("{b}_{}", k + 1)).collect();
        if let Some(mc) = mods.any_modulated(keys.iter().map(String::as_str)) {
            painter.circle_filled(p + vec2(-DOT_RADIUS - 5.0, -DOT_RADIUS), 3.0, mc);
        }
        if st.hover_band == Some(k) || st.selected[k] {
            painter.text(p + vec2(0.0, -DOT_RADIUS - 4.0), Align2::CENTER_BOTTOM, b.level.to_string(), FontId::proportional(10.0), theme::TEXT);
        }
        if n > 1 && (in_top || b.solo.value() || b.mute.value()) {
            for (r, on, label, on_color) in [
                (solo_rect(&c, params, k), b.solo.value(), "S", theme::ACCENT),
                (mute_rect(&c, params, k), b.mute.value(), "M", theme::WARN),
            ] {
                painter.rect_filled(r, CornerRadius::same(3), if on { with_alpha(on_color, 0.85) } else { theme::PANEL_HI });
                painter.text(r.center(), Align2::CENTER_CENTER, label, FontId::proportional(9.5), if on { Color32::BLACK } else { theme::TEXT });
            }
        }
    }

    // The split button follows the mouse along the top
    if let (true, Some(p)) = (in_top && n < MAX_BANDS && st.drag.is_none(), pointer) {
        if !over_buttons(&c, params, n, p) {
            let r = plus_rect(&c, p.x);
            painter.rect_filled(r, CornerRadius::same(4), theme::PANEL_HI);
            painter.text(r.center(), Align2::CENTER_CENTER, "+", FontId::proportional(14.0), theme::ACCENT);
            painter.vline(p.x, egui::Rangef::new(r.bottom(), plot.bottom()), Stroke::new(1.0, with_alpha(theme::ACCENT, 0.35)));
        }
    }

    if let Some(Drag { kind: DragKind::Marquee { .. }, origin, current }) = &st.drag {
        let r = Rect::from_two_pos(*origin, *current);
        painter.rect_filled(r, 0.0, with_alpha(theme::ACTIVE, 0.12));
        painter.rect_stroke(r, 0.0, Stroke::new(1.0, theme::ACTIVE), StrokeKind::Inside);
    }
    if let Some(p) = pointer {
        painter.text(pos2(p.x, scale_rect.center().y), Align2::CENTER_CENTER, units::format_freq(c.freq(p.x) as f64), FontId::proportional(11.0), theme::TEXT);
    }
}

fn over_buttons(c: &Coords, params: &KilnParams, n: usize, p: Pos2) -> bool {
    n > 1 && (0..n).any(|k| solo_rect(c, params, k).contains(p) || mute_rect(c, params, k).contains(p))
}

fn crossover_at(c: &Coords, params: &KilnParams, n: usize, p: Pos2) -> Option<usize> {
    (0..n.saturating_sub(1)).find(|&j| (c.x(params.crossovers[j].freq.value()) - p.x).abs() <= LINE_HIT)
}

fn dot_at(c: &Coords, params: &KilnParams, n: usize, p: Pos2) -> Option<usize> {
    (0..n).find(|&k| dot_pos(c, params, k).distance(p) <= DOT_RADIUS + 3.0)
}

#[allow(clippy::too_many_arguments)]
fn handle_input(
    ui: &mut Ui,
    setter: &ParamSetter,
    params: &KilnParams,
    st: &mut DisplayState,
    c: &Coords,
    n: usize,
    response: &Response,
    pointer: Option<Pos2>,
    in_top: bool,
    mod_ui: &mut ModUi,
) {
    let mods = ui.input(|i| i.modifiers);
    let min_w = 2f32.powf(bands::MIN_WIDTH_OCT);

    if response.drag_started() {
        if let Some(origin) = ui.input(|i| i.pointer.press_origin()).filter(|p| c.rect.contains(*p)) {
            if let Some(k) = dot_at(c, params, n, origin) {
                if !st.selected[k] {
                    if !(mods.command || mods.shift) {
                        st.selected = [false; MAX_BANDS];
                    }
                    st.selected[k] = true;
                }
                st.primary = k;
                let starts: Vec<_> = st
                    .selection(n)
                    .into_iter()
                    .map(|k| {
                        let b = &params.bands[k];
                        let (lo, hi) = bands::edges(params, k);
                        (k, b.level.value(), b.drive.value(), lo, hi)
                    })
                    .collect();
                for &(k, ..) in &starts {
                    setter.begin_set_parameter(&params.bands[k].level);
                    setter.begin_set_parameter(&params.bands[k].drive);
                }
                // Horizontal drags can move the crossovers too
                for x in params.crossovers.iter().take(n - 1) {
                    setter.begin_set_parameter(&x.freq);
                }
                st.drag = Some(Drag { kind: DragKind::Level { starts, axis: None }, origin, current: origin });
            } else if let Some(j) = crossover_at(c, params, n, origin) {
                let (lo, _) = bands::edges(params, j);
                let (_, hi) = bands::edges(params, j + 1);
                setter.begin_set_parameter(&params.crossovers[j].freq);
                st.drag = Some(Drag {
                    kind: DragKind::Crossover { index: j, min: lo * min_w, max: hi / min_w },
                    origin,
                    current: origin,
                });
            } else if !in_top {
                st.drag = Some(Drag { kind: DragKind::Marquee { base: st.selected }, origin, current: origin });
            }
        }
    }

    if let (Some(drag), Some(p)) = (st.drag.as_mut(), response.interact_pointer_pos()) {
        drag.current = p;
        let fine = if mods.shift { 0.15 } else { 1.0 };
        match &mut drag.kind {
            DragKind::Level { starts, axis } => {
                let mut d = (p - drag.origin) * fine;
                if axis.is_none() && d.length() > 4.0 {
                    *axis = Some(d.x.abs() > d.y.abs());
                }
                match axis {
                    Some(true) => d.y = 0.0,
                    Some(false) => d.x = 0.0,
                    None => d = vec2(0.0, 0.0),
                }
                let ratio = 2f32.powf(d.x * c.octaves_per_px());
                for &(k, level0, drive0, lo0, hi0) in starts.iter() {
                    let b = &params.bands[k];
                    if mods.alt {
                        setter.set_parameter(&b.drive, (drive0 - d.y * 0.5).clamp(0.0, 100.0));
                    } else {
                        setter.set_parameter(&b.level, (level0 - d.y * c.db_per_px()).clamp(LEVEL_MIN, LEVEL_MAX));
                    }
                    // Horizontal drags move both crossovers of a single band
                    if d.x != 0.0 && starts.len() == 1 && n > 1 {
                        let below = if k > 0 { bands::edges(params, k - 1).0 * min_w } else { 0.0 };
                        let above = if k + 1 < n { bands::edges(params, k + 1).1 / min_w } else { f32::INFINITY };
                        if k > 0 {
                            let f = (lo0 * ratio).clamp(below, hi0 * ratio / min_w).min(MAX_FREQ);
                            setter.set_parameter(&params.crossovers[k - 1].freq, f);
                        }
                        if k + 1 < n {
                            let f = (hi0 * ratio).clamp(lo0 * ratio * min_w, above).max(MIN_FREQ);
                            setter.set_parameter(&params.crossovers[k].freq, f);
                        }
                    }
                }
            }
            DragKind::Crossover { index, min, max } => {
                let x = drag.origin.x + (p.x - drag.origin.x) * fine;
                setter.set_parameter(&params.crossovers[*index].freq, c.freq(x).clamp(*min, *max));
            }
            DragKind::Marquee { base } => {
                let r = Rect::from_two_pos(drag.origin, p);
                let mut sel = if mods.command || mods.shift { *base } else { [false; MAX_BANDS] };
                for (k, s) in sel.iter_mut().enumerate().take(n) {
                    let (lo, hi) = bands::edges(params, k);
                    if r.x_range().intersects(egui::Rangef::new(c.x(lo), c.x(hi))) {
                        *s = true;
                    }
                }
                if sel.iter().any(|&s| s) {
                    st.selected = sel;
                    st.primary = (0..n).find(|&k| sel[k]).unwrap_or(0);
                }
            }
        }
    }

    if response.drag_stopped() {
        if let Some(drag) = st.drag.take() {
            match drag.kind {
                DragKind::Level { starts, .. } => {
                    for (k, ..) in starts {
                        setter.end_set_parameter(&params.bands[k].level);
                        setter.end_set_parameter(&params.bands[k].drive);
                    }
                    for x in params.crossovers.iter().take(n - 1) {
                        setter.end_set_parameter(&x.freq);
                    }
                }
                DragKind::Crossover { index, .. } => setter.end_set_parameter(&params.crossovers[index].freq),
                DragKind::Marquee { .. } => {}
            }
        }
    }

    if response.clicked() {
        if let Some(p) = pointer {
            if in_top && n > 1 && over_buttons(c, params, n, p) {
                for k in 0..n {
                    for solo in [true, false] {
                        let r = if solo { solo_rect(c, params, k) } else { mute_rect(c, params, k) };
                        if !r.contains(p) {
                            continue;
                        }
                        if mods.command {
                            // Exclusive: only this band
                            for (j, b) in params.bands.iter().enumerate().take(n) {
                                set_param(setter, if solo { &b.solo } else { &b.mute }, j == k);
                            }
                        } else {
                            let b = &params.bands[k];
                            let param = if solo { &b.solo } else { &b.mute };
                            set_param(setter, param, !param.value());
                        }
                    }
                }
            } else if in_top && n < MAX_BANDS && dot_at(c, params, n, p).is_none() {
                if let Some(k) = bands::split(setter, params, mod_ui, c.freq(p.x)) {
                    st.select_only(k);
                }
            } else if let Some(j) = (0..n.saturating_sub(1)).find(|&j| slope_rect(c, params, j).contains(p)) {
                let s = &params.crossovers[j].slope;
                set_param(setter, s, Slope::ALL[(s.value().to_index() + 1) % Slope::ALL.len()]);
            } else if let Some(k) = dot_at(c, params, n, p).filter(|_| mods.command) {
                set_param(setter, &params.bands[k].level, 0.0);
            } else {
                let k = bands::band_at(params, c.freq(p.x));
                if mods.command {
                    st.selected[k] = !st.selected[k];
                    st.primary = k;
                } else if mods.shift {
                    let (a, b) = (st.primary.min(k), st.primary.max(k));
                    for s in st.selected.iter_mut().take(b + 1).skip(a) {
                        *s = true;
                    }
                } else {
                    st.select_only(k);
                }
            }
        }
    }

    if response.secondary_clicked() {
        if let Some(j) = pointer.and_then(|p| (0..n.saturating_sub(1)).find(|&j| slope_rect(c, params, j).contains(p))) {
            let s = &params.crossovers[j].slope;
            set_param(setter, s, Slope::ALL[(s.value().to_index() + Slope::ALL.len() - 1) % Slope::ALL.len()]);
        }
    }

    // Mouse wheel: level of the band under the mouse (and the selection with it), Alt for drive
    let scroll = ui.input(|i| i.smooth_scroll_delta.y);
    if scroll.abs() > 0.0 {
        if let Some(h) = pointer.map(|p| bands::band_at(params, c.freq(p.x))) {
            let targets = if st.selected[h] { st.selection(n) } else { vec![h] };
            let fine = if mods.shift { 0.2 } else { 1.0 };
            for k in targets {
                let b = &params.bands[k];
                if mods.alt {
                    set_param(setter, &b.drive, (b.drive.value() + scroll * fine * 0.05).clamp(0.0, 100.0));
                } else {
                    set_param(setter, &b.level, (b.level.value() + scroll * fine * 0.02).clamp(LEVEL_MIN, LEVEL_MAX));
                }
            }
        }
    }

    // Keep the selection inside the band count
    for k in n..MAX_BANDS {
        st.selected[k] = false;
    }
    if !st.selected.iter().any(|&s| s) {
        st.select_only(st.primary.min(n - 1));
    }
}
