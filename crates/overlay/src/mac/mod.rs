//! Everything that talks to macOS.

pub mod canvas;
pub mod codec;
pub mod shell;
mod toast;
pub mod tray;
pub mod window;

/// Where the icon of this program is.
pub const BAR: &str = "menu bar";
pub const COMPUTER: &str = "Mac";
