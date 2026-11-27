//! The Navigator view: choose a target and settings, let it listen, then fine-tune the result.

use super::chain::write_chain;
use super::plot::{self, Plot};
use super::Ctx;
use crate::navigator::{find_target, intensity_scale, plan, target_from_reference, Measured, NavigatorState, Plan, StoredTarget, INTENSITIES};
use crate::params::ModuleKind;
use crate::shared::trace;
use egui::{pos2, vec2, Align, Align2, Color32, FontId, Layout, Rect, RichText, Sense, Shape, Stroke, Ui, UiBuilder};
use nucleon_dsp::targets::{genres, tonal_at, tunnel_db, THIRD_OCTAVES};
use nucleon_kit::theme::{self, with_alpha};
use nucleon_kit::widgets::{hslider, param_power, set, toggle};
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};

type Job<T> = Arc<Mutex<Option<T>>>;

#[derive(Default)]
pub struct NavUi {
    pub listening: bool,
    pub analyzing: Option<Job<Measured>>,
    pub custom_job: Option<Job<Result<StoredTarget, String>>>,
    pub setup: bool,
}

fn state(c: &Ctx) -> NavigatorState {
    c.params.session.read().map(|s| s.navigator.clone()).unwrap_or_default()
}

fn save_state(c: &Ctx, st: &NavigatorState) {
    if let Ok(mut s) = c.params.session.write() {
        if s.navigator != *st {
            s.navigator = st.clone();
        }
    }
}

fn custom_targets(c: &Ctx) -> Vec<StoredTarget> {
    c.params.session.read().map(|s| s.custom_targets.clone()).unwrap_or_default()
}

/// Applies a plan: the chain, then every listed parameter.
fn apply(c: &mut Ctx, p: &Plan, st: &mut NavigatorState, target_tonal: [f32; 31]) {
    // Keep modules the plan doesn't use if they are already in the chain, after the plan's ones
    let mut order = p.chain.clone();
    if let Some(max_pos) = order.iter().position(|&k| k == ModuleKind::Maximizer) {
        let (chain, n) = c.params.chain();
        for &k in &chain[..n] {
            if !order.contains(&k) {
                order.insert(max_pos.min(order.len() - 1), k);
            }
        }
    }
    write_chain(c, &order);
    for (id, v) in &p.values {
        c.set_by_id(id, *v);
    }
    for (id, name) in &p.enums {
        c.set_enum_by_id(id, name);
    }
    st.base_gain = p.base_gain;
    st.vocal_ok = p.vocal_ok;
    st.analyzed = true;
    if let Ok(mut s) = c.params.session.write() {
        s.navigator_tonal = target_tonal.to_vec();
    }
    c.history.touch();
    c.update_view(|v| v.selected = 0);
}

pub fn show(ui: &mut Ui, rect: Rect, c: &mut Ctx) {
    ui.painter().rect_filled(rect, 0.0, theme::BG);
    let mut st = state(c);
    poll_jobs(c, &mut st);
    let inner = rect.shrink(14.0);
    if c.ui.nav.listening || c.ui.nav.analyzing.is_some() {
        listening(ui, inner, c, &st);
    } else if !st.analyzed || c.ui.nav.setup {
        setup(ui, inner, c, &mut st);
    } else {
        results(ui, inner, c, &mut st);
    }
    save_state(c, &st);
}

