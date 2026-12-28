//! The window thread: message loop, timer, tray and panel.

use crate::{
    Options,
    browser::{self, Bar, Browser, Open},
    canvas::{Bitmap, Painter},
    comps::{Click, Comps, Large},
    counters::Counters,
    heroes::{Heroes, names},
    history::History,
    lobby::Lobby,
    odds::{LuckPanel, OddsPanel, Simulator},
    opponents::{self, Details, Labels},
    os::{
        self,
        shell::Main,
        tray::Tray,
        window::{self, GameId, GameState, GameWindow, Panel, PanelId},
    },
    pictures::{Pictures, User},
    profile::Profile,
    ratings::Ratings,
    recap::{Coach, Photo, Recap},
    session::Session,
    source::{self, Latest, Shared},
    stats::Stats,
    table::{self, Buffs, Season},
    tray::{Command, Menu},
};
use anyhow::{Context, Result};
use bg_log_watcher::{default_log_config, discover_logs};
use bo_core::{
    game::{MatchView, Stage},
    layout::{self, Rect},
    logging::{LogSetup, ensure_logging, log_size_unlimited},
    settings::{self, Panels, Settings},
    tribe::Tribe,
};
use bo_data::{
    cards::Cards,
    release,
    store::{Data, Store},
};
use std::{
    cell::RefCell,
    path::{Path, PathBuf},
    sync::{Arc, OnceLock},
    time::{Duration, Instant, SystemTime},
};

/// How often the overlay checks where the game window is.
const ACTIVE_MS: u32 = 100;
const WAITING_MS: u32 = 1000;
const CLOSE_AFTER: Duration = Duration::from_secs(5);

struct App {
    main: Main,
    settings: Settings,
    /// `None` keeps settings in memory only, so a broken file is never overwritten.
    settings_path: Option<PathBuf>,
    /// When the file was last written, as far as this program knows, and when it last looked.
    settings_time: (Option<SystemTime>, Instant),
    /// False while the file cannot be read, so it is not overwritten.
    settings_valid: bool,
    /// A newer version, once GitHub named one, and whether the user was told.
    newer: Arc<OnceLock<String>>,
    told_newer: bool,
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
    recap: Slot<Recap>,
    coach: Coach,
    ratings: Slot<Ratings>,
    /// The match that was seen running, and has no picture yet.
    running: Option<u64>,
    history: History,
    profile: Profile,
    stats: Stats,
    lobby: Lobby,
    pictures: Pictures,
    /// Match and name of the comp the player chose.
    chosen: Option<(u64, String)>,
    bar: Slot<Bar>,
    browser: Slot<Browser>,
    /// Match, content and page of the open browser.
    browse: Option<(u64, Open, usize)>,
    minion_stats: Slot<table::Stats>,
    buffs: Slot<Buffs>,
    season: Slot<Season>,
    /// Whether the search key belongs to this program right now. `None` if another one has it.
    search_key: Option<bool>,
    /// The game's window, to give the focus back to.
    game: Option<GameId>,
    /// The panel under the mouse, and the position inside it.
    mouse: Option<(PanelId, (i32, i32))>,
    /// The match the statistics were last checked for.
    checked_match: Option<u64>,
    tray: Tray,
    game_seen: Option<Instant>,
    /// The user was asked to restart the game, so this program stays open meanwhile.
    restart_expected: bool,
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
            panel: Panel::new(clickable)?,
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
    os::shell::prepare();
    let replaying = options.replay.is_some();
    if !os::shell::first_instance("Running")? && !replaying {
        anyhow::bail!(
            "Beneduce Overlay is already running. Look for its icon in the {}.",
            os::BAR
        );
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

    os::shell::allow_reading(reads(&settings));
    let main = Main::new()?;
    let waker = main.waker();
    let wake = move || waker.wake();
    let shared = Shared::new();
    let stats = Stats::new(wake);
    let (history, history_problem) = History::new(replaying);
    stats.load(settings.bracket);
    let mut app = App {
        tray: Tray::new(&main, settings.accent_rgb())?,
        main,
        settings_time: (modified(settings_path.as_deref()), Instant::now()),
        settings_valid: true,
        newer: Arc::default(),
        told_newer: false,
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
        recap: Slot::new(false)?,
        coach: Coach::new(),
        ratings: Slot::new(false)?,
        running: None,
        history,
        profile: Profile::new(wake),
        stats,
        lobby: Lobby::new(wake),
        pictures: Pictures::new(wake),
        chosen: None,
        bar: Slot::new(true)?,
        browser: Slot::new(true)?,
        browse: None,
        minion_stats: Slot::new(false)?,
        buffs: Slot::new(false)?,
        season: Slot::new(false)?,
        search_key: Some(false),
        game: None,
        mouse: None,
        checked_match: None,
        game_seen: None,
        restart_expected: false,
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
            waker.quit();
        });
    } else {
        app.restart_expected = check_logging(&app.tray);
        if app.settings.check_updates {
            look_for_update(app.newer.clone(), wake);
        }
        source::follow_scene(shared.clone(), wake);
        source::follow_live(shared, wake);
    }

    APP.with(|slot| *slot.borrow_mut() = Some(app));
    with_app(App::tick);
    os::shell::run();
    // Dropping the app removes the tray icon and the panel.
    let app = APP.with(|slot| slot.borrow_mut().take());
    drop(app);
    Ok(())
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
        _ => &format!(
            "The types are then worked out from Bob's shop during the first turns, or you can pick \
             them in the {} menu. Ratings are not shown.",
            os::BAR
        ),
    };
    let text = format!(
        "Hearthstone does not write everything to its log. Beneduce Overlay can read this from the \
         game's memory instead: {what}.\n\n\
         It only reads and never changes anything in the game, and nothing it reads leaves this \
         {}. Still, Blizzard's rules do not allow programs that read the game's memory. We know of \
         no bans for overlays like this, but the risk is not zero and it is yours.\n\n\
         If you choose No, everything else still works. {without}\n\n\
         You can change this in the {} menu at any time.\n\n\
         Allow reading this from memory?",
        os::COMPUTER,
        os::BAR
    );
    os::shell::ask(&text)
}

