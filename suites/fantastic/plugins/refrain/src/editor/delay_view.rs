//! The delay display: the dry input and the repeats of both channels, lit as the audio passes;
//! drag a repeat sideways for the delay time and up or down for the feedback. In Tap Edit mode
//! it shows and edits the taps instead.

use super::taps::{self, Action};
use crate::engine::filters::{FilterBank, FilterSettings, MAX_FILTERS};
use crate::params::{ChannelMode, PingPong, RefrainParams, EXTRA_TAPS, MIN_LEVEL_DB};
use crate::shared::{Shared, ACTIVITY_HOP};
use craft_gui::theme::{self, with_alpha};
use craft_gui::widgets::{set_param, toggle_button};
use craft_mod::ModUi;
use egui::{pos2, vec2, Align, Align2, Color32, CornerRadius, FontId, Id, Key, Layout, Pos2, Rect, RichText, Sense, Stroke, StrokeKind, Ui, UiBuilder};
use nice_plug::prelude::*;
use std::collections::VecDeque;
use std::sync::atomic::Ordering;

const LEVEL_FLOOR: f32 = -48.0;
const LEVEL_TOP: f32 = 6.0;
const HISTORY: usize = 2400;

pub const LEFT_COLOR: Color32 = Color32::from_rgb(0xf2, 0xb8, 0x3c);
pub const RIGHT_COLOR: Color32 = Color32::from_rgb(0xf0, 0x8a, 0x3c);

#[derive(Debug, Clone, Copy)]
pub struct Echo {
    pub t: f32,
    pub ch: usize,
    pub amp: f32,
}

/// The repeats the current settings produce (an analytic model of the loop, with the filters'
/// broadband gain per pass).
#[allow(clippy::too_many_arguments)]
pub fn echoes(delay: [f32; 2], feedback: f32, fb_pan: f32, cross: f32, ping_pong: Option<usize>, freeze: bool, filter_gain: [f32; 2], main_gain: f32, t_max: f32) -> Vec<Echo> {
    let (straight, cross) = if ping_pong.is_some() { (0.0, 1.0) } else { (1.0 - cross, cross) };
    let (fb, filter_gain) = if freeze { (1.0, [1.0, 1.0]) } else { (feedback, filter_gain) };
    let fb_gain = [(1.0 - fb_pan).min(1.0), (1.0 + fb_pan).min(1.0)];
    // Written amplitude per channel and time
    let mut queue: Vec<(f32, usize, f32)> = match ping_pong {
        Some(s) => vec![(delay[s], s, 1.0)],
        None => vec![(delay[0], 0, 1.0), (delay[1], 1, 1.0)],
    };
    let mut out: Vec<Echo> = Vec::new();
    while let Some(k) = (0..queue.len()).min_by(|&a, &b| queue[a].0.total_cmp(&queue[b].0)) {
        let (t, c, w) = queue.swap_remove(k);
        if t > t_max || out.len() > 96 {
            break;
        }
        let read = w * filter_gain[c];
        if let Some(e) = out.iter_mut().find(|e| e.ch == c && (e.t - t).abs() < 0.5) {
            e.amp += read * main_gain;
        } else {
            out.push(Echo { t, ch: c, amp: read * main_gain });
        }
        let o = 1 - c;
        for (to, amount) in [(c, straight), (o, cross)] {
            let next = read * fb * amount * fb_gain[to];
            if next > 0.004 {
                queue.push((t + delay[to], to, next));
            }
        }
    }
    out
}

fn nice_step(range_ms: f32) -> f32 {
    for s in [10.0, 25.0, 50.0, 100.0, 250.0, 500.0, 1000.0, 2000.0, 5000.0] {
        if range_ms / s <= 8.0 {
            return s;
        }
    }
    10_000.0
}

fn fmt_ms(ms: f32) -> String {
    if ms >= 1000.0 {
        format!("{:.2} s", ms / 1000.0)
    } else {
        format!("{ms:.0} ms")
    }
}

enum Drag {
    Echo { start: f32, start_fb: f32, bar_t: f32, scale: f32, origin: Pos2, synced: bool },
    Taps { starts: Vec<(usize, f32, f32, f32)>, origin: Pos2, pan: bool },
    Marquee { origin: Pos2, current: Pos2, additive: bool, before: [bool; EXTRA_TAPS + 1] },
}

pub struct DelayView {
    pub history: VecDeque<(f32, f32)>,
    sel: [bool; EXTRA_TAPS + 1],
    reserved: [bool; EXTRA_TAPS],
    drag: Option<Drag>,
    scale: f32,
    label: Option<(usize, Rect)>,
    context: Option<usize>,
    pattern_name: String,
    pub message: Option<String>,
    seed: u64,
}

