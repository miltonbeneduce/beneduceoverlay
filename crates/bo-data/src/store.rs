//! Downloads the public data, shrinks it and keeps it on disk.
//!
//! Sources are asked at most once every few hours, and only send data again if it changed.

use crate::{
    Bracket,
    cards::{self, Cards, Entry},
    comps::{self, CompStats},
    heroes::{self, HeroStats},
};
use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use std::{
    fs,
    io::{BufReader, Read},
    path::{Path, PathBuf},
    sync::Arc,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

const CARDS_URL: &str = "https://api.hearthstonejson.com/v1/latest/enUS/cards.json";
const STATS_URL: &str = "https://static.zerotoheroes.com/api/bgs";
const PICTURES_URL: &str = "https://art.hearthstonejson.com/v1/bgs/latest/enUS/512x";
/// Where the card is in every picture: left, top, width and height, if the picture is 256 by 388.
pub const PICTURE_AREA: [u32; 4] = [11, 32, 226, 316];
const MAX_PICTURE_BYTES: u64 = 4 * 1024 * 1024;
/// Firestone marks its files as valid for 8 hours.
const REFRESH: Duration = Duration::from_secs(8 * 60 * 60);
const TIMEOUT: Duration = Duration::from_secs(120);
/// Far above the largest file (about 61 MB), so a broken answer cannot fill the memory.
const MAX_BYTES: u64 = 256 * 1024 * 1024;
/// Raised when the stored format changes, so old files are downloaded again.
const FORMAT: u32 = 4;

/// Everything the panels need, for one bracket.
#[derive(Debug, Default)]
pub struct Data {
    pub cards: Cards,
    /// The same cards for the fight simulator.
    pub sim_cards: Arc<Vec<bg_card_db::Card>>,
    pub heroes: Vec<HeroStats>,
    /// The same for Duos, with places from 1 to 4.
    pub duos_heroes: Vec<HeroStats>,
    pub comps: Vec<CompStats>,
}

impl Data {
    pub fn heroes(&self, duos: bool) -> &[HeroStats] {
        if duos {
            &self.duos_heroes
        } else {
            &self.heroes
        }
    }
}

pub struct Store {
    folder: PathBuf,
    agent: ureq::Agent,
}

#[derive(Serialize, Deserialize)]
struct Cached<T> {
    format: u32,
    /// Seconds since 1970 when the source was last asked.
    checked: u64,
    etag: Option<String>,
    data: T,
}

enum Answer {
    Unchanged,
    New {
        etag: Option<String>,
        body: Box<dyn Read>,
    },
}

impl Store {
    pub fn new(folder: PathBuf) -> Self {
        Self {
            folder,
            agent: agent(),
        }
    }

    /// `%LOCALAPPDATA%\BeneduceOverlay\cache`
    pub fn default_folder() -> Option<PathBuf> {
        let base = std::env::var_os("LOCALAPPDATA")?;
        Some(Path::new(&base).join("BeneduceOverlay").join("cache"))
    }

    /// Loads all data, asking the sources only for what is missing or old.
    /// Parts that cannot be loaded stay empty and are listed in the returned errors.
    pub fn load(&self, bracket: Bracket) -> (Data, Vec<anyhow::Error>) {
        let mut errors = Vec::new();
        let list: Vec<Entry> = self.part("cards", CARDS_URL, &mut errors, cards::parse);
        let (cards, sim_cards) = Cards::split(list);
        let mut heroes = |name: &str, folder: &str| {
            self.part(
                &format!("{name}-{}", bracket.0),
                &format!(
                    "{STATS_URL}{folder}/hero-stats/mmr-{}/last-patch/overview-from-hourly.gz.json",
                    bracket.0
                ),
                &mut errors,
                heroes::parse,
            )
        };
        let (heroes, duos_heroes) = (heroes("heroes", ""), heroes("heroes-duos", "/duo"));
        // Golden cards can only be recognised with the card list.
        let comps = if cards.list().is_empty() {
            Vec::new()
        } else {
            self.part(
                "comps",
                &format!("{STATS_URL}/comp-stats/last-patch/overview-from-hourly.gz.json"),
                &mut errors,
                |body| comps::parse(body, &cards),
            )
        };
        let data = Data {
            cards,
            sim_cards: Arc::new(sim_cards),
            heroes,
            duos_heroes,
            comps,
        };
        (data, errors)
    }

    /// The whole card as it looks in the game, as a PNG file. Downloaded once and then kept.
    pub fn picture(&self, card: &str) -> Result<Vec<u8>> {
        // The id becomes part of a path, so allow nothing that could leave the folder.
        if card.is_empty() || !card.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_') {
            bail!("unusual card id {card:?}");
        }
        let file = self.folder.join("cards").join(format!("{card}.png"));
        if let Ok(bytes) = fs::read(&file) {
            return Ok(bytes);
        }
        let response = self
            .agent
            .get(format!("{PICTURES_URL}/{card}.png"))
            .call()?;
        let mut bytes = Vec::new();
        response
            .into_body()
            .into_with_config()
            .limit(MAX_PICTURE_BYTES)
            .reader()
            .read_to_end(&mut bytes)?;
        if !bytes.starts_with(b"\x89PNG") {
            bail!("the picture of {card} is not a PNG file");
        }
        replace(&file, &bytes)?;
        Ok(bytes)
    }

    fn part<T: Serialize + DeserializeOwned>(
        &self,
        name: &str,
        url: &str,
        errors: &mut Vec<anyhow::Error>,
        parse: impl FnOnce(BufReader<Box<dyn Read>>) -> serde_json::Result<Vec<T>>,
    ) -> Vec<T> {
        let file = self.folder.join(format!("{name}.json"));
        let (data, error) = refresh(&file, now(), |etag| self.ask(url, etag), parse);
        errors.extend(error.map(|error| error.context(format!("loading {name}"))));
        data
    }

    fn ask(&self, url: &str, etag: Option<&str>) -> Result<Answer> {
        let mut request = self.agent.get(url);
        if let Some(etag) = etag {
            request = request.header("If-None-Match", etag);
        }
        let response = request.call()?;
        if response.status() == 304 {
            return Ok(Answer::Unchanged);
        }
        if response.status() != 200 {
            bail!("unexpected answer {}", response.status());
        }
        let etag = response.headers().get("etag");
        Ok(Answer::New {
            etag: etag.and_then(|etag| etag.to_str().ok()).map(str::to_owned),
            body: Box::new(
                response
                    .into_body()
                    .into_with_config()
                    .limit(MAX_BYTES)
                    .reader(),
            ),
        })
    }
}

