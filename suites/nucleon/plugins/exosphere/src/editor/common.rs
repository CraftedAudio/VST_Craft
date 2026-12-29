//! Pieces every module panel shares: the module header (delta, channel mode, channel sets,
//! presets, reset), channel linking, module presets, and the multiband crossover display.

use super::plot::{self, Plot};
use super::{Ctx, Overlay};
use crate::factory::NOT_IN_PRESETS;
use crate::module_factory;
use crate::params::{ChannelModeParam, LaneSolo, ModuleKind, XoverParams};
use craft_gui::presets::{PresetFile, StoredValue, EXTENSION};
use egui::{pos2, vec2, Align, Align2, Color32, CornerRadius, FontId, Layout, Rect, RichText, Sense, Stroke, Ui, UiBuilder};
use nice_plug::prelude::*;
use nucleon_kit::theme::{self, band_color, with_alpha};
use nucleon_kit::widgets::{icon, param_icon, power, set, toggle};
use std::path::PathBuf;
use std::time::Instant;

pub const HEADER_H: f32 = 34.0;

/// The parameter ID prefix of a module.
pub fn prefix(kind: ModuleKind) -> &'static str {
    match kind {
        ModuleKind::Empty => "",
        ModuleKind::Equalizer1 => "eq1",
        ModuleKind::Equalizer2 => "eq2",
        ModuleKind::DynamicEq => "deq",
        ModuleKind::Dynamics => "dyn",
        ModuleKind::Harmonics => "exc",
        ModuleKind::StereoWidth => "img",
        ModuleKind::Microdynamics => "imp",
        ModuleKind::Maximizer => "max",
        ModuleKind::BassShaper => "bass",
        ModuleKind::Clarifier => "clr",
        ModuleKind::LowContrast => "lef",
        ModuleKind::MixRebalance => "reb",
        ModuleKind::MatchEq => "mtc",
        ModuleKind::ResonanceTamer => "spc",
        ModuleKind::TonalBalancer => "stb",
        ModuleKind::SourceEq => "stm",
        ModuleKind::PeakRestore => "unl",
        ModuleKind::RetroCompressor => "vcm",
        ModuleKind::RetroEq => "veq",
        ModuleKind::RetroLimiter => "vlm",
        ModuleKind::RetroTape => "vtp",
    }
}

fn module_ids<'a>(c: &'a Ctx, kind: ModuleKind) -> impl Iterator<Item = &'a (String, ParamPtr)> + 'a {
    let pre = format!("{}_", prefix(kind));
    c.ptrs.iter().filter(move |(id, _)| id.starts_with(&pre))
}

/// Resets every parameter of a module (except monitoring switches and its power).
pub fn reset_module(c: &Ctx, kind: ModuleKind) {
    let on_id = format!("{}_on", prefix(kind));
    for (id, p) in module_ids(c, kind) {
        if NOT_IN_PRESETS.contains(&id.as_str()) || *id == on_id {
            continue;
        }
        // SAFETY: the pointers come from the plugin's own parameters
        unsafe {
            let d = p.default_normalized_value();
            if (p.unmodulated_normalized_value() - d).abs() > 1e-7 {
                c.gui.raw_begin_set_parameter(*p);
                c.gui.raw_set_parameter_normalized(*p, d);
                c.gui.raw_end_set_parameter(*p);
            }
        }
    }
}

/// While Channel Link is on, channel B follows channel A.
pub fn mirror_linked_lanes(c: &Ctx, kind: ModuleKind) {
    let Some(lanes) = c.params.lanes(kind) else { return };
    if !lanes.link.value() || lanes.mode.value() == ChannelModeParam::Stereo {
        return;
    }
    let ids: Vec<&(String, ParamPtr)> = module_ids(c, kind).collect();
    for (id, a) in &ids {
        let Some(stem) = id.strip_suffix("_1") else { continue };
        let b_id = format!("{stem}_2");
        if let Some((_, b)) = ids.iter().find(|(i, _)| *i == b_id) {
            // SAFETY: see `reset_module`
            unsafe {
                let va = a.unmodulated_normalized_value();
                if (b.unmodulated_normalized_value() - va).abs() > 1e-7 {
                    c.gui.raw_begin_set_parameter(*b);
                    c.gui.raw_set_parameter_normalized(*b, va);
                    c.gui.raw_end_set_parameter(*b);
                }
            }
        }
    }
}

