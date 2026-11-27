//! The filter display: up to six filters in the feedback path over the wet spectrum.

use super::delay_view::filter_settings;
use crate::engine::filters::{FilterBank, FilterSettings, MAX_FILTERS, MAX_FREQ, MAX_Q, MIN_FREQ, MIN_Q};
use crate::params::{ChannelMode, FilterParams, FilterTypeParam, RefrainParams, RoutingParam, SlopeParam, StyleParam};
use craft_dsp::units;
use craft_gui::spectrum::Analyzer;
use craft_gui::theme::{self, with_alpha};
use craft_gui::widgets::set_param;
use craft_mod::ModUi;
use egui::{pos2, vec2, Align2, Color32, CornerRadius, FontId, Id, Key, Mesh, Pos2, Rect, RichText, Sense, Shape, Stroke, StrokeKind, Ui};
use nice_plug::prelude::*;

pub const CURVE: Color32 = theme::ACCENT;
const RANGE_DB: f32 = 24.0;
const DOT: f32 = 6.5;
const HIT: f32 = 10.0;
const CURVE_HIT: f32 = 7.0;
const SPEC_RANGE: f32 = 90.0;

enum Drag {
    Filters { starts: Vec<(usize, f32, f32, f32, f32)>, origin: Pos2, axis: Option<bool> },
    Marquee { origin: Pos2, current: Pos2, additive: bool, before: [bool; MAX_FILTERS] },
}

#[derive(Default)]
pub struct FilterView {
    sel: [bool; MAX_FILTERS],
    reserved: [bool; MAX_FILTERS],
    prev_used: [bool; MAX_FILTERS],
    hover: Option<usize>,
    drag: Option<Drag>,
    label: Option<(usize, Rect)>,
    context: Option<usize>,
}

impl FilterView {
    pub fn is_busy(&self) -> bool {
        self.drag.is_some()
    }

    fn selection(&self) -> Vec<usize> {
        (0..MAX_FILTERS).filter(|&i| self.sel[i]).collect()
    }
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
        let t = (x - self.rect.left()) / self.rect.width();
        MIN_FREQ * (MAX_FREQ / MIN_FREQ).powf(t)
    }

    fn y(&self, db: f32) -> f32 {
        self.rect.center().y - db.clamp(-RANGE_DB * 1.15, RANGE_DB * 1.15) / RANGE_DB * (self.rect.height() / 2.0 - 10.0)
    }

    fn db(&self, y: f32) -> f32 {
        (self.rect.center().y - y) / (self.rect.height() / 2.0 - 10.0) * RANGE_DB
    }

    fn db_per_px(&self) -> f32 {
        RANGE_DB / (self.rect.height() / 2.0 - 10.0)
    }

    fn oct_per_px(&self) -> f32 {
        (MAX_FREQ / MIN_FREQ).log2() / self.rect.width()
    }

    fn spec_y(&self, db: f32) -> f32 {
        self.rect.top() + (-db / SPEC_RANGE).clamp(0.0, 1.0) * self.rect.height()
    }
}

fn to_db(x: f32) -> f32 {
    20.0 * x.max(1e-5).log10()
}

fn dot_y(c: &Coords, f: &FilterSettings, sr: f32) -> f32 {
    if f.ty.has_gain() {
        c.y(f.gain_db)
    } else {
        c.y(to_db(FilterBank::single_response(f, f.freq, sr)))
    }
}

fn fill(xs: &[f32], top: impl Fn(usize) -> f32, bottom: impl Fn(usize) -> f32, color: Color32) -> Mesh {
    let mut mesh = Mesh::default();
    for (k, &x) in xs.iter().enumerate() {
        mesh.colored_vertex(pos2(x, top(k)), color);
        mesh.colored_vertex(pos2(x, bottom(k)), color);
        if k > 0 {
            let i = (k * 2) as u32;
            mesh.add_triangle(i - 2, i - 1, i);
            mesh.add_triangle(i - 1, i, i + 1);
        }
    }
    mesh
}