impl Default for DelayView {
    fn default() -> Self {
        Self {
            history: VecDeque::with_capacity(HISTORY),
            sel: [false; EXTRA_TAPS + 1],
            reserved: [false; EXTRA_TAPS],
            drag: None,
            scale: 1000.0,
            label: None,
            context: None,
            pattern_name: String::new(),
            message: None,
            seed: 0x5eed,
        }
    }
}

impl DelayView {
    pub fn push(&mut self, frame: (f32, f32)) {
        self.history.push_back(frame);
        while self.history.len() > HISTORY {
            self.history.pop_front();
        }
    }

    fn input_at(&self, ms: f32, sr: f32) -> f32 {
        let back = (ms * 0.001 * sr / ACTIVITY_HOP as f32) as usize;
        let n = self.history.len();
        if back >= n {
            return 0.0;
        }
        // A little window, so short notes still light their repeats
        (back.saturating_sub(1)..=(back + 1).min(n - 1)).map(|k| self.history[n - 1 - k].0).fold(0.0, f32::max)
    }

    pub fn is_busy(&self) -> bool {
        self.drag.is_some()
    }
}

/// A float parameter's value including the live modulation.
fn live(p: &FloatParam, mods: &ModUi, key: &str) -> f32 {
    p.preview_plain((p.unmodulated_normalized_value() + mods.offset(key)).clamp(0.0, 1.0))
}

pub fn filter_settings(p: &RefrainParams) -> [FilterSettings; MAX_FILTERS] {
    std::array::from_fn(|i| {
        let f = &p.filters[i];
        FilterSettings {
            on: f.used.value() && f.enabled.value(),
            ty: f.ty.value().ty(),
            style: f.style.value().style(),
            freq: f.freq.value(),
            gain_db: f.gain.value(),
            q: f.q.value(),
            slope: f.slope.value().db(),
            pan: f.pan.value(),
        }
    })
}

#[allow(clippy::too_many_arguments)]
pub fn show(ui: &mut Ui, setter: &ParamSetter, p: &RefrainParams, st: &mut DelayView, mods: &mut ModUi, shared: &Shared, overlays: &[Rect]) {
    let rect = ui.max_rect();
    ui.painter().rect_filled(rect, CornerRadius::same(6), theme::DISPLAY_BG);
    let mut d = p.display.read().map(|d| *d).unwrap_or_default();
    let header = Rect::from_min_size(rect.min + vec2(6.0, 4.0), vec2(rect.width() - 12.0, 20.0));
    let mut h = ui.new_child(UiBuilder::new().max_rect(header).layout(Layout::left_to_right(Align::Center)));
    if toggle_button(&mut h, d.tap_edit, "TAPS", theme::ACCENT).on_hover_text("Tap Edit mode: up to 15 extra taps between the input and the main repeat").clicked() {
        d.tap_edit = !d.tap_edit;
        if let Ok(mut s) = p.display.write() {
            *s = d;
        }
        st.drag = None;
    }
    if d.tap_edit {
        h.menu_button(RichText::new("Patterns").size(11.0), |ui| pattern_menu(ui, setter, p, st)).response.on_hover_text("Load, save and transform tap patterns");
        let n = p.taps.iter().filter(|t| t.used.value()).count();
        h.label(RichText::new(format!("{n} of {EXTRA_TAPS} taps")).size(10.0).color(theme::TEXT_DIM));
    }
    if let Some(m) = &st.message {
        h.label(RichText::new(m).size(10.0).color(theme::ACCENT));
    }
    if !d.tap_edit {
        h.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let ms = p.channel_mode.value() == ChannelMode::MidSide;
            let (a, b) = if ms { ("M", "S") } else { ("L", "R") };
            ui.label(RichText::new(format!("{a} top, {b} bottom")).size(10.0).color(theme::TEXT_DIM));
        });
    }

    let plot = Rect::from_min_max(pos2(rect.left() + 6.0, header.bottom() + 4.0), pos2(rect.right() - 6.0, rect.bottom() - 18.0));
    let strip = Rect::from_min_max(pos2(plot.left(), plot.bottom()), pos2(plot.right(), rect.bottom() - 2.0));
    let pointer = ui.input(|i| i.pointer.hover_pos());
    let blocked = mods.is_dragging() || pointer.is_some_and(|q| overlays.iter().any(|o| o.contains(q)) || mods.overlays().iter().any(|o| o.contains(q)));
    if d.tap_edit {
        tap_mode(ui, setter, p, st, mods, shared, plot, strip, blocked);
    } else {
        echo_mode(ui, setter, p, st, mods, shared, plot, strip, blocked);
    }
}

