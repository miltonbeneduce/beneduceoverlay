//! The history of finished matches, in one SQLite file on this PC.

pub mod import;

use anyhow::{Context, Result, bail};
use bo_core::{
    game::{Fight, FightId, Finished, SeenMinion},
    table::Deity,
    totals::Totals,
    tribe::Tribe,
};
use bo_data::{
    cards::base_hero,
    feedback::Fought,
    odds::{Luck, Odds},
};
use rusqlite::{Connection, OptionalExtension, Row, TransactionBehavior, params};
use std::{
    fs,
    path::{Path, PathBuf},
    time::Duration,
};

const VERSION: i32 = 3;
/// Fights can only be tried again in the latest matches and in favorites, because each match takes
/// up to 200 KB.
const MATCHES_WITH_FIGHTS: u32 = 200;
/// Version 1.
const SCHEMA: &str = "
    CREATE TABLE games (
        id INTEGER PRIMARY KEY,
        key TEXT NOT NULL UNIQUE,
        ended TEXT NOT NULL,
        hero TEXT NOT NULL,
        place INTEGER NOT NULL,
        turns INTEGER NOT NULL,
        tribes TEXT NOT NULL,
        comp TEXT,
        rating INTEGER,
        rating_after INTEGER,
        luck REAL
    );
    CREATE INDEX games_ended ON games (ended);
    CREATE TABLE rounds (
        game INTEGER NOT NULL REFERENCES games (id) ON DELETE CASCADE,
        round INTEGER NOT NULL,
        damage INTEGER,
        opponent TEXT,
        tier INTEGER,
        opponent_tier INTEGER,
        board TEXT NOT NULL,
        opposing TEXT NOT NULL,
        odds TEXT,
        PRIMARY KEY (game, round)
    ) WITHOUT ROWID;
    CREATE TABLE imported (log TEXT PRIMARY KEY) WITHOUT ROWID;
";
/// From version 1 to 2. The logs that are still there are read once more, to add what is new.
const UPGRADE: &str = "
    ALTER TABLE games ADD COLUMN luck_variance REAL;
    ALTER TABLE games ADD COLUMN deity TEXT;
    ALTER TABLE games ADD COLUMN totals TEXT;
    CREATE TABLE fights (
        game INTEGER NOT NULL REFERENCES games (id) ON DELETE CASCADE,
        round INTEGER NOT NULL,
        data BLOB NOT NULL,
        PRIMARY KEY (game, round)
    );
    UPDATE games SET luck_variance = (
        SELECT sum(max(win + tie / 4 - (win + tie / 2) * (win + tie / 2), 0))
        FROM (
            SELECT game, odds ->> '$.win' AS win, odds ->> '$.tie' AS tie
            FROM rounds
            WHERE damage IS NOT NULL AND json_array_length(odds, '$.unsure') = 0
        )
        WHERE game = games.id
    );
    UPDATE games SET luck = NULL WHERE luck_variance IS NULL;
    DELETE FROM imported;
";

/// From version 2 to 3: favorites, and Duos with several fights in one round. The logs are read
/// again, because matches of Duos were left out before.
const UPGRADE_TO_3: &str = "
    ALTER TABLE games ADD COLUMN favorite INTEGER NOT NULL DEFAULT 0;
    ALTER TABLE games ADD COLUMN duos INTEGER NOT NULL DEFAULT 0;
    ALTER TABLE games ADD COLUMN partner TEXT;
    ALTER TABLE rounds RENAME TO old_rounds;
    CREATE TABLE rounds (
        game INTEGER NOT NULL REFERENCES games (id) ON DELETE CASCADE,
        round INTEGER NOT NULL,
        part INTEGER NOT NULL,
        partner INTEGER NOT NULL,
        result INTEGER,
        damage INTEGER,
        opponent TEXT,
        tier INTEGER,
        opponent_tier INTEGER,
        board TEXT NOT NULL,
        opposing TEXT NOT NULL,
        odds TEXT,
        PRIMARY KEY (game, round, part)
    ) WITHOUT ROWID;
    INSERT INTO rounds SELECT game, round, 1, 0, (damage > 0) - (damage < 0), damage, opponent,
        tier, opponent_tier, board, opposing, odds FROM old_rounds;
    DROP TABLE old_rounds;
    ALTER TABLE fights RENAME TO old_fights;
    CREATE TABLE fights (
        game INTEGER NOT NULL REFERENCES games (id) ON DELETE CASCADE,
        round INTEGER NOT NULL,
        part INTEGER NOT NULL,
        data BLOB NOT NULL,
        PRIMARY KEY (game, round, part)
    );
    INSERT INTO fights SELECT game, round, 1, data FROM old_fights;
    DROP TABLE old_fights;
    DELETE FROM imported;
