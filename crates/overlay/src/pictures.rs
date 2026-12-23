//! Loads pictures of cards in the background and keeps only what is on screen.

use crate::canvas::{Art, Bitmap};
use anyhow::{Context, Result};
use bo_data::store::{PICTURE_AREA, Store};
use std::{
    collections::HashMap,
    path::Path,
    sync::{
        Arc, Mutex, PoisonError,
        mpsc::{Receiver, Sender, channel},
    },
    thread,
};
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

/// Height of a card divided by its width, without the empty border around it.
pub const RATIO: f32 = PICTURE_AREA[3] as f32 / PICTURE_AREA[2] as f32;

/// Card id and width in pixels.
pub type Key = (String, u32);
type Ready = Arc<Mutex<HashMap<Key, Arc<Art>>>>;

/// The panels that show pictures.
#[derive(Debug, Clone, Copy)]
pub enum User {
    Comps,
    Opponent,
    Browser,
}

pub struct Pictures {
    /// What each panel wants to show.
    wanted: [Vec<Key>; 3],
    requests: Sender<Vec<Key>>,
    ready: Ready,
}

impl Pictures {
    pub fn new(wake: impl Fn() + Send + 'static) -> Self {
        let (requests, receiver) = channel();
        let ready = Ready::default();
        let shared = ready.clone();
        thread::spawn(move || {
            if let Some(folder) = Store::default_folder()
                && let Err(error) = work(&Store::new(folder), &receiver, &shared, wake)
            {
                eprintln!("card pictures are unavailable: {error:#}");
            }
        });
        Self {
            wanted: Default::default(),
            requests,
            ready,
        }
    }

    /// The pictures of these cards, `None` while one is still loading. All others that `user`
    /// asked for earlier are freed.
    pub fn get(&mut self, user: User, wanted: Vec<Key>) -> Vec<Option<Arc<Art>>> {
        let mut ready = self.ready.lock().unwrap_or_else(PoisonError::into_inner);
        let user = user as usize;
        if self.wanted[user] != wanted {
            self.wanted[user] = wanted;
            ready.retain(|key, _| self.wanted.iter().flatten().any(|wanted| wanted == key));
            // Fails only if the thread is gone; the cards are then shown without pictures.
            let _ = self.requests.send(self.wanted.concat());
        }
        self.wanted[user]
            .iter()
            .map(|key| ready.get(key).cloned())
            .collect()
    }
}

fn work(
    store: &Store,
    requests: &Receiver<Vec<Key>>,
    ready: &Ready,
    wake: impl Fn(),
) -> Result<()> {
    let factory = factory()?;
    let mut next = requests.recv().ok();
    while let Some(wanted) = next.take() {
        for key in wanted {
            // Something else was opened meanwhile.
            next = requests.try_iter().last();
            if next.is_some() {
                break;
            }
            let lock = || ready.lock().unwrap_or_else(PoisonError::into_inner);
            if lock().contains_key(&key) {
                continue;
            }
            match store
                .picture(&key.0)
                .and_then(|file| decode(&factory, &file, key.1))
            {
                Ok(art) => {
                    lock().insert(key, Arc::new(art));
                    wake();
                }
                Err(error) => eprintln!("no picture for {}: {error:#}", key.0),
            }
        }
        if next.is_none() {
            next = requests.recv().ok();
        }
    }
    Ok(())
}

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

/// The pictures of these cards, loaded right now. `None` for each that cannot be loaded.
pub fn load_all<'a>(
    store: &Store,
    cards: impl IntoIterator<Item = &'a str>,
    width: u32,
) -> Result<Vec<Option<Art>>> {
    let factory = factory()?;
    let load = |card| {
        let art = store
            .picture(card)
            .and_then(|file| decode(&factory, &file, width));
        art.inspect_err(|error| eprintln!("no picture for {card}: {error:#}"))
            .ok()
    };
    Ok(cards.into_iter().map(load).collect())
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

/// Turns the picture of a card into one that is `width` pixels wide, without the empty border.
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

#[cfg(test)]
pub fn load(store: &Store, card: &str, width: u32) -> Arc<Art> {
    let mut art = load_all(store, [card], width).unwrap();
    Arc::new(art.remove(0).unwrap())
}
