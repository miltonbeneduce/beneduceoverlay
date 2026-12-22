//! Finds out which minion types are in the lobby: chosen by hand, read from memory, or worked out
//! from the shop.

use bo_core::{
    game::{MatchView, Stage},
    tribe::{PER_LOBBY, Tribe, lobby_from_races},
};
use bo_data::cards::Cards;
use bo_mem::{Error, GameProcess, Reader};
use std::{
    collections::BTreeSet,
    sync::{
        Arc, Mutex, PoisonError,
        mpsc::{Receiver, RecvTimeoutError, Sender, channel},
    },
    thread,
    time::Duration,
};

/// Process id and match number, so an old answer is never used for a new match.
type Match = (u32, u32);

const RETRY: Duration = Duration::from_secs(1);
/// After this many tries the shop has to do.
const TRIES: u32 = 30;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
enum Answer {
    #[default]
    Pending,
    Found(Vec<Tribe>),
    Failed,
}

pub struct Lobby {
    requests: Sender<Option<Match>>,
    requested: Option<Match>,
    answer: Arc<Mutex<(Option<Match>, Answer)>>,
    manual: (u32, Vec<Tribe>),
}

impl Lobby {
    pub fn new(wake: impl Fn() + Send + 'static) -> Self {
        let (requests, receiver) = channel();
        let answer = Arc::new(Mutex::new((None, Answer::Pending)));
        let shared = answer.clone();
        thread::spawn(move || {
            read_requested(&receiver, |found| {
                *shared.lock().unwrap_or_else(PoisonError::into_inner) = found;
                wake();
            });
        });
        Self {
            requests,
            requested: None,
            answer,
            manual: (0, Vec::new()),
        }
    }

    /// The lobby's types, or an empty list while they are unknown.
    /// Asks for a memory reading once per match, and only if `read_memory` allows it.
    pub fn tribes(&mut self, view: &MatchView, read_memory: bool, cards: &Cards) -> Vec<Tribe> {
        let manual = self.manual(view);
        if manual.len() == PER_LOBBY {
            return manual.to_vec();
        }
        let playing = matches!(view.stage, Stage::HeroPick | Stage::Shop | Stage::Combat);
        let wanted = (read_memory && playing && !view.log_complete)
            .then(|| GameProcess::id().map(|id| (id, view.match_number)))
            .flatten();
        if self.requested != wanted {
            self.requested = wanted;
            // Fails only if the thread is gone; the shop still works then.
            let _ = self.requests.send(wanted);
        }
        if let Some(wanted) = wanted
            && let (Some(answered), Answer::Found(tribes)) =
                &*self.answer.lock().unwrap_or_else(PoisonError::into_inner)
            && *answered == wanted
        {
            return tribes.clone();
        }
        from_shop(view, cards)
    }

    /// True if memory was tried for the current match and gave nothing.
    pub fn reading_failed(&self) -> bool {
        let answer = self.answer.lock().unwrap_or_else(PoisonError::into_inner);
        self.requested.is_some() && *answer == (self.requested, Answer::Failed)
    }

    /// Types chosen by hand for this match.
    pub fn manual(&self, view: &MatchView) -> &[Tribe] {
        if self.manual.0 == view.match_number {
            &self.manual.1
        } else {
            &[]
        }
    }

    pub fn toggle(&mut self, view: &MatchView, tribe: Tribe) {
        let mut chosen = self.manual(view).to_vec();
        if let Some(index) = chosen.iter().position(|&other| other == tribe) {
            chosen.remove(index);
        } else if chosen.len() < PER_LOBBY {
            chosen.push(tribe);
            chosen.sort_unstable();
        }
        self.manual = (view.match_number, chosen);
    }

    pub fn clear_manual(&mut self) {
        self.manual.1.clear();
    }
}

/// Bob only sells types that are in the lobby, so five different ones settle it.
fn from_shop(view: &MatchView, cards: &Cards) -> Vec<Tribe> {
    let seen: BTreeSet<Tribe> = view
        .shop_seen
        .iter()
        .filter_map(|id| cards.get(id))
        .filter(|card| card.in_pool && !card.all_tribes && card.tribes.len() == 1)
        .map(|card| card.tribes[0])
        .collect();
    if seen.len() == PER_LOBBY {
        seen.into_iter().collect()
    } else {
        Vec::new()
    }
}

