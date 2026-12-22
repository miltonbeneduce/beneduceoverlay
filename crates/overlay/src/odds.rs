//! Odds of the fight on screen, and how lucky the last one was.

use crate::canvas::{BORDER, Bitmap, Color, MUTED, Painter, TEXT, Text};
use anyhow::Result;
use bg_card_db::Card;
use bg_state_engine::Combat;
use bo_core::{
    game::{MatchView, Outcome, Stage},
    layout::Rect,
    settings::Settings,
};
use bo_data::odds::{self, Odds};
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
const WARNING: Color = [1.0, 0.72, 0.30, 1.0];

/// Match and round.
type FightId = (u64, u32);
/// `None` when the fight could not be simulated.
type Results = BTreeMap<FightId, Option<Arc<Odds>>>;

struct Request {
    fight: FightId,
    combat: Arc<Combat>,
    cards: Arc<Vec<Card>>,
}

/// Simulates fights in the background and remembers the odds of the current match.
pub struct Simulator {
    requests: Sender<Request>,
    results: Arc<Mutex<Results>>,
    asked: Option<FightId>,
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

    /// Starts simulating the latest fight, once.
    pub fn follow(&mut self, view: &MatchView, cards: &Arc<Vec<Card>>) {
        let Some(fight) = &view.fight else {
            return;
        };
        let id = (view.id, fight.0.round);
        // The cards may still be loading.
        if self.asked == Some(id) || cards.is_empty() {
            return;
        }
        if self.asked.is_some_and(|(game, _)| game != view.id) {
            lock(&self.results).retain(|(game, _), _| *game == view.id);
        }
        self.asked = Some(id);
        // Fails only if the thread is gone, and then the panel keeps saying so.
        let _ = self.requests.send(Request {
            fight: id,
            combat: fight.0.clone(),
            cards: cards.clone(),
        });
    }

    /// `None` while the simulation runs, `Some(None)` when it failed.
    pub fn odds(&self, view: &MatchView, round: u32) -> Option<Option<Arc<Odds>>> {
        lock(&self.results).get(&(view.id, round)).cloned()
    }
}

/// The odds during a fight. Redrawing is skipped while this stays equal.
#[derive(Debug, Clone, PartialEq)]
pub struct OddsPanel {
    odds: Option<Option<Arc<Odds>>>,
    scale: f32,
}