fn modulated(p: &RefrainParams, mods: &ModUi) -> [FilterSettings; MAX_FILTERS] {
    let mut s = filter_settings(p);
    for (i, f) in s.iter_mut().enumerate() {
        let fp = &p.filters[i];
        let n = i + 1;
        let m = |prm: &FloatParam, key: String| prm.preview_plain((prm.unmodulated_normalized_value() + mods.offset(&key)).clamp(0.0, 1.0));
        f.freq = m(&fp.freq, format!("ffreq_{n}"));
        f.gain_db = m(&fp.gain, format!("fgain_{n}"));
        f.q = m(&fp.q, format!("fq_{n}"));
        f.pan = m(&fp.pan, format!("fpan_{n}"));
    }
    s
}

#[allow(clippy::too_many_arguments)]
pub fn show(ui: &mut Ui, setter: &ParamSetter, p: &RefrainParams, st: &mut FilterView, mods: &mut ModUi, analyzer: &Analyzer, sr: f32, overlays: &[Rect]) {
    let full = ui.max_rect();
    let plot = Rect::from_min_max(full.min + vec2(4.0, 4.0), full.max - vec2(4.0, 18.0));
    let scale_rect = Rect::from_min_max(pos2(plot.left(), plot.bottom()), full.max);
    let c = Coords { rect: plot };
    let settings = filter_settings(p);
    let routing = p.routing.value().routing();
    let columns = ((plot.width() / 2.0) as usize).max(32);
    let xs: Vec<f32> = (0..columns).map(|k| plot.left() + plot.width() * k as f32 / (columns - 1) as f32).collect();
    let freqs: Vec<f32> = xs.iter().map(|&x| c.freq(x)).collect();
    let total: Vec<[f32; 2]> = freqs.iter().map(|&f| FilterBank::response(&settings, routing, f, sr)).collect();
    let mean: Vec<f32> = total.iter().map(|r| to_db(0.5 * (r[0] + r[1]))).collect();
    let used: Vec<usize> = (0..MAX_FILTERS).filter(|&i| p.filters[i].used.value()).collect();
    let dots: Vec<(usize, Pos2)> = used
        .iter()
        .map(|&i| {
            let mut f = settings[i];
            f.on = true;
            (i, pos2(c.x(f.freq), dot_y(&c, &f, sr).clamp(plot.top() + 4.0, plot.bottom() - 4.0)))
        })
        .collect();

    let painter = ui.painter_at(full);
    painter.rect_filled(full, CornerRadius::same(6), theme::DISPLAY_BG);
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
                painter.text(pos2(x, scale_rect.center().y), Align2::CENTER_CENTER, label, FontId::proportional(9.5), theme::TEXT_DIM);
            }
        }
    }
    for db in [-18.0f32, -12.0, -6.0, 0.0, 6.0, 12.0, 18.0] {
        let y = c.y(db);
        painter.hline(plot.x_range(), y, Stroke::new(1.0, if db == 0.0 { theme::GRID_STRONG } else { theme::GRID }));
        painter.text(pos2(plot.right() - 3.0, y), Align2::RIGHT_CENTER, format!("{db:+.0}"), FontId::proportional(9.0), with_alpha(theme::TEXT_DIM, 0.7));
    }
    // The wet spectrum
    let show_analyzer = p.display.read().map(|d| d.analyzer).unwrap_or(true);
    if show_analyzer && analyzer.active {
        let ys: Vec<f32> = freqs.iter().enumerate().map(|(k, &f)| c.spec_y(analyzer.level_at(f as f64, freqs.get(k + 1).copied().unwrap_or(f) as f64, sr))).collect();
        painter.add(fill(&xs, |k| ys[k], |_| plot.bottom(), Color32::from_rgba_unmultiplied(70, 90, 130, 70)));
    }

    // Interaction
    let pointer = ui.input(|i| i.pointer.hover_pos());
    let blocked = mods.is_dragging() || pointer.is_some_and(|q| overlays.iter().any(|o| o.contains(q)) || mods.overlays().iter().any(|o| o.contains(q)));
    show_label(ui, setter, p, st, mods, &dots);
    let bg = ui.interact(plot, Id::unique("refrain_filter_bg"), Sense::click_and_drag());
    let mut dot_resp = Vec::new();
    for &(i, pos) in &dots {
        let r = ui.interact(Rect::from_center_size(pos, vec2(HIT * 2.0, HIT * 2.0)), Id::unique(("refrain_fdot", i)), Sense::click_and_drag());
        craft_gui::knob::value_entry(ui, &r, &[&p.filters[i].freq], setter);
        dot_resp.push((i, r));
    }
    if st.drag.is_none() {
        st.hover = if blocked { None } else { dot_resp.iter().find(|(_, r)| r.hovered()).map(|(i, _)| *i) };
    }
    handle(ui, setter, p, st, &c, &xs, &mean, &bg, &dot_resp, blocked);

    // Selected and hovered shapes
    for &(i, _) in &dots {
        if !(st.sel[i] || st.hover == Some(i)) {
            continue;
        }
        let mut f = settings[i];
        f.on = true;
        let own: Vec<f32> = freqs.iter().map(|&fr| to_db(FilterBank::single_response(&f, fr, sr))).collect();
        painter.add(fill(&xs, |k| c.y(own[k]), |_| c.y(0.0), with_alpha(theme::item_color(i), 0.16)));
    }
    // Per-channel curves when panned, and the modulated curve
    if settings.iter().any(|f| f.on && f.pan.abs() > 1e-3) || routing == crate::engine::filters::Routing::PerChannel {
        let ms = p.channel_mode.value() == ChannelMode::MidSide;
        let colors = if ms { [Color32::from_rgb(0x5c, 0xc9, 0x7b), Color32::from_rgb(0x4f, 0xa3, 0xf7)] } else { [Color32::from_rgb(0xa0, 0xa6, 0xb2), Color32::from_rgb(0xe8, 0x5a, 0x5a)] };
        for ch in 0..2 {
            let pts: Vec<Pos2> = xs.iter().zip(&total).map(|(&x, r)| pos2(x, c.y(to_db(r[ch])))).collect();
            painter.add(Shape::line(pts, Stroke::new(1.0, with_alpha(colors[ch], 0.8))));
        }
    }
    let modded = modulated(p, mods);
    if modded != settings {
        let pts: Vec<Pos2> = xs
            .iter()
            .zip(&freqs)
            .map(|(&x, &f)| {
                let r = FilterBank::response(&modded, routing, f, sr);
                pos2(x, c.y(to_db(0.5 * (r[0] + r[1]))))
            })
            .collect();
        painter.add(Shape::line(pts, Stroke::new(1.0, with_alpha(CURVE, 0.75))));
        ui.ctx().request_repaint();
    }
    let pts: Vec<Pos2> = xs.iter().zip(&mean).map(|(&x, &v)| pos2(x, c.y(v))).collect();
    painter.add(Shape::line(pts, Stroke::new(2.2, CURVE)));

    // Dots
    for &(i, pos) in &dots {
        let on = p.filters[i].enabled.value();
        let color = theme::item_color(i);
        let r = if st.sel[i] || st.hover == Some(i) { DOT + 1.5 } else { DOT };
        if on {
            painter.circle_filled(pos, r, color);
        } else {
            painter.circle_filled(pos, r, theme::DISPLAY_BG);
            painter.circle_stroke(pos, r, Stroke::new(1.5, color));
        }
        if st.sel[i] {
            painter.circle_stroke(pos, r + 2.5, Stroke::new(1.4, theme::TEXT));
        }
        painter.text(pos, Align2::CENTER_CENTER, (i + 1).to_string(), FontId::proportional(9.0), if on { Color32::BLACK } else { theme::TEXT_DIM });
        mods.target(ui, &format!("ffreq_{}", i + 1), Rect::from_center_size(pos, vec2(16.0, 16.0)));
    }
    if dots.is_empty() {
        painter.text(pos2(plot.center().x, plot.top() + 34.0), Align2::CENTER_CENTER, "Drag the yellow line or double-click to add a filter", FontId::proportional(11.5), with_alpha(theme::TEXT, 0.5));
    }
    if let Some(Drag::Marquee { origin, current, .. }) = &st.drag {
        let r = Rect::from_two_pos(*origin, *current);
        painter.rect_filled(r, 0.0, with_alpha(theme::ACTIVE, 0.12));
        painter.rect_stroke(r, 0.0, Stroke::new(1.0, theme::ACTIVE), StrokeKind::Inside);
    }

    // Routing, and the frequency under the mouse
    let rr = Rect::from_min_size(pos2(plot.left() + 4.0, plot.top() + 3.0), vec2(84.0, 16.0));
    let routing_resp = ui.interact(rr, Id::unique("refrain_routing"), Sense::click()).on_hover_text("Filter routing: Serial, Parallel, or Per Channel (odd filters left/mid, even right/side)");
    painter.rect_filled(rr, CornerRadius::same(3), if routing_resp.hovered() { theme::PANEL_HI } else { theme::PANEL });
    painter.text(rr.center(), Align2::CENTER_CENTER, RoutingParam::variants()[p.routing.value().to_index()], FontId::proportional(10.0), theme::TEXT);
    if routing_resp.clicked() {
        let next = match p.routing.value() {
            RoutingParam::Serial => RoutingParam::Parallel,
            RoutingParam::Parallel => RoutingParam::PerChannel,
            RoutingParam::PerChannel => RoutingParam::Serial,
        };
        set_param(setter, &p.routing, next);
    }
    if let Some(q) = bg.hover_pos().filter(|_| !blocked) {
        let text = format!("{}  {:+.1} dB", units::format_freq(c.freq(q.x) as f64), c.db(q.y));
        painter.text(pos2(full.right() - 6.0, scale_rect.center().y), Align2::RIGHT_CENTER, text, FontId::proportional(10.0), theme::TEXT);
    }

    for i in 0..MAX_FILTERS {
        let u = p.filters[i].used.value();
        if u {
            st.reserved[i] = false;
        } else if st.prev_used[i] {
            st.sel[i] = false;
        }
        st.prev_used[i] = u;
    }
}

