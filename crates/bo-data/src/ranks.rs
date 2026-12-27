//! Blizzard's public leaderboard, to find the rating of strong opponents by name.

use crate::store::{now, replace};
use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::{collections::HashMap, fs, path::Path, thread, time::Duration};

const URL: &str = "https://hearthstone.blizzard.com/en-us/api/community/leaderboardsData";
/// The list changes slowly, and asking for all of it takes hundreds of requests.
const REFRESH_SECONDS: u64 = 24 * 60 * 60;
const PAUSE: Duration = Duration::from_millis(250);
/// The lobby holds players of similar strength. Below this distance to the weakest player on the
/// list nobody in the lobby is on it, so it is not worth loading.
const REACH: i32 = 1_500;
const MAX_PAGES: u32 = 500;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Rank {
    pub rank: u32,
    pub rating: i32,
}

/// Players by name in lower case. Names are not unique, so ambiguous ones are left out.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Ranks {
    checked: u64,
    region: String,
    /// Rating of the weakest player on the list.
    lowest: i32,
    /// Whether all pages were loaded.
    complete: bool,
    players: HashMap<String, Rank>,
}

#[derive(Deserialize)]
struct Page {
    leaderboard: Board,
}

#[derive(Deserialize)]
struct Board {
    #[serde(default)]
    rows: Vec<Entry>,
    pagination: Pagination,
}

#[derive(Deserialize)]
struct Entry {
    rank: u32,
    accountid: Option<String>,
    rating: i32,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Pagination {
    total_pages: u32,
}

impl Ranks {
    pub fn get(&self, name: &str) -> Option<Rank> {
        // The game shows `Name` or `Name#1234`.
        let name = name.split('#').next()?.to_lowercase();
        self.players.get(&name).copied()
    }

    /// The lowest rating on the public list.
    pub fn lowest(&self) -> i32 {
        self.lowest
    }

    /// The leaderboard of a region for Solo or Duos, for a player with this rating. `folder` keeps
    /// a copy.
    pub fn load(folder: &Path, region: &str, rating: i32, duos: bool) -> Result<Self> {
        let agent = crate::store::agent();
        let (file, board) = if duos {
            ("ranks-duos.json", "battlegroundsduo")
        } else {
            ("ranks.json", "battlegrounds")
        };
        Self::load_with(&folder.join(file), region, rating, PAUSE, |region, page| {
            let url = format!("{URL}?region={region}&leaderboardId={board}&page={page}");
            let mut body = agent.get(url).call()?.into_body();
            Ok(serde_json::from_reader(body.as_reader())?)
        })
    }

    fn load_with(
        file: &Path,
        region: &str,
        rating: i32,
        pause: Duration,
        ask: impl Fn(&str, u32) -> Result<Page>,
    ) -> Result<Self> {
        let region = match region {
            "US" | "EU" | "CN" => region,
            // Korea, Taiwan and Southeast Asia share one server.
            _ => "AP",
        };
        let stored: Option<Self> = fs::read(file)
            .ok()
            .and_then(|bytes| serde_json::from_slice(&bytes).ok());
        let in_reach = |lowest: i32| rating + REACH >= lowest;
        if let Some(stored) = stored
            && stored.region == region
            && now().abs_diff(stored.checked) < REFRESH_SECONDS
            && (stored.complete || !in_reach(stored.lowest))
        {
            return Ok(stored);
        }
        let first = ask(region, 1)?.leaderboard;
        let pages = first.pagination.total_pages.min(MAX_PAGES);
        let last = ask(region, pages.max(1))?.leaderboard;
        let lowest = last.rows.last().context("the leaderboard is empty")?.rating;
        let complete = in_reach(lowest);
        let mut rows = Vec::new();
        if complete {
            rows.extend(first.rows);
            for page in 2..pages {
                thread::sleep(pause);
                rows.extend(ask(region, page)?.leaderboard.rows);
            }
            if pages > 1 {
                rows.extend(last.rows);
            }
        }
        let mut players: HashMap<String, Option<Rank>> = HashMap::new();
        for row in rows {
            let Some(name) = row.accountid else {
                continue;
            };
            let rank = Rank {
                rank: row.rank,
                rating: row.rating,
            };
            players
                .entry(name.to_lowercase())
                // The list may move while it is read, which shows one player twice.
                .and_modify(|known| {
                    *known = known.filter(|known| known.rank.abs_diff(rank.rank) <= 25);
                })
                .or_insert(Some(rank));
        }
        let ranks = Self {
            checked: now(),
            region: region.to_owned(),
            lowest,
            complete,
            players: players
                .into_iter()
                .filter_map(|(name, rank)| Some((name, rank?)))
                .collect(),
        };
        replace(file, &serde_json::to_vec(&ranks)?)?;
        Ok(ranks)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    fn page(number: u32) -> Page {
        let row = |rank: u32, name: &str| {
            format!(
                r#"{{"rank":{rank},"accountid":"{name}","rating":{}}}"#,
                12_000 - rank * 10
            )
        };
        let rows = match number {
            1 => [row(1, "Ann"), row(2, "Bob")],
            2 => [row(2, "Bob"), row(50, "Twin")],
            _ => [row(100, "Twin"), row(200, "Zed")],
        };
        let text = format!(
            r#"{{"seasonId":1,"leaderboard":{{"rows":[{}],"pagination":{{"totalPages":3,"totalSize":6}}}}}}"#,
            rows.join(",")
        );
        serde_json::from_str(&text).unwrap()
    }

    #[test]
    fn loads_everything_once_and_only_for_strong_players() {
        let folder = tempfile::tempdir().unwrap();
        let asked = Cell::new(0);
        let load = |rating| {
            asked.set(0);
            let ask = |region: &str, number| {
                assert_eq!(region, "AP");
                asked.set(asked.get() + 1);
                Ok(page(number))
            };
            let file = folder.path().join("ranks.json");
            let ranks = Ranks::load_with(&file, "KR", rating, Duration::ZERO, ask).unwrap();
            (ranks, asked.get())
        };
        // The weakest on the list has 10,000.
        let (ranks, requests) = load(4_500);
        assert_eq!(ranks.lowest(), 10_000);
        assert_eq!((ranks.get("Ann"), requests), (None, 2));
        assert_eq!(load(4_600).1, 0);
        let (ranks, requests) = load(9_000);
        assert_eq!(requests, 3);
        let ann = Rank {
            rank: 1,
            rating: 11_990,
        };
        assert_eq!(ranks.get("ann#1234"), Some(ann));
        assert_eq!(ranks.get("Bob").map(|bob| bob.rank), Some(2));
        assert_eq!(ranks.get("Twin"), None, "two players share this name");
        assert_eq!(load(9_100).1, 0);
    }
}
