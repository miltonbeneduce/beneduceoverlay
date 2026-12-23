//! Software drawing into a transparent bitmap. No GPU driver is loaded, which keeps memory low.

use anyhow::Result;
use bo_core::layout::Rect;
use windows::{
    Win32::{
        Foundation::RECT,
        Graphics::{
            Direct2D::{
                Common::{
                    D2D_RECT_F, D2D_SIZE_U, D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_COLOR_F,
                    D2D1_FIGURE_BEGIN_HOLLOW, D2D1_FIGURE_END_CLOSED, D2D1_PIXEL_FORMAT,
                },
                D2D1_BITMAP_INTERPOLATION_MODE_LINEAR, D2D1_BITMAP_PROPERTIES,
                D2D1_DRAW_TEXT_OPTIONS_CLIP, D2D1_FACTORY_TYPE_SINGLE_THREADED,
                D2D1_QUADRATIC_BEZIER_SEGMENT, D2D1_RENDER_TARGET_PROPERTIES,
                D2D1_RENDER_TARGET_TYPE_SOFTWARE, D2D1_ROUNDED_RECT,
                D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE, D2D1CreateFactory, ID2D1DCRenderTarget,
                ID2D1Factory, ID2D1SolidColorBrush,
            },
            DirectWrite::{
                DWRITE_FACTORY_TYPE_SHARED, DWRITE_FONT_STRETCH_NORMAL, DWRITE_FONT_STYLE_NORMAL,
                DWRITE_FONT_WEIGHT, DWRITE_MEASURING_MODE_NATURAL,
                DWRITE_PARAGRAPH_ALIGNMENT_CENTER, DWRITE_PARAGRAPH_ALIGNMENT_NEAR,
                DWRITE_TEXT_METRICS, DWRITE_WORD_WRAPPING_NO_WRAP, DWRITE_WORD_WRAPPING_WRAP,
                DWriteCreateFactory, IDWriteFactory, IDWriteTextFormat,
            },
            Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM,
            Gdi::{
                BITMAPINFO, BITMAPINFOHEADER, CreateCompatibleDC, CreateDIBSection, DIB_RGB_COLORS,
                DeleteDC, DeleteObject, HBITMAP, HDC, HGDIOBJ, SelectObject,
            },
        },
    },
    core::w,
};
use windows_numerics::Vector2;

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

pub struct Painter {
    target: ID2D1DCRenderTarget,
    write: IDWriteFactory,
    factory: ID2D1Factory,
}

/// A bitmap that both GDI and Direct2D can use. Pixels are premultiplied BGRA.
pub struct Bitmap {
    pub dc: HDC,
    handle: HBITMAP,
    previous: HGDIOBJ,
    pub width: i32,
    pub height: i32,
    bits: *mut u8,
}

impl Bitmap {
    pub fn new(width: i32, height: i32) -> Result<Self> {
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: width,
                biHeight: -height, // Negative means top-down rows.
                biPlanes: 1,
                biBitCount: 32,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut bits = std::ptr::null_mut();
        // SAFETY: `info` describes a valid 32-bit bitmap, and both handles are owned by `Self`.
        unsafe {
            let handle = CreateDIBSection(None, &info, DIB_RGB_COLORS, &mut bits, None, 0)?;
            let dc = CreateCompatibleDC(None);
            let previous = SelectObject(dc, handle.into());
            Ok(Self {
                dc,
                handle,
                previous,
                width,
                height,
                bits: bits.cast(),
            })
        }
    }

    pub fn pixels(&self) -> &[u8] {
        // SAFETY: the DIB section holds width * height 4-byte pixels and lives as long as `self`.
        unsafe {
            let _ = windows::Win32::Graphics::Gdi::GdiFlush();
            std::slice::from_raw_parts(self.bits, (self.width * self.height * 4) as usize)
        }
    }
}

impl Drop for Bitmap {
    fn drop(&mut self) {
        // SAFETY: the handles were created in `new` and are released once.
        unsafe {
            SelectObject(self.dc, self.previous);
            let _ = DeleteDC(self.dc);
            let _ = DeleteObject(self.handle.into());
        }
    }
}

impl Painter {
    pub fn new() -> Result<Self> {
        let properties = D2D1_RENDER_TARGET_PROPERTIES {
            r#type: D2D1_RENDER_TARGET_TYPE_SOFTWARE,
            pixelFormat: D2D1_PIXEL_FORMAT {
                format: DXGI_FORMAT_B8G8R8A8_UNORM,
                alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
            },
            dpiX: 96.0,
            dpiY: 96.0,
            ..Default::default()
        };
        // SAFETY: plain COM object creation; the results are reference counted.
        unsafe {
            let factory: ID2D1Factory = D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?;
            let target = factory.CreateDCRenderTarget(&properties)?;
            target.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
            Ok(Self {
                target,
                write: DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?,
                factory,
            })
        }
    }

