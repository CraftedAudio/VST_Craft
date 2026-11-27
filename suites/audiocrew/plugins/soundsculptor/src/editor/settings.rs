//! Each module's settings (host parameters that aren't modulated), with their displays, and the
//! panels of the two tools (Compressor and Scope).

use super::widgets::{self as w, chip, dropdown, menu_item, toggle, Map};
use super::{kind_color, Frame, SculptEditor, BAND_COLORS};
use crate::loader::{self, DEFAULT_NOISE, DEFAULT_REVERB};
use crate::params::{self, BAND_NAMES};
use audiocrew_dsp::sculpt::fx::{drive, filter};
use audiocrew_dsp::sculpt::patch::{Kind, LfoMode, Patch, Trigger, LENGTHS};
use audiocrew_dsp::sculpt::shared::BINS;
use audiocrew_dsp::sculpt::{irgen, noisegen};
use audiocrew_kit::theme::{with_alpha, Palette};
use audiocrew_kit::widgets::{self as kit, Knob};
use craft_dsp::units;
use egui::{pos2, vec2, Align2, Color32, CornerRadius, FontId, Pos2, Rect, Shape, Stroke, Ui};
use nice_plug::context::gui::GuiContext;
use nice_plug::prelude::*;
use std::sync::atomic::Ordering;

/// Lays out cells left to right inside a row.
struct Cells {
    x: f32,
    top: f32,
    bottom: f32,
    s: f32,
}

impl Cells {
    fn next(&mut self, w: f32) -> Rect {
        let r = Rect::from_min_max(pos2(self.x, self.top), pos2(self.x + w * self.s, self.bottom));
        self.x += (w + 6.0) * self.s;
        r
    }
}

#[allow(clippy::too_many_arguments)]
fn knob<P: Param>(ed: &mut SculptEditor, ui: &mut Ui, r: Rect, setter: &ParamSetter, p: &P, label: &str, color: Color32, tip: &str) {
    let pal = ed.pal;
    let resp = Knob::new(p, setter, label, &pal).color(color).scale(ed_scale(r)).show_at(ui, r);
    ed.hint(&resp, tip);
}

#[allow(clippy::too_many_arguments)]
fn knob_bi<P: Param>(ed: &mut SculptEditor, ui: &mut Ui, r: Rect, setter: &ParamSetter, p: &P, label: &str, color: Color32, tip: &str) {
    let pal = ed.pal;
    let resp = Knob::new(p, setter, label, &pal).color(color).bipolar().scale(ed_scale(r)).show_at(ui, r);
    ed.hint(&resp, tip);
}

/// Knob text scale from the cell's height (cells are 74 design units tall).
fn ed_scale(r: Rect) -> f32 {
    (r.height() / 74.0).clamp(0.5, 3.0)
}

#[allow(clippy::too_many_arguments)]
fn enum_seg<T: Enum + PartialEq + Copy + 'static>(ed: &mut SculptEditor, ui: &mut Ui, r: Rect, id: &str, setter: &ParamSetter, p: &EnumParam<T>, color: Color32, s: f32, tip: &str) {
    let pal = ed.pal;
    let names = T::variants();
    let cur = p.value().to_index();
    if let Some(i) = kit::segmented(ui, r, id, names, &[], cur, color, &pal, s) {
        kit::set(setter, p, T::from_index(i));
    }
    ed.hint_rect(ui, r, tip);
}

#[allow(clippy::too_many_arguments)]
fn enum_menu<T: Enum + PartialEq + Copy + 'static>(ed: &mut SculptEditor, ui: &mut Ui, r: Rect, id: &str, setter: &ParamSetter, p: &EnumParam<T>, color: Color32, s: f32, tip: &str) {
    let pal = ed.pal;
    let names = T::variants();
    let cur = p.value().to_index();
    let mut chosen = None;
    let resp = dropdown(ui, r, id, names[cur], color, &pal, s, r.width().max(140.0 * s), |ui| {
        for (i, n) in names.iter().enumerate() {
            if menu_item(ui, n, i == cur, color) {
                chosen = Some(i);
                return true;
            }
        }
        false
    });
    if let Some(i) = chosen {
        kit::set(setter, p, T::from_index(i));
    }
    ed.hint(&resp, tip);
}

#[allow(clippy::too_many_arguments)]
fn bool_button(ed: &mut SculptEditor, ui: &mut Ui, r: Rect, setter: &ParamSetter, p: &BoolParam, label: &str, color: Color32, s: f32, tip: &str) {
    let pal = ed.pal;
    let on = p.value();
    let resp = kit::button_colored(ui, r, label, label, on, true, color, &pal, s);
    if resp.clicked() {
        kit::set(setter, p, !on);
    }
    ed.hint(&resp, tip);
}

fn note(ui: &Ui, r: Rect, text: &str, pal: &Palette, s: f32) {
    let galley = ui.painter().layout(text.to_string(), FontId::proportional(10.5 * s), pal.faint, r.width());
    let y = r.center().y - galley.size().y * 0.5;
    ui.painter().galley(pos2(r.left(), y), galley, pal.faint);
}

