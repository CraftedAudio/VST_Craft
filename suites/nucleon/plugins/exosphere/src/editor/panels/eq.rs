//! The Equalizer panel: spectrum, curves and nodes, with a HUD for the selected band or a table
//! of all bands.

use super::super::common::{self, lane_color};
use super::super::plot::{self, Plot};
use super::super::Ctx;
use super::nodes::{self, Node};
use super::{split, strip_ui};
use crate::modules::{EqBandParams, EqParams, EqShapeParam, SlopeParam};
use crate::params::ModuleKind;
use egui::{vec2, Align2, Color32, FontId, Rect, RichText, Ui};
use nice_plug::prelude::*;
use nucleon_dsp::eq::{curve_db, EqShape};
use nucleon_kit::theme::{self, band_color, with_alpha};
use nucleon_kit::widgets::{combo, hslider, icon, param_power, param_toggle, set, toggle, Knob};

/// Shape menu groups.
const GROUPS: [(&str, &[EqShapeParam]); 6] = [
    ("Bell", &[EqShapeParam::Bell, EqShapeParam::ProportionalQ, EqShapeParam::BandShelf]),
    ("Low Shelf", &[EqShapeParam::LowShelf, EqShapeParam::LowShelfGentle, EqShapeParam::LowShelfVintage, EqShapeParam::LowShelfResonant]),
    ("High Shelf", &[EqShapeParam::HighShelf, EqShapeParam::HighShelfGentle, EqShapeParam::HighShelfVintage, EqShapeParam::HighShelfResonant]),
    ("Low Cut", &[EqShapeParam::LowCut, EqShapeParam::LowCutResonant, EqShapeParam::LowCutBrickwall]),
    ("High Cut", &[EqShapeParam::HighCut, EqShapeParam::HighCutResonant, EqShapeParam::HighCutBrickwall]),
    ("Surgical (Digital)", &[EqShapeParam::SurgicalBell, EqShapeParam::SurgicalLowShelf, EqShapeParam::SurgicalHighShelf, EqShapeParam::SurgicalLowCut, EqShapeParam::SurgicalHighCut]),
];

fn params<'a>(c: &Ctx<'a>, kind: ModuleKind) -> &'a EqParams {
    if kind == ModuleKind::Equalizer1 {
        &c.params.eq1
    } else {
        &c.params.eq2
    }
}

/// The default shape for a node added at a frequency.
fn default_shape(freq: f32, bands: &[EqBandParams]) -> EqShapeParam {
    let has = |s: EqShapeParam| bands.iter().any(|b| b.on.value() && b.shape.value() == s);
    if freq < 100.0 && !has(EqShapeParam::LowShelfGentle) {
        EqShapeParam::LowShelfGentle
    } else if freq > 8000.0 && !has(EqShapeParam::HighShelfGentle) {
        EqShapeParam::HighShelfGentle
    } else {
        EqShapeParam::ProportionalQ
    }
}

pub fn shape_menu(ui: &mut Ui, c: &Ctx, p: &EnumParam<EqShapeParam>, digital: bool, id: impl std::hash::Hash + std::fmt::Debug) {
    let cur = p.value();
    egui::ComboBox::from_id_salt(id).width(150.0).selected_text(cur.name()).show_ui(ui, |ui| {
        for (group, shapes) in GROUPS {
            if group.starts_with("Surgical") && !digital {
                continue;
            }
            ui.label(RichText::new(group).size(10.0).color(theme::ACCENT));
            for &s in shapes {
                if ui.selectable_label(s == cur, format!("   {}", s.name())).clicked() && s != cur {
                    set(c.setter, p, s);
                }
            }
        }
    });
}

