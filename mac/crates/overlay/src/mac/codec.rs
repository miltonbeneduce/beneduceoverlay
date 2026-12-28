//! Reads and writes PNG files.

use crate::{
    canvas::{Art, Bitmap},
    pictures::RATIO,
};
use anyhow::{Context, Result};
use bo_data::store::PICTURE_AREA;
use image::{ExtendedColorType, ImageFormat, imageops, imageops::FilterType};
use std::path::Path;

/// Writes an opaque bitmap to a PNG file.
pub fn save(bitmap: &Bitmap, file: &Path) -> Result<()> {
    let mut pixels = bitmap.pixels().to_vec();
    swap_red_and_blue(&mut pixels);
    let (width, height) = (bitmap.width as u32, bitmap.height as u32);
    let color = ExtendedColorType::Rgba8;
    image::save_buffer_with_format(file, &pixels, width, height, color, ImageFormat::Png)
        .with_context(|| format!("cannot write {}", file.display()))
}

/// Reads PNG files.
pub struct Decoder;

impl Decoder {
    pub fn new() -> Result<Self> {
        Ok(Self)
    }

    /// Turns the picture of a card into one that is `width` pixels wide, without the empty border.
    pub fn decode(&self, file: &[u8], width: u32) -> Result<Art> {
        let height = (width as f32 * RATIO).round() as u32;
        let picture = image::load_from_memory_with_format(file, ImageFormat::Png)?;
        let [left, top, wide, high] = PICTURE_AREA;
        let x = |units: u32| picture.width() * units / 256;
        let y = |units: u32| picture.height() * units / 388;
        let mut card = picture
            .crop_imm(x(left), y(top), x(wide), y(high))
            .into_rgba8();
        // Before resizing, so the colour of invisible pixels does not leak into the edges.
        for pixel in card.pixels_mut() {
            let alpha = u16::from(pixel.0[3]);
            for part in &mut pixel.0[..3] {
                *part = ((u16::from(*part) * alpha + 127) / 255) as u8;
            }
        }
        let card = imageops::resize(&card, width, height, FilterType::Triangle);
        let mut pixels = card.into_raw();
        swap_red_and_blue(&mut pixels);
        Ok(Art {
            width,
            height,
            pixels,
        })
    }
}

fn swap_red_and_blue(pixels: &mut [u8]) {
    for pixel in pixels.as_chunks_mut::<4>().0 {
        pixel.swap(0, 2);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cuts_the_border_and_premultiplies() {
        // Blue border around a card that is red and half transparent.
        let picture = image::RgbaImage::from_fn(256, 388, |x, y| {
            let inside = (11..237).contains(&x) && (32..348).contains(&y);
            image::Rgba(if inside {
                [255, 0, 0, 128]
            } else {
                [0, 0, 255, 255]
            })
        });
        let mut file = std::io::Cursor::new(Vec::new());
        picture.write_to(&mut file, ImageFormat::Png).unwrap();
        let art = Decoder::new().unwrap().decode(file.get_ref(), 113).unwrap();
        assert_eq!((art.width, art.height), (113, 158));
        assert_eq!(art.pixels.len(), 113 * 158 * 4);
        let red = |pixel: &[u8; 4]| *pixel == [0, 0, 128, 128];
        assert!(art.pixels.as_chunks().0.iter().all(red));
        assert!(Decoder.decode(b"nothing", 113).is_err());
    }
}