impl OddsPanel {
    /// `None` means the panel should be hidden. `odds` gives the odds of a round.
    pub fn new(
        view: &MatchView,
        stage: Stage,
        settings: &Settings,
        odds: impl FnOnce(u32) -> Option<Option<Arc<Odds>>>,
        scale: f32,
    ) -> Option<Self> {
        if stage != Stage::Combat || !settings.panels.odds {
            return None;
        }
        let fight = view.current_fight()?;
        Some(Self {
            odds: odds(fight.round),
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
                if chance > 0.0 {
                    parts.push(format!("{kill} {}", percent(chance)));
                }
                if damage > 0.0 {
                    parts.push(format!("{verb} {damage:.0}"));
                }
                text(parts.join("  ·  "), 12.0, 600, strong)
            };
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
    /// Wins above what all fights so far promised. `None` before the first known odds.
    total: Option<f32>,
    accent: [f32; 3],
    scale: f32,
}

impl LuckPanel {
    pub fn new(
        view: &MatchView,
        stage: Stage,
        settings: &Settings,
        odds: impl Fn(u32) -> Option<Option<Arc<Odds>>>,
        scale: f32,
    ) -> Option<Self> {
        if stage != Stage::Shop || !settings.panels.luck {
            return None;
        }
        let last = *view.outcomes.last()?;
        let known: Vec<_> = view
            .outcomes
            .iter()
            .filter_map(|outcome| Some((odds(outcome.round)??, outcome.damage)))
            .collect();
        let sure = known.iter().any(|(odds, _)| odds.unsure.is_empty());
        Some(Self {
            last,
            odds: odds(last.round).flatten(),
            total: sure.then(|| odds::luck(known.iter().map(|(odds, damage)| (&**odds, *damage)))),
            accent: settings.accent_rgb(),
            scale,
        })
    }

    fn lines(&self) -> (String, Option<String>) {
        let result = match self.last.damage {
            0 => "Tied".to_owned(),
            damage if damage > 0 => format!("Won by {damage}"),
            damage => format!("Lost by {}", -damage),
        };
        let first = match &self.odds {
            Some(odds) if odds.unsure.is_empty() => {
                let chance = percent(odds.chance_of(self.last.damage));
                format!("{result}, a {chance} chance")
            }
            Some(_) => format!("{result}, odds were a guess"),
            None => result,
        };
        let total = self.total.map(|total| {
            // Avoids showing "-0.0".
            let total = (total * 10.0).round() / 10.0 + 0.0;
            format!("{total:+.1} wins")
        });
        (first, total)
    }

    pub fn draw(&self, painter: &Painter) -> Result<Bitmap> {
        let px = |units: f32| units * self.scale;
        let [r, g, b] = self.accent;
        let text = |text: &str, size: f32, weight: i32, color: Color| Text {
            text: text.into(),
            size: px(size),
            weight,
            color,
        };
        let (last, total) = self.lines();
        let mut parts = vec![
            (text("LAST FIGHT", 11.0, 600, MUTED), px(6.0)),
            (text(&last, 13.0, 600, TEXT), px(16.0)),
        ];
        if let Some(total) = &total {
            parts.push((text("LUCK", 11.0, 600, MUTED), px(6.0)));
            parts.push((text(total, 13.0, 700, [r, g, b, 1.0]), px(16.0)));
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

pub fn whole(bitmap: &Bitmap) -> Rect {
    Rect {
        x: 0,
        y: 0,
        width: bitmap.width,
        height: bitmap.height,
    }
}

/// Rounded, but only certain results are 0% or 100%.
fn percent(chance: f32) -> String {
    match chance * 100.0 {
        0.0 => "0%".into(),
        value if value < 1.0 => "<1%".into(),
        value if value > 99.0 && value < 100.0 => ">99%".into(),
        value => format!("{value:.0}%"),
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use crate::canvas::Picture;
    use bo_core::game::Fight;

    /// A match in its fight of `round`.
    pub fn fighting(round: u32) -> MatchView {
        let combat = serde_json::json!({
            "round": round, "clock": "", "expected_opponent_seat": null,
            "observed_opponent_seat": null, "observed_opponent_hero": null,
            "observed_ghost": null, "friendly": [], "opposing": []
        });
        MatchView {
            id: 1,
            stage: Stage::Combat,
            turn: round,
            fight: Some(Fight(Arc::new(serde_json::from_value(combat).unwrap()))),
            ..Default::default()
        }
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
                    .map(|(&damage, round)| Outcome { round, damage })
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
        let lines = |damage: &[i16], odds: fn(u32) -> Option<Option<Arc<Odds>>>| {
            LuckPanel::new(&shop(damage), Stage::Shop, &settings, odds, 1.0).map(|p| p.lines())
        };
        assert_eq!(lines(&[], |_| None), None);
        assert_eq!(lines(&[-3], |_| None), Some(("Lost by 3".into(), None)));
        let sure = |_| Some(Some(Arc::new(sample(&[]))));
        let (last, total) = lines(&[-3, 9, 9], sure).unwrap();
        assert_eq!(last, "Won by 9, a 28% chance");
        // 2 wins from 3 fights that promised 0.325 each.
        assert_eq!(total.as_deref(), Some("+1.0 wins"));
        let guess = |_| Some(Some(Arc::new(sample(&["X"]))));
        assert_eq!(
            lines(&[0], guess),
            Some(("Tied, odds were a guess".into(), None))
        );
    }

    #[test]
    fn only_certain_results_are_0_or_100_percent() {
        let texts = [0.0, 0.001, 0.284, 0.999, 1.0].map(percent);
        assert_eq!(texts, ["0%", "<1%", "28%", ">99%", "100%"]);
    }

    /// Writes `target/preview/odds.bmp`.
    #[test]
    #[ignore = "writes a picture for looking at"]
    fn odds_preview() {
        let painter = Painter::new().unwrap();
        let settings = Settings::default();
        let mut picture = Picture::new(620, 560);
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
        let odds = |_| Some(Some(Arc::new(sample(&[]))));
        let bitmap = LuckPanel::new(&shop(&[-3, 9]), Stage::Shop, &settings, odds, 1.0)
            .unwrap()
            .draw(&painter)
            .unwrap();
        picture.add(&bitmap, 12, top);
        picture.save("odds");
    }
}
