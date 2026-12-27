//! Odds of the fight on screen, and how lucky the last one was.

use crate::canvas::{BORDER, Bitmap, Color, MUTED, Painter, TEXT, Text};
use anyhow::Result;
use bg_card_db::Card;
use bg_state_engine::Combat;
use bo_core::{
    game::{FightId, MatchView, Outcome, Stage},
    layout::Rect,
    settings::Settings,
};
use bo_data::odds::{self, Luck, Odds, percent};
use std::{
    collections::BTreeMap,
    sync::{
        Arc, Mutex, MutexGuard, PoisonError,
        mpsc::{Sender, channel},
    },
    thread,
};

const WIN: Color = [0.36, 0.74, 0.50, 1.0];
const TIE: Color = [0.55, 0.57, 0.60, 1.0];
const LOSS: Color = [0.86, 0.39, 0.36, 1.0];
/// Numbers and words for good and bad luck or results.
pub const UP: Color = [0.45, 0.78, 0.56, 1.0];
pub const DOWN: Color = [0.90, 0.48, 0.45, 1.0];
const WARNING: Color = [1.0, 0.72, 0.30, 1.0];

/// By match and fight. `None` when the fight could not be simulated.
type Results = BTreeMap<(u64, FightId), Option<Arc<Odds>>>;

struct Request {
    fight: (u64, FightId),
    combat: Arc<Combat>,
    cards: Arc<Vec<Card>>,
}

/// Simulates fights in the background and remembers the odds of the current match.
pub struct Simulator {
    requests: Sender<Request>,
    results: Arc<Mutex<Results>>,
    /// The match and round that were followed last, and how many of its fights were asked for.
    asked: Option<(u64, u32, usize)>,
}

fn lock(results: &Mutex<Results>) -> MutexGuard<'_, Results> {
    results.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Simulator {
    pub fn new(wake: impl Fn() + Send + 'static) -> Self {
        let (requests, receiver) = channel::<Request>();
        let results = Arc::new(Mutex::new(Results::new()));
        let shared = results.clone();
        thread::spawn(move || {
            while let Ok(request) = receiver.recv() {
                let odds = odds::simulate(&request.combat, &request.cards)
                    .inspect_err(|error| eprintln!("cannot simulate the fight: {error:#}"));
                lock(&shared).insert(request.fight, odds.ok().map(Arc::new));
                wake();
            }
        });
        Self {
            requests,
            results,
            asked: None,
        }
    }

    /// Starts simulating every fight of the latest round, once.
    pub fn follow(&mut self, view: &MatchView, cards: &Arc<Vec<Card>>) {
        let Some(first) = view.fights.first() else {
            return;
        };
        // The cards may still be loading.
        if cards.is_empty() {
            return;
        }
        let round = first.id.0;
        if self.asked.is_some_and(|(game, ..)| game != view.id) {
            lock(&self.results).retain(|(game, _), _| *game == view.id);
        }
        let known = self
            .asked
            .filter(|asked| (asked.0, asked.1) == (view.id, round));
        let known = known.map_or(0, |(.., count)| count);
        for fight in view.fights.iter().skip(known) {
            // Fails only if the thread is gone, and then the panel keeps saying so.
            let _ = self.requests.send(Request {
                fight: (view.id, fight.id),
                combat: fight.fight.0.clone(),
                cards: cards.clone(),
            });
        }
        self.asked = Some((view.id, round, view.fights.len()));
    }

    /// `None` while the simulation runs, `Some(None)` when it failed.
    pub fn odds(&self, view: &MatchView, fight: FightId) -> Option<Option<Arc<Odds>>> {
        lock(&self.results).get(&(view.id, fight)).cloned()
    }
}

/// The odds during a fight. Redrawing is skipped while this stays equal.
#[derive(Debug, Clone, PartialEq)]
pub struct OddsPanel {
    odds: Option<Option<Arc<Odds>>>,
    /// In Duos another player may step in after this fight, so it says nothing about the damage.
    open: bool,
    scale: f32,
}

impl OddsPanel {
    /// `None` means the panel should be hidden. `odds` gives the odds of a fight.
    pub fn new(
        view: &MatchView,
        stage: Stage,
        settings: &Settings,
        odds: impl FnOnce(FightId) -> Option<Option<Arc<Odds>>>,
        scale: f32,
    ) -> Option<Self> {
        if stage != Stage::Combat || !settings.panels.odds {
            return None;
        }
        let fight = view.current_fight()?;
        Some(Self {
            odds: odds(fight.id),
            open: view.duos && !fight.deciding,
            scale,
        })
    }

