use std::{
    env, fs,
    io::{self, Write},
    path::{Path, PathBuf},
};

const POWER_KEYS: &[&str] = &["FilePrinting=true", "LogLevel=1", "Verbose=true"];
/// Local change: the small log that names the open screen.
const SCREEN_KEYS: &[&str] = &["FilePrinting=true", "LogLevel=1"];

#[derive(Debug, PartialEq, Eq)]
pub enum LoggingUpdate {
    AlreadyConfigured,
    Written { backup: Option<PathBuf> },
}

pub fn default_log_config() -> Option<PathBuf> {
    // Local change: where the game keeps this file on a Mac.
    if cfg!(target_os = "macos") {
        let preferences = env::home_dir()?.join("Library/Preferences");
        return Some(preferences.join("Blizzard/Hearthstone/log.config"));
    }
    env::var_os("LOCALAPPDATA")
        .map(|path| PathBuf::from(path).join("Blizzard/Hearthstone/log.config"))
}

pub fn discover_logs() -> Option<PathBuf> {
    #[cfg(windows)]
    {
        use winreg::{
            RegKey,
            enums::{HKEY_LOCAL_MACHINE, KEY_READ, KEY_WOW64_32KEY, KEY_WOW64_64KEY},
        };
        let root = RegKey::predef(HKEY_LOCAL_MACHINE);
        for view in [KEY_WOW64_32KEY, KEY_WOW64_64KEY] {
            if let Ok(key) = root.open_subkey_with_flags(
                "SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\Hearthstone",
                KEY_READ | view,
            ) && let Ok(install) = key.get_value::<std::ffi::OsString, _>("InstallLocation")
            {
                let logs = PathBuf::from(install).join("Logs");
                if logs.is_dir() {
                    return Some(logs);
                }
            }
        }
    }
    #[cfg(target_os = "macos")]
    return mac_install().map(|folder| folder.join("Logs"));
    #[cfg(not(target_os = "macos"))]
    env::var_os("ProgramFiles(x86)")
        .map(|path| PathBuf::from(path).join("Hearthstone/Logs"))
        .filter(|path| path.is_dir())
}

/// Local change: finds the game on a Mac.
///
/// The folder with `Hearthstone.app`, if the game already wrote logs there.
#[cfg(target_os = "macos")]
fn mac_install() -> Option<PathBuf> {
    use std::{
        process::Command,
        sync::Mutex,
        time::{Duration, Instant},
    };
    let has_logs = |folder: &PathBuf| folder.join("Logs").is_dir();
    let usual = PathBuf::from("/Applications/Hearthstone");
    if has_logs(&usual) {
        return Some(usual);
    }
    // Asking Spotlight starts a program, so do that only now and then.
    static FOUND: Mutex<Option<(Instant, Option<PathBuf>)>> = Mutex::new(None);
    let mut found = FOUND.lock().unwrap_or_else(|error| error.into_inner());
    if let Some((asked, folder)) = &*found
        && asked.elapsed() < Duration::from_secs(30)
    {
        return folder.clone().filter(has_logs);
    }
    let answer = Command::new("/usr/bin/mdfind")
        .arg("kMDItemCFBundleIdentifier == 'unity.Blizzard Entertainment.Hearthstone'")
        .output();
    let folder = answer.ok().and_then(|answer| {
        String::from_utf8_lossy(&answer.stdout)
            .lines()
            .filter_map(|app| Some(Path::new(app).parent()?.to_owned()))
            .find(has_logs)
    });
    *found = Some((Instant::now(), folder.clone()));
    folder
}

pub fn configure_logging(path: &Path) -> io::Result<LoggingUpdate> {
    let previous = match fs::read_to_string(path) {
        Ok(previous) => Some(previous),
        Err(error) if error.kind() == io::ErrorKind::NotFound => None,
        Err(error) => return Err(error),
    };
    let original = previous.as_deref().unwrap_or("");
    let updated = configure_section(original, "[Power]", POWER_KEYS);
    let updated = configure_section(&updated, "[LoadingScreen]", SCREEN_KEYS);
    if updated == original {
        return Ok(LoggingUpdate::AlreadyConfigured);
    }
    let parent = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    fs::create_dir_all(parent)?;
    let backup = if previous.is_some() {
        let mut backup = tempfile::Builder::new()
            .prefix("log.config.")
            .suffix(".bak")
            .tempfile_in(parent)?;
        backup.write_all(original.as_bytes())?;
        backup.as_file().sync_all()?;
        Some(backup.keep()?.1)
    } else {
        None
    };
    let mut output = tempfile::NamedTempFile::new_in(parent)?;
    output.write_all(updated.as_bytes())?;
    output.as_file().sync_all()?;
    output.persist(path)?;
    Ok(LoggingUpdate::Written { backup })
}

fn configure_section(original: &str, name: &str, keys: &[&str]) -> String {
    let newline = if original.contains("\r\n") {
        "\r\n"
    } else {
        "\n"
    };
    let mut output = String::with_capacity(original.len() + 80);
    let mut in_section = false;
    let mut found = false;
    let mut seen = vec![false; keys.len()];
    let add_missing = |output: &mut String, seen: &[bool]| {
        for (assignment, seen) in keys.iter().zip(seen) {
            if !seen {
                output.push_str(assignment);
                output.push_str(newline);
            }
        }
    };
    for line in original.lines() {
        let trimmed = line.trim().trim_start_matches('\u{feff}');
        if trimmed.starts_with('[') && trimmed.ends_with(']') {
            if in_section {
                add_missing(&mut output, &seen);
            }
            in_section = trimmed.eq_ignore_ascii_case(name);
            found |= in_section;
            seen.fill(false);
        }
        if in_section
            && let Some((key, _)) = trimmed.split_once('=')
            && let Some(index) = keys.iter().position(|assignment| {
                assignment
                    .split_once('=')
                    .is_some_and(|(expected, _)| key.trim().eq_ignore_ascii_case(expected))
            })
        {
            output.push_str(keys[index]);
            seen[index] = true;
        } else {
            output.push_str(line);
        }
        output.push_str(newline);
    }
    if !found {
        output.push_str(name);
        output.push_str(newline);
    }
    if in_section || !found {
        add_missing(&mut output, &seen);
    }
    output
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preserves_unrelated_config_and_creates_backup_only_on_change() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("log.config");
        let original = "[Decks]\r\nVerbose=false\r\n[Power]\r\nLogLevel=0\r\n[Power]\r\nFilePrinting=false\r\n";
        fs::write(&path, original).unwrap();
        let LoggingUpdate::Written {
            backup: Some(backup),
        } = configure_logging(&path).unwrap()
        else {
            panic!("the previous config should be backed up");
        };
        assert_eq!(fs::read_to_string(backup).unwrap(), original);
        let updated = fs::read_to_string(&path).unwrap();
        assert!(updated.starts_with("[Decks]\r\nVerbose=false\r\n"));
        // Local change: twice for the Power log, and once for the open screen.
        assert_eq!(updated.matches("FilePrinting=true").count(), 3);
        assert!(updated.ends_with("[LoadingScreen]\r\nFilePrinting=true\r\nLogLevel=1\r\n"));
        assert_eq!(
            configure_logging(&path).unwrap(),
            LoggingUpdate::AlreadyConfigured
        );
    }
}