pub fn module_settings(ed: &mut SculptEditor, ui: &mut Ui, f: Frame, gui: &GuiContext, p: &mut Patch, k: Kind, rect: Rect) {
    let s = f.s;
    let pal = ed.pal;
    let color = kind_color(k);
    let title = format!("{} SETTINGS", k.name().to_uppercase());
    let inner = kit::group(ui, rect, &title, color, &pal, s);
    let setter = gui.param_setter();
    let params = ed.params.clone();
    let knob_top = inner.top() + 4.0 * s;
    let knob_bottom = knob_top + 74.0 * s;
    let row2_top = knob_bottom + 8.0 * s;
    let row2 = |x0: f32, x1: f32| Rect::from_min_max(pos2(inner.left() + x0 * s, row2_top), pos2(inner.left() + x1 * s, row2_top + 22.0 * s));
    let mut c = Cells { x: inner.left() + 10.0 * s, top: knob_top, bottom: knob_bottom, s };
    let display = Rect::from_min_max(pos2(inner.right() - 190.0 * s, inner.top() + 2.0 * s), pos2(inner.right() - 8.0 * s, inner.bottom() - 8.0 * s));
    match k {
        Kind::Time => {
            let t = &params.time_set;
            enum_menu(ed, ui, row2(10.0, 130.0), "time_range", &setter, &t.range, color, s, "Time Range: how far back the bottom of the graph reaches. Linked = one LFO cycle; bars for big jumps; a few ms for wow, vibrato and flanging");
            let smooth = t.smooth.value();
            let r = row2(140.0, 300.0);
            if let Some(i) = kit::segmented(ui, r, "time_steps", &["Smooth", "Instant"], &["Crossfades every jump (no clicks)", "Jumps instantly (may click)"], if smooth { 0 } else { 1 }, color, &pal, s) {
                kit::set(&setter, &t.smooth, i == 0);
            }
            ed.hint_rect(ui, r, "Step mode: Smooth crossfades the jumps in stutters, Instant jumps right away");
            note(ui, Rect::from_min_max(pos2(inner.left() + 12.0 * s, knob_top), pos2(inner.left() + 330.0 * s, knob_top + 70.0 * s)), "The wave sets how far back playback reads. The diagonal is the start of the cycle: parallel to it, playback stops.", &pal, s * 0.95);
            time_display(ed, ui, display, s);
        }
        Kind::Pitch => {
            let pp = &params.pitch_set;
            enum_seg(ed, ui, row2(10.0, 290.0), "pitch_mode", &setter, &pp.mode, color, s, "Algorithm: Complex (anything), Vocals (one voice, formants), Drums (percussive, formants), Vintage (gritty, no delay)");
            let mode = pp.mode.value();
            match mode {
                params::PitchMode::Complex => {
                    enum_seg(ed, ui, row2(300.0, 470.0), "pitch_grain", &setter, &pp.grain, color, s, "Grain size: Short keeps transients tight, Long avoids roughness on deep bass");
                    note(ui, Rect::from_min_max(pos2(inner.left() + 12.0 * s, knob_top), pos2(inner.left() + 330.0 * s, knob_top + 70.0 * s)), "Complex leaves the input untouched at 0 semitones.", &pal, s);
                }
                params::PitchMode::Vintage => {
                    knob(ed, ui, c.next(66.0), &setter, &pp.vintage_grain, "Grain", color, "Vintage grain size: long gives raspy glitches, short sounds like a flanger");
                }
                _ => {
                    knob(ed, ui, c.next(66.0), &setter, &pp.density, "Density", color, "Fills the gaps left when Formant sits above Pitch; lower for grit");
                    bool_button(ed, ui, row2(300.0, 420.0), &setter, &pp.formant_link, "Formant Link", color, s, "Formant follows Pitch, like changing tape speed");
                }
            }
            let lat = audiocrew_dsp::sculpt::fx::pitch::latency(&params.controls(0).pitch, ed.shared.display.sample_rate.load(Ordering::Relaxed));
            let sr = ed.shared.display.sample_rate.load(Ordering::Relaxed).max(1.0);
            note(ui, Rect::from_min_size(display.left_top(), vec2(display.width(), 20.0 * s)), &format!("Latency {:.0} ms", lat as f32 / sr * 1000.0), &pal, s);
        }
        Kind::Drive => {
            let d = &params.drive_set;
            knob(ed, ui, c.next(52.0), &setter, &d.input, "Input", color, "Input gain, -12 to +36 dB: aim for the meter full most (not all) of the time");
            knob(ed, ui, c.next(52.0), &setter, &d.output, "Output", color, "Output gain, -36 to +12 dB");
            knob(ed, ui, c.next(52.0), &setter, &d.grip, "Grip", color, "Grip: quiet parts get quieter, so noise and ambience aren't boosted");
            knob_bi(ed, ui, c.next(52.0), &setter, &d.push, "Push", color, "Push: offset for asymmetric rectifying and folding");
            knob_bi(ed, ui, c.next(52.0), &setter, &d.accent, "Accent", color, "Accent: more (or less) punch on modulated drive peaks");
            knob_bi(ed, ui, c.next(52.0), &setter, &d.tone, "Tone", color, "Tone: low-pass (left) or high-pass (right), mixed in as the drive rises");
            enum_menu(ed, ui, row2(10.0, 170.0), "drive_style", &setter, &d.style, color, s, "Distortion style: clipping, square, rectifying and folding curves");
            transfer_display(ed, ui, display, p, k, s);
        }
        Kind::Noise => {
            let n = &params.noise_set;
            source_menu(ed, ui, row2(10.0, 210.0), p, k, s);
            knob(ed, ui, c.next(62.0), &setter, &n.trim, "Trim", color, "Gain of the noise after the Noise lane, -48 to +12 dB");
            knob(ed, ui, c.next(62.0), &setter, &n.hp, "High-pass", color, "Removes the noise's lows (rumble); 120 Hz by default");
            knob(ed, ui, c.next(62.0), &setter, &n.lp, "Low-pass", color, "Removes the noise's highs");
            bool_button(ed, ui, row2(220.0, 290.0), &setter, &n.mono, "Mono", color, s, "Mono noise (the left channel in the center)");
            bool_button(ed, ui, row2(296.0, 390.0), &setter, &n.only, "Noise Only", color, s, "Mute the input: hear only the noise");
            source_note(ui, display, &pal, s, "Each band can play its own noise. Your own WAV loops go in the User Noises folder (main menu).");
        }
        Kind::Reverb => {
            let r = &params.reverb_set;
            source_menu(ed, ui, row2(10.0, 210.0), p, k, s);
            knob(ed, ui, c.next(58.0), &setter, &r.predelay, "Pre-Delay", color, "Delay before the reverb starts, up to 500 ms");
            knob(ed, ui, c.next(58.0), &setter, &r.decay, "Decay", color, "Shortens the tail (with Gated: where it stops)");
            knob(ed, ui, c.next(58.0), &setter, &r.size, "Size", color, "Resamples the response: longer and darker, or shorter and brighter");
            knob(ed, ui, c.next(58.0), &setter, &r.width, "Width", color, "Stereo width of the reverb, mono to extra wide");
            knob(ed, ui, c.next(58.0), &setter, &r.dry, "Dry", color, "Level of the dry signal (the reverb is a send: dry and wet are separate)");
            knob(ed, ui, c.next(58.0), &setter, &r.wet, "Wet", color, "Level of the reverb");
            bool_button(ed, ui, row2(220.0, 290.0), &setter, &r.gated, "Gated", color, s, "Gated: the tail plays as recorded, then stops at the Decay point");
            bool_button(ed, ui, row2(296.0, 390.0), &setter, &r.clear, "Clear Tails", color, s, "Clear the tail at hard points at 0 in the Volume wave (shown with a dot)");
        }
        Kind::Filter => {
            let fl = &params.filter_set;
            enum_seg(ed, ui, Rect::from_min_max(pos2(inner.left() + 10.0 * s, knob_top), pos2(inner.left() + 340.0 * s, knob_top + 22.0 * s)), "filter_shape", &setter, &fl.shape, color, s, "Filter type");
            enum_seg(ed, ui, Rect::from_min_max(pos2(inner.left() + 10.0 * s, knob_top + 28.0 * s), pos2(inner.left() + 140.0 * s, knob_top + 50.0 * s)), "filter_flavor", &setter, &fl.flavor, color, s, "Clean: transparent. Warm: analog-style, with saturated resonance");
            enum_seg(ed, ui, Rect::from_min_max(pos2(inner.left() + 150.0 * s, knob_top + 28.0 * s), pos2(inner.left() + 340.0 * s, knob_top + 50.0 * s)), "filter_slope", &setter, &fl.slope, color, s, "Slope: 6, 12 or 24 dB per octave");
            let mut cc = Cells { x: inner.left() + 10.0 * s, top: knob_top + 56.0 * s, bottom: inner.bottom() - 4.0 * s, s };
            knob_bi(ed, ui, cc.next(56.0), &setter, &fl.stereo, "Stereo", color, "Moves the left cutoff up and the right down (or the reverse), up to 60 semitones");
            let warm = fl.flavor.value() == params::Flavor::Warm;
            if warm {
                knob(ed, ui, cc.next(56.0), &setter, &fl.dist, "Dist", color, "Saturation in the resonance: low whistles, high is smoother and fatter");
                let r = Rect::from_min_size(pos2(cc.x, cc.top + 8.0 * s), vec2(80.0 * s, 22.0 * s));
                bool_button(ed, ui, r, &setter, &fl.safe, "Safe Res", color, s, "Keeps the resonance below self-oscillation. Off: the top of the graph (orange) oscillates. Careful, loud!");
                let r = Rect::from_min_size(pos2(cc.x, cc.top + 36.0 * s), vec2(80.0 * s, 22.0 * s));
                bool_button(ed, ui, r, &setter, &fl.hard, "Hard Dist", color, s, "Hard clipping in the resonance, more aggressive");
            }
            filter_display(ed, ui, display, p, k, s);
        }
        Kind::Flow => {
            let fw = &params.flow_set;
            enum_seg(ed, ui, row2(10.0, 230.0), "flow_type", &setter, &fw.kind, color, s, "Off, Flanger (a short delay) or Phaser (allpass stages)");
            enum_seg(ed, ui, row2(240.0, 320.0), "flow_pol", &setter, &fw.polarity, color, s, "+ : rich peaks. - : hollow notches");
            if fw.kind.value() == params::FlowType::Phaser {
                enum_seg(ed, ui, row2(330.0, 500.0), "flow_stages", &setter, &fw.stages, color, s, "Allpass stages: every two make one notch or peak");
            }
            knob_bi(ed, ui, c.next(62.0), &setter, &fw.stereo, "Stereo", color, "Moves the left center up and the right down, up to 60 semitones");
        }
        Kind::Crush => {
            let cr = &params.crush_set;
            knob_bi(ed, ui, c.next(62.0), &setter, &cr.push, "Push", color, "Offset before the bits are reduced: keeps quiet sustains alive");
            knob(ed, ui, c.next(62.0), &setter, &cr.dither, "Dither", color, "Noise that smooths the steps, at the cost of hiss");
            knob(ed, ui, c.next(62.0), &setter, &cr.jitter, "Jitter", color, "Random wobble of the sample rate, like old samplers");
            knob(ed, ui, c.next(62.0), &setter, &cr.treble, "Treble", color, "Softens the highs as the resolution drops (100 % = no softening)");
            bool_button(ed, ui, row2(10.0, 120.0), &setter, &cr.prefilter, "Pre-Filter", color, s, "Low-pass before resampling, to reduce aliasing");
        }
        Kind::Volume => {
            knob(ed, ui, c.next(62.0), &setter, &params.volume_set.trim, "Trim", color, "Gain after the Volume lane, +-24 dB: room above the top for boosting transients");
            let mut sc = p.module(k).show_sc;
            let r = toggle(ui, row2(10.0, 150.0), "vol_sc", "Show Side Chain", &mut sc, color, &pal, s);
            if sc != p.module(k).show_sc {
                p.module_mut(k).show_sc = sc;
            }
            ed.hint(&r, "Draws the side chain input under the wave, to place ducks exactly");
            note(ui, Rect::from_min_max(pos2(inner.left() + 90.0 * s, knob_top), pos2(inner.left() + 520.0 * s, knob_top + 70.0 * s)), "The graph is linear in level: top 0 dB, middle -6 dB, bottom silence.", &pal, s);
        }
        Kind::Pan => {
            let pn = &params.pan_set;
            enum_menu(ed, ui, row2(10.0, 160.0), "pan_law", &setter, &pn.law, color, s, "Pan law: Balance lowers one side and raises the other; Combined pans both channels together");
            knob(ed, ui, c.next(62.0), &setter, &pn.haas, "Pan/Haas", color, "Blend of level panning and Haas (delay) panning");
            knob(ed, ui, c.next(62.0), &setter, &pn.range, "Haas Range", color, "The longest Haas delay; about 2 ms is natural. Check mono!");
            vectorscope(ed, ui, display, s);
        }
        Kind::Width => {
            knob(ed, ui, c.next(62.0), &setter, &params.width_set.gain, "Gain", color, "Gain, to balance the loudness change of widening or narrowing");
            note(ui, Rect::from_min_max(pos2(inner.left() + 90.0 * s, knob_top), pos2(inner.left() + 400.0 * s, knob_top + 70.0 * s)), "Only the side signal changes: mono stays as it was.", &pal, s);
            vectorscope(ed, ui, display, s);
        }
        Kind::Echo => {
            let e = &params.echo_set;
            bool_button(ed, ui, row2(10.0, 70.0), &setter, &e.sync, "Sync", color, s, "Delay time in note values (synced to the tempo) or in milliseconds");
            if e.sync.value() {
                enum_menu(ed, ui, row2(76.0, 156.0), "echo_note", &setter, &e.note, color, s, "Delay time as a note value");
            } else {
                knob(ed, ui, c.next(58.0), &setter, &e.time, "Time", color, "Delay time");
            }
            bool_button(ed, ui, row2(162.0, 250.0), &setter, &e.ping_pong, "Ping-Pong", color, s, "Echoes bounce between left and right");
            knob(ed, ui, c.next(58.0), &setter, &e.low_cut, "Low Cut", color, "Removes lows from the repeats");
            knob(ed, ui, c.next(58.0), &setter, &e.high_cut, "High Cut", color, "Removes highs from the repeats: each repeat gets darker");
            knob(ed, ui, c.next(58.0), &setter, &e.dry, "Dry", color, "Level of the dry signal");
            knob(ed, ui, c.next(58.0), &setter, &e.wet, "Wet", color, "Level of the echoes");
        }
        Kind::Comp | Kind::Scope => {}
    }
}

