//! Writes the icon of the apps for a Mac as a folder for `iconutil`: `icon <folder>.iconset`

use bo_core::{logo, settings::Settings};
use image::{RgbaImage, imageops, imageops::FilterType};
use std::path::PathBuf;

fn main() -> anyhow::Result<()> {
    let folder = std::env::args_os().nth(1).map(PathBuf::from);
    let folder = folder.ok_or_else(|| anyhow::anyhow!("usage: icon <folder>.iconset"))?;
    std::fs::create_dir_all(&folder)?;
    let accent = Settings::default().accent_rgb();
    for points in [16, 32, 128, 256, 512] {
        for scale in [1, 2] {
            let side: u32 = points * scale;
            // The masks of the logo have 128 pixels, so larger ones are smoothed.
            let drawn = side.min(128);
            let pixels = logo::draw(drawn as usize, accent).into_flattened();
            let picture = RgbaImage::from_raw(drawn, drawn, pixels)
                .ok_or_else(|| anyhow::anyhow!("no picture of {drawn} pixels"))?;
            let picture = imageops::resize(&picture, side, side, FilterType::CatmullRom);
            let double = if scale == 2 { "@2x" } else { "" };
            picture.save(folder.join(format!("icon_{points}x{points}{double}.png")))?;
        }
    }
    Ok(())
}
