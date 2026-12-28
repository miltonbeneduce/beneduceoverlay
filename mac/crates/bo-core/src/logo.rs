//! The sign of this program, in any size and colour.

/// Three square masks of [`SIZE`] pixels: the shape, the lines on it, and the lines of a simpler
/// version for small icons.
static MASKS: &[u8; 3 * SIZE * SIZE] = include_bytes!("../assets/logo.bin");
const SIZE: usize = 128;
/// Below this many pixels, the ring around the letters is only a blur.
const SIMPLE_BELOW: usize = 30;
/// The same as the background of the panels.
const DARK: [f32; 3] = [0.075, 0.082, 0.094];

/// Red, green, blue and alpha of every pixel, from top to bottom. Not premultiplied.
pub fn draw(size: usize, accent: [f32; 3]) -> Vec<[u8; 4]> {
    let (shape, lines) = MASKS.split_at(SIZE * SIZE);
    let (full, simple) = lines.split_at(SIZE * SIZE);
    let lines = if size < SIMPLE_BELOW { simple } else { full };
    let step = SIZE as f32 / size as f32;
    let mut pixels = Vec::with_capacity(size * size);
    for (y, x) in (0..size).flat_map(|y| (0..size).map(move |x| (y, x))) {
        let (left, top) = (x as f32 * step, y as f32 * step);
        let alpha = average(shape, left, top, step);
        let line = (average(lines, left, top, step) / alpha.max(0.001)).min(1.0);
        let color = |channel: usize| DARK[channel] + (accent[channel] - DARK[channel]) * line;
        pixels.push([color(0), color(1), color(2), alpha].map(|part| (part * 255.0).round() as u8));
    }
    pixels
}

/// Average from 0 to 1 of a square area of a mask.
fn average(mask: &[u8], left: f32, top: f32, side: f32) -> f32 {
    // How much of each row or column lies inside the area.
    let parts = |from: f32| {
        let last = ((from + side).ceil() as usize).min(SIZE);
        (from as usize..last).map(move |index| {
            let start = index as f32;
            (index, (from + side).min(start + 1.0) - from.max(start))
        })
    };
    let (mut sum, mut area) = (0.0, 0.0);
    for (y, high) in parts(top) {
        for (x, wide) in parts(left) {
            sum += f32::from(mask[y * SIZE + x]) * high * wide;
            area += high * wide;
        }
    }
    sum / area / 255.0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn is_clear_outside_and_uses_the_accent_inside() {
        for size in [16, 20, 32, 48, 64, 200] {
            let pixels = draw(size, [1.0, 0.0, 0.0]);
            assert_eq!(pixels.len(), size * size);
            assert_eq!(pixels[0][3], 0, "{size}");
            let solid = pixels.iter().filter(|pixel| pixel[3] == 255);
            let share = solid.clone().count() as f32 / pixels.len() as f32;
            assert!((0.3..0.7).contains(&share), "{size}: {share}");
            assert!(solid.clone().any(|pixel| pixel[0] > 200 && pixel[1] < 20));
            assert!(solid.clone().any(|pixel| pixel[0] < 60));
        }
    }
}
