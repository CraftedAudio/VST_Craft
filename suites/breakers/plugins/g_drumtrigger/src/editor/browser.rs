//! The browser: the built-in drums, the presets and the sample library (the base directory) as
//! a tree. Folders holding WAV files are instruments (IN), single WAV files are one-shots (WAV),
//! presets are PR.
//!
//! A click selects (and plays it with Audition on), a double-click loads it into the selected
//! slot (instruments, one-shots and built-ins; with the setting on) or applies a preset, and
//! anything loadable can be dragged onto a slot.

use super::widgets::*;
use crate::library::is_wav;
use crate::model::Source;
use breakers_dsp::trigger::synth::Drum;
use breakers_kit::Panel;
use egui::{pos2, vec2, Align2, Color32, CornerRadius, FontId, Rect, Sense, Shape, Stroke, Ui};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

/// Something dragged from the browser.
#[derive(Clone, Debug)]
pub struct Dragged(pub Source);

pub enum Action {
    /// Load into the selected slot.
    Load(Source),
    Audition(Source),
    /// Apply a factory preset (by index) or a user preset (by path).
    Factory(usize),
    UserPreset(PathBuf),
}

#[derive(Clone)]
struct Entry {
    path: PathBuf,
    dir: bool,
    instrument: bool,
}

#[derive(Clone, PartialEq)]
enum Kind {
    Root,
    Group,
    Builtin(Drum),
    Factory(usize),
    User(PathBuf),
    Dir { path: PathBuf, instrument: bool },
    Wav(PathBuf),
}

struct Row {
    key: String,
    depth: usize,
    name: String,
    kind: Kind,
    open: Option<bool>,
}

#[derive(Default)]
pub struct Browser {
    expanded: HashSet<String>,
    cache: HashMap<PathBuf, Vec<Entry>>,
    user: Option<Vec<(String, PathBuf)>>,
    selected: Option<String>,
    scroll: f32,
}

const ROW: f32 = 17.0;

impl Browser {
    pub fn new() -> Self {
        let mut b = Self::default();
        b.expanded.insert("lib".into());
        b.expanded.insert("kits".into());
        b
    }

    /// Debug builds: opens the built-in drums and the factory presets (for screenshots).
    pub fn open_demo(&mut self) {
        for k in ["b", "b/Snares", "p", "p/f"] {
            self.expanded.insert(k.into());
        }
    }

    /// Forgets listings so they're read again.
    pub fn refresh(&mut self) {
        self.cache.clear();
        self.user = None;
    }

    fn list(&mut self, dir: &Path) -> Vec<Entry> {
        if let Some(v) = self.cache.get(dir) {
            return v.clone();
        }
        let mut v: Vec<Entry> = std::fs::read_dir(dir)
            .map(|rd| {
                rd.flatten()
                    .filter(|e| !e.file_name().to_string_lossy().starts_with('.'))
                    .filter_map(|e| {
                        let p = e.path();
                        if p.is_dir() {
                            Some(Entry { instrument: holds_wavs(&p), path: p, dir: true })
                        } else if is_wav(&p) {
                            Some(Entry { path: p, dir: false, instrument: false })
                        } else {
                            None
                        }
                    })
                    .collect()
            })
            .unwrap_or_default();
        v.sort_by(|a, b| b.dir.cmp(&a.dir).then_with(|| a.path.file_name().cmp(&b.path.file_name())));
        self.cache.insert(dir.to_path_buf(), v.clone());
        v
    }

