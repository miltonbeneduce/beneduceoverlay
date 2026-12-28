//! Loads pictures of cards in the background and keeps only what is on screen.

pub use crate::os::codec::save;

use crate::{canvas::Art, os::codec::Decoder};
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
    let decoder = Decoder::new()?;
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
                .and_then(|file| decoder.decode(&file, key.1))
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

/// The pictures of these cards, loaded right now. `None` for each that cannot be loaded.
pub fn load_all<'a>(
    store: &Store,
    cards: impl IntoIterator<Item = &'a str>,
    width: u32,
) -> Result<Vec<Option<Art>>> {
    let decoder = Decoder::new()?;
    let load = |card| {
        let art = store
            .picture(card)
            .and_then(|file| decoder.decode(&file, width));
        art.inspect_err(|error| eprintln!("no picture for {card}: {error:#}"))
            .ok()
    };
    Ok(cards.into_iter().map(load).collect())
}

#[cfg(test)]
pub fn load(store: &Store, card: &str, width: u32) -> Arc<Art> {
    let mut art = load_all(store, [card], width).unwrap();
    Arc::new(art.remove(0).unwrap())
}
