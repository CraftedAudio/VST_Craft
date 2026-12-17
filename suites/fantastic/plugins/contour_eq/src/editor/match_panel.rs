//! EQ Match: analyze the input, pick a reference, and turn the difference into EQ bands.

use super::bands;
use super::coords::Coords;
use super::UiState;
use crate::matching::{self, LongTermAnalyzer, Snapshot, MATCH_FFT};
use crate::params::EqParams;
use crate::shared::Shared;
use egui::{pos2, Align2, Color32, ComboBox, CornerRadius, Pos2, RichText, Shape as EShape, Stroke, Ui};
use craft_dsp::eqfit::{self, grid_freq, GRID_POINTS};
use craft_dsp::filter::BandDesign;
use craft_gui::theme::{self, with_alpha};
use craft_gui::widgets::toggle_button;
use nice_plug::prelude::*;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::sync::atomic::Ordering;
use std::sync::Mutex;

/// Seconds of non-silent audio needed before a spectrum counts as analyzed.
const MIN_SECONDS: f32 = 3.0;
const MAX_FILE_SECONDS: f64 = 600.0;
const INPUT_COLOR: Color32 = Color32::from_rgb(0x4f, 0xc3, 0xf7);
const REFERENCE_COLOR: Color32 = Color32::from_rgb(0xff, 0x7a, 0x9a);

#[derive(Clone, PartialEq)]
pub enum RefSource {
    SideChain,
    /// The plugin's own input, recorded at a different moment (e.g. an earlier take).
    Input,
    /// Another instance's post-EQ output.
    Instance(u64, String),
    /// A saved reference spectrum or an analyzed audio file, already on the curve grid.
    Static(String, Vec<f32>),
}

impl RefSource {
    fn label(&self) -> String {
        match self {
            RefSource::SideChain => "Side chain".into(),
            RefSource::Input => "Plugin input (record now)".into(),
            RefSource::Instance(_, name) => format!("Track: {name}"),
            RefSource::Static(name, _) => name.clone(),
        }
    }

    fn is_recorded(&self) -> bool {
        matches!(self, RefSource::SideChain | RefSource::Input)
    }
}

pub enum Stage {
    Analyze,
    Matched {
        target: Vec<f32>,
        fits: Vec<Vec<BandDesign>>,
        /// Number of bands to use (1-based index into `fits`).
        detail: usize,
    },
}

pub struct MatchUi {
    pub open: bool,
    source: RefSource,
    stage: Stage,
    save_name: String,
    message: Option<String>,
    saved: Vec<(String, PathBuf)>,
    input: Option<(Vec<f32>, f32)>,
    reference: Option<(Vec<f32>, f32)>,
}

impl Default for MatchUi {
    fn default() -> Self {
        Self {
            open: false,
            source: RefSource::SideChain,
            stage: Stage::Analyze,
            save_name: String::new(),
            message: None,
            saved: Vec::new(),
            input: None,
            reference: None,
        }
    }
}

#[derive(Serialize, Deserialize)]
struct SavedSpectrum {
    name: String,
    /// dB values on the matching grid (20 Hz to 20 kHz, log spaced).
    db: Vec<f32>,
}

fn spectra_dir() -> Option<PathBuf> {
    craft_gui::presets::plugin_dir(crate::factory::PLUGIN).map(|d| d.join("Reference Spectra"))
}

fn list_saved() -> Vec<(String, PathBuf)> {
    let Some(dir) = spectra_dir() else {
        return Vec::new();
    };
    let mut v: Vec<(String, PathBuf)> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|e| e == "json"))
        .filter_map(|p| {
            let s: SavedSpectrum = serde_json::from_str(&std::fs::read_to_string(&p).ok()?).ok()?;
            Some((s.name, p))
        })
        .collect();
    v.sort_by(|a, b| a.0.to_lowercase().cmp(&b.0.to_lowercase()));
    v
}

fn load_saved(path: &PathBuf) -> Option<Vec<f32>> {
    let s: SavedSpectrum = serde_json::from_str(&std::fs::read_to_string(path).ok()?).ok()?;
    (s.db.len() == GRID_POINTS).then_some(s.db)
}

