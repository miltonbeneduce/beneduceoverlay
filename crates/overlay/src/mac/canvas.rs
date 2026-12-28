//! Drawing into a transparent bitmap with Core Graphics and Core Text.
//!
//! Positions count from the top left corner, like everywhere in this program.

use crate::canvas::{Art, BACKGROUND, BORDER, Color, Text};
use anyhow::{Context, Result};
use bo_core::layout::Rect;
use objc2::rc::autoreleasepool;
use objc2_core_foundation::{
    CFAttributedString, CFBoolean, CFData, CFDictionary, CFRange, CFRetained, CFString, CFType,
    CGAffineTransform, CGPoint, CGRect, CGSize,
};
use objc2_core_graphics::{
    CGBitmapContextCreate, CGBitmapContextCreateImage, CGBitmapContextGetData, CGBitmapInfo,
    CGColorRenderingIntent, CGColorSpace, CGContext, CGDataProvider, CGImage, CGImageAlphaInfo,
    CGImageByteOrderInfo, CGMutablePath, CGPath, kCGColorSpaceSRGB,
};
use objc2_core_text::{
    CTFont, CTFontDescriptor, CTFontManagerCreateFontDescriptorFromData, CTLine, CTTypesetter,
    kCTFontAttributeName, kCTForegroundColorFromContextAttributeName,
};
use std::cell::RefCell;

/// The panels were laid out for Segoe UI on Windows. With its line height and its height above the
/// baseline, every line sits at the same place here.
const LINE_HEIGHT: f32 = 1.33;
const ASCENT: f32 = 1.079;

/// Premultiplied blue, green, red and alpha.
const PIXELS: CGBitmapInfo =
    CGBitmapInfo(CGImageAlphaInfo::PremultipliedFirst.0 | CGImageByteOrderInfo::Order32Little.0);

#[derive(Default)]
pub struct Painter {
    /// What is drawn on, while [`Painter::paint`] runs.
    target: RefCell<Option<CFRetained<CGContext>>>,
}

/// Pixels are premultiplied BGRA.
pub struct Bitmap {
    context: CFRetained<CGContext>,
    pub width: i32,
    pub height: i32,
}

fn colors() -> Result<CFRetained<CGColorSpace>> {
    // SAFETY: a constant of the system.
    CGColorSpace::with_name(Some(unsafe { kCGColorSpaceSRGB })).context("no colours")
}

impl Bitmap {
    pub fn new(width: i32, height: i32) -> Result<Self> {
        let [columns, rows] = [width, height].map(|side| usize::try_from(side).unwrap_or(0));
        // SAFETY: without a buffer of ours, the context makes and owns one.
        let context = unsafe {
            CGBitmapContextCreate(
                std::ptr::null_mut(),
                columns,
                rows,
                8,
                columns * 4,
                Some(&*colors()?),
                PIXELS.0,
            )
        };
        Ok(Self {
            context: context.with_context(|| format!("no bitmap of {width}x{height}"))?,
            width,
            height,
        })
    }

    pub fn pixels(&self) -> &[u8] {
        CGContext::flush(Some(&self.context));
        let data = CGBitmapContextGetData(Some(&self.context)).cast::<u8>();
        // SAFETY: the context owns this many bytes, because the length of a row was given.
        unsafe { std::slice::from_raw_parts(data, (self.width * self.height * 4) as usize) }
    }

    /// A copy for showing.
    pub fn image(&self) -> Result<CFRetained<CGImage>> {
        CGBitmapContextCreateImage(Some(&self.context)).context("no picture of a bitmap")
    }
}

/// Selawik by Microsoft, whose letters are as wide as those of Segoe UI: normal, semibold and bold.
const FONTS: [&[u8]; 3] = [
    include_bytes!("../../../../assets/selawik/selawk.ttf"),
    include_bytes!("../../../../assets/selawik/selawksb.ttf"),
    include_bytes!("../../../../assets/selawik/selawkb.ttf"),
];

thread_local! {
    static DESCRIPTORS: [Option<CFRetained<CTFontDescriptor>>; 3] = FONTS.map(|file| {
        // SAFETY: valid data.
        unsafe { CTFontManagerCreateFontDescriptorFromData(&CFData::from_bytes(file)) }
    });
}

fn font(text: &Text) -> Result<CFRetained<CTFont>> {
    let index = match text.weight {
        ..550 => 0,
        550..650 => 1,
        _ => 2,
    };
    DESCRIPTORS.with(|fonts| {
        let font = fonts[index].as_deref().context("no font")?;
        // SAFETY: no transform is given.
        Ok(unsafe { CTFont::with_font_descriptor(font, text.size.into(), std::ptr::null()) })
    })
}

