//! Which screen of the game is open, and the player's region. Read from the game's own small logs.

use std::{
    fs::{self, File},
    io::{Read, Seek, SeekFrom},
    path::{Path, PathBuf},
};

/// Follows the newest game session.
#[derive(Default)]
pub struct SceneLog {
    folder: PathBuf,
    /// How much of `LoadingScreen.log` was read.
    read: u64,
    battlegrounds: Option<bool>,
}

impl SceneLog {
    /// Whether the Battlegrounds screen is open. `None` if the game does not log it.
    pub fn in_battlegrounds(&mut self, logs: &Path) -> Option<bool> {
        let folder = newest_session(logs)?;
        if folder != self.folder {
            *self = Self {
                folder,
                ..Self::default()
            };
        }
        let mut file = File::open(self.folder.join("LoadingScreen.log")).ok()?;
        file.seek(SeekFrom::Start(self.read)).ok()?;
        let mut new = Vec::new();
        file.read_to_end(&mut new).ok()?;
        // The last line may still be incomplete.
        let complete = new
            .iter()
            .rposition(|&byte| byte == b'\n')
            .map_or(0, |i| i + 1);
        self.read += complete as u64;
        for line in String::from_utf8_lossy(&new[..complete]).lines() {
            if let Some((_, mode)) = line
                .split_once("currMode=")
                .or_else(|| line.split_once("nextMode="))
            {
                let mode = mode.split_whitespace().next();
                self.battlegrounds = Some(line.contains("currMode=") && mode == Some("BACON"));
            }
        }
        self.battlegrounds
    }
}

/// Region code of the running game, such as `EU`.
pub fn region(logs: &Path) -> Option<String> {
    let text = fs::read(newest_session(logs)?.join("Hearthstone.log")).ok()?;
    let marker = b"Region: ";
    let start = text.windows(marker.len()).position(|part| part == marker)? + marker.len();
    let code = text[start..].iter().take(4);
    let code: String = code
        .map(|&byte| char::from(byte))
        .take_while(char::is_ascii_uppercase)
        .collect();
    (code.len() >= 2).then_some(code)
}

/// Session folders are named after the time they were created.
fn newest_session(logs: &Path) -> Option<PathBuf> {
    sessions(logs).pop()
}

/// All session folders, oldest first.
pub fn sessions(logs: &Path) -> Vec<PathBuf> {
    let mut folders: Vec<PathBuf> = fs::read_dir(logs)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|entry| {
            entry
                .file_name()
                .to_string_lossy()
                .starts_with("Hearthstone_")
        })
        .map(|entry| entry.path())
        .collect();
    folders.sort_unstable();
    folders
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    #[test]
    fn follows_the_newest_session() {
        let logs = tempfile::tempdir().unwrap();
        let mut scene = SceneLog::default();
        assert_eq!(scene.in_battlegrounds(logs.path()), None);
        let session = |name: &str| {
            let folder = logs.path().join(name);
            fs::create_dir(&folder).unwrap();
            fs::write(folder.join("Hearthstone.log"), "x\nI 1 Region: EU\n").unwrap();
            File::create(folder.join("LoadingScreen.log")).unwrap()
        };
        let mut log = session("Hearthstone_2026_01_01_10_00_00");
        assert_eq!(scene.in_battlegrounds(logs.path()), None);
        log.write_all(b"D 1 OnSceneLoaded() - prevMode=HUB currMode=BACON\nD 2 nextMo")
            .unwrap();
        assert_eq!(scene.in_battlegrounds(logs.path()), Some(true));
        log.write_all(b"de=GAMEPLAY m_phase=INVALID\n").unwrap();
        assert_eq!(scene.in_battlegrounds(logs.path()), Some(false));
        session("Hearthstone_2026_01_01_12_00_00");
        assert_eq!(scene.in_battlegrounds(logs.path()), None);
        assert_eq!(region(logs.path()).as_deref(), Some("EU"));
        assert_eq!(sessions(logs.path()).len(), 2);
    }
}
