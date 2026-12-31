//! The four tone pads: drag a handle up or down for the level of an area, left or right for its
//! center frequency.

use super::tip;
use crate::params::{FullerParams, StereoMode, View, AREAS};
use crate::Shared;
use birchsound_dsp::balance::TONES;
use birchsound_kit::theme::{self, with_alpha};
use birchsound_kit::widgets;
use egui::{pos2, vec2, Align2, CornerRadius, FontId, Pos2, Rect, Sense, Stroke, StrokeKind, Ui};
use nice_plug::prelude::*;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

/// Accent of each area.
pub const COLORS: [egui::Color32; TONES] = [theme::NODES[0], theme::NODES[1], theme::NODES[4], theme::NODES[5]];
const HANDLE: egui::Vec2 = vec2(34.0, 15.0);

/// Values the editor just set. The host reports them back with its next audio block; the pads
/// draw these meanwhile, so handles follow the mouse.
#[derive(Clone, Copy)]
struct Live {
    level: [f32; 2],
    /// Normalized frequency.
    x: f32,
    at: Instant,
}

struct Drag {
    area: usize,
    channel: usize,
    /// Unclamped position, so the handle stays under the pointer.
    level: [f32; 2],
    x: f32,
}

#[derive(Default)]
pub struct Pads {
    live: [Option<Live>; TONES],
    drag: Option<Drag>,
    /// The area played by its Listen button.
    listening: Option<usize>,
}

impl Pads {
    pub fn refresh(&mut self) {
        self.live = [None; TONES];
    }

    pub fn animating(&self) -> bool {
        self.drag.is_some() || self.live.iter().any(Option::is_some)
    }

    /// Returns the area under the pointer.
    #[allow(clippy::too_many_arguments)]
    pub fn show(&mut self, ui: &mut Ui, rect: Rect, setter: &ParamSetter, p: &FullerParams, shared: &Shared, view: &View, overlay: Option<Rect>, s: f32) -> Option<usize> {
        for l in &mut self.live {
            if self.drag.is_none() && l.is_some_and(|l| l.at.elapsed() > Duration::from_millis(250)) {
                *l = None;
            }
        }
        let gap = 10.0 * s;
        let w = (rect.width() - gap * (TONES - 1) as f32) / TONES as f32;
        let mut hovered = None;
        for i in 0..TONES {
            let r = Rect::from_min_size(pos2(rect.left() + i as f32 * (w + gap), rect.top()), vec2(w, rect.height()));
            if self.pad(ui, r, i, setter, p, shared, view, s) {
                hovered = Some(i);
            }
        }
        let alt = ui.input(|i| i.modifiers.alt && i.pointer.primary_down());
        let held = self.drag.as_ref().filter(|_| alt).map(|d| d.area);
        shared.listen.store(held.or(self.listening).map_or(-1, |i| i as i32), Ordering::Relaxed);
        let covered = overlay.is_some_and(|o| ui.input(|i| i.pointer.hover_pos()).is_some_and(|at| o.contains(at)));
        self.drag.as_ref().map(|d| d.area).or(hovered.filter(|_| !covered))
    }

