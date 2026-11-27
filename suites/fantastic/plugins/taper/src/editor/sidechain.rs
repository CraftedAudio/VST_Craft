//! The side chain section: trigger source, level, stereo linking and the side chain EQ.

use super::UiState;
use crate::params::{ScPlacement, ScShape, TaperParams, TriggerInput, NUM_SC_BANDS, SLOPES};
use crate::shared::Shared;
use crate::sidechain::band_design;
use egui::{pos2, vec2, Align2, Color32, FontId, Pos2, Rect, RichText, Sense, Shape, Stroke, Ui};
use craft_dsp::filter::{design_band, Shape as FShape, Sos};
use craft_dsp::units;
use craft_gui::spectrum::Analyzer;
use craft_gui::theme::{self, with_alpha};
use craft_gui::widgets::{enum_combo, param_slider, param_toggle, set_param, toggle_button};
use craft_gui::Knob;
use nice_plug::prelude::*;

const FMIN: f64 = 10.0;
const FMAX: f64 = 30_000.0;
const DB_RANGE: f32 = 24.0;
const SPEC_RANGE: f32 = 90.0;
const HIT: f32 = 9.0;

/// Interaction state of the side chain EQ.
#[derive(Default)]
pub struct EqState {
    selected: Option<usize>,
    drag: Option<(usize, Pos2, f32, f32, f32)>,
    menu_band: Option<usize>,
    reserved: [bool; NUM_SC_BANDS],
}

struct Map {
    rect: Rect,
}

impl Map {
    fn x(&self, f: f64) -> f32 {
        self.rect.left() + ((f / FMIN).ln() / (FMAX / FMIN).ln()) as f32 * self.rect.width()
    }
    fn freq(&self, x: f32) -> f64 {
        FMIN * (FMAX / FMIN).powf(((x - self.rect.left()) / self.rect.width()) as f64)
    }
    fn y(&self, db: f32) -> f32 {
        self.rect.center().y - db / DB_RANGE * (self.rect.height() / 2.0 - 6.0)
    }
    fn db(&self, y: f32) -> f32 {
        (self.rect.center().y - y) / (self.rect.height() / 2.0 - 6.0) * DB_RANGE
    }
    fn spec_y(&self, db: f32) -> f32 {
        self.rect.top() + (-db / SPEC_RANGE).clamp(0.0, 1.0) * self.rect.height()
    }
}

fn node_pos(map: &Map, params: &TaperParams, i: usize) -> Pos2 {
    let b = &params.sc_bands[i];
    let y = if b.shape.value().shape().has_gain() {
        b.gain.value().clamp(-DB_RANGE, DB_RANGE)
    } else {
        0.0
    };
    pos2(map.x(b.freq.value() as f64), map.y(y))
}

fn create_band(setter: &ParamSetter, params: &TaperParams, eq: &mut EqState, map: &Map, p: Pos2) -> Option<usize> {
    let i = (0..NUM_SC_BANDS).find(|&i| !params.sc_bands[i].used.value() && !eq.reserved[i])?;
    eq.reserved[i] = true;
    let frac = (p.x - map.rect.left()) / map.rect.width();
    let shape = if frac < 0.06 {
        ScShape::LowCut
    } else if frac > 0.94 {
        ScShape::HighCut
    } else {
        ScShape::Bell
    };
    let b = &params.sc_bands[i];
    set_param(setter, &b.shape, shape);
    set_param(setter, &b.freq, map.freq(p.x).clamp(10.0, 30_000.0) as f32);
    set_param(
        setter,
        &b.gain,
        if shape == ScShape::Bell { map.db(p.y).clamp(-30.0, 30.0) } else { 0.0 },
    );
    set_param(setter, &b.q, 1.0);
    set_param(setter, &b.slope, 12.0);
    set_param(setter, &b.placement, ScPlacement::Stereo);
    set_param(setter, &b.enabled, true);
    set_param(setter, &b.used, true);
    Some(i)
}

