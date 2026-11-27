//! Controls for values that live in the document rather than in host parameters (each note's
//! correction): a knob with a readout, and the rule-free helpers the panels share.

use breakers_kit::controls::{dial_angle, paint_knob, SegmentDisplay};
use breakers_kit::{KnobLook, Panel};
use breakers_pitch::look::{self, READOUT};
use egui::{Response, Sense, Ui};

const SWEEP: f32 = std::f32::consts::PI * 5.0 / 3.0;

/// A value range: linear or logarithmic.
#[derive(Debug, Clone, Copy)]
pub struct Range {
    pub min: f32,
    pub max: f32,
    pub log: bool,
    pub default: f32,
}

impl Range {
    pub const fn lin(min: f32, max: f32, default: f32) -> Self {
        Self { min, max, log: false, default }
    }

    pub const fn log(min: f32, max: f32, default: f32) -> Self {
        Self { min, max, log: true, default }
    }

    pub fn norm(&self, v: f32) -> f32 {
        let v = v.clamp(self.min, self.max);
        if self.log {
            (v / self.min).ln() / (self.max / self.min).ln()
        } else {
            (v - self.min) / (self.max - self.min)
        }
    }

    pub fn value(&self, n: f32) -> f32 {
        let n = n.clamp(0.0, 1.0);
        if self.log {
            self.min * (self.max / self.min).powf(n)
        } else {
            self.min + (self.max - self.min) * n
        }
    }
}

/// What a knob did this frame.
#[derive(Debug, Default, Clone, Copy)]
pub struct KnobOut {
    /// A gesture began (record undo before applying `value`).
    pub started: bool,
    pub value: Option<f32>,
    pub stopped: bool,
}

/// A knob for a document value, with its caption above and a readout below. Drag vertically
/// (Shift for fine), Ctrl+click resets, the wheel steps.
#[allow(clippy::too_many_arguments)]
pub fn knob(ui: &mut Ui, panel: &Panel, id: &str, x: f32, y: f32, size: f32, label: &str, value: f32, range: Range, text: &str, enabled: bool) -> (KnobOut, Response) {
    let painter = ui.painter().clone();
    look::caption(panel, &painter, x, y - size / 2.0 - 10.0, label);
    let rect = panel.square(x, y, size);
    let resp = ui.interact(rect, ui.scope_id().with(("doc_knob", id)), Sense::click_and_drag());
    let mut out = KnobOut::default();
    let key = ui.scope_id().with(("doc_knob_drag", id));
    let mods = ui.input(|i| i.modifiers);
    if enabled {
        if resp.drag_started() {
            out.started = true;
            ui.data_mut(|d| d.insert_temp(key, range.norm(value)));
        }
        if resp.dragged() {
            let start: f32 = ui.data(|d| d.get_temp(key)).unwrap_or(range.norm(value));
            let speed = if mods.shift { 0.15 } else { 1.0 } / 220.0;
            let n = (start - resp.drag_delta().y * speed).clamp(0.0, 1.0);
            ui.data_mut(|d| d.insert_temp(key, n));
            out.value = Some(range.value(n));
        }
        if resp.drag_stopped() {
            out.stopped = true;
        }
        if resp.clicked() && mods.command {
            out.started = true;
            out.value = Some(range.default);
            out.stopped = true;
        }
        if resp.hovered() {
            let scroll = ui.input(|i| i.smooth_scroll_delta.y);
            if scroll.abs() > 0.0 {
                out.started = true;
                out.value = Some(range.value(range.norm(value) + scroll.signum() * if mods.shift { 0.004 } else { 0.02 }));
                out.stopped = true;
            }
        }
    }
    let shown = out.value.unwrap_or(value);
    let look_ = KnobLook::skirted();
    let norm = range.norm(shown);
    paint_knob(&painter, &look_, rect.center(), rect.width() * 0.5, dial_angle(norm, SWEEP), norm);
    if !enabled {
        painter.circle_filled(rect.center(), rect.width() * 0.52, egui::Color32::from_black_alpha(130));
    }
    let digits = text.chars().filter(|c| *c != '.').count().max(3);
    let display = SegmentDisplay { digits, ..READOUT };
    let rw = (size * 1.3).max(44.0);
    display.paint(&painter, panel.rect(x - rw / 2.0, y + size / 2.0 + 5.0, rw, 18.0), text);
    (out, resp.on_hover_text("Drag to set (Shift: fine), Ctrl+click: default"))
}

/// A readout for a value in the given units.
pub fn fmt_ms(v: f32) -> String {
    if v < 10.0 {
        format!("{v:.1}")
    } else {
        format!("{v:.0}")
    }
}