";

/// What the log does not say about a finished match.
#[derive(Debug, Clone, Default)]
pub struct Extra {
    /// Local time as `2026-12-22 23:27:00`.
    pub ended: String,
    pub tribes: Vec<Tribe>,
    /// Archetype of the last board.
    pub comp: Option<String>,
    /// Rating before the match.
    pub rating: Option<i32>,
    pub luck: Option<Luck>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Game {
    pub id: i64,
    pub ended: String,
    pub hero: String,
    pub place: u8,
    pub turns: u32,
    pub tribes: Vec<Tribe>,
    pub comp: Option<String>,
    pub rating: Option<i32>,
    pub rating_after: Option<i32>,
    pub luck: Option<Luck>,
    /// The player's deity at the end, in matches with Aberrations.
    pub deity: Option<Deity>,
    pub totals: Option<Totals>,
    /// Chosen by the player. Everything about it is kept.
    pub favorite: bool,
    pub duos: bool,
    /// The partner's hero in Duos.
    pub partner: Option<String>,
}

impl Game {
    pub fn rating_change(&self) -> Option<i32> {
        Some(self.rating_after? - self.rating?)
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Round {
    pub round: u32,
    /// Which fight of the round it is. Always 1 in Solo.
    pub part: u8,
    /// The partner's board fought, not the player's.
    pub partner: bool,
    /// 1 if it was won, 0 for a tie and -1 if it was lost.
    pub result: Option<i8>,
    /// In Duos only the last fight of a round has it.
    pub damage: Option<i16>,
    pub opponent: Option<String>,
    pub tier: Option<u8>,
    pub opponent_tier: Option<u8>,
    pub board: Vec<SeenMinion>,
    pub opposing: Vec<SeenMinion>,
    pub odds: Option<Odds>,
}

impl Round {
    pub fn id(&self) -> FightId {
        (self.round, self.part)
    }
}

impl From<&Round> for Fought {
    fn from(round: &Round) -> Self {
        Self {
            id: round.id(),
            partner: round.partner,
            result: round.result,
            odds: round.odds.clone(),
        }
    }
}

/// Number of games and average place of one hero or comp.
#[derive(Debug, Clone, PartialEq)]
pub struct Average {
    pub name: String,
    pub games: u32,
    pub place: f64,
}

pub fn default_path() -> Option<PathBuf> {
    std::env::var_os("APPDATA").map(|root| PathBuf::from(root).join("BeneduceOverlay/history.db"))
}

pub struct Store(Connection);

impl Store {
    pub fn open(path: &Path) -> Result<Self> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        let mut database =
            Connection::open(path).with_context(|| format!("cannot open {}", path.display()))?;
        database.busy_timeout(Duration::from_secs(5))?;
        database.pragma_update(None, "journal_mode", "WAL")?;
        database.pragma_update(None, "synchronous", "NORMAL")?;
        database.pragma_update(None, "foreign_keys", true)?;
        if version(&database)? != VERSION {
            // The overlay and the history window may both start with an old file.
            let change = database.transaction_with_behavior(TransactionBehavior::Immediate)?;
            match version(&change)? {
                0 => change.execute_batch(&format!("{SCHEMA} {UPGRADE} {UPGRADE_TO_3}"))?,
                1 => change.execute_batch(&format!("{UPGRADE} {UPGRADE_TO_3}"))?,
                2 => change.execute_batch(UPGRADE_TO_3)?,
                VERSION => {}
                _ => bail!("the history was written by a newer version of this program"),
            }
            change.pragma_update(None, "user_version", VERSION)?;
            change.commit()?;
        }
        Ok(Self(database))
    }

    /// Saves a match. One that is already known only gets what was missing.
    pub fn add(
        &mut self,
        game: &Finished,
        extra: &Extra,
        odds: impl Fn(FightId) -> Option<Odds>,
    ) -> Result<()> {
        let change = self.0.transaction()?;
        change.execute(
            "INSERT INTO games (key, ended, hero, place, turns, tribes, comp, rating, luck,
                luck_variance, deity, totals, duos, partner)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14)
             ON CONFLICT (key) DO UPDATE SET
                tribes = iif(tribes = '[]', excluded.tribes, tribes),
                comp = coalesce(comp, excluded.comp),
                rating = coalesce(rating, excluded.rating),
                luck = coalesce(luck, excluded.luck),
                luck_variance = coalesce(luck_variance, excluded.luck_variance),
                deity = coalesce(deity, excluded.deity),
                totals = coalesce(totals, excluded.totals)",
            params![
                game.key,
                extra.ended,
                game.hero,
                game.place,
                game.turns(),
                serde_json::to_string(&extra.tribes)?,
                extra.comp,
                extra.rating,
                extra.luck.map(|luck| luck.wins),
                extra.luck.map(|luck| luck.variance),
                game.deity
                    .map(|deity| serde_json::to_string(&deity))
                    .transpose()?,
                serde_json::to_string(&game.totals)?,
                game.duos,
                game.partner,
            ],
        )?;
        let id: i64 =
            change.query_row("SELECT id FROM games WHERE key = ?1", [&game.key], |row| {
                row.get(0)
            })?;
        for round in &game.rounds {
            let odds = odds((round.round, round.part))
                .map(|odds| serde_json::to_string(&odds))
                .transpose()?;
            change.execute(
                "INSERT INTO rounds VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)
                 ON CONFLICT (game, round, part) DO UPDATE
                    SET odds = coalesce(odds, excluded.odds)",
                params![
                    id,
                    round.round,
                    round.part,
                    round.partner,
                    round.result,
                    round.damage,
                    round.opponent,
                    round.tier,
                    round.opponent_tier,
                    serde_json::to_string(&round.board)?,
                    serde_json::to_string(&round.opposing)?,
                    odds,
                ],
            )?;
            if !round.fight.is_empty() {
                change.execute(
                    "INSERT OR IGNORE INTO fights VALUES (?1, ?2, ?3, ?4)",
                    params![id, round.round, round.part, round.fight],
                )?;
            }
        }
        change.execute(
            "DELETE FROM fights WHERE game NOT IN
                (SELECT id FROM games ORDER BY ended DESC, id DESC LIMIT ?1)
                AND game NOT IN (SELECT id FROM games WHERE favorite)",
            [MATCHES_WITH_FIGHTS],
        )?;
        change.commit()?;
        Ok(())
    }

