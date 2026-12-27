//! Saves finished matches and keeps what the panels show of them.

use bg_log_watcher::discover_logs;
use bo_core::{
    game::{FightId, MatchView, Stage},
    tribe::Tribe,
};
use bo_data::{cards::base_hero, odds::Odds, store::Data};
use bo_store::{
    Average, Extra, Game, Store, default_path,
    import::{import, summary},
};
use std::{
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    thread,
};

/// A longer break starts a new session.
const SESSION_HOURS: f64 = 3.0;

pub struct History {
    /// `None` during a replay, or if the file cannot be used.
    store: Option<Store>,
    path: PathBuf,
    /// Set by the import when there are new matches.
    changed: Arc<AtomicBool>,
    importing: bool,
    /// The match that was saved last.
    saved: Option<u64>,
    /// Match and rating when it began.
    before: Option<(u64, i32)>,
    /// Key, mode and rating before the match whose new rating is still missing.
    unsettled: Option<(String, bool, i32)>,
    session: Arc<Vec<Game>>,
    /// Whether the newest match was a Duos match.
    duos: bool,
    /// In Solo and in Duos.
    heroes: [Vec<Average>; 2],
}

impl History {
    pub fn new(replaying: bool) -> (Self, Option<String>) {
        let path = default_path().filter(|_| !replaying);
        let (store, problem) = match path.as_deref().map(Store::open) {
            Some(Ok(store)) => (Some(store), None),
            Some(Err(error)) => (None, Some(format!("Matches are not saved: {error:#}"))),
            None => (None, None),
        };
        let history = Self {
            store,
            path: path.unwrap_or_default(),
            changed: Arc::new(AtomicBool::new(true)),
            importing: false,
            saved: None,
            before: None,
            unsettled: None,
            session: Arc::default(),
            duos: false,
            heroes: Default::default(),
        };
        (history, problem)
    }

    /// Reads older logs once the card data is there.
    pub fn import(&mut self, data: &Arc<Data>, wake: impl Fn() + Send + 'static) {
        if self.importing || self.store.is_none() || data.sim_cards.is_empty() {
            return;
        }
        self.importing = true;
        let (path, data, changed) = (self.path.clone(), data.clone(), self.changed.clone());
        thread::spawn(move || {
            let result = discover_logs().map(|logs| {
                let mut store = Store::open(&path)?;
                import(&mut store, &logs, &data)
            });
            match result {
                Some(Ok(true)) => {
                    changed.store(true, Ordering::Relaxed);
                    wake();
                }
                Some(Err(error)) => eprintln!("older matches were not imported: {error:#}"),
                Some(Ok(false)) | None => {}
            }
        });
    }

    /// Saves the match once the player has seen its end. `rating` gives the latest one known in Solo
    /// or Duos, and `settling` says whether it may still change.
    #[allow(clippy::too_many_arguments)]
    pub fn follow(
        &mut self,
        view: &MatchView,
        stage: Stage,
        now: &str,
        lobby: &[Tribe],
        data: &Data,
        odds: impl Fn(FightId) -> Option<Odds>,
        rating: impl Fn(bool) -> Option<i32>,
        settling: bool,
    ) {
        let Some(store) = &mut self.store else {
            return;
        };
        let playing = matches!(stage, Stage::HeroPick | Stage::Shop | Stage::Combat);
        if let Some((key, duos, before)) = &self.unsettled
            && let Some(rating) = rating(*duos)
            && (rating != *before || !settling || playing)
        {
            report(store.set_rating_after(key, rating));
            self.unsettled = None;
            self.changed.store(true, Ordering::Relaxed);
        }
        if playing
            && view.finished.is_none()
            && self.before.is_none_or(|(id, _)| id != view.id)
            && let Some(rating) = rating(view.duos)
        {
            self.before = Some((view.id, rating));
        }
        if let Some(finished) = &view.finished
            && stage == Stage::GameOver
            && self.saved != Some(view.id)
        {
            self.saved = Some(view.id);
            let before = self
                .before
                .filter(|(id, _)| *id == view.id)
                .map(|(_, rating)| rating);
            let extra = Extra {
                ended: now.to_owned(),
                tribes: lobby.to_vec(),
                rating: before,
                ..summary(finished, data, &odds)
            };
            report(store.add(finished, &extra, odds));
            self.unsettled = before.map(|before| (finished.key.clone(), finished.duos, before));
            self.changed.store(true, Ordering::Relaxed);
        }
    }

    /// The matches of this session, newest first.
    pub fn session(&mut self, now: &str) -> Arc<Vec<Game>> {
        if self.changed.swap(false, Ordering::Relaxed)
            && let Some(store) = &self.store
        {
            let loaded = store
                .session(now, SESSION_HOURS)
                .and_then(|games| Ok((games, store.games(1)?, both(store)?)));
            match loaded {
                Ok((games, newest, heroes)) => {
                    self.session = Arc::new(games);
                    self.duos = newest.first().is_some_and(|game| game.duos);
                    self.heroes = heroes;
                }
                Err(error) => eprintln!("the history cannot be read: {error:#}"),
            }
        }
        self.session.clone()
    }

    /// Whether the player's newest match was a Duos match.
    pub fn duos(&self) -> bool {
        self.duos
    }

    /// The player's own games with this hero in Solo or Duos.
    pub fn hero(&self, id: &str, duos: bool) -> Option<&Average> {
        let hero = base_hero(id);
        self.heroes[usize::from(duos)]
            .iter()
            .find(|average| average.name == hero)
    }
}

fn both(store: &Store) -> anyhow::Result<[Vec<Average>; 2]> {
    Ok([store.heroes(false)?, store.heroes(true)?])
}

fn report(result: anyhow::Result<()>) {
    if let Err(error) = result {
        eprintln!("the match was not saved: {error:#}");
    }
}