fn attributed(text: &Text) -> Result<CFRetained<CFAttributedString>> {
    let font = font(text)?;
    // SAFETY: the keys are constants.
    let attributes = unsafe {
        let font: &CFType = &font;
        CFDictionary::<CFString, CFType>::from_slices(
            &[
                kCTFontAttributeName,
                kCTForegroundColorFromContextAttributeName,
            ],
            &[font, CFBoolean::new(true)],
        )
    };
    let string = CFString::from_str(&text.text);
    // SAFETY: the attributes have the types that belong to their keys.
    unsafe { CFAttributedString::new(None, Some(&string), Some(attributes.as_opaque())) }
        .context("no text")
}

fn line_of(text: &Text) -> Result<CFRetained<CTLine>> {
    // SAFETY: a valid string.
    Ok(unsafe { CTLine::with_attributed_string(&*attributed(text)?) })
}

/// The lines of a text that wraps at `width`.
fn wrapped(text: &Text, width: f32) -> Result<Vec<CFRetained<CTLine>>> {
    let string = attributed(text)?;
    let length = string.length();
    let mut lines = Vec::new();
    let mut start = 0;
    // SAFETY: every range lies inside the string.
    unsafe {
        let typesetter = CTTypesetter::with_attributed_string(&string);
        while start < length {
            let count = typesetter
                .suggest_line_break(start, f64::from(width))
                .clamp(1, length - start);
            lines.push(typesetter.line(CFRange {
                location: start,
                length: count,
            }));
            start += count;
        }
    }
    Ok(lines)
}

fn rect([left, top, right, bottom]: [f32; 4]) -> CGRect {
    CGRect {
        origin: point((left, top)),
        size: CGSize {
            width: f64::from((right - left).max(0.0)),
            height: f64::from((bottom - top).max(0.0)),
        },
    }
}

fn point((x, y): (f32, f32)) -> CGPoint {
    CGPoint {
        x: x.into(),
        y: y.into(),
    }
}

fn rounded(area: [f32; 4], radius: f32) -> CFRetained<CGPath> {
    let area = rect(area);
    // Core Graphics ends the program if the corners do not fit.
    let radius = f64::from(radius)
        .min(area.size.width / 2.0)
        .min(area.size.height / 2.0);
    // SAFETY: no transform is given.
    unsafe { CGPath::with_rounded_rect(area, radius, radius, std::ptr::null()) }
}

impl Painter {
    pub fn new() -> Result<Self> {
        Ok(Self::default())
    }

    fn target(&self) -> Result<CFRetained<CGContext>> {
        let target = self.target.borrow();
        target.clone().context("drawing outside of paint")
    }

    /// Clears `bitmap` to transparent and runs `draw` on it.
    pub fn paint(&self, bitmap: &Bitmap, draw: impl FnOnce(&Self) -> Result<()>) -> Result<()> {
        let context = &bitmap.context;
        let whole = [0.0, 0.0, bitmap.width as f32, bitmap.height as f32];
        autoreleasepool(|_| {
            CGContext::save_g_state(Some(context));
            CGContext::clear_rect(Some(context), rect(whole));
            // Core Graphics counts from the bottom.
            CGContext::translate_ctm(Some(context), 0.0, f64::from(bitmap.height));
            CGContext::scale_ctm(Some(context), 1.0, -1.0);
            CGContext::set_should_smooth_fonts(Some(context), false);
            *self.target.borrow_mut() = Some(context.clone());
            let drawn = draw(self);
            *self.target.borrow_mut() = None;
            CGContext::restore_g_state(Some(context));
            drawn
        })
    }

    fn color(context: &CGContext, [r, g, b, a]: Color) {
        let [r, g, b, a] = [r, g, b, a].map(f64::from);
        CGContext::set_rgb_fill_color(Some(context), r, g, b, a);
        CGContext::set_rgb_stroke_color(Some(context), r, g, b, a);
    }

    /// Height of text that wraps at `width`.
    pub fn height(&self, text: &Text, width: f32) -> Result<f32> {
        autoreleasepool(|_| {
            // Empty text is as high as one line.
            let lines = wrapped(text, width)?.len().max(1);
            Ok(lines as f32 * text.size * LINE_HEIGHT)
        })
    }

    /// Width of one line of text in pixels.
    pub fn measure(&self, text: &Text) -> Result<f32> {
        use std::ptr::null_mut;
        autoreleasepool(|_| {
            // SAFETY: the heights are not wanted.
            let width =
                unsafe { line_of(text)?.typographic_bounds(null_mut(), null_mut(), null_mut()) };
            Ok(width as f32)
        })
    }