    pub fn set_rating_after(&self, key: &str, rating: i32) -> Result<()> {
        self.0.execute(
            "UPDATE games SET rating_after = ?2 WHERE key = ?1",
            params![key, rating],
        )?;
        Ok(())
    }

    /// Marks a match as a favorite, or no longer.
    pub fn set_favorite(&self, game: i64, favorite: bool) -> Result<()> {
        self.0.execute(
            "UPDATE games SET favorite = ?2 WHERE id = ?1",
            params![game, favorite],
        )?;
        Ok(())
    }

    /// The latest matches, newest first.
    pub fn games(&self, limit: u32) -> Result<Vec<Game>> {
        let mut query = self.0.prepare(
            "SELECT id, ended, hero, place, turns, tribes, comp, rating, rating_after, luck,
                luck_variance, deity, totals, favorite, duos, partner
             FROM games ORDER BY ended DESC, id DESC LIMIT ?1",
        )?;
        let games = query.query_map([limit], game)?;
        Ok(games.collect::<rusqlite::Result<_>>()?)
    }

    /// The matches of the current session, newest first. A break of `hours` starts a new one.
    pub fn session(&self, now: &str, hours: f64) -> Result<Vec<Game>> {
        let mut last = self.hours(now)?;
        let mut games = self.games(100)?;
        let mut kept = 0;
        for game in &games {
            let ended = self.hours(&game.ended)?;
            // A match takes about half an hour itself.
            if (last - ended).abs() > hours + 0.5 {
                break;
            }
            last = ended;
            kept += 1;
        }
        games.truncate(kept);
        Ok(games)
    }

