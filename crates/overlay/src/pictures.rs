//! Loads pictures of cards in the background and keeps only what is on screen.

use crate::canvas::Art;
use anyhow::Result;
use bo_data::store::{PICTURE_AREA, Store};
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
    // SAFETY: initialising COM twice on a thread is allowed.
    let factory: IWICImagingFactory = unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER).unwrap()
    };
    Arc::new(decode(&factory, &store.picture(card).unwrap(), width).unwrap())
}
