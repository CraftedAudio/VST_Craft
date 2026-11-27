//! Overlays: the module selection screen, the audio trigger and MIDI setups, the main menu and
//! the wave editing quick guide.

use super::widgets::{self as w, chip, dropdown, icon_button, menu_item, toggle, Icon, Map};
use super::{kind_color, Frame, Overlay, SculptEditor};
use audiocrew_dsp::sculpt::patch::{Kind, Module, Patch};
use audiocrew_dsp::sculpt::presets::{apply_quick_preset, quick_presets};
use audiocrew_kit::theme::{mix, with_alpha};
use craft_dsp::units;
use egui::{pos2, vec2, Align2, CornerRadius, FontId, Order, Rect, Sense, Stroke, StrokeKind, Ui};
use nice_plug::context::gui::GuiContext;
use nice_plug::prelude::*;

pub fn show(ed: &mut SculptEditor, ui: &mut Ui, f: Frame, gui: &GuiContext, p: &mut Patch) {
    let rect = match ed.st.overlay {
        Overlay::None => return,
        Overlay::Select => f.r(12.0, 114.0, 1168.0, 712.0),
        Overlay::Trigger => f.r(330.0, 170.0, 850.0, 600.0),
        Overlay::Midi => f.r(380.0, 220.0, 800.0, 470.0),
        Overlay::Menu => f.r(880.0, 50.0, 1168.0, 600.0),
        Overlay::Guide => f.r(250.0, 120.0, 930.0, 680.0),
    };
    let s = f.s;
    let pal = ed.pal;
    let which = ed.st.overlay;
    egui::Area::new(egui::Id::unique(("overlay", which as u8))).order(Order::Foreground).fixed_pos(rect.min).show(ui.ctx(), |ui| {
        ui.set_min_size(rect.size());
        // Block clicks to what's underneath
        let _ = ui.interact(rect, ui.scope_id().with("overlay_block"), Sense::click_and_drag());
        let painter = ui.painter();
        painter.rect_filled(rect.expand(1.0), CornerRadius::same((10.0 * s) as u8), pal.bg_low);
        painter.rect_stroke(rect, CornerRadius::same((10.0 * s) as u8), Stroke::new(1.0, pal.border), StrokeKind::Inside);
        let close = Rect::from_min_size(pos2(rect.right() - 30.0 * s, rect.top() + 8.0 * s), vec2(22.0 * s, 22.0 * s));
        let can_close = !(which == Overlay::Select && p.chain.is_empty());
        if can_close && icon_button(ui, close, "overlay_close", Icon::Close, false, pal.accent, &pal, s).clicked() {
            ed.st.overlay = Overlay::None;
        }
        match which {
            Overlay::Select => select_screen(ed, ui, s, rect, p),
            Overlay::Trigger => trigger_setup(ed, ui, s, rect, p),
            Overlay::Midi => midi_setup(ed, ui, s, rect, p),
            Overlay::Menu => main_menu(ed, ui, s, rect, gui, p),
            Overlay::Guide => guide(ed, ui, s, rect),
            Overlay::None => {}
        }
    });
    if ui.input(|i| i.key_pressed(egui::Key::Escape)) && !(which == Overlay::Select && p.chain.is_empty()) {
        ed.st.overlay = Overlay::None;
    }
}

fn title(ui: &Ui, rect: Rect, s: f32, text: &str, color: egui::Color32) {
    ui.painter().text(pos2(rect.left() + 18.0 * s, rect.top() + 20.0 * s), Align2::LEFT_CENTER, text, FontId::proportional(16.0 * s), color);
}

