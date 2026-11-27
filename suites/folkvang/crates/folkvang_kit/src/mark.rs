//! The Folkvang Audio logo artwork, compiled into the plugins from the brand files in
//! `Manuals/Images/Folkvang Audio` (`art/` holds plugin-sized copies):
//! - `icon_mark.png`: the Icon mark's disc, with transparent corners;
//! - `wordmark.png`: the "FOLKVANG AUDIO" wordmark of the Primary logo as a white alpha mask,
//!   tinted to the theme's text color so it reads on dark and light panels.
//!
//! Images are decoded once and cached on the egui context.

use egui::{pos2, Color32, ColorImage, Context, Id, Painter, Rect, TextureHandle, TextureOptions, Vec2};

static ICON_MARK: &[u8] = include_bytes!("../art/icon_mark.png");
static WORDMARK: &[u8] = include_bytes!("../art/wordmark.png");

fn texture(ctx: &Context, name: &str, png: &'static [u8]) -> TextureHandle {
    let id = Id::unique(("folkvang_art", name));
    if let Some(t) = ctx.data(|d| d.get_temp::<TextureHandle>(id)) {
        return t;
    }
    let image = decode_png(png).unwrap_or_else(|| ColorImage::new([4, 4], vec![Color32::from_rgb(255, 0, 255); 16]));
    let t = ctx.load_texture(name, image, TextureOptions::LINEAR);
    ctx.data_mut(|d| d.insert_temp(id, t.clone()));
    t
}

fn decode_png(bytes: &[u8]) -> Option<ColorImage> {
    let mut decoder = png::Decoder::new(bytes);
    decoder.set_transformations(png::Transformations::normalize_to_color8());
    let mut reader = decoder.read_info().ok()?;
    let mut buf = vec![0; reader.output_buffer_size()];
    let info = reader.next_frame(&mut buf).ok()?;
    let (w, h) = (info.width as usize, info.height as usize);
    let data = &buf[..info.buffer_size()];
    let rgba: Vec<u8> = match info.color_type {
        png::ColorType::Rgba => data.to_vec(),
        png::ColorType::Rgb => data.as_chunks::<3>().0.iter().flat_map(|&[r, g, b]| [r, g, b, 255]).collect(),
        _ => return None,
    };
    (rgba.len() == w * h * 4).then(|| ColorImage::from_rgba_unmultiplied([w, h], &rgba))
}

const FULL: Rect = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));

/// Draws the Icon mark filling `rect` (a square).
pub fn draw_mark(ctx: &Context, painter: &Painter, rect: Rect) {
    let t = texture(ctx, "icon_mark", ICON_MARK);
    painter.image(t.id(), rect, FULL, Color32::WHITE);
}

/// Draws the wordmark `height` tall with its left edge centered on `left_center`, in `color`.
/// Returns the area it covered.
pub fn draw_wordmark(ctx: &Context, painter: &Painter, left_center: egui::Pos2, height: f32, color: Color32) -> Rect {
    let t = texture(ctx, "wordmark", WORDMARK);
    let [w, h] = t.size();
    let size = Vec2::new(height * w as f32 / h as f32, height);
    let rect = Rect::from_min_size(left_center - Vec2::new(0.0, height / 2.0), size);
    painter.image(t.id(), rect, FULL, color);
    rect
}
