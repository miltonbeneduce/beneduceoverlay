//! Everything that talks to Windows.

pub mod canvas;
pub mod codec;
pub mod shell;
pub mod tray;
pub mod window;

/// Where the icon of this program is.
pub const BAR: &str = "tray";
pub const COMPUTER: &str = "PC";
