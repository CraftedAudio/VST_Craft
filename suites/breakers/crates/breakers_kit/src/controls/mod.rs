//! Hardware controls bound to plugin parameters.
//!
//! Every control takes the parameter, the `ParamSetter` and its screen rect (usually from
//! [`crate::Panel::rect`] or [`crate::Panel::square`]) and draws nothing but the control itself:
//! labels belong to the faceplate. Controls are generic over the parameter type, so the same
//! knob drives a float, an integer or an enum (stepped knobs snap to their positions).
//!
//! Mouse handling is the same everywhere:
//! - drag vertically to turn (Shift for fine adjustments)
//! - mouse wheel steps (one position at a time on stepped controls)
//! - double-click to type a value
//! - Ctrl+click (Cmd+click on macOS) resets to the default
//! - hovering or dragging shows the value

mod display;
mod fader;
mod knob;
mod meter;
mod switch;

pub use display::{SegmentDisplay, SegmentReadout};
pub use fader::Fader;
pub use knob::{dial_angle, paint_knob, DialScale, HwKnob, KnobLook, KnobStyle};
pub use meter::{db48_position, gr20_position, led, led_ladder, vu_position, Needle, VuMeter, VuScale};
pub use switch::{LampButton, Toggle};

use egui::{pos2, vec2, Color32, CornerRadius, FontId, Id, LayerId, Order, Rect, Response, Stroke, StrokeKind, Ui};
use nice_plug::prelude::*;

const FINE_FACTOR: f32 = 0.15;
const WHEEL_STEP: f32 = 0.02;

#[derive(Clone, Copy, Default)]
struct DragState {
    start: f32,
    accumulated: f32,
}

/// Which way a drag moves the value.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Axis {
    /// Up increases (knobs, vertical faders).
    Vertical,
    /// Right increases (horizontal faders).
    Horizontal,
}

/// The standard mouse handling for a continuous or stepped control. `travel` is how many screen
/// points of drag cover the whole range.
pub fn drive<P: Param>(ui: &mut Ui, response: &Response, param: &P, setter: &ParamSetter, axis: Axis, travel: f32) {
    let drag_id = response.id.with("hw_drag");
    let modifiers = ui.input(|i| i.modifiers);

    if response.drag_started() {
        setter.begin_set_parameter(param);
        let state = DragState { start: param.unmodulated_normalized_value(), accumulated: 0.0 };
        ui.data_mut(|d| d.insert_temp(drag_id, state));
    }
    if response.dragged() {
        let mut state: DragState = ui.data(|d| d.get_temp(drag_id)).unwrap_or_default();
        let delta = response.drag_delta();
        let moved = match axis {
            Axis::Vertical => -delta.y,
            Axis::Horizontal => delta.x,
        };
        let speed = if modifiers.shift { FINE_FACTOR } else { 1.0 } / travel.max(1.0);
        state.accumulated += moved * speed;
        setter.set_parameter_normalized(param, (state.start + state.accumulated).clamp(0.0, 1.0));
        ui.data_mut(|d| d.insert_temp(drag_id, state));
    }
    if response.drag_stopped() {
        setter.end_set_parameter(param);
        ui.data_mut(|d| d.remove::<DragState>(drag_id));
    }

    if response.clicked() && modifiers.command {
        set_once(setter, param, param.default_normalized_value());
    }

    if response.hovered() {
        let scroll = ui.input(|i| i.smooth_scroll_delta.y);
        if scroll.abs() > 0.0 {
            let norm = param.unmodulated_normalized_value();
            let target = match param.step_count() {
                Some(steps) if steps <= 24 => {
                    let i = (norm * steps as f32).round() + scroll.signum();
                    i.clamp(0.0, steps as f32) / steps as f32
                }
                _ => norm + scroll.signum() * WHEEL_STEP * if modifiers.shift { FINE_FACTOR } else { 1.0 },
            };
            set_once(setter, param, target.clamp(0.0, 1.0));
        }
    }

    let mut entry_ui = ui.new_child(egui::UiBuilder::new().max_rect(response.rect));
    craft_gui::knob::value_entry(&mut entry_ui, response, &[param], setter);
}

/// One complete automation gesture setting a normalized value.
pub fn set_once<P: Param>(setter: &ParamSetter, param: &P, normalized: f32) {
    setter.begin_set_parameter(param);
    setter.set_parameter_normalized(param, normalized);
    setter.end_set_parameter(param);
}

/// The step index and step count of a stepped parameter (continuous ones count as one step).
pub fn step_of<P: Param>(param: &P) -> (usize, usize) {
    let steps = param.step_count().unwrap_or(1).max(1);
    let i = (param.unmodulated_normalized_value() * steps as f32).round() as usize;
    (i.min(steps), steps)
}

