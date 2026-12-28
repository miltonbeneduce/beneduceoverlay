//! Loads the statistics in the background.

use bo_data::{
    Bracket,
    store::{Data, Store},
};
use std::{
    sync::{
        Arc, Mutex, PoisonError,
        mpsc::{Sender, channel},
    },
    thread,
};

#[derive(Default)]
struct Loaded {
    data: Arc<Data>,
    /// Set after each load, until it was shown.
    problem: Option<String>,
}

pub struct Stats {
    requests: Sender<Bracket>,
    loaded: Arc<Mutex<Loaded>>,
}

impl Stats {
    pub fn new(wake: impl Fn() + Send + 'static) -> Self {
        let (requests, receiver) = channel::<Bracket>();
        let loaded = Arc::new(Mutex::new(Loaded::default()));
        let shared = loaded.clone();
        thread::spawn(move || {
            let Some(folder) = Store::default_folder() else {
                return;
            };
            let store = Store::new(folder);
            while let Ok(bracket) = receiver.recv() {
                // Only the newest request matters.
                let bracket = receiver.try_iter().last().unwrap_or(bracket);
                let (data, errors) = store.load(bracket);
                for error in &errors {
                    eprintln!("{error:#}");
                }
                *shared.lock().unwrap_or_else(PoisonError::into_inner) = Loaded {
                    problem: errors.first().map(|_| {
                        let parts = [&data.heroes, &data.duos_heroes];
                        if parts.iter().any(|part| part.is_empty()) || data.comps.is_empty() {
                            "Some statistics could not be downloaded.".to_owned()
                        } else {
                            "Statistics could not be updated. Using the last ones.".to_owned()
                        }
                    }),
                    data: Arc::new(data),
                };
                wake();
            }
        });
        Self { requests, loaded }
    }

    /// Loads the statistics, downloading them only if they are missing or old.
    pub fn load(&self, percent: u8) {
        // Fails only if the thread is gone, and then the panels simply stay hidden.
        let _ = self.requests.send(Bracket::valid(percent));
    }

    pub fn get(&self) -> Arc<Data> {
        let loaded = self.loaded.lock().unwrap_or_else(PoisonError::into_inner);
        loaded.data.clone()
    }

    pub fn take_problem(&self) -> Option<String> {
        let mut loaded = self.loaded.lock().unwrap_or_else(PoisonError::into_inner);
        loaded.problem.take()
    }
}