#[allow(clippy::too_many_arguments)]
fn echo_mode(ui: &mut Ui, setter: &ParamSetter, p: &RefrainParams, st: &mut DelayView, mods: &mut ModUi, shared: &Shared, plot: Rect, strip: Rect, blocked: bool) {
    let sr = shared.sample_rate();
    let delay = [shared.delay_ms[0].load(Ordering::Relaxed), shared.delay_ms[1].load(Ordering::Relaxed)];
    let feedback = live(&p.feedback, mods, "feedback") / 100.0;
    let fb_pan = live(&p.feedback_pan, mods, "fb_pan");
    let cross = live(&p.cross, mods, "cross") / 100.0;
    let width = if shared.is_stereo() { live(&p.width, mods, "width") / 100.0 } else { 1.0 };
    let ping = match p.ping_pong.value() {
        PingPong::Off => None,
        PingPong::Left => Some(0),
        PingPong::Right => Some(1),
    };
    let freeze = p.freeze.value();
    let filters = filter_settings(p);
    let routing = p.routing.value().routing();
    let fg = {
        let pts = [300.0, 1000.0, 3000.0].map(|f| FilterBank::response(&filters, routing, f, sr));
        [0, 1].map(|c| (pts.iter().map(|r| r[c] * r[c]).sum::<f32>() / 3.0).sqrt().min(1.5))
    };
    let main_gain = if p.tap_on.value() { 10f32.powf(p.tap_level.value() / 20.0) } else { 0.0 };
    let longest = delay[0].max(delay[1]).max(1.0);
    let reps = if freeze || feedback > 0.95 { 6.0 } else if feedback < 0.05 { 1.6 } else { (1.0 + (0.004f32.ln() / feedback.ln()).min(5.0)).max(2.0) };
    let target_scale = (longest * (reps + 0.3)).clamp(100.0, 12_000.0);
    if st.drag.is_none() {
        // Follow slowly, so the bars don't jump while settings change
        st.scale += (target_scale - st.scale) * 0.25;
    }
    let t_max = st.scale;
    let x0 = plot.left() + 22.0;
    let x = |t: f32| x0 + t / t_max * (plot.width() - 30.0);
    let center = plot.center().y;
    let half = plot.height() / 2.0 - 6.0;
    let list = echoes(delay, feedback, fb_pan, cross, ping, freeze, fg, main_gain, t_max);

    let painter = ui.painter_at(plot.union(strip));
    // Grid and time scale
    let step = nice_step(t_max);
    let mut t = 0.0;
    while t <= t_max {
        let gx = x(t);
        painter.vline(gx, plot.y_range(), Stroke::new(1.0, theme::GRID));
        painter.text(pos2(gx, strip.center().y), Align2::CENTER_CENTER, fmt_ms(t), FontId::proportional(9.5), theme::TEXT_DIM);
        t += step;
    }
    painter.hline(plot.x_range(), center, Stroke::new(1.0, theme::GRID_STRONG));

    // The dry input
    let now_in = st.history.back().map_or(0.0, |f| f.0);
    let dry_h = half * now_in.min(1.0).sqrt();
    let dry_x = plot.left() + 9.0;
    painter.rect_filled(Rect::from_min_max(pos2(dry_x - 3.0, center - half), pos2(dry_x + 3.0, center + half)), CornerRadius::same(2), with_alpha(theme::TEXT, 0.08));
    painter.rect_filled(Rect::from_min_max(pos2(dry_x - 3.0, center - dry_h), pos2(dry_x + 3.0, center + dry_h)), CornerRadius::same(2), with_alpha(theme::TEXT, 0.75));

    let response = ui.interact(plot, Id::unique("refrain_echoes"), Sense::click_and_drag());
    let pointer = ui.input(|i| i.pointer.hover_pos());
    let hover = if blocked || st.drag.is_some() {
        None
    } else {
        pointer.filter(|q| plot.contains(*q)).and_then(|q| {
            list.iter()
                .enumerate()
                .filter(|(_, e)| (x(e.t) - q.x).abs() < 7.0 && ((e.ch == 0) == (q.y < center) || width < 0.5))
                .min_by(|a, b| (x(a.1.t) - q.x).abs().total_cmp(&(x(b.1.t) - q.x).abs()))
                .map(|(k, _)| k)
        })
    };
    for (k, e) in list.iter().enumerate() {
        let hgt = half * (e.amp.min(1.25) / 1.25).sqrt();
        let (top, bottom) = if e.ch == 0 {
            (center - hgt * width - (1.0 - width) * hgt * 0.5, center + (1.0 - width) * hgt * 0.5)
        } else {
            (center - (1.0 - width) * hgt * 0.5, center + hgt * width + (1.0 - width) * hgt * 0.5)
        };
        let glow = (st.input_at(e.t, sr) * e.amp * 2.5).clamp(0.0, 1.0);
        let color = if e.ch == 0 { LEFT_COLOR } else { RIGHT_COLOR };
        let bx = x(e.t);
        let r = Rect::from_min_max(pos2(bx - 3.0, top), pos2(bx + 3.0, bottom));
        painter.rect_filled(r, CornerRadius::same(2), with_alpha(color, 0.3 + 0.7 * glow));
        if hover == Some(k) {
            painter.rect_stroke(r.expand(2.0), CornerRadius::same(3), Stroke::new(1.5, theme::TEXT), StrokeKind::Outside);
        }
    }
    if freeze {
        painter.text(plot.right_top() + vec2(-6.0, 4.0), Align2::RIGHT_TOP, "FROZEN", FontId::proportional(11.0), theme::ACTIVE);
    }

    // Drag a repeat: sideways for the time, up and down for the feedback
    let synced = p.sync.value().beats().is_some();
    if response.drag_started() && !blocked {
        if let Some(k) = hover {
            let (time_param, start) = if synced { (&p.offset, p.offset.value()) } else { (&p.time, p.time.value()) };
            setter.begin_set_parameter(time_param);
            setter.begin_set_parameter(&p.feedback);
            st.drag = Some(Drag::Echo {
                start,
                start_fb: p.feedback.value(),
                bar_t: list[k].t,
                scale: t_max,
                origin: response.interact_pointer_pos().unwrap_or(plot.center()),
                synced,
            });
        }
    }
    if let (Some(Drag::Echo { start, start_fb, bar_t, scale, origin, synced }), Some(q)) = (&st.drag, response.interact_pointer_pos()) {
        let fine = if ui.input(|i| i.modifiers.shift) { 0.2 } else { 1.0 };
        let dx = (q.x - origin.x) * fine;
        let dy = (q.y - origin.y) * fine;
        let new_t = (bar_t + dx * scale / (plot.width() - 30.0)).max(1.0);
        let ratio = new_t / bar_t.max(1.0);
        if *synced {
            setter.set_parameter(&p.offset, (start * ratio).clamp(50.0, 200.0));
        } else {
            setter.set_parameter(&p.time, (start * ratio).clamp(5.0, crate::params::MAX_TIME_MS));
        }
        setter.set_parameter(&p.feedback, (start_fb - dy * 0.5).clamp(0.0, 200.0));
    }
    if response.drag_stopped() {
        if let Some(Drag::Echo { synced, .. }) = st.drag.take() {
            setter.end_set_parameter(if synced { &p.offset } else { &p.time });
            setter.end_set_parameter(&p.feedback);
        }
    }

    let text = match hover {
        Some(k) => {
            let e = list[k];
            let ms = p.channel_mode.value() == ChannelMode::MidSide;
            let ch = match (e.ch, ms) {
                (0, false) => "Left",
                (_, false) => "Right",
                (0, true) => "Mid",
                _ => "Side",
            };
            format!("{ch}  {}  {:.1} dB   drag: time and feedback", fmt_ms(e.t), 20.0 * e.amp.max(1e-5).log10())
        }
        None => format!("Delay {}{}   Feedback {:.0}%", fmt_ms(delay[0]), if (delay[0] - delay[1]).abs() > 0.5 { format!(" / {}", fmt_ms(delay[1])) } else { String::new() }, feedback * 100.0),
    };
    if hover.is_some() || response.hovered() {
        let bg = Rect::from_center_size(strip.center(), vec2(strip.width().min(360.0), strip.height()));
        painter.rect_filled(bg, CornerRadius::same(3), theme::DISPLAY_BG);
        painter.text(strip.center(), Align2::CENTER_CENTER, text, FontId::proportional(10.5), theme::TEXT);
    }
    if !st.history.is_empty() {
        ui.ctx().request_repaint();
    }
}

