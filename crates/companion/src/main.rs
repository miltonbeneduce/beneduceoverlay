//! A window for the history, the review of single matches, and the settings. It runs on its own, so
//! its memory is free again once it is closed.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod chart;
mod history;
mod logo;
mod pictures;
mod review;
mod settings;
mod theme;
mod trial;

use anyhow::Context as _;
use bo_core::game::Fight;
use bo_data::{
    Bracket,
    cards::base_hero,
    store::{Data, Store as Cache},
};
use bo_store::{Game, Round, Store, default_path};
use eframe::egui;
use pictures::Pictures;
use std::{
    sync::{Arc, Mutex, PoisonError},
    thread,
    time::{Duration, Instant},
};
use windows::{
    Win32::{
        Foundation::{ERROR_ALREADY_EXISTS, GetLastError},
        System::Threading::CreateMutexW,
        UI::WindowsAndMessaging::{
            FindWindowW, IsIconic, MB_ICONERROR, MB_OK, MessageBoxW, SW_RESTORE,
            SetForegroundWindow, ShowWindow,
        },
    },
    core::{HSTRING, w},
};

const TITLE: &str = "Beneduce Overlay: history, review and settings";
/// How often new matches are looked for.
const REFRESH: Duration = Duration::from_secs(5);

/// What several pages show.
#[derive(Default)]
struct Shared {
    store: Option<Store>,
    /// Newest first.
    games: Vec<Game>,
    data: Arc<Data>,
}

impl Shared {
    fn hero(&self, id: &str) -> String {
        let hero = self.data.cards.get(base_hero(id));
        hero.map_or_else(|| "Unknown hero".into(), |hero| hero.name.clone())
    }

    fn rounds(&self, game: i64) -> Vec<Round> {
        let rounds = self.store.as_ref().map(|store| store.rounds(game));
        match rounds {
            Some(Ok(rounds)) => rounds,
            Some(Err(error)) => {
                eprintln!("{error:#}");
                Vec::new()
            }
            None => Vec::new(),
        }
    }