/// Keeps the game open for reading only until the types are known.
fn read_requested(requests: &Receiver<Option<Match>>, report: impl Fn((Option<Match>, Answer))) {
    let mut wanted: Option<Match> = None;
    let mut reader: Option<Reader<GameProcess>> = None;
    let mut tries = 0;
    loop {
        let request = if wanted.is_some() {
            requests.recv_timeout(RETRY)
        } else {
            requests.recv().map_err(|_| RecvTimeoutError::Disconnected)
        };
        match request {
            Ok(next) => {
                wanted = next;
                reader = None;
                tries = 0;
            }
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => return,
        }
        let Some((process, _)) = wanted else {
            continue;
        };
        tries += 1;
        let races = match read(&mut reader, process) {
            Ok(races) => races,
            Err(error) => {
                eprintln!("reading the lobby types failed: {error}");
                reader = None;
                None
            }
        };
        let answer = match races.and_then(|races| lobby_from_races(&races)) {
            Some(tribes) => Answer::Found(tribes),
            None if tries >= TRIES => Answer::Failed,
            None => continue,
        };
        report((wanted.take(), answer));
        reader = None;
    }
}

fn read(reader: &mut Option<Reader<GameProcess>>, process: u32) -> Result<Option<Vec<i32>>, Error> {
    let reader = match reader {
        Some(reader) => reader,
        None => reader.insert(GameProcess::attach(process)?),
    };
    reader.lobby_races()
}

#[cfg(test)]
mod tests {
    use super::*;
    use bo_data::cards;
    use std::time::Instant;

    fn cards() -> Cards {
        let races = ["BEAST", "DEMON", "DRAGON", "MURLOC", "PIRATE", "UNDEAD"];
        let list: Vec<String> = races
            .iter()
            .enumerate()
            .map(|(id, race)| {
                format!(
                    r#"{{"id":"{race}","dbfId":{id},"name":"","type":"MINION","techLevel":1,
                    "race":"{race}","isBattlegroundsPoolMinion":true}}"#
                )
            })
            .collect();
        Cards::new(cards::parse(format!("[{}]", list.join(",")).as_bytes()).unwrap())
    }

    fn seen(ids: &[&str]) -> MatchView {
        MatchView {
            stage: Stage::Shop,
            match_number: 1,
            shop_seen: Arc::new(ids.iter().map(|&id| id.to_owned()).collect()),
            ..Default::default()
        }
    }

    #[test]
    fn five_types_in_the_shop_settle_the_lobby() {
        let (cards, mut lobby) = (cards(), Lobby::new(|| {}));
        let mut tribes = |ids: &[&str]| lobby.tribes(&seen(ids), false, &cards);
        assert!(tribes(&["BEAST", "DEMON", "DRAGON", "MURLOC", "OTHER"]).is_empty());
        let five = ["BEAST", "DEMON", "DRAGON", "MURLOC", "PIRATE"];
        assert_eq!(tribes(&five).len(), 5);
        // Six cannot be right, so nothing is claimed.
        assert!(tribes(&[&five[..], &["UNDEAD"]].concat()).is_empty());
    }

    #[test]
    fn a_choice_by_hand_wins_for_one_match() {
        let (cards, mut lobby) = (cards(), Lobby::new(|| {}));
        let mut view = seen(&["BEAST", "DEMON", "DRAGON", "MURLOC", "PIRATE"]);
        let chosen = [
            Tribe::Demon,
            Tribe::Mech,
            Tribe::Naga,
            Tribe::Quilboar,
            Tribe::Undead,
        ];
        for tribe in chosen {
            lobby.toggle(&view, tribe);
        }
        lobby.toggle(&view, Tribe::Beast);
        assert_eq!(lobby.tribes(&view, false, &cards), chosen);
        view.match_number = 2;
        assert!(lobby.manual(&view).is_empty());
        assert_eq!(lobby.tribes(&view, false, &cards)[0], Tribe::Beast);
    }

    #[test]
    #[ignore = "needs a running Battlegrounds match"]
    fn reads_the_running_match() {
        let (cards, mut lobby) = (Cards::default(), Lobby::new(|| {}));
        let view = seen(&[]);
        let start = Instant::now();
        while start.elapsed() < Duration::from_secs(5) {
            let tribes = lobby.tribes(&view, true, &cards);
            if !tribes.is_empty() {
                println!("{tribes:?} after {:.1?}", start.elapsed());
                // Switched off: the reading is no longer used.
                assert!(lobby.tribes(&view, false, &cards).is_empty());
                return;
            }
            thread::sleep(Duration::from_millis(50));
        }
        panic!("nothing found");
    }
}