/// (index, factor, level dB, pan, enabled) of every tap in use; index 0 is the main tap.
fn tap_list(p: &RefrainParams) -> Vec<(usize, f32, f32, f32, bool)> {
    let mut v = vec![(0, 1.0, p.tap_level.value(), p.tap_pan.value(), p.tap_on.value())];
    for (i, t) in p.taps.iter().enumerate() {
        if t.used.value() {
            v.push((i + 1, t.factor.value(), t.level.value(), t.pan.value(), t.enabled.value()));
        }
    }
    v
}

fn tap_params(p: &RefrainParams, i: usize) -> (Option<&FloatParam>, &FloatParam, &FloatParam, &BoolParam) {
    if i == 0 {
        (None, &p.tap_level, &p.tap_pan, &p.tap_on)
    } else {
        let t = &p.taps[i - 1];
        (Some(&t.factor), &t.level, &t.pan, &t.enabled)
    }
}

fn tap_key(i: usize, what: &str) -> String {
    match (i, what) {
        (0, "level") => "tap_level".into(),
        (0, _) => "tap_pan".into(),
        (_, "level") => format!("tlevel_{i}"),
        (_, "factor") => format!("tfactor_{i}"),
        _ => format!("tpan_{i}"),
    }
}

fn add_tap(setter: &ParamSetter, p: &RefrainParams, st: &mut DelayView, factor: f32, level: f32) -> Option<usize> {
    let i = (0..EXTRA_TAPS).find(|&i| !p.taps[i].used.value() && !st.reserved[i])?;
    st.reserved[i] = true;
    let t = &p.taps[i];
    set_param(setter, &t.factor, factor.clamp(0.0, 1.0));
    set_param(setter, &t.level, level.clamp(MIN_LEVEL_DB, LEVEL_TOP));
    set_param(setter, &t.pan, 0.0);
    set_param(setter, &t.enabled, true);
    set_param(setter, &t.used, true);
    Some(i + 1)
}