fn save_spectrum(name: &str, db: &[f32]) -> Result<(), String> {
    let dir = spectra_dir().ok_or("No documents folder found")?;
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let file: String = name
        .chars()
        .map(|c| if c.is_alphanumeric() || " -_".contains(c) { c } else { '_' })
        .collect();
    let json = serde_json::to_string(&SavedSpectrum {
        name: name.to_string(),
        db: db.to_vec(),
    })
    .map_err(|e| e.to_string())?;
    std::fs::write(dir.join(format!("{}.json", file.trim())), json).map_err(|e| e.to_string())
}

/// Decodes a WAV file and averages its spectrum.
fn analyze_wav(path: &PathBuf) -> Result<Vec<f32>, String> {
    let mut reader = hound::WavReader::open(path).map_err(|e| e.to_string())?;
    let spec = reader.spec();
    let channels = spec.channels.max(1) as usize;
    let max_samples = (MAX_FILE_SECONDS * spec.sample_rate as f64) as usize * channels;
    let samples: Vec<f32> = match spec.sample_format {
        hound::SampleFormat::Float => reader
            .samples::<f32>()
            .take(max_samples)
            .filter_map(Result::ok)
            .collect(),
        hound::SampleFormat::Int => {
            let scale = 1.0 / (1i64 << (spec.bits_per_sample.saturating_sub(1))) as f32;
            reader
                .samples::<i32>()
                .take(max_samples)
                .filter_map(Result::ok)
                .map(|s| s as f32 * scale)
                .collect()
        }
    };
    let mut analyzer = LongTermAnalyzer::default();
    for frame in samples.chunks(channels) {
        analyzer.push(frame.iter().sum::<f32>() / channels as f32);
    }
    let out = Mutex::new(Snapshot {
        power: vec![0.0; MATCH_FFT / 2 + 1],
        frames: 0,
        sample_rate: 0.0,
    });
    analyzer.publish(&out, spec.sample_rate as f32);
    let snap = out.into_inner().map_err(|e| e.to_string())?;
    if snap.frames == 0 {
        return Err("The file is silent or too short".into());
    }
    Ok(eqfit::power_to_grid(&snap.power, snap.sample_rate as f64, MATCH_FFT))
}

fn to_grid(snap: &Snapshot) -> Option<(Vec<f32>, f32)> {
    (snap.frames > 0 && snap.sample_rate > 0.0).then(|| {
        (
            eqfit::power_to_grid(&snap.power, snap.sample_rate as f64, MATCH_FFT),
            snap.seconds(),
        )
    })
}

impl MatchUi {
    pub fn set_open(&mut self, shared: &Shared, open: bool) {
        if open == self.open {
            return;
        }
        self.open = open;
        let m = &shared.matching;
        if open {
            matching::add_listener();
            m.record_input.store(true, Ordering::Relaxed);
            m.record_reference.store(true, Ordering::Relaxed);
            m.reset_input.store(true, Ordering::Relaxed);
            m.reset_reference.store(true, Ordering::Relaxed);
            m.listening.store(true, Ordering::Relaxed);
            self.stage = Stage::Analyze;
            self.message = None;
            self.saved = list_saved();
        } else {
            m.listening.store(false, Ordering::Relaxed);
            matching::remove_listener();
        }
    }

    fn set_source(&mut self, shared: &Shared, source: RefSource) {
        let m = &shared.matching;
        m.reference_from_input
            .store(source == RefSource::Input, Ordering::Relaxed);
        if source.is_recorded() {
            m.reset_reference.store(true, Ordering::Relaxed);
            m.record_reference.store(true, Ordering::Relaxed);
            // Recording the reference from the input means the input itself should pause
            if source == RefSource::Input {
                m.record_input.store(false, Ordering::Relaxed);
            }
        }
        if matches!(source, RefSource::Instance(..)) {
            matching::restart_all_outputs();
        }
        self.source = source;
        self.message = None;
    }

    /// Pulls the latest analysis results. Call once per frame while open.
    fn refresh(&mut self, shared: &Shared) {
        let m = &shared.matching;
        self.input = m.input.lock().ok().and_then(|s| to_grid(&s));
        self.reference = match &self.source {
            RefSource::SideChain | RefSource::Input => m.reference.lock().ok().and_then(|s| to_grid(&s)),
            RefSource::Instance(id, _) => matching::instance_output(*id).and_then(|s| to_grid(&s)),
            RefSource::Static(_, db) => Some((db.clone(), f32::INFINITY)),
        };
    }

