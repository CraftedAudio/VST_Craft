//! The Match EQ panel: snapshots, the matched curve and its cutoffs, and the fine tuning.

use super::super::common::{self, lane_color};
use super::super::plot::{self, Plot};
use super::super::Ctx;
use super::{split, strip_ui};
use crate::params::ModuleKind;
use craft_dsp::eqfit::{grid_freq, GRID_POINTS};
use egui::{pos2, Align2, Color32, FontId, Rect, RichText, Shape, Stroke, Ui};
use nucleon_dsp::matcheq::{curve_at, matched_curve, snapshot_curve, Snapshot};
use nucleon_kit::theme::{self, with_alpha};
use nucleon_kit::widgets::{toggle, Knob};
use std::sync::atomic::Ordering;

const KIND: ModuleKind = ModuleKind::MatchEq;
const BLUE: Color32 = Color32::from_rgb(0x5a, 0x9c, 0xff);

/// Picks up a finished snapshot from the audio thread.
fn collect_snapshot(c: &mut Ctx) {
    let ready = c.shared.match_snapshot.try_lock().ok().and_then(|mut s| s.ready.take().map(|k| (k, s.power.clone())));
    if let Some((kind, power)) = ready {
        if let Ok(mut session) = c.params.session.write() {
            for lane in 0..2 {
                let curve = snapshot_curve(&power[lane], c.sr);
                match kind {
                    Snapshot::Reference => session.match_reference[lane] = curve,
                    Snapshot::ApplyTo => session.match_apply[lane] = curve,
                }
            }
        }
        c.ui.flash(match kind {
            Snapshot::Reference => "Reference snapshot captured",
            Snapshot::ApplyTo => "Apply To snapshot captured",
        });
    }
}

pub fn show(ui: &mut Ui, rect: Rect, c: &mut Ctx) {
    collect_snapshot(c);
    c.shared.publish_match_curves(c.params);
    let content = common::header(ui, rect, c, KIND, |_, _| {});
    let p = &c.params.match_eq;
    let lane = common::lane(c, KIND);
    let (display, controls) = split(content, 130.0);
    let (reference, apply) = c.params.session.read().map(|s| (s.match_reference[lane].clone(), s.match_apply[lane].clone())).unwrap_or_default();

    let plot = Plot::new(display, 12.0, -12.0);
    let painter = ui.painter_at(display);
    plot::grid(&painter, &plot, 3.0, true);
    // Snapshots on the spectrum scale (top 0 dB .. -96 dB), tilted like the analyzer
    let spec_y = |db: f32, f: f64| {
        let v = db + c.view.spectrum_tilt * (f / 1000.0).log2() as f32;
        display.top() + ((0.0 - v) / 96.0).clamp(0.0, 1.0) * display.height()
    };
    // The snapshots are power per FFT bin of an 8192-point transform: lift to the analyzer's scale
    let offset = 20.0 * (nucleon_dsp::matcheq::ANALYSIS_SIZE as f32 / 4.0).log10();
    plot::spectrum(&painter, &plot, &c.an.output, &c.an.output.bins, c.sr, c.view.spectrum_tilt, 0.0, -96.0, with_alpha(theme::TEXT_DIM, 0.4), true);
    for (curve, color) in [(&reference, theme::GOLD), (&apply, BLUE)] {
        if curve.len() == GRID_POINTS {
            let pts: Vec<_> = (0..GRID_POINTS).map(|i| pos2(plot.x(grid_freq(i)), spec_y(curve[i] - offset, grid_freq(i)))).collect();
            painter.add(Shape::line(pts, Stroke::new(1.5, color)));
        }
    }
    let matched = matched_curve(&reference, &apply, &p.lane(lane));
    if reference.len() == GRID_POINTS && apply.len() == GRID_POINTS {
        plot::curve(&painter, &plot, |f| curve_at(&matched, f), Color32::WHITE, 2.2);
    } else {
        painter.text(display.center(), Align2::CENTER_CENTER, "Capture a Reference and an Apply To snapshot", FontId::proportional(13.0), theme::TEXT_DIM);
    }
    let lp = &p.lanes[lane];
    super::spectral_region(ui, c, &plot, &lp.low_cut, &lp.high_cut, 20.0, 20_000.0, "mtc_region");
    painter.text(pos2(display.left() + 10.0, display.top() + 14.0), Align2::LEFT_CENTER, "Gold: reference   Blue: apply to   White: the matching curve (right scale)", FontId::proportional(10.5), theme::TEXT_DIM);

    let capturing = c.shared.match_capture.load(Ordering::Relaxed);
    let frames = c.shared.match_frames.load(Ordering::Relaxed);
    let mut strip = strip_ui(ui, controls);
    for (which, name, color) in [(1u8, "REFERENCE", theme::GOLD), (2u8, "APPLY TO", BLUE)] {
        nucleon_kit::widgets::section(&mut strip, name, |ui| {
            ui.horizontal(|ui| {
                let on = capturing == which;
                if toggle(ui, on, if on { "Stop" } else { "Capture" }, color).on_hover_text("Play the material, then stop to freeze the snapshot").clicked() {
                    c.shared.match_capture.store(if on { 0 } else { which }, Ordering::Relaxed);
                }
                if ui.button("Clear").clicked() {
                    if let Ok(mut s) = c.params.session.write() {
                        for l in 0..2 {
                            if which == 1 {
                                s.match_reference[l].clear();
                            } else {
                                s.match_apply[l].clear();
                            }
                        }
                    }
                }
            });
            if capturing == which {
                ui.label(RichText::new(format!("Listening... {:.0} s", frames as f32 * nucleon_dsp::matcheq::ANALYSIS_SIZE as f32 / 2.0 / c.sr)).size(10.5).color(color));
            }
        });
    }
    let col = lane_color(lane);
    Knob::new(&lp.amount, c.setter, "AMOUNT").size(56.0).color(col).show(&mut strip);
    Knob::new(&lp.smoothing, c.setter, "SMOOTHING").size(56.0).color(col).show(&mut strip);
    super::note(&mut strip, "Aim for the overall tonal shape, not every detail: amounts under 50 % and some smoothing usually work best.");
}
