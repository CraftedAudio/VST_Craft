//! The top bar and the module bar.

use super::widgets::{self, icon_button, Icon};
use super::{kind_color, Frame, Overlay, SculptEditor};
use audiocrew_dsp::sculpt::patch::{Kind, Patch};
use audiocrew_kit::theme::{mix, with_alpha};
use audiocrew_kit::widgets as kit;
use egui::{pos2, vec2, Align2, CornerRadius, FontId, Rect, Sense, Stroke, StrokeKind, Ui, UiBuilder};
use nice_plug::context::gui::GuiContext;

pub fn top_bar(ed: &mut SculptEditor, ui: &mut Ui, f: Frame, gui: &GuiContext, p: &mut Patch) {
    let s = f.s;
    let pal = ed.pal;
    let painter = ui.painter();
    audiocrew_kit::mark::draw_mark(ui.ctx(), painter, f.r(12.0, 8.0, 52.0, 48.0));
    audiocrew_kit::mark::draw_wordmark(ui.ctx(), painter, f.r(62.0, 10.0, 200.0, 22.0).left_center(), 11.0 * s, pal.muted);
    painter.text(f.r(61.0, 24.0, 300.0, 48.0).left_center(), Align2::LEFT_CENTER, "SoundSculptor", FontId::proportional(19.0 * s), pal.text);

    // Undo, redo, A/B
    let r = icon_button(ui, f.r(252.0, 16.0, 278.0, 42.0), "undo", Icon::Undo, false, pal.accent, &pal, s);
    if r.clicked() && ed.undo.can_undo() {
        ed.undo.undo(gui);
    }
    ed.hint(&r, "Undo the last change (wave edits, settings and the chain)");
    let r = icon_button(ui, f.r(280.0, 16.0, 306.0, 42.0), "redo", Icon::Redo, false, pal.accent, &pal, s);
    if r.clicked() && ed.undo.can_redo() {
        ed.undo.redo(gui);
    }
    ed.hint(&r, "Redo");
    let r = kit::button(ui, f.r(312.0, 17.0, 350.0, 41.0), "ab", "A/B", false, true, &pal, s);
    if r.clicked() {
        ed.undo.toggle_ab(gui);
    }
    ed.hint(&r, "Switch between two complete setups to compare them");

    // Presets
    let pr = f.r(360.0, 12.0, 780.0, 46.0);
    let mut child = ui.new_child(UiBuilder::new().max_rect(pr).layout(egui::Layout::left_to_right(egui::Align::Center)));
    let params = ed.params.clone();
    ed.presets.ui(&mut child, gui, params.as_ref());
    ed.hint_rect(ui, pr, "Presets: click the name to browse, the arrows step through them. Presets load the whole setup");

    // Master Mix and Bypass
    let setter = gui.param_setter();
    let r = kit::slider(ui, f.r(792.0, 14.0, 942.0, 42.0), &setter, &ed.params.master_mix, "Master Mix", pal.accent, &pal, s, true);
    ed.hint(&r, "Overall strength of the processing: scales every band's Mix in every module");
    let byp = ed.params.bypass.value();
    let r = kit::button_colored(ui, f.r(952.0, 16.0, 1022.0, 42.0), "bypass", "Bypass", byp, true, pal.warn, &pal, s);
    if r.clicked() {
        kit::set(&setter, &ed.params.bypass, !byp);
    }
    ed.hint(&r, "Hear the untouched input (a smooth, click-free switch)");

    // Trigger light
    let light = f.r(1034.0, 22.0, 1048.0, 36.0);
    let col = mix(pal.track, audiocrew_kit::theme::brand::GOLD, ed.st.flash);
    painter_of(ui).circle_filled(light.center(), 4.5 * s, col);
    ed.hint_rect(ui, light, "Lights up on every transient the audio trigger detects");

    let r = icon_button(ui, f.r(1100.0, 15.0, 1128.0, 43.0), "menu", Icon::Menu, ed.st.overlay == Overlay::Menu, pal.accent, &pal, s);
    if r.clicked() {
        ed.st.overlay = if ed.st.overlay == Overlay::Menu { Overlay::None } else { Overlay::Menu };
    }
    ed.hint(&r, "Main menu: presets, modules, user files, settings");
    let r = icon_button(ui, f.r(1134.0, 15.0, 1162.0, 43.0), "guide", Icon::Help, ed.st.overlay == Overlay::Guide, pal.accent, &pal, s);
    if r.clicked() {
        ed.st.overlay = if ed.st.overlay == Overlay::Guide { Overlay::None } else { Overlay::Guide };
    }
    ed.hint(&r, "Quick guide to editing waves");
    let _ = p;
}

fn painter_of(ui: &Ui) -> &egui::Painter {
    ui.painter()
}

const TILE_W: f32 = 104.0;
const TILE_GAP: f32 = 6.0;

