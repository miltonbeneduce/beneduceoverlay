//! Reads and writes PNG files.

use crate::{
    canvas::{Art, Bitmap},
    pictures::RATIO,
};
use anyhow::{Context, Result};
use bo_data::store::PICTURE_AREA;
use std::path::Path;
use windows::{
    Win32::{
        Foundation::GENERIC_WRITE,
        Graphics::Imaging::{
            CLSID_WICImagingFactory, GUID_ContainerFormatPng, GUID_WICPixelFormat32bppBGRA,
            GUID_WICPixelFormat32bppPBGRA, IWICImagingFactory, WICBitmapDitherTypeNone,
            WICBitmapEncoderNoCache, WICBitmapInterpolationModeFant, WICBitmapPaletteTypeCustom,
            WICDecodeMetadataCacheOnDemand, WICRect,
        },
        System::Com::{
            CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx,
        },
    },
    core::HSTRING,
};

fn factory() -> Result<IWICImagingFactory> {
    // SAFETY: COM stays initialised for this thread, which outlives the factory. Doing it twice on
    // a thread is allowed.
    unsafe {
        CoInitializeEx(None, COINIT_MULTITHREADED).ok()?;
        Ok(CoCreateInstance(
            &CLSID_WICImagingFactory,
            None,
            CLSCTX_INPROC_SERVER,
        )?)
    }
}

/// Writes an opaque bitmap to a PNG file.
pub fn save(bitmap: &Bitmap, file: &Path) -> Result<()> {
    let factory = factory()?;
    let (width, height) = (bitmap.width as u32, bitmap.height as u32);
    // SAFETY: the pixels match the given size, and every object outlives its use.
    unsafe {
        let stream = factory.CreateStream()?;
        stream.InitializeFromFilename(&HSTRING::from(file.as_os_str()), GENERIC_WRITE.0)?;
        let encoder = factory.CreateEncoder(&GUID_ContainerFormatPng, std::ptr::null())?;
        encoder.Initialize(&stream, WICBitmapEncoderNoCache)?;
        let mut frame = None;
        encoder.CreateNewFrame(&mut frame, std::ptr::null_mut())?;
        let frame = frame.context("no frame")?;
        frame.Initialize(None)?;
        frame.SetSize(width, height)?;
        let mut format = GUID_WICPixelFormat32bppBGRA;
        frame.SetPixelFormat(&mut format)?;
        frame.WritePixels(height, width * 4, bitmap.pixels())?;
        frame.Commit()?;
        encoder.Commit()?;
    }
    Ok(())
}

/// Reads PNG files.
pub struct Decoder(IWICImagingFactory);

impl Decoder {
    pub fn new() -> Result<Self> {
        factory().map(Self)
    }

    /// Turns the picture of a card into one that is `width` pixels wide, without the empty border.
    pub fn decode(&self, file: &[u8], width: u32) -> Result<Art> {
        decode(&self.0, file, width)
    }
}

fn decode(factory: &IWICImagingFactory, file: &[u8], width: u32) -> Result<Art> {
    let height = (width as f32 * RATIO).round() as u32;
    let mut pixels = vec![0; (width * height * 4) as usize];
    // SAFETY: `file` and `pixels` outlive every object that uses them.
    unsafe {
        let stream = factory.CreateStream()?;
        stream.InitializeFromMemory(file)?;
        let frame = factory
            .CreateDecoderFromStream(&stream, std::ptr::null(), WICDecodeMetadataCacheOnDemand)?
            .GetFrame(0)?;
        let (mut full_width, mut full_height) = (0, 0);
        frame.GetSize(&mut full_width, &mut full_height)?;
        let converter = factory.CreateFormatConverter()?;
        converter.Initialize(
            &frame,
            &GUID_WICPixelFormat32bppPBGRA,
            WICBitmapDitherTypeNone,
            None,
            0.0,
            WICBitmapPaletteTypeCustom,
        )?;
        let [left, top, wide, high] = PICTURE_AREA;
        let x = |units: u32| (full_width * units / 256) as i32;
        let y = |units: u32| (full_height * units / 388) as i32;
        let clipper = factory.CreateBitmapClipper()?;
        clipper.Initialize(
            &converter,
            &WICRect {
                X: x(left),
                Y: y(top),
                Width: x(wide),
                Height: y(high),
            },
        )?;
        let scaler = factory.CreateBitmapScaler()?;
        scaler.Initialize(&clipper, width, height, WICBitmapInterpolationModeFant)?;
        scaler.CopyPixels(std::ptr::null(), width * 4, &mut pixels)?;
    }
    Ok(Art {
        width,
        height,
        pixels,
    })
}
