//! Loads card artwork in the background and keeps only what is on screen.

use crate::canvas::Art;
use anyhow::Result;
use bo_data::store::Store;
use std::{
    collections::HashMap,
    sync::{
        Arc, Mutex, PoisonError,
        mpsc::{Receiver, Sender, channel},
    },
    thread,
};
use windows::Win32::{
    Graphics::Imaging::{
        CLSID_WICImagingFactory, GUID_WICPixelFormat32bppPBGRA, IWICImagingFactory,
        WICBitmapDitherTypeNone, WICBitmapInterpolationModeFant, WICBitmapPaletteTypeCustom,
        WICDecodeMetadataCacheOnDemand, WICRect,
    },
    System::Com::{CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx},
};

/// Card id and size in pixels.
type Key = (String, u32);
type Ready = Arc<Mutex<HashMap<Key, Arc<Art>>>>;

pub struct Pictures {
    wanted: Vec<Key>,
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
            wanted: Vec::new(),
            requests,
            ready,
        }
    }

    /// The pictures of these cards, `None` while one is still loading. All others are freed.
    pub fn get<'a>(
        &mut self,
        cards: impl Iterator<Item = &'a str>,
        size: u32,
    ) -> Vec<Option<Arc<Art>>> {
        let wanted: Vec<Key> = cards.map(|card| (card.to_owned(), size)).collect();
        let mut ready = self.ready.lock().unwrap_or_else(PoisonError::into_inner);
        if self.wanted != wanted {
            ready.retain(|key, _| wanted.contains(key));
            self.wanted = wanted;
            // Fails only if the thread is gone; the cards are then shown without pictures.
            let _ = self.requests.send(self.wanted.clone());
        }
        self.wanted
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
    // SAFETY: COM stays initialised for this thread, which outlives the factory.
    let factory: IWICImagingFactory = unsafe {
        CoInitializeEx(None, COINIT_MULTITHREADED).ok()?;
        CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)?
    };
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

/// Turns an image file into a square picture of `size` pixels.
fn decode(factory: &IWICImagingFactory, file: &[u8], size: u32) -> Result<Art> {
    let mut pixels = vec![0; (size * size * 4) as usize];
    // SAFETY: `file` and `pixels` outlive every object that uses them.
    unsafe {
        let stream = factory.CreateStream()?;
        stream.InitializeFromMemory(file)?;
        let frame = factory
            .CreateDecoderFromStream(&stream, std::ptr::null(), WICDecodeMetadataCacheOnDemand)?
            .GetFrame(0)?;
        // Many pictures have white edges on the left and right, so show the middle part.
        let (mut width, mut height) = (0, 0);
        frame.GetSize(&mut width, &mut height)?;
        let side = width.min(height) * 70 / 100;
        let clipper = factory.CreateBitmapClipper()?;
        clipper.Initialize(
            &frame,
            &WICRect {
                X: ((width - side) / 2) as i32,
                Y: ((height - side) / 3) as i32,
                Width: side as i32,
                Height: side as i32,
            },
        )?;
        let scaler = factory.CreateBitmapScaler()?;
        scaler.Initialize(&clipper, size, size, WICBitmapInterpolationModeFant)?;
        let converter = factory.CreateFormatConverter()?;
        converter.Initialize(
            &scaler,
            &GUID_WICPixelFormat32bppPBGRA,
            WICBitmapDitherTypeNone,
            None,
            0.0,
            WICBitmapPaletteTypeCustom,
        )?;
        converter.CopyPixels(std::ptr::null(), size * 4, &mut pixels)?;
    }
    Ok(Art { size, pixels })
}

#[cfg(test)]
pub fn load(store: &Store, card: &str, size: u32) -> Arc<Art> {
    // SAFETY: initialising COM twice on a thread is allowed.
    let factory: IWICImagingFactory = unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER).unwrap()
    };
    Arc::new(decode(&factory, &store.picture(card).unwrap(), size).unwrap())
}
