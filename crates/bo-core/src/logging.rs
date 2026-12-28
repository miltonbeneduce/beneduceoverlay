//! Makes sure Hearthstone writes the log this overlay reads.

use bg_log_watcher::{LoggingUpdate, configure_logging};
use std::{fs, io, path::Path};

#[derive(Debug, PartialEq, Eq)]
pub enum LogSetup {
    Ready,
    /// `log.config` was changed (after a backup). Hearthstone must be restarted.
    RestartNeeded,
}

/// Leaves a working `log.config` alone, whatever its formatting. Otherwise adds what is missing.
pub fn ensure_logging(path: &Path) -> io::Result<LogSetup> {
    match fs::read_to_string(path) {
        Ok(text) if logging_enabled(&text) => return Ok(LogSetup::Ready),
        Ok(_) => {}
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        Err(error) => return Err(error),
    }
    Ok(match configure_logging(path)? {
        LoggingUpdate::AlreadyConfigured => LogSetup::Ready,
        LoggingUpdate::Written { .. } => LogSetup::RestartNeeded,
    })
}

/// Matches are followed in the Power log, and the open screen in the LoadingScreen log.
fn logging_enabled(text: &str) -> bool {
    writes_log(text, "[Power]", true) && writes_log(text, "[LoadingScreen]", false)
}

fn writes_log(text: &str, section: &str, needs_verbose: bool) -> bool {
    let (mut inside, mut file, mut verbose, mut level) = (false, false, !needs_verbose, false);
    for line in text.lines() {
        let line = line.trim().trim_start_matches('\u{feff}');
        if line.starts_with('[') {
            inside = line.eq_ignore_ascii_case(section);
        } else if inside && let Some((key, value)) = line.split_once('=') {
            let on = value.trim().eq_ignore_ascii_case("true");
            match key.trim().to_ascii_lowercase().as_str() {
                "fileprinting" => file = on,
                "verbose" => verbose = on || !needs_verbose,
                "loglevel" => level = value.trim().parse::<u8>().is_ok_and(|level| level >= 1),
                _ => {}
            }
        }
    }
    file && verbose && level
}

/// Whether Hearthstone's 10 MB log limit is lifted. Long matches exceed it many times over.
/// `client.config` sits in the game folder, so this overlay only reads it.
pub fn log_size_unlimited(logs_directory: &Path) -> bool {
    logs_directory
        .parent()
        .and_then(|game| fs::read_to_string(game.join("client.config")).ok())
        .is_some_and(|text| {
            text.lines().any(|line| {
                line.split_once('=').is_some_and(|(key, value)| {
                    key.trim().eq_ignore_ascii_case("FileSizeLimit.Int") && value.trim() == "-1"
                })
            })
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn leaves_a_working_file_untouched() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("log.config");
        let hdt = "[Arena]\r\nLogLevel=1\r\n[Power]\r\nLogLevel=1\r\nFilePrinting=True\r\nVerbose=True\r\n[LoadingScreen]\r\nLogLevel=1\r\nFilePrinting=True\r\nVerbose=False\r\n";
        fs::write(&path, hdt).unwrap();
        assert_eq!(ensure_logging(&path).unwrap(), LogSetup::Ready);
        assert_eq!(fs::read_to_string(&path).unwrap(), hdt);
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);
    }

    #[test]
    fn adds_what_is_missing_and_keeps_the_rest() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("log.config");
        fs::write(&path, "[Arena]\nLogLevel=1\n").unwrap();
        assert_eq!(ensure_logging(&path).unwrap(), LogSetup::RestartNeeded);
        let text = fs::read_to_string(&path).unwrap();
        assert!(text.starts_with("[Arena]\nLogLevel=1\n") && logging_enabled(&text));
        // The original was backed up next to it.
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 2);
        assert_eq!(ensure_logging(&path).unwrap(), LogSetup::Ready);
    }

    /// What version 0.3.1 wrote, so the rating did not show before the first match.
    #[test]
    fn adds_the_log_of_the_open_screen() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("log.config");
        let old = "[Power]\nFilePrinting=true\nLogLevel=1\nVerbose=true\n";
        fs::write(&path, old).unwrap();
        assert_eq!(ensure_logging(&path).unwrap(), LogSetup::RestartNeeded);
        assert_eq!(
            fs::read_to_string(&path).unwrap(),
            format!("{old}[LoadingScreen]\nFilePrinting=true\nLogLevel=1\n")
        );
        assert_eq!(ensure_logging(&path).unwrap(), LogSetup::Ready);
    }

    #[test]
    fn reads_the_size_limit() {
        let dir = tempfile::tempdir().unwrap();
        let logs = dir.path().join("Logs");
        assert!(!log_size_unlimited(&logs));
        fs::write(
            dir.path().join("client.config"),
            "[Log]\nFileSizeLimit.Int=-1\n",
        )
        .unwrap();
        assert!(log_size_unlimited(&logs));
    }
}