/// Asks servers with a general name, so nothing about the player is sent.
pub fn agent() -> ureq::Agent {
    let tls = ureq::tls::TlsConfig::builder()
        .provider(ureq::tls::TlsProvider::NativeTls)
        .root_certs(ureq::tls::RootCerts::PlatformVerifier)
        .build();
    ureq::Agent::config_builder()
        .tls_config(tls)
        .https_only(true)
        .timeout_global(Some(TIMEOUT))
        .user_agent("battlegrounds-overlay")
        .build()
        .into()
}

pub fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |time| time.as_secs())
}

/// Returns the best data available. A failed refresh keeps the old data and reports the error.
fn refresh<T: Serialize + DeserializeOwned>(
    file: &Path,
    now: u64,
    ask: impl FnOnce(Option<&str>) -> Result<Answer>,
    parse: impl FnOnce(BufReader<Box<dyn Read>>) -> serde_json::Result<Vec<T>>,
) -> (Vec<T>, Option<anyhow::Error>) {
    let cached: Option<Cached<Vec<T>>> = fs::read(file)
        .ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .filter(|cached: &Cached<Vec<T>>| cached.format == FORMAT && !cached.data.is_empty());
    let (old, etag) = match cached {
        Some(cached) if cached.checked <= now && now - cached.checked < REFRESH.as_secs() => {
            return (cached.data, None);
        }
        Some(cached) => (Some(cached.data), cached.etag),
        None => (None, None),
    };
    let fresh = (|| {
        let (etag, data) = match ask(etag.as_deref())? {
            Answer::Unchanged => (etag, None),
            Answer::New { etag, body } => {
                let data = parse(BufReader::with_capacity(64 * 1024, body))?;
                if data.is_empty() {
                    bail!("the source sent no entries");
                }
                (etag, Some(data))
            }
        };
        Ok((etag, data))
    })();
    match fresh {
        Ok((etag, new)) => {
            let Some(data) = new.or(old) else {
                return (Vec::new(), Some(anyhow::anyhow!("no data received")));
            };
            let cached = Cached {
                format: FORMAT,
                checked: now,
                etag,
                data,
            };
            let error = save(file, &cached).err();
            (cached.data, error)
        }
        Err(error) => (old.unwrap_or_default(), Some(error)),
    }
}

