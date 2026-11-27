//! Level and gain reduction meters.

use crate::theme::{self, with_alpha};
use egui::{pos2, Align2, Color32, FontId, Painter, Rect, Stroke};

/// Peak meter ballistics: instant rise, smooth fall, and a peak-hold marker.
#[derive(Debug, Clone, Copy)]
pub struct Ballistics {
    pub level: f32,
    pub hold: f32,
    hold_timer: f32,
    /// Highest value since the last reset (for the numeric readout).
    pub max: f32,
}

impl Default for Ballistics {
    fn default() -> Self {
        Self {
            level: -150.0,
            hold: -150.0,
            hold_timer: 0.0,
            max: -150.0,
        }
    }
}

impl Ballistics {
    /// Ballistics resting at `floor` (e.g. 0 dB for a gain reduction meter).
    pub fn resting_at(floor: f32) -> Self {
        Self {
            level: floor,
            hold: floor,
            hold_timer: 0.0,
            max: floor,
        }
    }

    /// Feeds a new peak value in dB. `dt` is the time since the last update in seconds.
    pub fn update(&mut self, peak_db: f32, dt: f32) {
        self.level = peak_db.max(self.level - 30.0 * dt);
        if peak_db >= self.hold {
            self.hold = peak_db;
            self.hold_timer = 1.5;
        } else {
            self.hold_timer -= dt;
            if self.hold_timer <= 0.0 {
                self.hold -= 15.0 * dt;
            }
        }
        self.max = self.max.max(peak_db);
    }

    pub fn reset_max(&mut self) {
        self.max = -150.0;
    }

    pub fn is_idle(&self) -> bool {
        self.level < -140.0 && self.hold < -140.0
    }
}

/// The dB scale shared by a plugin's meters and displays.
#[derive(Debug, Clone, Copy)]
pub struct MeterScale {
    pub top_db: f32,
    pub range_db: f32,
}

impl MeterScale {
    pub fn y(&self, rect: Rect, db: f32) -> f32 {
        let t = ((self.top_db - db) / self.range_db).clamp(0.0, 1.0);
        rect.top() + t * rect.height()
    }
}

fn level_color(db: f32) -> Color32 {
    if db > 0.0 {
        theme::WARN
    } else if db > -6.0 {
        theme::ACCENT
    } else {
        theme::OK
    }
}

/// Draws one level meter column per channel. `loudness` values (LUFS) are drawn as white
/// markers on top of the peak bars.
pub fn draw_level(
    painter: &Painter,
    rect: Rect,
    scale: MeterScale,
    channels: &[Ballistics],
    loudness: &[f32],
) {
    painter.rect_filled(rect, 2.0, theme::DISPLAY_BG);
    let n = channels.len().max(1);
    let gap = 2.0;
    let w = (rect.width() - gap * (n - 1) as f32) / n as f32;
    for (c, b) in channels.iter().enumerate() {
        let x0 = rect.left() + c as f32 * (w + gap);
        let col = Rect::from_min_max(pos2(x0, rect.top()), pos2(x0 + w, rect.bottom()));
        let top = scale.y(col, b.level);
        painter.rect_filled(
            Rect::from_min_max(pos2(col.left(), top), col.max),
            1.0,
            with_alpha(level_color(b.level), 0.85),
        );
        painter.hline(col.x_range(), scale.y(col, b.hold), Stroke::new(1.5, theme::TEXT));
        if let Some(&l) = loudness.get(c) {
            if l > scale.top_db - scale.range_db {
                painter.hline(
                    col.x_range(),
                    scale.y(col, l),
                    Stroke::new(2.0, with_alpha(Color32::WHITE, 0.9)),
                );
            }
        }
    }
}

/// Draws a gain change meter growing down from 0 dB (or up, for positive gain).
pub fn draw_gain_reduction(painter: &Painter, rect: Rect, range_db: f32, gr: &Ballistics) {
    painter.rect_filled(rect, 2.0, theme::DISPLAY_BG);
    // `gr.level` holds the gain change magnitude; sign is shown by color only
    let t = (gr.level / range_db).clamp(0.0, 1.0);
    let bar = Rect::from_min_max(rect.min, pos2(rect.right(), rect.top() + t * rect.height()));
    painter.rect_filled(bar, 1.0, with_alpha(theme::WARN, 0.85));
    let hold = rect.top() + (gr.hold / range_db).clamp(0.0, 1.0) * rect.height();
    painter.hline(rect.x_range(), hold, Stroke::new(1.5, theme::TEXT));
}

/// A numeric readout of a peak value; returns true when clicked (to reset it).
pub fn readout(ui: &mut egui::Ui, rect: Rect, value_db: f32, id: impl egui::AsIdSalt) -> bool {
    let response = ui.interact(rect, ui.scope_id().with(id), egui::Sense::click());
    let text = if value_db < -99.0 {
        "-inf".to_string()
    } else {
        format!("{value_db:.1}")
    };
    ui.painter().text(
        rect.center(),
        Align2::CENTER_CENTER,
        text,
        FontId::proportional(10.0),
        if value_db > 0.0 { theme::WARN } else { theme::TEXT_DIM },
    );
    response.on_hover_text("Click to reset").clicked()
}