    fn hours(&self, time: &str) -> Result<f64> {
        let days: Option<f64> = self
            .0
            .query_row("SELECT julianday(?1)", [time], |row| row.get(0))?;
        days.map(|days| days * 24.0).context("not a time")
    }

    pub fn rounds(&self, game: i64) -> Result<Vec<Round>> {
        let mut query = self.0.prepare(
            "SELECT round, part, partner, result, damage, opponent, tier, opponent_tier, board,
                opposing, odds
             FROM rounds WHERE game = ?1 ORDER BY round, part",
        )?;
        let rounds = query.query_map([game], |row| {
            Ok(Round {
                round: row.get(0)?,
                part: row.get(1)?,
                partner: row.get(2)?,
                result: row.get(3)?,
                damage: row.get(4)?,
                opponent: row.get(5)?,
                tier: row.get(6)?,
                opponent_tier: row.get(7)?,
                board: json(row, 8)?,
                opposing: json(row, 9)?,
                odds: optional(row, 10)?,
            })
        })?;
        Ok(rounds.collect::<rusqlite::Result<_>>()?)
    }

    /// A fight to simulate again. `None` if it was not kept.
    pub fn fight(&self, game: i64, (round, part): FightId) -> Result<Option<Fight>> {
        let packed: Option<Vec<u8>> = self
            .0
            .query_row(
                "SELECT data FROM fights WHERE game = ?1 AND round = ?2 AND part = ?3",
                params![game, round, part],
                |row| row.get(0),
            )
            .optional()?;
        packed.map(|packed| Fight::unpack(&packed)).transpose()
    }

    /// Averages for each hero in Solo or Duos, most played first. Skins count as the hero they
    /// belong to.
    pub fn heroes(&self, duos: bool) -> Result<Vec<Average>> {
        let query = "SELECT hero, place FROM games WHERE duos = ?1";
        self.averages(query, duos, |hero| base_hero(hero).to_owned())
    }

    /// Averages for each comp in Solo or Duos, most played first.
    pub fn comps(&self, duos: bool) -> Result<Vec<Average>> {
        let query = "SELECT comp, place FROM games WHERE duos = ?1 AND comp IS NOT NULL";
        self.averages(query, duos, str::to_owned)
    }

