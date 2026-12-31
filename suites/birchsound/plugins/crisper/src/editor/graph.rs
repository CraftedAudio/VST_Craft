//! The graph: the depth curve with its five nodes, the live changes around the center line, and
//! the spectrum behind them. The panel of the selected node sits at the bottom.

use super::tip;
use crate::global::{on, GLOBAL};
use crate::params::{CrisperParams, NodeShape, Slope, View, MAX_FREQ, MAX_NODE_DEPTH, MIN_FREQ};
use crate::Shared;
use birchsound_dsp::curve::{DepthCurve, NODES};
use birchsound_dsp::grid::{band_at, band_hz, sample, Bands, BANDS};
use birchsound_kit::theme::{self, with_alpha};
use birchsound_kit::widgets::{self, fill, Knob};
use egui::{pos2, vec2, Align2, Color32, FontId, Pos2, Rect, Sense, Shape, Stroke, StrokeKind, Ui, Vec2};
use nice_plug::context::gui::GuiContext;
use nice_plug::prelude::*;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

const RANGES: [f32; 5] = [3.0, 6.0, 12.0, 24.0, 40.0];
/// The depth curve's scale, from the center line to the top.
const CURVE_DB: f32 = 18.0;
const PANEL: Vec2 = vec2(520.0, 92.0);
/// Low Cut, three bands, High Cut.
const COUNT: usize = 5;
const NAMES: [&str; COUNT] = ["Low Cut", "Band 1", "Band 2", "Band 3", "High Cut"];
const LABELS: [&str; COUNT] = ["L", "1", "2", "3", "H"];
const COLORS: [Color32; COUNT] = [theme::MUTED, theme::NODES[0], theme::NODES[1], theme::NODES[6], theme::MUTED];

/// The parameters of a node. The outer two are filters: they have a slope, but no depth or Q.
struct Controls<'a> {
    on: &'a BoolParam,
    freq: &'a FloatParam,
    band: Option<&'a crate::params::BandParams>,
    slope: Option<&'a EnumParam<Slope>>,
}

fn controls(p: &CrisperParams, i: usize) -> Controls<'_> {
    match i {
        0 | 4 => {
            let c = if i == 0 { &p.low_cut } else { &p.high_cut };
            Controls { on: &c.on, freq: &c.freq, band: None, slope: Some(&c.slope) }
        }
        _ => {
            let b = &p.bands[i - 1];
            Controls { on: &b.on, freq: &b.freq, band: Some(b), slope: None }
        }
    }
}

/// Node values the editor just set. The host reports them back with its next audio block; the
/// graph draws these meanwhile, so nodes follow the mouse.
#[derive(Clone, Copy)]
struct Live {
    freq: f32,
    depth: f32,
    q: f32,
    at: Instant,
}

struct Drag {
    node: usize,
    start: Live,
    moved: Vec2,
    last: Pos2,
}

pub struct Graph {
    selected: Option<usize>,
    live: [Option<Live>; COUNT],
    drag: Option<Drag>,
    curve: DepthCurve,
    curve_rate: f32,
    gains: [Bands; 2],
    /// Before and after the processing.
    levels: [Bands; 2],
    /// The node listened to with the Listen button.
    listening: Option<usize>,
    refresh: Option<Instant>,
}

#[derive(Clone, Copy)]
struct Coords {
    rect: Rect,
    range: f32,
}

impl Coords {
    fn x(&self, hz: f32) -> f32 {
        self.rect.left() + (hz / MIN_FREQ).ln() / (MAX_FREQ / MIN_FREQ).ln() * self.rect.width()
    }

    fn hz(&self, x: f32) -> f32 {
        MIN_FREQ * (MAX_FREQ / MIN_FREQ).powf(((x - self.rect.left()) / self.rect.width()).clamp(0.0, 1.0))
    }

    fn center(&self) -> f32 {
        self.rect.center().y
    }

    fn curve_y(&self, db: f32) -> f32 {
        self.center() - db / CURVE_DB * self.rect.height() * 0.5
    }

    fn curve_db(&self, up: f32) -> f32 {
        up / (self.rect.height() * 0.5) * CURVE_DB
    }