    /// Draws text that wraps at the right edge, starting at the top.
    /// `area` is left, top, right and bottom.
    pub fn paragraph(&self, text: &Text, area: [f32; 4]) -> Result<()> {
        let [left, top, right, _] = area;
        let lines = wrapped(text, right - left)?;
        self.lines(&lines, text, left, top, area)
    }

    /// Draws one line, vertically centred between `top` and `bottom`.
    pub fn text(&self, text: &Text, left: f32, top: f32, bottom: f32) -> Result<()> {
        let start = (top + bottom - text.size * LINE_HEIGHT) / 2.0;
        let area = [left, top, left + 4096.0, bottom];
        self.lines(&[line_of(text)?], text, left, start, area)
    }

    fn lines(
        &self,
        lines: &[CFRetained<CTLine>],
        text: &Text,
        left: f32,
        top: f32,
        clip: [f32; 4],
    ) -> Result<()> {
        let context = self.target()?;
        CGContext::save_g_state(Some(&context));
        CGContext::clip_to_rect(Some(&context), rect(clip));
        Self::color(&context, text.color);
        // Letters would stand on their heads otherwise.
        let upright = CGAffineTransform {
            a: 1.0,
            b: 0.0,
            c: 0.0,
            d: -1.0,
            tx: 0.0,
            ty: 0.0,
        };
        CGContext::set_text_matrix(Some(&context), upright);
        for (index, line) in lines.iter().enumerate() {
            let baseline = top + (index as f32 * LINE_HEIGHT + ASCENT) * text.size;
            CGContext::set_text_position(Some(&context), left.into(), baseline.round().into());
            // SAFETY: line and context are valid.
            unsafe { line.draw(&context) };
        }
        CGContext::restore_g_state(Some(&context));
        Ok(())
    }

    /// Draws a picture with its top left corner at `left`, `top`.
    pub fn picture(&self, art: &Art, left: f32, top: f32) -> Result<()> {
        let context = self.target()?;
        let [width, height] = [art.width, art.height].map(|side| side as usize);
        anyhow::ensure!(art.pixels.len() == width * height * 4);
        let data = CFData::from_bytes(&art.pixels);
        let source = CGDataProvider::with_cf_data(Some(&data)).context("no picture data")?;
        // SAFETY: the data matches the given size.
        let image = unsafe {
            CGImage::new(
                width,
                height,
                8,
                32,
                width * 4,
                Some(&*colors()?),
                PIXELS,
                Some(&source),
                std::ptr::null(),
                true,
                CGColorRenderingIntent::RenderingIntentDefault,
            )
        }
        .context("no picture")?;
        CGContext::save_g_state(Some(&context));
        CGContext::translate_ctm(Some(&context), left.into(), f64::from(top) + height as f64);
        CGContext::scale_ctm(Some(&context), 1.0, -1.0);
        let area = rect([0.0, 0.0, width as f32, height as f32]);
        CGContext::draw_image(Some(&context), area, Some(&image));
        CGContext::restore_g_state(Some(&context));
        Ok(())
    }

    pub fn panel(&self, area: Rect, radius: f32) -> Result<()> {
        let shape = |inset: f32| {
            [
                area.x as f32 + inset,
                area.y as f32 + inset,
                (area.x + area.width) as f32 - inset,
                (area.y + area.height) as f32 - inset,
            ]
        };
        self.round(shape(0.0), radius, BACKGROUND)?;
        self.stroke(&rounded(shape(0.5), radius), 1.0, BORDER)
    }

    /// Fills a rectangle with rounded corners.
    pub fn round(&self, area: [f32; 4], radius: f32, value: Color) -> Result<()> {
        let context = self.target()?;
        Self::color(&context, value);
        CGContext::add_path(Some(&context), Some(&rounded(area, radius)));
        CGContext::fill_path(Some(&context));
        Ok(())
    }

    fn stroke(&self, path: &CGPath, width: f32, value: Color) -> Result<()> {
        let context = self.target()?;
        Self::color(&context, value);
        CGContext::set_line_width(Some(&context), width.into());
        CGContext::add_path(Some(&context), Some(path));
        CGContext::stroke_path(Some(&context));
        Ok(())
    }

