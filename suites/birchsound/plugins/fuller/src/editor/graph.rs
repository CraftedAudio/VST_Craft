//! The processing graph: the live correction around the center line, the spectrum and its trend
//! behind it, and handles for the processing range and the output filters.

use super::pads::COLORS;
use super::tip;
use crate::params::{limit, FullerParams, View};
use crate::Shared;
use birchsound_dsp::balance::{octaves, squash, strength, tone_curve, HIGHEST_HZ, LOWEST_HZ, MAX_DB};
use birchsound_dsp::grid::{band_hz, Bands, BANDS};
use birchsound_kit::theme::{self, with_alpha};
use birchsound_kit::widgets::{self, fill};
use egui::{pos2, vec2, Align2, CornerRadius, CursorIcon, FontId, Mesh, Pos2, Rect, Sense, Shape, Stroke, StrokeKind, Ui};
use nice_plug::prelude::*;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

const RANGES: [f32; 5] = [3.0, 6.0, 12.0, 18.0, MAX_DB];
/// Height of the zone at the bottom that belongs to the output filters.
const EDGE_ZONE: f32 = 24.0;

/// The draggable frequencies.
#[derive(Clone, Copy, PartialEq)]
enum Handle {
    RangeLow,
    RangeHigh,
    LowCut,
    HighCut,
}

const HANDLES: [Handle; 4] = [Handle::RangeLow, Handle::RangeHigh, Handle::LowCut, Handle::HighCut];

impl Handle {
    fn param(self, p: &FullerParams) -> &FloatParam {
        match self {
            Handle::RangeLow => &p.range_low,
            Handle::RangeHigh => &p.range_high,
            Handle::LowCut => &p.low_cut,
            Handle::HighCut => &p.high_cut,
        }
    }

    fn is_range(self) -> bool {
        matches!(self, Handle::RangeLow | Handle::RangeHigh)
    }
}

pub struct Graph {
    gains: [Bands; 2],
    levels: [Bands; 2],
    trend: [[f32; 2]; 2],
    drag: Option<Handle>,
    /// Frequencies just set, until the host reports them back.
    live: [Option<(f32, Instant)>; 4],
    refresh: Option<Instant>,
}

impl Default for Graph {
    fn default() -> Self {
        Self { gains: [[0.0; BANDS]; 2], levels: [[-160.0; BANDS]; 2], trend: [[-160.0, 0.0]; 2], drag: None, live: [None; 4], refresh: None }
    }
}

#[derive(Clone, Copy)]
struct Coords {
    rect: Rect,
    range: f32,
}

impl Coords {
    fn x(&self, hz: f32) -> f32 {
        self.rect.left() + (hz / LOWEST_HZ).ln() / (HIGHEST_HZ / LOWEST_HZ).ln() * self.rect.width()
    }

    fn hz(&self, x: f32) -> f32 {
        LOWEST_HZ * (HIGHEST_HZ / LOWEST_HZ).powf(((x - self.rect.left()) / self.rect.width()).clamp(0.0, 1.0))
    }

    fn y(&self, db: f32) -> f32 {
        self.rect.center().y - (db / self.range).clamp(-1.0, 1.0) * self.rect.height() * 0.5
    }

    fn level_y(&self, db: f32) -> f32 {
        self.rect.top() + (-(db + 12.0) / 84.0).clamp(0.0, 1.0) * self.rect.height()
    }
}

impl Graph {
    pub fn refresh(&mut self) {
        self.live = [None; 4];
        self.refresh = Some(Instant::now());
    }

    pub fn animating(&self) -> bool {
        self.drag.is_some()
            || self.live.iter().any(Option::is_some)
            || self.refresh.is_some_and(|t| t.elapsed() < Duration::from_millis(300))
            || self.levels.iter().flatten().any(|l| *l > -96.0)
            || self.gains.iter().flatten().any(|g| g.abs() > 0.01)
    }