fn delete_tap(setter: &ParamSetter, p: &RefrainParams, i: usize) {
    if i > 0 {
        set_param(setter, &p.taps[i - 1].used, false);
    } else {
        set_param(setter, &p.tap_on, false);
    }
}

#[allow(clippy::too_many_arguments)]
fn tap_mode(ui: &mut Ui, setter: &ParamSetter, p: &RefrainParams, st: &mut DelayView, mods: &mut ModUi, shared: &Shared, plot: Rect, strip: Rect, blocked: bool) {
    let main_ms = shared.delay_ms[0].load(Ordering::Relaxed);
    let x = |f: f32| plot.left() + 14.0 + f.clamp(0.0, 1.0) * (plot.width() - 28.0);
    let factor_at = |px: f32| ((px - plot.left() - 14.0) / (plot.width() - 28.0)).clamp(0.0, 1.0);
    let usable = plot.height() - 16.0;
    let y = |db: f32| plot.bottom() - ((db - LEVEL_FLOOR) / (LEVEL_TOP - LEVEL_FLOOR)).clamp(0.0, 1.0) * usable;
    let db_at = |py: f32| (LEVEL_FLOOR + (plot.bottom() - py) / usable * (LEVEL_TOP - LEVEL_FLOOR)).clamp(MIN_LEVEL_DB, LEVEL_TOP);
    let painter = ui.painter_at(plot.union(strip));
    for k in 0..=4 {
        let f = k as f32 / 4.0;
        painter.vline(x(f), plot.y_range(), Stroke::new(1.0, if k == 4 { theme::GRID_STRONG } else { theme::GRID }));
        painter.text(pos2(x(f), strip.center().y), Align2::CENTER_CENTER, format!("{:.0}%", f * 100.0), FontId::proportional(9.5), theme::TEXT_DIM);
    }
    painter.hline(plot.x_range(), y(0.0), Stroke::new(1.0, with_alpha(theme::GRID_STRONG, 0.6)));
    // The dry input on the left
    painter.vline(plot.left() + 4.0, plot.y_range(), Stroke::new(3.0, with_alpha(theme::TEXT, 0.15 + 0.6 * st.history.back().map_or(0.0, |f| f.0).min(1.0))));

    let list = tap_list(p);
    let bg = ui.interact(plot, Id::unique("refrain_tap_bg"), Sense::click_and_drag());
    let mods_k = ui.input(|i| i.modifiers);
    let mut hover: Option<usize> = None;
    let mut tap_resp = Vec::new();
    for &(i, f, db, pan, on) in &list {
        let bx = x(f);
        let top = y(db);
        let r = Rect::from_min_max(pos2(bx - 5.0, top.min(plot.bottom() - 4.0)), pos2(bx + 5.0, plot.bottom()));
        let hit = Rect::from_min_max(pos2(bx - 7.0, plot.top() + 10.0), pos2(bx + 7.0, plot.bottom()));
        let resp = ui.interact(hit, Id::unique(("refrain_tap", i)), Sense::click_and_drag());
        if resp.hovered() && !blocked {
            hover = Some(i);
        }
        let selected = st.sel[i];
        let color = if i == 0 { theme::ACCENT } else { LEFT_COLOR };
        if on {
            painter.rect_filled(r, CornerRadius::same(2), with_alpha(color, if selected { 0.95 } else { 0.6 }));
        } else {
            painter.rect_stroke(r, CornerRadius::same(2), Stroke::new(1.0, theme::TEXT_DIM), StrokeKind::Inside);
        }
        // Pan: a tick across the top
        let px = bx + pan * 9.0;
        painter.line_segment([pos2(bx, top - 4.0), pos2(px, top - 4.0)], Stroke::new(2.0, theme::ACTIVE));
        painter.circle_filled(pos2(px, top - 4.0), 2.0, theme::ACTIVE);
        if selected || hover == Some(i) {
            painter.rect_stroke(r.expand(2.0), CornerRadius::same(3), Stroke::new(1.2, theme::TEXT), StrokeKind::Outside);
        }
        if i == 0 {
            painter.text(pos2(bx, plot.top() + 2.0), Align2::CENTER_TOP, "MAIN", FontId::proportional(8.5), theme::TEXT_DIM);
        }
        mods.target(ui, &tap_key(i, "level"), r.expand(3.0));
        tap_resp.push((i, resp));
    }

    // Clicks, drags and value entry on the taps
    for (i, resp) in &tap_resp {
        let i = *i;
        if blocked {
            continue;
        }
        if resp.clicked() || resp.drag_started() {
            if mods_k.command && resp.clicked() {
                st.sel[i] = !st.sel[i];
            } else if mods_k.shift {
                let xs: Vec<usize> = list.iter().map(|t| t.0).collect();
                let last = st.sel.iter().rposition(|&s| s).unwrap_or(i);
                let (a, b) = (last.min(i), last.max(i));
                for k in xs.into_iter().filter(|k| (a..=b).contains(k)) {
                    st.sel[k] = true;
                }
            } else if !st.sel[i] || resp.clicked() {
                st.sel = [false; EXTRA_TAPS + 1];
                st.sel[i] = true;
            }
        }
        if resp.drag_started() {
            let starts: Vec<(usize, f32, f32, f32)> = list.iter().filter(|t| st.sel[t.0]).map(|t| (t.0, t.1, t.2, t.3)).collect();
            for &(k, ..) in &starts {
                let (f, l, pn, _) = tap_params(p, k);
                if let Some(f) = f {
                    setter.begin_set_parameter(f);
                }
                setter.begin_set_parameter(l);
                setter.begin_set_parameter(pn);
            }
            st.drag = Some(Drag::Taps { starts, origin: resp.interact_pointer_pos().unwrap_or_default(), pan: mods_k.command });
        }
        // Double-click a tap to type its level
        let (_, l, _, _) = tap_params(p, i);
        craft_gui::knob::value_entry(ui, resp, &[l], setter);
        if resp.secondary_clicked() {
            st.context = Some(i);
            if !st.sel[i] {
                st.sel = [false; EXTRA_TAPS + 1];
                st.sel[i] = true;
            }
        }
    }
    // Background: rectangle selection, double-click to add
    if bg.drag_started() && !blocked && st.drag.is_none() {
        let origin = bg.interact_pointer_pos().unwrap_or(plot.center());
        st.drag = Some(Drag::Marquee { origin, current: origin, additive: mods_k.command || mods_k.shift, before: st.sel });
    }
    if bg.clicked() && !blocked && hover.is_none() {
        st.sel = [false; EXTRA_TAPS + 1];
    }
    if bg.double_clicked() && !blocked && hover.is_none() {
        if let Some(q) = bg.interact_pointer_pos() {
            if let Some(i) = add_tap(setter, p, st, factor_at(q.x), db_at(q.y)) {
                st.sel = [false; EXTRA_TAPS + 1];
                st.sel[i] = true;
            }
        }
    }
    if bg.secondary_clicked() && hover.is_none() {
        st.context = None;
    }
    let mut context_ui = |ui: &mut Ui| tap_context_menu(ui, setter, p, st);
    bg.context_menu(&mut context_ui);
    for (_, resp) in &tap_resp {
        resp.context_menu(&mut context_ui);
    }

    // The floating "+" near the top
    if let Some(q) = bg.hover_pos().filter(|_| !blocked && hover.is_none() && st.drag.is_none()) {
        if q.y < plot.top() + 18.0 {
            let c = pos2(q.x, plot.top() + 8.0);
            painter.circle_filled(c, 7.0, with_alpha(theme::ACCENT, 0.85));
            painter.text(c, Align2::CENTER_CENTER, "+", FontId::proportional(12.0), Color32::BLACK);
            if bg.clicked() {
                if let Some(i) = add_tap(setter, p, st, factor_at(q.x), 0.0) {
                    st.sel = [false; EXTRA_TAPS + 1];
                    st.sel[i] = true;
                }
            }
        }
    }

    let pointer = ui.input(|i| i.pointer.interact_pos());
    match (&mut st.drag, pointer) {
        (Some(Drag::Taps { starts, origin, pan }), Some(q)) => {
            let fine = if mods_k.shift { 0.2 } else { 1.0 };
            let dx = (q.x - origin.x) * fine;
            let dy = (q.y - origin.y) * fine;
            for &(k, f0, l0, p0) in starts.iter() {
                let (f, l, pn, _) = tap_params(p, k);
                if *pan {
                    setter.set_parameter(pn, (p0 + dx * 0.01).clamp(-1.0, 1.0));
                } else {
                    if let Some(f) = f {
                        setter.set_parameter(f, (f0 + dx / (plot.width() - 28.0)).clamp(0.0, 1.0));
                    }
                    setter.set_parameter(l, (l0 - dy * (LEVEL_TOP - LEVEL_FLOOR) / usable).clamp(MIN_LEVEL_DB, LEVEL_TOP));
                }
            }
        }
        (Some(Drag::Marquee { origin, current, additive, before }), Some(q)) => {
            *current = q;
            let r = Rect::from_two_pos(*origin, q);
            let mut sel = if *additive { *before } else { [false; EXTRA_TAPS + 1] };
            for &(i, f, db, ..) in &list {
                if r.contains(pos2(x(f), y(db).min(plot.bottom() - 6.0))) || r.x_range().contains(x(f)) && r.y_range().contains(plot.bottom() - 2.0) {
                    sel[i] = true;
                }
            }
            st.sel = sel;
            painter.rect_filled(r, 0.0, with_alpha(theme::ACTIVE, 0.12));
            painter.rect_stroke(r, 0.0, Stroke::new(1.0, theme::ACTIVE), StrokeKind::Inside);
        }
        _ => {}
    }
    if !ui.input(|i| i.pointer.primary_down()) {
        if let Some(Drag::Taps { starts, .. }) = st.drag.take() {
            for (k, ..) in starts {
                let (f, l, pn, _) = tap_params(p, k);
                if let Some(f) = f {
                    setter.end_set_parameter(f);
                }
                setter.end_set_parameter(l);
                setter.end_set_parameter(pn);
            }
        } else if matches!(st.drag, Some(Drag::Marquee { .. })) {
            st.drag = None;
        }
    }

    if !ui.ctx().egui_wants_keyboard_input() && ui.rect_contains_pointer(plot) {
        let (del, all) = ui.input(|i| (i.key_pressed(Key::Delete) || i.key_pressed(Key::Backspace), i.modifiers.command && i.key_pressed(Key::A)));
        if del {
            for &(i, ..) in &list {
                if st.sel[i] && i > 0 {
                    delete_tap(setter, p, i);
                }
            }
            st.sel = [false; EXTRA_TAPS + 1];
        }
        if all {
            for &(i, ..) in &list {
                st.sel[i] = true;
            }
        }
    }
    // Taps that appeared or went away
    for i in 0..EXTRA_TAPS {
        if p.taps[i].used.value() {
            st.reserved[i] = false;
        } else {
            st.sel[i + 1] = false;
        }
    }

    tap_label(ui, setter, p, st, mods, &list, hover, strip, main_ms);
}

