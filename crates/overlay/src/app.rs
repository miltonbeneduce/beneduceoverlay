//! The window thread: message loop, timer, tray and panel.

use crate::{
    Options,
    canvas::Painter,
    counters::Counters,
    source::{self, Shared},
    tray::{self, Command, Tray, WM_TRAY},
    window::{self, GameState, GameWindow, Panel},
};
use anyhow::{Context, Result};
use bg_log_watcher::{default_log_config, discover_logs};
use bo_core::{
    game::Stage,
    layout,
    logging::{LogSetup, ensure_power_logging, log_size_unlimited},
    settings::{self, Settings},
};
use std::{
    cell::RefCell,
    path::PathBuf,
    sync::OnceLock,
    time::{Duration, Instant},
};
use windows::{
    Win32::{
        Foundation::{ERROR_ALREADY_EXISTS, GetLastError, HWND, LPARAM, LRESULT, WPARAM},
        System::{
            LibraryLoader::GetModuleHandleW, SystemInformation::GetLocalTime,
            Threading::CreateMutexW,
        },
        UI::{
            HiDpi::{DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetProcessDpiAwarenessContext},
            Shell::ShellExecuteW,
            WindowsAndMessaging::{
                CreateWindowExW, DefWindowProcW, DispatchMessageW, GetMessageW, MSG, PostMessageW,
                PostQuitMessage, RegisterClassW, RegisterWindowMessageW, SW_SHOWNORMAL, SetTimer,
                TranslateMessage, WINDOW_EX_STYLE, WM_APP, WM_CONTEXTMENU, WM_DESTROY,
                WM_LBUTTONUP, WM_RBUTTONUP, WM_TIMER, WNDCLASSW, WS_POPUP,
            },
        },
    },
    core::{HSTRING, PCWSTR, w},
};

const CLASS: PCWSTR = w!("BeneduceOverlay");
const WM_UPDATE: u32 = WM_APP + 2;
const TICK: usize = 1;
/// How often the overlay checks where the game window is.
const ACTIVE_MS: u32 = 100;
const WAITING_MS: u32 = 1000;
const CLOSE_AFTER: Duration = Duration::from_secs(5);

struct App {
    hwnd: HWND,
    settings: Settings,
    /// `None` keeps settings in memory only, so a broken file is never overwritten.
    settings_path: Option<PathBuf>,
    replaying: bool,
    shared: Shared,
    painter: Painter,
    panel: Panel,
    shown: Option<Counters>,
    size: (i32, i32),
    tray: Tray,
    game_seen: Option<Instant>,
    tick_ms: u32,
}

thread_local! {
    static APP: RefCell<Option<App>> = const { RefCell::new(None) };
}

/// Skips quietly when the app is busy: a nested message loop may deliver messages meanwhile.
fn with_app<T>(run: impl FnOnce(&mut App) -> T) -> Option<T> {
    APP.with(|app| app.try_borrow_mut().ok()?.as_mut().map(run))
}

pub fn run(options: Options) -> Result<()> {
    // SAFETY: called first, before any window exists.
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    }
    let replaying = options.replay.is_some();
    // The mutex handle stays open until the process ends.
    // SAFETY: the name is a valid null-terminated string.
    let _instance = unsafe { CreateMutexW(None, false, w!("BeneduceOverlay.Running"))? };
    // SAFETY: reads the error set by the call above.
    if !replaying && unsafe { GetLastError() } == ERROR_ALREADY_EXISTS {
        anyhow::bail!("BeneduceOverlay is already running. Look for its icon in the tray.");
    }

    let path = settings::default_path();
    let (settings, settings_path, problem) = match path.as_deref().map(Settings::load) {
        Some(Ok(settings)) => (settings, path, None),
        Some(Err(error)) => (Settings::default(), None, Some(format!("{error:#}"))),
        None => (Settings::default(), None, None),
    };

    let hwnd = create_window()?;
    let shared = Shared::new();
    let app = App {
        hwnd,
        tray: Tray::new(hwnd, settings.accent_rgb())?,
        settings,
        settings_path,
        replaying,
        shared: shared.clone(),
        painter: Painter::new()?,
        panel: Panel::new(CLASS)?,
        shown: None,
        size: (0, 0),
        game_seen: None,
        tick_ms: 0,
    };
    if let Some(problem) = problem {
        app.tray
            .notify(&format!("Using default settings. {problem}"));
    }

    let target = hwnd.0 as isize;
    let wake = move || post(target, WM_UPDATE);
    if let Some(path) = options.replay {
        source::replay(path, options.speed, shared, wake, move |result| {
            if let Err(error) = result {
                eprintln!("replay failed: {error}");
            }
            post(target, WM_DESTROY);
        });
    } else {
        check_logging(&app.tray);
        source::follow_live(shared, wake);
    }

    APP.with(|slot| *slot.borrow_mut() = Some(app));
    with_app(App::tick);
    let mut message = MSG::default();
    // SAFETY: standard message loop; `message` outlives every call.
    unsafe {
        while GetMessageW(&mut message, None, 0, 0).0 > 0 {
            let _ = TranslateMessage(&message);
            DispatchMessageW(&message);
        }
    }
    // Dropping the app removes the tray icon and the panel.
    let app = APP.with(|slot| slot.borrow_mut().take());
    drop(app);
    Ok(())
}