    pub fn draw(&self, painter: &Painter) -> Result<Bitmap> {
        let px = |units: f32| units * self.scale;
        let text = |text: String, size: f32, weight: i32, color: Color| Text {
            text,
            size: px(size),
            weight,
            color,
        };
        let odds = match &self.odds {
            Some(Some(odds)) => odds,
            other => {
                let message = match other {
                    None => "Working out the odds…",
                    Some(_) => "No odds: this fight cannot be simulated",
                };
                let message = text(message.into(), 12.0, 400, MUTED);
                let width = painter.measure(&message)? + px(24.0);
                let bitmap = Bitmap::new(width.ceil() as i32, px(30.0).ceil() as i32)?;
                painter.paint(&bitmap, |painter| {
                    painter.panel(whole(&bitmap), px(8.0))?;
                    painter.text(&message, px(12.0), 0.0, bitmap.height as f32)
                })?;
                return Ok(bitmap);
            }
        };

        const WIDTH: f32 = 380.0;
        const MARGIN: f32 = 14.0;
        let warning = (!odds.unsure.is_empty()).then(|| {
            let missing = odds.unsure.join(", ");
            text(
                format!("Only a guess. Not simulated: {missing}"),
                12.0,
                600,
                WARNING,
            )
        });
        let height = if warning.is_some() { 88.0 } else { 68.0 };
        let bitmap = Bitmap::new(px(WIDTH).ceil() as i32, px(height).ceil() as i32)?;
        painter.paint(&bitmap, |painter| {
            painter.panel(whole(&bitmap), px(8.0))?;
            let (left, right, middle) = (px(MARGIN), px(WIDTH - MARGIN), px(WIDTH / 2.0));
            let (top, bottom) = (px(6.0), px(32.0));
            // A guess is dimmed, so it cannot be mistaken for real odds.
            let strong = if warning.is_some() { MUTED } else { TEXT };
            let label = |name: &str| text(name.into(), 12.0, 600, MUTED);
            let number = |chance: f32| text(percent(chance), 20.0, 700, strong);
            let gap = px(6.0);

            let (name, value) = (label("WIN"), number(odds.win));
            painter.text(&name, left, top, bottom)?;
            painter.text(&value, left + painter.measure(&name)? + gap, top, bottom)?;

            let (name, value) = (label("TIE"), number(odds.tie));
            let (name_width, value_width) = (painter.measure(&name)?, painter.measure(&value)?);
            let start = middle - (name_width + gap + value_width) / 2.0;
            painter.text(&name, start, top, bottom)?;
            painter.text(&value, start + name_width + gap, top, bottom)?;

            let (name, value) = (label("LOSS"), number(odds.loss));
            let start = right - painter.measure(&value)?;
            painter.text(&value, start, top, bottom)?;
            painter.text(&name, start - gap - painter.measure(&name)?, top, bottom)?;

            // The three chances as one bar, with small gaps between the parts.
            let (top, bottom, space) = (px(35.0).round(), px(40.0).round(), px(2.0));
            let mut x = left;
            for (chance, color) in [(odds.win, WIN), (odds.tie, TIE), (odds.loss, LOSS)] {
                let end = x + (right - left) * chance;
                if end - x > space {
                    painter.fill(x, top, end - space, bottom, color)?;
                }
                x = end;
            }

            let (top, bottom) = (px(43.0), px(62.0));
            let side = |chance: f32, kill: &str, damage: f32, verb: &str| {
                let mut parts = Vec::new();
                if self.open {
                    return text(String::new(), 12.0, 600, strong);
                }
                if chance > 0.0 {
                    parts.push(format!("{kill} {}", percent(chance)));
                }
                if damage > 0.0 {
                    parts.push(format!("{verb} {damage:.0}"));
                }
                text(parts.join("  ·  "), 12.0, 600, strong)
            };
            if self.open {
                let note = "Only the two boards on screen. A partner may step in.";
                painter.text(&text(note.into(), 12.0, 400, MUTED), left, top, bottom)?;
            }
            let ours = side(odds.kill, "lethal", odds.dealt, "avg. damage");
            painter.text(&ours, left, top, bottom)?;
            let theirs = side(odds.die, "you die", odds.taken, "avg. damage");
            painter.text(&theirs, right - painter.measure(&theirs)?, top, bottom)?;

            if let Some(warning) = warning {
                painter.fill(left, px(63.0), right, px(63.0) + 1.0, BORDER)?;
                let warning = painter.fit(warning, right - left)?;
                painter.text(&warning, left, px(65.0), px(84.0))?;
            }
            Ok(())
        })?;
        Ok(bitmap)
    }
}