    fn hz(&self, h: Handle, p: &FullerParams) -> f32 {
        self.live[h as usize].map_or(h.param(p).value(), |l| l.0)
    }

    #[allow(clippy::too_many_arguments)]
    pub fn show(&mut self, ui: &mut Ui, rect: Rect, setter: &ParamSetter, p: &FullerParams, shared: &Shared, view: &mut View, tone: Option<usize>, dt: f32, s: f32) {
        self.follow(shared, p, dt);
        let r = Rect::from_min_max(rect.min + vec2(0.0, 16.0 * s), rect.max);
        let c = Coords { rect: r, range: view.range };
        let resp = ui.interact(r, ui.scope_id().with("graph"), Sense::click_and_drag());
        let zone = r.bottom() - EDGE_ZONE * s;
        let near = |g: &Self, at: Pos2| {
            let found = |h: &Handle| (c.x(g.hz(*h, p)).clamp(r.left() + 4.0 * s, r.right() - 4.0 * s) - at.x).abs();
            HANDLES.into_iter().filter(|h| h.is_range() == (at.y < zone)).filter(|h| found(h) < 12.0 * s).min_by(|a, b| found(a).total_cmp(&found(b)))
        };
        let hovered = self.drag.or_else(|| resp.hover_pos().and_then(|at| near(self, at)));
        if hovered.is_some() {
            ui.ctx().set_cursor_icon(CursorIcon::ResizeHorizontal);
        }
        if resp.drag_started_by(egui::PointerButton::Primary) {
            self.drag = ui.input(|i| i.pointer.press_origin()).and_then(|at| near(self, at));
            if let Some(h) = self.drag {
                setter.begin_set_parameter(h.param(p));
            }
        }
        if let Some(h) = self.drag {
            if let (true, Some(at)) = (resp.dragged(), resp.interact_pointer_pos()) {
                let mut hz = c.hz(at.x);
                // The range edges don't cross
                let third = 1.26;
                match h {
                    Handle::RangeLow => hz = hz.min(self.hz(Handle::RangeHigh, p) / third),
                    Handle::RangeHigh => hz = hz.max(self.hz(Handle::RangeLow, p) * third),
                    _ => (),
                }
                let hz = hz.clamp(LOWEST_HZ, HIGHEST_HZ);
                setter.set_parameter(h.param(p), hz);
                self.live[h as usize] = Some((hz, Instant::now()));
            }
            if resp.drag_stopped() || !ui.input(|i| i.pointer.primary_down()) {
                setter.end_set_parameter(h.param(p));
                self.drag = None;
            }
        } else {
            for l in &mut self.live {
                if l.is_some_and(|l| l.1.elapsed() > Duration::from_millis(250)) {
                    *l = None;
                }
            }
        }
        if let (true, Some(h)) = (resp.double_clicked(), hovered) {
            widgets::set(setter, h.param(p), h.param(p).default_plain_value());
            self.live[h as usize] = None;
        }

        self.paint(ui, &c, p, shared, view, tone, hovered, s);

        let corner = |x: f32, w: f32| Rect::from_min_size(pos2(r.right() - (x + w) * s, r.top() + 6.0 * s), vec2(w, 20.0) * s);
        let range = widgets::menu_button(ui, corner(14.0, 66.0), "scale", &format!("\u{b1}{:.0} dB", view.range), true, s);
        egui::Popup::menu(&range).show(|ui| {
            for v in RANGES {
                if ui.selectable_label(view.range == v, format!("\u{b1}{v:.0} dB")).clicked() {
                    view.range = v;
                }
            }
        });
        widgets::with_tip(range, tip("Scale of the correction"));
        let spectrum = widgets::button(ui, corner(85.0, 64.0), "spectrum", "Spectrum", view.spectrum, true, theme::LEAF_TEXT, s);
        if widgets::with_tip(spectrum, tip("Show the measured spectrum: filled before, line after the correction. The dashed line is the tone Fuller aims for")).clicked() {
            view.spectrum = !view.spectrum;
        }
    }