fn select_screen(ed: &mut SculptEditor, ui: &mut Ui, s: f32, rect: Rect, p: &mut Patch) {
    let pal = ed.pal;
    title(ui, rect, s, "Add a module", pal.text);
    ui.painter().text(pos2(rect.left() + 160.0 * s, rect.top() + 20.0 * s), Align2::LEFT_CENTER, "Effects and tools run in series, left to right. One of each.", FontId::proportional(11.0 * s), pal.muted);
    let cols = 5;
    let gap = 10.0 * s;
    let area = Rect::from_min_max(pos2(rect.left() + 18.0 * s, rect.top() + 44.0 * s), pos2(rect.right() - 18.0 * s, rect.bottom() - 18.0 * s));
    let tw = (area.width() - gap * (cols - 1) as f32) / cols as f32;
    let th = (area.height() - gap * 2.0) / 3.0;
    for (i, &k) in Kind::ALL.iter().enumerate() {
        let (r, c) = (i / cols, i % cols);
        let tile = Rect::from_min_size(pos2(area.left() + c as f32 * (tw + gap), area.top() + r as f32 * (th + gap)), vec2(tw, th));
        let color = kind_color(k);
        let in_chain = p.chain.contains(&k);
        let resp = ui.interact(tile, ui.scope_id().with(("pick", k.key())), Sense::click());
        let painter = ui.painter();
        let cr = CornerRadius::same((8.0 * s) as u8);
        painter.rect_filled(tile, cr, if resp.hovered() { mix(pal.panel_hi, color, 0.15) } else { pal.panel });
        painter.rect_stroke(tile, cr, Stroke::new(1.0, if resp.hovered() { color } else { pal.border }), StrokeKind::Inside);
        painter.rect_filled(Rect::from_min_size(tile.min, vec2(tile.width(), 5.0 * s)), CornerRadius::same((3.0 * s) as u8), color);
        painter.text(pos2(tile.left() + 12.0 * s, tile.top() + 24.0 * s), Align2::LEFT_CENTER, k.name(), FontId::proportional(16.0 * s), if in_chain { pal.muted } else { pal.text });
        let tag = if k.is_tool() { "Tool" } else { "Effect" };
        painter.text(pos2(tile.right() - 12.0 * s, tile.top() + 24.0 * s), Align2::RIGHT_CENTER, if in_chain { "in the chain" } else { tag }, FontId::proportional(9.5 * s), pal.faint);
        let galley = painter.layout(k.blurb().to_string(), FontId::proportional(11.0 * s), pal.muted, tile.width() - 24.0 * s);
        painter.galley(pos2(tile.left() + 12.0 * s, tile.top() + 40.0 * s), galley, pal.muted);
        // A sketch of a typical wave
        let showcase = match k {
            Kind::Time => "Roll",
            Kind::Pitch => "Arp 0 7 12 19",
            Kind::Volume => "Trance 1",
            Kind::Pan => "Ping Pong 8",
            Kind::Width => "Breathe",
            Kind::Drive | Kind::Crush => "Steps 1",
            Kind::Reverb | Kind::Echo => "Hits",
            Kind::Noise => "Swell",
            _ => "Wobble 2",
        };
        if let Some(wp) = audiocrew_dsp::sculpt::presets::wave_presets(k).into_iter().find(|w| w.name == showcase) {
            let wr = Rect::from_min_max(pos2(tile.left() + 12.0 * s, tile.bottom() - 62.0 * s), pos2(tile.right() - 12.0 * s, tile.bottom() - 30.0 * s));
            super::panels::mini_wave(painter, wr, &(wp.build)(), with_alpha(color, 0.65), s);
        }
        let quick = quick_presets(k);
        let mut qx = tile.left() + 12.0 * s;
        let mut quick_clicked = false;
        for q in quick {
            let qr = Rect::from_min_size(pos2(qx, tile.bottom() - 24.0 * s), vec2((q.len() as f32 * 6.5 + 16.0) * s, 18.0 * s));
            let rq = chip(ui, qr, ("quick", k.key(), *q), q, false, color, &pal, s);
            if rq.clicked() {
                let mut m = Module::new(k);
                apply_quick_preset(k, q, &mut m);
                *p.module_mut(k) = m;
                p.add(k);
                ed.st.overlay = Overlay::None;
                quick_clicked = true;
            }
            ed.hint(&rq, "Quick preset: add the module set up for this job");
            qx = qr.right() + 6.0 * s;
        }
        if resp.clicked() && !quick_clicked {
            if !in_chain {
                *p.module_mut(k) = Module::new(k);
            }
            p.add(k);
            ed.st.overlay = Overlay::None;
        }
        ed.hint(&resp, if in_chain { "Already in the chain: click to edit it" } else { "Add this module after the selected one" });
    }
}