fn create(setter: &ParamSetter, p: &RefrainParams, st: &mut FilterView, ty: FilterTypeParam, freq: f32, gain: f32) -> Option<usize> {
    let i = (0..MAX_FILTERS).find(|&i| !p.filters[i].used.value() && !st.reserved[i])?;
    st.reserved[i] = true;
    let f = &p.filters[i];
    set_param(setter, &f.enabled, true);
    set_param(setter, &f.ty, ty);
    set_param(setter, &f.freq, freq.clamp(MIN_FREQ, MAX_FREQ));
    set_param(setter, &f.gain, if matches!(ty, FilterTypeParam::Bell | FilterTypeParam::LowShelf | FilterTypeParam::HighShelf) { gain.clamp(-24.0, 24.0) } else { 0.0 });
    set_param(setter, &f.q, std::f32::consts::FRAC_1_SQRT_2);
    set_param(setter, &f.slope, SlopeParam::S12);
    set_param(setter, &f.pan, 0.0);
    set_param(setter, &f.used, true);
    Some(i)
}

fn begin(setter: &ParamSetter, p: &RefrainParams, st: &mut FilterView, origin: Pos2, fresh: Option<(usize, f32, f32)>) {
    let starts: Vec<(usize, f32, f32, f32, f32)> = st
        .selection()
        .into_iter()
        .map(|i| {
            let f = &p.filters[i];
            match fresh {
                Some((j, freq, gain)) if j == i => (i, freq, gain, std::f32::consts::FRAC_1_SQRT_2, 0.0),
                _ => (i, f.freq.value(), f.gain.value(), f.q.value(), f.pan.value()),
            }
        })
        .collect();
    for &(i, ..) in &starts {
        let f = &p.filters[i];
        for prm in [&f.freq, &f.gain, &f.q, &f.pan] {
            setter.begin_set_parameter(prm);
        }
    }
    st.drag = Some(Drag::Filters { starts, origin, axis: None });
}