    fn ready(&self) -> bool {
        let ok = |s: &Option<(Vec<f32>, f32)>| s.as_ref().is_some_and(|(_, secs)| *secs >= MIN_SECONDS);
        ok(&self.input) && ok(&self.reference)
    }

    fn run_match(&mut self, free_slots: usize) {
        let (Some((input, _)), Some((reference, _))) = (&self.input, &self.reference) else {
            return;
        };
        let target = eqfit::match_target(input, reference);
        let fits = eqfit::fit(&target, free_slots.min(16));
        if fits.is_empty() {
            self.message = Some("The spectra already match. No bands needed.".into());
            return;
        }
        // Default detail: the fewest bands that get within 1 dB, like an "intelligent" choice
        let detail = fits
            .iter()
            .position(|f| rms(&eqfit::sum_responses(f), &target) < 1.0)
            .map_or(fits.len(), |i| i + 1);
        self.stage = Stage::Matched {
            target,
            fits,
            detail,
        };
    }
}

fn rms(a: &[f32], b: &[f32]) -> f32 {
    (a.iter().zip(b).map(|(x, y)| (x - y).powi(2)).sum::<f32>() / a.len() as f32).sqrt()
}

fn status_text(s: &Option<(Vec<f32>, f32)>, recording: bool) -> RichText {
    match s {
        Some((_, secs)) if secs.is_infinite() => RichText::new("ready").color(theme::OK),
        Some((_, secs)) if *secs >= MIN_SECONDS => {
            RichText::new(format!("{secs:.0} s analyzed")).color(theme::OK)
        }
        Some((_, secs)) => RichText::new(format!("{secs:.1} s analyzed...")).color(theme::ACCENT),
        None if recording => RichText::new("No audio detected. Start playback.").color(theme::WARN),
        None => RichText::new("paused").color(theme::TEXT_DIM),
    }
}