/// The envelope panel's place for Time and Volume (they have no envelope follower).
pub fn no_env_panel(ed: &mut SculptEditor, ui: &mut Ui, f: Frame, _p: &mut Patch, k: Kind, inner: Rect) {
    let s = f.s;
    let pal = ed.pal;
    let text = match k {
        Kind::Time => "Time is moved by its wave only.\n\nThe white line shows where the input is, the red one what plays.",
        _ => "Volume follows its wave only.\n\nA volume that follows the input's level is a compressor: add the Compressor tool.",
    };
    let tr = Rect::from_min_max(pos2(inner.left() + 12.0 * s, inner.top() + 8.0 * s), pos2(inner.right() - 12.0 * s, inner.top() + 100.0 * s));
    let galley = ui.painter().layout(text.to_string(), FontId::proportional(11.0 * s), pal.muted, tr.width());
    ui.painter().galley(tr.left_top(), galley, pal.muted);
    if k == Kind::Time {
        let r = Rect::from_min_max(pos2(inner.left() + 12.0 * s, inner.top() + 110.0 * s), pos2(inner.right() - 12.0 * s, inner.bottom() - 12.0 * s));
        time_display(ed, ui, r, s);
    }
}

fn source_note(ui: &Ui, r: Rect, pal: &Palette, s: f32, text: &str) {
    let galley = ui.painter().layout(text.to_string(), FontId::proportional(10.0 * s), pal.faint, r.width());
    ui.painter().galley(r.left_top() + vec2(0.0, 6.0 * s), galley, pal.faint);
}