fn save(file: &Path, content: &impl Serialize) -> Result<()> {
    replace(file, &serde_json::to_vec(content)?)
}

/// Writes next to the old file first, so a crash never leaves half a file.
pub fn replace(file: &Path, content: &[u8]) -> Result<()> {
    let folder = file.parent().context("cache file without a folder")?;
    fs::create_dir_all(folder)?;
    let part = file.with_extension("part");
    fs::write(&part, content)?;
    fs::rename(&part, file).context("replacing the cached file")
}

#[cfg(test)]
mod tests {
    use super::*;

    const HOUR: u64 = 60 * 60;

    fn new(etag: &str, body: &'static str) -> Result<Answer> {
        Ok(Answer::New {
            etag: Some(etag.into()),
            body: Box::new(body.as_bytes()),
        })
    }

    fn run(
        file: &Path,
        now: u64,
        ask: impl FnOnce(Option<&str>) -> Result<Answer>,
    ) -> (Vec<u32>, bool) {
        let (data, error) = refresh(file, now, ask, serde_json::from_reader);
        (data, error.is_some())
    }

    #[test]
    fn picture_names_cannot_leave_the_folder() {
        let folder = tempfile::tempdir().unwrap();
        let store = Store::new(folder.path().join("cache"));
        fs::write(folder.path().join("secret.png"), "x").unwrap();
        for id in ["", "../../secret", "a/b", "a\\b", "C:secret"] {
            assert!(store.picture(id).is_err(), "{id}");
        }
        fs::create_dir_all(folder.path().join("cache/cards")).unwrap();
        fs::write(folder.path().join("cache/cards/BGS_012.png"), "kept").unwrap();
        assert_eq!(store.picture("BGS_012").unwrap(), b"kept");
    }

    #[test]
    fn asks_rarely_and_survives_failures() {
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("cache").join("numbers.json");
        let never = |_: Option<&str>| -> Result<Answer> { panic!("must not ask") };

        // Nothing stored and no connection.
        assert_eq!(run(&file, 0, |_| bail!("offline")), (vec![], true));
        // First download, then no question for 8 hours.
        assert_eq!(
            run(&file, 0, |etag| {
                assert_eq!(etag, None);
                new("a", "[1]")
            }),
            (vec![1], false)
        );
        assert_eq!(run(&file, 7 * HOUR, never), (vec![1], false));
        // Old data stays when the source fails, sends rubbish or sends nothing.
        assert_eq!(run(&file, 9 * HOUR, |_| bail!("offline")), (vec![1], true));
        assert_eq!(run(&file, 9 * HOUR, |_| new("b", "[1,")), (vec![1], true));
        assert_eq!(run(&file, 9 * HOUR, |_| new("b", "[]")), (vec![1], true));
        // Unchanged data counts as checked.
        assert_eq!(
            run(&file, 9 * HOUR, |etag| {
                assert_eq!(etag, Some("a"));
                Ok(Answer::Unchanged)
            }),
            (vec![1], false)
        );
        assert_eq!(run(&file, 16 * HOUR, never), (vec![1], false));
        assert_eq!(run(&file, 18 * HOUR, |_| new("b", "[2]")), (vec![2], false));
        // A clock that was set back must not block updates.
        assert_eq!(run(&file, HOUR, |_| new("c", "[3]")), (vec![3], false));
        // A damaged file is replaced.
        fs::write(&file, "{").unwrap();
        assert_eq!(
            run(&file, HOUR, |etag| {
                assert_eq!(etag, None);
                new("d", "[4]")
            }),
            (vec![4], false)
        );
    }
}