/// The channel set the panel edits.
pub fn lane(c: &Ctx, kind: ModuleKind) -> usize {
    match c.params.lanes(kind) {
        Some(l) if l.mode_for(kind) != nucleon_dsp::channels::ChannelMode::Stereo => c.ui.lane[kind.to_index()].min(1),
        _ => 0,
    }
}

/// Draws the module header and returns the content area below it. `extra` adds controls to
/// the header's right side (before Presets and Reset).
pub fn header(ui: &mut Ui, rect: Rect, c: &mut Ctx, kind: ModuleKind, extra: impl FnOnce(&mut Ui, &mut Ctx)) -> Rect {
    let bar = Rect::from_min_size(rect.min, vec2(rect.width(), HEADER_H));
    ui.painter().rect_filled(bar, CornerRadius::same(6), theme::PANEL);
    let mut row = ui.new_child(UiBuilder::new().max_rect(bar.shrink2(vec2(10.0, 4.0))).layout(Layout::left_to_right(Align::Center)));
    let ui = &mut row;
    ui.label(RichText::new(kind.name()).size(15.0).strong().color(theme::TEXT));
    ui.add_space(8.0);
    if let Some(h) = c.params.header(kind) {
        param_icon(ui, c.setter, h.delta, "Δ", theme::GOLD, 22.0).on_hover_text("Delta: hear only what this module changes");
    }
    if let Some(lanes) = c.params.lanes(kind) {
        let modes = kind.modes();
        if modes.len() > 1 {
            ui.add_space(8.0);
            let cur = lanes.mode.value();
            egui::ComboBox::from_id_salt(("mode", kind.to_index())).width(118.0).selected_text(cur.name()).show_ui(ui, |ui| {
                for &m in modes {
                    if ui.selectable_label(m == cur, m.name()).clicked() && m != cur {
                        set(c.setter, &lanes.mode, m);
                    }
                }
            });
        }
        let mode = lanes.mode_for(kind);
        if mode != nucleon_dsp::channels::ChannelMode::Stereo {
            let names = mode.lane_names();
            let k = kind.to_index();
            for l in 0..2 {
                ui.add_space(4.0);
                let on_param = if l == 0 { &lanes.lane_a } else { &lanes.lane_b };
                if power(ui, on_param.value(), 18.0).on_hover_text("Channel on/off").clicked() {
                    set(c.setter, on_param, !on_param.value());
                }
                let selected = c.ui.lane[k] == l;
                if toggle(ui, selected, names[l], if l == 0 { theme::ACCENT } else { theme::VIOLET }).clicked() {
                    c.ui.lane[k] = l;
                }
                let solo = lanes.lane_solo.value().lane() == Some(l);
                if icon(ui, "S", solo, theme::SOLO, 18.0).on_hover_text("Solo this channel").clicked() {
                    set(c.setter, &lanes.lane_solo, if solo { LaneSolo::Off } else if l == 0 { LaneSolo::A } else { LaneSolo::B });
                }
            }
            ui.add_space(4.0);
            let linked = lanes.link.value();
            if toggle(ui, linked, "Link", theme::TEXT_DIM).on_hover_text("Channel B follows channel A").clicked() {
                set(c.setter, &lanes.link, !linked);
            }
        }
    }
    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
        if ui.button("Reset").on_hover_text("Return every control of this module to its default").clicked() {
            reset_module(c, kind);
        }
        if ui.button("Presets").on_hover_text("Module presets").clicked() {
            c.ui.module_presets.open(kind);
            c.ui.overlay = Overlay::ModulePresets;
        }
        extra(ui, c);
    });
    mirror_linked_lanes(c, kind);
    Rect::from_min_max(pos2(rect.left(), bar.bottom() + 6.0), rect.max)
}