/// A menu column: its title and its (name, source) entries.
type Category = (String, Vec<(String, String)>);

/// The noise or impulse response of the selected band.
fn source_menu(ed: &mut SculptEditor, ui: &mut Ui, r: Rect, p: &mut Patch, k: Kind, s: f32) {
    let pal = ed.pal;
    let color = kind_color(k);
    let b = p.module(k).band as usize;
    let current = p.module(k).bands[b].source.clone();
    let (default, cats, dir): (&str, Vec<Category>, _) = if k == Kind::Noise {
        let cats = noisegen::CATEGORIES.iter().enumerate().map(|(ci, c)| (c.to_string(), noisegen::NOISES.iter().filter(|(cc, _)| *cc == ci).map(|(_, n)| (n.to_string(), n.to_string())).collect())).collect();
        (DEFAULT_NOISE, cats, loader::noise_dir())
    } else {
        let cats = irgen::CATEGORIES.iter().enumerate().map(|(ci, c)| (c.to_string(), irgen::list().filter(|(cc, _)| *cc == ci).map(|(_, n)| (n.to_string(), n.to_string())).collect())).collect();
        (DEFAULT_REVERB, cats, loader::reverb_dir())
    };
    let missing = loader::missing(&current, dir.clone());
    let name = loader::source_name(&current, default);
    let label = if missing { format!("{name} (missing)") } else { name.clone() };
    let mut chosen = None;
    let resp = dropdown(ui, r, &format!("source_{}", k.key()), &label, if missing { pal.warn } else { color }, &pal, s, 520.0 * s, |ui| {
        let mut picked = false;
        let user = loader::list_user(dir.clone(), &["wav"]);
        ui.horizontal_top(|ui| {
            for (cat, items) in &cats {
                ui.vertical(|ui| {
                    ui.label(egui::RichText::new(cat).strong().color(color));
                    for (n, id) in items {
                        if menu_item(ui, n, *n == name, color) {
                            chosen = Some(id.clone());
                            picked = true;
                        }
                    }
                });
            }
            ui.vertical(|ui| {
                ui.label(egui::RichText::new("User").strong().color(color));
                if user.is_empty() {
                    ui.label(egui::RichText::new("(empty)").weak());
                }
                for (folder, items) in &user {
                    if !folder.is_empty() {
                        ui.label(egui::RichText::new(folder).italics());
                    }
                    for (n, id) in items {
                        if menu_item(ui, n, *id == current, color) {
                            chosen = Some(id.clone());
                            picked = true;
                        }
                    }
                }
                if ui.small_button("Open folder").clicked() {
                    loader::open_folder(dir.clone());
                }
            });
        });
        picked
    });
    let tip = if k == Kind::Noise { "The noise of this band: built-in noises or your own WAV loops (User)" } else { "The impulse response of this band: built in, or your own WAV files (User)" };
    ed.hint(&resp, tip);
    if let Some(id) = chosen {
        let m = p.module_mut(k);
        if m.link {
            for band in &mut m.bands {
                band.source = id.clone();
            }
        } else {
            m.bands[b].source = id;
        }
    }
    // Step through with arrows
    let prev = Rect::from_min_size(pos2(r.right() + 4.0 * s, r.top()), vec2(20.0 * s, r.height()));
    let next = prev.translate(vec2(22.0 * s, 0.0));
    let flat: Vec<String> = cats.iter().flat_map(|(_, v)| v.iter().map(|(_, id)| id.clone())).collect();
    let pos = flat.iter().position(|id| *id == name).unwrap_or(0);
    let rp = w::icon_button(ui, prev, ("src_prev", k.key()), w::Icon::Left, false, color, &pal, s);
    let rn = w::icon_button(ui, next, ("src_next", k.key()), w::Icon::Right, false, color, &pal, s);
    let step = if rp.clicked() { Some(pos + flat.len() - 1) } else if rn.clicked() { Some(pos + 1) } else { None };
    if let Some(i) = step {
        let id = flat[i % flat.len()].clone();
        let m = p.module_mut(k);
        if m.link {
            for band in &mut m.bands {
                band.source = id.clone();
            }
        } else {
            m.bands[b].source = id;
        }
    }
}

