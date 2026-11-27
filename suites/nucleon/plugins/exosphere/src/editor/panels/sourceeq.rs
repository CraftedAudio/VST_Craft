//! The Source EQ panel: the four separated sources, each with level, power, solo and an EQ.

use nice_plug::prelude::Enum;
use super::super::plot::{self, Plot};
use super::super::{common, Ctx};
use super::nodes::{self, Node};
use super::{split, strip_ui};
use crate::modules::{StemShapeParam, STEM_NAMES};
use crate::params::ModuleKind;
use egui::{Align2, Color32, FontId, Rect, RichText, Ui};
use nucleon_dsp::separation::stem_response;
use nucleon_kit::theme::{self, band_color, with_alpha};
use nucleon_kit::widgets::{combo, icon, param_icon, param_power, set, toggle, value_box, Knob};

const KIND: ModuleKind = ModuleKind::SourceEq;
const STEM_COLORS: [Color32; 4] = [Color32::from_rgb(0x38, 0xd6, 0xe8), Color32::from_rgb(0xff, 0x8a, 0x4c), Color32::from_rgb(0xf5, 0xd0, 0x42), Color32::from_rgb(0xb0, 0x7c, 0xff)];

pub fn show(ui: &mut Ui, rect: Rect, c: &mut Ctx) {
    let k = KIND.to_index();
    let content = common::header(ui, rect, c, KIND, |_, _| {});
    let p = &c.params.source_eq;
    let stem = (c.ui.view[k] as usize).min(3);
    let (display, controls) = split(content, 150.0);

    // Source tabs across the top of the display
    let tabs = Rect::from_min_size(display.min, egui::vec2(display.width(), 30.0));
    let plot_rect = Rect::from_min_max(egui::pos2(display.left(), tabs.bottom() + 4.0), display.max);
    let mut row = ui.new_child(egui::UiBuilder::new().max_rect(tabs).layout(egui::Layout::left_to_right(egui::Align::Center)));
    for s in 0..4 {
        let sp = &p.stems[s];
        param_power(&mut row, c.setter, &sp.on, 20.0);
        if toggle(&mut row, stem == s, STEM_NAMES[s], STEM_COLORS[s]).clicked() {
            c.ui.view[k] = s as u8;
        }
        param_icon(&mut row, c.setter, &sp.solo, "S", theme::SOLO, 20.0).on_hover_text("Solo (several sources can be soloed together)");
        value_box(&mut row, c.setter, &sp.gain, 70.0);
        row.add_space(10.0);
    }

    let sp = &p.stems[stem];
    let plot = Plot::new(plot_rect, 18.0, -18.0);
    let painter = ui.painter_at(plot_rect);
    plot::grid(&painter, &plot, 6.0, true);
    plot::spectrum(&painter, &plot, &c.an.output, &c.an.output.bins, c.sr, c.view.spectrum_tilt, 0.0, -96.0, with_alpha(theme::TEXT_DIM, 0.4), true);
    let settings = match p.mode() {
        nucleon_dsp::separation::SeparatorMode::SourceEq(st) => st,
        _ => return,
    };
    let sr = c.sr as f64;
    let sos = craft_dsp::filter::Sos::identity();
    for s in 0..4 {
        if s != stem {
            let st = settings[s];
            plot::curve(&painter, &plot, |f| (20.0 * stem_response(&st, sr, f, &mut sos.clone()).log10()) as f32, with_alpha(STEM_COLORS[s], 0.35), 1.0);
        }
    }
    let st = settings[stem];
    plot::curve(&painter, &plot, |f| (20.0 * stem_response(&st, sr, f, &mut sos.clone()).log10()) as f32, STEM_COLORS[stem], 2.2);

    let list: Vec<Node> = sp
        .nodes
        .iter()
        .enumerate()
        .map(|(i, n)| {
            let cut = matches!(n.shape.value(), StemShapeParam::LowCut | StemShapeParam::HighCut);
            Node { on: &n.on, freq: &n.freq, gain: (!cut).then_some(&n.gain), q: Some(&n.q), color: band_color(i), draw_db: cut.then_some(0.0), label: format!("{}", i + 1) }
        })
        .collect();
    let mut sel = c.ui.band[k];
    let ev = nodes::edit(ui, &plot, c, &list, &mut sel, c.view.alt_solo_q);
    c.ui.band[k] = sel;
    if let Some((f, g)) = ev.add {
        if let Some(i) = sp.nodes.iter().position(|n| !n.on.value()) {
            let n = &sp.nodes[i];
            let shape = if f < 100.0 { StemShapeParam::LowShelf } else if f > 8000.0 { StemShapeParam::HighShelf } else { StemShapeParam::Bell };
            set(c.setter, &n.shape, shape);
            set(c.setter, &n.freq, f);
            set(c.setter, &n.gain, g.clamp(-18.0, 18.0));
            set(c.setter, &n.on, true);
            c.ui.band[k] = Some(i);
        } else {
            c.ui.flash("Each source has four EQ nodes");
        }
    }
    if let Some(i) = ev.remove {
        set(c.setter, &sp.nodes[i].on, false);
    }
    if sp.nodes.iter().all(|n| !n.on.value()) {
        painter.text(plot_rect.center(), Align2::CENTER_CENTER, format!("Double-click to EQ the {}", STEM_NAMES[stem].to_lowercase()), FontId::proportional(13.0), theme::TEXT_DIM);
    }

    let mut strip = strip_ui(ui, controls);
    Knob::new(&sp.gain, c.setter, "LEVEL").size(52.0).color(STEM_COLORS[stem]).bipolar().show(&mut strip);
    strip.add_space(10.0);
    if let Some(i) = c.ui.band[k].filter(|&i| i < 4) {
        let n = &sp.nodes[i];
        strip.vertical(|ui| {
            ui.label(RichText::new(format!("{} node {}", STEM_NAMES[stem], i + 1)).strong().color(band_color(i)));
            ui.horizontal(|ui| {
                param_power(ui, c.setter, &n.on, 20.0);
                if icon(ui, "×", false, theme::WARN, 20.0).clicked() {
                    set(c.setter, &n.on, false);
                }
            });
            combo(ui, ("stem_shape", stem, i), c.setter, &n.shape, 110.0);
        });
        Knob::new(&n.freq, c.setter, "FREQ").size(46.0).color(band_color(i)).show(&mut strip);
        Knob::new(&n.gain, c.setter, "GAIN").size(46.0).color(band_color(i)).bipolar().show(&mut strip);
        Knob::new(&n.q, c.setter, "Q").size(46.0).color(band_color(i)).show(&mut strip);
    } else {
        super::note(&mut strip, "Each source is separated from the mix and can be leveled and equalized on its own; untouched, the mix passes unchanged.");
    }
}