    fn gain_y(&self, db: f32) -> f32 {
        self.center() - (db / self.range).clamp(-1.0, 1.0) * self.rect.height() * 0.5
    }

    fn level_y(&self, db: f32) -> f32 {
        self.rect.top() + (-(db + 6.0) / 90.0).clamp(0.0, 1.0) * self.rect.height()
    }
}

impl Graph {
    pub fn new(shared: &Shared) -> Self {
        let rate = shared.sample_rate.load(Ordering::Relaxed);
        // Debug builds: `FP_SELECT=<1 to 5>` opens with that node selected (screenshots)
        let selected = std::env::var("FP_SELECT").ok().filter(|_| cfg!(debug_assertions)).and_then(|v| v.parse::<usize>().ok());
        Self {
            selected: selected.filter(|i| (1..=COUNT).contains(i)).map(|i| i - 1),
            live: [None; COUNT],
            drag: None,
            curve: DepthCurve::new(rate as f64),
            curve_rate: rate,
            gains: [[0.0; BANDS]; 2],
            levels: [[-160.0; BANDS]; 2],
            listening: None,
            refresh: None,
        }
    }

    pub fn closed(&mut self) {
        self.listening = None;
        self.drag = None;
    }

    /// All parameters are about to change (preset, undo, A/B).
    pub fn refresh(&mut self) {
        self.live = [None; COUNT];
        self.refresh = Some(Instant::now());
    }

    pub fn animating(&self) -> bool {
        self.drag.is_some()
            || self.live.iter().any(Option::is_some)
            || self.refresh.is_some_and(|t| t.elapsed() < Duration::from_millis(300))
            || self.levels[0].iter().any(|l| *l > -96.0)
            || self.gains.iter().flatten().any(|g| g.abs() > 0.01)
    }

    fn value(&self, p: &CrisperParams, i: usize) -> Live {
        self.live[i].unwrap_or_else(|| {
            let c = controls(p, i);
            Live { freq: c.freq.value(), depth: c.band.map_or(0.0, |b| b.depth.value()), q: c.band.map_or(1.0, |b| b.q.value()), at: Instant::now() }
        })
    }