fn cycle_type(setter: &ParamSetter, f: &FilterParams) {
    let all = FilterTypeParam::ALL;
    set_param(setter, &f.ty, all[(f.ty.value().to_index() + 1) % all.len()]);
}

fn cycle_slope(setter: &ParamSetter, f: &FilterParams) {
    let list: &[SlopeParam] = if f.ty.value() == FilterTypeParam::BandPass { &SlopeParam::BAND } else { &SlopeParam::ALL };
    let k = list.iter().position(|s| *s == f.slope.value()).map_or(0, |k| (k + 1) % list.len());
    set_param(setter, &f.slope, list[k]);
}

#[allow(clippy::too_many_arguments)]
fn handle(ui: &mut Ui, setter: &ParamSetter, p: &RefrainParams, st: &mut FilterView, c: &Coords, xs: &[f32], mean: &[f32], bg: &egui::Response, dots: &[(usize, egui::Response)], blocked: bool) {
    let mods = ui.input(|i| i.modifiers);
    let col = |x: f32| xs.iter().position(|&v| v >= x).unwrap_or(xs.len() - 1);
    let near_curve = |q: Pos2| (c.y(mean[col(q.x)]) - q.y).abs() <= CURVE_HIT;
    let edge = |x: f32| {
        let t = (x - c.rect.left()) / c.rect.width();
        if t < 0.08 {
            Some(false)
        } else if t > 0.92 {
            Some(true)
        } else {
            None
        }
    };
    if blocked {
        return;
    }
    // Dots: select, drag, the modifier clicks, the menu
    for (i, r) in dots {
        let i = *i;
        let f = &p.filters[i];
        if r.clicked() {
            if mods.alt && mods.command {
                cycle_type(setter, f);
            } else if mods.alt && mods.shift {
                cycle_slope(setter, f);
            } else if mods.alt {
                set_param(setter, &f.enabled, !f.enabled.value());
            } else if mods.command {
                st.sel[i] = !st.sel[i];
            } else if mods.shift {
                let last = st.sel.iter().rposition(|&s| s).unwrap_or(i);
                for k in last.min(i)..=last.max(i) {
                    if p.filters[k].used.value() {
                        st.sel[k] = true;
                    }
                }
            } else {
                st.sel = [false; MAX_FILTERS];
                st.sel[i] = true;
            }
        }
        if r.drag_started() {
            if !st.sel[i] {
                if !(mods.shift || mods.command) {
                    st.sel = [false; MAX_FILTERS];
                }
                st.sel[i] = true;
            }
            begin(setter, p, st, r.interact_pointer_pos().unwrap_or_default(), None);
        }
        if r.secondary_clicked() {
            st.context = Some(i);
            if !st.sel[i] {
                st.sel = [false; MAX_FILTERS];
                st.sel[i] = true;
            }
        }
        r.context_menu(|ui| context_menu(ui, setter, p, st));
    }
    // Background: create by dragging the curve, rectangle selection, double-click
    if bg.drag_started() && st.drag.is_none() {
        let origin = ui.input(|i| i.pointer.press_origin()).unwrap_or(c.rect.center());
        let freq = c.freq(origin.x);
        if near_curve(origin) {
            let ty = match edge(origin.x) {
                Some(false) => FilterTypeParam::LowShelf,
                Some(true) => FilterTypeParam::HighShelf,
                None => FilterTypeParam::Bell,
            };
            if let Some(i) = create(setter, p, st, ty, freq, 0.0) {
                st.sel = [false; MAX_FILTERS];
                st.sel[i] = true;
                begin(setter, p, st, origin, Some((i, freq, 0.0)));
            }
        } else {
            st.drag = Some(Drag::Marquee { origin, current: origin, additive: mods.command || mods.shift, before: st.sel });
        }
    }
    let create_at = |st: &mut FilterView, q: Pos2| {
        let freq = c.freq(q.x);
        let ty = if q.y > c.rect.bottom() - c.rect.height() * 0.15 {
            FilterTypeParam::Notch
        } else {
            match edge(q.x) {
                Some(false) => FilterTypeParam::HighPass,
                Some(true) => FilterTypeParam::LowPass,
                None => FilterTypeParam::Bell,
            }
        };
        if let Some(i) = create(setter, p, st, ty, freq, c.db(q.y)) {
            st.sel = [false; MAX_FILTERS];
            st.sel[i] = true;
        }
    };
    if bg.double_clicked() && st.hover.is_none() {
        if let Some(q) = bg.interact_pointer_pos() {
            create_at(st, q);
        }
    } else if bg.clicked() && st.hover.is_none() {
        if mods.command {
            if let Some(q) = bg.interact_pointer_pos() {
                create_at(st, q);
            }
        } else {
            st.sel = [false; MAX_FILTERS];
        }
    }
    if bg.secondary_clicked() && st.hover.is_none() {
        st.context = None;
    }
    bg.context_menu(|ui| context_menu(ui, setter, p, st));

    let pointer = ui.input(|i| i.pointer.interact_pos());
    match (&mut st.drag, pointer) {
        (Some(Drag::Filters { starts, origin, axis }), Some(q)) => {
            let fine = if mods.shift { 0.15 } else { 1.0 };
            let mut d = (q - *origin) * fine;
            if mods.alt || mods.command {
                if axis.is_none() && d.length() > 4.0 {
                    *axis = Some(d.x.abs() > d.y.abs());
                }
                match axis {
                    Some(true) => d.y = 0.0,
                    Some(false) => d.x = 0.0,
                    None => d = vec2(0.0, 0.0),
                }
            }
            for &(i, f0, g0, q0, p0) in starts.iter() {
                let f = &p.filters[i];
                if mods.command {
                    // Ctrl: horizontal pans, vertical changes Q
                    if d.x != 0.0 {
                        setter.set_parameter(&f.pan, (p0 + d.x * 0.008).clamp(-1.0, 1.0));
                    }
                    if d.y != 0.0 {
                        setter.set_parameter(&f.q, (q0 * 2f32.powf(-d.y / 60.0)).clamp(MIN_Q, MAX_Q));
                    }
                    continue;
                }
                setter.set_parameter(&f.freq, (f0 * 2f32.powf(d.x * c.oct_per_px())).clamp(MIN_FREQ, MAX_FREQ));
                if f.ty.value().ty().has_gain() {
                    setter.set_parameter(&f.gain, (g0 - d.y * c.db_per_px()).clamp(-24.0, 24.0));
                } else if d.y != 0.0 {
                    // Cut, band and notch filters: vertical is the resonance
                    setter.set_parameter(&f.q, (q0 * 2f32.powf(-d.y / 50.0)).clamp(MIN_Q, MAX_Q));
                }
            }
        }
        (Some(Drag::Marquee { origin, current, additive, before }), Some(q)) => {
            *current = q;
            let r = Rect::from_two_pos(*origin, q);
            let mut sel = if *additive { *before } else { [false; MAX_FILTERS] };
            for (i, resp) in dots {
                if r.contains(resp.rect.center()) {
                    sel[*i] = true;
                }
            }
            st.sel = sel;
        }
        _ => {}
    }
    if !ui.input(|i| i.pointer.primary_down()) {
        if let Some(Drag::Filters { starts, .. }) = st.drag.take() {
            for (i, ..) in starts {
                let f = &p.filters[i];
                for prm in [&f.freq, &f.gain, &f.q, &f.pan] {
                    setter.end_set_parameter(prm);
                }
            }
        } else if matches!(st.drag, Some(Drag::Marquee { .. })) {
            st.drag = None;
        }
    }

    // Mouse wheel: slope of cut filters, Q of the others; Ctrl: gain
    let scroll = ui.input(|i| i.smooth_scroll_delta.y + i.smooth_scroll_delta.x);
    if scroll.abs() > 0.0 && (bg.hovered() || st.hover.is_some()) {
        let targets = match st.hover {
            Some(h) if st.sel[h] => st.selection(),
            Some(h) => vec![h],
            None => st.selection(),
        };
        let fine = if mods.shift { 0.2 } else { 1.0 };
        for i in targets {
            let f = &p.filters[i];
            let ty = f.ty.value();
            if mods.command {
                set_param(setter, &f.gain, (f.gain.value() + scroll * fine * 0.02).clamp(-24.0, 24.0));
            } else if matches!(ty, FilterTypeParam::LowPass | FilterTypeParam::HighPass | FilterTypeParam::BandPass) && !mods.alt {
                let step_id = Id::unique(("refrain_wheel", i));
                let acc: f32 = ui.data(|d| d.get_temp(step_id).unwrap_or(0.0)) + scroll;
                if acc.abs() > 40.0 {
                    let list: &[SlopeParam] = if ty == FilterTypeParam::BandPass { &SlopeParam::BAND } else { &SlopeParam::ALL };
                    let k = list.iter().position(|s| *s == f.slope.value()).unwrap_or(0) as i32 + acc.signum() as i32;
                    set_param(setter, &f.slope, list[k.clamp(0, list.len() as i32 - 1) as usize]);
                    ui.data_mut(|d| d.insert_temp(step_id, 0.0f32));
                } else {
                    ui.data_mut(|d| d.insert_temp(step_id, acc));
                }
            } else {
                set_param(setter, &f.q, (f.q.value() * 2f32.powf(scroll * fine * 0.004)).clamp(MIN_Q, MAX_Q));
            }
        }
    }

    if !ui.ctx().egui_wants_keyboard_input() && ui.rect_contains_pointer(c.rect) {
        let (del, all, esc) = ui.input(|i| (i.key_pressed(Key::Delete) || i.key_pressed(Key::Backspace), i.modifiers.command && i.key_pressed(Key::A), i.key_pressed(Key::Escape)));
        if del {
            for i in st.selection() {
                set_param(setter, &p.filters[i].used, false);
            }
            st.sel = [false; MAX_FILTERS];
        }
        if all {
            for (i, _) in dots {
                st.sel[*i] = true;
            }
        }
        if esc {
            st.sel = [false; MAX_FILTERS];
        }
    }
}

