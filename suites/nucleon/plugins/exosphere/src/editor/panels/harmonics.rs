//! The Harmonics panel: crossover or post-filter view, and the band controls.

use nice_plug::prelude::Enum;
use super::super::common;
use super::super::plot::{self, Plot};
use super::super::Ctx;
use super::dynamics::view_selector;
use super::{split, strip_ui};
use crate::params::ModuleKind;
use egui::{pos2, vec2, Rect, RichText, Sense, Stroke, Ui};
use nucleon_kit::theme::{self, band_color, with_alpha};
use nucleon_kit::widgets::{combo, param_power, param_toggle, Knob};

const KIND: ModuleKind = ModuleKind::Harmonics;

pub fn show(ui: &mut Ui, rect: Rect, c: &mut Ctx) {
    let k = KIND.to_index();
    let content = common::header(ui, rect, c, KIND, |ui, c| {
        param_toggle(ui, c.setter, &c.params.harmonics.oversampling, "Oversampling", theme::ACCENT).on_hover_text("4x oversampling against aliasing (adds a little latency)");
        common::learn_button(ui, c, KIND);
        ui.add_space(6.0);
        view_selector(ui, c, KIND, &["Post Filter", "Crossover"]);
    });
    let p = &c.params.harmonics;
    let lane = common::lane(c, KIND);
    let bands = &p.lanes[lane].bands;
    let nb = p.xover.bands.value().clamp(1, 4) as usize;
    let (display, controls) = split(content, 150.0);

    if c.ui.view[k] == 0 {
        // Post filter: the added harmonics and the shelf that tames them
        let plot = Plot::new(display, 6.0, -24.0);
        let painter = ui.painter_at(display);
        plot::grid(&painter, &plot, 6.0, true);
        plot::spectrum(&painter, &plot, &c.an.output, &c.an.output.bins, c.sr, c.view.spectrum_tilt, 0.0, -96.0, with_alpha(theme::TEXT_DIM, 0.4), true);
        plot::spectrum(&painter, &plot, &c.an.harmonics, &c.an.harmonics.bins, c.sr, c.view.spectrum_tilt, 0.0, -96.0, theme::GOLD, true);
        let (pf, pg) = (p.post_freq.value() as f64, p.post_gain.value() as f64);
        let mut sos = craft_dsp::filter::Sos::identity();
        let sr = c.sr as f64;
        if pg < -0.01 {
            craft_dsp::filter::design_band(&craft_dsp::filter::BandDesign { shape: craft_dsp::filter::Shape::HighShelf, freq: pf, gain_db: pg, q: 1.0, slope_db: 12.0 }, sr, &mut sos);
        }
        plot::curve(&painter, &plot, |f| (20.0 * sos.magnitude(f, sr).max(1e-9).log10()) as f32, egui::Color32::WHITE, 2.0);
        let h = plot.pos(pf, pg as f32);
        let r = Rect::from_center_size(h, vec2(16.0, 16.0));
        let resp = ui.interact(r, ui.scope_id().with("post_handle"), Sense::drag());
        painter.circle_filled(h, if resp.hovered() || resp.dragged() { 8.0 } else { 6.0 }, theme::GOLD);
        if resp.drag_started() {
            c.setter.begin_set_parameter(&p.post_freq);
            c.setter.begin_set_parameter(&p.post_gain);
        }
        if resp.dragged() {
            if let Some(pt) = resp.interact_pointer_pos() {
                c.setter.set_parameter(&p.post_freq, (plot.freq(pt.x) as f32).clamp(1000.0, 20_000.0));
                c.setter.set_parameter(&p.post_gain, plot.db(pt.y).clamp(-24.0, 0.0));
            }
        }
        if resp.drag_stopped() {
            c.setter.end_set_parameter(&p.post_freq);
            c.setter.end_set_parameter(&p.post_gain);
        }
        painter.text(pos2(display.left() + 10.0, display.top() + 14.0), egui::Align2::LEFT_CENTER, "Gold: the harmonics being added. Drag the handle to shelve the processed highs.", egui::FontId::proportional(11.0), theme::TEXT_DIM);
        let _ = Stroke::NONE;
    } else {
        common::crossover(ui, display, c, KIND, &p.xover, &|b| Some(&bands[b].on));
    }

    let mut strip = strip_ui(ui, controls);
    for b in 0..nb {
        let bp = &bands[b];
        let col = band_color(b);
        nucleon_kit::widgets::section(&mut strip, "", |ui| {
            ui.horizontal(|ui| {
                param_power(ui, c.setter, &bp.on, 20.0);
                ui.label(RichText::new(format!("Band {}", b + 1)).color(col).strong());
            });
            combo(ui, ("hmode", b, lane), c.setter, &bp.character, 110.0);
            ui.horizontal(|ui| {
                Knob::new(&bp.amount, c.setter, "AMOUNT").size(40.0).color(col).show(ui);
                Knob::new(&bp.mix, c.setter, "MIX").size(40.0).color(col).show(ui);
            });
        });
    }
    strip.vertical(|ui| {
        ui.label(RichText::new("Crossover").size(10.0).color(theme::TEXT_DIM));
        combo(ui, "exc_xtype", c.setter, &p.xover.kind, 120.0);
        ui.add_space(6.0);
        nucleon_kit::widgets::labelled_box(ui, c.setter, &p.post_freq, "Post filter", 120.0);
        nucleon_kit::widgets::value_box(ui, c.setter, &p.post_gain, 120.0);
    });
}
