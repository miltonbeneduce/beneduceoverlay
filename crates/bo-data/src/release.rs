//! Asks GitHub once a day whether there is a newer version. Downloading it is up to the user.

use crate::store::{agent, now, replace};
use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::{fs, path::Path, time::Duration};

const DAY: Duration = Duration::from_secs(24 * 60 * 60);
const MAX_BYTES: u64 = 1024 * 1024;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct Checked {
    /// Seconds since 1970.
    at: u64,
    latest: Option<String>,
}

#[derive(Deserialize)]
struct Release {
    tag_name: String,
}

/// The latest version if it is newer than `current`. `repository` is the address on GitHub.
pub fn newer(folder: &Path, repository: &str, current: &str) -> Result<Option<String>> {
    let latest = latest(&folder.join("release.json"), now(), || {
        let name = repository
            .strip_prefix("https://github.com/")
            .context("not a GitHub repository")?;
        let url = format!("https://api.github.com/repos/{name}/releases/latest");
        match agent().get(url).call() {
            Ok(answer) => {
                let body = answer.into_body().into_with_config().limit(MAX_BYTES);
                Ok(Some(serde_json::from_reader(body.reader())?))
            }
            // Nothing was released yet.
            Err(ureq::Error::StatusCode(404)) => Ok(None),
            Err(error) => Err(error.into()),
        }
    })?;
    Ok(latest.filter(
        |latest| matches!((numbers(latest), numbers(current)), (Some(new), Some(old)) if new > old),
    ))
}

fn latest(
    file: &Path,
    now: u64,
    ask: impl FnOnce() -> Result<Option<Release>>,
) -> Result<Option<String>> {
    let known: Option<Checked> = fs::read(file)
        .ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok());
    if let Some(known) = known
        && known.at <= now
        && now - known.at < DAY.as_secs()
    {
        return Ok(known.latest);
    }
    let checked = Checked {
        at: now,
        latest: ask()?.map(|release| release.tag_name),
    };
    replace(file, &serde_json::to_vec(&checked)?)?;
    Ok(checked.latest)
}

/// `v0.2.1` as numbers. Anything else, such as a test version, is `None`.
fn numbers(version: &str) -> Option<[u32; 3]> {
    let mut parts = version.strip_prefix('v').unwrap_or(version).split('.');
    let mut next = || parts.next()?.parse().ok();
    let numbers = [next()?, next()?, next()?];
    parts.next().is_none().then_some(numbers)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compares_versions_as_numbers() {
        assert!(numbers("v0.10.0") > numbers("0.9.3"));
        assert_eq!(numbers("v1.2.3"), Some([1, 2, 3]));
        for odd in ["", "v1.2", "1.2.3-beta", "1.2.3.4", "latest"] {
            assert_eq!(numbers(odd), None, "{odd}");
        }
    }

    #[test]
    fn asks_once_a_day() {
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("release.json");
        let found = |tag: &str| {
            let tag_name = tag.to_owned();
            move || Ok(Some(Release { tag_name }))
        };
        let day = DAY.as_secs();
        assert_eq!(latest(&file, 5, || Ok(None)).unwrap(), None);
        assert_eq!(latest(&file, day, found("v2.0.0")).unwrap(), None);
        let new = Some("v2.0.0".to_owned());
        assert_eq!(latest(&file, day + 5, found("v2.0.0")).unwrap(), new);
        assert_eq!(latest(&file, day + 9, || unreachable!()).unwrap(), new);
        assert!(latest(&file, 3 * day, || anyhow::bail!("offline")).is_err());
    }
}