fn eq_display(
    ui: &mut Ui,
    rect: Rect,
    setter: &ParamSetter,
    params: &TaperParams,
    analyzer: &Analyzer,
    sample_rate: f32,
    eq: &mut EqState,
) {
    let map = Map { rect };
    let response = ui.interact(rect, ui.scope_id().with("sc_eq"), Sense::click_and_drag());
    let used: Vec<usize> = (0..NUM_SC_BANDS).filter(|&i| params.sc_bands[i].used.value()).collect();
    for i in 0..NUM_SC_BANDS {
        if params.sc_bands[i].used.value() {
            eq.reserved[i] = false;
        }
    }
    let hit = |p: Pos2| {
        used.iter()
            .copied()
            .map(|i| (i, node_pos(&map, params, i).distance(p)))
            .filter(|&(_, d)| d < HIT)
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(i, _)| i)
    };
    let hovered = response.hover_pos().and_then(hit);
    let mods = ui.input(|i| i.modifiers);

    // Interaction
    if response.drag_started() {
        if let Some(p) = ui.input(|i| i.pointer.press_origin()) {
            if let Some(i) = hit(p) {
                let b = &params.sc_bands[i];
                for prm in [&b.freq, &b.gain, &b.q] {
                    setter.begin_set_parameter(prm);
                }
                eq.selected = Some(i);
                eq.drag = Some((i, p, b.freq.value(), b.gain.value(), b.q.value()));
            }
        }
    }
    if let (Some((i, origin, f0, g0, q0)), Some(p)) = (eq.drag, response.interact_pointer_pos()) {
        let fine = if mods.shift { 0.15 } else { 1.0 };
        let d = (p - origin) * fine;
        let b = &params.sc_bands[i];
        let octaves = d.x as f64 / rect.width() as f64 * (FMAX / FMIN).log2();
        setter.set_parameter(&b.freq, (f0 as f64 * 2f64.powf(octaves)).clamp(10.0, 30_000.0) as f32);
        if b.shape.value().shape().has_gain() && !mods.command {
            setter.set_parameter(&b.gain, (g0 + map.db(rect.center().y + d.y)).clamp(-30.0, 30.0));
        } else {
            setter.set_parameter(&b.q, q0 * 2f32.powf(-d.y / 80.0));
        }
    }
    if response.drag_stopped() {
        if let Some((i, ..)) = eq.drag.take() {
            let b = &params.sc_bands[i];
            for prm in [&b.freq, &b.gain, &b.q] {
                setter.end_set_parameter(prm);
            }
        }
    }
    if response.clicked() {
        let p = response.interact_pointer_pos();
        match p.and_then(hit) {
            Some(i) if mods.alt => {
                let b = &params.sc_bands[i];
                set_param(setter, &b.enabled, !b.enabled.value());
            }
            Some(i) => eq.selected = Some(i),
            None => eq.selected = None,
        }
    }
    if response.double_clicked() {
        if let Some(p) = response.interact_pointer_pos() {
            if hit(p).is_none() {
                eq.selected = create_band(setter, params, eq, &map, p);
            }
        }
    }
    if response.secondary_clicked() {
        eq.menu_band = response.interact_pointer_pos().and_then(hit);
    }
    response.context_menu(|ui| band_menu(ui, setter, params, eq));

    // Mouse wheel: Q, or slope for cut filters
    let target = hovered.or(eq.selected);
    let scroll = ui.input(|i| i.smooth_scroll_delta.y + i.smooth_scroll_delta.x);
    if response.hovered() && scroll.abs() > 0.0 {
        if let Some(i) = target {
            let b = &params.sc_bands[i];
            match b.shape.value().shape() {
                FShape::LowCut | FShape::HighCut => {
                    if scroll.abs() > 20.0 {
                        let s = (b.slope.value() + 6.0 * scroll.signum()).clamp(6.0, 96.0);
                        set_param(setter, &b.slope, s);
                    }
                }
                _ => set_param(setter, &b.q, (b.q.value() * 2f32.powf(scroll * 0.004)).clamp(0.025, 40.0)),
            }
        }
    }
    if ui.input(|i| i.key_pressed(egui::Key::Delete)) && response.hovered() {
        if let Some(i) = eq.selected.take() {
            set_param(setter, &params.sc_bands[i].used, false);
        }
    }

    // Drawing
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 4.0, theme::DISPLAY_BG);
    for f in [100.0, 1000.0, 10_000.0] {
        painter.vline(map.x(f), rect.y_range(), Stroke::new(1.0, theme::GRID_STRONG));
    }
    for f in [20.0, 50.0, 200.0, 500.0, 2000.0, 5000.0, 20_000.0] {
        painter.vline(map.x(f), rect.y_range(), Stroke::new(1.0, theme::GRID));
    }
    painter.hline(rect.x_range(), map.y(0.0), Stroke::new(1.0, theme::GRID_STRONG));

    // Trigger spectrum
    let columns = (rect.width() / 2.0) as usize;
    let xs: Vec<f32> = (0..columns)
        .map(|k| rect.left() + rect.width() * k as f32 / (columns - 1).max(1) as f32)
        .collect();
    let freqs: Vec<f64> = xs.iter().map(|&x| map.freq(x)).collect();
    if analyzer.active {
        let pts: Vec<Pos2> = xs
            .iter()
            .zip(&freqs)
            .enumerate()
            .map(|(k, (&x, &f))| {
                let hi = freqs.get(k + 1).copied().unwrap_or(f);
                pos2(x, map.spec_y(analyzer.level_at(f, hi, sample_rate)))
            })
            .collect();
        painter.add(Shape::line(pts, Stroke::new(1.0, with_alpha(theme::TEXT_DIM, 0.6))));
    }

    // Band curves and their sum
    let sr = sample_rate as f64;
    let mut total = vec![0.0f32; freqs.len()];
    let mut sos = Sos::identity();
    for &i in &used {
        let b = &params.sc_bands[i];
        if !b.enabled.value() {
            continue;
        }
        design_band(&band_design(b), sr, &mut sos);
        let db: Vec<f32> = freqs
            .iter()
            .map(|&f| (20.0 * sos.magnitude(f, sr).max(1e-9).log10()) as f32)
            .collect();
        let color = theme::item_color(i);
        let highlighted = eq.selected == Some(i) || hovered == Some(i);
        let pts: Vec<Pos2> = xs.iter().zip(&db).map(|(&x, &d)| pos2(x, map.y(d))).collect();
        painter.add(Shape::line(pts, Stroke::new(1.0, with_alpha(color, if highlighted { 0.9 } else { 0.4 }))));
        for (t, d) in total.iter_mut().zip(&db) {
            *t += d;
        }
    }
    let pts: Vec<Pos2> = xs.iter().zip(&total).map(|(&x, &d)| pos2(x, map.y(d))).collect();
    painter.add(Shape::line(pts, Stroke::new(2.0, theme::ACCENT)));

    for &i in &used {
        let b = &params.sc_bands[i];
        let p = node_pos(&map, params, i);
        let color = if b.enabled.value() { theme::item_color(i) } else { theme::TEXT_DIM };
        painter.circle_filled(p, 6.5, color);
        if eq.selected == Some(i) {
            painter.circle_stroke(p, 9.0, Stroke::new(1.5, theme::TEXT));
        }
        let tag = match b.placement.value() {
            ScPlacement::Stereo => format!("{}", i + 1),
            ScPlacement::Mid => "M".into(),
            ScPlacement::Side => "S".into(),
        };
        painter.text(p, Align2::CENTER_CENTER, tag, FontId::proportional(9.0), Color32::BLACK);
    }

    // Value readout for the hovered or selected band
    if let Some(i) = hovered.or(eq.selected) {
        let b = &params.sc_bands[i];
        let mut text = format!("{}  {}", b.shape.value().name(), units::format_freq(b.freq.value() as f64));
        if b.shape.value().shape().has_gain() {
            text += &format!("  {:+.1} dB", b.gain.value());
        }
        text += &match b.shape.value().shape() {
            FShape::LowCut | FShape::HighCut => format!("  {:.0} dB/oct", b.slope.value()),
            _ => format!("  Q {:.2}", b.q.value()),
        };
        painter.text(
            rect.right_top() + vec2(-6.0, 4.0),
            Align2::RIGHT_TOP,
            text,
            FontId::proportional(10.5),
            theme::TEXT,
        );
    }
    if used.is_empty() {
        painter.text(
            rect.center_top() + vec2(0.0, 14.0),
            Align2::CENTER_CENTER,
            "Double-click to add a side chain EQ band",
            FontId::proportional(11.0),
            theme::TEXT_DIM,
        );
    }
}