    fn averages(
        &self,
        query: &str,
        duos: bool,
        name: impl Fn(&str) -> String,
    ) -> Result<Vec<Average>> {
        let mut list: Vec<Average> = Vec::new();
        let mut query = self.0.prepare(query)?;
        let rows = query.query_map([duos], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, f64>(1)?))
        })?;
        for row in rows {
            let (raw, place) = row?;
            let name = name(&raw);
            // `place` holds the sum until the end.
            if let Some(known) = list.iter_mut().find(|known| known.name == name) {
                known.games += 1;
                known.place += place;
            } else {
                list.push(Average {
                    name,
                    games: 1,
                    place,
                });
            }
        }
        for average in &mut list {
            average.place /= f64::from(average.games);
        }
        list.sort_by(|a, b| {
            let by_games = b.games.cmp(&a.games);
            by_games
                .then(a.place.total_cmp(&b.place))
                .then_with(|| a.name.cmp(&b.name))
        });
        Ok(list)
    }

    pub fn was_imported(&self, log: &str) -> Result<bool> {
        let found = self
            .0
            .query_row("SELECT 1 FROM imported WHERE log = ?1", [log], |_| Ok(()))
            .optional()?;
        Ok(found.is_some())
    }

    pub fn mark_imported(&self, log: &str) -> Result<()> {
        self.0
            .execute("INSERT OR IGNORE INTO imported VALUES (?1)", [log])?;
        Ok(())
    }
}

fn version(database: &Connection) -> rusqlite::Result<i32> {
    database.pragma_query_value(None, "user_version", |row| row.get(0))
}

fn json<T: serde::de::DeserializeOwned>(row: &Row, index: usize) -> rusqlite::Result<T> {
    let text: String = row.get(index)?;
    serde_json::from_str(&text).map_err(|error| {
        rusqlite::Error::FromSqlConversionFailure(
            index,
            rusqlite::types::Type::Text,
            Box::new(error),
        )
    })
}

/// `None` also for what an earlier version wrote differently.
fn optional<T: serde::de::DeserializeOwned>(
    row: &Row,
    index: usize,
) -> rusqlite::Result<Option<T>> {
    let text: Option<String> = row.get(index)?;
    Ok(text.and_then(|text| serde_json::from_str(&text).ok()))
}

