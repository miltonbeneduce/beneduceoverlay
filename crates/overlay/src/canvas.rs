//! Colours, text and pictures of the panels. Drawing itself is up to each system.

pub use crate::os::canvas::{Bitmap, Painter};

use anyhow::Result;

pub type Color = [f32; 4];

pub const BACKGROUND: Color = [0.075, 0.082, 0.094, 0.90];
pub const BORDER: Color = [1.0, 1.0, 1.0, 0.10];
pub const TEXT: Color = [0.93, 0.93, 0.92, 1.0];
pub const MUTED: Color = [0.62, 0.64, 0.67, 1.0];

/// One run of text. `size` is in pixels.
#[derive(Debug, Clone)]
pub struct Text {
    pub text: String,
    pub size: f32,
    pub weight: i32,
    pub color: Color,
}

/// A picture, ready to draw. Pixels are premultiplied BGRA.
#[derive(Debug, PartialEq, Eq)]
pub struct Art {
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<u8>,
}

impl Painter {
    /// Shortens text until it is at most `width` pixels wide.
    pub fn fit(&self, mut text: Text, width: f32) -> Result<Text> {
        if self.measure(&text)? <= width {
            return Ok(text);
        }
        let mut kept = std::mem::take(&mut text.text);
        while kept.pop().is_some() {
            text.text = format!("{}…", kept.trim_end_matches([' ', ',']));
            if self.measure(&text)? <= width {
                break;
            }
        }
        Ok(text)
    }

    /// Draws one line centred on `middle`.
    pub fn centered(&self, text: &Text, middle: f32, top: f32, bottom: f32) -> Result<()> {
        self.text(text, middle - self.measure(text)? / 2.0, top, bottom)
    }
}

/// A picture for looking at panels without the game, saved as `target/preview/<name>.bmp`.
#[cfg(test)]
pub struct Picture {
    width: i32,
    height: i32,
    pixels: Vec<u8>,
}

#[cfg(test)]
impl Picture {
    /// Starts with a wood-like background.
    pub fn new(width: i32, height: i32) -> Self {
        Self {
            width,
            height,
            pixels: [0x3A, 0x5A, 0x7C].repeat((width * height) as usize),
        }
    }

    pub fn add(&mut self, bitmap: &Bitmap, left: i32, top: i32) {
        for y in 0..bitmap.height.min(self.height - top) {
            for x in 0..bitmap.width.min(self.width - left) {
                let source = ((y * bitmap.width + x) * 4) as usize;
                let target = (((top + y) * self.width + x + left) * 3) as usize;
                let pixel = &bitmap.pixels()[source..source + 4];
                for channel in 0..3 {
                    let below =
                        u32::from(self.pixels[target + channel]) * (255 - u32::from(pixel[3]));
                    self.pixels[target + channel] = (u32::from(pixel[channel]) + below / 255) as u8;
                }
            }
        }
    }

    pub fn save(&self, name: &str) {
        // Rows are padded to a multiple of four bytes.
        let row = self.width as usize * 3;
        let padding = [0; 3];
        let mut file = b"BM".to_vec();
        let size = (row.next_multiple_of(4) * self.height as usize) as u32;
        let (width, height) = (self.width as u32, (-self.height) as u32);
        let header = [
            54 + size,
            0,
            54,
            40,
            width,
            height,
            0x18_0001,
            0,
            0,
            0,
            0,
            0,
            0,
        ];
        file.extend(header.iter().flat_map(|value| value.to_le_bytes()));
        for line in self.pixels.chunks(row) {
            file.extend(line);
            file.extend(&padding[..row.next_multiple_of(4) - row]);
        }
        let folder = concat!(env!("CARGO_MANIFEST_DIR"), "/../../target/preview");
        std::fs::create_dir_all(folder).unwrap();
        std::fs::write(format!("{folder}/{name}.bmp"), file).unwrap();
    }
}

/// Drawing must not hold on to memory: an hour of play redraws thousands of times.
///
/// Single readings vary by more than a megabyte, so this compares the lowest of several. A leak
/// raises the lowest reading too. The system first fills its own caches, for each text size, so
/// draw at one size like the app does. A single bitmap lost per redraw would be ten times above the
/// limit.
#[cfg(test)]
pub fn assert_no_leak(mut draw: impl FnMut(u32)) {
    use crate::os::canvas as os;
    let mut lowest = |rounds: std::ops::Range<u32>| {
        rounds
            .map(|round| {
                (0..100).for_each(|number| draw(round * 100 + number));
                os::private_bytes()
            })
            .min()
            .unwrap()
    };
    lowest(0..5);
    let (before, handles) = (lowest(5..10), os::handles());
    let after = lowest(10..20);
    println!("private bytes: {before} -> {after}");
    assert!(after < before + 2_000_000, "{before} -> {after}");
    // Windows allows 10,000 of these per program.
    assert!(os::handles() < handles + 20);
}
