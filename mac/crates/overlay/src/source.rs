//! Background thread that follows the game log, live or from a saved file.

use bg_log_watcher::{LatestUpdate, discover_logs, follow_latest_with_poll};
use bo_core::{
    clock::{elapsed_ms, line_clock_ms},
    game::{Game, MatchView, Stage},
    scene::{self, SceneLog},
};
use std::{
    cell::Cell,
    fs::File,
    io::{BufRead, BufReader},
    path::{Path, PathBuf},
    sync::{Arc, Mutex, MutexGuard, PoisonError},
    thread,
    time::{Duration, Instant},
};

/// The latest state, as read by the window thread.
#[derive(Debug, Clone)]
pub struct Latest {
    pub view: MatchView,
    pub last_line: Instant,
    /// Log time of the last line, so replays can use the log's clock.
    pub clock: u32,
    /// Whether the Battlegrounds screen is open, `None` if the game does not log it.
    pub on_screen: Option<bool>,
    /// Region code of the player, such as `EU`.
    pub region: Option<String>,
}

#[derive(Clone)]
pub struct Shared(Arc<Mutex<Latest>>);

impl Shared {
    pub fn new() -> Self {
        Self(Arc::new(Mutex::new(Latest {
            view: MatchView::default(),
            last_line: Instant::now(),
            clock: 0,
            on_screen: None,
            region: None,
        })))
    }

    fn lock(&self) -> MutexGuard<'_, Latest> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn get(&self) -> Latest {
        self.lock().clone()
    }

    fn touch(&self, clock: Option<u32>) {
        let mut latest = self.lock();
        latest.last_line = Instant::now();
        latest.clock = clock.unwrap_or(latest.clock);
    }

    fn publish(&self, view: &MatchView) {
        self.lock().view = view.clone();
    }
}

/// Follows the live log until the process ends. `wake` runs whenever the view changed.
pub fn follow_live(shared: Shared, wake: impl Fn() + Send + 'static) {
    thread::spawn(move || {
        loop {
            if let Some(logs) = discover_logs()
                && let Err(error) = follow(&logs, &shared, &wake)
            {
                eprintln!("log watcher stopped, retrying: {error}");
            }
            thread::sleep(Duration::from_secs(3));
        }
    });
}

fn follow(logs: &Path, shared: &Shared, wake: &impl Fn()) -> Result<(), String> {
    let mut game = Game::default();
    let (mut changed, mut lines) = (false, false);
    let in_match = Cell::new(false);
    follow_latest_with_poll(
        logs,
        || false,
        || Duration::from_millis(if in_match.get() { 100 } else { 500 }),
        |update| match update {
            LatestUpdate::Opened { plan, .. } => {
                game.reset(plan.preceding_matches);
                changed = true;
            }
            LatestUpdate::Reset => {
                game.reset(0);
                shared.publish(game.view());
                in_match.set(false);
                wake();
            }
            LatestUpdate::Line { bytes, .. } => {
                changed |= game.ingest(bytes);
                lines = true;
            }
            LatestUpdate::CaughtUp => {
                shared.touch(None);
                if std::mem::take(&mut lines) {
                    changed |= game.look_at_table();
                }
                if std::mem::take(&mut changed) {
                    shared.publish(game.view());
                    in_match.set(game.view().stage != Stage::Idle);
                    game.release_finished();
                    wake();
                }
            }
        },
    )
    .map_err(|error| error.to_string())
}

/// Follows which screen of the game is open.
pub fn follow_scene(shared: Shared, wake: impl Fn() + Send + 'static) {
    thread::spawn(move || {
        let mut scene = SceneLog::default();
        loop {
            if let Some(logs) = discover_logs() {
                let on_screen = scene.in_battlegrounds(&logs);
                let known = shared.get();
                if known.on_screen != on_screen {
                    shared.lock().on_screen = on_screen;
                    wake();
                }
                if known.region.is_none() && on_screen.is_some() {
                    let region = scene::region(&logs);
                    shared.lock().region = region;
                }
            }
            thread::sleep(Duration::from_secs(1));
        }
    });
}

