//! Offline extraction of every recorded fight from a saved Power.log.

use crate::{Change, Combat, Tracker};
use std::io::BufRead;

#[derive(Debug, Clone)]
pub struct RecordedMatch {
    pub match_number: u32,
    pub mode: String,
    pub fights: Vec<Combat>,
}

/// Replays a Power.log and returns the fights of every Battlegrounds match in it.
pub fn matches(mut log: impl BufRead) -> std::io::Result<Vec<RecordedMatch>> {
    let mut tracker = Tracker::default();
    let mut matches: Vec<RecordedMatch> = Vec::new();
    let mut line = Vec::new();
    let store = |tracker: &Tracker, matches: &mut Vec<RecordedMatch>| {
        if tracker.fights().is_empty() {
            return;
        }
        let number = tracker.match_number();
        match matches.last_mut() {
            Some(last) if last.match_number == number => {
                last.fights.clone_from(&tracker.fights().to_vec());
            }
            _ => matches.push(RecordedMatch {
                match_number: number,
                mode: tracker.mode().to_owned(),
                fights: tracker.fights().to_vec(),
            }),
        }
    };
    loop {
        line.clear();
        if log.read_until(b'\n', &mut line)? == 0 {
            break;
        }
        let before = tracker.match_number();
        let bytes = line.strip_suffix(b"\n").unwrap_or(&line);
        let bytes = bytes.strip_suffix(b"\r").unwrap_or(bytes);
        // A new match clears the previous fights, so keep them first.
        if bytes.windows(11).any(|window| window == b"CREATE_GAME") {
            store(&tracker, &mut matches);
        }
        let change = tracker.ingest(bytes);
        if change != Change::None && tracker.match_number() == before {
            store(&tracker, &mut matches);
        }
    }
    store(&tracker, &mut matches);
    Ok(matches)
}