fn trigger_setup(ed: &mut SculptEditor, ui: &mut Ui, s: f32, rect: Rect, p: &mut Patch) {
    let pal = ed.pal;
    let color = pal.accent;
    title(ui, rect, s, "Audio trigger setup", pal.text);
    ui.painter().text(pos2(rect.left() + 18.0 * s, rect.top() + 40.0 * s), Align2::LEFT_CENTER, "Shared by every module set to the Audio trigger.", FontId::proportional(10.5 * s), pal.muted);
    let mut t = p.trigger;
    let x0 = rect.left() + 18.0 * s;
    let x1 = rect.right() - 18.0 * s;
    let row = |i: f32| Rect::from_min_max(pos2(x0, rect.top() + (60.0 + i * 34.0) * s), pos2(x1, rect.top() + (60.0 + i * 34.0 + 24.0) * s));
    let thr = format!("{:.1} dB", t.threshold_db);
    let r = w::slider(ui, row(0.0), "trig_thr", "Threshold", &mut t.threshold_db, Map::Lin(-80.0, 0.0), -40.0, &thr, color, &pal, s, false);
    ed.hint(&r, "Transients quieter than this don't trigger");
    let half = |r: Rect, i: usize, n: usize| {
        let w = r.width() / n as f32;
        Rect::from_min_size(pos2(r.left() + i as f32 * w, r.top()), vec2(w - 6.0 * s, r.height()))
    };
    let rr = row(1.0);
    let r = toggle(ui, half(rr, 0, 3), "trig_sc", "Side Chain", &mut t.sidechain, color, &pal, s);
    ed.hint(&r, "Trigger from the side chain input (another track), e.g. a kick ducking a bass");
    let r = toggle(ui, half(rr, 1, 3), "trig_mon", "Monitor", &mut t.monitor, color, &pal, s);
    ed.hint(&r, "Hear what the detector hears (with the filters and the side chain)");
    let light = half(rr, 2, 3);
    ui.painter().circle_filled(light.center(), 7.0 * s, mix(pal.track, audiocrew_kit::theme::brand::GOLD, ed.st.flash));
    let lo_t = units::format_freq(t.lo_hz as f64);
    let r = w::slider(ui, half(row(2.0), 0, 2), "trig_lo", "Low Filter", &mut t.lo_hz, Map::Log(20.0, 20000.0), 20.0, &lo_t, color, &pal, s, false);
    ed.hint(&r, "Ignore everything below (heavy bass that mistriggers)");
    let hi_t = units::format_freq(t.hi_hz as f64);
    let r = w::slider(ui, half(row(2.0), 1, 2), "trig_hi", "High Filter", &mut t.hi_hz, Map::Log(20.0, 20000.0), 20000.0, &hi_t, color, &pal, s, false);
    ed.hint(&r, "Ignore everything above (hats); 200-300 Hz catches a snare");
    if let Some(i) = audiocrew_kit::widgets::segmented(ui, row(3.0), "trig_algo", &["Drums", "General", "Complex"], &["For drums and percussion", "For any material", "Most sensitive, for full mixes"], t.algorithm as usize, color, &pal, s) {
        t.algorithm = i as u8;
    }
    let dt = format!("{:.0} %", t.detail * 100.0);
    let r = w::slider(ui, row(4.0), "trig_detail", "Detail", &mut t.detail, Map::Lin(0.0, 1.0), 0.5, &dt, color, &pal, s, false);
    ed.hint(&r, "Sensitivity: higher catches rolls and ghost notes");
    let st = format!("{:+.1} ms", t.shift_ms);
    let r = w::slider(ui, row(5.0), "trig_shift", "Trigger Shift", &mut t.shift_ms, Map::Lin(-4.0, 4.0), 0.0, &st, color, &pal, s, true);
    ed.hint(&r, "Moves the trigger up to 4 ms earlier or later");
    let label = match t.midi_out {
        None => "MIDI Out: Off".to_string(),
        Some(n) => format!("MIDI Out: {}", note_name(n)),
    };
    let mut chosen: Option<Option<u8>> = None;
    let resp = dropdown(ui, half(row(6.0), 0, 2), "trig_midi_out", &label, color, &pal, s, 160.0 * s, |ui| {
        if menu_item(ui, "Off", t.midi_out.is_none(), color) {
            chosen = Some(None);
            return true;
        }
        for n in 24..=84u8 {
            if menu_item(ui, &note_name(n), t.midi_out == Some(n), color) {
                chosen = Some(Some(n));
                return true;
            }
        }
        false
    });
    if let Some(c) = chosen {
        t.midi_out = c;
    }
    ed.hint(&resp, "Send a MIDI note on every transient (to trigger other plugins or record)");
    let lat = format!("Adds {:.0} ms of look-ahead latency while in use.", audiocrew_dsp::sculpt::engine::LOOKAHEAD_S * 1000.0);
    ui.painter().text(row(7.0).left_center(), Align2::LEFT_CENTER, lat, FontId::proportional(10.5 * s), pal.faint);
    if t != p.trigger {
        p.trigger = t;
    }
}