    /// Drops held values once the host has caught up.
    fn expire(&mut self, p: &CrisperParams) {
        for i in 0..COUNT {
            let Some(l) = self.live[i] else { continue };
            let c = controls(p, i);
            let same = (l.freq / c.freq.value() - 1.0).abs() < 1e-3 && c.band.is_none_or(|b| (l.depth - b.depth.value()).abs() < 0.06 && (l.q / b.q.value() - 1.0).abs() < 2e-2);
            if self.drag.is_none() && (same || l.at.elapsed() > Duration::from_millis(400)) {
                self.live[i] = None;
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn show(&mut self, ui: &mut Ui, rect: Rect, gui: &GuiContext, p: &CrisperParams, shared: &Shared, view: &mut View, overlay: Option<Rect>, dt: f32, s: f32) {
        self.expire(p);
        let setter = &gui.param_setter();
        let c = Coords { rect: Rect::from_min_max(rect.min + vec2(0.0, 18.0 * s), rect.max), range: view.range };
        let resp = ui.interact(c.rect, ui.scope_id().with("graph"), Sense::click_and_drag());

        let nodes: [(Live, Pos2); COUNT] = std::array::from_fn(|i| {
            let v = self.value(p, i);
            (v, pos2(c.x(v.freq), c.curve_y(v.depth)))
        });
        let near = |at: Pos2| {
            let distances = nodes.iter().map(|(_, pos)| pos.distance(at)).enumerate();
            distances.filter(|(_, d)| *d < 13.0 * s).min_by(|a, b| a.1.total_cmp(&b.1)).map(|v| v.0)
        };
        let pointer = resp.hover_pos().filter(|at| !overlay.is_some_and(|o| o.contains(*at)));
        let hovered = pointer.and_then(near);
        self.input(ui, &resp, setter, p, &c, &nodes, hovered, &near, s);

        // Listening: the Listen button, or while dragging
        let alt = ui.input(|i| i.modifiers.alt);
        let dragged = self.drag.as_ref().filter(|_| alt || on(&GLOBAL.listen_on_drag)).map(|d| d.node);
        shared.listen.store(dragged.or(self.listening).map_or(-1, |i| i as i32), Ordering::Relaxed);

        // The depth curve, from the values on screen
        let rate = shared.sample_rate.load(Ordering::Relaxed);
        if rate != self.curve_rate {
            self.curve_rate = rate;
            self.curve = DepthCurve::new(rate as f64);
        }
        let mut now = p.nodes();
        for (i, n) in now[..COUNT].iter_mut().enumerate() {
            let v = self.value(p, i);
            n.freq = v.freq;
            if (1..COUNT - 1).contains(&i) {
                (n.depth, n.q) = (v.depth, v.q);
            }
        }
        debug_assert!(COUNT <= NODES);
        self.curve.update(&now);

        self.follow(shared, p, dt);
        self.paint(ui, &c, p, view, &nodes, hovered, s);
        if let Some(at) = pointer.filter(|_| on(&GLOBAL.frequency_at_cursor)) {
            let text = craft_dsp::units::format_freq(c.hz(at.x) as f64);
            ui.painter().text(at + vec2(12.0, -10.0) * s, Align2::LEFT_BOTTOM, text, FontId::proportional(12.0 * s), theme::TEXT);
        }

        // Corner controls, then the node panel on top
        let corner = |x: f32, w: f32| Rect::from_min_size(pos2(c.rect.right() - (x + w) * s, c.rect.top() + 6.0 * s), vec2(w, 20.0) * s);
        let range = widgets::menu_button(ui, corner(6.0, 66.0), "range", &format!("\u{b1}{:.0} dB", view.range), true, s);
        egui::Popup::menu(&range).show(|ui| {
            for r in RANGES {
                if ui.selectable_label(view.range == r, format!("\u{b1}{r:.0} dB")).clicked() {
                    view.range = r;
                }
            }
        });
        widgets::with_tip(range, tip("Scale of the changes above and below the center line"));
        let spectrum = widgets::button(ui, corner(77.0, 64.0), "spectrum", "Spectrum", view.spectrum, true, theme::LEAF_TEXT, s);
        if widgets::with_tip(spectrum, tip("Show the spectrum: filled before, line after the processing")).clicked() {
            view.spectrum = !view.spectrum;
        }
        if let Some(i) = self.selected {
            self.panel(ui, &c, setter, p, i, s);
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn input(&mut self, ui: &Ui, resp: &egui::Response, setter: &ParamSetter, p: &CrisperParams, c: &Coords, nodes: &[(Live, Pos2); COUNT], hovered: Option<usize>, near: &dyn Fn(Pos2) -> Option<usize>, s: f32) {
        let (mods, latest, press, down) = ui.input(|i| (i.modifiers, i.pointer.latest_pos(), i.pointer.press_origin(), i.pointer.primary_down()));
        if let (true, Some(i)) = (resp.double_clicked(), hovered) {
            let on = controls(p, i).on;
            widgets::set(setter, on, !on.value());
        } else if resp.clicked() {
            self.selected = hovered;
            if self.listening.is_some() {
                self.listening = hovered;
            }
        }

        if resp.drag_started_by(egui::PointerButton::Primary) {
            if let Some((from, node)) = press.and_then(|from| near(from).map(|i| (from, i))) {
                self.selected = Some(node);
                let n = controls(p, node);
                setter.begin_set_parameter(n.freq);
                if let Some(b) = n.band {
                    setter.begin_set_parameter(&b.depth);
                    setter.begin_set_parameter(&b.q);
                }
                // Moving a filter that is off means wanting it
                if n.band.is_none() && !n.on.value() {
                    widgets::set(setter, n.on, true);
                }
                self.drag = Some(Drag { node, start: nodes[node].0, moved: Vec2::ZERO, last: from });
            }
        }
        if let (Some(d), Some(at)) = (&mut self.drag, latest) {
            // Vertical movement goes to Q while Ctrl/Cmd is held, so it is tracked per frame
            let step = (at - d.last) * if mods.shift { 0.15 } else { 1.0 };
            d.last = at;
            d.moved.x += step.x;
            if !mods.command {
                d.moved.y += step.y;
            }
            let n = controls(p, d.node);
            let freq = (d.start.freq * (MAX_FREQ / MIN_FREQ).powf(d.moved.x / c.rect.width())).clamp(MIN_FREQ, MAX_FREQ);
            let mut depth = d.start.depth;
            if let Some(b) = n.band {
                if mods.command && step.y != 0.0 {
                    d.start.q = (d.start.q * (-step.y / (55.0 * s)).exp2()).clamp(0.1, 20.0);
                    setter.set_parameter(&b.q, d.start.q);
                }
                depth = (depth - c.curve_db(d.moved.y)).clamp(-MAX_NODE_DEPTH, MAX_NODE_DEPTH);
                if step != Vec2::ZERO {
                    setter.set_parameter(&b.depth, depth);
                }
            }
            if step != Vec2::ZERO {
                setter.set_parameter(n.freq, freq);
            }
            self.live[d.node] = Some(Live { freq, depth, q: d.start.q, at: Instant::now() });
        }
        if !down {
            if let Some(d) = self.drag.take() {
                let n = controls(p, d.node);
                setter.end_set_parameter(n.freq);
                if let Some(b) = n.band {
                    setter.end_set_parameter(&b.depth);
                    setter.end_set_parameter(&b.q);
                }
            }
        }

        // Wheel on a node: Q or slope
        if let Some(i) = hovered {
            let (scroll, notch) = ui.input(|input| {
                // One slope step per notch, not per frame of the smoothed scroll
                let notch = input.events.iter().map(|e| if let egui::Event::MouseWheel { delta, .. } = e { delta.y } else { 0.0 }).sum::<f32>();
                (input.smooth_scroll_delta.y, notch)
            });
            let n = controls(p, i);
            if let Some(slope) = n.slope.filter(|_| notch != 0.0) {
                let k = slope.value().to_index() as i32 + notch.signum() as i32;
                widgets::set(setter, slope, Slope::from_index(k.clamp(0, Slope::variants().len() as i32 - 1) as usize));
            }
            if let Some(b) = n.band.filter(|_| scroll != 0.0) {
                let v = self.value(p, i);
                let q = (v.q * (scroll * if mods.shift { 0.2 } else { 1.0 } / 160.0).exp2()).clamp(0.1, 20.0);
                widgets::set(setter, &b.q, q);
                self.live[i] = Some(Live { q, at: Instant::now(), ..v });
            }
        }
    }

    /// Follows the published measurements: up at once, since a change can be shorter than a video
    /// frame, and back more slowly, so that it can be seen.
    fn follow(&mut self, shared: &Shared, p: &CrisperParams, dt: f32) {
        let mix = p.mix.value() / 100.0;
        let fall = 1.0 - (-dt / 0.11).exp();
        for (shown, from) in self.gains.iter_mut().zip(&shared.gain_db) {
            for (v, from) in shown.iter_mut().zip(from) {
                // What the change amounts to with the dry sound mixed in
                let now = util::gain_to_db(1.0 - mix + mix * util::db_to_gain(from.load(Ordering::Relaxed)));
                *v = if now.abs() > v.abs() { now } else { *v + (now - *v) * fall };
            }
        }
        for (shown, from) in self.levels.iter_mut().zip(&shared.level_db) {
            for (v, from) in shown.iter_mut().zip(from) {
                let l = from.load(Ordering::Relaxed);
                *v = if l > *v { *v + (l - *v) * (dt / 0.02).min(1.0) } else { (*v - 45.0 * dt).max(l) };
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn paint(&self, ui: &Ui, c: &Coords, p: &CrisperParams, view: &View, nodes: &[(Live, Pos2); COUNT], hovered: Option<usize>, s: f32) {
        let r = c.rect;
        let small = FontId::proportional(11.0 * s);
        let marks = [(50.0, "50"), (100.0, "100"), (200.0, "200"), (500.0, "500"), (1000.0, "1k"), (2000.0, "2k"), (5000.0, "5k"), (10_000.0, "10k")];
        for (hz, text) in marks {
            ui.painter().text(pos2(c.x(hz), r.top() - 9.0 * s), Align2::CENTER_CENTER, text, small.clone(), theme::MUTED);
        }
        let painter = ui.painter_at(r);
        painter.rect_filled(r, 8.0 * s, theme::PANEL);
        let grid = Stroke::new(1.0, with_alpha(theme::BORDER, 0.6));
        for (hz, _) in marks {
            painter.vline(c.x(hz), r.y_range(), grid);
        }
        for k in [-2.0f32, -1.0, 1.0, 2.0] {
            let db = view.range * k / 3.0;
            painter.hline(r.x_range(), c.gain_y(db), grid);
            painter.text(pos2(r.right() - 6.0 * s, c.gain_y(db)), Align2::RIGHT_CENTER, format!("{:+}", (db * 10.0).round() / 10.0), small.clone(), theme::MUTED);
        }

        let line = |f: &dyn Fn(usize) -> f32| -> Vec<Pos2> { (0..BANDS).map(|b| pos2(c.x(band_hz(b)), f(b))).collect() };
        let center = line(&|_| c.center());
        if view.spectrum {
            fill(&painter, &line(&|b| c.level_y(self.levels[0][b])), &line(&|_| r.bottom()), with_alpha(theme::FOREST, 0.08));
            painter.add(Shape::line(line(&|b| c.level_y(self.levels[1][b])), Stroke::new(1.0 * s, with_alpha(theme::FOREST, 0.35))));
        }

        // The changes: boosts green, cuts brown. The second channel is a thin line when it differs
        let gains = &self.gains[0];
        fill(&painter, &line(&|b| c.gain_y(gains[b].max(0.0))), &center, with_alpha(theme::LEAF, 0.55));
        fill(&painter, &center, &line(&|b| c.gain_y(gains[b].min(0.0))), with_alpha(theme::BARK, 0.45));
        painter.hline(r.x_range(), c.center(), Stroke::new(1.0, with_alpha(theme::FOREST, 0.35)));
        if self.gains[0].iter().zip(&self.gains[1]).any(|(a, b)| (a - b).abs() > 0.15) {
            painter.add(Shape::line(line(&|b| c.gain_y(self.gains[1][b])), Stroke::new(1.4 * s, with_alpha(theme::FOREST, 0.5))));
        }

        // Where nodes work the other way, then the selected node's own curve and the depth curve
        for (i, _) in p.bands.iter().enumerate().filter(|(_, b)| b.on.value() && b.flip.value()) {
            let color = COLORS[i + 1];
            let edge = |up: bool| {
                let hz = nodes[i + 1].0.freq;
                let step = if up { 1isize } else { -1 };
                let mut k = (band_at(hz).round() as isize).clamp(0, BANDS as isize - 1);
                while (0..BANDS as isize).contains(&(k + step)) && self.curve.turn[0][(k + step) as usize] < 0.0 {
                    k += step;
                }
                c.x(band_hz(k as usize))
            };
            let area = Rect::from_min_max(pos2(edge(false), r.top()), pos2(edge(true), r.bottom()));
            painter.rect_filled(area, 0.0, with_alpha(color, 0.07));
            let text = if p.mode.value().to_index() == 0 { "boosts" } else { "cuts" };
            painter.text(pos2(area.center().x, r.top() + 34.0 * s), Align2::CENTER_CENTER, text, small.clone(), color);
        }
        if let Some(i) = self.selected {
            let own = line(&|b| c.curve_y(self.curve.shape(i)[b]).min(r.bottom() + 4.0));
            fill(&painter, &center, &own, with_alpha(COLORS[i], 0.14));
        }
        painter.add(Shape::line(line(&|b| c.curve_y(self.curve.db[0][b]).min(r.bottom() + 20.0)), Stroke::new(2.4 * s, theme::FOREST)));

        for (i, (v, at)) in nodes.iter().enumerate() {
            let n = controls(p, i);
            let (at, color, enabled) = (*at, COLORS[i], n.on.value());
            let chosen = self.selected == Some(i);
            let radius = if chosen || hovered == Some(i) { 9.0 } else { 7.5 } * s;
            if chosen {
                painter.circle_filled(at, radius + 5.0 * s, with_alpha(color, 0.25));
            }
            if enabled {
                painter.circle_filled(at, radius, color);
                painter.circle_stroke(at, radius, Stroke::new(2.0 * s, theme::PANEL));
            } else {
                painter.circle_filled(at, radius, theme::PANEL);
                painter.circle_stroke(at, radius - s, Stroke::new(2.0 * s, color));
            }
            painter.text(at, Align2::CENTER_CENTER, LABELS[i], FontId::proportional(10.5 * s), if enabled { theme::PANEL } else { color });
            if hovered == Some(i) {
                let mut text = craft_dsp::units::format_freq(v.freq as f64);
                if n.band.is_some() {
                    text += &format!("  {:+.1} dB", v.depth);
                }
                if !enabled {
                    text += "  off";
                }
                let change = sample(gains, band_at(v.freq));
                if change.abs() > 0.05 {
                    text += &format!("  {} {:.1} dB", if change > 0.0 { "boost" } else { "cut" }, change.abs());
                }
                let above = at.y > r.top() + 34.0 * s;
                let galley = painter.layout_no_wrap(text, FontId::proportional(11.5 * s), theme::CREAM);
                let anchor = if above { Align2::CENTER_BOTTOM } else { Align2::CENTER_TOP };
                let mut area = anchor.anchor_size(at + vec2(0.0, if above { -16.0 } else { 16.0 } * s), galley.size());
                area = area.translate(vec2((r.left() + 6.0 - area.left()).max(0.0) + (r.right() - 6.0 - area.right()).min(0.0), 0.0));
                painter.rect_filled(area.expand2(vec2(6.0, 3.0) * s), 4.0 * s, theme::FOREST);
                painter.galley(area.min, galley, theme::CREAM);
            }
        }
        let (most, least) = self.gains.iter().flatten().fold((0.0f32, 0.0f32), |(a, b), g| (a.max(*g), b.min(*g)));
        painter.text(r.left_top() + vec2(10.0, 8.0) * s, Align2::LEFT_TOP, format!("Boost {most:.1} dB, cut {:.1} dB", least.abs()), FontId::proportional(12.0 * s), theme::MUTED);
        painter.rect_stroke(r, 8.0 * s, Stroke::new(1.0, theme::BORDER), StrokeKind::Inside);
    }

    fn panel(&mut self, ui: &mut Ui, c: &Coords, setter: &ParamSetter, p: &CrisperParams, i: usize, s: f32) {
        let s = s.min((c.rect.width() - 12.0) / PANEL.x);
        let size = PANEL * s;
        let rect = Rect::from_min_size(pos2(c.rect.center().x - size.x * 0.5, c.rect.bottom() - size.y - 8.0 * s), size);
        // Keeps clicks on the panel from reaching the graph
        ui.interact(rect, ui.scope_id().with("node_panel"), Sense::click_and_drag());
        let color = COLORS[i];
        ui.painter().rect(rect, 9.0 * s, theme::BG, Stroke::new(1.5 * s, color), StrokeKind::Inside);
        let n = controls(p, i);
        let at = |x: f32, y: f32, w: f32, h: f32| Rect::from_min_size(rect.min + vec2(x, y) * s, vec2(w, h) * s);

        widgets::label(ui, at(10.0, 8.0, 70.0, 20.0).center(), Align2::CENTER_CENTER, NAMES[i], 13.0 * s, color);
        let on_button = widgets::button(ui, at(10.0, 33.0, 70.0, 22.0), "node_on", if n.on.value() { "On" } else { "Off" }, n.on.value(), true, theme::LEAF_TEXT, s);
        if widgets::with_tip(on_button, tip("Turn this node on or off (or double-click it in the graph)")).clicked() {
            widgets::set(setter, n.on, !n.on.value());
        }
        let listen = widgets::button(ui, at(10.0, 60.0, 70.0, 22.0), "node_listen", "Listen", self.listening == Some(i), true, theme::BARK, s);
        if widgets::with_tip(listen, tip("Hear this node's range on its own (the change there, or the sound itself: see Settings)")).clicked() {
            self.listening = if self.listening == Some(i) { None } else { Some(i) };
        }

        let knob = |x: f32| at(x, 5.0, 76.0, 83.0);
        let Some(b) = n.band else {
            Knob::new(n.freq, setter, "Freq").scale(s).show_at(ui, knob(110.0));
            if let Some(slope) = n.slope {
                Knob::new(slope, setter, "Slope").scale(s).show_at(ui, knob(196.0));
            }
            let text = if i == 0 { "Ignores everything below" } else { "Ignores everything above" };
            widgets::label(ui, at(290.0, 0.0, 220.0, 92.0).left_center(), Align2::LEFT_CENTER, text, 12.0 * s, theme::MUTED);
            return;
        };
        for (k, shape) in NodeShape::ALL.into_iter().enumerate() {
            let cell = at(92.0 + (k % 2) as f32 * 35.0, 14.0 + (k / 2) as f32 * 33.0, 32.0, 30.0);
            let resp = ui.interact(cell, ui.scope_id().with(("shape", k)), Sense::click());
            let on = b.shape.value() == shape;
            let bg = if on { theme::FOREST } else if resp.hovered() { theme::mix(theme::PANEL_HI, theme::LEAF, 0.3) } else { theme::PANEL_HI };
            ui.painter().rect_filled(cell, 5.0 * s, bg);
            shape_icon(ui.painter(), cell.shrink(6.5 * s), shape, Stroke::new(2.0 * s, if on { theme::CREAM } else { theme::TEXT }));
            if widgets::with_tip(resp, tip(shape.name())).clicked() {
                widgets::set(setter, &b.shape, shape);
            }
        }
        Knob::new(&b.freq, setter, "Freq").scale(s).show_at(ui, knob(172.0));
        Knob::new(&b.depth, setter, "Depth").scale(s).bipolar().tip(tip("Raises or lowers how strongly this range is processed")).show_at(ui, knob(251.0));
        Knob::new(&b.q, setter, "Q").scale(s).show_at(ui, knob(330.0));
        let cutting = p.mode.value().to_index() == 0;
        widgets::label(ui, at(414.0, 12.0, 96.0, 14.0).center(), Align2::CENTER_CENTER, "In this range", 11.0 * s, theme::MUTED);
        let usual = if cutting { "Cut" } else { "Boost" };
        let other = if cutting { "Boost" } else { "Cut" };
        let flip = b.flip.value();
        let tips = ["Works like the Cut / Boost switch", "Does the opposite of the Cut / Boost switch in this node's range"];
        let tips = on(&GLOBAL.tooltips).then_some(&tips[..]);
        if let Some(k) = widgets::segmented(ui, at(414.0, 32.0, 96.0, 24.0), "flip", &[usual, other], tips, flip as usize, s) {
            widgets::set(setter, &b.flip, k == 1);
        }
    }
}

/// A small drawing of what a shape does to the curve.
fn shape_icon(painter: &egui::Painter, r: Rect, shape: NodeShape, stroke: Stroke) {
    let f = |x: f32| -> f32 {
        let step = |x: f32, w: f32| 1.0 / (1.0 + (-x / w).exp());
        match shape {
            NodeShape::LowShelf => 0.25 + 0.6 * step(0.5 - x, 0.07),
            NodeShape::HighShelf => 0.25 + 0.6 * step(x - 0.5, 0.07),
            NodeShape::Bell => 0.15 + 0.8 * (-((x - 0.5) / 0.17).powi(2)).exp(),
            NodeShape::Tilt => 0.1 + 0.8 * x,
        }
    };
    let points = (0..=24)
        .map(|k| {
            let x = k as f32 / 24.0;
            pos2(r.left() + x * r.width(), r.bottom() - f(x) * r.height())
        })
        .collect();
    painter.add(Shape::line(points, stroke));
}