/// Shows the parameter's value in a small readout above `rect` while the control is hovered or
/// dragged.
pub fn value_tip<P: Param>(ui: &Ui, response: &Response, param: &P) {
    if !(response.hovered() || response.dragged()) {
        return;
    }
    let text = param.to_string();
    let painter = ui.ctx().layer_painter(LayerId::new(Order::Tooltip, Id::unique("breakers_value_tip")));
    let font = FontId::monospace(11.0);
    let galley = painter.layout_no_wrap(text, font, Color32::from_gray(235));
    let size = galley.size() + vec2(10.0, 4.0);
    let rect = response.rect;
    let mut at = pos2(rect.center().x - size.x / 2.0, rect.top() - size.y - 2.0);
    at.y = at.y.max(ui.clip_rect().top());
    let tip = Rect::from_min_size(at, size);
    painter.rect_filled(tip, CornerRadius::same(3), Color32::from_black_alpha(215));
    painter.rect_stroke(tip, CornerRadius::same(3), Stroke::new(1.0, Color32::from_gray(90)), StrokeKind::Inside);
    painter.galley(tip.min + vec2(5.0, 2.0), galley, Color32::from_gray(235));
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Event, Modifiers, PointerButton, Pos2, RawInput};
    use nice_plug::context::gui::GuiContextInner;
    use nice_plug::prelude::PluginApi;
    use nice_plug::params::internals::ParamPtr;
    use std::sync::Mutex;

    /// Records what a control sends to the host.
    #[derive(Default)]
    struct FakeHost {
        log: Mutex<Vec<String>>,
    }

    impl GuiContextInner for FakeHost {
        fn plugin_api(&self) -> PluginApi {
            PluginApi::Clap
        }
        unsafe fn raw_begin_set_parameter(&self, _: ParamPtr) {
            self.log.lock().unwrap().push("begin".into());
        }
        unsafe fn raw_set_parameter_normalized(&self, _: ParamPtr, normalized: f32) {
            self.log.lock().unwrap().push(format!("{normalized:.3}"));
        }
        unsafe fn raw_end_set_parameter(&self, _: ParamPtr) {
            self.log.lock().unwrap().push("end".into());
        }
        fn get_state(&self) -> nice_plug::plugin::PluginState {
            unimplemented!()
        }
        fn set_state(&self, _: nice_plug::plugin::PluginState) {}
        fn request_restart(&self) {}
    }

    fn frame(ctx: &egui::Context, events: Vec<Event>, show: &mut dyn FnMut(&mut Ui)) {
        let input = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(400.0, 300.0))),
            events,
            ..Default::default()
        };
        let mut output = ctx.run_ui(input, |ui| show(ui));
        output.textures_delta.clear();
    }

    fn button(pos: Pos2, pressed: bool) -> Event {
        Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE }
    }

    /// Drags from `from` to `to` over a control drawn by `show`, returning the host log.
    fn drag(from: Pos2, to: Pos2, show: &mut dyn FnMut(&mut Ui, &ParamSetter)) -> Vec<String> {
        let host = FakeHost::default();
        let setter = ParamSetter::new(&host);
        let ctx = egui::Context::default();
        let mut draw = |ui: &mut Ui| show(ui, &setter);
        frame(&ctx, vec![Event::PointerMoved(from)], &mut draw);
        frame(&ctx, vec![button(from, true)], &mut draw);
        for i in 1..=10 {
            let p = from + (to - from) * i as f32 / 10.0;
            frame(&ctx, vec![Event::PointerMoved(p)], &mut draw);
        }
        frame(&ctx, vec![button(to, false)], &mut draw);
        let log = host.log.lock().unwrap().clone();
        log
    }

    fn click(at: Pos2, show: &mut dyn FnMut(&mut Ui, &ParamSetter)) -> Vec<String> {
        drag(at, at, show)
    }

    const RECT: Rect = Rect { min: Pos2::new(100.0, 100.0), max: Pos2::new(200.0, 200.0) };

    #[test]
    fn dragging_a_knob_up_raises_its_value_in_one_gesture() {
        let param = FloatParam::new("Gain", 0.0, FloatRange::Linear { min: -24.0, max: 24.0 });
        let log = drag(pos2(150.0, 150.0), pos2(150.0, 100.0), &mut |ui, setter| {
            HwKnob::new(&param, setter).show(ui, RECT);
        });
        assert_eq!(log.first().map(String::as_str), Some("begin"), "{log:?}");
        assert_eq!(log.last().map(String::as_str), Some("end"), "{log:?}");
        let last: f32 = log[log.len() - 2].parse().unwrap();
        // 50 points of a 250 point travel, less the few points egui needs to recognize a drag
        assert!((0.66..=0.7).contains(&last), "{log:?}");
    }

    #[test]
    fn a_fader_follows_the_pointer() {
        let param = FloatParam::new("Level", 0.0, FloatRange::Linear { min: 0.0, max: 1.0 });
        let rect = Rect::from_min_size(pos2(100.0, 50.0), vec2(30.0, 200.0));
        let log = drag(pos2(115.0, 245.0), pos2(115.0, 145.0), &mut |ui, setter| {
            Fader::new(&param, setter).show(ui, rect);
        });
        let last: f32 = log[log.len() - 2].parse().unwrap();
        let travel = 200.0 - (30.0f32 * 0.55).min(200.0 * 0.18);
        assert!((last - 100.0 / travel).abs() < 0.06, "{log:?}");
    }

    #[test]
    fn switches_flip_and_buttons_toggle() {
        let param = BoolParam::new("On", false);
        let log = click(pos2(150.0, 120.0), &mut |ui, setter| {
            Toggle::new(&param, setter).show(ui, RECT);
        });
        assert_eq!(log, ["begin", "1.000", "end"]);
        let log = click(pos2(150.0, 150.0), &mut |ui, setter| {
            LampButton::new(&param, setter).show(ui, RECT);
        });
        assert_eq!(log, ["begin", "1.000", "end"]);
    }

    #[test]
    fn a_three_position_switch_moves_toward_the_clicked_half() {
        #[derive(Enum, PartialEq, Clone, Copy, Debug)]
        enum Mode {
            Low,
            Mid,
            High,
        }
        let param = EnumParam::new("Mode", Mode::Mid);
        let up = click(pos2(150.0, 110.0), &mut |ui, setter| {
            Toggle::new(&param, setter).show(ui, RECT);
        });
        assert_eq!(up, ["begin", "1.000", "end"]);
        let down = click(pos2(150.0, 190.0), &mut |ui, setter| {
            Toggle::new(&param, setter).show(ui, RECT);
        });
        assert_eq!(down, ["begin", "0.000", "end"]);
    }
}