fn poll_jobs(c: &mut Ctx, st: &mut NavigatorState) {
    // Capture until enough audio arrived, then analyze on a worker thread
    if c.ui.nav.listening {
        let need = (st.analysis_seconds.clamp(4.0, 60.0) * c.sr) as usize;
        let have = c.an.capture.as_ref().map_or(0, |(l, _)| l.len());
        if have >= need {
            c.shared.navigator_capture.store(false, Ordering::Relaxed);
            c.ui.nav.listening = false;
            if let Some((l, r)) = c.an.capture.take() {
                let job: Job<Measured> = Arc::new(Mutex::new(None));
                let out = job.clone();
                let sr = c.sr;
                std::thread::spawn(move || {
                    let m = crate::navigator::analyze(&l, &r, sr);
                    if let Ok(mut o) = out.lock() {
                        *o = Some(m);
                    }
                });
                c.ui.nav.analyzing = Some(job);
            }
        }
    }
    let done = c.ui.nav.analyzing.as_ref().and_then(|j| j.lock().ok().and_then(|mut o| o.take()));
    if let Some(m) = done {
        c.ui.nav.analyzing = None;
        let custom = custom_targets(c);
        let target = find_target(&st.target, &custom);
        st.measured = Some(m.clone());
        let p = plan(&m, &target, st);
        apply(c, &p, st, target.tonal);
        c.ui.nav.setup = false;
        c.ui.flash(format!("The Navigator built a chain toward \"{}\"", target.name));
    }
    let custom_done = c.ui.nav.custom_job.as_ref().and_then(|j| j.lock().ok().and_then(|mut o| o.take()));
    if let Some(r) = custom_done {
        c.ui.nav.custom_job = None;
        match r {
            Ok(t) => {
                let name = t.name.clone();
                if let Ok(mut s) = c.params.session.write() {
                    s.custom_targets.retain(|x| x.name != t.name);
                    s.custom_targets.push(t);
                }
                st.target = name;
            }
            Err(e) => c.ui.flash(format!("Could not use that file: {e}")),
        }
    }
}

fn start(c: &mut Ctx) {
    c.an.capture = Some((Vec::new(), Vec::new()));
    c.shared.navigator_capture.store(true, Ordering::Relaxed);
    c.ui.nav.listening = true;
}

fn target_list(ui: &mut Ui, c: &mut Ctx, st: &mut NavigatorState, height: f32) {
    ui.horizontal(|ui| {
        for (i, n) in ["All", "Genres", "Custom"].iter().enumerate() {
            if toggle(ui, st.filter == i as u8, n, theme::VIOLET).clicked() {
                st.filter = i as u8;
            }
        }
        if toggle(ui, st.favorites_only, "Favorites", theme::WARN).on_hover_text("Show only favorite targets").clicked() {
            st.favorites_only = !st.favorites_only;
        }
        if ui.button("+").on_hover_text("Make a target from an audio file (its loudest eight seconds)").clicked() && c.ui.nav.custom_job.is_none() {
            if let Some(path) = rfd::FileDialog::new().add_filter("Audio", &["wav", "aif", "aiff", "mp3", "flac", "m4a", "aac"]).pick_file() {
                let job: Job<Result<StoredTarget, String>> = Arc::new(Mutex::new(None));
                let out = job.clone();
                std::thread::spawn(move || {
                    let r = crate::reference::load(&path).map(|a| {
                        let name = path.file_stem().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| "Custom".into());
                        target_from_reference(&name, &a.left, &a.right, a.sample_rate)
                    });
                    if let Ok(mut o) = out.lock() {
                        *o = Some(r);
                    }
                });
                c.ui.nav.custom_job = Some(job);
            }
        }
        if c.ui.nav.custom_job.is_some() {
            ui.spinner();
        }
    });
    let custom = custom_targets(c);
    let mut names: Vec<(String, bool)> = Vec::new();
    if st.filter != 2 {
        names.extend(genres().into_iter().map(|g| (g.name, false)));
    }
    if st.filter != 1 {
        names.extend(custom.iter().map(|t| (t.name.clone(), true)));
    }
    egui::ScrollArea::vertical().id_salt("nav_targets").max_height(height).show(ui, |ui| {
        for (name, is_custom) in names {
            let fav = st.favorites.contains(&name);
            if st.favorites_only && !fav {
                continue;
            }
            ui.horizontal(|ui| {
                if ui.selectable_label(st.target == name, RichText::new(&name).size(13.0)).clicked() {
                    st.target = name.clone();
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if star(ui, fav).on_hover_text("Favorite").clicked() {
                        if fav {
                            st.favorites.retain(|f| f != &name);
                        } else {
                            st.favorites.push(name.clone());
                        }
                    }
                    if is_custom && ui.small_button("×").on_hover_text("Delete this target").clicked() {
                        if let Ok(mut s) = c.params.session.write() {
                            s.custom_targets.retain(|t| t.name != name);
                        }
                    }
                });
            });
        }
    });
}