pub fn show(
    ui: &mut Ui,
    setter: &ParamSetter,
    params: &EqParams,
    shared: &Shared,
    st: &mut UiState,
    coords: &Coords,
) {
    if !st.matching.open {
        return;
    }
    st.matching.refresh(shared);
    let free = (0..params.bands.len())
        .filter(|&i| !params.bands[i].used.value() && !st.main.reserved[i])
        .count();
    let m = &shared.matching;
    let mut close = false;
    let mut finish: Option<Vec<BandDesign>> = None;

    let area = egui::Area::new(egui::Id::unique("eq_match_panel"))
        .pivot(Align2::CENTER_TOP)
        .fixed_pos(pos2(coords.rect.center().x, coords.rect.top() + 8.0))
        .order(egui::Order::Middle)
        .show(ui.ctx(), |ui| {
            egui::Frame::new()
                .fill(with_alpha(theme::PANEL, 0.97))
                .stroke(Stroke::new(1.0, theme::GRID_STRONG))
                .corner_radius(CornerRadius::same(8))
                .inner_margin(egui::Margin::same(10))
                .show(ui, |ui| {
                    ui.set_width(430.0);
                    ui.horizontal(|ui| {
                        ui.label(RichText::new("EQ MATCH").strong().color(theme::ACCENT));
                        ui.label(
                            RichText::new("Match this track's tone to a reference")
                                .size(11.0)
                                .color(theme::TEXT_DIM),
                        );
                    });
                    ui.separator();
                    let mu = &mut st.matching;
                    match &mut mu.stage {
                        Stage::Analyze => {
                            egui::Grid::new("match_grid").num_columns(4).spacing([8.0, 6.0]).show(ui, |ui| {
                                // Input row
                                ui.label(RichText::new("Input").color(INPUT_COLOR));
                                let rec = m.record_input.load(Ordering::Relaxed);
                                if toggle_button(ui, rec, if rec { "Recording" } else { "Paused" }, theme::WARN)
                                    .on_hover_text("Analyze the plugin input while audio plays")
                                    .clicked()
                                {
                                    m.record_input.store(!rec, Ordering::Relaxed);
                                }
                                ui.label(status_text(&mu.input, rec));
                                if ui.small_button("Reset").clicked() {
                                    m.reset_input.store(true, Ordering::Relaxed);
                                }
                                ui.end_row();

                                // Reference row
                                ui.label(RichText::new("Reference").color(REFERENCE_COLOR));
                                let mut chosen = None;
                                ComboBox::from_id_salt("match_source")
                                    .width(150.0)
                                    .selected_text(mu.source.label())
                                    .show_ui(ui, |ui| {
                                        for s in [RefSource::SideChain, RefSource::Input] {
                                            if ui.selectable_label(mu.source == s, s.label()).clicked() {
                                                chosen = Some(s);
                                            }
                                        }
                                        let others = matching::others(shared.instance.id);
                                        if !others.is_empty() {
                                            ui.separator();
                                            ui.label(RichText::new("Other tracks").size(10.0).color(theme::TEXT_DIM));
                                            for (id, name) in others {
                                                let s = RefSource::Instance(id, name);
                                                if ui.selectable_label(mu.source == s, s.label()).clicked() {
                                                    chosen = Some(s);
                                                }
                                            }
                                        }
                                        if !mu.saved.is_empty() {
                                            ui.separator();
                                            ui.label(RichText::new("Saved spectra").size(10.0).color(theme::TEXT_DIM));
                                            for (name, path) in &mu.saved {
                                                if ui.selectable_label(false, name).clicked() {
                                                    chosen = load_saved(path)
                                                        .map(|db| RefSource::Static(name.clone(), db));
                                                }
                                            }
                                        }
                                        ui.separator();
                                        if ui.button("Load audio file...").clicked() {
                                            if let Some(path) = rfd::FileDialog::new()
                                                .add_filter("WAV audio", &["wav"])
                                                .pick_file()
                                            {
                                                match analyze_wav(&path) {
                                                    Ok(db) => {
                                                        let name = path
                                                            .file_name()
                                                            .map(|n| n.to_string_lossy().into_owned())
                                                            .unwrap_or_else(|| "Audio file".into());
                                                        chosen = Some(RefSource::Static(name, db));
                                                    }
                                                    Err(e) => mu.message = Some(format!("Could not read file: {e}")),
                                                }
                                            }
                                        }
                                    });
                                if let Some(s) = chosen {
                                    mu.set_source(shared, s);
                                }
                                let ref_rec = m.record_reference.load(Ordering::Relaxed);
                                if mu.source.is_recorded() {
                                    ui.horizontal(|ui| {
                                        if toggle_button(ui, ref_rec, if ref_rec { "Rec" } else { "Paused" }, theme::WARN).clicked() {
                                            m.record_reference.store(!ref_rec, Ordering::Relaxed);
                                        }
                                        ui.label(status_text(&mu.reference, ref_rec));
                                    });
                                    if ui.small_button("Reset").clicked() {
                                        m.reset_reference.store(true, Ordering::Relaxed);
                                    }
                                } else {
                                    ui.label(status_text(&mu.reference, true));
                                    if matches!(mu.source, RefSource::Instance(..)) && ui.small_button("Reset").clicked() {
                                        matching::restart_all_outputs();
                                    }
                                }
                                ui.end_row();
                            });

                            ui.horizontal(|ui| {
                                ui.label(RichText::new("Save input as reference:").size(11.0).color(theme::TEXT_DIM));
                                ui.add(egui::TextEdit::singleline(&mut mu.save_name).hint_text("name").desired_width(120.0));
                                let can_save = !mu.save_name.trim().is_empty()
                                    && mu.input.as_ref().is_some_and(|(_, s)| *s >= MIN_SECONDS);
                                if ui.add_enabled(can_save, egui::Button::new("Save")).clicked() {
                                    if let Some((db, _)) = &mu.input {
                                        mu.message = Some(match save_spectrum(mu.save_name.trim(), db) {
                                            Ok(()) => format!("Saved \"{}\"", mu.save_name.trim()),
                                            Err(e) => format!("Save failed: {e}"),
                                        });
                                        mu.saved = list_saved();
                                    }
                                }
                            });

                            ui.horizontal(|ui| {
                                let ready = mu.ready();
                                if ui
                                    .add_enabled(ready && free > 0, egui::Button::new(RichText::new("  Match  ").strong()))
                                    .on_disabled_hover_text(if free == 0 {
                                        "All 24 bands are in use"
                                    } else {
                                        "Analyze at least 3 seconds of input and reference first"
                                    })
                                    .clicked()
                                {
                                    mu.run_match(free);
                                }
                                if ui.button("Close").clicked() {
                                    close = true;
                                }
                            });
                        }
                        Stage::Matched { target, fits, detail } => {
                            let n = fits.len();
                            ui.horizontal(|ui| {
                                ui.label("Detail");
                                ui.add(egui::Slider::new(detail, 1..=n).text("bands"));
                            });
                            let err = rms(&eqfit::sum_responses(&fits[*detail - 1]), target);
                            ui.label(
                                RichText::new(format!("Remaining difference: {err:.1} dB RMS"))
                                    .size(11.0)
                                    .color(theme::TEXT_DIM),
                            );
                            let mut back = false;
                            ui.horizontal(|ui| {
                                if ui.button(RichText::new("  Finish  ").strong()).on_hover_text("Add these bands").clicked() {
                                    finish = Some(fits[*detail - 1].clone());
                                }
                                if ui.button("Back to analysis").clicked() {
                                    back = true;
                                }
                                if ui.button("Cancel").clicked() {
                                    close = true;
                                }
                            });
                            if back {
                                mu.stage = Stage::Analyze;
                            }
                        }
                    }
                    if let Some(msg) = &st.matching.message {
                        ui.label(RichText::new(msg).size(11.0).color(theme::ACCENT));
                    }
                });
        });
    st.overlays.push(area.response.rect);

    if let Some(designs) = finish {
        let created = bands::create_many(setter, params, &mut st.main.reserved, &designs);
        st.main.select_many(&created);
        close = true;
    }
    if close {
        st.matching.set_open(shared, false);
    }
}