    /// Smooths the published measurements for display.
    fn follow(&mut self, shared: &Shared, p: &FullerParams, dt: f32) {
        let mix = p.mix.value() / 100.0;
        let a = 1.0 - (-dt / 0.03).exp();
        for c in 0..2 {
            for (v, from) in self.gains[c].iter_mut().zip(&shared.gain_db[c]) {
                // What the correction amounts to with the dry sound mixed in
                let gain = 1.0 - mix + mix * util::db_to_gain(from.load(Ordering::Relaxed));
                *v += (util::gain_to_db(gain) - *v) * a;
            }
            for (v, l) in self.levels[c].iter_mut().zip(&shared.level_db[c]) {
                let l = l.load(Ordering::Relaxed);
                *v = if l > *v { *v + (l - *v) * (dt / 0.03).min(1.0) } else { (*v - 40.0 * dt).max(l) };
            }
            for (v, t) in self.trend[c].iter_mut().zip(&shared.trend[c]) {
                *v += (t.load(Ordering::Relaxed) - *v) * (dt / 0.2).min(1.0);
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn paint(&self, ui: &Ui, c: &Coords, p: &FullerParams, shared: &Shared, view: &View, tone: Option<usize>, hovered: Option<Handle>, s: f32) {
        let r = c.rect;
        let small = FontId::proportional(11.0 * s);
        let marks = [(50.0, "50"), (100.0, "100"), (200.0, "200"), (500.0, "500"), (1000.0, "1k"), (2000.0, "2k"), (5000.0, "5k"), (10_000.0, "10k")];
        for (hz, text) in marks {
            ui.painter().text(pos2(c.x(hz), r.top() - 8.0 * s), Align2::CENTER_CENTER, text, small.clone(), theme::MUTED);
        }
        let painter = ui.painter_at(r);
        painter.rect_filled(r, 8.0 * s, theme::PANEL);
        let grid = Stroke::new(1.0, with_alpha(theme::BORDER, 0.6));
        for (hz, _) in marks {
            painter.vline(c.x(hz), r.y_range(), grid);
        }
        for k in [-2.0f32, -1.0, 1.0, 2.0] {
            let db = view.range * k / 3.0;
            painter.hline(r.x_range(), c.y(db), grid);
            painter.text(pos2(r.right() - 14.0 * s, c.y(db)), Align2::RIGHT_CENTER, format!("{db:+.0}"), small.clone(), theme::MUTED);
        }

        let line = |f: &dyn Fn(usize) -> f32| -> Vec<Pos2> { (0..BANDS).map(|b| pos2(c.x(band_hz(b)), f(b))).collect() };
        let zero = line(&|_| c.y(0.0));
        let split = p.split() && shared.stereo.load(Ordering::Relaxed);
        let ch = if split { view.channel.min(1) } else { 0 };
        let gains = &self.gains[ch];
        let weights = p.range().weights();
        let held = p.freeze.value() && p.frozen.0.ready.load(Ordering::Relaxed);

        // The measured sound, and the tone it is moved to
        if view.spectrum {
            let levels = &self.levels[ch];
            fill(&painter, &line(&|b| c.level_y(levels[b])), &line(&|_| r.bottom()), with_alpha(theme::FOREST, 0.08));
            if p.sidechain.value() && shared.sidechain_connected.load(Ordering::Relaxed) {
                painter.text(r.left_top() + vec2(14.0, 25.0) * s, Align2::LEFT_TOP, "Side chain spectrum", small.clone(), theme::MUTED);
            } else {
                painter.add(Shape::line(line(&|b| c.level_y(levels[b] + gains[b])), Stroke::new(1.0 * s, with_alpha(theme::FOREST, 0.3))));
            }
            let [mid, slope] = self.trend[ch];
            if mid > -96.0 && !held {
                let mut target: Bands = std::array::from_fn(|b| mid + slope * octaves(b));
                for (i, t) in p.tones.iter().enumerate() {
                    target.iter_mut().zip(tone_curve(i, &t.tone(split), ch, &weights)).for_each(|(t, v)| *t += v);
                }
                painter.extend(Shape::dashed_line(&line(&|b| c.level_y(target[b])), Stroke::new(1.2 * s, with_alpha(theme::FOREST, 0.45)), 5.0 * s, 4.0 * s));
            }
        }

        // What the limits don't allow
        for (most, sign) in [(limit(p.max_boost.value()), 1.0), (limit(p.max_cut.value()), -1.0)] {
            if let Some(most) = most.filter(|m| *m < view.range) {
                let end = if sign > 0.0 { r.top() } else { r.bottom() };
                painter.rect_filled(Rect::from_two_pos(pos2(r.left(), c.y(sign * most)), pos2(r.right(), end)), 0.0, with_alpha(theme::FOREST, 0.07));
            }
        }

        // The correction: boosts green, cuts brown, or blue while frozen
        let (up, down) = if held { (theme::NODES[5], theme::NODES[5]) } else { (theme::LEAF, theme::BARK) };
        fill(&painter, &line(&|b| c.y(gains[b].max(0.0))), &zero, with_alpha(up, 0.5));
        fill(&painter, &zero, &line(&|b| c.y(gains[b].min(0.0))), with_alpha(down, 0.38));
        painter.hline(r.x_range(), c.y(0.0), Stroke::new(1.0, with_alpha(theme::FOREST, 0.45)));
        if split {
            let other = &self.gains[1 - ch];
            painter.add(Shape::line(line(&|b| c.y(other[b])), Stroke::new(1.2 * s, with_alpha(theme::FOREST, 0.35))));
        }
        // The share of the tone control under the pointer
        if let Some(i) = tone.filter(|_| !held) {
            let t = p.tones[i].tone(split);
            let share = strength(p.amount.value());
            let own = tone_curve(i, &t, ch, &weights);
            fill(&painter, &line(&|b| c.y(gains[b])), &line(&|b| c.y(gains[b] - own[b] * share * weights[b])), with_alpha(COLORS[i], 0.45));
            let x = c.x(t.hz);
            painter.extend(Shape::dashed_line(&[pos2(x, r.top()), pos2(x, r.bottom())], Stroke::new(1.4 * s, COLORS[i]), 4.0 * s, 4.0 * s));
        }
        painter.add(Shape::line(line(&|b| c.y(gains[b])), Stroke::new(2.4 * s, theme::FOREST)));

        // Outside the processing range
        let mut shade = Mesh::default();
        for (b, w) in weights.iter().enumerate() {
            let color = with_alpha(theme::TRACK, 0.75 * (1.0 - w));
            // The last band ends just short of 20 kHz
            let x = if b == BANDS - 1 { r.right() } else { c.x(band_hz(b)) };
            shade.colored_vertex(pos2(x, r.top()), color);
            shade.colored_vertex(pos2(x, r.bottom()), color);
            if b > 0 {
                let v = 2 * b as u32;
                shade.add_triangle(v - 2, v - 1, v);
                shade.add_triangle(v - 1, v + 1, v);
            }
        }
        painter.add(Shape::mesh(shade));
        // The output filters
        let (low, high) = (self.hz(Handle::LowCut, p), self.hz(Handle::HighCut, p));
        let (low_on, high_on) = (low > LOWEST_HZ * 1.005, high < HIGHEST_HZ * 0.995);
        if low_on || high_on {
            let drop = |hz: f32| {
                let l = if low_on { (low / hz).powi(6) } else { 0.0 };
                let h = if high_on { (hz / high).powi(6) } else { 0.0 };
                -10.0 * ((1.0 + l) * (1.0 + h)).log10()
            };
            let y = |b: usize| r.center().y - (drop(band_hz(b)) / c.range) * r.height() * 0.5;
            fill(&painter, &line(&|b| y(b).min(r.bottom())), &line(&|_| r.bottom()), with_alpha(theme::LEAF, 0.07));
            painter.add(Shape::line(line(&|b| y(b).min(r.bottom() + 10.0)), Stroke::new(1.6 * s, theme::LEAF_TEXT)));
        }

        // Handles
        for h in HANDLES {
            let hz = self.hz(h, p);
            let hot = hovered == Some(h);
            let color = if hot { theme::LEAF_TEXT } else { theme::FOREST };
            let low_side = matches!(h, Handle::RangeLow | Handle::LowCut);
            let off = if low_side { hz <= LOWEST_HZ * 1.005 } else { hz >= HIGHEST_HZ * 0.995 };
            if h.is_range() {
                let x = c.x(hz).clamp(r.left() + 4.0 * s, r.right() - 4.0 * s);
                if !off {
                    painter.vline(x, r.y_range(), Stroke::new(1.2 * s, with_alpha(color, 0.6)));
                }
                painter.rect_filled(Rect::from_center_size(pos2(x, r.center().y), vec2(8.0, 46.0) * s), CornerRadius::same((3.0 * s) as u8), color);
            } else {
                let half = 9.0 * s;
                let x = c.x(hz).clamp(r.left() + half, r.right() - half);
                let tab = Rect::from_min_max(pos2(x - half, r.bottom() - 17.0 * s), pos2(x + half, r.bottom()));
                painter.rect_filled(tab, CornerRadius { nw: (4.0 * s) as u8, ne: (4.0 * s) as u8, sw: 0, se: 0 }, if off && !hot { theme::MUTED } else { color });
                let k = if low_side { 1.0 } else { -1.0 };
                let icon = [vec2(-5.0 * k, 4.0), vec2(-2.0 * k, -1.5), vec2(1.0 * k, -3.0), vec2(5.0 * k, -3.0)].map(|v| tab.center() + v * s);
                painter.add(Shape::line(icon.to_vec(), Stroke::new(1.6 * s, theme::CREAM)));
            }
            if hot || (!off && !h.is_range()) {
                let name = match h {
                    Handle::RangeLow | Handle::RangeHigh => "Range",
                    Handle::LowCut => "Low cut",
                    Handle::HighCut => "High cut",
                };
                let value = if off && !h.is_range() { "off".into() } else { craft_dsp::units::format_freq(hz as f64) };
                let text = if hot { format!("{name} {value}") } else { value };
                let y = if h.is_range() { r.center().y } else { r.bottom() - 9.0 * s };
                let (dx, align) = if low_side { (13.0, Align2::LEFT_CENTER) } else { (-13.0, Align2::RIGHT_CENTER) };
                let galley = painter.layout_no_wrap(text, FontId::proportional(11.5 * s), theme::CREAM);
                let mut area = align.anchor_size(pos2(c.x(hz) + dx * s, y), galley.size());
                area = area.translate(vec2((r.left() + 22.0 * s - area.left()).max(0.0) + (r.right() - 22.0 * s - area.right()).min(0.0), 0.0));
                painter.rect_filled(area.expand2(vec2(4.0, 1.0) * s), 3.0 * s, theme::FOREST);
                painter.galley(area.min, galley, theme::CREAM);
            }
        }

        let (most, least) = gains.iter().fold((0.0f32, 0.0f32), |(a, b), g| (a.max(*g), b.min(*g)));
        let state = if held { "Frozen: " } else { "" };
        let mut text = format!("{state}boost {most:.1} dB, cut {:.1} dB", least.abs());
        if !held {
            text[..1].make_ascii_uppercase();
        }
        if squash(p.amount.value()) > 0.0 && !held {
            text += ", squashing";
        }
        painter.text(r.left_top() + vec2(14.0, 8.0) * s, Align2::LEFT_TOP, text, FontId::proportional(12.0 * s), theme::MUTED);
        painter.rect_stroke(r, 8.0 * s, Stroke::new(1.0, theme::BORDER), StrokeKind::Inside);
    }
}
