//! Adds matches from the logs Hearthstone keeps of its last sessions, such as those played while
//! the overlay was off.

use crate::{Extra, Store};
use anyhow::{Context, Result};
use bo_core::{
    clock::line_clock_ms,
    game::{Finished, Game},
    scene::sessions,
};
use bo_data::{
    comps::classify,
    odds::{self, Odds},
    store::Data,
};
use std::{
    collections::BTreeMap,
    fs::{self, File},
    io::{BufRead, BufReader},
    path::Path,
    time::Duration,
};

const DAY_MS: u32 = 24 * 60 * 60 * 1000;
/// The running game still writes to its log. That match is saved when it ends.
const SETTLED: Duration = Duration::from_secs(10 * 60);

/// Reads every log that was not read before. Returns whether there were new matches.
pub fn import(store: &mut Store, logs: &Path, data: &Data) -> Result<bool> {
    let mut found = false;
    for session in sessions(logs) {
        for name in ["Power_old.log", "Power.log"] {
            let path = session.join(name);
            let Ok(info) = fs::metadata(&path) else {
                continue;
            };
            if info.modified()?.elapsed().unwrap_or_default() < SETTLED {
                continue;
            }
            let session = session.file_name().unwrap_or_default().to_string_lossy();
            let id = format!("{session}/{name}/{}", info.len());
            if !store.was_imported(&id)? {
                found |= import_log(store, &path, &session, data)?;
                store.mark_imported(&id)?;
            }
        }
    }
    Ok(found)
}

fn import_log(store: &mut Store, path: &Path, session: &str, data: &Data) -> Result<bool> {
    let started = Start::parse(session).context("unusual log folder name")?;
    let mut reader = BufReader::with_capacity(1 << 18, File::open(path)?);
    let (mut game, mut line) = (Game::default(), Vec::new());
    let mut odds: BTreeMap<u32, Odds> = BTreeMap::new();
    let (mut simulated, mut saved, mut clock) = (None, None, 0);
    while reader.read_until(b'\n', &mut line)? > 0 {
        let text = line.trim_ascii_end();
        clock = line_clock_ms(text).unwrap_or(clock);
        if game.ingest(text) {
            let view = game.view();
            if let Some(fight) = &view.fight
                && simulated != Some((view.id, fight.0.round))
            {
                if simulated.is_some_and(|(id, _)| id != view.id) {
                    odds.clear();
                }
                simulated = Some((view.id, fight.0.round));
                if let Ok(result) = odds::simulate(&fight.0, &data.sim_cards) {
                    odds.insert(fight.0.round, result);
                }
            }
            if let Some(finished) = &view.finished
                && saved != Some(view.id)
            {
                saved = Some(view.id);
                let extra = Extra {
                    ended: started.at(clock),
                    tribes: data.cards.lobby_from_shop(&view.shop_seen),
                    ..summary(finished, data, |round| odds.get(&round).cloned())
                };
                store.add(finished, &extra, |round| odds.get(&round).cloned())?;
            }
        }
        line.clear();
    }
    Ok(saved.is_some())
}

/// The comp and luck of a finished match.
pub fn summary(game: &Finished, data: &Data, odds: impl Fn(u32) -> Option<Odds>) -> Extra {
    let board = game.rounds.last().map_or(&[][..], |round| &round.board);
    let board = board.iter().map(|minion| minion.card.as_str());
    let fights: Vec<_> = game
        .rounds
        .iter()
        .filter_map(|round| Some((odds(round.round)?, round.damage?)))
        .collect();
    let luck = odds::luck(fights.iter().map(|(odds, damage)| (odds, *damage)));
    Extra {
        comp: classify(&data.comps, &data.cards, board).map(str::to_owned),
        luck: (!fights.is_empty()).then_some(luck),
        ..Extra::default()
    }
}

/// When a session started, from the name of its log folder.
struct Start {
    date: [u32; 3],
    clock: u32,
}

impl Start {
    /// `Hearthstone_2026_12_22_21_54_15`
    fn parse(folder: &str) -> Option<Self> {
        let numbers: Vec<u32> = folder
            .strip_prefix("Hearthstone_")?
            .split('_')
            .map(|part| part.parse().ok())
            .collect::<Option<_>>()?;
        let [year, month, day, hour, minute, second] = numbers[..] else {
            return None;
        };
        Some(Self {
            date: [year, month, day],
            clock: ((hour * 60 + minute) * 60 + second) * 1000,
        })
    }

    /// The date and time of a line, which only has a clock itself.
    fn at(&self, clock: u32) -> String {
        let [mut year, mut month, mut day] = self.date;
        if clock % DAY_MS < self.clock {
            let leap =
                year.is_multiple_of(4) && !year.is_multiple_of(100) || year.is_multiple_of(400);
            let days = match month {
                2 => 28 + u32::from(leap),
                4 | 6 | 9 | 11 => 30,
                _ => 31,
            };
            day += 1;
            if day > days {
                (day, month) = (1, month + 1);
            }
            if month > 12 {
                (month, year) = (1, year + 1);
            }
        }
        let seconds = clock % DAY_MS / 1000;
        let (hour, minute, second) = (seconds / 3600, seconds / 60 % 60, seconds % 60);
        format!("{year:04}-{month:02}-{day:02} {hour:02}:{minute:02}:{second:02}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_match_after_midnight_ends_the_next_day() {
        let start = Start::parse("Hearthstone_2026_12_31_21_54_15").unwrap();
        let clock = |hour: u32| hour * 3_600_000 + 61_000;
        assert_eq!(start.at(clock(23)), "2026-12-31 23:01:01");
        assert_eq!(start.at(clock(1)), "2027-01-01 01:01:01");
        let start = Start::parse("Hearthstone_2028_02_28_21_54_15").unwrap();
        assert_eq!(start.at(clock(1)), "2028-02-29 01:01:01");
        assert!(Start::parse("Hearthstone_x").is_none());
    }

    #[test]
    fn each_log_is_read_once() {
        let folder = tempfile::tempdir().unwrap();
        let session = folder.path().join("Hearthstone_2026_01_01_10_00_00");
        fs::create_dir(&session).unwrap();
        let log = session.join("Power.log");
        fs::write(&log, "D 10:00:00.0000000 nothing\n").unwrap();
        let mut store = Store::open(&folder.path().join("history.db")).unwrap();
        let id = format!("Hearthstone_2026_01_01_10_00_00/Power.log/{}", 27);
        import(&mut store, folder.path(), &Data::default()).unwrap();
        assert!(!store.was_imported(&id).unwrap(), "still being written");
        let old = std::time::SystemTime::now() - SETTLED * 2;
        File::options()
            .write(true)
            .open(&log)
            .unwrap()
            .set_modified(old)
            .unwrap();
        import(&mut store, folder.path(), &Data::default()).unwrap();
        assert!(store.was_imported(&id).unwrap());
    }
}
