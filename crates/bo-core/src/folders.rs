//! Where this program keeps its files.

use std::path::PathBuf;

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