// ----- Displays -----

fn frame_display(ui: &Ui, r: Rect, pal: &Palette, s: f32) {
    ui.painter().rect_filled(r, CornerRadius::same((5.0 * s) as u8), pal.display);
}

fn transfer_display(ed: &mut SculptEditor, ui: &mut Ui, r: Rect, p: &Patch, k: Kind, s: f32) {
    let pal = ed.pal;
    let color = kind_color(k);
    frame_display(ui, r, &pal, s);
    let sq = Rect::from_center_size(r.center(), vec2(r.height().min(r.width()) - 12.0 * s, r.height() - 12.0 * s));
    let painter = ui.painter();
    painter.line_segment([sq.left_center(), sq.right_center()], Stroke::new(1.0, pal.grid));
    painter.line_segment([sq.center_top(), sq.center_bottom()], Stroke::new(1.0, pal.grid));
    let set = ed.params.controls(0).drive;
    let m = p.module(k);
    let b = m.band as usize;
    let live = ed.shared.display.value[b][0].load(Ordering::Relaxed);
    let mval = if live.is_finite() { live } else { m.bands[b].lanes[0].wave.average(ed.params.module(k).bands[b].v1.value()) };
    let pts: Vec<Pos2> = (0..=80).map(|i| {
        let x = -1.0 + 2.0 * i as f32 / 80.0;
        let y = drive::transfer(&set, mval, x).clamp(-1.2, 1.2);
        pos2(sq.center().x + x * sq.width() * 0.5, sq.center().y - y * sq.height() * 0.42)
    }).collect();
    painter.add(Shape::line(pts, Stroke::new(2.0 * s, color)));
    // Input meter
    let lvl = (ed.st.drive_peak).min(1.0);
    let meter = Rect::from_min_max(pos2(sq.left(), sq.bottom() - 4.0 * s), pos2(sq.left() + sq.width() * lvl, sq.bottom()));
    painter.rect_filled(meter, CornerRadius::ZERO, pal.warn);
    ed.hint_rect(ui, r, "Transfer curve: input level across, output up. The red meter is the input level");
}

fn filter_display(ed: &mut SculptEditor, ui: &mut Ui, r: Rect, p: &Patch, k: Kind, s: f32) {
    let pal = ed.pal;
    let color = kind_color(k);
    frame_display(ui, r, &pal, s);
    let set = ed.params.controls(0).filter;
    let m = p.module(k);
    let b = m.band as usize;
    let d = &ed.shared.display;
    let mc = d.value[b][0].load(Ordering::Relaxed);
    let mr = d.value[b][1].load(Ordering::Relaxed);
    let (mc, mr) = if mc.is_finite() && mr.is_finite() && d.phase[b].load(Ordering::Relaxed).is_finite() { (mc, mr) } else { (m.bands[b].lanes[0].wave.average(0.0), m.bands[b].lanes[1].wave.average(0.0)) };
    let sr = d.sample_rate.load(Ordering::Relaxed);
    let painter = ui.painter();
    let inner = r.shrink(6.0 * s);
    let y_of = |db: f32| inner.center().y - (db / 24.0).clamp(-1.0, 1.0) * inner.height() * 0.5;
    painter.line_segment([pos2(inner.left(), y_of(0.0)), pos2(inner.right(), y_of(0.0))], Stroke::new(1.0, pal.grid));
    let pts: Vec<Pos2> = (0..=90).map(|i| {
        let x = inner.left() + inner.width() * i as f32 / 90.0;
        let hz = 20.0 * 1000f32.powf(i as f32 / 90.0);
        pos2(x, y_of(filter::response_db(&set, mc, mr, hz, sr)))
    }).collect();
    painter.add(Shape::line(pts, Stroke::new(2.0 * s, color)));
    ed.hint_rect(ui, r, "The filter's response as it moves");
}

fn time_display(ed: &mut SculptEditor, ui: &mut Ui, r: Rect, s: f32) {
    let pal = ed.pal;
    frame_display(ui, r, &pal, s);
    let d = &ed.shared.display;
    let off = d.time_offset.load(Ordering::Relaxed);
    let range = d.time_range.load(Ordering::Relaxed).max(1.0);
    let sr = d.sample_rate.load(Ordering::Relaxed).max(1.0);
    let inner = r.shrink(8.0 * s);
    let painter = ui.painter();
    // The input over the range (peaks of 64-sample chunks, most recent at the right)
    let n = ed.st.peaks.len();
    let chunks = (range / super::PEAK_CHUNK as f32).ceil().max(1.0) as usize;
    let cols = (inner.width() as usize).max(1);
    for c in 0..cols {
        let a = c * chunks / cols;
        let z = ((c + 1) * chunks / cols).max(a + 1);
        let mut pk = 0.0f32;
        for i in a..z {
            // Chunk i counts from the oldest shown
            let back = chunks - i;
            if back <= n {
                pk = pk.max(ed.st.peaks[n - back]);
            }
        }
        if pk > 0.0 {
            let x = inner.left() + c as f32 * inner.width() / cols as f32;
            let h = pk.min(1.0) * inner.height() * 0.45;
            painter.line_segment([pos2(x, inner.center().y - h), pos2(x, inner.center().y + h)], Stroke::new(1.0, with_alpha(pal.muted, 0.4)));
        }
    }
    let now_x = inner.right();
    let read_x = inner.right() - (off / range).clamp(0.0, 1.0) * inner.width();
    painter.line_segment([pos2(now_x, inner.top()), pos2(now_x, inner.bottom())], Stroke::new(1.5 * s, pal.text));
    painter.line_segment([pos2(read_x, inner.top()), pos2(read_x, inner.bottom())], Stroke::new(2.0 * s, pal.warn));
    painter.text(pos2(inner.left(), inner.top() + 6.0 * s), Align2::LEFT_CENTER, format!("{:.0} ms back", off / sr * 1000.0), FontId::proportional(10.0 * s), pal.muted);
    ed.hint_rect(ui, r, "White: the input now. Red: the point that plays");
}

