//! The name of the program with its sign, which is the same as in the tray.

use crate::theme::{TEXT, strong};
use bo_core::logo;
use eframe::egui::{
    Align, Color32, ColorImage, IconData, Image, Label, Layout, TextWrapMode, TextureHandle,
    TextureOptions, Ui, vec2,
};

const SIZE: f32 = 36.0;

/// The sign for one colour and size in pixels.
#[derive(Default)]
pub struct Logo(Option<(Color32, usize, TextureHandle)>);

fn draw(size: usize, accent: Color32) -> Vec<u8> {
    let accent = [accent.r(), accent.g(), accent.b()].map(|part| f32::from(part) / 255.0);
    logo::draw(size, accent).into_flattened()
}

impl Logo {
    /// Fills the rest of the row from the right.
    pub fn show(&mut self, ui: &mut Ui, accent: Color32) {
        // One pixel of the picture for each of the screen keeps it sharp.
        let size = (SIZE * ui.ctx().pixels_per_point()).round() as usize;
        if self
            .0
            .as_ref()
            .is_none_or(|old| (old.0, old.1) != (accent, size))
        {
            let image = ColorImage::from_rgba_unmultiplied([size; 2], &draw(size, accent));
            let texture = ui.ctx().load_texture("logo", image, TextureOptions::LINEAR);
            self.0 = Some((accent, size, texture));
        }
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.spacing_mut().item_spacing.x = 5.0;
            for (word, color) in [("Overlay", accent), ("Beneduce", TEXT)] {
                let word = Label::new(strong(word, 18.0).color(color));
                ui.add(word.selectable(false).wrap_mode(TextWrapMode::Extend));
            }
            if let Some((.., texture)) = &self.0 {
                ui.add(Image::new(texture).fit_to_exact_size(vec2(SIZE, SIZE)));
            }
        });
    }
}

/// The sign alone, for the title bar and the taskbar.
pub fn icon(accent: Color32) -> IconData {
    const SIZE: u32 = 64;
    IconData {
        rgba: draw(SIZE as usize, accent),
        width: SIZE,
        height: SIZE,
    }
}