    /// Height of text that wraps at `width`.
    pub fn height(&self, text: &Text, width: f32) -> Result<f32> {
        let utf16: Vec<u16> = text.text.encode_utf16().collect();
        let mut metrics = DWRITE_TEXT_METRICS::default();
        // SAFETY: `metrics` outlives the call that fills it.
        unsafe {
            self.write
                .CreateTextLayout(&utf16, &self.wrapping(text)?, width, f32::MAX)?
                .GetMetrics(&mut metrics)?;
        }
        Ok(metrics.height)
    }

    /// Draws text that wraps at the right edge, starting at the top.
    /// `area` is left, top, right and bottom.
    pub fn paragraph(&self, text: &Text, area: [f32; 4]) -> Result<()> {
        let utf16: Vec<u16> = text.text.encode_utf16().collect();
        let [left, top, right, bottom] = area;
        let rect = D2D_RECT_F {
            left,
            top,
            right,
            bottom,
        };
        // SAFETY: called between BeginDraw and EndDraw with valid pointers.
        unsafe {
            self.target.DrawText(
                &utf16,
                &self.wrapping(text)?,
                &rect,
                &self.brush(text.color)?,
                D2D1_DRAW_TEXT_OPTIONS_CLIP,
                DWRITE_MEASURING_MODE_NATURAL,
            );
        }
        Ok(())
    }

    /// Draws a picture with its top left corner at `left`, `top`.
    pub fn picture(&self, art: &Art, left: f32, top: f32) -> Result<()> {
        let size = D2D_SIZE_U {
            width: art.width,
            height: art.height,
        };
        let properties = D2D1_BITMAP_PROPERTIES {
            pixelFormat: D2D1_PIXEL_FORMAT {
                format: DXGI_FORMAT_B8G8R8A8_UNORM,
                alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
            },
            dpiX: 96.0,
            dpiY: 96.0,
        };
        anyhow::ensure!(art.pixels.len() == (art.width * art.height * 4) as usize);
        let rect = D2D_RECT_F {
            left,
            top,
            right: left + art.width as f32,
            bottom: top + art.height as f32,
        };
        // SAFETY: the pixels match the given size, and this runs between BeginDraw and EndDraw.
        unsafe {
            let bitmap = self.target.CreateBitmap(
                size,
                Some(art.pixels.as_ptr().cast()),
                art.width * 4,
                &properties,
            )?;
            self.target.DrawBitmap(
                &bitmap,
                Some(&rect),
                1.0,
                D2D1_BITMAP_INTERPOLATION_MODE_LINEAR,
                None,
            );
        }
        Ok(())
    }

