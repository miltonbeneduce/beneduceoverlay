//! The window thread: message loop, timer, tray and panel.

use crate::{
    Options,
    canvas::{Bitmap, Painter},
    comps::{Click, Comps, Large},
    counters::Counters,
    heroes::{Heroes, names},
    history::History,
    lobby::Lobby,
    odds::{LuckPanel, OddsPanel, Simulator},
    opponents::{self, Details, Labels},
    pictures::{Pictures, User},
    profile::Profile,
    session::Session,
    source::{self, Latest, Shared},
    stats::Stats,
    tray::{self, Command, Menu, Tray, WM_TRAY},
    window::{self, GameState, GameWindow, Panel},
};
use anyhow::{Context, Result};
use bg_log_watcher::{default_log_config, discover_logs};
use bo_core::{
    game::{MatchView, Stage},
    layout::{self, Rect},
    logging::{LogSetup, ensure_power_logging, log_size_unlimited},
    settings::{self, Settings},
    tribe::Tribe,
};
use bo_data::{cards::Cards, store::Data};
use std::{
    cell::RefCell,
    path::PathBuf,
    sync::{Arc, OnceLock},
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
            Controls::WM_MOUSELEAVE,
            HiDpi::{DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetProcessDpiAwarenessContext},
            Input::KeyboardAndMouse::{TME_LEAVE, TRACKMOUSEEVENT, TrackMouseEvent},
            Shell::ShellExecuteW,
            WindowsAndMessaging::{
                CreateWindowExW, DefWindowProcW, DispatchMessageW, GetMessageW, IDC_HAND, IDYES,
                LoadCursorW, MA_NOACTIVATE, MB_DEFBUTTON2, MB_ICONQUESTION, MB_SETFOREGROUND,
                MB_YESNO, MSG, MessageBoxW, PostMessageW, PostQuitMessage, RegisterClassW,
                RegisterWindowMessageW, SW_SHOWNORMAL, SetTimer, TranslateMessage, WINDOW_EX_STYLE,
                WM_APP, WM_CONTEXTMENU, WM_DESTROY, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEACTIVATE,
                WM_MOUSEMOVE, WM_RBUTTONUP, WM_TIMER, WNDCLASSW, WS_POPUP,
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
    counters: Slot<Counters>,
    heroes: Slot<Heroes>,
    comps: Slot<Comps>,
    large: Slot<Large>,
    odds: Slot<OddsPanel>,
    luck: Slot<LuckPanel>,
    labels: Slot<Labels>,
    opponent: Slot<Details>,
    simulator: Simulator,
    session: Slot<Session>,
    history: History,
    profile: Profile,
    stats: Stats,
    lobby: Lobby,
    pictures: Pictures,
    /// Match and name of the comp the player chose.
    chosen: Option<(u64, String)>,
    /// Mouse position inside the comp panel.
    mouse: Option<(i32, i32)>,
    /// The match the statistics were last checked for.
    checked_match: Option<u64>,
    tray: Tray,
    game_seen: Option<Instant>,
    tick_ms: u32,
}

/// One panel and what it currently shows.
struct Slot<T> {
    panel: Panel,
    shown: Option<T>,
    size: (i32, i32),
}

impl<T: PartialEq> Slot<T> {
    fn new(clickable: bool) -> Result<Self> {
        Ok(Self {
            panel: Panel::new(CLASS, clickable)?,
            shown: None,
            size: (0, 0),
        })
    }

    /// Shows `content`, drawing it only if it changed. `None` hides the panel.
    fn update(
        &mut self,
        content: Option<T>,
        draw: impl FnOnce(&T) -> Result<Bitmap>,
        place: impl FnOnce((i32, i32)) -> Rect,
    ) -> Result<()> {
        let Some(content) = content else {
            self.panel.hide();
            return Ok(());
        };
        let bitmap = if self.shown.as_ref() == Some(&content) {
            None
        } else {
            let bitmap = draw(&content)?;
            self.size = (bitmap.width, bitmap.height);
            Some(bitmap)
        };
        self.panel.show(place(self.size), bitmap.as_ref())?;
        self.shown = Some(content);
        Ok(())
    }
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
    let (mut settings, settings_path, problem) = match path.as_deref().map(Settings::load) {
        Some(Ok(settings)) => (settings, path, None),
        Some(Err(error)) => (Settings::default(), None, Some(format!("{error:#}"))),
        None => (Settings::default(), None, None),
    };

    if let Some(path) = &settings_path
        && !replaying
        && (settings.read_memory.is_none() || settings.read_rating.is_none())
    {
        if settings.read_memory.is_none() {
            settings.read_memory = Some(ask_memory(Reading::Everything));
            settings.read_rating = settings.read_memory;
        } else {
            // Agreed to the lobby types before there was more to read.
            settings.read_rating =
                Some(settings.read_memory == Some(true) && ask_memory(Reading::Ratings));
        }
        settings.save(path).context("cannot save settings")?;
    }

    let hwnd = create_window()?;
    let target = hwnd.0 as isize;
    let wake = move || post(target, WM_UPDATE);
    let shared = Shared::new();
    let stats = Stats::new(wake);
    let (history, history_problem) = History::new(replaying);
    stats.load(settings.bracket);
    let app = App {
        hwnd,
        tray: Tray::new(hwnd, settings.accent_rgb())?,
        settings,
        settings_path,
        replaying,
        shared: shared.clone(),
        painter: Painter::new()?,
        counters: Slot::new(false)?,
        heroes: Slot::new(false)?,
        comps: Slot::new(true)?,
        large: Slot::new(false)?,
        odds: Slot::new(false)?,
        luck: Slot::new(false)?,
        labels: Slot::new(false)?,
        opponent: Slot::new(false)?,
        simulator: Simulator::new(wake),
        session: Slot::new(false)?,
        history,
        profile: Profile::new(wake),
        stats,
        lobby: Lobby::new(wake),
        pictures: Pictures::new(wake),
        chosen: None,
        mouse: None,
        checked_match: None,
        game_seen: None,
        tick_ms: 0,
    };
    if let Some(problem) = problem {
        app.tray
            .notify(&format!("Using default settings. {problem}"));
    }

    if let Some(problem) = history_problem {
        app.tray.notify(&problem);
    }

    if let Some(path) = options.replay {
        source::replay(path, options.speed, shared, wake, move |result| {
            if let Err(error) = result {
                eprintln!("replay failed: {error}");
            }
            post(target, WM_DESTROY);
        });
    } else {
        check_logging(&app.tray);
        source::follow_scene(shared.clone(), wake);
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
            // Only panels that can be clicked ever show it.
            hCursor: LoadCursorW(None, IDC_HAND)?,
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

/// What the user is asked to allow.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Reading {
    Everything,
    Types,
    Ratings,
}

/// Explains the risk and returns the user's choice. "No" is the default button.
fn ask_memory(reading: Reading) -> bool {
    let what = match reading {
        Reading::Everything => {
            "the lobby's minion types, your rating, and the names of the players in your lobby \
             (to look up their rating on Blizzard's public leaderboard)"
        }
        Reading::Types => "the lobby's minion types",
        Reading::Ratings => {
            "your rating, and the names of the players in your lobby (to look up their rating on \
             Blizzard's public leaderboard)"
        }
    };
    let without = match reading {
        Reading::Ratings => "Your rating and that of your opponents is then not shown.",
        _ => {
            "The types are then worked out from Bob's shop during the first turns, or you can pick \
             them in the tray menu. Ratings are not shown."
        }
    };
    let text = format!(
        "Hearthstone does not write everything to its log. BeneduceOverlay can read this from the \
         game's memory instead: {what}.\n\n\
         It only reads and never changes anything in the game, and nothing it reads leaves this \
         PC. Still, Blizzard's rules do not allow programs that read the game's memory. We know of \
         no bans for overlays like this, but the risk is not zero and it is yours.\n\n\
         If you choose No, everything else still works. {without}\n\n\
         You can change this in the tray menu at any time.\n\n\
         Allow reading this from memory?"
    );
    // SAFETY: both strings are valid and null-terminated.
    let answer = unsafe {
        MessageBoxW(
            None,
            &HSTRING::from(text),
            w!("BeneduceOverlay"),
            MB_YESNO | MB_ICONQUESTION | MB_DEFBUTTON2 | MB_SETFOREGROUND,
        )
    };
    answer == IDYES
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
        if let Some(problem) = self.stats.take_problem() {
            self.tray.notify(&problem);
        }
        let latest = self.shared.get();
        let data = self.stats.get();
        // Also while the game is minimised, so no fight is missed.
        self.simulator.follow(&latest.view, &data.sim_cards);
        let quiet = if self.replaying {
            Duration::ZERO
        } else {
            latest.last_line.elapsed()
        };
        let stage = if self.game_seen.is_none() && latest.view.log_complete {
            // The game was closed right after the match, and this program is about to follow.
            Stage::GameOver
        } else {
            latest.view.stage_after(quiet)
        };
        let lobby = self
            .lobby
            .tribes(&latest.view, self.may_read_memory(), &data.cards);
        let session = self.record(&latest, stage, &lobby, &data);
        let Some(game) = game else {
            self.session.panel.hide();
            self.counters.panel.hide();
            self.heroes.panel.hide();
            self.comps.panel.hide();
            self.large.panel.hide();
            self.odds.panel.hide();
            self.luck.panel.hide();
            self.labels.panel.hide();
            self.opponent.panel.hide();
            return Ok(());
        };
        let now = if self.replaying {
            latest.clock
        } else {
            local_time_ms()
        };
        let scale = layout::scale(game.area, self.settings.scale);
        // APM changes with every tick of the clock, so only look at whole seconds.
        let now = now / 1000 * 1000;
        if stage == Stage::HeroPick && self.checked_match != Some(latest.view.id) {
            self.checked_match = Some(latest.view.id);
            self.stats.load(self.settings.bracket);
        }

        let painter = &self.painter;
        self.session.update(
            Session::new(
                stage,
                latest.on_screen,
                &self.settings,
                &data.cards,
                &session,
                self.profile.rating(),
                scale,
            ),
            |content| content.draw(painter),
            |size| layout::counters(game.area, size, scale),
        )?;
        let counters = Counters::new(&latest.view, stage, &self.settings, now, scale);
        let no_counters = counters.is_none();
        self.counters.update(
            counters,
            |content| content.draw(painter),
            |size| layout::counters(game.area, size, scale),
        )?;
        let odds = |round| self.simulator.odds(&latest.view, round);
        self.odds.update(
            OddsPanel::new(&latest.view, stage, &self.settings, odds, scale),
            |content| content.draw(painter),
            |size| layout::odds(game.area, size, scale),
        )?;
        let above = layout::counters(game.area, self.counters.size, scale);
        self.luck.update(
            LuckPanel::new(&latest.view, stage, &self.settings, odds, scale),
            |content| content.draw(painter),
            |size| layout::below(above, no_counters, size, scale),
        )?;
        self.show_opponents(&latest.view, stage, &data.cards, game, scale)?;
        let painter = &self.painter;
        let own = |hero: &str| self.history.hero(hero).map(|own| (own.games, own.place));
        self.heroes.update(
            Heroes::new(
                &latest.view,
                stage,
                &self.settings,
                &data,
                &lobby,
                own,
                scale,
            ),
            |content| content.draw(painter),
            |size| layout::heroes(game.area, size, scale),
        )?;
        let chosen = self
            .chosen
            .as_ref()
            .filter(|(id, _)| *id == latest.view.id)
            .map(|(_, comp)| comp.as_str());
        let room = layout::comps_room(game.area, scale);
        let comps = Comps::new(stage, &self.settings, &data, &lobby, scale, room).map(|comps| {
            comps
                .choose(chosen, |cards| self.pictures.get(User::Comps, cards))
                .hover(self.mouse)
        });
        let large = comps.as_ref().and_then(Comps::enlarged);
        let hidden = comps.is_none();
        self.comps.update(
            comps,
            |content| content.draw(painter),
            |size| layout::comps(game.area, size, scale),
        )?;
        if hidden {
            // Windows does not report that the mouse left a panel that disappeared.
            self.mouse = None;
        }
        let list = layout::comps(game.area, self.comps.size, scale);
        let down = large.as_ref().map_or(0, |(_, down)| *down);
        self.large.update(
            large.map(|(card, _)| card),
            |content| content.draw(painter),
            |size| layout::beside(game.area, list, down, size, scale),
        )
    }

    /// Saves finished matches and returns those of this session.
    fn record(
        &mut self,
        latest: &Latest,
        stage: Stage,
        lobby: &[Tribe],
        data: &Arc<Data>,
    ) -> Arc<Vec<bo_store::Game>> {
        if !self.replaying && self.settings.read_rating == Some(true) && self.game_seen.is_some() {
            self.profile.follow(&latest.view, stage);
            self.profile.load_ranks(latest.region.as_deref());
        }
        let target = self.hwnd.0 as isize;
        self.history.import(data, move || post(target, WM_UPDATE));
        let now = local_time();
        self.history.follow(
            &latest.view,
            stage,
            &now,
            lobby,
            data,
            |round| Some((*self.simulator.odds(&latest.view, round)??).clone()),
            self.profile.rating(),
            self.profile.settling(),
        );
        self.history.session(&now)
    }

    fn show_opponents(
        &mut self,
        view: &MatchView,
        stage: Stage,
        cards: &Cards,
        game: GameWindow,
        scale: f32,
    ) -> Result<()> {
        let painter = &self.painter;
        let board = layout::board_scale(game.area);
        let width = (opponents::LABELS * scale).ceil() as i32;
        let labels = layout::labels(game.area, (width, 0))
            .and_then(|_| Labels::new(view, stage, &self.settings, cards, board, scale));
        self.labels.update(
            labels,
            |content| content.draw(painter),
            |size| layout::labels(game.area, size).unwrap_or_default(),
        )?;
        // The leaderboard belongs to the game, so its portraits get no window of their own.
        let place = window::mouse()
            .filter(|_| game.foreground)
            .and_then(|mouse| layout::leaderboard_place(game.area, mouse));
        let load = |cards| self.pictures.get(User::Opponent, cards);
        let rank = |seat| self.profile.rank(view, seat);
        self.opponent.update(
            Details::new(view, stage, &self.settings, cards, place, rank, load, scale),
            |content| content.draw(painter),
            |size| layout::opponent(game.area, place.unwrap_or(1), size),
        )
    }

    fn mouse_moved(&mut self, hwnd: HWND, position: Option<(i32, i32)>) {
        if !self.comps.panel.is(hwnd) || self.mouse == position {
            return;
        }
        if self.mouse.is_none() {
            // Asks Windows for one WM_MOUSELEAVE.
            let mut track = TRACKMOUSEEVENT {
                cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                dwFlags: TME_LEAVE,
                hwndTrack: hwnd,
                dwHoverTime: 0,
            };
            // SAFETY: `track` is fully initialised and outlives the call.
            let _ = unsafe { TrackMouseEvent(&mut track) };
        }
        self.mouse = position;
        self.tick();
    }

    fn clicked(&mut self, hwnd: HWND, position: (i32, i32)) {
        if !self.comps.panel.is(hwnd) {
            return;
        }
        let click = self
            .comps
            .shown
            .as_ref()
            .and_then(|comps| comps.click(position));
        self.chosen = match click {
            Some(Click::Choose(comp)) => Some((self.shared.get().view.id, comp)),
            Some(Click::Back) => None,
            None => return,
        };
        self.tick();
    }

    /// Never during a replay: the running game is then a different match.
    fn may_read_memory(&self) -> bool {
        !self.replaying && self.settings.read_memory == Some(true)
    }

    /// What the tray menu shows.
    fn menu(&mut self) -> Menu {
        let view = self.shared.get().view;
        let data = self.stats.get();
        let lobby = self
            .lobby
            .tribes(&view, self.may_read_memory(), &data.cards);
        let manual = self.lobby.manual(&view).to_vec();
        let lobby_status = if !lobby.is_empty() {
            names(&lobby)
        } else if self.lobby.reading_failed() {
            "Could not be read, waiting for Bob's shop".into()
        } else {
            "Not known yet".into()
        };
        let mut choices: Vec<Tribe> = data
            .heroes
            .iter()
            .flat_map(|hero| hero.tribes.iter().map(|(tribe, ..)| *tribe))
            .collect();
        choices.sort_unstable();
        choices.dedup();
        Menu {
            settings: self.settings.clone(),
            status: self.status(&view),
            lobby_status,
            manual,
            choices,
        }
    }

    fn status(&self, view: &MatchView) -> &'static str {
        if self.game_seen.is_none() {
            return "Waiting for Hearthstone";
        }
        match view.stage {
            Stage::Idle | Stage::GameOver => "Waiting for a Battlegrounds match",
            _ => "Following your match",
        }
    }

    fn command(&mut self, command: Command) {
        match command {
            Command::ToggleTurn => self.settings.panels.turn ^= true,
            Command::ToggleApm => self.settings.panels.apm ^= true,
            Command::ToggleHeroes => self.settings.panels.heroes ^= true,
            Command::ToggleComps => self.settings.panels.comps ^= true,
            Command::ToggleOdds => self.settings.panels.odds ^= true,
            Command::ToggleLuck => self.settings.panels.luck ^= true,
            Command::ToggleOpponentLabels => self.settings.panels.opponent_labels ^= true,
            Command::ToggleOpponents => self.settings.panels.opponents ^= true,
            Command::Bracket(bracket) => {
                self.settings.bracket = bracket.0;
                self.stats.load(bracket.0);
            }
            Command::Tribe(tribe) => self.lobby.toggle(&self.shared.get().view, tribe),
            Command::DetectTribes => self.lobby.clear_manual(),
            Command::ReadMemory(allowed) => self.settings.read_memory = Some(allowed),
            Command::ReadRating(allowed) => self.settings.read_rating = Some(allowed),
            Command::ToggleSession => self.settings.panels.session ^= true,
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

/// Local date and time as `2026-12-22 23:27:00`.
fn local_time() -> String {
    // SAFETY: no arguments.
    let now = unsafe { GetLocalTime() };
    format!(
        "{:04}-{:02}-{:02} {:02}:{:02}:{:02}",
        now.wYear, now.wMonth, now.wDay, now.wHour, now.wMinute, now.wSecond
    )
}

fn local_time_ms() -> u32 {
    // SAFETY: no arguments.
    let now = unsafe { GetLocalTime() };
    ((u32::from(now.wHour) * 60 + u32::from(now.wMinute)) * 60 + u32::from(now.wSecond)) * 1000
        + u32::from(now.wMilliseconds)
}

fn open_menu(hwnd: HWND) {
    // The app is not borrowed while the menu runs, so the overlay keeps updating behind it.
    let Some(menu) = with_app(App::menu) else {
        return;
    };
    match tray::menu(hwnd, &menu) {
        Ok(Some(command)) => {
            // Switching it on needs the same informed choice as on the first start.
            let reading = match command {
                Command::ReadMemory(true) => Some(Reading::Types),
                Command::ReadRating(true) => Some(Reading::Ratings),
                _ => None,
            };
            if reading.is_some_and(|reading| !ask_memory(reading)) {
                return;
            }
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

/// Mouse position in a message, relative to the window.
fn position(l: LPARAM) -> (i32, i32) {
    let [x, y] = [l.0, l.0 >> 16].map(|value| i32::from(value as i16));
    (x, y)
}

extern "system" fn window_proc(hwnd: HWND, message: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match message {
        WM_TIMER | WM_UPDATE => {
            with_app(App::tick);
        }
        WM_TRAY if matches!(l.0 as u32, WM_LBUTTONUP | WM_RBUTTONUP | WM_CONTEXTMENU) => {
            open_menu(hwnd);
        }
        WM_MOUSEMOVE => {
            with_app(|app| app.mouse_moved(hwnd, Some(position(l))));
        }
        WM_MOUSELEAVE => {
            with_app(|app| app.mouse_moved(hwnd, None));
        }
        // The press decides, so dropping a dragged card on the panel does nothing.
        WM_LBUTTONDOWN => {
            with_app(|app| app.clicked(hwnd, position(l)));
        }
        // The game keeps the focus.
        WM_MOUSEACTIVATE => return LRESULT(MA_NOACTIVATE as isize),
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