#[allow(clippy::too_many_arguments)]
fn tap_label(ui: &mut Ui, setter: &ParamSetter, p: &RefrainParams, st: &mut DelayView, mods: &mut ModUi, list: &[(usize, f32, f32, f32, bool)], hover: Option<usize>, strip: Rect, main_ms: f32) {
    let pointer = ui.input(|i| i.pointer.hover_pos());
    let keep = match (st.label, pointer) {
        (Some((_, r)), Some(q)) => r.expand(6.0).contains(q),
        _ => false,
    };
    let Some(i) = hover.or(if keep { st.label.map(|l| l.0) } else { None }) else {
        st.label = None;
        return;
    };
    let Some(&(_, f, _, _, on)) = list.iter().find(|t| t.0 == i) else {
        st.label = None;
        return;
    };
    let (fp, lp, pp, onp) = tap_params(p, i);
    let area = egui::Area::new(Id::unique("refrain_tap_label"))
        .fixed_pos(pos2(strip.left() + 4.0, strip.top() - 60.0))
        .order(egui::Order::Foreground)
        .show(ui.ctx(), |ui| {
            egui::Frame::new()
                .fill(with_alpha(theme::PANEL, 0.96))
                .stroke(Stroke::new(1.0, with_alpha(theme::ACCENT, 0.6)))
                .corner_radius(CornerRadius::same(5))
                .inner_margin(egui::Margin::symmetric(8, 4))
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        if ui.add(egui::Button::new(if on { "On" } else { "Off" }).small()).on_hover_text("Enable or bypass this tap").clicked() {
                            set_param(setter, onp, !on);
                        }
                        ui.label(RichText::new(if i == 0 { "Main tap".to_string() } else { format!("Tap {i}") }).color(theme::ACCENT).size(11.0));
                        if i > 0 && ui.add(egui::Button::new("x").small()).on_hover_text("Delete this tap").clicked() {
                            delete_tap(setter, p, i);
                        }
                    });
                    ui.horizontal(|ui| {
                        let line = |ui: &mut Ui, text: String| ui.add(egui::Label::new(RichText::new(text).size(11.0)).sense(Sense::click()));
                        if let Some(fp) = fp {
                            let r = line(ui, format!("Time {} ({:.0} ms)", fp, f * main_ms)).on_hover_text("Double-click to type");
                            craft_gui::knob::value_entry(ui, &r, &[fp], setter);
                            mods.target(ui, &tap_key(i, "factor"), r.rect);
                        }
                        let r = line(ui, format!("Level {lp}"));
                        craft_gui::knob::value_entry(ui, &r, &[lp], setter);
                        mods.target(ui, &tap_key(i, "level"), r.rect);
                        let r = line(ui, format!("Pan {pp}"));
                        craft_gui::knob::value_entry(ui, &r, &[pp], setter);
                        mods.target(ui, &tap_key(i, "pan"), r.rect);
                    });
                });
        });
    st.label = Some((i, area.response.rect));
}

