//! The expert section: side chain source and filters, side chain gain/mix per channel, and wet
//! and dry levels.

use crate::params::{ChannelMode, LatchParams, SC_FILTER_MAX, SC_FILTER_MIN};
use egui::{pos2, vec2, Align2, FontId, Rect, RichText, Sense, Shape, Stroke, Ui};
use craft_dsp::units;
use craft_gui::theme::{self, with_alpha};
use craft_gui::widgets::{param_toggle, set_param, toggle_button};
use craft_gui::Knob;
use nice_plug::prelude::*;

fn x_of(rect: Rect, f: f32) -> f32 {
    rect.left() + (f / SC_FILTER_MIN).ln() / (SC_FILTER_MAX / SC_FILTER_MIN).ln() * rect.width()
}

fn freq_of(rect: Rect, x: f32) -> f32 {
    SC_FILTER_MIN * (SC_FILTER_MAX / SC_FILTER_MIN).powf(((x - rect.left()) / rect.width()).clamp(0.0, 1.0))
}

#[derive(Clone, Copy, PartialEq, Default)]
enum Grab {
    #[default]
    Hp,
    Lp,
    Both(f32, f32),
}

/// The 48 dB/oct high and low pass filter controller: drag the triangles, or the area between
/// them (or hold Alt) to move both. At the far ends the filters are off.
fn filter_slider(ui: &mut Ui, setter: &ParamSetter, params: &LatchParams, width: f32) {
    let (rect, response) = ui.allocate_exact_size(vec2(width, 44.0), Sense::click_and_drag());
    let track = Rect::from_min_max(pos2(rect.left() + 8.0, rect.top() + 18.0), pos2(rect.right() - 8.0, rect.top() + 30.0));
    let hp = params.sc_hp.value();
    let lp = params.sc_lp.value().max(hp);
    let (xh, xl) = (x_of(track, hp), x_of(track, lp));
    let id = ui.scope_id().with("sc_filter_grab");
    let alt = ui.input(|i| i.modifiers.alt);

    if response.drag_started() {
        if let Some(p) = ui.input(|i| i.pointer.press_origin()) {
            let grab = if alt || (p.x > xh + 6.0 && p.x < xl - 6.0) {
                Grab::Both(hp, lp)
            } else if (p.x - xh).abs() <= (p.x - xl).abs() {
                Grab::Hp
            } else {
                Grab::Lp
            };
            setter.begin_set_parameter(&params.sc_hp);
            setter.begin_set_parameter(&params.sc_lp);
            ui.data_mut(|d| d.insert_temp(id, (grab, p.x)));
        }
    }
    if let (Some((grab, x0)), Some(p)) = (ui.data(|d| d.get_temp::<(Grab, f32)>(id)), response.interact_pointer_pos()) {
        if response.dragged() {
            match grab {
                Grab::Hp => setter.set_parameter(&params.sc_hp, freq_of(track, p.x).min(lp)),
                Grab::Lp => setter.set_parameter(&params.sc_lp, freq_of(track, p.x).max(hp)),
                Grab::Both(h0, l0) => {
                    let ratio = freq_of(track, x_of(track, h0) + p.x - x0) / h0;
                    let ratio = ratio.clamp(SC_FILTER_MIN / h0, SC_FILTER_MAX / l0);
                    setter.set_parameter(&params.sc_hp, h0 * ratio);
                    setter.set_parameter(&params.sc_lp, l0 * ratio);
                }
            }
        }
    }
    if response.drag_stopped() && ui.data_mut(|d| d.remove_temp::<(Grab, f32)>(id)).is_some() {
        setter.end_set_parameter(&params.sc_hp);
        setter.end_set_parameter(&params.sc_lp);
    }
    if response.double_clicked() {
        set_param(setter, &params.sc_hp, SC_FILTER_MIN);
        set_param(setter, &params.sc_lp, SC_FILTER_MAX);
    }

    let painter = ui.painter_at(rect);
    painter.rect_filled(track, 3.0, theme::DISPLAY_BG);
    painter.rect_filled(Rect::from_min_max(pos2(xh, track.top()), pos2(xl, track.bottom())), 3.0, with_alpha(theme::ACTIVE, 0.35));
    for (x, up) in [(xh, true), (xl, false)] {
        let tri = if up {
            vec![pos2(x, track.top() - 1.0), pos2(x - 7.0, track.top() - 11.0), pos2(x + 7.0, track.top() - 11.0)]
        } else {
            vec![pos2(x, track.bottom() + 1.0), pos2(x - 7.0, track.bottom() + 11.0), pos2(x + 7.0, track.bottom() + 11.0)]
        };
        painter.add(Shape::convex_polygon(tri, theme::ACCENT, Stroke::NONE));
    }
    let label = |f: f32, off: bool| if off { "Off".to_string() } else { units::format_freq(f as f64) };
    painter.text(pos2(rect.left() + 2.0, rect.top()), Align2::LEFT_TOP, format!("HP {}", label(hp, hp <= SC_FILTER_MIN * 1.01)), FontId::proportional(10.0), theme::TEXT_DIM);
    painter.text(pos2(rect.right() - 2.0, rect.top()), Align2::RIGHT_TOP, format!("LP {}", label(lp, lp >= SC_FILTER_MAX * 0.99)), FontId::proportional(10.0), theme::TEXT_DIM);
    response.on_hover_text("Drag the triangles, or the area between them (or Alt+drag) to move both. Double-click to turn both off");
}

pub fn show(ui: &mut Ui, setter: &ParamSetter, params: &LatchParams, stereo: bool) {
    ui.spacing_mut().item_spacing.x = 14.0;
    ui.vertical(|ui| {
        ui.label(RichText::new("SIDE CHAIN").size(10.0).color(theme::TEXT_DIM));
        ui.horizontal(|ui| {
            let ext = params.sc_ext.value();
            for (label, v) in [("In", false), ("Ext", true)] {
                if toggle_button(ui, ext == v, label, theme::ACTIVE).clicked() {
                    set_param(setter, &params.sc_ext, v);
                }
            }
            param_toggle(ui, setter, &params.sc_audition, "Audition", theme::ACCENT).on_hover_text("Listen to the side chain signal");
        });
        filter_slider(ui, setter, params, 250.0);
    });
    if stereo {
        let ms = params.channel_mode.value() == ChannelMode::MidSide;
        let (a, b) = if ms { ("MID", "SIDE") } else { ("LEFT", "RIGHT") };
        ui.add(Knob::new(&params.sc_gain_l, setter, a).bipolar().pan_ring(&params.sc_mix_l).diameter(46.0))
            .on_hover_text("Side chain level for this detector. Ring: which input it listens to (both centered = fully linked)");
        ui.add(Knob::new(&params.sc_gain_r, setter, b).bipolar().pan_ring(&params.sc_mix_r).diameter(46.0))
            .on_hover_text("Side chain level for this detector. Ring: which input it listens to");
    }
    let mut wet = Knob::new(&params.wet, setter, "WET").diameter(46.0);
    let mut dry = Knob::new(&params.dry, setter, "DRY").diameter(46.0);
    if stereo {
        wet = wet.pan_ring(&params.wet_pan);
        dry = dry.pan_ring(&params.dry_pan);
    }
    ui.add(wet).on_hover_text("Processed signal level (ring: pan)");
    ui.add(dry).on_hover_text("Unprocessed signal level, to dilute the effect (ring: pan)");
}
