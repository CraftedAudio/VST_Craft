//! Draggable EQ nodes on a frequency display.
//!
//! Drag a node to move frequency and gain (Shift locks to the first axis moved), use the mouse
//! wheel over it for Q, double-click empty space to add a node, Alt-click a node (or empty
//! space) to audition that region while the button is held, right-click a node to remove it.

use super::super::plot::Plot;
use super::super::Ctx;
use egui::{vec2, Align2, Color32, FontId, Rect, Sense, Stroke, Ui};
use nice_plug::prelude::*;
use nucleon_kit::theme::{self, with_alpha};

pub struct Node<'a> {
    pub on: &'a BoolParam,
    pub freq: &'a FloatParam,
    pub gain: Option<&'a FloatParam>,
    pub q: Option<&'a FloatParam>,
    pub color: Color32,
    /// Draw the node at this gain instead of its parameter (e.g. cuts sit on their curve).
    pub draw_db: Option<f32>,
    pub label: String,
}

#[derive(Default)]
pub struct NodeEvents {
    /// Double-click on empty space: (frequency, gain).
    pub add: Option<(f32, f32)>,
    /// Audition request while Alt is held: (frequency, Q).
    pub audition: Option<(f32, f32)>,
    pub remove: Option<usize>,
}

pub fn edit(ui: &mut Ui, p: &Plot, c: &mut Ctx, nodes: &[Node], selected: &mut Option<usize>, solo_q: f32) -> NodeEvents {
    let mut ev = NodeEvents::default();
    let painter = ui.painter_at(p.rect);
    let bg = ui.interact(p.rect, ui.scope_id().with("node_bg"), Sense::click_and_drag());
    let alt = ui.input(|i| i.modifiers.alt);
    let mut over_node = false;

    for (i, n) in nodes.iter().enumerate() {
        if !n.on.value() {
            continue;
        }
        let db = n.draw_db.unwrap_or_else(|| n.gain.map_or(0.0, |g| g.value()));
        let pos = p.pos(n.freq.value() as f64, db.clamp(p.bottom, p.top));
        let r = Rect::from_center_size(pos, vec2(18.0, 18.0));
        let resp = ui.interact(r, ui.scope_id().with(("node", i)), Sense::click_and_drag());
        let id = resp.id.with("axis");
        if resp.hovered() || resp.dragged() {
            over_node = true;
        }
        if resp.drag_started() || resp.clicked() {
            *selected = Some(i);
        }
        if resp.drag_started() {
            c.setter.begin_set_parameter(n.freq);
            if let Some(g) = n.gain {
                c.setter.begin_set_parameter(g);
            }
            ui.data_mut(|d| d.insert_temp(id, 0u8));
        }
        if resp.dragged() {
            if let Some(pt) = resp.interact_pointer_pos() {
                let shift = ui.input(|i| i.modifiers.shift);
                let mut axis: u8 = ui.data(|d| d.get_temp(id)).unwrap_or(0);
                let dd = resp.drag_delta();
                if shift && axis == 0 && dd.length() > 1.0 {
                    axis = if dd.x.abs() > dd.y.abs() { 1 } else { 2 };
                    ui.data_mut(|d| d.insert_temp(id, axis));
                }
                if axis != 2 {
                    c.setter.set_parameter(n.freq, (p.freq(pt.x.clamp(p.rect.left(), p.rect.right())) as f32).clamp(20.0, 20_000.0));
                }
                if axis != 1 {
                    if let Some(g) = n.gain {
                        c.setter.set_parameter(g, p.db(pt.y.clamp(p.rect.top(), p.rect.bottom())));
                    }
                }
            }
            if alt {
                ev.audition = Some((n.freq.value(), n.q.map_or(1.0, |q| q.value()).max(0.5)));
            }
        }
        if resp.drag_stopped() {
            c.setter.end_set_parameter(n.freq);
            if let Some(g) = n.gain {
                c.setter.end_set_parameter(g);
            }
        }
        if resp.is_pointer_button_down_on() && alt {
            ev.audition = Some((n.freq.value(), n.q.map_or(1.0, |q| q.value()).max(0.5)));
        }
        if resp.secondary_clicked() {
            ev.remove = Some(i);
        }
        if resp.double_clicked() {
            // Back to a neutral gain
            if let Some(g) = n.gain {
                super::reset_param(c, g);
            }
        }
        if resp.hovered() {
            let scroll = ui.input(|i| i.smooth_scroll_delta.y);
            if let (Some(q), true) = (n.q, scroll.abs() > 0.5) {
                let v = (q.unmodulated_normalized_value() + scroll.signum() * 0.015).clamp(0.0, 1.0);
                c.setter.begin_set_parameter(q);
                c.setter.set_parameter_normalized(q, v);
                c.setter.end_set_parameter(q);
            }
        }
        let sel = *selected == Some(i);
        let hot = resp.hovered() || resp.dragged();
        painter.circle_filled(pos, if sel || hot { 8.0 } else { 6.5 }, with_alpha(n.color, if sel { 0.95 } else { 0.75 }));
        painter.circle_stroke(pos, if sel || hot { 8.0 } else { 6.5 }, Stroke::new(1.5, if sel { theme::TEXT } else { theme::BG }));
        painter.text(pos, Align2::CENTER_CENTER, &n.label, FontId::proportional(9.5), theme::BG);
        if hot {
            let text = format!("{}  {}", n.freq, n.gain.map_or(String::new(), |g| g.to_string()));
            painter.text(pos + vec2(0.0, -16.0), Align2::CENTER_BOTTOM, text, FontId::proportional(10.5), theme::TEXT);
        }
    }

    if !over_node {
        if bg.double_clicked() {
            if let Some(pt) = bg.interact_pointer_pos() {
                ev.add = Some((p.freq(pt.x) as f32, p.db(pt.y)));
            }
        }
        if alt && bg.is_pointer_button_down_on() {
            if let Some(pt) = ui.input(|i| i.pointer.interact_pos()) {
                ev.audition = Some((p.freq(pt.x) as f32, solo_q));
                painter.vline(pt.x, p.rect.y_range(), Stroke::new(1.0, theme::SOLO));
            }
        }
        if bg.clicked() && !alt {
            *selected = None;
        }
    }
    ev
}