/// Returns whether Hearthstone must be restarted first.
fn check_logging(tray: &Tray) -> bool {
    let setup = default_log_config().map(|path| ensure_logging(&path));
    match setup {
        Some(Ok(LogSetup::RestartNeeded)) => {
            tray.notify("Game logging is now switched on. Restart Hearthstone once.");
            return true;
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
    false
}

impl App {
    /// Takes over settings that were changed in the companion window.
    fn follow_settings(&mut self) {
        let Some(path) = &self.settings_path else {
            return;
        };
        let written = modified(Some(path));
        if written == self.settings_time.0 {
            return;
        }
        self.settings_time.0 = written;
        match Settings::load(path) {
            Ok(settings) => {
                if settings.bracket != self.settings.bracket {
                    self.stats.load(settings.bracket);
                }
                self.settings = settings;
                self.settings_valid = true;
            }
            Err(error) => {
                self.settings_valid = false;
                self.tray.notify(&format!(
                    "Changes are not saved until the settings file is repaired. {error:#}"
                ));
            }
        }
    }

    fn tick(&mut self) {
        if self.settings_time.1.elapsed() >= Duration::from_secs(1) {
            self.settings_time.1 = Instant::now();
            self.follow_settings();
        }
        if !self.told_newer
            && let Some(version) = self.newer.get()
        {
            self.told_newer = true;
            self.tray.notify(&format!(
                "Version {version} is available. You can download it from the {} menu.",
                os::BAR
            ));
        }
        let game = self.find_game();
        let interval = if self.game_seen.is_some() {
            ACTIVE_MS
        } else {
            WAITING_MS
        };
        if interval != self.tick_ms {
            self.tick_ms = interval;
            self.main.set_timer(interval);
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
                    let restart = std::mem::take(&mut self.restart_expected);
                    if self.settings.close_with_game && !restart {
                        os::shell::quit();
                    }
                }
                None
            }
            GameState::Minimized => {
                self.game_seen = Some(Instant::now());
                None
            }
            GameState::Open(mut game) => {
                self.game_seen = Some(Instant::now());
                self.game = Some(game.id);
                game.foreground |= self.browser.panel.has_focus();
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
        let playing = matches!(stage, Stage::HeroPick | Stage::Shop | Stage::Combat);
        self.follow_search_key(playing && game.is_some_and(|game| game.foreground));
        let Some(game) = game else {
            self.bar.panel.hide();
            self.browser.panel.hide();
            self.minion_stats.panel.hide();
            self.buffs.panel.hide();
            self.season.panel.hide();
            self.session.panel.hide();
            self.recap.panel.hide();
            self.ratings.panel.hide();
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
            os::shell::now().milliseconds()
        };
        let scale = layout::scale(game.area, self.settings.scale);
        // APM changes with every tick of the clock, so only look at whole seconds.
        let now = now / 1000 * 1000;
        if stage == Stage::HeroPick && self.checked_match != Some(latest.view.id) {
            self.checked_match = Some(latest.view.id);
            self.stats.load(self.settings.bracket);
        }

        // Drawing takes a moment, so first remove what belongs to the other phase.
        if stage != Stage::Shop {
            self.luck.panel.hide();
            self.comps.panel.hide();
            self.minion_stats.panel.hide();
            self.buffs.panel.hide();
        }
        if stage != Stage::Combat {
            self.odds.panel.hide();
        }
        let painter = &self.painter;
        // Between matches, what was played last.
        let duos = self.history.duos();
        let session = Session::new(
            stage,
            latest.on_screen,
            &self.settings,
            &data.cards,
            &session,
            duos,
            self.profile.rating(duos),
            scale,
        );
        let no_session = session.is_none();
        self.session.update(
            session,
            |content| content.draw(painter),
            |size| layout::counters(game.area, size, scale),
        )?;
        let above = layout::counters(game.area, self.session.size, scale);
        self.recap.update(
            Recap::new(
                latest.view.finished.as_ref(),
                stage,
                latest.on_screen,
                &self.settings,
                &data.cards,
                &self.coach.findings(latest.view.id),
                scale,
            ),
            |content| content.draw(painter),
            |size| layout::below(above, no_session, size, scale),
        )?;
        let counters = Counters::new(&latest.view, stage, &self.settings, now, scale);
        let no_counters = counters.is_none();
        self.counters.update(
            counters,
            |content| content.draw(painter),
            |size| layout::counters(game.area, size, scale),
        )?;
        let odds = |fight| self.simulator.odds(&latest.view, fight);
        self.odds.update(
            OddsPanel::new(&latest.view, stage, &self.settings, odds, scale),
            |content| content.draw(painter),
            |size| layout::odds(game.area, size, scale),
        )?;
        let above = layout::counters(game.area, self.counters.size, scale);
        let luck = LuckPanel::new(&latest.view, stage, &self.settings, odds, scale);
        let no_luck = luck.is_none();
        self.luck.update(
            luck,
            |content| content.draw(painter),
            |size| layout::below(above, no_counters, size, scale),
        )?;
        let above = layout::below(above, no_counters, self.luck.size, scale);
        let season = Season::new(&latest.view, stage, &self.settings, &data.cards, scale);
        let no_season = season.is_none();
        self.season.update(
            season,
            |content| content.draw(painter),
            |size| layout::below(above, no_luck, size, scale),
        )?;
        let above = layout::below(above, no_luck, self.season.size, scale);
        self.ratings.update(
            Ratings::new(
                &latest.view,
                stage,
                &self.settings,
                self.profile.lobby(&latest.view),
                self.profile.rating(latest.view.duos),
                scale,
            ),
            |content| content.draw(painter),
            |size| layout::below(above, no_season, size, scale),
        )?;
        self.show_opponents(&latest.view, stage, &data.cards, game, scale)?;
        self.show_browser(&latest.view, stage, &data.cards, &lobby, game, scale)?;
        self.show_table(&latest.view, stage, game, scale)?;
        let painter = &self.painter;
        let own = |hero: &str| {
            let own = self.history.hero(hero, latest.view.duos)?;
            Some((own.games, own.place))
        };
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
        let mouse = self.mouse_in(&self.comps.panel);
        // The browser opens at the same place.
        let duos = latest.view.duos;
        let comps = Comps::new(stage, &self.settings, &data, &lobby, duos, scale, room)
            .filter(|_| !self.browser.panel.is_visible())
            .map(|comps| {
                comps
                    .choose(chosen, |cards| self.pictures.get(User::Comps, cards))
                    .hover(mouse)
            });
        if !playing {
            self.pictures.get(User::Comps, Vec::new());
        }
        let painter = &self.painter;
        let mut large = comps.as_ref().and_then(Comps::enlarged);
        self.comps.update(
            comps,
            |content| content.draw(painter),
            |size| layout::comps(game.area, size, scale),
        )?;
        let mut list = layout::comps(game.area, self.comps.size, scale);
        if self.browser.panel.is_visible() {
            large = self.browser.shown.as_ref().and_then(Browser::enlarged);
            list = layout::comps(game.area, self.browser.size, scale);
        }
        let down = large.as_ref().map_or(0, |(_, down)| *down);
        self.large.update(
            large.map(|(card, _)| card),
            |content| content.draw(painter),
            |size| layout::beside(game.area, list, down, size, scale),
        )?;
        // Not every system reports that the mouse left a panel that disappeared.
        let panels = [&self.comps.panel, &self.bar.panel, &self.browser.panel];
        if let Some((id, _)) = self.mouse
            && !panels
                .iter()
                .any(|panel| panel.is(id) && panel.is_visible())
        {
            self.mouse = None;
        }
        Ok(())
    }

    fn mouse_in(&self, panel: &Panel) -> Option<(i32, i32)> {
        self.mouse
            .filter(|(id, _)| panel.is(*id))
            .map(|(_, position)| position)
    }

    /// The minions, buffs and hero of the player.
    fn show_table(
        &mut self,
        view: &MatchView,
        stage: Stage,
        game: GameWindow,
        scale: f32,
    ) -> Result<()> {
        let painter = &self.painter;
        let covered = window::mouse()
            .filter(|_| game.foreground)
            .is_some_and(|mouse| layout::near_own_cards(game.area, mouse));
        let board = layout::board_scale(game.area);
        self.minion_stats.update(
            table::Stats::new(view, stage, &self.settings, board).filter(|_| !covered),
            |content| content.draw(painter),
            |size| layout::minion_stats(game.area, size),
        )?;
        self.buffs.update(
            // The open browser needs the same room.
            Buffs::new(view, stage, &self.settings, scale)
                .filter(|_| !covered && !self.browser.panel.is_visible()),
            |content| content.draw(painter),
            |size| layout::buffs(game.area, size),
        )
    }

    fn show_browser(
        &mut self,
        view: &MatchView,
        stage: Stage,
        cards: &Cards,
        lobby: &[Tribe],
        game: GameWindow,
        scale: f32,
    ) -> Result<()> {
        let painter = &self.painter;
        if self.browse.as_ref().is_some_and(|(id, ..)| *id != view.id) {
            self.browse = None;
        }
        let open = self.browse.as_ref().map(|(_, open, page)| (open, *page));
        let mouse = self.mouse_in(&self.bar.panel);
        let shown = open.map(|(open, _)| open);
        self.bar.update(
            Bar::new(view, stage, &self.settings, shown, mouse, scale),
            |content| content.draw(painter),
            |size| layout::bar(game.area, size, scale),
        )?;
        let mouse = self.mouse_in(&self.browser.panel);
        let typing = self.browser.panel.has_focus();
        let room = layout::comps_room(game.area, scale);
        let browser = open.and_then(|open| {
            let settings = &self.settings;
            let duos = view.duos;
            Browser::new(
                stage, settings, cards, lobby, duos, open, typing, scale, room,
            )
        });
        let mut load = |cards| self.pictures.get(User::Browser, cards);
        let browser = match browser {
            Some(browser) => Some(browser.hover(mouse, load)),
            None => {
                load(Vec::new());
                None
            }
        };
        if browser.is_none() && typing {
            // The match ended while the user was typing.
            window::focus(game.id);
        }
        self.browser.update(
            browser,
            |content| content.draw(painter),
            |size| layout::comps(game.area, size, scale),
        )
    }

    /// Takes Ctrl+F only while the game is in front and a match runs, so it works everywhere else.
    fn follow_search_key(&mut self, wanted: bool) {
        let wanted = wanted && self.settings.panels.search && !self.replaying;
        if self
            .search_key
            .is_none_or(|registered| registered == wanted)
        {
            return;
        }
        let taken = self.main.search_key(wanted);
        self.search_key = (taken || !wanted).then_some(wanted);
        if self.search_key.is_none() {
            self.tray
                .notify("Another program uses Ctrl+F, so it does not open the card search.");
        }
    }

    /// Opens something in the browser, or closes it.
    fn browse(&mut self, open: Option<Open>) {
        let searching = matches!(open, Some(Open::Search(_)));
        if !searching
            && self.browser.panel.has_focus()
            && let Some(game) = self.game
        {
            window::focus(game);
        }
        self.browse = open.map(|open| (self.shared.get().view.id, open, 0));
        self.tick();
        if searching && self.browser.panel.is_visible() {
            self.browser.panel.take_focus();
            self.tick();
        }
    }

    fn typed(&mut self, id: PanelId, letter: char) {
        if !self.browser.panel.is(id) {
            return;
        }
        let Some((_, open, page)) = &mut self.browse else {
            return;
        };
        *page = 0;
        if letter == '\r' {
            // Done typing: the game gets its keys back and the result stays open.
            if let Some(game) = self.game {
                window::focus(game);
            }
        } else if !open.typed(letter) {
            self.browse(None);
            return;
        }
        self.tick();
    }

    fn turn_page(&mut self, id: PanelId, forward: bool) {
        if self.browser.panel.is(id)
            && let Some(browser::Click::Page(page)) =
                self.browser.shown.as_ref().and_then(|b| b.turned(forward))
        {
            self.go_to(page);
        }
    }

    fn go_to(&mut self, page: usize) {
        if let Some((.., current)) = &mut self.browse {
            *current = page;
        }
        self.tick();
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
            let region = latest.region.as_deref();
            self.profile.load_ranks(region, latest.view.duos);
        }
        let waker = self.main.waker();
        self.history.import(data, move || waker.wake());
        let now = os::shell::now().to_string();
        self.history.follow(
            &latest.view,
            stage,
            &now,
            lobby,
            data,
            |fight| Some((*self.simulator.odds(&latest.view, fight)??).clone()),
            |duos| self.profile.rating(duos),
            self.profile.settling(),
        );
        if stage == Stage::GameOver
            && self.settings.panels.feedback
            && let Some(game) = &latest.view.finished
        {
            let odds = |fight| Some((*self.simulator.odds(&latest.view, fight)??).clone());
            let wake = move || waker.wake();
            let id = latest.view.id;
            self.coach.follow(id, game, odds, data, wake);
        }
        self.photograph(&latest.view, stage, &now, data);
        self.history.session(&now)
    }

    /// Saves a picture of the last board once, and only of a match this program saw running.
    fn photograph(&mut self, view: &MatchView, stage: Stage, now: &str, data: &Arc<Data>) {
        if self.replaying {
            return;
        }
        if matches!(stage, Stage::HeroPick | Stage::Shop | Stage::Combat) {
            self.running = Some(view.id);
        }
        if stage == Stage::GameOver
            && let Some(game) = &view.finished
            && self.running.take_if(|id| *id == view.id).is_some()
            && self.settings.panels.picture
        {
            Photo {
                game: game.clone(),
                data: data.clone(),
                ended: now.to_owned(),
                accent: self.settings.accent_rgb(),
            }
            .save();
        }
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
        let portrait = window::mouse()
            .filter(|_| game.foreground)
            .and_then(|mouse| layout::leaderboard_portrait(game.area, mouse));
        let load = |cards| self.pictures.get(User::Opponent, cards);
        let rank = |seat| self.profile.rank(view, seat);
        self.opponent.update(
            Details::new(
                view,
                stage,
                &self.settings,
                cards,
                portrait,
                rank,
                load,
                scale,
            ),
            |content| content.draw(painter),
            |size| layout::opponent(game.area, portrait.unwrap_or(1), size),
        )
    }

    fn mouse_moved(&mut self, id: PanelId, position: Option<(i32, i32)>) {
        let before = self.mouse.filter(|(other, _)| *other == id);
        let now = position.map(|position| (id, position));
        let clickable = [&self.comps.panel, &self.bar.panel, &self.browser.panel];
        if before == now || !clickable.iter().any(|panel| panel.is(id)) {
            return;
        }
        if before.is_none() {
            window::report_leaving(id);
        }
        self.mouse = now;
        self.tick();
    }

    fn clicked(&mut self, id: PanelId, position: (i32, i32)) {
        if self.bar.panel.is(id) {
            let Some(open) = self.bar.shown.as_ref().and_then(|b| b.click(position)) else {
                return;
            };
            let current = self.browse.as_ref().map(|(_, current, _)| current);
            let close = current.is_some_and(|current| current.same_button(&open));
            self.browse((!close).then_some(open));
            return;
        }
        if self.browser.panel.is(id) {
            let click = self.browser.shown.as_ref().and_then(|b| b.click(position));
            match click {
                Some(browser::Click::Open(open)) => self.browse(Some(open)),
                Some(browser::Click::Page(page)) => self.go_to(page),
                Some(browser::Click::Close) => self.browse(None),
                None => {}
            }
            return;
        }
        if !self.comps.panel.is(id) {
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
            newer: self.newer.get().cloned(),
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
        // Otherwise saving would undo what was just changed in the companion window.
        self.follow_settings();
        match command {
            Command::Panel(index) => *Panels::SWITCHES[index].1(&mut self.settings.panels) ^= true,
            Command::Bracket(bracket) => {
                self.settings.bracket = bracket.0;
                self.stats.load(bracket.0);
            }
            Command::Tribe(tribe) => self.lobby.toggle(&self.shared.get().view, tribe),
            Command::DetectTribes => self.lobby.clear_manual(),
            Command::ReadMemory(allowed) => self.settings.read_memory = Some(allowed),
            Command::ReadRating(allowed) => self.settings.read_rating = Some(allowed),
            Command::ToggleBackground => self.settings.hide_in_background ^= true,
            Command::OpenSettings => {}
            Command::Companion => {
                if let Err(error) = os::shell::open_companion() {
                    self.tray
                        .notify(&format!("The window cannot be opened: {error:#}"));
                }
                return;
            }
            Command::Download => {
                os::shell::open(concat!(env!("CARGO_PKG_REPOSITORY"), "/releases/latest"));
                return;
            }
            Command::Quit => {
                os::shell::quit();
                return;
            }
        }
        if let Some(path) = self.settings_path.as_ref().filter(|_| self.settings_valid)
            && let Err(error) = self.settings.save(path)
        {
            self.tray.notify(&format!("Cannot save settings: {error}"));
        }
        if self.settings_valid {
            self.settings_time.0 = modified(self.settings_path.as_deref());
        }
        if command == Command::OpenSettings
            && let Some(folder) = settings::default_path().as_deref().and_then(|p| p.parent())
        {
            os::shell::open(folder);
        }
        self.tick();
    }
}

fn modified(file: Option<&Path>) -> Option<SystemTime> {
    file?.metadata().ok()?.modified().ok()
}

/// Asks in the background and only writes down that there is a newer version.
fn look_for_update(newer: Arc<OnceLock<String>>, wake: impl Fn() + Send + 'static) {
    std::thread::spawn(move || {
        let Some(folder) = Store::default_folder() else {
            return;
        };
        let (repository, version) = (env!("CARGO_PKG_REPOSITORY"), env!("CARGO_PKG_VERSION"));
        match release::newer(&folder, repository, version) {
            Ok(Some(version)) => {
                let _ = newer.set(version);
                wake();
            }
            Ok(None) => {}
            Err(error) => eprintln!("looking for a new version failed: {error:#}"),
        }
    });
}

/// What the systems tell this program. Panels are named by their id, and positions are pixels from
/// the top left corner of the panel.
#[derive(Debug, Clone, Copy)]
pub enum Event {
    /// The timer ran, or another thread has news.
    Tick,
    /// The tray icon was clicked.
    Menu,
    /// Something in the tray menu was chosen after the menu had closed.
    #[cfg_attr(windows, expect(dead_code))]
    Chosen(Command),
    MouseMoved(PanelId, (i32, i32)),
    MouseLeft(PanelId),
    /// A button went down.
    Clicked(PanelId, (i32, i32)),
    /// The mouse wheel, and whether it was turned down.
    Turned(PanelId, bool),
    Typed(PanelId, char),
    SearchKey,
}

pub fn handle(event: Event) {
    match event {
        Event::Tick => with_app(App::tick),
        Event::Menu => {
            open_menu();
            None
        }
        Event::Chosen(command) => {
            chosen(command);
            None
        }
        Event::MouseMoved(id, position) => with_app(|app| app.mouse_moved(id, Some(position))),
        Event::MouseLeft(id) => with_app(|app| app.mouse_moved(id, None)),
        Event::Clicked(id, position) => with_app(|app| app.clicked(id, position)),
        Event::Turned(id, down) => with_app(|app| app.turn_page(id, down)),
        Event::Typed(id, letter) => with_app(|app| app.typed(id, letter)),
        Event::SearchKey => with_app(|app| app.browse(Some(Open::Search(String::new())))),
    };
}

/// Whether this is the window that ends the program when it closes.
#[cfg(windows)]
pub fn is_main(window: PanelId) -> bool {
    with_app(|app| app.main.0 == window) == Some(true)
}

/// Puts the tray icon back after the system forgot it.
#[cfg(windows)]
pub fn restore_tray() {
    with_app(|app| app.tray.add());
}

fn open_menu() {
    // The app is not borrowed while the menu runs, so the overlay keeps updating behind it.
    let Some((menu, place)) = with_app(|app| (app.menu(), app.tray.place())) else {
        return;
    };
    match os::tray::menu(place, &menu.items()) {
        Ok(Some(command)) => chosen(command),
        Ok(None) => {}
        Err(error) => eprintln!("menu failed: {error:#}"),
    }
}

fn chosen(command: Command) {
    // Switching it on needs the same informed choice as on the first start.
    let reading = match command {
        Command::ReadMemory(true) => Some(Reading::Types),
        Command::ReadRating(true) => Some(Reading::Ratings),
        _ => None,
    };
    if let Some(reading) = reading
        && !ask_memory(reading)
    {
        return;
    }
    let reads = with_app(|app| {
        app.command(command);
        reads(&app.settings)
    });
    if let Some(reads) = reads {
        os::shell::allow_reading(reads);
    }
}

/// Whether the user allowed reading anything from the game's memory.
fn reads(settings: &Settings) -> bool {
    settings.read_memory == Some(true) || settings.read_rating == Some(true)
}