fn setup(ui: &mut Ui, rect: Rect, c: &mut Ctx, st: &mut NavigatorState) {
    let left = Rect::from_min_size(rect.min, vec2(rect.width() * 0.36, rect.height()));
    let right = Rect::from_min_max(pos2(left.right() + 16.0, rect.top()), rect.max);
    let mut lui = ui.new_child(UiBuilder::new().max_rect(left));
    lui.label(RichText::new("TARGET").size(12.0).strong().color(theme::VIOLET));
    lui.label(RichText::new("The sound to aim for: a genre's typical balance, or one of your reference files.").size(11.0).color(theme::TEXT_DIM));
    target_list(&mut lui, c, st, left.height() - 80.0);

    let mut rui = ui.new_child(UiBuilder::new().max_rect(right));
    let ui = &mut rui;
    ui.label(RichText::new("PROCESSING").size(12.0).strong().color(theme::VIOLET));
    ui.horizontal_wrapped(|ui| {
        let m = &mut st.modules;
        for (on, name) in [(&mut m.equalizer, "Equalizer"), (&mut m.clarifier, "Clarifier"), (&mut m.tonal, "Tonal Balancer"), (&mut m.micro, "Microdynamics"), (&mut m.width, "Stereo Width"), (&mut m.rebalance, "Vocal Balance"), (&mut m.maximizer, "Maximizer")] {
            if toggle(ui, *on, name, theme::ACCENT).clicked() {
                *on = !*on;
            }
        }
    });
    ui.horizontal(|ui| {
        if ui.button("Enable All").clicked() {
            st.modules = Default::default();
        }
        if ui.button("Disable All").clicked() {
            let m = &mut st.modules;
            for f in [&mut m.equalizer, &mut m.clarifier, &mut m.tonal, &mut m.micro, &mut m.width, &mut m.rebalance, &mut m.maximizer] {
                *f = false;
            }
        }
    });
    ui.add_space(8.0);
    ui.add(egui::Slider::new(&mut st.analysis_seconds, 4.0..=60.0).text("seconds of listening").integer());
    ui.label(RichText::new("Play the loudest, fullest part of the song (a final chorus, for example).").size(11.0).color(theme::TEXT_DIM));
    ui.add_space(8.0);
    ui.label(RichText::new("INTENSITY").size(11.0).color(theme::TEXT_DIM));
    ui.horizontal(|ui| {
        for (i, n) in INTENSITIES.iter().enumerate() {
            if toggle(ui, st.intensity == i as u8, n, theme::VIOLET).clicked() {
                st.intensity = i as u8;
            }
        }
    });
    ui.add_space(8.0);
    ui.label(RichText::new("LOUDNESS").size(11.0).color(theme::TEXT_DIM));
    ui.horizontal(|ui| {
        ui.add(egui::Slider::new(&mut st.loudness, -24.0..=-5.0).text("LUFS target"));
    });
    ui.horizontal(|ui| {
        if toggle(ui, st.destination == 0, "Full Scale", theme::GOLD).on_hover_text("Output -0.1 dBFS, sample peaks").clicked() {
            st.destination = 0;
            st.output_level = -0.1;
            st.true_peak = false;
        }
        if toggle(ui, st.destination == 1, "Streaming", theme::GOLD).on_hover_text("Output -1 dBFS true peak, for lossy coding and loudness normalization").clicked() {
            st.destination = 1;
            st.output_level = -1.0;
            st.true_peak = true;
        }
    });
    ui.add_space(16.0);
    ui.horizontal(|ui| {
        if st.analyzed && ui.button("Back").clicked() {
            c.ui.nav.setup = false;
        }
        let go = egui::Button::new(RichText::new("Start Navigator").size(15.0).strong().color(theme::BG)).fill(theme::VIOLET).min_size(vec2(200.0, 34.0));
        if ui.add(go).on_hover_text("Start playback; the Navigator listens, then builds the chain").clicked() {
            start(c);
        }
    });
}