/// How the last fight went compared with its odds, shown in the shop.
#[derive(Debug, Clone, PartialEq)]
pub struct LuckPanel {
    last: Outcome,
    odds: Option<Arc<Odds>>,
    /// The last round of Duos may have had several fights with odds of their own.
    duos: bool,
    /// Of all fights so far. `None` before the first known odds.
    total: Option<Luck>,
    scale: f32,
}

impl LuckPanel {
    pub fn new(
        view: &MatchView,
        stage: Stage,
        settings: &Settings,
        odds: impl Fn(FightId) -> Option<Option<Arc<Odds>>>,
        scale: f32,
    ) -> Option<Self> {
        if stage != Stage::Shop || !settings.panels.luck {
            return None;
        }
        let last = *view.outcomes.last()?;
        let known: Vec<_> = view
            .outcomes
            .iter()
            .filter_map(|outcome| Some((odds(outcome.fight)??, outcome.result)))
            .collect();
        Some(Self {
            last,
            odds: odds(last.fight).flatten(),
            duos: view.duos,
            total: Luck::of(known.iter().map(|(odds, result)| (&**odds, *result))),
            scale,
        })
    }

    fn last(&self) -> String {
        let result = match self.last.damage {
            Some(0) => "Tied".to_owned(),
            Some(damage) if damage > 0 => format!("Won by {damage}"),
            Some(damage) => format!("Lost by {}", -damage),
            None => ["Lost", "Tied", "Won"][(self.last.result + 1) as usize].to_owned(),
        };
        match self.odds.as_ref().filter(|_| !self.duos) {
            Some(odds) if odds.unsure.is_empty() => {
                let chance = percent(odds.chance_of(self.last.result));
                format!("{result}, a {chance} chance")
            }
            Some(_) => format!("{result}, odds were a guess"),
            None => result,
        }
    }

    pub fn draw(&self, painter: &Painter) -> Result<Bitmap> {
        let px = |units: f32| units * self.scale;
        let text = |text: &str, size: f32, weight: i32, color: Color| Text {
            text: text.into(),
            size: px(size),
            weight,
            color,
        };
        let title = if self.duos {
            "LAST ROUND"
        } else {
            "LAST FIGHT"
        };
        let mut parts = vec![
            (text(title, 11.0, 600, MUTED), px(6.0)),
            (text(&self.last(), 13.0, 600, TEXT), px(16.0)),
        ];
        if let Some(total) = &self.total {
            parts.push((text("LUCK", 11.0, 600, MUTED), px(6.0)));
            let name = text(total.name(), 13.0, 700, luck_color(total));
            parts.push((name, px(6.0)));
            parts.push((text(&total.detail(), 12.0, 400, TEXT), px(16.0)));
        }
        let mut x = px(12.0);
        let mut placed = Vec::new();
        for (part, gap) in parts {
            let width = painter.measure(&part)?;
            placed.push((x, part));
            x += width + gap;
        }
        let width = x - px(4.0);
        let bitmap = Bitmap::new(width.ceil() as i32, px(28.0).ceil() as i32)?;
        painter.paint(&bitmap, |painter| {
            painter.panel(whole(&bitmap), px(8.0))?;
            for (x, part) in &placed {
                painter.text(part, *x, 0.0, bitmap.height as f32)?;
            }
            Ok(())
        })?;
        Ok(bitmap)
    }
}

pub fn luck_color(luck: &Luck) -> Color {
    match luck.level() {
        1.. => UP,
        0 => TEXT,
        _ => DOWN,
    }
}

