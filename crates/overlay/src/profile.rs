//! The player's rating and the names in the lobby, read from the game's memory if that is allowed,
//! and the public leaderboard those names are looked up in.

use crate::ratings::Lobby;
use bo_core::game::{MatchView, Stage};
use bo_data::{
    ranks::{Rank, Ranks},
    store::Store as Cache,
};
use bo_mem::{Error, GameProcess};
use std::{
    sync::{
        Arc, Mutex, MutexGuard, PoisonError,
        mpsc::{Sender, channel},
    },
    thread,
    time::{Duration, Instant},
};

/// How often the game is opened while something is missing.
const RETRY: Duration = Duration::from_secs(3);
/// The new rating arrives some time after the match.
const SETTLE: Duration = Duration::from_secs(120);
/// Ends the attempts after a game update that moved things.
const MAX_FAILURES: u32 = 5;

#[derive(Default)]
struct Known {
    rating: Option<i32>,
    /// The match the names belong to.
    lobby: u64,
    names: Vec<(u8, String)>,
    failures: u32,
}

enum Request {
    Rating,
    Names(u64),
}

pub struct Profile {
    requests: Sender<Request>,
    known: Arc<Mutex<Known>>,
    last: Option<Instant>,
    /// The match whose rating before it was already looked up.
    started: Option<u64>,
    /// When the last match ended.
    ended: Option<(u64, Instant)>,
    ranks: Arc<Mutex<Option<Ranks>>>,
    ranks_asked: bool,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Profile {
    pub fn new(wake: impl Fn() + Send + 'static) -> Self {
        let (requests, receiver) = channel();
        let known = Arc::new(Mutex::new(Known::default()));
        let shared = known.clone();
        thread::spawn(move || {
            while let Ok(request) = receiver.recv() {
                let result = read(&request, &shared);
                let mut known = lock(&shared);
                match result {
                    Ok(()) => known.failures = 0,
                    // The game may simply have closed meanwhile.
                    Err(Error::NotRunning) => {}
                    Err(error) => {
                        eprintln!("reading the rating failed: {error}");
                        known.failures += 1;
                    }
                }
                drop(known);
                wake();
            }
        });
        Self {
            requests,
            known,
            last: None,
            started: None,
            ended: None,
            ranks: Arc::default(),
            ranks_asked: false,
        }
    }

    /// Asks for whatever is missing. The game is only open for the moment of each read.
    pub fn follow(&mut self, view: &MatchView, stage: Stage) {
        if self.last.is_some_and(|last| last.elapsed() < RETRY) {
            return;
        }
        if view.finished.is_some() && self.ended.is_none_or(|(id, _)| id != view.id) {
            self.ended = Some((view.id, Instant::now()));
        }
        let request = {
            let known = lock(&self.known);
            if known.failures >= MAX_FAILURES {
                return;
            }
            let playing = matches!(stage, Stage::HeroPick | Stage::Shop | Stage::Combat);
            let settling = self.ended.is_some_and(|(_, at)| at.elapsed() < SETTLE);
            if playing && self.started != Some(view.id) {
                self.started = Some(view.id);
                Request::Rating
            } else if playing && known.lobby != view.id && view.turn <= 2 {
                Request::Names(view.id)
            } else if !playing && (known.rating.is_none() || settling) {
                Request::Rating
            } else {
                return;
            }
        };
        self.last = Some(Instant::now());
        let _ = self.requests.send(request);
    }

    pub fn rating(&self) -> Option<i32> {
        lock(&self.known).rating
    }

    /// Whether a changed rating may still arrive for the match that just ended.
    pub fn settling(&self) -> bool {
        self.ended.is_some_and(|(_, at)| at.elapsed() < SETTLE)
    }

    /// Loads the leaderboard once, as soon as rating and region are known.
    pub fn load_ranks(&mut self, region: Option<&str>) {
        let (Some(region), Some(rating), false) = (region, self.rating(), self.ranks_asked) else {
            return;
        };
        self.ranks_asked = true;
        let (region, ranks) = (region.to_owned(), self.ranks.clone());
        thread::spawn(move || {
            let Some(folder) = Cache::default_folder() else {
                return;
            };
            match Ranks::load(&folder, &region, rating) {
                Ok(loaded) => *lock(&ranks) = Some(loaded),
                Err(error) => eprintln!("the leaderboard is not available: {error:#}"),
            }
        });
    }

    /// Leaderboard rank of the player in this seat, if they are on it.
    pub fn rank(&self, view: &MatchView, seat: u8) -> Option<Rank> {
        let known = lock(&self.known);
        if known.lobby != view.id {
            return None;
        }
        let (_, name) = known.names.iter().find(|(other, _)| *other == seat)?;
        lock(&self.ranks).as_ref()?.get(name)
    }

    /// Everyone in this match with their rank, once names and leaderboard are known.
    pub fn lobby(&self, view: &MatchView) -> Option<Lobby> {
        let known = lock(&self.known);
        if known.lobby != view.id {
            return None;
        }
        let ranks = lock(&self.ranks);
        let ranks = ranks.as_ref()?;
        let names = known.names.iter();
        Some(Lobby {
            players: names
                .map(|(seat, name)| (*seat, name.clone(), ranks.get(name)))
                .collect(),
            lowest: ranks.lowest(),
        })
    }
}

fn read(request: &Request, known: &Mutex<Known>) -> Result<(), Error> {
    let id = GameProcess::id().ok_or(Error::NotRunning)?;
    let reader = GameProcess::attach(id)?;
    match request {
        Request::Rating => {
            if let Some(rating) = reader.rating()? {
                lock(known).rating = Some(rating);
            }
        }
        Request::Names(lobby) => {
            let names = reader.players()?;
            // They arrive one after the other.
            if names.len() >= 8 {
                let mut known = lock(known);
                known.lobby = *lobby;
                known.names = names;
            }
        }
    }
    Ok(())
}