    #[allow(clippy::too_many_arguments)]
    fn pad(&mut self, ui: &mut Ui, rect: Rect, i: usize, setter: &ParamSetter, p: &FullerParams, shared: &Shared, view: &View, s: f32) -> bool {
        let t = &p.tones[i];
        let color = COLORS[i];
        let split = p.split() && shared.stereo.load(Ordering::Relaxed);
        let enabled = t.on.value();
        let head = Rect::from_min_size(rect.min, vec2(rect.width(), 26.0 * s));
        let feet = Rect::from_min_max(pos2(rect.left(), rect.bottom() - 28.0 * s), rect.max);
        let area = Rect::from_min_max(head.left_bottom(), feet.right_top());

        // On/off, name and Listen
        let name = Rect::from_min_max(head.min, pos2(head.right() - 56.0 * s, head.bottom()));
        let toggle = widgets::with_tip(ui.interact(name, ui.scope_id().with(("tone_on", i)), Sense::click()), tip("Turn this tone control on or off"));
        if toggle.clicked() {
            widgets::set(setter, &t.on, !enabled);
        }
        let dot = pos2(head.left() + 9.0 * s, head.center().y);
        ui.painter().circle_stroke(dot, 6.0 * s, Stroke::new(1.6 * s, if toggle.hovered() { theme::LEAF } else { color }));
        if enabled {
            ui.painter().circle_filled(dot, 3.4 * s, color);
        }
        widgets::label(ui, dot + vec2(13.0 * s, 0.0), Align2::LEFT_CENTER, AREAS[i].0, 14.0 * s, if enabled { theme::TEXT } else { theme::MUTED });
        let on = self.listening == Some(i);
        let listen = Rect::from_center_size(pos2(head.right() - 26.0 * s, head.center().y), vec2(50.0, 20.0) * s);
        let listen = widgets::button(ui, listen, &format!("listen{i}"), "Listen", on, true, theme::BARK, s);
        if widgets::with_tip(listen, tip("Hear the area this control affects most. Or hold Alt while dragging its handle")).clicked() {
            self.listening = (!on).then_some(i);
        }

        // The pad
        let inner = area.shrink2(vec2(HANDLE.x * 0.5 + 4.0, HANDLE.y * 0.5 + 4.0) * s);
        let resp = ui.interact(area, ui.scope_id().with(("tone_pad", i)), Sense::click_and_drag());
        let value = self.live[i].unwrap_or_else(|| Live { level: [t.level.value(), t.level_b.value()], x: t.freq.unmodulated_normalized_value(), at: Instant::now() });
        let place = |level: f32, x: f32| pos2(inner.left() + x * inner.width(), inner.center().y - level / 10.0 * inner.height() * 0.5);
        let nearest = |at: Pos2| {
            let d = |c: usize| (place(value.level[c], value.x).y - at.y).abs();
            // Handles on top of each other: the shown channel
            if !split {
                0
            } else if (d(0) - d(1)).abs() < 1.0 {
                view.channel.min(1)
            } else {
                (d(1) < d(0)) as usize
            }
        };
        let mods = ui.input(|i| i.modifiers);
        if resp.drag_started_by(egui::PointerButton::Primary) {
            if let Some(from) = ui.input(|i| i.pointer.press_origin()) {
                self.drag = Some(Drag { area: i, channel: nearest(from), level: value.level, x: value.x });
                setter.begin_set_parameter(&t.level);
                setter.begin_set_parameter(&t.level_b);
                setter.begin_set_parameter(&t.freq);
            }
        }
        if let Some(d) = self.drag.as_mut().filter(|d| d.area == i) {
            let delta = resp.drag_delta() * if mods.shift { 0.15 } else { 1.0 };
            if delta != egui::Vec2::ZERO {
                let up = -delta.y / (inner.height() * 0.5) * 10.0;
                let both = split && (view.together != mods.command);
                for c in 0..2 {
                    if both || c == d.channel {
                        d.level[c] += up;
                    }
                }
                d.x += delta.x / inner.width();
                let level = d.level.map(|v| (v.clamp(-10.0, 10.0) * 10.0).round() / 10.0);
                let x = d.x.clamp(0.0, 1.0);
                setter.set_parameter(&t.level, level[0]);
                if split {
                    setter.set_parameter(&t.level_b, level[1]);
                }
                setter.set_parameter_normalized(&t.freq, x);
                self.live[i] = Some(Live { level, x, at: Instant::now() });
            }
            if resp.drag_stopped() || !ui.input(|i| i.pointer.primary_down()) {
                setter.end_set_parameter(&t.level);
                setter.end_set_parameter(&t.level_b);
                setter.end_set_parameter(&t.freq);
                self.drag = None;
            }
        }
        let reset = resp.double_clicked() || (resp.clicked() && mods.command);
        if let (true, Some(at)) = (reset, resp.interact_pointer_pos()) {
            let both = split && view.together;
            if both || nearest(at) == 0 {
                widgets::set(setter, &t.level, 0.0);
            }
            if both || (split && nearest(at) == 1) {
                widgets::set(setter, &t.level_b, 0.0);
            }
            self.live[i] = None;
        }
        if resp.hovered() {
            let scroll = ui.input(|i| i.smooth_scroll_delta.y);
            if let (true, Some(at)) = (scroll.abs() > 0.5, resp.hover_pos()) {
                let param = if nearest(at) == 1 { &t.level_b } else { &t.level };
                let step = scroll.signum() * if mods.shift { 0.002 } else { 0.01 };
                setter.begin_set_parameter(param);
                setter.set_parameter_normalized(param, (param.unmodulated_normalized_value() + step).clamp(0.0, 1.0));
                setter.end_set_parameter(param);
            }
        }

        let value = self.live[i].unwrap_or(value);
        let painter = ui.painter();
        let hot = resp.hovered() || resp.dragged();
        let rounding = CornerRadius::same((8.0 * s) as u8);
        painter.rect_filled(area, rounding, theme::PANEL);
        painter.hline(area.x_range(), inner.center().y, Stroke::new(1.5 * s, theme::BORDER));
        for l in [-5.0, 5.0] {
            painter.hline(area.x_range(), place(l, 0.0).y, Stroke::new(1.0, with_alpha(theme::BORDER, 0.45)));
        }
        // A held curve no longer follows the tone controls
        let held = p.freeze.value() && p.frozen.0.ready.load(Ordering::Relaxed);
        let lit = enabled && !held;
        let strong = if lit { 1.0 } else { 0.35 };
        let channels: &[usize] = if split { &[1, 0] } else { &[0] };
        for &c in channels {
            let at = place(value.level[c], value.x);
            if !split {
                let bar = Rect::from_two_pos(pos2(area.left() + 1.0, inner.center().y), pos2(area.right() - 1.0, at.y));
                painter.rect_filled(bar, 0.0, with_alpha(color, 0.16 * strong));
            } else {
                let bar = Rect::from_x_y_ranges(at.x - 1.5 * s..=at.x + 1.5 * s, egui::Rangef::new(inner.center().y.min(at.y), inner.center().y.max(at.y)));
                painter.rect_filled(bar, 0.0, with_alpha(color, 0.4 * strong));
            }
        }
        let names = if p.stereo_mode.value() == StereoMode::MidSide { ["M", "S"] } else { ["L", "R"] };
        for &c in channels {
            let grab = Rect::from_center_size(place(value.level[c], value.x), HANDLE * s);
            let round = CornerRadius::same((7.0 * s) as u8);
            painter.rect_filled(grab.translate(vec2(0.0, 1.5 * s)), round, with_alpha(theme::FOREST, 0.2));
            painter.rect_filled(grab, round, if lit { theme::FOREST } else { theme::FAINT });
            if split {
                painter.text(grab.center(), Align2::CENTER_CENTER, names[c], FontId::proportional(11.0 * s), theme::CREAM);
            } else {
                painter.rect_filled(Rect::from_center_size(grab.center(), vec2(18.0, 4.0) * s), CornerRadius::same((2.0 * s) as u8), if lit { color } else { theme::CREAM });
            }
        }
        painter.rect_stroke(area, rounding, Stroke::new(1.0, if hot { color } else { theme::BORDER }), StrokeKind::Inside);

        // Values
        let gap = 4.0 * s;
        let h = 22.0 * s;
        let y = feet.bottom() - h;
        let level_w = if split { 46.0 } else { 62.0 } * s;
        let mut x = feet.left();
        let mut next = |w: f32| {
            let r = Rect::from_min_size(pos2(x, y), vec2(w, h));
            x += w + gap;
            r
        };
        widgets::field(ui, next(level_w), setter, &t.level, true, true, tip(if split { "Level of this area in the left or mid channel" } else { "How much of this area the balance should have" }), s);
        if split {
            widgets::field(ui, next(level_w), setter, &t.level_b, true, true, tip("Level of this area in the right or side channel"), s);
        }
        let rest = Rect::from_min_max(next(0.0).min, feet.max);
        widgets::field(ui, rest, setter, &t.freq, true, false, tip("Center of this area. A reference point: the areas are wide and overlap"), s);
        hot || toggle.hovered()
    }
}