// ------------------------------------------------------------------------------------------
// Module presets
// ------------------------------------------------------------------------------------------

#[derive(Default)]
pub struct ModulePresets {
    pub kind: Option<ModuleKind>,
    pub name: String,
    pub entries: Vec<PathBuf>,
    pub message: String,
}

/// Where the user's module presets are kept, inside the presets folder. They aren't whole chains,
/// so the chain preset browser leaves the folder out.
pub const MODULE_FOLDER: &str = "Modules";

fn module_dir(kind: ModuleKind) -> Option<PathBuf> {
    craft_gui::presets::presets_dir(crate::factory::PLUGIN).map(|d| d.join(MODULE_FOLDER).join(kind.name()))
}

impl ModulePresets {
    pub fn open(&mut self, kind: ModuleKind) {
        self.kind = Some(kind);
        self.message.clear();
        self.refresh();
    }

    fn refresh(&mut self) {
        self.entries.clear();
        if let Some(dir) = self.kind.and_then(module_dir) {
            if let Ok(rd) = std::fs::read_dir(dir) {
                self.entries = rd.flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|e| e == EXTENSION)).collect();
                self.entries.sort();
            }
        }
    }
}

/// The module presets window: the built-in presets, then the user's own.
pub fn module_presets(ui: &mut Ui, c: &mut Ctx) {
    let Some(kind) = c.ui.module_presets.kind else { return };
    ui.label(RichText::new(format!("{} presets", kind.name())).strong());
    ui.add_space(4.0);
    let entries = c.ui.module_presets.entries.clone();
    egui::ScrollArea::vertical().max_height(320.0).auto_shrink([false, true]).show(ui, |ui| {
        ui.label(RichText::new("FACTORY").size(10.5).color(theme::GOLD));
        for preset in module_factory::presets(kind) {
            if ui.selectable_label(false, preset.name).clicked() {
                apply_module_preset(c, kind, &module_factory::to_file(kind, preset));
                c.ui.module_presets.message = format!("Loaded \"{}\"", preset.name);
            }
            ui.add_space(-7.0);
            ui.horizontal_wrapped(|ui| {
                ui.add_space(6.0);
                ui.label(RichText::new(preset.description).size(11.0).color(theme::TEXT_DIM));
            });
        }
        ui.add_space(8.0);
        ui.label(RichText::new("YOUR PRESETS").size(10.5).color(theme::GOLD));
        if entries.is_empty() {
            ui.label(RichText::new("None yet: save the current settings below").size(11.0).color(theme::TEXT_DIM));
        }
        for path in &entries {
            let name = path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
            ui.horizontal(|ui| {
                if ui.selectable_label(false, &name).clicked() {
                    match PresetFile::load(path) {
                        Ok(p) => {
                            apply_module_preset(c, kind, &p);
                            c.ui.module_presets.message = format!("Loaded \"{name}\"");
                        }
                        Err(e) => c.ui.module_presets.message = e,
                    }
                }
                if ui.small_button("×").on_hover_text("Delete").clicked() {
                    let _ = std::fs::remove_file(path);
                    c.ui.module_presets.refresh();
                }
            });
        }
    });
    ui.separator();
    ui.horizontal(|ui| {
        ui.add(egui::TextEdit::singleline(&mut c.ui.module_presets.name).hint_text("Preset name").desired_width(180.0));
        if ui.button("Save").clicked() {
            let name: String = c.ui.module_presets.name.chars().filter(|ch| ch.is_alphanumeric() || " -_()&".contains(*ch)).collect();
            if let (false, Some(dir)) = (name.trim().is_empty(), module_dir(kind)) {
                let mut p = PresetFile::new("Exosphere", env!("CARGO_PKG_VERSION"), name.trim());
                for (id, ptr) in module_ids(c, kind) {
                    if NOT_IN_PRESETS.contains(&id.as_str()) {
                        continue;
                    }
                    // SAFETY: see `reset_module`
                    let stored = unsafe {
                        StoredValue {
                            value: ptr.unmodulated_plain_value(),
                            text: matches!(ptr, ParamPtr::EnumParam(_)).then(|| ptr.normalized_value_to_string(ptr.unmodulated_normalized_value(), false)),
                        }
                    };
                    p.params.insert(id.clone(), stored);
                }
                let path = dir.join(format!("{}.{EXTENSION}", name.trim()));
                c.ui.module_presets.message = match p.save(&path) {
                    Ok(()) => format!("Saved \"{}\"", name.trim()),
                    Err(e) => e,
                };
                c.ui.module_presets.refresh();
            }
        }
        if ui.button("Close").clicked() {
            c.ui.overlay = Overlay::None;
        }
    });
    if !c.ui.module_presets.message.is_empty() {
        ui.label(RichText::new(&c.ui.module_presets.message).size(11.0).color(theme::ACCENT));
    }
}