fn listening(ui: &mut Ui, rect: Rect, c: &mut Ctx, st: &NavigatorState) {
    let painter = ui.painter_at(rect);
    let need = st.analysis_seconds.clamp(4.0, 60.0);
    let have = c.an.capture.as_ref().map_or(0, |(l, _)| l.len()) as f32 / c.sr;
    let t = (have / need).clamp(0.0, 1.0);
    let center = rect.center();
    let r = 70.0;
    painter.circle_stroke(center, r, Stroke::new(4.0, theme::PANEL_HI));
    let pts: Vec<_> = (0..=64).map(|i| center + egui::Vec2::angled(-std::f32::consts::FRAC_PI_2 + i as f32 / 64.0 * t * std::f32::consts::TAU) * r).collect();
    painter.add(Shape::line(pts, Stroke::new(4.0, theme::VIOLET)));
    let msg = if c.ui.nav.analyzing.is_some() {
        "Analyzing...".to_string()
    } else if have < 0.2 {
        "Waiting for audio: start playback".to_string()
    } else {
        format!("Listening {have:.0} / {need:.0} s")
    };
    painter.text(center, Align2::CENTER_CENTER, msg, FontId::proportional(15.0), theme::TEXT);
    let b = Rect::from_center_size(center + vec2(0.0, r + 40.0), vec2(120.0, 28.0));
    let mut bui = ui.new_child(UiBuilder::new().max_rect(b));
    if bui.button("Cancel").clicked() {
        c.ui.nav.listening = false;
        c.ui.nav.analyzing = None;
        c.an.capture = None;
        c.shared.navigator_capture.store(false, Ordering::Relaxed);
    }
}

/// A clickable favorite star, painted (the UI font has no star glyph).
fn star(ui: &mut Ui, filled: bool) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(18.0, 18.0), Sense::click());
    let center = rect.center() + egui::vec2(0.0, 0.8);
    let pts: Vec<_> = (0..10)
        .map(|i| {
            let r = if i % 2 == 0 { 7.5 } else { 3.2 };
            let a = std::f32::consts::PI * (i as f32 / 5.0 - 0.5);
            center + egui::vec2(a.cos(), a.sin()) * r
        })
        .collect();
    let color = if filled { theme::GOLD } else if resp.hovered() { theme::TEXT_DIM } else { theme::TEXT_FAINT };
    let painter = ui.painter();
    if filled {
        for i in 0..10 {
            painter.add(egui::Shape::convex_polygon(vec![center, pts[i], pts[(i + 1) % 10]], color, Stroke::NONE));
        }
    } else {
        painter.add(egui::Shape::closed_line(pts, Stroke::new(1.2, color)));
    }
    resp
}

fn section(ui: &mut Ui, rect: Rect, title: &str, add: impl FnOnce(&mut Ui)) {
    ui.painter().rect_filled(rect, 8.0, theme::PANEL);
    let mut child = ui.new_child(UiBuilder::new().max_rect(rect.shrink(12.0)));
    child.label(RichText::new(title).size(12.0).strong().color(theme::VIOLET));
    add(&mut child);
}