pub fn show(ui: &mut Ui, rect: Rect, c: &mut Ctx, kind: ModuleKind) {
    let k = kind.to_index();
    let content = common::header(ui, rect, c, kind, |ui, c| {
        let p = params(c, kind);
        let all = c.ui.view[k] == 1;
        if toggle(ui, all, "All Bands", theme::TEXT_DIM).clicked() {
            c.ui.view[k] = if all { 0 } else { 1 };
        }
        ui.add_space(6.0);
        hslider(ui, c.setter, &p.amount, 190.0, "Amount", theme::ACCENT, false).on_hover_text("Scales every band's gain (0 to 200 %)");
        ui.add_space(6.0);
        param_toggle(ui, c.setter, &p.digital, "Digital", theme::VIOLET).on_hover_text("Linear-phase filters (adds latency); unlocks Surgical shapes and per-band Phase");
    });
    let p = params(c, kind);
    let lane = common::lane(c, kind);
    let lane_bands = &p.lanes[lane].bands;
    let digital = p.digital.value();
    let amount = p.amount.value() / 100.0;
    let all_view = c.ui.view[k] == 1;
    let (display, controls) = split(content, if all_view { 170.0 } else { 132.0 });

    // Display
    let plot = Plot::new(display, 16.0, -16.0);
    let painter = ui.painter_at(display);
    plot::grid(&painter, &plot, 4.0, true);
    plot::spectrum(&painter, &plot, &c.an.output, &c.an.output.bins, c.sr, c.view.spectrum_tilt, 0.0, -96.0, with_alpha(theme::TEXT_DIM, 0.55), true);
    if c.view.show_peak_hold {
        plot::spectrum(&painter, &plot, &c.an.output, &c.an.output.peak, c.sr, c.view.spectrum_tilt, 0.0, -96.0, with_alpha(theme::TEXT_FAINT, 0.6), false);
    }
    if c.view.show_reference_spectrum {
        reference_spectrum(&painter, &plot, c);
    }
    let sr = c.sr as f64;
    let bands: Vec<nucleon_dsp::eq::EqBand> = lane_bands.iter().map(|b| b.band()).collect();
    // The other channel set, faintly
    if let Some(l) = c.params.lanes(kind) {
        if l.mode_for(kind) != nucleon_dsp::channels::ChannelMode::Stereo {
            let other: Vec<_> = p.lanes[1 - lane].bands.iter().map(|b| b.band()).collect();
            plot::curve(&painter, &plot, |f| curve_db(&other, amount, digital, sr, f), with_alpha(lane_color(1 - lane), 0.5), 1.2);
        }
    }
    let selected = c.ui.band[k].filter(|&b| b < 8 && lane_bands[b].on.value());
    if let Some(b) = selected {
        let one = [bands[b]];
        plot::curve_fill(&painter, &plot, |f| curve_db(&one, amount, digital, sr, f), with_alpha(band_color(b), 0.18));
        plot::curve(&painter, &plot, |f| curve_db(&one, amount, digital, sr, f), band_color(b), 1.4);
    }
    if (amount - 1.0).abs() > 0.01 {
        plot::curve(&painter, &plot, |f| curve_db(&bands, 1.0, digital, sr, f), with_alpha(theme::TEXT_DIM, 0.5), 1.2);
    }
    plot::curve(&painter, &plot, |f| curve_db(&bands, amount, digital, sr, f), Color32::WHITE, 2.0);

    let node_list: Vec<Node> = lane_bands
        .iter()
        .enumerate()
        .map(|(i, b)| {
            let shape = b.shape.value().shape();
            let cut = shape.is_cut();
            Node {
                on: &b.on,
                freq: &b.freq,
                gain: (!cut).then_some(&b.gain),
                q: shape.has_q().then_some(&b.q),
                color: band_color(i),
                draw_db: cut.then_some(0.0),
                label: format!("{}", i + 1),
            }
        })
        .collect();
    let mut sel = c.ui.band[k];
    let ev = nodes::edit(ui, &plot, c, &node_list, &mut sel, c.view.alt_solo_q);
    c.ui.band[k] = sel;
    if let Some((f, g)) = ev.add {
        if let Some(i) = lane_bands.iter().position(|b| !b.on.value()) {
            let b = &lane_bands[i];
            set(c.setter, &b.shape, default_shape(f, lane_bands));
            set(c.setter, &b.freq, f);
            set(c.setter, &b.gain, g.clamp(-30.0, 15.0));
            set(c.setter, &b.q, 0.71);
            set(c.setter, &b.on, true);
            c.ui.band[k] = Some(i);
        } else {
            c.ui.flash("All eight bands are in use");
        }
    }
    if let Some(i) = ev.remove {
        set(c.setter, &lane_bands[i].on, false);
        if c.ui.band[k] == Some(i) {
            c.ui.band[k] = None;
        }
    }
    let audition_slot = if kind == ModuleKind::Equalizer1 { 0 } else { 1 };
    let hud_solo = c.ui.view[k] == 2;
    let mut audition = ev.audition;
    if hud_solo {
        if let Some(b) = c.ui.band[k] {
            let band = &lane_bands[b];
            audition = Some((band.freq.value(), if band.shape.value().shape() == EqShape::Bell { band.q.value() } else { 0.8 }));
        }
    }
    c.shared.audition[audition_slot].set(audition);
    if lane_bands.iter().all(|b| !b.on.value()) {
        painter.text(display.center(), Align2::CENTER_CENTER, "Double-click to add a band", FontId::proportional(13.0), theme::TEXT_DIM);
    }

    // Controls
    let mut strip = strip_ui(ui, controls);
    if all_view {
        all_bands(&mut strip, c, lane_bands, digital, kind);
    } else if let Some(b) = c.ui.band[k].filter(|&b| b < 8) {
        hud(&mut strip, c, &lane_bands[b], b, digital, kind);
    } else {
        super::note(&mut strip, "Select a band, or double-click the display to add one. Drag to move, mouse wheel for Q, Alt+click to listen, right-click to remove.");
    }
}

