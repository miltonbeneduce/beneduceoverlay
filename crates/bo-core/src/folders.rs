//! Where this program keeps its files, and how it replaces them.

use std::{
    ffi::OsString,
    fs, io,
    path::{Path, PathBuf},
    sync::atomic::{AtomicU32, Ordering},
    thread,
    time::Duration,
};

const NAME: &str = "BeneduceOverlay";

/// Settings and history: `%APPDATA%\BeneduceOverlay`, or
/// `~/Library/Application Support/BeneduceOverlay` on a Mac.
pub fn data() -> Option<PathBuf> {
    root("APPDATA", "Library/Application Support")
}

/// What can be downloaded again: `%LOCALAPPDATA%\BeneduceOverlay`, or
/// `~/Library/Caches/BeneduceOverlay` on a Mac.
pub fn local() -> Option<PathBuf> {
    root("LOCALAPPDATA", "Library/Caches")
}

fn root(variable: &str, mac: &str) -> Option<PathBuf> {
    let root = if cfg!(target_os = "macos") {
        std::env::home_dir()?.join(mac)
    } else {
        std::env::var_os(variable)?.into()
    };
    Some(root.join(NAME))
}

/// Replaces a file in one step, so a crash never leaves half a file.
///
/// The overlay and the history window may do this with the same file at the same moment. Each
/// writes a file of its own first, and the last one to finish wins.
pub fn replace(file: &Path, content: &[u8]) -> io::Result<()> {
    static NUMBER: AtomicU32 = AtomicU32::new(0);
    if let Some(folder) = file.parent() {
        fs::create_dir_all(folder)?;
    }
    let number = NUMBER.fetch_add(1, Ordering::Relaxed);
    let mut part = OsString::from(file);
    part.push(format!(".{}-{number}.part", std::process::id()));
    let mut result = fs::write(&part, content);
    if result.is_ok() {
        result = fs::rename(&part, file);
        // Windows refuses this for a moment while another program replaces the same file.
        for _ in 0..20 {
            if !matches!(&result, Err(error) if error.kind() == io::ErrorKind::PermissionDenied) {
                break;
            }
            thread::sleep(Duration::from_millis(10));
            result = fs::rename(&part, file);
        }
    }
    if result.is_err() {
        let _ = fs::remove_file(&part);
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn many_can_replace_the_same_file_at_once() {
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("new").join("numbers.json");
        replace(&file, &[0; 50_000]).unwrap();
        thread::scope(|scope| {
            for writer in 1..=8 {
                let file = &file;
                scope.spawn(move || {
                    for _ in 0..25 {
                        replace(file, &[writer; 50_000]).unwrap();
                        // Whoever wrote it, the file is always whole.
                        if let Ok(content) = fs::read(file) {
                            assert_eq!(content, [content[0]; 50_000]);
                        }
                    }
                });
            }
        });
        let left = fs::read_dir(file.parent().unwrap()).unwrap().count();
        assert_eq!(left, 1, "only the file itself is left");
    }
}