fn vectorscope(ed: &mut SculptEditor, ui: &mut Ui, r: Rect, s: f32) {
    let pal = ed.pal;
    frame_display(ui, r, &pal, s);
    let sq = Rect::from_center_size(r.center(), vec2(r.height().min(r.width()) - 8.0 * s, r.height() - 8.0 * s));
    let painter = ui.painter();
    let c = sq.center();
    let rad = sq.height() * 0.5;
    // The in-phase wedge
    painter.line_segment([c, c + vec2(-rad * std::f32::consts::FRAC_1_SQRT_2, -rad * std::f32::consts::FRAC_1_SQRT_2)], Stroke::new(1.0, pal.grid));
    painter.line_segment([c, c + vec2(rad * std::f32::consts::FRAC_1_SQRT_2, -rad * std::f32::consts::FRAC_1_SQRT_2)], Stroke::new(1.0, pal.grid));
    painter.line_segment([pos2(c.x, sq.top()), pos2(c.x, sq.bottom())], Stroke::new(1.0, pal.grid));
    let n = ed.st.frames.len();
    for fr in ed.st.frames.iter().skip(n.saturating_sub(1500)) {
        let (l, rr) = (fr[2], fr[3]);
        let mid = (l + rr) * 0.5;
        let side = (l - rr) * 0.5;
        let p = c + vec2(-side * rad * 1.2, -mid.abs().max(0.0) * 0.0 - mid * rad * 1.2);
        if sq.contains(p) {
            painter.circle_filled(p, 0.9 * s, with_alpha(audiocrew_kit::theme::brand::TEAL, 0.5));
        }
    }
    ed.hint_rect(ui, r, "Vectorscope of the output: a vertical line is mono; dots outside the wedge are out of phase");
}

// ----- Tools -----

pub fn tool_panel(ed: &mut SculptEditor, ui: &mut Ui, f: Frame, gui: &GuiContext, p: &mut Patch, k: Kind) {
    match k {
        Kind::Comp => comp_panel(ed, ui, f, gui, p),
        _ => scope_panel(ed, ui, f, p),
    }
}

fn comp_panel(ed: &mut SculptEditor, ui: &mut Ui, f: Frame, gui: &GuiContext, p: &mut Patch) {
    let s = f.s;
    let pal = ed.pal;
    let k = Kind::Comp;
    let color = kind_color(k);
    super::panels::bands_section(ed, ui, f, p, k, f.r(12.0, 114.0, 352.0, 292.0));
    super::panels::mix_section(ed, ui, f, gui, p, k, f.r(938.0, 114.0, 1168.0, 292.0));
    // Detector of the selected band
    let inner = kit::group(ui, f.r(360.0, 114.0, 930.0, 292.0), "DETECTOR", color, &pal, s);
    let m = p.module(k).clone();
    let b = m.band as usize;
    let mut d = m.detectors[b];
    let before = d;
    let row = |y: f32, x0: f32, x1: f32| Rect::from_min_max(pos2(inner.left() + x0 * s, inner.top() + y * s), pos2(inner.left() + x1 * s, inner.top() + (y + 22.0) * s));
    ui.painter().text(row(4.0, 10.0, 300.0).left_center(), Align2::LEFT_CENTER, format!("{} band", BAND_NAMES[b]), FontId::proportional(11.0 * s), BAND_COLORS[b]);
    for (i, (name, free)) in [("Band", false), ("Free", true)].iter().enumerate() {
        let r = chip(ui, row(32.0, 10.0 + i as f32 * 70.0, 74.0 + i as f32 * 70.0), ("cdet", i), name, d.free == *free, color, &pal, s);
        if r.clicked() {
            d.free = *free;
        }
        ed.hint(&r, "Band: the detector hears this band. Free: set the range it hears (e.g. de-essing)");
    }
    let r = toggle(ui, row(32.0, 160.0, 250.0), "cdet_sc", "Side Chain", &mut d.sidechain, color, &pal, s);
    ed.hint(&r, "Listen to the side chain input (another track) instead");
    let mut solo = m.solo_sc;
    let r = toggle(ui, row(32.0, 256.0, 340.0), "cdet_solo", "Solo", &mut solo, color, &pal, s);
    if solo != m.solo_sc {
        p.module_mut(k).solo_sc = solo;
    }
    ed.hint(&r, "Hear what the detector hears");
    if d.free {
        let lo_t = units::format_freq(d.lo_hz as f64);
        let r = w::slider(ui, row(64.0, 10.0, 270.0), "cdet_lo", "Low", &mut d.lo_hz, Map::Log(20.0, 20000.0), 20.0, &lo_t, color, &pal, s, false);
        ed.hint(&r, "Lowest frequency the detector hears");
        let hi_t = units::format_freq(d.hi_hz as f64);
        let r = w::slider(ui, row(64.0, 290.0, 550.0), "cdet_hi", "High", &mut d.hi_hz, Map::Log(20.0, 20000.0), 20000.0, &hi_t, color, &pal, s, false);
        ed.hint(&r, "Highest frequency the detector hears");
    }
    if d != before {
        p.module_mut(k).detectors[b] = d;
    }
    // One compressor per band
    let setter = gui.param_setter();
    let present: Vec<usize> = (0..3).filter(|&b| m.has_band(b)).collect();
    let area = f.r(12.0, 300.0, 1168.0, 712.0);
    let cw = area.width() / 3.0;
    if present.len() < 3 {
        let tr = Rect::from_min_max(pos2(area.left() + present.len() as f32 * cw, area.top()), area.max);
        magnitude_trace(ed, ui, tr, k, s);
    }
    for (i, &b) in present.iter().enumerate() {
        let col = Rect::from_min_size(pos2(area.left() + i as f32 * cw, area.top()), vec2(cw - 8.0 * s, area.height()));
        let inner = kit::group(ui, col, &format!("{} COMPRESSOR", BAND_NAMES[b].to_uppercase()), BAND_COLORS[b], &pal, s);
        let cp = &ed.params.comp_set.bands[b];
        let kw = ((inner.width() - 60.0 * s) / 3.0).min(90.0 * s);
        let kh = 78.0 * s;
        let pos = |r: usize, c: usize| Rect::from_min_size(pos2(inner.left() + 10.0 * s + c as f32 * kw, inner.top() + 8.0 * s + r as f32 * (kh + 6.0 * s)), vec2(kw - 6.0 * s, kh));
        let params = ed.params.clone();
        let cp2 = &params.comp_set.bands[b];
        let _ = cp;
        knob(ed, ui, pos(0, 0), &setter, &cp2.threshold, "Threshold", BAND_COLORS[b], "Level above which the compressor works");
        knob(ed, ui, pos(0, 1), &setter, &cp2.ratio, "Ratio", BAND_COLORS[b], "How much it reduces: 2:1 is gentle, 100:1 limits");
        knob(ed, ui, pos(0, 2), &setter, &cp2.makeup, "Makeup", BAND_COLORS[b], "Gain after compression (added to Auto)");
        knob(ed, ui, pos(1, 0), &setter, &cp2.attack, "Attack", BAND_COLORS[b], "How fast it clamps down: longer lets the transient through");
        knob(ed, ui, pos(1, 1), &setter, &cp2.hold, "Hold", BAND_COLORS[b], "Keeps the reduction this long before releasing (0 = off)");
        knob(ed, ui, pos(1, 2), &setter, &cp2.release, "Release", BAND_COLORS[b], "How fast it lets go");
        let br = Rect::from_min_size(pos2(inner.left() + 10.0 * s, inner.top() + 8.0 * s + 2.0 * (kh + 6.0 * s)), vec2(kw * 1.4, 24.0 * s));
        bool_button(ed, ui, br, &setter, &cp2.adaptive, "Adaptive Rel", BAND_COLORS[b], s, "Adaptive release: transients release faster, less pumping");
        let br2 = br.translate(vec2(kw * 1.5, 0.0));
        bool_button(ed, ui, br2, &setter, &cp2.auto_makeup, "Auto Makeup", BAND_COLORS[b], s, "Sets the output gain so it sounds about as loud as before");
        // Gain reduction meter
        let mr = Rect::from_min_max(pos2(inner.right() - 30.0 * s, inner.top() + 8.0 * s), pos2(inner.right() - 12.0 * s, inner.bottom() - 12.0 * s));
        let painter = ui.painter();
        painter.rect_filled(mr, CornerRadius::same(3), pal.display);
        let gr = ed.st.gr[b].min(24.0);
        let h = mr.height() * gr / 24.0;
        painter.rect_filled(Rect::from_min_max(mr.left_top(), pos2(mr.right(), mr.top() + h)), CornerRadius::same(3), BAND_COLORS[b]);
        for db in [6.0, 12.0, 18.0f32] {
            let y = mr.top() + mr.height() * db / 24.0;
            painter.line_segment([pos2(mr.left(), y), pos2(mr.left() + 4.0 * s, y)], Stroke::new(1.0, pal.faint));
        }
        painter.text(pos2(mr.center().x, mr.bottom() + 6.0 * s), Align2::CENTER_CENTER, format!("-{gr:.1}"), FontId::proportional(9.5 * s), pal.muted);
        ed.hint_rect(ui, mr, "Gain reduction (dB)");
    }
}