fn context_menu(ui: &mut Ui, setter: &ParamSetter, p: &RefrainParams, st: &mut FilterView) {
    let Some(i) = st.context else {
        if ui.button("Delete All Filters").clicked() {
            for f in &p.filters {
                set_param(setter, &f.used, false);
            }
            st.sel = [false; MAX_FILTERS];
            ui.close();
        }
        return;
    };
    let targets = st.selection();
    let f = &p.filters[i];
    ui.label(RichText::new(format!("Filter {}", i + 1)).strong().color(theme::item_color(i)));
    ui.separator();
    ui.menu_button("Shape", |ui| {
        for t in FilterTypeParam::ALL {
            if ui.selectable_label(f.ty.value() == t, t.name()).clicked() {
                for &k in &targets {
                    set_param(setter, &p.filters[k].ty, t);
                }
                ui.close();
            }
        }
    });
    if f.ty.value().ty().is_creative() {
        ui.menu_button("Style", |ui| {
            for s in StyleParam::ALL {
                if ui.selectable_label(f.style.value() == s, s.name()).on_hover_text(s.description()).clicked() {
                    for &k in &targets {
                        set_param(setter, &p.filters[k].style, s);
                    }
                    ui.close();
                }
            }
        });
        ui.menu_button("Slope", |ui| {
            let list: &[SlopeParam] = if f.ty.value() == FilterTypeParam::BandPass { &SlopeParam::BAND } else { &SlopeParam::ALL };
            for s in list {
                if ui.selectable_label(f.slope.value() == *s, s.name()).clicked() {
                    for &k in &targets {
                        set_param(setter, &p.filters[k].slope, *s);
                    }
                    ui.close();
                }
            }
        });
    }
    if ui.button("Reset Panning").clicked() {
        for &k in &targets {
            set_param(setter, &p.filters[k].pan, 0.0);
        }
        ui.close();
    }
    if ui.button("Enable / Disable").clicked() {
        for &k in &targets {
            set_param(setter, &p.filters[k].enabled, !p.filters[k].enabled.value());
        }
        ui.close();
    }
    if ui.button("Delete").clicked() {
        for &k in &targets {
            set_param(setter, &p.filters[k].used, false);
        }
        st.sel = [false; MAX_FILTERS];
        ui.close();
    }
}