fn results(ui: &mut Ui, rect: Rect, c: &mut Ctx, st: &mut NavigatorState) {
    let custom = custom_targets(c);
    let target = find_target(&st.target, &custom);
    // Header row
    let head = Rect::from_min_size(rect.min, vec2(rect.width(), 34.0));
    let mut hui = ui.new_child(UiBuilder::new().max_rect(head).layout(Layout::left_to_right(Align::Center)));
    hui.label(RichText::new(format!("Target: {}", target.name)).size(15.0).strong());
    hui.add_space(10.0);
    hui.label(RichText::new(format!("Intensity: {}", INTENSITIES[st.intensity as usize])).color(theme::TEXT_DIM));
    hui.with_layout(Layout::right_to_left(Align::Center), |ui| {
        if ui.button("Relearn").on_hover_text("Listen again and rebuild the chain").clicked() {
            start(c);
        }
        if ui.button("Settings").clicked() {
            c.ui.nav.setup = true;
        }
        if ui.button("Modules").on_hover_text("See and edit every module").clicked() {
            c.update_view(|v| v.navigator = false);
        }
        nucleon_kit::widgets::param_toggle(ui, c.setter, &c.params.gain_match, "Gain Match", theme::ACCENT);
        nucleon_kit::widgets::param_toggle(ui, c.setter, &c.params.bypass, "Bypass", theme::WARN);
    });

    let body = Rect::from_min_max(pos2(rect.left(), head.bottom() + 8.0), rect.max);
    let col1 = Rect::from_min_size(body.min, vec2(body.width() * 0.22, body.height()));
    let col2 = Rect::from_min_max(pos2(col1.right() + 10.0, body.top()), pos2(body.left() + body.width() * 0.68, body.bottom()));
    let col3 = Rect::from_min_max(pos2(col2.right() + 10.0, body.top()), body.max);

    // Target library: switching re-plans from the stored measurement
    section(ui, col1, "TARGET LIBRARY", |ui| {
        let before = st.target.clone();
        target_list(ui, c, st, col1.height() - 70.0);
        if st.target != before {
            if let Some(m) = st.measured.clone() {
                let t = find_target(&st.target, &custom_targets(c));
                let p = plan(&m, &t, st);
                apply(c, &p, st, t.tonal);
            }
        }
    });

    // Tonal balance
    let tonal = Rect::from_min_max(col2.min, pos2(col2.max.x, col2.top() + col2.height() * 0.55));
    section(ui, tonal, "TONAL BALANCE", |ui| {
        let r = Rect::from_min_max(ui.cursor().min, pos2(tonal.right() - 12.0, tonal.bottom() - 46.0));
        tunnel(ui, r, c, &target.tonal);
        ui.allocate_rect(r, Sense::hover());
        ui.horizontal(|ui| {
            param_power(ui, c.setter, &c.params.eq1.on, 20.0);
            hslider(ui, c.setter, &c.params.eq1.amount, r.width() - 40.0, "Equalizer", theme::VIOLET, false);
        });
    });
    // Loudness
    let loud = Rect::from_min_max(pos2(col2.left(), tonal.bottom() + 10.0), col2.max);
    section(ui, loud, "LOUDNESS", |ui| {
        let p = &c.params.maximizer;
        ui.horizontal(|ui| {
            param_power(ui, c.setter, &p.on, 20.0);
            // The Maximizer slider moves the gain by up to 4 dB around the planned gain
            let base = st.base_gain;
            let mut off = (p.gain.value() - base).clamp(-4.0, 4.0);
            if ui.add(egui::Slider::new(&mut off, -4.0..=4.0).fixed_decimals(1).suffix(" dB").text("Maximizer")).changed() {
                set(c.setter, &p.gain, (base + off).clamp(0.0, 30.0));
            }
            ui.label(RichText::new(format!("{:.1} LUFS short-term", c.shared.output.short_term.load(Ordering::Relaxed))).monospace().color(theme::GOLD));
        });
        ui.horizontal(|ui| {
            if toggle(ui, st.destination == 0, "Full Scale", theme::GOLD).clicked() {
                st.destination = 0;
                set(c.setter, &p.ceiling, -0.1);
                set(c.setter, &p.true_peak, false);
            }
            if toggle(ui, st.destination == 1, "Streaming", theme::GOLD).clicked() {
                st.destination = 1;
                set(c.setter, &p.ceiling, -1.0);
                set(c.setter, &p.true_peak, true);
            }
        });
        let r = Rect::from_min_max(ui.cursor().min, pos2(loud.right() - 12.0, loud.bottom() - 12.0));
        if r.height() > 20.0 {
            let painter = ui.painter_at(r);
            painter.rect_filled(r, 4.0, theme::DISPLAY_BG);
            super::panels::gr_trace(&painter, r, c, trace::MAX_GR_L, theme::GOLD, 18.0);
        }
    });

    // Vocal balance and extras
    let vox = Rect::from_min_max(col3.min, pos2(col3.max.x, col3.top() + 120.0));
    section(ui, vox, "VOCAL BALANCE", |ui| {
        let p = &c.params.rebalance;
        let (chain, n) = c.params.chain();
        let used = chain[..n].contains(&ModuleKind::MixRebalance);
        if st.vocal_ok && !used {
            ui.label(RichText::new("The vocal level already suits the target: no change needed").color(theme::OK));
        } else if !used {
            ui.label(RichText::new("No vocal adjustment").color(theme::TEXT_DIM));
        } else {
            ui.horizontal(|ui| {
                param_power(ui, c.setter, &p.on, 20.0);
                hslider(ui, c.setter, &p.gain, vox.width() - 60.0, "Vocal level", theme::ACCENT, true);
            });
        }
    });
    let extras = Rect::from_min_max(pos2(col3.left(), vox.bottom() + 10.0), col3.max);
    section(ui, extras, "EXTRAS", |ui| {
        let w = extras.width() - 60.0;
        let rows: [(&nice_plug::prelude::BoolParam, &nice_plug::prelude::FloatParam, &str); 4] = [
            (&c.params.micro.on, &c.params.micro.amount, "Dynamics Match"),
            (&c.params.width.on, &c.params.width.amount, "Width Match"),
            (&c.params.clarity.on, &c.params.clarity.lanes[0].amount, "Clarifier"),
            (&c.params.tonal.on, &c.params.tonal.lanes[0].amount, "Tonal Balancer"),
        ];
        for (on, amount, name) in rows {
            ui.horizontal(|ui| {
                param_power(ui, c.setter, on, 20.0);
                hslider(ui, c.setter, amount, w, name, theme::VIOLET, false);
            });
            ui.add_space(4.0);
        }
        if let Some(m) = &st.measured {
            ui.add_space(8.0);
            ui.label(RichText::new(format!("Measured: {:.1} LUFS · width {:.0}/{:.0}/{:.0}/{:.0} dB", m.loudness, m.width_db[0], m.width_db[1], m.width_db[2], m.width_db[3])).size(10.5).color(theme::TEXT_DIM));
        }
        let _ = intensity_scale;
    });
}