pub fn whole(bitmap: &Bitmap) -> Rect {
    Rect {
        x: 0,
        y: 0,
        width: bitmap.width,
        height: bitmap.height,
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use crate::canvas::Picture;
    use bo_core::game::{Fight, Fighters, LoggedFight};
    use bo_data::cards::{self, Cards};

    /// A match in its fight of `round`.
    pub fn fighting(round: u32) -> MatchView {
        let combat = serde_json::json!({
            "round": round, "clock": "", "expected_opponent_seat": null,
            "observed_opponent_seat": null, "observed_opponent_hero": null,
            "observed_ghost": null, "friendly": [], "opposing": []
        });
        let fight = LoggedFight {
            id: (round, 1),
            fight: Fight(Arc::new(serde_json::from_value(combat).unwrap())),
            fighters: None,
            partner: false,
            deciding: true,
        };
        MatchView {
            id: 1,
            stage: Stage::Combat,
            turn: round,
            fights: Arc::new(vec![fight]),
            ..Default::default()
        }
    }

    /// The first or the last fight of a round of Duos.
    fn duos(deciding: bool) -> MatchView {
        let mut view = fighting(4);
        let fighters = Fighters {
            friendly: 1,
            opposing: 5,
        };
        view.duos = true;
        view.on_screen = Some(fighters);
        let fight = &mut Arc::make_mut(&mut view.fights)[0];
        fight.fighters = Some(fighters);
        fight.deciding = deciding;
        view
    }

    pub fn sample(unsure: &[&str]) -> Odds {
        Odds {
            win: 0.284,
            tie: 0.082,
            loss: 0.634,
            kill: 0.004,
            die: 0.121,
            dealt: 7.6,
            taken: 11.3,
            unsure: unsure.iter().map(|&name| name.to_owned()).collect(),
        }
    }

    fn shop(damage: &[i16]) -> MatchView {
        let outcomes = damage.iter().zip(1..);
        MatchView {
            stage: Stage::Shop,
            turn: damage.len() as u32 + 1,
            outcomes: Arc::new(
                outcomes
                    .map(|(&damage, round)| Outcome {
                        fight: (round, 1),
                        result: damage.signum() as i8,
                        damage: Some(damage),
                    })
                    .collect(),
            ),
            ..Default::default()
        }
    }

    #[test]
    fn odds_show_only_for_the_fight_on_screen() {
        let (settings, known) = (Settings::default(), Some(Some(Arc::new(sample(&[])))));
        let panel = |view: &MatchView, stage, settings: &Settings| {
            OddsPanel::new(view, stage, settings, |_| known.clone(), 1.0)
        };
        let view = fighting(4);
        assert!(panel(&view, Stage::Combat, &settings).is_some());
        assert!(panel(&view, Stage::Shop, &settings).is_none());
        // The log is a fight ahead of the screen, or has not reached this one yet.
        for turn in [3, 5] {
            let other = MatchView {
                turn,
                ..view.clone()
            };
            assert!(panel(&other, Stage::Combat, &settings).is_none());
        }
        let mut off = settings.clone();
        off.panels.odds = false;
        assert!(panel(&view, Stage::Combat, &off).is_none());
    }

    #[test]
    fn every_state_can_be_drawn() {
        let painter = Painter::new().unwrap();
        let settings = Settings::default();
        let height = |odds: Option<Option<Odds>>| {
            let odds = odds.map(|odds| odds.map(Arc::new));
            OddsPanel::new(&fighting(4), Stage::Combat, &settings, |_| odds, 1.0)
                .unwrap()
                .draw(&painter)
                .unwrap()
                .height
        };
        assert_eq!(height(None), 30);
        assert_eq!(height(Some(None)), 30);
        assert_eq!(height(Some(Some(sample(&[])))), 68);
        // A guess has an extra line that says so.
        assert_eq!(height(Some(Some(sample(&["Some Minion"])))), 88);
    }

    #[test]
    fn luck_describes_the_last_fight() {
        let settings = Settings::default();
        let lines = |damage: &[i16], odds: fn(FightId) -> Option<Option<Arc<Odds>>>| {
            let panel = LuckPanel::new(&shop(damage), Stage::Shop, &settings, odds, 1.0)?;
            let total = panel.total.map(|t| format!("{}, {}", t.name(), t.detail()));
            Some((panel.last(), total))
        };
        assert_eq!(lines(&[], |_| None), None);
        assert_eq!(lines(&[-3], |_| None), Some(("Lost by 3".into(), None)));
        let sure = |_| Some(Some(Arc::new(sample(&[]))));
        let (last, total) = lines(&[-3, 9, 9], sure).unwrap();
        assert_eq!(last, "Won by 9, a 28% chance");
        // 2 wins from 3 fights that promised 0.325 each.
        let words = "Lucky, 1 more win than expected";
        assert_eq!(total.as_deref(), Some(words));
        let guess = |_| Some(Some(Arc::new(sample(&["X"]))));
        assert_eq!(
            lines(&[0], guess),
            Some(("Tied, odds were a guess".into(), None))
        );
    }

    #[test]
    fn duos_has_odds_for_the_two_boards_on_screen() {
        let settings = Settings::default();
        let odds = |_| Some(Some(Arc::new(sample(&[]))));
        let panel = |view: &MatchView| OddsPanel::new(view, Stage::Combat, &settings, odds, 1.0);
        let mut view = duos(false);
        assert!(panel(&view).unwrap().open && !panel(&duos(true)).unwrap().open);
        // The next player stepped in, and that fight was not logged yet.
        view.on_screen.as_mut().unwrap().opposing = 6;
        assert!(panel(&view).is_none());

        // The last fight was a tie, but the opponent's partner still had minions.
        let mut view = shop(&[-3]);
        view.duos = true;
        Arc::make_mut(&mut view.outcomes)[0].result = 0;
        let shown = LuckPanel::new(&view, Stage::Shop, &settings, odds, 1.0).unwrap();
        assert_eq!(shown.last(), "Lost by 3");
    }

    #[test]
    fn every_fight_of_a_round_is_simulated_once() {
        let mut simulator = Simulator::new(|| {});
        let (requests, receiver) = channel();
        simulator.requests = requests;
        let file = r#"[{"id":"A","dbfId":1,"name":"A","type":"MINION","techLevel":1,
            "isBattlegroundsPoolMinion":true}]"#;
        let cards = cards::parse(file.as_bytes()).unwrap();
        let cards = Arc::new(Cards::split(cards).1);
        assert_eq!(cards.len(), 1);
        let mut view = duos(false);
        simulator.follow(&view, &Arc::default());
        simulator.follow(&view, &cards);
        simulator.follow(&view, &cards);
        let mut second = view.fights[0].clone();
        second.id = (4, 2);
        Arc::make_mut(&mut view.fights).push(second);
        simulator.follow(&view, &cards);
        let next = fighting(5);
        simulator.follow(&next, &cards);
        let asked: Vec<_> = receiver.try_iter().map(|request| request.fight).collect();
        assert_eq!(asked, [(1, (4, 1)), (1, (4, 2)), (1, (5, 1))]);
    }

    /// Writes `target/preview/odds.bmp`.
    #[test]
    #[ignore = "writes a picture for looking at"]
    fn odds_preview() {
        let painter = Painter::new().unwrap();
        let settings = Settings::default();
        let mut picture = Picture::new(620, 820);
        let mut top = 12;
        let certain = Odds {
            win: 1.0,
            kill: 1.0,
            dealt: 14.0,
            ..Default::default()
        };
        let guess = sample(&["Timewarped Shivarra"]);
        for (odds, scale) in [
            (Some(Some(sample(&[]))), 1.0),
            (Some(Some(guess)), 1.0),
            (Some(Some(certain)), 1.0),
            (None, 1.0),
            (Some(None), 1.0),
            (Some(Some(sample(&[]))), 1.5),
        ] {
            let odds = odds.map(|odds| odds.map(Arc::new));
            let bitmap = OddsPanel::new(&fighting(4), Stage::Combat, &settings, |_| odds, scale)
                .unwrap()
                .draw(&painter)
                .unwrap();
            picture.add(&bitmap, 12, top);
            top += bitmap.height + 12;
        }
        for deciding in [false, true] {
            let odds = |_| Some(Some(Arc::new(sample(&[]))));
            let bitmap = OddsPanel::new(&duos(deciding), Stage::Combat, &settings, odds, 1.0)
                .unwrap()
                .draw(&painter)
                .unwrap();
            picture.add(&bitmap, 12, top);
            top += bitmap.height + 12;
        }
        let odds = |_| Some(Some(Arc::new(sample(&[]))));
        for fights in [&[-3, 9][..], &[9, 9, 9], &[-3; 9], &[-3, -3, 9, -3]] {
            let bitmap = LuckPanel::new(&shop(fights), Stage::Shop, &settings, odds, 1.0)
                .unwrap()
                .draw(&painter)
                .unwrap();
            picture.add(&bitmap, 12, top);
            top += bitmap.height + 8;
        }
        picture.save("odds");
    }
}