fn note_name(n: u8) -> String {
    const NAMES: [&str; 12] = ["C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B"];
    format!("{}{}", NAMES[n as usize % 12], n as i32 / 12 - 2)
}

fn midi_setup(ed: &mut SculptEditor, ui: &mut Ui, s: f32, rect: Rect, p: &mut Patch) {
    let pal = ed.pal;
    let color = pal.accent;
    title(ui, rect, s, "MIDI setup", pal.text);
    let text = "MIDI comes straight from the host: route a MIDI track to SoundSculptor.\n\nMIDI trigger: any note restarts the LFOs set to MIDI (only C notes while MIDI Switch is on).\nMIDI Switch: C# to A load palette waves 1 to 9.\nPitch mode: the LFO runs at the played note's frequency.";
    let galley = ui.painter().layout(text.to_string(), FontId::proportional(11.0 * s), pal.muted, rect.width() - 36.0 * s);
    ui.painter().galley(pos2(rect.left() + 18.0 * s, rect.top() + 44.0 * s), galley, pal.muted);
    let r = Rect::from_min_size(pos2(rect.left() + 18.0 * s, rect.bottom() - 46.0 * s), vec2(180.0 * s, 24.0 * s));
    let label = if p.midi_channel == 0 { "Channel: All".to_string() } else { format!("Channel: {}", p.midi_channel) };
    let mut chosen = None;
    let resp = dropdown(ui, r, "midi_channel", &label, color, &pal, s, 140.0 * s, |ui| {
        for c in 0..=16u8 {
            let name = if c == 0 { "All".to_string() } else { c.to_string() };
            if menu_item(ui, &name, p.midi_channel == c, color) {
                chosen = Some(c);
                return true;
            }
        }
        false
    });
    if let Some(c) = chosen {
        p.midi_channel = c;
    }
    ed.hint(&resp, "Which MIDI channel SoundSculptor listens to");
    let mut sw = p.midi_switch;
    let r2 = toggle(ui, r.translate(vec2(190.0 * s, 0.0)), "midi_switch_ov", "MIDI Switch", &mut sw, color, &pal, s);
    p.midi_switch = sw;
    ed.hint(&r2, "Notes C# to A load the palette's waves");
}