/// The selected band's input (gray) and output (colored) level across the LFO cycle.
fn magnitude_trace(ed: &mut SculptEditor, ui: &mut Ui, r: Rect, k: Kind, s: f32) {
    let pal = ed.pal;
    let color = kind_color(k);
    frame_display(ui, r, &pal, s);
    let inner = r.shrink(10.0 * s);
    let painter = ui.painter().with_clip_rect(r);
    let db_y = |v: f32| {
        let db = 20.0 * v.max(1e-6).log10();
        inner.bottom() - ((db + 48.0) / 48.0).clamp(0.0, 1.0) * inner.height()
    };
    for db in [-36.0, -24.0, -12.0, 0.0f32] {
        let y = inner.bottom() - (db + 48.0) / 48.0 * inner.height();
        painter.line_segment([pos2(inner.left(), y), pos2(inner.right(), y)], Stroke::new(1.0, pal.grid));
        painter.text(pos2(inner.left() + 2.0 * s, y - 6.0 * s), Align2::LEFT_CENTER, format!("{db:.0} dB"), FontId::proportional(9.0 * s), pal.faint);
    }
    let trace = ed.shared.display.trace.lock().ok().map(|t| (**t).clone());
    if let Some(t) = trace.filter(|t| t.kind as usize == k.index()) {
        let bw = inner.width() / BINS as f32;
        for (lo, hi, col) in [(&t.in_lo, &t.in_hi, with_alpha(pal.muted, 0.35)), (&t.out_lo, &t.out_hi, with_alpha(color, 0.55))] {
            for i in 0..BINS {
                let a = lo[0][i].abs().max(hi[0][i].abs()).max(lo[1][i].abs()).max(hi[1][i].abs());
                if lo[0][i] > hi[0][i] {
                    continue;
                }
                let x = inner.left() + i as f32 * bw;
                painter.rect_filled(Rect::from_min_max(pos2(x, db_y(a)), pos2(x + bw.max(1.0), inner.bottom())), CornerRadius::ZERO, col);
            }
        }
    }
    let phase = ed.shared.display.phase[1].load(Ordering::Relaxed);
    if phase.is_finite() {
        let x = inner.left() + phase.clamp(0.0, 1.0) * inner.width();
        painter.line_segment([pos2(x, inner.top()), pos2(x, inner.bottom())], Stroke::new(1.0, with_alpha(pal.text, 0.4)));
    }
    ed.hint_rect(ui, r, "Level before (gray) and after (colored) compression, over one bar");
}