fn apply_module_preset(c: &Ctx, kind: ModuleKind, p: &PresetFile) {
    for (id, ptr) in module_ids(c, kind) {
        if NOT_IN_PRESETS.contains(&id.as_str()) {
            continue;
        }
        // SAFETY: see `reset_module`
        unsafe {
            let n = match p.params.get(id) {
                Some(v) => match (&v.text, ptr) {
                    (Some(t), ParamPtr::EnumParam(_)) => ptr.string_to_normalized_value(t).unwrap_or_else(|| ptr.preview_normalized(v.value)),
                    _ => ptr.preview_normalized(v.value),
                },
                None => ptr.default_normalized_value(),
            };
            if (ptr.unmodulated_normalized_value() - n).abs() > 1e-7 {
                c.gui.raw_begin_set_parameter(*ptr);
                c.gui.raw_set_parameter_normalized(*ptr, n);
                c.gui.raw_end_set_parameter(*ptr);
            }
        }
    }
}

// ------------------------------------------------------------------------------------------
// The crossover display of the multiband modules
// ------------------------------------------------------------------------------------------

/// What the crossover display reports back.
pub struct XoverResponse {
    /// Each band's area, `None` beyond the band count.
    pub bands: [Option<Rect>; 4],
}

/// A spectrum with the bands shaded, draggable crossovers, band power/solo/remove buttons
/// and adding bands by clicking. `band_on` gives each band's power switch (of the shown lane).
pub fn crossover<'p>(ui: &mut Ui, rect: Rect, c: &mut Ctx, kind: ModuleKind, xp: &XoverParams, band_on: &dyn Fn(usize) -> Option<&'p BoolParam>) -> XoverResponse {
    let k = kind.to_index();
    let p = Plot::new(rect, 0.0, -1.0);
    let painter = ui.painter_at(rect);
    plot::grid(&painter, &p, 0.0, false);
    let spec_plot = p;
    plot::spectrum(&painter, &spec_plot, &c.an.output, &c.an.output.bins, c.sr, c.view.spectrum_tilt, 0.0, -96.0, with_alpha(theme::TEXT_DIM, 0.6), true);

    let nb = xp.bands.value().clamp(1, 4) as usize;
    let freqs = xp.freq_params();
    let mut f: Vec<f32> = (0..nb - 1).map(|i| freqs[i].value()).collect();
    f.sort_by(f32::total_cmp);
    let edges: Vec<f32> = std::iter::once(rect.left()).chain(f.iter().map(|&v| p.x(v as f64))).chain(std::iter::once(rect.right())).collect();
    let selected = c.ui.band[k].unwrap_or(0).min(nb - 1);
    let solo = xp.solo();
    let mut bands = [None; 4];
    for b in 0..nb {
        let r = Rect::from_min_max(pos2(edges[b], rect.top()), pos2(edges[b + 1], rect.bottom()));
        bands[b] = Some(r);
        let col = band_color(b);
        let on = band_on(b).is_none_or(|p| p.value());
        painter.rect_filled(r, 0.0, with_alpha(col, if b == selected { 0.10 } else { 0.04 }));
        let resp = ui.interact(r.shrink2(vec2(6.0, 0.0)), ui.scope_id().with(("band_area", k, b)), Sense::click());
        if resp.clicked() {
            c.ui.band[k] = Some(b);
            // Clicking between crossovers with room adds a band there
            if resp.double_clicked() && nb < 4 {
                if let Some(pos) = resp.interact_pointer_pos() {
                    let new_f = p.freq(pos.x) as f32;
                    let mut all = f.clone();
                    all.push(new_f);
                    all.sort_by(f32::total_cmp);
                    set(c.setter, &xp.bands, nb as i32 + 1);
                    for (i, v) in all.iter().enumerate() {
                        set(c.setter, freqs[i], *v);
                    }
                }
            }
        }
        // Band buttons
        let mut bui = ui.new_child(UiBuilder::new().max_rect(Rect::from_min_size(r.min + vec2(6.0, 6.0), vec2((r.width() - 12.0).max(10.0), 20.0))).layout(Layout::left_to_right(Align::Center)));
        bui.spacing_mut().item_spacing.x = 1.0;
        bui.label(RichText::new(format!("{}", b + 1)).size(11.0).strong().color(col));
        if let Some(pw) = band_on(b) {
            if power(&mut bui, on, 18.0).on_hover_text("Band on/off").clicked() {
                set(c.setter, pw, !on);
            }
        }
        let soloed = solo == Some(b);
        if icon(&mut bui, "S", soloed, theme::SOLO, 18.0).on_hover_text("Solo this band").clicked() {
            set(c.setter, &xp.band_solo, if soloed { 0 } else { b as i32 + 1 });
        }
        if nb > 1 && icon(&mut bui, "×", false, theme::WARN, 18.0).on_hover_text("Remove this band").clicked() {
            // Remove the crossover on this band's lower side (or upper, for the first band)
            let drop = if b == 0 { 0 } else { b - 1 };
            let mut rest = f.clone();
            rest.remove(drop.min(rest.len() - 1));
            for (i, v) in rest.iter().enumerate() {
                set(c.setter, freqs[i], *v);
            }
            set(c.setter, &xp.bands, nb as i32 - 1);
            if solo.is_some() {
                set(c.setter, &xp.band_solo, 0);
            }
            c.ui.band[k] = Some(selected.min(nb - 2));
        }
    }
    if nb < 4 {
        painter.text(pos2(rect.right() - 8.0, rect.top() + 14.0), Align2::RIGHT_CENTER, "double-click to add a band", FontId::proportional(10.0), theme::TEXT_FAINT.gamma_multiply(1.4));
    }

    // Crossover handles (sorted order maps back to the parameters by value)
    let mut order: Vec<usize> = (0..nb - 1).collect();
    order.sort_by(|&a, &b| freqs[a].value().total_cmp(&freqs[b].value()));
    for (rank, &i) in order.iter().enumerate() {
        let x = p.x(freqs[i].value() as f64);
        let handle = Rect::from_min_max(pos2(x - 5.0, rect.top()), pos2(x + 5.0, rect.bottom()));
        let resp = ui.interact(handle, ui.scope_id().with(("xover", k, i)), Sense::drag());
        let hot = resp.hovered() || resp.dragged();
        painter.vline(x, rect.y_range(), Stroke::new(if hot { 2.0 } else { 1.2 }, if hot { theme::TEXT } else { theme::TEXT_DIM }));
        painter.text(pos2(x, rect.bottom() - 12.0), Align2::CENTER_CENTER, plot::format_freq_short(freqs[i].value() as f64), FontId::proportional(10.0), theme::TEXT);
        if resp.drag_started() {
            c.setter.begin_set_parameter(freqs[i]);
        }
        if resp.dragged() {
            if let Some(pos) = resp.interact_pointer_pos() {
                // Stay between the neighbors
                let lo = if rank > 0 { freqs[order[rank - 1]].value() * 1.12 } else { 20.0 };
                let hi = if rank + 1 < order.len() { freqs[order[rank + 1]].value() / 1.12 } else { 20_000.0 };
                let v = (p.freq(pos.x) as f32).clamp(lo, hi);
                c.setter.set_parameter(freqs[i], v);
            }
        }
        if resp.drag_stopped() {
            c.setter.end_set_parameter(freqs[i]);
        }
    }

    // Learn: move each crossover to the quietest point of the long-term spectrum nearby
    if let Some(since) = c.ui.learn[k] {
        if since.elapsed().as_secs_f32() > 3.0 {
            let avg = &c.an.output.average;
            let bin_hz = c.sr / c.an.output.size() as f32;
            for &i in &order {
                let f0 = freqs[i].value();
                let mut best = (f0, f32::MAX);
                let mut g = f0 / 1.68;
                while g < f0 * 1.68 {
                    let bin = ((g / bin_hz) as usize).clamp(1, avg.len() - 2);
                    let v = 10.0 * (avg[bin - 1] + avg[bin] + avg[bin + 1] + 1e-20).log10() + 3.0 * (g / 1000.0).log2();
                    if v < best.1 {
                        best = (g, v);
                    }
                    g *= 1.03;
                }
                set(c.setter, freqs[i], best.0.clamp(20.0, 20_000.0));
            }
            c.ui.learn[k] = None;
            c.ui.flash("Crossovers moved to the quietest points of the spectrum");
        } else {
            painter.text(rect.center(), Align2::CENTER_CENTER, "Learning crossovers...", FontId::proportional(14.0), theme::ACCENT);
        }
    }
    XoverResponse { bands }
}