fn tap_context_menu(ui: &mut Ui, setter: &ParamSetter, p: &RefrainParams, st: &mut DelayView) {
    if let Some(i) = st.context {
        ui.label(RichText::new(if i == 0 { "Main tap".into() } else { format!("Tap {i}") }).strong().color(theme::ACCENT));
        ui.separator();
        let selected: Vec<usize> = (0..=EXTRA_TAPS).filter(|&k| st.sel[k]).collect();
        if ui.button("Reset Panning").clicked() {
            for &k in &selected {
                set_param(setter, tap_params(p, k).2, 0.0);
            }
            ui.close();
        }
        if ui.button("Enable / Disable").clicked() {
            for &k in &selected {
                let on = tap_params(p, k).3;
                set_param(setter, on, !on.value());
            }
            ui.close();
        }
        if ui.button("Delete").clicked() {
            for &k in &selected {
                delete_tap(setter, p, k);
            }
            st.sel = [false; EXTRA_TAPS + 1];
            ui.close();
        }
        return;
    }
    if ui.button("Add Tap").clicked() {
        add_tap(setter, p, st, 0.5, 0.0);
        ui.close();
    }
    ui.separator();
    pattern_actions(ui, setter, p, st);
}

fn pattern_actions(ui: &mut Ui, setter: &ParamSetter, p: &RefrainParams, st: &mut DelayView) {
    let actions = [
        ("Random Pattern", Action::Random),
        ("Space Evenly", Action::SpaceEvenly),
        ("Ramp Up", Action::RampUp),
        ("Ramp Down", Action::RampDown),
        ("Reset Panning", Action::ResetPan),
        ("Delete All Taps", Action::DeleteAll),
    ];
    for (label, action) in actions {
        if ui.button(label).clicked() {
            st.seed = st.seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            taps::act(setter, p, action, st.seed);
            st.sel = [false; EXTRA_TAPS + 1];
            ui.close();
        }
    }
}