fn post(target: isize, message: u32) {
    // SAFETY: posting to a closed window fails harmlessly.
    let _ = unsafe { PostMessageW(Some(HWND(target as *mut _)), message, WPARAM(0), LPARAM(0)) };
}

fn create_window() -> Result<HWND> {
    // SAFETY: the class name and window procedure stay valid for the whole process.
    unsafe {
        let instance = GetModuleHandleW(None)?.into();
        let class = WNDCLASSW {
            lpfnWndProc: Some(window_proc),
            hInstance: instance,
            lpszClassName: CLASS,
            ..Default::default()
        };
        if RegisterClassW(&class) == 0 {
            return Err(windows::core::Error::from_thread()).context("cannot register window");
        }
        // Never shown. It owns the tray icon and receives messages.
        Ok(CreateWindowExW(
            WINDOW_EX_STYLE(0),
            CLASS,
            w!("BeneduceOverlay"),
            WS_POPUP,
            0,
            0,
            0,
            0,
            None,
            None,
            Some(instance),
            None,
        )?)
    }
}

fn check_logging(tray: &Tray) {
    let setup = default_log_config().map(|path| ensure_power_logging(&path));
    match setup {
        Some(Ok(LogSetup::RestartNeeded)) => {
            tray.notify("Game logging is now switched on. Restart Hearthstone once.");
        }
        Some(Err(error)) => tray.notify(&format!("Cannot switch on game logging: {error}")),
        Some(Ok(LogSetup::Ready)) | None => {
            if discover_logs().is_some_and(|logs| !log_size_unlimited(&logs)) {
                tray.notify(
                    "Hearthstone limits its log size, so the overlay may stop during long matches.",
                );
            }
        }
    }
}

impl App {
    fn tick(&mut self) {
        let game = self.find_game();
        let interval = if self.game_seen.is_some() {
            ACTIVE_MS
        } else {
            WAITING_MS
        };
        if interval != self.tick_ms {
            self.tick_ms = interval;
            // SAFETY: replaces this window's own timer.
            unsafe { SetTimer(Some(self.hwnd), TICK, interval, None) };
        }
        if let Err(error) = self.refresh(game) {
            eprintln!("drawing failed: {error:#}");
        }
    }

    fn find_game(&mut self) -> Option<GameWindow> {
        if self.replaying {
            self.game_seen = Some(Instant::now());
            return Some(window::primary_screen());
        }
        match window::find_game() {
            GameState::Closed => {
                if self
                    .game_seen
                    .is_some_and(|seen| seen.elapsed() >= CLOSE_AFTER)
                {
                    self.game_seen = None;
                    if self.settings.close_with_game {
                        // SAFETY: ends this thread's message loop.
                        unsafe { PostQuitMessage(0) };
                    }
                }
                None
            }
            GameState::Minimized => {
                self.game_seen = Some(Instant::now());
                None
            }
            GameState::Open(game) => {
                self.game_seen = Some(Instant::now());
                (game.foreground || !self.settings.hide_in_background).then_some(game)
            }
        }
    }