    fn fight(&self, game: i64, round: u32) -> Option<Fight> {
        let fight = self.store.as_ref()?.fight(game, round);
        fight.unwrap_or_else(|error| {
            eprintln!("{error:#}");
            None
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
enum Page {
    #[default]
    History,
    Review,
    Settings,
}

struct App {
    page: Page,
    shared: Shared,
    loaded: Arc<Mutex<Option<Arc<Data>>>>,
    refreshed: Option<Instant>,
    range: history::Range,
    review: review::Review,
    settings: settings::File,
    pictures: Pictures,
    logo: logo::Logo,
    problem: Option<String>,
    accent: Option<egui::Color32>,
    #[cfg(debug_assertions)]
    shots: shots::Shots,
}

impl App {
    fn new(ctx: &egui::Context) -> Self {
        theme::fonts(ctx);
        let settings = settings::File::standard();
        let loaded = Arc::new(Mutex::new(None));
        let (shared, wake, bracket) = (loaded.clone(), ctx.clone(), settings.now.bracket);
        thread::spawn(move || {
            let Some(folder) = Cache::default_folder() else {
                return;
            };
            let (data, errors) = Cache::new(folder).load(Bracket::valid(bracket));
            for error in errors {
                eprintln!("{error:#}");
            }
            *shared.lock().unwrap_or_else(PoisonError::into_inner) = Some(Arc::new(data));
            wake.request_repaint();
        });
        let store = default_path()
            .context("there is no place for the history")
            .and_then(|path| Store::open(&path));
        let (store, problem) = match store {
            Ok(store) => (Some(store), None),
            Err(error) => (
                None,
                Some(format!("The history cannot be opened: {error:#}")),
            ),
        };
        Self {
            page: Page::default(),
            shared: Shared {
                store,
                ..Default::default()
            },
            loaded,
            refreshed: None,
            range: history::Range::default(),
            review: review::Review::default(),
            settings,
            pictures: Pictures::new(ctx.clone()),
            logo: logo::Logo::default(),
            problem,
            accent: None,
            #[cfg(debug_assertions)]
            shots: shots::Shots::from_args(),
        }
    }

    fn refresh(&mut self) {
        let mut loaded = self.loaded.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(data) = loaded.take() {
            self.shared.data = data;
        }
        drop(loaded);
        self.settings.follow();
        if self.refreshed.is_some_and(|last| last.elapsed() < REFRESH) {
            return;
        }
        self.refreshed = Some(Instant::now());
        if let Some(store) = &self.shared.store {
            match store.games(u32::MAX) {
                Ok(games) => self.shared.games = games,
                Err(error) => self.problem = Some(format!("The history cannot be read: {error:#}")),
            }
        }
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _: &mut eframe::Frame) {
        self.refresh();
        // New matches and changes in the tray menu also arrive while nobody moves the mouse.
        ui.ctx().request_repaint_after(Duration::from_secs(1));
        let accent = theme::color(self.settings.now.accent_rgb());
        if self.accent != Some(accent) {
            self.accent = Some(accent);
            theme::style(ui.ctx(), accent);
        }
        #[cfg(debug_assertions)]
        if let Some(page) = self.shots.next(ui.ctx()) {
            self.page = page;
        }
        let frame = egui::Frame::new()
            .fill(theme::BACKGROUND)
            .inner_margin(egui::Margin::same(14));
        egui::CentralPanel::default().frame(frame).show(ui, |ui| {
            ui.horizontal(|ui| {
                for (page, name) in [
                    (Page::History, "History"),
                    (Page::Review, "Game review"),
                    (Page::Settings, "Settings"),
                ] {
                    let color = if self.page == page {
                        accent
                    } else {
                        theme::MUTED
                    };
                    let label = egui::Label::new(theme::strong(name, 18.0).color(color));
                    let label = label.selectable(false).sense(egui::Sense::click());
                    let label = ui
                        .add(label)
                        .on_hover_cursor(egui::CursorIcon::PointingHand);
                    if label.clicked() {
                        self.page = page;
                    }
                    ui.add_space(10.0);
                }
                self.logo.show(ui, accent);
            });
            ui.add_space(8.0);
            if let Some(problem) = &self.problem {
                ui.label(problem);
            }
            match self.page {
                Page::History => history::show(ui, &self.shared, &mut self.range, accent),
                Page::Review => {
                    self.review
                        .show(ui, &self.shared, &mut self.pictures, accent);
                }
                Page::Settings => self.settings.show(ui),
            }
        });
    }

    fn persist_egui_memory(&self) -> bool {
        false
    }
}

/// Brings the window of an earlier start to the front. Returns `false` if there is none.
fn show_running() -> bool {
    // SAFETY: all strings are valid and null-terminated; the handle stays open until the end.
    unsafe {
        let mutex = CreateMutexW(None, false, w!("BeneduceOverlay.Companion"));
        if mutex.is_err() || GetLastError() != ERROR_ALREADY_EXISTS {
            return false;
        }
        if let Ok(hwnd) = FindWindowW(None, &HSTRING::from(TITLE)) {
            if IsIconic(hwnd).as_bool() {
                let _ = ShowWindow(hwnd, SW_RESTORE);
            }
            let _ = SetForegroundWindow(hwnd);
        }
        true
    }
}

fn main() {
    if show_running() {
        return;
    }
    let accent = settings::File::standard().now.accent_rgb();
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_icon(logo::icon(theme::color(accent)))
            .with_inner_size([1240.0, 800.0])
            .with_min_inner_size([980.0, 560.0]),
        ..Default::default()
    };
    let run = eframe::run_native(
        TITLE,
        options,
        Box::new(|creation| Ok(Box::new(App::new(&creation.egui_ctx)))),
    );
    if let Err(error) = run {
        let text = format!("The window cannot be opened: {error}");
        // SAFETY: both strings are valid and null-terminated.
        unsafe {
            MessageBoxW(
                None,
                &HSTRING::from(text),
                w!("Beneduce Overlay"),
                MB_OK | MB_ICONERROR,
            );
        }
    }
}

/// `--shots <folder>` writes a picture of every page and quits. Only in debug builds.
#[cfg(debug_assertions)]
mod shots {
    use super::Page;
    use eframe::egui;
    use std::{path::PathBuf, time::Instant};

    pub struct Shots {
        folder: Option<PathBuf>,
        started: Instant,
        taken: usize,
        asked: bool,
    }

    impl Shots {
        const PAGES: [(Page, &str); 3] = [
            (Page::History, "history"),
            (Page::Review, "review"),
            (Page::Settings, "settings"),
        ];

        pub fn from_args() -> Self {
            let mut args = std::env::args_os().skip_while(|arg| arg != "--shots");
            args.next();
            Self {
                folder: args.next().map(PathBuf::from),
                started: Instant::now(),
                taken: 0,
                asked: false,
            }
        }

        /// The page to show now. Each one gets a few seconds to load its pictures.
        pub fn next(&mut self, ctx: &egui::Context) -> Option<Page> {
            let folder = self.folder.clone()?;
            ctx.request_repaint();
            let waited = self.started.elapsed().as_secs_f32();
            let Some((page, name)) = Self::PAGES.get(self.taken) else {
                if waited > 1.0 {
                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                }
                return None;
            };
            // The picture is taken a frame later, so the page must stay a little longer.
            if waited > 7.0 && self.asked {
                self.taken += 1;
                self.started = Instant::now();
                self.asked = false;
            } else if waited > 6.0 && !self.asked {
                self.asked = true;
                let file = folder.join(format!("{name}.png"));
                ctx.request_screenshot(move |image: std::sync::Arc<egui::ColorImage>| {
                    let [width, height] = image.resolution().map(|side| side as u32);
                    let bytes: Vec<u8> = image.pixels().iter().flat_map(|p| p.to_array()).collect();
                    let size = image::ExtendedColorType::Rgba8;
                    if let Err(error) = image::save_buffer(&file, &bytes, width, height, size) {
                        eprintln!("{error}");
                    }
                });
            }
            Some(*page)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    pub fn game(hero: &str, place: u8) -> Game {
        Game {
            id: 1,
            ended: "2026-12-22 20:00:00".into(),
            hero: hero.into(),
            place,
            turns: 10,
            tribes: Vec::new(),
            comp: None,
            rating: None,
            rating_after: None,
            luck: None,
            deity: None,
            totals: None,
        }
    }

    #[test]
    fn unknown_heroes_do_not_break_the_page() {
        let shared = Shared::default();
        assert_eq!(shared.hero("X"), "Unknown hero");
        assert!(shared.rounds(3).is_empty());
    }
}