/// The chain: one tile per module, signal flowing left to right.
pub fn module_bar(ed: &mut SculptEditor, ui: &mut Ui, f: Frame, p: &mut Patch) {
    let s = f.s;
    let pal = ed.pal;
    let bar = f.r(12.0, 56.0, 1168.0, 106.0);
    ui.painter().rect_filled(bar, CornerRadius::same((8.0 * s) as u8), pal.bg_low);
    let n = p.chain.len();
    let pointer = ui.input(|i| i.pointer.interact_pos());
    let mut reorder: Option<(usize, usize)> = None;
    for (i, &k) in p.chain.clone().iter().enumerate() {
        let x0 = 18.0 + i as f32 * (TILE_W + TILE_GAP);
        let mut r = f.r(x0, 61.0, x0 + TILE_W, 101.0);
        let dragging = ed.st.drag_module.is_some_and(|(d, _)| d == k);
        if dragging {
            if let (Some(pos), Some((_, grab))) = (pointer, ed.st.drag_module) {
                r = r.translate(vec2(pos.x - grab - r.left(), 0.0));
            }
        }
        let resp = ui.interact(r, ui.scope_id().with(("module_tile", k.key())), Sense::click_and_drag());
        let on = ed.params.module(k).on.value();
        let selected = p.selected == Some(k);
        let color = kind_color(k);
        let painter = ui.painter();
        let cr = CornerRadius::same((6.0 * s) as u8);
        let fill = if selected { mix(pal.panel_hi, color, 0.22) } else if resp.hovered() { mix(pal.panel, color, 0.10) } else { pal.panel };
        painter.rect_filled(r, cr, fill);
        painter.rect_stroke(r, cr, Stroke::new(if selected { 1.6 } else { 1.0 }, if selected { color } else { pal.border }), StrokeKind::Inside);
        // Color strip on the left
        painter.rect_filled(Rect::from_min_size(r.min, vec2(4.0 * s, r.height())), CornerRadius::same((3.0 * s) as u8), if on { color } else { pal.faint });
        painter.text(pos2(r.left() + 12.0 * s, r.center().y - 6.0 * s), Align2::LEFT_CENTER, k.name(), FontId::proportional(13.0 * s), if on { pal.text } else { pal.faint });
        painter.text(pos2(r.left() + 12.0 * s, r.center().y + 9.0 * s), Align2::LEFT_CENTER, format!("{}", i + 1), FontId::proportional(9.5 * s), pal.faint);
        // Hover: power and remove
        let hovered = ui.rect_contains_pointer(r);
        if hovered && !dragging {
            let pw = Rect::from_min_size(pos2(r.right() - 40.0 * s, r.top() + 3.0 * s), vec2(17.0 * s, 17.0 * s));
            let rm = Rect::from_min_size(pos2(r.right() - 20.0 * s, r.top() + 3.0 * s), vec2(17.0 * s, 17.0 * s));
            let rp = icon_button(ui, pw, ("power", k.key()), Icon::Power, on, color, &pal, s * 0.85);
            if rp.clicked() {
                if let Some(gui) = &ed.gui {
                    let setter = gui.param_setter();
                    kit::set(&setter, &ed.params.module(k).on, !on);
                }
            }
            ed.hint(&rp, "Module on/off (can be automated)");
            let rr = icon_button(ui, rm, ("remove", k.key()), Icon::Close, false, pal.warn, &pal, s * 0.85);
            if rr.clicked() {
                p.remove(k);
                return;
            }
            ed.hint(&rr, "Remove this module from the chain");
        }
        if resp.clicked() {
            p.selected = Some(k);
            if ed.st.overlay == Overlay::Select {
                ed.st.overlay = Overlay::None;
            }
        }
        if resp.drag_started() {
            if let Some(pos) = pointer {
                ed.st.drag_module = Some((k, pos.x - r.left()));
            }
        }
        if resp.drag_stopped() {
            if let (Some(pos), Some((_, grab))) = (pointer, ed.st.drag_module) {
                let left = pos.x - grab - f.origin.x;
                let slot = ((left / s - 18.0) / (TILE_W + TILE_GAP) + 0.5).floor().clamp(0.0, n.saturating_sub(1) as f32) as usize;
                if slot != i {
                    reorder = Some((i, slot));
                }
            }
            ed.st.drag_module = None;
        }
        ed.hint(&resp, "Click to edit, drag to change the order (signal flows left to right)");
    }
    if let Some((from, to)) = reorder {
        let k = p.chain.remove(from);
        p.chain.insert(to, k);
    }
    if n < Kind::ALL.len() {
        let x0 = 18.0 + n as f32 * (TILE_W + TILE_GAP);
        let r = f.r(x0, 61.0, x0 + 40.0, 101.0);
        let resp = icon_button(ui, r, "add_module", super::widgets::Icon::Plus, ed.st.overlay == Overlay::Select, pal.accent, &pal, s * 1.2);
        if resp.clicked() {
            ed.st.overlay = if ed.st.overlay == Overlay::Select { Overlay::None } else { Overlay::Select };
        }
        ed.hint(&resp, "Add a module (one of each)");
    }
    if n == 0 {
        ui.painter().text(f.r(70.0, 61.0, 600.0, 101.0).left_center(), Align2::LEFT_CENTER, "Add a module to start", FontId::proportional(12.0 * s), with_alpha(pal.muted, 0.8));
    }
    let _ = widgets::Map::Lin(0.0, 1.0);
}
