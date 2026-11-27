//! PNG artwork for photo-real panels: faceplate images, filmstrip knobs and meter faces.
//!
//! Artwork is compiled into the plugin with `include_bytes!`, decoded once and cached on the
//! egui context, so calling these every frame is cheap.
//!
//! ```ignore
//! static FACE: &[u8] = include_bytes!("../skin/face.png");
//! static KNOB: &[u8] = include_bytes!("../skin/knob_64.png"); // 64 frames stacked vertically
//!
//! skin::image(ui.ctx(), "face", FACE).paint(painter, panel.rect);
//! let strip = Filmstrip::new(skin::image(ui.ctx(), "knob", KNOB), 64);
//! HwKnob::new(&params.drive, &setter).look(KnobLook::filmstrip(strip)).show(ui, rect);
//! ```

use egui::{pos2, Color32, ColorImage, Context, Id, Painter, Rect, TextureHandle, TextureOptions};

/// A decoded, uploaded image.
#[derive(Clone)]
pub struct Image {
    pub texture: TextureHandle,
}

impl Image {
    /// Draws the whole image stretched over `rect`.
    pub fn paint(&self, painter: &Painter, rect: Rect) {
        painter.image(self.texture.id(), rect, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
    }

    /// Size in pixels.
    pub fn size(&self) -> [usize; 2] {
        self.texture.size()
    }
}

/// Decodes `png` the first time it is asked for under `name`, then returns the cached texture.
/// A PNG that fails to decode shows as a magenta square, which is hard to miss during
/// development.
pub fn image(ctx: &Context, name: &str, png: &'static [u8]) -> Image {
    let id = Id::unique(("breakers_skin", name));
    if let Some(texture) = ctx.data(|d| d.get_temp::<TextureHandle>(id)) {
        return Image { texture };
    }
    let color = decode_png(png).unwrap_or_else(|| ColorImage::new([8, 8], vec![Color32::from_rgb(255, 0, 255); 64]));
    let texture = ctx.load_texture(name, color, TextureOptions::LINEAR);
    ctx.data_mut(|d| d.insert_temp(id, texture.clone()));
    Image { texture }
}

/// Decodes a PNG (any bit depth or color type) to RGBA.
pub fn decode_png(bytes: &[u8]) -> Option<ColorImage> {
    let mut decoder = png::Decoder::new(bytes);
    decoder.set_transformations(png::Transformations::normalize_to_color8());
    let mut reader = decoder.read_info().ok()?;
    let mut buf = vec![0; reader.output_buffer_size()];
    let info = reader.next_frame(&mut buf).ok()?;
    let (w, h) = (info.width as usize, info.height as usize);
    let data = &buf[..info.buffer_size()];
    let rgba: Vec<u8> = match info.color_type {
        png::ColorType::Rgba => data.to_vec(),
        png::ColorType::Rgb => data.chunks_exact(3).flat_map(|p| [p[0], p[1], p[2], 255]).collect(),
        png::ColorType::GrayscaleAlpha => data.chunks_exact(2).flat_map(|p| [p[0], p[0], p[0], p[1]]).collect(),
        png::ColorType::Grayscale => data.iter().flat_map(|&g| [g, g, g, 255]).collect(),
        png::ColorType::Indexed => return None,
    };
    (rgba.len() == w * h * 4).then(|| ColorImage::from_rgba_unmultiplied([w, h], &rgba))
}

/// A filmstrip: equally sized animation frames stacked in one image, the usual format for
/// rendered knobs and switches. Frame 0 is the minimum.
#[derive(Clone)]
pub struct Filmstrip {
    pub image: Image,
    pub frames: usize,
    /// Frames stacked top to bottom (true) or left to right (false).
    pub vertical: bool,
}

impl Filmstrip {
    pub fn new(image: Image, frames: usize) -> Self {
        Self { image, frames: frames.max(1), vertical: true }
    }

    pub fn horizontal(mut self) -> Self {
        self.vertical = false;
        self
    }

    /// Draws the frame for a normalized value.
    pub fn paint(&self, painter: &Painter, rect: Rect, norm: f32) {
        let frame = (norm.clamp(0.0, 1.0) * (self.frames - 1) as f32).round() as usize;
        let (a, b) = (frame as f32 / self.frames as f32, (frame + 1) as f32 / self.frames as f32);
        let uv = if self.vertical {
            Rect::from_min_max(pos2(0.0, a), pos2(1.0, b))
        } else {
            Rect::from_min_max(pos2(a, 0.0), pos2(b, 1.0))
        };
        painter.image(self.image.texture.id(), rect, uv, Color32::WHITE);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_an_rgb_png() {
        let mut bytes = Vec::new();
        {
            let mut enc = png::Encoder::new(&mut bytes, 2, 1);
            enc.set_color(png::ColorType::Rgb);
            enc.set_depth(png::BitDepth::Eight);
            let mut w = enc.write_header().unwrap();
            w.write_image_data(&[255, 0, 0, 0, 0, 255]).unwrap();
        }
        let img = decode_png(&bytes).unwrap();
        assert_eq!(img.size, [2, 1]);
        assert_eq!(img.pixels[0], Color32::from_rgb(255, 0, 0));
        assert_eq!(img.pixels[1], Color32::from_rgb(0, 0, 255));
    }
}