/// The target tunnel with the output's long-term tonal balance.
fn tunnel(ui: &mut Ui, r: Rect, c: &Ctx, target: &[f32; 31]) {
    let plot = Plot::new(r, 12.0, -12.0);
    let painter = ui.painter_at(r);
    plot::grid(&painter, &plot, 4.0, true);
    let up: Vec<_> = THIRD_OCTAVES.iter().map(|&f| plot.pos(f as f64, tunnel_db(f))).collect();
    let down: Vec<_> = THIRD_OCTAVES.iter().map(|&f| plot.pos(f as f64, -tunnel_db(f))).collect();
    for i in 1..up.len() {
        painter.add(Shape::convex_polygon(vec![up[i - 1], up[i], down[i], down[i - 1]], with_alpha(theme::VIOLET, 0.22), Stroke::NONE));
    }
    let tb = c.an.tonal_balance(c.sr);
    if c.an.output.average.iter().any(|&v| v > 1e-12) {
        let pts: Vec<_> = THIRD_OCTAVES.iter().enumerate().map(|(i, &f)| plot.pos(f as f64, (tb[i] - tonal_at(target, f)).clamp(-12.0, 12.0))).collect();
        painter.add(Shape::line(pts, Stroke::new(2.0, Color32::WHITE)));
    }
    painter.text(r.left_top() + vec2(8.0, 10.0), Align2::LEFT_CENTER, "Inside the band is on target (white: your master, long-term)", FontId::proportional(10.5), theme::TEXT_DIM);
}