fn band_menu(ui: &mut Ui, setter: &ParamSetter, params: &TaperParams, eq: &mut EqState) {
    let Some(i) = eq.menu_band else {
        ui.label("Double-click to add a band");
        return;
    };
    let b = &params.sc_bands[i];
    ui.menu_button("Shape", |ui| {
        for s in ScShape::ALL {
            if ui.selectable_label(b.shape.value() == s, s.name()).clicked() {
                set_param(setter, &b.shape, s);
                ui.close();
            }
        }
    });
    ui.menu_button("Slope", |ui| {
        for s in SLOPES {
            if ui.selectable_label((b.slope.value() - s).abs() < 0.1, format!("{s} dB/oct")).clicked() {
                set_param(setter, &b.slope, s);
                ui.close();
            }
        }
    });
    ui.menu_button("Placement", |ui| {
        for (p, name) in [(ScPlacement::Stereo, "Stereo"), (ScPlacement::Mid, "Mid"), (ScPlacement::Side, "Side")] {
            if ui.selectable_label(b.placement.value() == p, name).clicked() {
                set_param(setter, &b.placement, p);
                ui.close();
            }
        }
    });
    let on = b.enabled.value();
    if ui.button(if on { "Disable" } else { "Enable" }).clicked() {
        set_param(setter, &b.enabled, !on);
        ui.close();
    }
    if ui.button("Delete").clicked() {
        set_param(setter, &b.used, false);
        if eq.selected == Some(i) {
            eq.selected = None;
        }
        ui.close();
    }
}