fn hud(ui: &mut Ui, c: &mut Ctx, b: &EqBandParams, index: usize, digital: bool, kind: ModuleKind) {
    let k = kind.to_index();
    let color = band_color(index);
    ui.vertical(|ui| {
        ui.label(RichText::new(format!("Band {}", index + 1)).strong().color(color));
        ui.horizontal(|ui| {
            param_power(ui, c.setter, &b.on, 22.0);
            let solo = c.ui.view[k] == 2;
            if icon(ui, "S", solo, theme::SOLO, 22.0).on_hover_text("Listen to this band's region").clicked() {
                c.ui.view[k] = if solo { 0 } else { 2 };
            }
            if icon(ui, "×", false, theme::WARN, 22.0).on_hover_text("Remove the band").clicked() {
                set(c.setter, &b.on, false);
                c.ui.band[k] = None;
            }
        });
        shape_menu(ui, c, &b.shape, digital, (k, index, "shape"));
    });
    ui.add_space(14.0);
    let shape = b.shape.value().shape();
    Knob::new(&b.freq, c.setter, "FREQ").color(color).size(48.0).show(ui);
    Knob::new(&b.gain, c.setter, "GAIN").color(color).size(48.0).bipolar().enabled(shape.has_gain()).show(ui);
    if shape.has_slope() {
        ui.vertical(|ui| {
            ui.add_space(12.0);
            ui.label(RichText::new("SLOPE").size(10.0).color(theme::TEXT_DIM));
            combo(ui, (k, index, "slope"), c.setter, &b.slope, 96.0);
            let _ = SlopeParam::S6;
        });
    } else {
        Knob::new(&b.q, c.setter, "Q").color(color).size(48.0).enabled(shape.has_q()).show(ui);
    }
    if digital {
        Knob::new(&b.phase, c.setter, "PHASE").color(theme::VIOLET).size(48.0).show(ui).on_hover_text("0 % linear phase, 100 % minimum phase");
    }
    ui.add_space(14.0);
    ui.vertical(|ui| {
        ui.label(RichText::new("Bands").size(10.0).color(theme::TEXT_DIM));
        ui.horizontal_wrapped(|ui| {
            ui.set_max_width(220.0);
            for i in 0..8 {
                if toggle(ui, c.ui.band[k] == Some(i), &format!("{}", i + 1), band_color(i)).clicked() {
                    c.ui.band[k] = Some(i);
                }
            }
        });
    });
}

fn all_bands(ui: &mut Ui, c: &mut Ctx, bands: &[EqBandParams], digital: bool, kind: ModuleKind) {
    let k = kind.to_index();
    let w = (ui.available_width() / 8.0 - 6.0).max(80.0);
    for (i, b) in bands.iter().enumerate() {
        ui.vertical(|ui| {
            ui.set_width(w);
            ui.horizontal(|ui| {
                param_power(ui, c.setter, &b.on, 20.0);
                ui.label(RichText::new(format!("Band {}", i + 1)).color(band_color(i)).strong());
            });
            ui.scope(|ui| {
                ui.set_max_width(w);
                shape_menu(ui, c, &b.shape, digital, (k, i, "all_shape"));
            });
            nucleon_kit::widgets::labelled_box(ui, c.setter, &b.freq, "Freq", w - 6.0);
            nucleon_kit::widgets::labelled_box(ui, c.setter, &b.gain, "Gain", w - 6.0);
            nucleon_kit::widgets::labelled_box(ui, c.setter, &b.q, "Q", w - 6.0);
        });
        ui.add_space(4.0);
    }
    let _ = vec2;
}

/// The selected reference track's long-term spectrum, on the analyzer's scale.
fn reference_spectrum(painter: &egui::Painter, plot: &Plot, c: &Ctx) {
    let Some(path) = c.ui.reference.playing.clone() else { return };
    let Some(audio) = c.ui.reference.get(&path) else { return };
    let grid = &audio.spectrum;
    if grid.len() != craft_dsp::eqfit::GRID_POINTS {
        return;
    }
    let offset = 20.0 * (8192.0f32 / 4.0).log10();
    let rect = plot.rect;
    let pts: Vec<egui::Pos2> = (0..grid.len())
        .map(|i| {
            let f = craft_dsp::eqfit::grid_freq(i);
            let v = grid[i] - offset + c.view.spectrum_tilt * (f / 1000.0).log2() as f32;
            egui::pos2(plot.x(f), rect.top() + (-v / 96.0).clamp(0.0, 1.0) * rect.height())
        })
        .collect();
    painter.add(egui::Shape::line(pts, egui::Stroke::new(1.3, with_alpha(theme::GOLD, 0.8))));
}