/// The parameter value display next to the filter under the mouse.
fn show_label(ui: &mut Ui, setter: &ParamSetter, p: &RefrainParams, st: &mut FilterView, mods: &mut ModUi, dots: &[(usize, Pos2)]) {
    let pointer = ui.input(|i| i.pointer.hover_pos());
    let keep = match (st.label, pointer) {
        (Some((_, r)), Some(q)) => r.expand(8.0).contains(q),
        _ => false,
    };
    let Some(i) = st.hover.or(if keep { st.label.map(|l| l.0) } else { None }) else {
        st.label = None;
        return;
    };
    let Some(&(_, pos)) = dots.iter().find(|d| d.0 == i) else {
        st.label = None;
        return;
    };
    let f = &p.filters[i];
    let color = theme::item_color(i);
    let ty = f.ty.value();
    let area = egui::Area::new(Id::unique("refrain_filter_label"))
        .fixed_pos(pos + vec2(14.0, -64.0))
        .order(egui::Order::Foreground)
        .constrain(true)
        .show(ui.ctx(), |ui| {
            egui::Frame::new()
                .fill(with_alpha(theme::PANEL, 0.96))
                .stroke(Stroke::new(1.0, with_alpha(color, 0.6)))
                .corner_radius(CornerRadius::same(5))
                .inner_margin(egui::Margin::symmetric(8, 5))
                .show(ui, |ui| {
                    ui.spacing_mut().item_spacing = vec2(6.0, 3.0);
                    ui.horizontal(|ui| {
                        let on = f.enabled.value();
                        if ui.add(egui::Button::new(if on { "On" } else { "Off" }).small()).on_hover_text("Enable or bypass").clicked() {
                            set_param(setter, &f.enabled, !on);
                        }
                        ui.label(RichText::new(format!("Filter {}", i + 1)).color(color).size(11.0));
                        egui::ComboBox::from_id_salt(("fl_type", i)).width(78.0).selected_text(ty.name()).show_ui(ui, |ui| {
                            for t in FilterTypeParam::ALL {
                                if ui.selectable_label(ty == t, t.name()).clicked() {
                                    set_param(setter, &f.ty, t);
                                }
                            }
                        });
                        if ty.ty().is_creative() {
                            egui::ComboBox::from_id_salt(("fl_style", i)).width(66.0).selected_text(f.style.value().name()).show_ui(ui, |ui| {
                                for s in StyleParam::ALL {
                                    if ui.selectable_label(f.style.value() == s, s.name()).on_hover_text(s.description()).clicked() {
                                        set_param(setter, &f.style, s);
                                    }
                                }
                            });
                            let list: &[SlopeParam] = if ty == FilterTypeParam::BandPass { &SlopeParam::BAND } else { &SlopeParam::ALL };
                            egui::ComboBox::from_id_salt(("fl_slope", i)).width(70.0).selected_text(f.slope.value().name()).show_ui(ui, |ui| {
                                for s in list {
                                    if ui.selectable_label(f.slope.value() == *s, s.name()).clicked() {
                                        set_param(setter, &f.slope, *s);
                                    }
                                }
                            });
                        }
                        if ui.add(egui::Button::new("x").small()).on_hover_text("Delete").clicked() {
                            set_param(setter, &f.used, false);
                            st.sel[i] = false;
                        }
                    });
                    ui.horizontal(|ui| {
                        let line = |ui: &mut Ui, text: String| ui.add(egui::Label::new(RichText::new(text).size(11.0)).sense(Sense::click()));
                        let n = i + 1;
                        let r = line(ui, units::format_freq(f.freq.value() as f64)).on_hover_text("Double-click to type (100, 2k, A4, C#2+13)");
                        craft_gui::knob::value_entry(ui, &r, &[&f.freq], setter);
                        mods.target(ui, &format!("ffreq_{n}"), r.rect);
                        if ty.ty().has_gain() {
                            let r = line(ui, format!("{:+.1} dB", f.gain.value()));
                            craft_gui::knob::value_entry(ui, &r, &[&f.gain], setter);
                            mods.target(ui, &format!("fgain_{n}"), r.rect);
                        }
                        let r = line(ui, format!("Q {:.2}", f.q.value()));
                        craft_gui::knob::value_entry(ui, &r, &[&f.q], setter);
                        mods.target(ui, &format!("fq_{n}"), r.rect);
                        let r = line(ui, format!("Pan {}", f.pan));
                        craft_gui::knob::value_entry(ui, &r, &[&f.pan], setter);
                        mods.target(ui, &format!("fpan_{n}"), r.rect);
                    });
                });
        });
    st.label = Some((i, area.response.rect));
}