fn pattern_menu(ui: &mut Ui, setter: &ParamSetter, p: &RefrainParams, st: &mut DelayView) {
    ui.label(RichText::new("Factory").size(10.0).color(theme::ACCENT));
    for (name, pattern) in taps::builtin() {
        if ui.button(name).clicked() {
            taps::apply(setter, p, &pattern);
            ui.close();
        }
    }
    let user = taps::list_user();
    if !user.is_empty() {
        ui.label(RichText::new("User").size(10.0).color(theme::ACCENT));
        for (name, path) in user {
            if ui.button(&name).clicked() {
                if let Some(pattern) = taps::load(&path) {
                    taps::apply(setter, p, &pattern);
                }
                ui.close();
            }
        }
    }
    ui.separator();
    ui.horizontal(|ui| {
        ui.add(egui::TextEdit::singleline(&mut st.pattern_name).hint_text("Name").desired_width(110.0));
        if ui.button("Save As").clicked() {
            st.message = Some(match taps::save(&st.pattern_name, &taps::capture(p)) {
                Ok(()) => format!("Saved \"{}\"", st.pattern_name.trim()),
                Err(e) => e,
            });
            st.pattern_name.clear();
            ui.close();
        }
    });
    ui.separator();
    pattern_actions(ui, setter, p, st);
}