pub fn show(
    ui: &mut Ui,
    setter: &ParamSetter,
    params: &TaperParams,
    shared: &Shared,
    st: &mut UiState,
) {
    let stereo = shared.is_stereo();
    let sr = shared.sample_rate.load(std::sync::atomic::Ordering::Relaxed);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 10.0;
        ui.vertical(|ui| {
            ui.label(RichText::new("SIDE CHAIN").size(10.0).color(theme::TEXT_DIM));
            ui.add(Knob::new(&params.sc_level, setter, "LEVEL").bipolar().diameter(44.0));
            param_toggle(ui, setter, &params.sc_audition, "Audition", theme::WARN)
                .on_hover_text("Listen to the filtered, linked trigger signal");
        });
        ui.vertical(|ui| {
            ui.label(RichText::new("TRIGGER INPUT").size(10.0).color(theme::TEXT_DIM));
            let current = params.sc_input.value();
            ui.horizontal(|ui| {
                for t in [TriggerInput::Internal, TriggerInput::External] {
                    if toggle_button(ui, current == t, TriggerInput::variants()[t.to_index()], theme::ACTIVE).clicked() {
                        set_param(setter, &params.sc_input, t);
                    }
                }
            });
            ui.horizontal(|ui| {
                for t in [TriggerInput::HostSync, TriggerInput::Midi] {
                    if toggle_button(ui, current == t, TriggerInput::variants()[t.to_index()], theme::ACTIVE)
                        .on_hover_text(if t == TriggerInput::Midi {
                            "Trigger on incoming MIDI notes"
                        } else {
                            "Trigger on a pulse synced to the host tempo"
                        })
                        .clicked()
                    {
                        set_param(setter, &params.sc_input, t);
                    }
                }
            });
            if current == TriggerInput::HostSync {
                ui.horizontal(|ui| {
                    enum_combo(ui, "sync_rate", setter, &params.sync_rate, 56.0);
                    param_slider(ui, setter, &params.sync_offset, 64.0, theme::ACTIVE);
                    param_slider(ui, setter, &params.sync_length, 64.0, theme::ACTIVE);
                });
            }
        });
        ui.vertical(|ui| {
            ui.label(RichText::new("STEREO LINK").size(10.0).color(theme::TEXT_DIM));
            ui.add_enabled_ui(stereo, |ui| {
                ui.add(Knob::new(&params.stereo_link, setter, "LINK").diameter(44.0))
                    .on_hover_text("0-100 %: unlinked to fully linked. Beyond 100 %: towards mid/side processing");
                enum_combo(ui, "link_mode", setter, &params.link_mode, 60.0);
            });
        });

        let size = vec2(ui.available_width().max(200.0), ui.available_height().max(100.0));
        let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
        eq_display(ui, rect, setter, params, &st.sc_analyzer, sr, &mut st.sc_eq);
    });
}