    fn rows(&mut self, library: Option<&Path>, kits: Option<&Path>) -> Vec<Row> {
        let mut rows = Vec::new();
        let open = |s: &Self, k: &str| s.expanded.contains(k);
        // Built-in drums
        let o = open(self, "b");
        rows.push(Row { key: "b".into(), depth: 0, name: "Built-in Drums".into(), kind: Kind::Root, open: Some(o) });
        if o {
            for group in ["Kicks", "Snares", "Toms"] {
                let key = format!("b/{group}");
                let go = open(self, &key);
                rows.push(Row { key: key.clone(), depth: 1, name: group.into(), kind: Kind::Group, open: Some(go) });
                if go {
                    for d in Drum::ALL.into_iter().filter(|d| d.group() == group) {
                        rows.push(Row { key: format!("{key}/{}", d.id()), depth: 2, name: d.name().into(), kind: Kind::Builtin(d), open: None });
                    }
                }
            }
        }
        // Presets
        let o = open(self, "p");
        rows.push(Row { key: "p".into(), depth: 0, name: "Presets".into(), kind: Kind::Root, open: Some(o) });
        if o {
            let fo = open(self, "p/f");
            rows.push(Row { key: "p/f".into(), depth: 1, name: "Factory".into(), kind: Kind::Group, open: Some(fo) });
            if fo {
                for (i, (name, _, _)) in crate::presets::factory().iter().enumerate() {
                    rows.push(Row { key: format!("p/f/{i}"), depth: 2, name: (*name).into(), kind: Kind::Factory(i), open: None });
                }
            }
            let uo = open(self, "p/u");
            rows.push(Row { key: "p/u".into(), depth: 1, name: "User".into(), kind: Kind::Group, open: Some(uo) });
            if uo {
                let user = self.user.get_or_insert_with(crate::presets::user).clone();
                if user.is_empty() {
                    rows.push(Row { key: "p/u/none".into(), depth: 2, name: "(none saved yet)".into(), kind: Kind::Group, open: None });
                }
                // Sub-folders of the preset library are groups ("Kits / DRSKit / Snare")
                let mut shown: Vec<String> = Vec::new();
                for (name, path) in user {
                    let parts: Vec<&str> = name.split(" / ").collect();
                    let (folders, leaf) = parts.split_at(parts.len() - 1);
                    let common = shown.iter().zip(folders.iter()).take_while(|(a, b)| a.as_str() == **b).count();
                    shown.truncate(common);
                    let folder_key = |n: usize| format!("p/u/d/{}", folders[..n].join("/"));
                    let visible = |s: &Self, n: usize| (1..=n).all(|k| s.expanded.contains(&folder_key(k)));
                    for i in common..folders.len() {
                        if visible(self, i) {
                            let key = folder_key(i + 1);
                            let o = open(self, &key);
                            rows.push(Row { key, depth: 2 + i, name: folders[i].to_owned(), kind: Kind::Group, open: Some(o) });
                        }
                        shown.push(folders[i].to_owned());
                    }
                    if visible(self, folders.len()) {
                        rows.push(Row { key: format!("p/u/{}", path.display()), depth: 2 + folders.len(), name: leaf[0].to_owned(), kind: Kind::User(path), open: None });
                    }
                }
            }
        }
        // The library
        let o = open(self, "lib");
        let lib_name = library.and_then(|l| l.file_name()).map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| "Library".into());
        rows.push(Row { key: "lib".into(), depth: 0, name: lib_name, kind: Kind::Root, open: Some(o) });
        if o {
            if let Some(lib) = library {
                let before = rows.len();
                self.tree(lib, 1, &mut rows);
                if rows.len() == before && kits.is_none() {
                    rows.push(Row { key: "lib/empty".into(), depth: 1, name: "(empty: see GET KITS)".into(), kind: Kind::Group, open: None });
                }
            }
        }
        // Kits installed outside the library
        if let Some(kits) = kits {
            let o = open(self, "kits");
            rows.push(Row { key: "kits".into(), depth: 0, name: "Installed Kits".into(), kind: Kind::Root, open: Some(o) });
            if o {
                let before = rows.len();
                self.tree(kits, 1, &mut rows);
                if rows.len() == before {
                    rows.push(Row { key: "kits/empty".into(), depth: 1, name: "(none yet: see GET KITS)".into(), kind: Kind::Group, open: None });
                }
            }
        }
        rows
    }

    fn tree(&mut self, dir: &Path, depth: usize, rows: &mut Vec<Row>) {
        if depth > 12 {
            return;
        }
        for e in self.list(dir) {
            let key = format!("lib/{}", e.path.display());
            let name = e.path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            if e.dir {
                let o = self.expanded.contains(&key);
                rows.push(Row { key, depth, name, kind: Kind::Dir { path: e.path.clone(), instrument: e.instrument }, open: Some(o) });
                if o {
                    self.tree(&e.path, depth + 1, rows);
                }
            } else {
                let name = Path::new(&name).file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or(name);
                rows.push(Row { key, depth, name, kind: Kind::Wav(e.path), open: None });
            }
        }
    }

    /// Draws the browser in `area` (screen) and returns what the user asked for.
    #[allow(clippy::too_many_arguments)]
    pub fn show(&mut self, ui: &mut Ui, p: &Panel, area: Rect, library: Option<&Path>, kits: Option<&Path>, double_click_load: bool, audition: bool) -> Vec<Action> {
        let mut actions = Vec::new();
        let rows = self.rows(library, kits);
        let row_h = p.len(ROW);
        let painter = ui.painter_at(area);
        painter.rect_filled(area, CornerRadius::same(3), INSET);
        let total = rows.len() as f32 * row_h;
        let max_scroll = (total - area.height() + row_h * 0.5).max(0.0);
        // The wheel scrolls wherever the pointer is over the list (the rows on top of it
        // take the hover, so this asks about the area, on this layer, not a widget)
        if ui.rect_contains_pointer(area) {
            let s = ui.input(|i| i.smooth_scroll_delta.y);
            self.scroll -= s;
        }
        self.scroll = self.scroll.clamp(0.0, max_scroll);
        let font = FontId::proportional(p.len(10.0));
        let badge_font = FontId::proportional(p.len(7.5));
        for (i, row) in rows.iter().enumerate() {
            let y = area.top() + i as f32 * row_h - self.scroll;
            if y + row_h < area.top() || y > area.bottom() {
                continue;
            }
            let r = Rect::from_min_size(pos2(area.left(), y), vec2(area.width(), row_h));
            let source = match &row.kind {
                Kind::Builtin(d) => Some(Source::Builtin { id: d.id().into() }),
                Kind::Dir { path, instrument: true } => Some(Source::Folder { path: path.to_string_lossy().into_owned() }),
                Kind::Wav(path) => Some(Source::Files { paths: vec![path.to_string_lossy().into_owned()] }),
                _ => None,
            };
            let sense = if source.is_some() { Sense::click_and_drag() } else { Sense::click() };
            let resp = ui.interact(r.intersect(area), ui.scope_id().with(("brow", &row.key)), sense);
            let selected = self.selected.as_deref() == Some(row.key.as_str());
            if selected {
                painter.rect_filled(r, 0.0, alpha(TEAL, 0.22));
            } else if resp.hovered() {
                painter.rect_filled(r, 0.0, Color32::from_white_alpha(10));
            }
            let x0 = r.left() + p.len(6.0 + 12.0 * row.depth as f32);
            // The open/closed arrow
            let arrow = Rect::from_center_size(pos2(x0 + p.len(5.0), r.center().y), vec2(p.len(10.0), row_h));
            if let Some(o) = row.open {
                let c = arrow.center();
                let s = p.len(3.5);
                let pts = if o { vec![c + vec2(-s, -s * 0.6), c + vec2(s, -s * 0.6), c + vec2(0.0, s * 0.8)] } else { vec![c + vec2(-s * 0.6, -s), c + vec2(-s * 0.6, s), c + vec2(s * 0.8, 0.0)] };
                painter.add(Shape::convex_polygon(pts, LABEL, Stroke::NONE));
            }
            let mut x = x0 + p.len(13.0);
            let badge = match &row.kind {
                Kind::Builtin(_) => Some(("KIT", TEAL)),
                Kind::Dir { instrument: true, .. } => Some(("IN", RED)),
                Kind::Wav(_) => Some(("WAV", ORANGE)),
                Kind::Factory(_) | Kind::User(_) => Some(("PR", BLUE)),
                _ => None,
            };
            if let Some((b, c)) = badge {
                let br = Rect::from_min_size(pos2(x, r.center().y - p.len(5.5)), vec2(p.len(21.0), p.len(11.0)));
                painter.rect_stroke(br, CornerRadius::same(2), Stroke::new(1.0, c), egui::StrokeKind::Inside);
                painter.text(br.center(), Align2::CENTER_CENTER, b, badge_font.clone(), c);
                x += p.len(25.0);
            }
            let color = if matches!(row.kind, Kind::Root) { TEXT } else if matches!(row.kind, Kind::Group) && row.open.is_none() { DIM } else { LABEL };
            painter.text(pos2(x, r.center().y), Align2::LEFT_CENTER, &row.name, font.clone(), color);

            let on_arrow = resp.interact_pointer_pos().is_some_and(|q| q.x < arrow.right() + p.len(2.0));
            if resp.clicked() {
                self.selected = Some(row.key.clone());
                let toggle = row.open.is_some() && (on_arrow || source.is_none());
                if toggle {
                    if !self.expanded.remove(&row.key) {
                        self.expanded.insert(row.key.clone());
                    }
                } else if audition {
                    if let Some(s) = &source {
                        actions.push(Action::Audition(s.clone()));
                    }
                }
            }
            if resp.double_clicked() && !on_arrow {
                match &row.kind {
                    Kind::Factory(i) => actions.push(Action::Factory(*i)),
                    Kind::User(path) => actions.push(Action::UserPreset(path.clone())),
                    _ => {
                        if let (Some(s), true) = (&source, double_click_load) {
                            actions.push(Action::Load(s.clone()));
                        } else if row.open.is_some() && !self.expanded.remove(&row.key) {
                            self.expanded.insert(row.key.clone());
                        }
                    }
                }
            }
            if let Some(s) = &source {
                resp.dnd_set_drag_payload(Dragged(s.clone()));
            }
        }
        // Scroll bar: drag the thumb, or click the track to jump there
        if max_scroll > 0.0 {
            let h = (area.height() * area.height() / total).max(p.len(20.0));
            let track = Rect::from_min_max(pos2(area.right() - p.len(8.0), area.top()), area.right_bottom());
            // Registered after the rows, so it's on top of them
            let resp = ui.interact(track, ui.scope_id().with("browser_scrollbar"), Sense::click_and_drag());
            if let Some(q) = resp.interact_pointer_pos().filter(|_| resp.dragged() || resp.clicked() || resp.is_pointer_button_down_on()) {
                let t = ((q.y - area.top() - h * 0.5) / (area.height() - h).max(1.0)).clamp(0.0, 1.0);
                self.scroll = t * max_scroll;
            }
            let top = area.top() + (area.height() - h) * (self.scroll / max_scroll).clamp(0.0, 1.0);
            let active = resp.hovered() || resp.dragged();
            let (w, a) = if active { (p.len(6.0), 90) } else { (p.len(4.0), 50) };
            painter.rect_filled(Rect::from_min_size(pos2(area.right() - w - p.len(1.0), top), vec2(w, h)), CornerRadius::same(2), Color32::from_white_alpha(a));
        }
        actions
    }
}

/// Whether a folder holds WAV files (directly or one level down). An installed kit's own
/// folder is a group of instruments, never one itself.
fn holds_wavs(dir: &Path) -> bool {
    if dir.join(crate::kits::MARKER).exists() {
        return false;
    }
    let Ok(rd) = std::fs::read_dir(dir) else { return false };
    let mut subdirs = Vec::new();
    for e in rd.flatten().take(2000) {
        let p = e.path();
        if p.is_dir() {
            subdirs.push(p);
        } else if is_wav(&p) {
            return true;
        }
    }
    subdirs.iter().take(64).any(|d| std::fs::read_dir(d).map(|rd| rd.flatten().take(2000).any(|e| is_wav(&e.path()))).unwrap_or(false))
}