fn main_menu(ed: &mut SculptEditor, ui: &mut Ui, s: f32, rect: Rect, gui: &GuiContext, p: &mut Patch) {
    let pal = ed.pal;
    let color = pal.accent;
    title(ui, rect, s, "Menu", pal.text);
    let mut y = rect.top() + 46.0 * s;
    let x0 = rect.left() + 18.0 * s;
    let x1 = rect.right() - 18.0 * s;
    let header = |ui: &Ui, text: &str, y: &mut f32| {
        ui.painter().text(pos2(x0, *y + 8.0 * s), Align2::LEFT_CENTER, text, FontId::proportional(10.0 * s), pal.faint);
        *y += 20.0 * s;
    };
    let item = |ed: &mut SculptEditor, ui: &mut Ui, text: &str, tip: &str, y: &mut f32| {
        let r = Rect::from_min_max(pos2(x0, *y), pos2(x1, *y + 22.0 * s));
        let resp = ui.interact(r, ui.scope_id().with(("menu_item", text)), Sense::click());
        if resp.hovered() {
            ui.painter().rect_filled(r, CornerRadius::same(4), with_alpha(color, 0.15));
        }
        ui.painter().text(pos2(x0 + 8.0 * s, r.center().y), Align2::LEFT_CENTER, text, FontId::proportional(12.0 * s), if resp.hovered() { pal.text } else { pal.muted });
        ed.hint(&resp, tip);
        *y += 24.0 * s;
        resp.clicked()
    };
    header(ui, "PRESET", &mut y);
    if item(ed, ui, "Init", "Remove every module and reset every control", &mut y) {
        init_params(ed, gui);
        *p = Patch::default();
        ed.st.overlay = Overlay::Select;
        return;
    }
    if let Some(k) = p.selected {
        if item(ed, ui, &format!("Reset {}", k.name()), "Back to the module's defaults (its controls and its waves)", &mut y) {
            reset_module(ed, gui, k);
            *p.module_mut(k) = Module::new(k);
            ed.st.overlay = Overlay::None;
            return;
        }
        for q in quick_presets(k) {
            if item(ed, ui, &format!("Reset {} to {}", k.name(), q), "Load this Quick Preset into the module", &mut y) {
                let mut m = Module::new(k);
                apply_quick_preset(k, q, &mut m);
                *p.module_mut(k) = m;
                ed.st.overlay = Overlay::None;
                return;
            }
        }
    }
    if item(ed, ui, "Save as Startup Preset", "Every new SoundSculptor starts with the current setup", &mut y) {
        save_startup(ed);
        ed.st.overlay = Overlay::None;
    }
    if item(ed, ui, "Remove Startup Preset", "New instances start empty again", &mut y) {
        if let Some(d) = craft_gui::presets::presets_dir(crate::factory::PLUGIN) {
            let _ = std::fs::remove_file(d.join(format!("{}.{}", craft_gui::presets::DEFAULT_NAME, craft_gui::presets::EXTENSION)));
        }
        ed.st.overlay = Overlay::None;
    }
    header(ui, "FILES", &mut y);
    if item(ed, ui, "Show User Noise Folder", "Put WAV loops here; they appear in Noise's menu under User", &mut y) {
        crate::loader::open_folder(crate::loader::noise_dir());
    }
    if item(ed, ui, "Show User Reverb Folder", "Put WAV impulse responses here; they appear in Reverb's menu under User", &mut y) {
        crate::loader::open_folder(crate::loader::reverb_dir());
    }
    if item(ed, ui, "Show Presets Folder", "Where your presets and favorite waves are kept", &mut y) {
        crate::loader::open_folder(craft_gui::presets::plugin_dir(crate::factory::PLUGIN));
    }
    header(ui, "HELP", &mut y);
    if item(ed, ui, "Wave Editing Quick Guide", "The mouse and keyboard moves of the wave editor", &mut y) {
        ed.st.overlay = Overlay::Guide;
    }
}