    fn refresh(&mut self, game: Option<GameWindow>) -> Result<()> {
        let Some(game) = game else {
            self.panel.hide();
            return Ok(());
        };
        let latest = self.shared.get();
        let (now, quiet) = if self.replaying {
            (latest.clock, Duration::ZERO)
        } else {
            (local_time_ms(), latest.last_line.elapsed())
        };
        let scale = layout::scale(game.area, self.settings.scale);
        let stage = latest.view.stage_after(quiet);
        // APM changes with every tick of the clock, so only look at whole seconds.
        let now = now / 1000 * 1000;
        let Some(counters) = Counters::new(&latest.view, stage, &self.settings, now, scale) else {
            self.panel.hide();
            return Ok(());
        };
        let bitmap = if self.shown.as_ref() == Some(&counters) {
            None
        } else {
            let bitmap = counters.draw(&self.painter)?;
            self.size = (bitmap.width, bitmap.height);
            Some(bitmap)
        };
        self.panel.show(
            layout::counters(game.area, self.size, scale),
            bitmap.as_ref(),
        )?;
        self.shown = Some(counters);
        Ok(())
    }

    fn status(&self) -> &'static str {
        if self.game_seen.is_none() {
            return "Waiting for Hearthstone";
        }
        match self.shared.get().view.stage {
            Stage::Idle | Stage::GameOver => "Waiting for a Battlegrounds match",
            _ => "Following your match",
        }
    }

    fn command(&mut self, command: Command) {
        match command {
            Command::ToggleTurn => self.settings.panels.turn ^= true,
            Command::ToggleApm => self.settings.panels.apm ^= true,
            Command::ToggleBackground => self.settings.hide_in_background ^= true,
            Command::OpenSettings => {}
            Command::Quit => {
                // SAFETY: ends this thread's message loop.
                unsafe { PostQuitMessage(0) };
                return;
            }
        }
        if let Some(path) = &self.settings_path
            && let Err(error) = self.settings.save(path)
        {
            self.tray.notify(&format!("Cannot save settings: {error}"));
        }
        if command == Command::OpenSettings
            && let Some(folder) = settings::default_path().as_deref().and_then(|p| p.parent())
        {
            // SAFETY: opens a folder in Explorer; all strings are valid.
            unsafe {
                ShellExecuteW(
                    None,
                    w!("open"),
                    &HSTRING::from(folder),
                    None,
                    None,
                    SW_SHOWNORMAL,
                );
            }
        }
        self.tick();
    }
}

fn local_time_ms() -> u32 {
    // SAFETY: no arguments.
    let now = unsafe { GetLocalTime() };
    ((u32::from(now.wHour) * 60 + u32::from(now.wMinute)) * 60 + u32::from(now.wSecond)) * 1000
        + u32::from(now.wMilliseconds)
}

fn open_menu(hwnd: HWND) {
    // The app is not borrowed while the menu runs, so the overlay keeps updating behind it.
    let Some((settings, status)) = with_app(|app| (app.settings.clone(), app.status())) else {
        return;
    };
    match tray::menu(hwnd, &settings, status) {
        Ok(Some(command)) => {
            with_app(|app| app.command(command));
        }
        Ok(None) => {}
        Err(error) => eprintln!("menu failed: {error:#}"),
    }
}

/// Sent by Explorer when the taskbar is created again.
fn taskbar_created() -> u32 {
    static MESSAGE: OnceLock<u32> = OnceLock::new();
    // SAFETY: the name is a valid null-terminated string.
    *MESSAGE.get_or_init(|| unsafe { RegisterWindowMessageW(w!("TaskbarCreated")) })
}

extern "system" fn window_proc(hwnd: HWND, message: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match message {
        WM_TIMER | WM_UPDATE => {
            with_app(App::tick);
        }
        WM_TRAY if matches!(l.0 as u32, WM_LBUTTONUP | WM_RBUTTONUP | WM_CONTEXTMENU) => {
            open_menu(hwnd);
        }
        WM_DESTROY => {
            // Panels share this procedure, and only the main window ends the program.
            if with_app(|app| app.hwnd == hwnd) == Some(true) {
                // SAFETY: ends this thread's message loop.
                unsafe { PostQuitMessage(0) };
            }
        }
        _ if message == taskbar_created() => {
            with_app(|app| app.tray.add());
        }
        // SAFETY: passes the unchanged arguments on.
        _ => return unsafe { DefWindowProcW(hwnd, message, w, l) },
    }
    LRESULT(0)
}