/// Plays a saved log at `speed` times real time, then calls `done`.
pub fn replay(
    path: PathBuf,
    speed: f32,
    shared: Shared,
    wake: impl Fn() + Send + 'static,
    done: impl FnOnce(std::io::Result<()>) + Send + 'static,
) {
    thread::spawn(move || done(play(&path, speed, &shared, &wake)));
}

fn play(path: &Path, speed: f32, shared: &Shared, wake: &impl Fn()) -> std::io::Result<()> {
    let mut reader = BufReader::with_capacity(1 << 18, File::open(path)?);
    let (mut game, mut line) = (Game::default(), Vec::new());
    let mut previous = None;
    while reader.read_until(b'\n', &mut line)? > 0 {
        let text = line.trim_ascii_end();
        let clock = line_clock_ms(text);
        if let Some(now) = clock {
            let gap = elapsed_ms(previous.unwrap_or(now), now);
            // Out-of-order lines look like a gap of almost a day.
            if (50..3_600_000).contains(&gap) {
                if game.look_at_table() {
                    shared.publish(game.view());
                    wake();
                }
                thread::sleep(Duration::from_millis(u64::from(gap)).div_f32(speed));
            }
            if gap < 3_600_000 {
                previous = Some(now);
            }
        }
        let changed = game.ingest(text);
        shared.touch(clock);
        if changed {
            shared.publish(game.view());
            game.release_finished();
            wake();
        }
        line.clear();
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{fs, io::Write, sync::mpsc};

    /// Attaches in the middle of a match, then follows new lines and a new game session.
    #[test]
    fn follows_a_growing_log_and_a_new_session() {
        let logs = tempfile::tempdir().unwrap();
        let session = |name: &str| {
            let folder = logs.path().join(name);
            fs::create_dir(&folder).unwrap();
            File::create(folder.join("Power.log")).unwrap()
        };
        let turn = |file: &mut File, turn: u32| {
            for source in ["GameState", "PowerTaskList"] {
                writeln!(
                    file,
                    "D 18:0{turn}:00.0000000 {source}.DebugPrintPower() - TAG_CHANGE Entity=GameEntity tag=TURN value={turn} "
                )
                .unwrap();
            }
        };
        let start = |file: &mut File| {
            file.write_all(
                b"D 18:00:00.0000000 GameState.DebugPrintPower() - CREATE_GAME\n\
                  D 18:00:00.0000000 GameState.DebugPrintPower() -     GameEntity EntityID=1\n\
                  D 18:00:00.0000000 GameState.DebugPrintGame() - GameType=GT_BATTLEGROUNDS\n",
            )
            .unwrap();
        };
        let mut log = session("Hearthstone_2026_01_01_10_00_00");
        start(&mut log);
        turn(&mut log, 1);

        let shared = Shared::new();
        let (sender, changes) = mpsc::channel();
        let (path, watched) = (logs.path().to_owned(), shared.clone());
        thread::spawn(move || {
            follow(&path, &watched, &|| {
                let _ = sender.send(());
            })
        });
        let wait_for = |expected: (Stage, u32)| {
            let deadline = Instant::now() + Duration::from_secs(5);
            loop {
                let view = shared.get().view;
                if (view.stage, view.turn) == expected {
                    break;
                }
                assert!(Instant::now() < deadline, "still at {view:?}");
                let _ = changes.recv_timeout(Duration::from_millis(100));
            }
        };
        wait_for((Stage::Shop, 1));
        turn(&mut log, 2);
        wait_for((Stage::Combat, 1));
        turn(&mut log, 3);
        wait_for((Stage::Shop, 2));
        let mut next = session("Hearthstone_2026_01_01_12_00_00");
        start(&mut next);
        turn(&mut next, 1);
        wait_for((Stage::Shop, 1));
    }
}