fn scope_panel(ed: &mut SculptEditor, ui: &mut Ui, f: Frame, p: &mut Patch) {
    let s = f.s;
    let pal = ed.pal;
    let k = Kind::Scope;
    let color = kind_color(k);
    let area = f.r(12.0, 114.0, 1168.0, 676.0);
    frame_display(ui, area, &pal, s);
    let set = p.module(k).scope;
    let frozen_id = egui::Id::unique("scope_frozen");
    let live = ed.shared.display.trace.lock().ok().map(|t| (**t).clone());
    let trace = if set.freeze {
        let stored: Option<Box<audiocrew_dsp::sculpt::shared::Trace>> = ui.ctx().data(|d| d.get_temp(frozen_id));
        match stored {
            Some(t) => Some(*t),
            None => {
                if let Some(t) = &live {
                    ui.ctx().data_mut(|d| d.insert_temp(frozen_id, Box::new(t.clone())));
                }
                live.clone()
            }
        }
    } else {
        ui.ctx().data_mut(|d| d.remove::<Box<audiocrew_dsp::sculpt::shared::Trace>>(frozen_id));
        live
    };
    let painter = ui.painter().with_clip_rect(area);
    let inner = area.shrink(8.0 * s);
    for i in 0..=8 {
        let x = inner.left() + inner.width() * i as f32 / 8.0;
        painter.line_segment([pos2(x, inner.top()), pos2(x, inner.bottom())], Stroke::new(1.0, pal.grid));
    }
    if let Some(t) = trace.filter(|t| t.kind as usize == k.index()) {
        let zoom = set.zoom.max(0.1);
        let bw = inner.width() / BINS as f32;
        let draw = |ch: usize, mid: f32, h: f32, col: Color32| {
            for i in 0..BINS {
                let (lo, hi) = (t.in_lo[ch][i], t.in_hi[ch][i]);
                if lo > hi {
                    continue;
                }
                let x = inner.left() + i as f32 * bw;
                let y0 = mid - (hi * zoom).clamp(-1.0, 1.0) * h;
                let y1 = mid - (lo * zoom).clamp(-1.0, 1.0) * h;
                painter.rect_filled(Rect::from_min_max(pos2(x, y0), pos2(x + bw.max(1.0), y1.max(y0 + 1.0))), CornerRadius::ZERO, col);
                if hi > 1.0 {
                    painter.rect_filled(Rect::from_min_max(pos2(x, mid - h - 2.0), pos2(x + bw.max(1.0), mid - h)), CornerRadius::ZERO, pal.warn);
                }
                if lo < -1.0 {
                    painter.rect_filled(Rect::from_min_max(pos2(x, mid + h), pos2(x + bw.max(1.0), mid + h + 2.0)), CornerRadius::ZERO, pal.warn);
                }
            }
        };
        let h = inner.height();
        match set.view {
            0 => draw(0, inner.center().y, h * 0.48, with_alpha(color, 0.8)),
            1 => draw(1, inner.center().y, h * 0.48, with_alpha(color, 0.8)),
            3 => {
                draw(0, inner.top() + h * 0.25, h * 0.24, with_alpha(color, 0.8));
                draw(1, inner.top() + h * 0.75, h * 0.24, with_alpha(audiocrew_kit::theme::accents::TEAL, 0.8));
            }
            _ => {
                draw(0, inner.center().y, h * 0.48, with_alpha(color, 0.6));
                draw(1, inner.center().y, h * 0.48, with_alpha(audiocrew_kit::theme::accents::TEAL, 0.5));
            }
        }
        if set.show_sc {
            for i in 0..BINS {
                let a = (t.sc[i] * zoom).min(1.0);
                if a > 0.0 {
                    let x = inner.left() + i as f32 * bw;
                    painter.rect_filled(Rect::from_min_max(pos2(x, inner.center().y - a * h * 0.48), pos2(x + bw.max(1.0), inner.center().y + a * h * 0.48)), CornerRadius::ZERO, with_alpha(pal.warn, 0.25));
                }
            }
        }
    }
    let phase = ed.shared.display.phase[1].load(Ordering::Relaxed);
    if phase.is_finite() && !set.freeze {
        let x = inner.left() + phase.clamp(0.0, 1.0) * inner.width();
        painter.line_segment([pos2(x, inner.top()), pos2(x, inner.bottom())], Stroke::new(1.0, with_alpha(pal.text, 0.4)));
    }
    ed.hint_rect(ui, area, "Oscilloscope: the signal at this point of the chain, over the length set below. Red marks above 0 dB");

    // Settings row
    let y0 = 684.0;
    let y1 = 708.0;
    let m = p.module(k).clone();
    let t = m.bands[1].timing;
    let mut cx = 12.0;
    let mut chosen = None;
    let resp = dropdown(ui, f.r(cx, y0, cx + 100.0, y1), "scope_len", &if t.mode == LfoMode::Hertz { format!("{:.1} Hz", t.hz) } else { t.length_name() }, color, &pal, s, 140.0 * s, |ui| {
        for (i, l) in LENGTHS.iter().enumerate() {
            if menu_item(ui, l.1, t.length as usize == i, color) {
                chosen = Some(i as u8);
                return true;
            }
        }
        false
    });
    ed.hint(&resp, "The time across the display");
    if let Some(len) = chosen {
        for band in &mut p.module_mut(k).bands {
            band.timing.length = len;
            band.timing.mode = LfoMode::Beats;
        }
    }
    cx += 108.0;
    let trig = ["Sync", "MIDI", "Audio"];
    if let Some(i) = kit::segmented(ui, f.r(cx, y0, cx + 160.0, y1), "scope_trig", &trig, &["Follows the host", "Starts on MIDI notes", "Starts on transients"], t.trigger as usize, color, &pal, s) {
        for band in &mut p.module_mut(k).bands {
            band.timing.trigger = [Trigger::Sync, Trigger::Midi, Trigger::Audio][i];
        }
    }
    cx += 168.0;
    let mut sset = set;
    if let Some(i) = kit::segmented(ui, f.r(cx, y0, cx + 200.0, y1), "scope_view", &["Left", "Right", "Both", "Split"], &[], set.view as usize, color, &pal, s) {
        sset.view = i as u8;
    }
    cx += 208.0;
    let zt = format!("x{:.1}", sset.zoom);
    let r = w::slider(ui, f.r(cx, y0 - 2.0, cx + 140.0, y1), "scope_zoom", "Zoom", &mut sset.zoom, Map::Log(0.25, 16.0), 1.0, &zt, color, &pal, s, false);
    ed.hint(&r, "Vertical zoom");
    cx += 148.0;
    let r = toggle(ui, f.r(cx, y0, cx + 80.0, y1), "scope_sc", "Show SC", &mut sset.show_sc, color, &pal, s);
    ed.hint(&r, "Draw the side chain input too");
    cx += 86.0;
    let r = toggle(ui, f.r(cx, y0, cx + 70.0, y1), "scope_freeze", "Freeze", &mut sset.freeze, color, &pal, s);
    ed.hint(&r, "Hold the display");
    if sset != set {
        p.module_mut(k).scope = sset;
    }
}
