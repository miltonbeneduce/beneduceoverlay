//! Card pictures as textures, loaded in the background.

use anyhow::Result;
use bo_data::store::{PICTURE_AREA, Store};
use eframe::egui::{ColorImage, Context, TextureHandle, TextureOptions};
use image::{ImageFormat, imageops::FilterType};
use std::{
    collections::{HashMap, HashSet},
    sync::{
        Arc, Mutex, PoisonError,
        mpsc::{Sender, channel},
    },
    thread,
};

/// Height of a card divided by its width.
pub const RATIO: f32 = PICTURE_AREA[3] as f32 / PICTURE_AREA[2] as f32;
/// Pixels, enough for a screen with double resolution.
pub const SMALL: u32 = 180;
pub const LARGE: u32 = 420;

type Key = (String, u32);

pub struct Pictures {
    ready: Arc<Mutex<HashMap<Key, TextureHandle>>>,
    asked: HashSet<Key>,
    requests: Sender<Key>,
}

impl Pictures {
    pub fn new(ctx: Context) -> Self {
        let (requests, receiver) = channel::<Key>();
        let ready = Arc::new(Mutex::new(HashMap::new()));
        let shared = ready.clone();
        thread::spawn(move || {
            let Some(folder) = Store::default_folder() else {
                return;
            };
            let store = Store::new(folder);
            while let Ok(key) = receiver.recv() {
                match store.picture(&key.0).and_then(|file| decode(&file, key.1)) {
                    Ok(image) => {
                        let texture = ctx.load_texture(&key.0, image, TextureOptions::LINEAR);
                        let mut ready = shared.lock().unwrap_or_else(PoisonError::into_inner);
                        ready.insert(key, texture);
                        ctx.request_repaint();
                    }
                    Err(error) => eprintln!("no picture for {}: {error:#}", key.0),
                }
            }
        });
        Self {
            ready,
            asked: HashSet::new(),
            requests,
        }
    }

    /// `None` while it is loading, or if there is none.
    pub fn get(&mut self, card: &str, width: u32) -> Option<TextureHandle> {
        let key = (card.to_owned(), width);
        let ready = self.ready.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(texture) = ready.get(&key) {
            return Some(texture.clone());
        }
        if self.asked.insert(key.clone()) {
            // Fails only if the thread is gone; cards are then shown by name.
            let _ = self.requests.send(key);
        }
        None
    }

    /// Frees everything, for when another match is opened.
    pub fn clear(&mut self) {
        let mut ready = self.ready.lock().unwrap_or_else(PoisonError::into_inner);
        ready.clear();
        self.asked.clear();
    }
}

fn decode(file: &[u8], width: u32) -> Result<ColorImage> {
    let picture = image::load_from_memory_with_format(file, ImageFormat::Png)?;
    let [x, y, w, h] = PICTURE_AREA;
    let (full_width, full_height) = (picture.width(), picture.height());
    let across = |units: u32| full_width * units / 256;
    let down = |units: u32| full_height * units / 388;
    let height = (width as f32 * RATIO).round() as u32;
    let card = picture
        .crop_imm(across(x), down(y), across(w), down(h))
        .resize_exact(width, height, FilterType::Triangle)
        .into_rgba8();
    let size = [width as usize, height as usize];
    Ok(ColorImage::from_rgba_unmultiplied(size, card.as_raw()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cuts_the_empty_border_away() {
        // Blue border, red card.
        let picture = image::RgbaImage::from_fn(256, 388, |x, y| {
            let inside = (11..237).contains(&x) && (32..348).contains(&y);
            image::Rgba(if inside {
                [255, 0, 0, 255]
            } else {
                [0, 0, 255, 255]
            })
        });
        let mut file = std::io::Cursor::new(Vec::new());
        picture.write_to(&mut file, ImageFormat::Png).unwrap();
        let image = decode(file.get_ref(), 113).unwrap();
        assert_eq!(image.resolution(), [113, 158]);
        assert!(image.pixels().iter().all(|pixel| pixel.r() == 255));
        assert!(decode(b"nothing", 113).is_err());
    }
}