fn game(row: &Row) -> rusqlite::Result<Game> {
    Ok(Game {
        id: row.get(0)?,
        ended: row.get(1)?,
        hero: row.get(2)?,
        place: row.get(3)?,
        turns: row.get(4)?,
        tribes: json(row, 5)?,
        comp: row.get(6)?,
        rating: row.get(7)?,
        rating_after: row.get(8)?,
        luck: match (row.get(9)?, row.get(10)?) {
            (Some(wins), Some(variance)) => Some(Luck { wins, variance }),
            _ => None,
        },
        deity: optional(row, 11)?,
        totals: optional(row, 12)?,
        favorite: row.get(13)?,
        duos: row.get(14)?,
        partner: row.get(15)?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use bo_core::game;

    fn finished(key: &str, hero: &str, place: u8) -> Finished {
        let minion = SeenMinion {
            card: "BGS_004".into(),
            attack: 3,
            health: 4,
            golden: true,
        };
        Finished {
            key: key.into(),
            hero: hero.into(),
            place,
            duos: false,
            partner: None,
            rounds: vec![game::Round {
                round: 1,
                part: 1,
                partner: false,
                result: Some(-1),
                damage: Some(-3),
                opponent: Some("HERO_B".into()),
                tier: Some(1),
                opponent_tier: Some(2),
                board: vec![minion.clone()],
                opposing: vec![minion.clone(), minion],
                fight: Vec::new(),
            }],
            deity: None,
            totals: Totals::default(),
        }
    }

    const LUCK: Luck = Luck {
        wins: -0.25,
        variance: 0.1875,
    };
    const DEITY: Deity = Deity {
        dbf: 130_610,
        attack: 1049,
        health: 916,
    };

    fn fight() -> Fight {
        let fight = serde_json::json!({
            "round": 1, "clock": "", "expected_opponent_seat": null,
            "observed_opponent_seat": null, "observed_opponent_hero": null,
            "observed_ghost": null, "friendly": [], "opposing": []
        });
        Fight(serde_json::from_value(fight).unwrap())
    }

    fn at(time: &str) -> Extra {
        Extra {
            ended: format!("2026-12-{time}:00"),
            ..Default::default()
        }
    }

    #[test]
    fn keeps_matches_between_starts() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("new/history.db");
        let odds = Odds {
            win: 0.25,
            loss: 0.75,
            ..Default::default()
        };
        {
            let mut store = Store::open(&path).unwrap();
            // First from an old log, then from the live match: the second only adds to it.
            store
                .add(&finished("1", "HERO_A", 2), &at("22 20:00"), |_| None)
                .unwrap();
            let live = Extra {
                tribes: vec![Tribe::Demon, Tribe::Undead],
                comp: Some("demon_test".into()),
                rating: Some(4500),
                luck: Some(LUCK),
                ..at("22 20:05")
            };
            let mut live_game = Finished {
                deity: Some(DEITY),
                ..finished("1", "OTHER", 8)
            };
            live_game.rounds[0].fight = fight().pack().unwrap();
            store
                .add(&live_game, &live, |_| Some(odds.clone()))
                .unwrap();
            store.set_rating_after("1", 4568).unwrap();
            store.mark_imported("a").unwrap();
        }
        let store = Store::open(&path).unwrap();
        let games = store.games(10).unwrap();
        assert_eq!(games.len(), 1);
        let game = &games[0];
        assert_eq!((game.place, game.hero.as_str()), (2, "HERO_A"));
        assert_eq!(game.tribes, [Tribe::Demon, Tribe::Undead]);
        assert_eq!(game.rating_change(), Some(68));
        assert_eq!((game.luck, game.deity), (Some(LUCK), Some(DEITY)));
        let rounds = store.rounds(game.id).unwrap();
        assert_eq!((rounds.len(), rounds[0].opposing.len()), (1, 2));
        assert!(store.fight(game.id, (1, 1)).unwrap().is_some());
        assert!(store.fight(game.id, (2, 1)).unwrap().is_none());
        assert_eq!(game.totals, Some(Totals::default()));
        assert_eq!(rounds[0].odds.as_ref(), Some(&odds));
        assert!(store.was_imported("a").unwrap() && !store.was_imported("b").unwrap());
    }

    #[test]
    fn a_long_break_starts_a_new_session() {
        let folder = tempfile::tempdir().unwrap();
        let mut store = Store::open(&folder.path().join("history.db")).unwrap();
        for (key, time) in [("1", "21 20:00"), ("2", "22 22:00"), ("3", "23 00:10")] {
            store
                .add(&finished(key, "HERO_A", 4), &at(time), |_| None)
                .unwrap();
        }
        let count = |now: &str| {
            store
                .session(&format!("2026-12-{now}:00"), 3.0)
                .unwrap()
                .len()
        };
        assert_eq!(count("23 01:00"), 2);
        assert_eq!(count("23 09:00"), 0);
        assert!(store.session("never", 3.0).is_err());
    }

    #[test]
    fn only_the_latest_matches_keep_their_fights() {
        let folder = tempfile::tempdir().unwrap();
        let mut store = Store::open(&folder.path().join("history.db")).unwrap();
        let packed = fight().pack().unwrap();
        for number in 0..MATCHES_WITH_FIGHTS + 2 {
            let mut game = finished(&number.to_string(), "HERO_A", 1);
            game.rounds[0].fight = packed.clone();
            let time = format!("22 {:02}:{:02}", number / 60, number % 60);
            store.add(&game, &at(&time), |_| None).unwrap();
        }
        let games = store.games(u32::MAX).unwrap();
        let kept = |game: &Game| store.fight(game.id, (1, 1)).unwrap().is_some();
        let (latest, older) = games.split_at(MATCHES_WITH_FIGHTS as usize);
        assert!(latest.iter().all(kept));
        assert_eq!((older.len(), older.iter().any(kept)), (2, false));
    }

    #[test]
    fn favorites_keep_their_fights() {
        let folder = tempfile::tempdir().unwrap();
        let mut store = Store::open(&folder.path().join("history.db")).unwrap();
        let mut game = finished("old", "HERO_A", 1);
        game.rounds[0].fight = fight().pack().unwrap();
        store.add(&game, &at("01 20:00"), |_| None).unwrap();
        let id = store.games(1).unwrap()[0].id;
        store.set_favorite(id, true).unwrap();
        let fill = |store: &mut Store, name: &str| {
            for number in 0..MATCHES_WITH_FIGHTS {
                let game = finished(&format!("{name}{number}"), "HERO_A", 1);
                store.add(&game, &at("22 20:00"), |_| None).unwrap();
            }
        };
        fill(&mut store, "a");
        // Reading the log of the match again does not take the star away.
        store.add(&game, &at("01 20:00"), |_| None).unwrap();
        assert!(store.games(u32::MAX).unwrap().last().unwrap().favorite);
        assert!(store.fight(id, (1, 1)).unwrap().is_some());
        store.set_favorite(id, false).unwrap();
        fill(&mut store, "b");
        assert!(!store.games(u32::MAX).unwrap().last().unwrap().favorite);
        assert!(store.fight(id, (1, 1)).unwrap().is_none());
    }

    #[test]
    fn duos_keeps_every_fight_and_has_its_own_averages() {
        let folder = tempfile::tempdir().unwrap();
        let mut store = Store::open(&folder.path().join("history.db")).unwrap();
        let mut game = Finished {
            duos: true,
            partner: Some("HERO_P".into()),
            ..finished("1", "HERO_A", 2)
        };
        game.rounds[0].fight = fight().pack().unwrap();
        let second = game::Round {
            part: 2,
            partner: true,
            result: Some(1),
            damage: Some(7),
            ..game.rounds[0].clone()
        };
        game.rounds[0].damage = None;
        game.rounds.push(second);
        let odds = |(_, part)| {
            Some(Odds {
                win: f32::from(part) / 4.0,
                ..Default::default()
            })
        };
        store.add(&game, &at("22 20:00"), odds).unwrap();
        store
            .add(&finished("2", "HERO_A", 8), &at("22 21:00"), |_| None)
            .unwrap();
        let known = store.games(10).unwrap().remove(1);
        assert_eq!((known.duos, known.turns), (true, 1));
        assert_eq!(known.partner.as_deref(), Some("HERO_P"));
        let rounds = store.rounds(known.id).unwrap();
        let told = |round: &Round| (round.id(), round.partner, round.result, round.damage);
        assert_eq!(told(&rounds[0]), ((1, 1), false, Some(-1), None));
        assert_eq!(told(&rounds[1]), ((1, 2), true, Some(1), Some(7)));
        assert_eq!(rounds[1].odds.as_ref().unwrap().win, 0.5);
        assert!(store.fight(known.id, (1, 2)).unwrap().is_some());
        let place = |duos| store.heroes(duos).unwrap()[0].place;
        assert_eq!((place(true), place(false)), (2.0, 8.0));
    }

    #[test]
    fn a_history_of_version_2_keeps_its_fights() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("history.db");
        let old = Connection::open(&path).unwrap();
        old.execute_batch(&format!(
            r#"{SCHEMA} {UPGRADE} PRAGMA user_version = 2;
            INSERT INTO imported VALUES ('log');
            INSERT INTO games (id, key, ended, hero, place, turns, tribes, luck, luck_variance)
                VALUES (1, 'a', '2026-12-22 20:00:00', 'HERO_A', 1, 3, '[]', -0.25, 0.1875);
            INSERT INTO rounds VALUES
                (1, 1, -3, 'HERO_B', 1, 2, '[]', '[]', '{{"win":0.25,"tie":0.0,"unsure":[]}}'),
                (1, 2, 0, NULL, 1, 1, '[]', '[]', NULL),
                (1, 3, NULL, NULL, 1, 1, '[]', '[]', NULL);"#
        ))
        .unwrap();
        old.execute(
            "INSERT INTO fights VALUES (1, 1, ?1)",
            [fight().pack().unwrap()],
        )
        .unwrap();
        drop(old);
        for _ in 0..2 {
            let store = Store::open(&path).unwrap();
            let game = store.games(10).unwrap().remove(0);
            assert_eq!((game.favorite, game.duos), (false, false));
            assert_eq!(game.luck, Some(LUCK));
            let rounds = store.rounds(1).unwrap();
            let results: Vec<_> = rounds.iter().map(|round| round.result).collect();
            assert_eq!(results, [Some(-1), Some(0), None]);
            assert_eq!(rounds[0].opponent.as_deref(), Some("HERO_B"));
            assert_eq!(
                (rounds[0].tier, rounds[0].opponent_tier),
                (Some(1), Some(2))
            );
            assert!(store.fight(1, (1, 1)).unwrap().is_some());
            assert!(!store.was_imported("log").unwrap());
        }
    }

    #[test]
    fn averages_join_skins() {
        let folder = tempfile::tempdir().unwrap();
        let mut store = Store::open(&folder.path().join("history.db")).unwrap();
        for (key, hero, place) in [
            ("1", "HERO_A", 1),
            ("2", "HERO_A_SKIN_B", 4),
            ("3", "HERO_C", 1),
        ] {
            store
                .add(&finished(key, hero, place), &at("22 20:00"), |_| None)
                .unwrap();
        }
        let heroes = store.heroes(false).unwrap();
        assert_eq!(
            (heroes[0].name.as_str(), heroes[0].games, heroes[0].place),
            ("HERO_A", 2, 2.5)
        );
        assert_eq!(heroes[1].name, "HERO_C");
        assert_eq!(store.comps(false).unwrap(), []);
    }

    #[test]
    fn a_history_of_version_1_is_kept_and_read_again() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("history.db");
        let old = Connection::open(&path).unwrap();
        old.execute_batch(&format!(
            r#"{SCHEMA} PRAGMA user_version = 1;
            INSERT INTO imported VALUES ('log');
            INSERT INTO games (id, key, ended, hero, place, turns, tribes, luck) VALUES
                (1, 'a', '2026-12-22 20:00:00', 'HERO_A', 1, 3, '[]', -0.25),
                (2, 'b', '2026-12-22 19:00:00', 'HERO_A', 1, 3, '[]', 0);
            INSERT INTO rounds VALUES
                (1, 1, -3, NULL, 1, 1, '[]', '[]', '{{"win":0.25,"tie":0.0,"unsure":[]}}'),
                (1, 2, 5, NULL, 1, 1, '[]', '[]', '{{"win":1,"tie":0,"unsure":[]}}'),
                (1, 3, 5, NULL, 1, 1, '[]', '[]', '{{"win":0.5,"tie":0,"unsure":["X"]}}'),
                (1, 4, 5, NULL, 1, 1, '[]', '[]', NULL),
                (2, 1, 5, NULL, 1, 1, '[]', '[]', '{{"win":0.5,"tie":0,"unsure":["X"]}}');"#
        ))
        .unwrap();
        drop(old);
        for _ in 0..2 {
            let store = Store::open(&path).unwrap();
            let games = store.games(10).unwrap();
            assert_eq!((games[0].luck, games[0].deity), (Some(LUCK), None));
            // Only guesses.
            assert_eq!(games[1].luck, None);
            assert!(!store.was_imported("log").unwrap());
        }
    }

    #[test]
    fn a_newer_history_is_left_alone() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("history.db");
        Store::open(&path)
            .unwrap()
            .0
            .pragma_update(None, "user_version", 99)
            .unwrap();
        assert!(Store::open(&path).is_err());
    }
}