    fn wrapping(&self, text: &Text) -> Result<IDWriteTextFormat> {
        let format = self.format(text)?;
        // SAFETY: plain setters on a valid object.
        unsafe {
            format.SetWordWrapping(DWRITE_WORD_WRAPPING_WRAP)?;
            format.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_NEAR)?;
        }
        Ok(format)
    }

    fn format(&self, text: &Text) -> Result<IDWriteTextFormat> {
        // SAFETY: all arguments are valid for the duration of the calls.
        unsafe {
            let format = self.write.CreateTextFormat(
                w!("Segoe UI"),
                None,
                DWRITE_FONT_WEIGHT(text.weight),
                DWRITE_FONT_STYLE_NORMAL,
                DWRITE_FONT_STRETCH_NORMAL,
                text.size,
                w!("en-us"),
            )?;
            format.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP)?;
            format.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER)?;
            Ok(format)
        }
    }

    /// Width of one line of text in pixels.
    pub fn measure(&self, text: &Text) -> Result<f32> {
        let utf16: Vec<u16> = text.text.encode_utf16().collect();
        let mut metrics = DWRITE_TEXT_METRICS::default();
        // SAFETY: `metrics` outlives the call that fills it.
        unsafe {
            self.write
                .CreateTextLayout(&utf16, &self.format(text)?, f32::MAX, f32::MAX)?
                .GetMetrics(&mut metrics)?;
        }
        Ok(metrics.widthIncludingTrailingWhitespace)
    }

    /// Clears `bitmap` to transparent and runs `draw` on it.
    pub fn paint(&self, bitmap: &Bitmap, draw: impl FnOnce(&Self) -> Result<()>) -> Result<()> {
        let area = RECT {
            left: 0,
            top: 0,
            right: bitmap.width,
            bottom: bitmap.height,
        };
        // SAFETY: `bitmap.dc` holds a compatible bitmap, and BeginDraw is always paired with EndDraw.
        unsafe {
            self.target.BindDC(bitmap.dc, &area)?;
            self.target.BeginDraw();
            self.target.Clear(Some(&color([0.0; 4])));
            let drawn = draw(self);
            self.target.EndDraw(None, None)?;
            drawn
        }
    }

    fn brush(&self, value: Color) -> Result<ID2D1SolidColorBrush> {
        // SAFETY: the colour pointer is valid for the call.
        Ok(unsafe { self.target.CreateSolidColorBrush(&color(value), None)? })
    }

    pub fn panel(&self, area: Rect, radius: f32) -> Result<()> {
        let shape = |inset: f32| D2D1_ROUNDED_RECT {
            rect: D2D_RECT_F {
                left: area.x as f32 + inset,
                top: area.y as f32 + inset,
                right: (area.x + area.width) as f32 - inset,
                bottom: (area.y + area.height) as f32 - inset,
            },
            radiusX: radius,
            radiusY: radius,
        };
        // SAFETY: called between BeginDraw and EndDraw with valid pointers.
        unsafe {
            self.target
                .FillRoundedRectangle(&shape(0.0), &self.brush(BACKGROUND)?);
            self.target
                .DrawRoundedRectangle(&shape(0.5), &self.brush(BORDER)?, 1.0, None);
        }
        Ok(())
    }

    /// Fills a rectangle with rounded corners.
    pub fn round(&self, area: [f32; 4], radius: f32, value: Color) -> Result<()> {
        let [left, top, right, bottom] = area;
        let shape = D2D1_ROUNDED_RECT {
            rect: D2D_RECT_F {
                left,
                top,
                right,
                bottom,
            },
            radiusX: radius,
            radiusY: radius,
        };
        // SAFETY: called between BeginDraw and EndDraw with valid pointers.
        unsafe {
            self.target
                .FillRoundedRectangle(&shape, &self.brush(value)?)
        };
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
        // SAFETY: called between BeginDraw and EndDraw; the sink is closed before the path is used.
        unsafe {
            let path = self.factory.CreatePathGeometry()?;
            let sink = path.Open()?;
            for (index, &corner) in corners.iter().enumerate() {
                let before = towards(corners[(index + count - 1) % count], corner);
                if index == 0 {
                    sink.BeginFigure(before, D2D1_FIGURE_BEGIN_HOLLOW);
                } else {
                    sink.AddLine(before);
                }
                sink.AddQuadraticBezier(&D2D1_QUADRATIC_BEZIER_SEGMENT {
                    point1: point(corner),
                    point2: towards(corners[(index + 1) % count], corner),
                });
            }
            sink.EndFigure(D2D1_FIGURE_END_CLOSED);
            sink.Close()?;
            self.target
                .DrawGeometry(&path, &self.brush(value)?, width, None);
        }
        Ok(())
    }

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

    pub fn fill(&self, left: f32, top: f32, right: f32, bottom: f32, value: Color) -> Result<()> {
        let rect = D2D_RECT_F {
            left,
            top,
            right,
            bottom,
        };
        // SAFETY: called between BeginDraw and EndDraw with valid pointers.
        unsafe { self.target.FillRectangle(&rect, &self.brush(value)?) };
        Ok(())
    }

    /// Draws one line, vertically centred between `top` and `bottom`.
    pub fn text(&self, text: &Text, left: f32, top: f32, bottom: f32) -> Result<()> {
        let utf16: Vec<u16> = text.text.encode_utf16().collect();
        let rect = D2D_RECT_F {
            left,
            top,
            right: left + 4096.0,
            bottom,
        };
        // SAFETY: called between BeginDraw and EndDraw with valid pointers.
        unsafe {
            self.target.DrawText(
                &utf16,
                &self.format(text)?,
                &rect,
                &self.brush(text.color)?,
                D2D1_DRAW_TEXT_OPTIONS_CLIP,
                DWRITE_MEASURING_MODE_NATURAL,
            );
        }
        Ok(())
    }
}

fn point((x, y): (f32, f32)) -> Vector2 {
    Vector2 { x, y }
}

fn color([r, g, b, a]: Color) -> D2D1_COLOR_F {
    D2D1_COLOR_F { r, g, b, a }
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
/// raises the lowest reading too. Direct2D first fills its own caches, for each text size, so
/// draw at one size like the app does. A single bitmap lost per redraw would be ten times above the
/// limit.
#[cfg(test)]
pub fn assert_no_leak(mut draw: impl FnMut(u32)) {
    let mut lowest = |rounds: std::ops::Range<u32>| {
        rounds
            .map(|round| {
                (0..100).for_each(|number| draw(round * 100 + number));
                private_bytes()
            })
            .min()
            .unwrap()
    };
    lowest(0..5);
    let (before, handles) = (lowest(5..10), gdi_objects());
    let after = lowest(10..20);
    println!("private bytes: {before} -> {after}");
    assert!(after < before + 2_000_000, "{before} -> {after}");
    // Windows allows 10,000 of these per program.
    assert!(gdi_objects() < handles + 20);
}

#[cfg(test)]
fn private_bytes() -> usize {
    use windows::Win32::System::{
        ProcessStatus::{GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS},
        Threading::GetCurrentProcess,
    };
    let mut info = PROCESS_MEMORY_COUNTERS::default();
    // SAFETY: `info` is valid and its size is passed along.
    unsafe {
        GetProcessMemoryInfo(GetCurrentProcess(), &mut info, size_of_val(&info) as u32).unwrap();
    }
    info.PagefileUsage
}

#[cfg(test)]
fn gdi_objects() -> u32 {
    use windows::Win32::System::Threading::{GR_GDIOBJECTS, GetCurrentProcess, GetGuiResources};
    // SAFETY: only queries this process.
    unsafe { GetGuiResources(GetCurrentProcess(), GR_GDIOBJECTS) }
}