fn polyline(points: impl Iterator<Item = Pos2>) -> Vec<Pos2> {
    points.collect()
}

/// Draws the analyzed spectra, the difference curve and the proposed EQ in the display.
pub fn draw_overlay(painter: &egui::Painter, c: &Coords, st: &UiState, tilt: f32) {
    let mu = &st.matching;
    if !mu.open {
        return;
    }
    let x = |i: usize| c.x(grid_freq(i));
    let tilted = |i: usize, db: f32| db + tilt * (grid_freq(i) as f32 / 1000.0).log2();

    for (curve, color) in [(&mu.input, INPUT_COLOR), (&mu.reference, REFERENCE_COLOR)] {
        if let Some((db, _)) = curve {
            let pts = polyline((0..GRID_POINTS).map(|i| pos2(x(i), c.spec_y(tilted(i, db[i])))));
            painter.add(EShape::line(pts, Stroke::new(1.5, with_alpha(color, 0.8))));
        }
    }

    let target = match &mu.stage {
        Stage::Matched { target, .. } => Some(target.clone()),
        Stage::Analyze => match (&mu.input, &mu.reference) {
            (Some((i, _)), Some((r, _))) => Some(eqfit::match_target(i, r)),
            _ => None,
        },
    };
    if let Some(t) = target {
        let pts = polyline((0..GRID_POINTS).map(|i| pos2(x(i), c.y(t[i]))));
        painter.add(EShape::line(pts, Stroke::new(3.0, with_alpha(Color32::WHITE, 0.85))));
    }
    if let Stage::Matched { fits, detail, .. } = &mu.stage {
        let sum = eqfit::sum_responses(&fits[*detail - 1]);
        let pts = polyline((0..GRID_POINTS).map(|i| pos2(x(i), c.y(sum[i]))));
        painter.add(EShape::dashed_line(&pts, Stroke::new(2.0, theme::ACCENT), 6.0, 4.0));
        for d in &fits[*detail - 1] {
            let p = c.pos(d.freq, (d.gain_db as f32).clamp(-c.db_range, c.db_range));
            painter.circle_stroke(p, 6.0, Stroke::new(1.5, theme::ACCENT));
        }
    }
}