/// Every parameter (but Bypass) back to its default, as one undoable host gesture each.
fn init_params(ed: &SculptEditor, gui: &GuiContext) {
    for (id, ptr, _) in ed.params.param_map() {
        if crate::factory::NOT_IN_PRESETS.contains(&id.as_str()) {
            continue;
        }
        // SAFETY: the pointers come from the plugin's own live parameters
        unsafe {
            let n = ptr.default_normalized_value();
            if (ptr.unmodulated_normalized_value() - n).abs() > 1e-6 {
                gui.raw_begin_set_parameter(ptr);
                gui.raw_set_parameter_normalized(ptr, n);
                gui.raw_end_set_parameter(ptr);
            }
        }
    }
}

/// One module's parameters back to their defaults.
fn reset_module(ed: &SculptEditor, gui: &GuiContext, k: Kind) {
    let prefix = format!("{}_", k.key());
    for (id, ptr, _) in ed.params.param_map() {
        if !id.starts_with(&prefix) || id == format!("{}on", prefix) {
            continue;
        }
        // SAFETY: as above
        unsafe {
            let n = ptr.default_normalized_value();
            gui.raw_begin_set_parameter(ptr);
            gui.raw_set_parameter_normalized(ptr, n);
            gui.raw_end_set_parameter(ptr);
        }
    }
}

fn save_startup(ed: &SculptEditor) {
    use craft_gui::presets::ExtraState;
    let mut preset = craft_gui::presets::capture(ed.params.as_ref(), "SoundSculptor", env!("CARGO_PKG_VERSION"), craft_gui::presets::DEFAULT_NAME, crate::factory::NOT_IN_PRESETS);
    preset.state = Some(ed.handle.capture());
    if let Some(d) = craft_gui::presets::presets_dir(crate::factory::PLUGIN) {
        let _ = preset.save(&d.join(format!("{}.{}", craft_gui::presets::DEFAULT_NAME, craft_gui::presets::EXTENSION)));
    }
}

fn guide(ed: &mut SculptEditor, ui: &mut Ui, s: f32, rect: Rect) {
    let pal = ed.pal;
    title(ui, rect, s, "Wave editing quick guide", pal.text);
    let rows: &[(&str, &str)] = &[
        ("Pointer", ""),
        ("Add a point", "Click anywhere"),
        ("Add a soft point", "Ctrl+click"),
        ("Move a point", "Drag it"),
        ("Bend a line", "Drag the line"),
        ("Line / curve", "Click a point"),
        ("Soften a corner", "Shift+click a point"),
        ("Delete a point", "Double-click it"),
        ("Point weight", "Right-click a point: Hard, Medium, Soft"),
        ("Select", "Drag in empty space; drag the box to move"),
        ("Scale", "Drag the box's handles (Alt: around the center, Ctrl on the sides: skew)"),
        ("Lock", "Alt while moving: up and down only; Alt+Ctrl: sideways only"),
        ("Snap", "Hold Shift for the opposite of the Snap button"),
        ("Pens", ""),
        ("Add a shape", "Click (lines, arcs and S-curves always snap)"),
        ("Repeat it", "Click again without moving"),
        ("Size it", "Drag: sideways for length, up and down for height"),
        ("Pointer for a moment", "Hold Shift"),
        ("Wave menu", "Right-click empty space: flip, copy and paste, grid, oscilloscope"),
        ("Controls", "Drag up/down (Shift: fine), wheel, double-click to type, Ctrl+click to reset"),
    ];
    let mut y = rect.top() + 48.0 * s;
    for (a, b) in rows {
        let painter = ui.painter();
        if b.is_empty() {
            y += 4.0 * s;
            painter.text(pos2(rect.left() + 22.0 * s, y + 8.0 * s), Align2::LEFT_CENTER, *a, FontId::proportional(12.5 * s), pal.accent);
        } else {
            painter.text(pos2(rect.left() + 30.0 * s, y + 8.0 * s), Align2::LEFT_CENTER, *a, FontId::proportional(11.5 * s), pal.text);
            painter.text(pos2(rect.left() + 220.0 * s, y + 8.0 * s), Align2::LEFT_CENTER, *b, FontId::proportional(11.5 * s), pal.muted);
        }
        y += 23.0 * s;
    }
}
