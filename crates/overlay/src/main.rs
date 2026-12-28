#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod browser;
mod canvas;
mod comps;
mod counters;
mod heroes;
mod history;
mod lobby;
mod odds;
mod opponents;
mod pictures;
#[cfg(test)]
mod preview;
mod profile;
mod ratings;
mod recap;
mod session;
mod source;
mod stats;
mod table;
mod tray;
mod window;

use anyhow::{Context, Result, bail};
use std::path::PathBuf;
use windows::{
    Win32::UI::WindowsAndMessaging::{MB_ICONERROR, MB_OK, MessageBoxW},
    core::{HSTRING, w},
};

pub struct Options {
    /// Saved log to play instead of following the game.
    pub replay: Option<PathBuf>,
    pub speed: f32,
}

fn options() -> Result<Options> {
    let mut options = Options {
        replay: None,
        speed: 1.0,
    };
    let mut args = std::env::args_os().skip(1);
    while let Some(arg) = args.next() {
        let value = args.next().context("missing value after option")?;
        match arg.to_str() {
            Some("--replay") => options.replay = Some(value.into()),
            Some("--speed") => {
                options.speed = value
                    .to_str()
                    .and_then(|text| text.parse().ok())
                    .filter(|speed: &f32| speed.is_finite() && *speed > 0.0)
                    .context("--speed needs a number above 0")?;
            }
            _ => bail!("unknown option {}", arg.display()),
        }
    }
    Ok(options)
}

fn main() {
    if let Err(error) = options().and_then(app::run) {
        eprintln!("{error:#}");
        // SAFETY: both strings are valid and null-terminated.
        unsafe {
            MessageBoxW(
                None,
                &HSTRING::from(format!("{error:#}")),
                w!("Beneduce Overlay"),
                MB_OK | MB_ICONERROR,
            );
        }
        std::process::exit(1);
    }
}