    /// Draws a closed line through `corners`, which are rounded. Every side is at least twice
    /// `radius` long.
    pub fn outline(
        &self,
        corners: &[(f32, f32)],
        radius: f32,
        width: f32,
        value: Color,
    ) -> Result<()> {
        // A point `radius` before a corner, on the way from another one.
        let towards = |from: (f32, f32), to: (f32, f32)| {
            let (dx, dy) = (from.0 - to.0, from.1 - to.1);
            let share = radius / dx.hypot(dy).max(radius);
            point((to.0 + dx * share, to.1 + dy * share))
        };
        let count = corners.len();
        let path = CGMutablePath::new();
        let none = std::ptr::null();
        // SAFETY: no transform is given, and a point is there before the first line.
        unsafe {
            for (index, &corner) in corners.iter().enumerate() {
                let before = towards(corners[(index + count - 1) % count], corner);
                if index == 0 {
                    CGMutablePath::move_to_point(Some(&path), none, before.x, before.y);
                } else {
                    CGMutablePath::add_line_to_point(Some(&path), none, before.x, before.y);
                }
                let (bend, after) = (point(corner), towards(corners[(index + 1) % count], corner));
                CGMutablePath::add_quad_curve_to_point(
                    Some(&path),
                    none,
                    bend.x,
                    bend.y,
                    after.x,
                    after.y,
                );
            }
        }
        CGMutablePath::close_subpath(Some(&path));
        self.stroke(&path, width, value)
    }

    pub fn fill(&self, left: f32, top: f32, right: f32, bottom: f32, value: Color) -> Result<()> {
        let context = self.target()?;
        Self::color(&context, value);
        CGContext::fill_rect(Some(&context), rect([left, top, right, bottom]));
        Ok(())
    }
}

/// Memory this program uses, as Activity Monitor shows it.
#[cfg(test)]
pub fn private_bytes() -> usize {
    // SAFETY: the buffer is large enough for this version of the structure.
    unsafe {
        let mut info: libc::rusage_info_v2 = std::mem::zeroed();
        let buffer = (&raw mut info).cast();
        assert_eq!(
            libc::proc_pid_rusage(libc::getpid(), libc::RUSAGE_INFO_V2, buffer),
            0
        );
        info.ri_phys_footprint as usize
    }
}

/// Only Windows limits the number of bitmaps.
#[cfg(test)]
pub fn handles() -> u32 {
    0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_top_left_corner_comes_first() {
        let bitmap = Bitmap::new(4, 3).unwrap();
        let red = Art {
            width: 1,
            height: 2,
            pixels: [[0, 0, 255, 255], [0, 128, 0, 128]].concat(),
        };
        let painter = Painter::new().unwrap();
        painter
            .paint(&bitmap, |painter| {
                painter.fill(0.0, 0.0, 1.0, 1.0, [0.0, 0.0, 1.0, 1.0])?;
                painter.picture(&red, 3.0, 1.0)
            })
            .unwrap();
        let pixel = |x: usize, y: usize| &bitmap.pixels()[(y * 4 + x) * 4..][..4];
        assert_eq!(pixel(0, 0), [255, 0, 0, 255]);
        assert_eq!(pixel(3, 1), [0, 0, 255, 255]);
        assert_eq!(pixel(3, 2), [0, 128, 0, 128]);
        assert_eq!(pixel(1, 1), [0; 4]);
        assert!(painter.fill(0.0, 0.0, 1.0, 1.0, BORDER).is_err());
    }

    #[test]
    fn text_is_upright_and_wraps() {
        let painter = Painter::new().unwrap();
        let text = |text: &str| Text {
            text: text.into(),
            size: 40.0,
            weight: 700,
            color: [1.0; 4],
        };
        let bitmap = Bitmap::new(60, 60).unwrap();
        painter
            .paint(&bitmap, |painter| painter.text(&text("L"), 5.0, 0.0, 60.0))
            .unwrap();
        let ink = |rows: std::ops::Range<usize>| {
            let row = |y: usize| bitmap.pixels()[y * 240..][..240].iter();
            rows.flat_map(row).map(|part| u32::from(*part)).sum::<u32>()
        };
        // The foot of the letter is at the bottom.
        assert!(ink(0..30) > 0 && ink(30..60) > ink(0..30));
        let one = painter.height(&text("word"), 500.0).unwrap();
        let two = painter.height(&text("word word"), 120.0).unwrap();
        assert_eq!(two, one * 2.0);
        let wide = painter.measure(&text("word word")).unwrap();
        assert!(wide > 120.0 && wide < 300.0, "{wide}");
    }

    #[test]
    fn letters_are_as_wide_as_in_the_font_of_windows() {
        let painter = Painter::new().unwrap();
        for (weight, width) in [(400, 1104.0), (600, 1153.0), (700, 1178.0)] {
            let text = Text {
                text: "0".into(),
                size: 2048.0,
                weight,
                color: [1.0; 4],
            };
            let measured = painter.measure(&text).unwrap();
            assert!((measured - width).abs() < 0.5, "{weight}: {measured}");
        }
    }
}
