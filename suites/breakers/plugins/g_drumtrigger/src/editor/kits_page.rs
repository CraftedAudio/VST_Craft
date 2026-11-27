//! The Get Kits page: free kits listed with their license and size, installed into the sample
//! library with one click (downloaded from the publisher and converted in the background).

use super::widgets::*;
use super::GDrumTriggerEditor;
use crate::kits::{self, size_text, Stage, CATALOG};
use crate::session::{read, write};
use egui::{RichText, Stroke};
use std::sync::atomic::Ordering;

impl GDrumTriggerEditor {
    pub(super) fn kits_page(&mut self, ui: &mut egui::Ui) -> bool {
        let mut close = false;
        let m = kits::manager();
        // A finished install shows up in the browser
        let done = m.finished.load(Ordering::Acquire);
        if done != self.kits_finished {
            self.kits_finished = done;
            self.browser.refresh();
        }
        let settings = read(&self.reg.settings).clone();
        let library = settings.kits_dir();

        ui.horizontal(|ui| {
            ui.label(RichText::new("GET FREE DRUM KITS").color(TEAL).strong());
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.button("Close").clicked() {
                    close = true;
                }
            });
        });
        ui.separator();
        ui.label(RichText::new("Install downloads a kit from its publisher and converts it into your kits folder, ready in the browser: one folder per drum, with Close and Mix versions when the kit was recorded with several mics. Nothing is bundled with G-DrumTrigger. Installs carry on in the background when this page or the window is closed.").small());
        ui.horizontal(|ui| {
            match &library {
                Some(dir) => {
                    let free = kits::free_space(dir).map(|f| format!("  ({} free)", size_text(f))).unwrap_or_default();
                    ui.label(RichText::new(format!("Kits folder: {}{free}", dir.display())).color(LABEL).small());
                    if ui.small_button("Change...").on_hover_text("Install kits somewhere else from now on (kits already installed stay where they are)").clicked() {
                        self.choose_kits_folder();
                    }
                }
                None => {
                    ui.label(RichText::new("Choose where kits go first: they take gigabytes, so a folder that isn't backed up with your documents (another drive, for example) is a good place.").color(ORANGE).small());
                    if ui.small_button("Choose a folder...").clicked() {
                        self.choose_kits_folder();
                    }
                }
            }
        });
        if let Some(note) = &self.kits_note {
            ui.label(RichText::new(note).color(ORANGE).small());
        }
        ui.add_space(4.0);

        egui::ScrollArea::vertical().max_height(450.0).auto_shrink([false, false]).show(ui, |ui| {
            for kit in CATALOG {
                egui::Frame::new().fill(INSET).corner_radius(4).inner_margin(8).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    self.kit_row(ui, kit, library.as_deref(), settings.keep_kit_downloads, settings.kit_presets);
                });
                ui.add_space(4.0);
            }
        });

        ui.add_space(4.0);
        ui.horizontal(|ui| {
            let mut make = settings.kit_presets;
            if ui.checkbox(&mut make, "Make presets for installed kits").on_hover_text("After a kit installs, write a preset for each of its drums (Presets > User > Kits): small files in Documents that point at the kit's samples").changed() {
                write(&self.reg.settings).kit_presets = make;
                self.reg.save_settings();
            }
            let mut keep = settings.keep_kit_downloads;
            if ui.checkbox(&mut keep, "Keep the downloaded archives").on_hover_text("Archives are deleted after installing, to save space. Kept ones sit in the kits folder's .downloads folder, and a reinstall uses them without downloading again").changed() {
                write(&self.reg.settings).keep_kit_downloads = keep;
                self.reg.save_settings();
            }
        });
        ui.horizontal(|ui| {
            if ui.add_enabled(library.is_some(), egui::Button::new("Open the kits folder")).clicked() {
                if let Some(d) = &library {
                    let _ = std::fs::create_dir_all(d);
                    let _ = std::process::Command::new("explorer").arg(d).spawn();
                }
            }
            if ui.button("Refresh the browser").clicked() {
                self.browser.refresh();
            }
        });
        ui.label(RichText::new("Check each kit's license before releasing music made with it: Credits.txt in the kit's folder holds the credit line it asks for. Your own WAV folders work too: copy them into the library (SETTINGS).").color(DIM).small());

        if close || ui.input(|i| i.key_pressed(egui::Key::Escape)) {
            write(&self.reg.settings).kits_seen = true;
            self.reg.save_settings();
            self.kit_remove = None;
            self.kits_note = None;
            return true;
        }
        false
    }

    /// Asks where kits go (a folder dialog), saves it and returns it.
    fn choose_kits_folder(&mut self) -> Option<std::path::PathBuf> {
        let settings = read(&self.reg.settings).clone();
        let old = settings.kits_dir();
        let mut d = rfd::FileDialog::new().set_title("Where should G-DrumTrigger install kits?");
        if let Some(start) = old.clone().or_else(|| settings.library_dir()).filter(|p| p.exists()) {
            d = d.set_directory(start);
        }
        let dir = d.pick_folder()?;
        {
            let mut s = write(&self.reg.settings);
            s.kits_folder = dir.to_string_lossy().into_owned();
        }
        self.reg.save_settings();
        self.browser.refresh();
        // Kits already installed elsewhere stay there
        let stranded: Vec<&str> = old.as_deref().filter(|o| *o != dir.as_path()).map(|o| CATALOG.iter().filter(|k| k.is_samples() && k.installed(o).is_some()).map(|k| k.name).collect()).unwrap_or_default();
        let documents = crate::PLUGIN.dir().and_then(|p| p.parent().and_then(|b| b.parent()).map(|d| d.to_path_buf()));
        self.kits_note = if !stranded.is_empty() {
            Some(format!("Already installed in {}: {}. They stay there; move their folders into the new kits folder with Explorer to keep them in the browser.", old.as_deref().map(|o| o.display().to_string()).unwrap_or_default(), stranded.join(", ")))
        } else if documents.is_some_and(|docs| dir.starts_with(docs)) {
            Some("That folder is inside Documents, so kits installed there are backed up along with your documents.".into())
        } else {
            None
        };
        Some(dir)
    }

    fn kit_row(&mut self, ui: &mut egui::Ui, kit: &'static kits::Kit, library: Option<&std::path::Path>, keep: bool, make: bool) {
        let m = kits::manager();
        let job = m.job(kit.id);
        let stage = job.as_ref().map(|p| p.stage());
        let running = stage.is_some_and(|s| s.running());
        let installed = library.and_then(|l| kit.installed(l));

        ui.horizontal(|ui| {
            ui.label(RichText::new(kit.name).color(TEXT).strong());
            ui.label(RichText::new(format!("{}  by {}", kit.version, kit.publisher)).color(DIM).small());
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let Some(lib) = library else {
                    // No kits folder yet: Install asks for one, then installs
                    let b = egui::Button::new(RichText::new(format!("Install  ({})", size_text(kit.download_bytes))).color(TEXT)).fill(TEAL_DEEP).stroke(Stroke::new(1.0, TEAL));
                    if ui.add(b).on_hover_text("Choose where kits go, then install").clicked() {
                        if let Some(dir) = self.choose_kits_folder() {
                            m.install(kit, dir, keep, make);
                        }
                    }
                    return;
                };
                if running {
                    if ui.button("Cancel").clicked() {
                        m.cancel(kit.id);
                    }
                } else if installed.is_some() {
                    if self.kit_remove == Some(kit.id) {
                        if ui.button(RichText::new("Remove it").color(RED)).clicked() {
                            if let Err(e) = kits::remove(kit, lib) {
                                self.say(e);
                            }
                            self.kit_remove = None;
                            self.browser.refresh();
                        }
                        if ui.button("Keep").clicked() {
                            self.kit_remove = None;
                        }
                        ui.label(RichText::new("Delete the installed kit and its presets?").color(ORANGE).small());
                    } else {
                        if ui.button("Remove").on_hover_text("Delete the installed kit, and its presets").clicked() {
                            self.kit_remove = Some(kit.id);
                        }
                        if ui.button("Reinstall").on_hover_text("Download and convert it again").clicked() {
                            m.install(kit, lib.to_path_buf(), keep, make);
                        }
                        if kit.is_samples() && !kits::presets::exist(kit) && ui.button("Make presets").on_hover_text("Write a preset for each of the kit's drums (Presets > User > Kits)").clicked() {
                            if let Some(t) = kit.target(lib) {
                                match kits::presets::make(kit, &t) {
                                    Ok(n) => self.kits_note = Some(format!("{n} presets made for {} (Presets > User > Kits)", kit.name)),
                                    Err(e) => self.kits_note = Some(e),
                                }
                                self.browser.refresh();
                            }
                        }
                        if ui.button("Show").on_hover_text("Open the kit's folder in Explorer").clicked() {
                            if let Some(t) = kit.target(lib) {
                                let _ = std::process::Command::new("explorer").arg(t).spawn();
                            }
                        }
                    }
                } else {
                    let label = if kit.is_samples() { format!("Install  ({})", size_text(kit.download_bytes)) } else { "Install".to_owned() };
                    let b = egui::Button::new(RichText::new(label).color(TEXT)).fill(TEAL_DEEP).stroke(Stroke::new(1.0, TEAL));
                    let tip = format!("Downloads {} from {}, then converts it into the kits folder (about {} when installed)", size_text(kit.download_bytes), kit.publisher, size_text(kit.installed_bytes));
                    if ui.add(b).on_hover_text(tip).clicked() {
                        m.install(kit, lib.to_path_buf(), keep, make);
                    }
                }
            });
        });
        ui.label(RichText::new(kit.description).color(LABEL).small());
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new(kit.style).color(DIM).small());
            ui.label(RichText::new("·").color(DIM).small());
            ui.hyperlink_to(RichText::new(kit.license).small(), kit.license_url).on_hover_text(kit.credit);
            ui.label(RichText::new("·").color(DIM).small());
            ui.hyperlink_to(RichText::new("Publisher's page").small(), kit.homepage);
            if let Some(v) = &installed {
                ui.label(RichText::new("·").color(DIM).small());
                ui.label(RichText::new(if v.is_empty() { "Installed".to_owned() } else { format!("Installed ({v})") }).color(TEAL).small());
            }
        });

        // This session's install of it
        if let (Some(p), Some(stage)) = (job, stage) {
            match stage {
                Stage::Queued | Stage::Downloading | Stage::Unpacking | Stage::Converting => {
                    let f = p.fraction();
                    let (done, total) = (p.done.load(Ordering::Relaxed), p.total.load(Ordering::Relaxed));
                    let text = match stage {
                        Stage::Queued => "Waiting for the install before it".to_owned(),
                        Stage::Downloading if total > 0 => {
                            let rate = p.rate.load(Ordering::Relaxed);
                            let speed = if rate > 0 {
                                let left = total.saturating_sub(done) / rate.max(1);
                                let eta = if left >= 3600 {
                                    format!("about {} h {} min left", left / 3600, (left % 3600) / 60)
                                } else if left >= 60 {
                                    format!("about {} min left", left.div_ceil(60))
                                } else {
                                    "under a minute left".to_owned()
                                };
                                format!("  ·  {:.1} MB/s, {eta}", rate as f64 / 1e6)
                            } else {
                                String::new()
                            };
                            format!("Downloading: {} of {}{speed}", size_text(done), size_text(total))
                        }
                        Stage::Downloading => "Downloading".to_owned(),
                        Stage::Unpacking => format!("Unpacking: {:.0} %", f * 100.0),
                        _ if total > 0 => format!("{}: {done} of {total}", p.message()),
                        _ => p.message(),
                    };
                    ui.add(egui::ProgressBar::new(f).text(text).desired_width(ui.available_width()));
                }
                Stage::Done => {
                    ui.label(RichText::new(p.message()).color(TEAL).small());
                }
                Stage::Failed => {
                    ui.label(RichText::new(format!("Didn't install: {}", p.message())).color(RED).small());
                }
                Stage::Cancelled => {
                    ui.label(RichText::new(p.message()).color(ORANGE).small());
                }
            }
        }
    }
}