/// A Learn toggle for the header (crossover learning).
pub fn learn_button(ui: &mut Ui, c: &mut Ctx, kind: ModuleKind) {
    let k = kind.to_index();
    if toggle(ui, c.ui.learn[k].is_some(), "Learn", theme::VIOLET).on_hover_text("Place the crossovers at quiet points of the music (play audio)").clicked() {
        c.ui.learn[k] = if c.ui.learn[k].is_some() { None } else { Some(Instant::now()) };
    }
}

/// A list of band tabs ("Band 1".."Band n") plus All; returns nothing, updates the selection.
pub fn band_tabs(ui: &mut Ui, c: &mut Ctx, kind: ModuleKind, bands: usize, allow_all: bool) {
    let k = kind.to_index();
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 2.0;
        for b in 0..bands {
            let sel = !c.ui.all_bands[k] && c.ui.band[k].unwrap_or(0).min(bands - 1) == b;
            if toggle(ui, sel, &format!("Band {}", b + 1), band_color(b)).clicked() {
                c.ui.band[k] = Some(b);
                c.ui.all_bands[k] = false;
            }
        }
        if allow_all && bands > 1 && toggle(ui, c.ui.all_bands[k], "All Bands", theme::TEXT_DIM).clicked() {
            c.ui.all_bands[k] = !c.ui.all_bands[k];
        }
    });
}

/// Color of a lane's controls.
pub fn lane_color(lane: usize) -> Color32 {
    if lane == 0 {
        theme::ACCENT
    } else {
        theme::VIOLET
    }
}
