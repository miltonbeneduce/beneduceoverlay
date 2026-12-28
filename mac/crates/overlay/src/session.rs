//! The matches of this session, shown on the Battlegrounds screen between games.

use crate::{
    canvas::{BORDER, Bitmap, Color, MUTED, Painter, TEXT, Text},
    odds::{DOWN, UP, luck_color, whole},
};
use anyhow::Result;
use bo_core::{
    game::{Stage, is_top, places},
    settings::Settings,
};
use bo_data::{cards::Cards, odds::Luck};
use bo_store::Game;

const WIDTH: f32 = 250.0;
const MARGIN: f32 = 12.0;
const ROW: f32 = 25.0;
const LISTED: usize = 10;

/// What the panel shows. Redrawing is skipped while this stays equal.
#[derive(Debug, Clone, PartialEq)]
pub struct Session {
    /// Solo and Duos have ratings of their own, so only one of them is shown.
    duos: bool,
    rating: Option<i32>,
    /// Place, hero name and rating change, newest first.
    games: Vec<(u8, String, Option<i32>)>,
    luck: Option<Luck>,
    accent: [f32; 3],
    scale: f32,
}

impl Session {
    /// `on_screen` says whether the Battlegrounds screen is open, `None` if that is unknown.
    /// `rating` belongs to the mode in `duos`.
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        stage: Stage,
        on_screen: Option<bool>,
        settings: &Settings,
        cards: &Cards,
        games: &[Game],
        duos: bool,
        rating: Option<i32>,
        scale: f32,
    ) -> Option<Self> {
        let games: Vec<&Game> = games.iter().filter(|game| game.duos == duos).collect();
        let between = matches!(stage, Stage::Idle | Stage::GameOver)
            && on_screen.unwrap_or(stage == Stage::GameOver);
        if !between || !settings.panels.session || (games.is_empty() && rating.is_none()) {
            return None;
        }
        let row = |game: &&Game| {
            let name = cards.hero_name(&game.hero);
            (game.place, name, game.rating_change())
        };
        Some(Self {
            duos,
            rating: rating.or_else(|| games.iter().find_map(|game| game.rating_after)),
            games: games.iter().map(row).collect(),
            luck: Luck::total(games.iter().filter_map(|game| game.luck)),
            accent: settings.accent_rgb(),
            scale,
        })
    }

    /// Sum of the known rating changes.
    fn change(&self) -> Option<i32> {
        let changes: Vec<i32> = self.games.iter().filter_map(|game| game.2).collect();
        (!changes.is_empty()).then(|| changes.iter().sum())
    }

    fn summary(&self) -> String {
        let count = self.games.len();
        if count == 0 {
            return "No games yet".into();
        }
        let sum: f32 = self.games.iter().map(|game| f32::from(game.0)).sum();
        let average = sum / count as f32;
        let top = self.games.iter().filter(|game| is_top(game.0, self.duos));
        let (top, half) = (top.count(), places(self.duos) / 2);
        let games = if count == 1 { "game" } else { "games" };
        format!("{count} {games}  ·  {average:.1} average  ·  {top} top {half}")
    }

    pub fn draw(&self, painter: &Painter) -> Result<Bitmap> {
        let px = |units: f32| units * self.scale;
        let [r, g, b] = self.accent;
        let accent = [r, g, b, 1.0];
        let text = |text: String, size: f32, weight: i32, color: Color| Text {
            text,
            size: px(size),
            weight,
            color,
        };
        let signed = |change: i32| {
            let color = match change {
                1.. => UP,
                0 => MUTED,
                _ => DOWN,
            };
            text(format!("{change:+}"), 13.0, 700, color)
        };
        let rows = &self.games[..self.games.len().min(LISTED)];
        let list = ROW * rows.len() as f32 + if rows.is_empty() { 0.0 } else { 12.0 };
        let top = if self.rating.is_some() { 74.0 } else { 50.0 };
        let luck = if self.luck.is_some() { 18.0 } else { 0.0 };
        let height = top + luck + list + 6.0;
        let bitmap = Bitmap::new(px(WIDTH).ceil() as i32, px(height).ceil() as i32)?;
        painter.paint(&bitmap, |painter| {
            painter.panel(whole(&bitmap), px(8.0))?;
            let (left, right) = (px(MARGIN), px(WIDTH - MARGIN));
            let title = if self.duos {
                "This session in Duos"
            } else {
                "This session"
            };
            let title = text(title.into(), 13.0, 700, accent);
            painter.text(&title, left, px(7.0), px(27.0))?;
            let mut y = 27.0;
            if let Some(rating) = self.rating {
                let label = text("MMR".into(), 12.0, 600, MUTED);
                painter.text(&label, left, px(27.0), px(53.0))?;
                let x = left + painter.measure(&label)? + px(6.0);
                let value = text(rating.to_string(), 20.0, 700, TEXT);
                painter.text(&value, x, px(27.0), px(53.0))?;
                if let Some(change) = self.change() {
                    let x = x + painter.measure(&value)? + px(8.0);
                    painter.text(&signed(change), x, px(27.0), px(53.0))?;
                }
                y = 53.0;
            }
            let summary = text(self.summary(), 12.0, 400, TEXT);
            painter.text(&summary, left, px(y), px(y + 18.0))?;
            y += 18.0;
            if let Some(luck) = &self.luck {
                let name = text(luck.name().into(), 12.0, 700, luck_color(luck));
                painter.text(&name, left, px(y), px(y + 18.0))?;
                let x = left + painter.measure(&name)? + px(6.0);
                let detail = painter.fit(text(luck.detail(), 12.0, 400, MUTED), right - x)?;
                painter.text(&detail, x, px(y), px(y + 18.0))?;
                y += 18.0;
            }
            if rows.is_empty() {
                return Ok(());
            }
            y += 6.0;
            painter.fill(left, px(y), right, px(y) + px(1.0).max(1.0), BORDER)?;
            y += 5.0;
            for (place, hero, change) in rows {
                let (top, bottom) = (px(y), px(y + ROW));
                let middle = (top + bottom) / 2.0;
                let badge = [left, middle - px(9.0), left + px(20.0), middle + px(9.0)];
                // The top half counts as a win.
                let (fill, ink) = if is_top(*place, self.duos) {
                    (accent, [0.075, 0.082, 0.094, 1.0])
                } else {
                    (BORDER, TEXT)
                };
                painter.round(badge, px(4.0), fill)?;
                let number = text(place.to_string(), 12.0, 700, ink);
                painter.centered(&number, left + px(10.0), badge[1], badge[3])?;
                let mut end = right;
                if let Some(change) = change {
                    let change = signed(*change);
                    end -= painter.measure(&change)?;
                    painter.text(&change, end, top, bottom)?;
                    end -= px(8.0);
                }
                let x = left + px(28.0);
                let name = painter.fit(text(hero.clone(), 13.0, 400, TEXT), end - x)?;
                painter.text(&name, x, top, bottom)?;
                y += ROW;
            }
            Ok(())
        })?;
        Ok(bitmap)
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use crate::{canvas::Picture, opponents::tests::sample_cards};

    pub fn game(place: u8, change: Option<i32>) -> Game {
        Game {
            id: 1,
            ended: "2026-12-22 20:00:00".into(),
            hero: "HERO_A_SKIN_C".into(),
            place,
            turns: 12,
            tribes: Vec::new(),
            comp: None,
            rating: change.map(|_| 4500),
            rating_after: change.map(|change| 4500 + change),
            luck: Some(Luck {
                wins: -0.5,
                variance: 0.2,
            }),
            deity: None,
            totals: None,
            favorite: false,
            duos: false,
            partner: None,
        }
    }

    #[test]
    fn shows_only_between_games() {
        let (cards, mut settings) = (sample_cards(), Settings::default());
        let games = [game(1, Some(68)), game(6, Some(-40)), game(4, None)];
        let panel = |stage, screen, settings: &Settings, games: &[Game]| {
            Session::new(stage, screen, settings, &cards, games, false, None, 1.0)
        };
        let shown = panel(Stage::Idle, Some(true), &settings, &games).unwrap();
        assert_eq!((shown.rating, shown.change()), (Some(4568), Some(28)));
        assert_eq!(shown.summary(), "3 games  ·  3.7 average  ·  2 top 4");
        assert_eq!(shown.games[0].1, "Hero A");
        assert!(shown.draw(&Painter::new().unwrap()).unwrap().height > 150);
        assert!(panel(Stage::Idle, Some(false), &settings, &games).is_none());
        assert!(panel(Stage::Shop, Some(true), &settings, &games).is_none());
        // Without the game's screen log, only after a match.
        assert!(panel(Stage::Idle, None, &settings, &games).is_none());
        assert!(panel(Stage::GameOver, None, &settings, &games).is_some());
        assert!(panel(Stage::Idle, Some(true), &settings, &[]).is_none());

        // Duos is counted on its own, and only places 1 and 2 are a win.
        let mut both = games.clone();
        both[1].duos = true;
        both[2].duos = true;
        both[2].place = 2;
        let shown = Session::new(
            Stage::Idle,
            Some(true),
            &settings,
            &cards,
            &both,
            true,
            Some(428),
            1.0,
        )
        .unwrap();
        assert_eq!(shown.summary(), "2 games  ·  4.0 average  ·  1 top 2");
        assert_eq!((shown.rating, shown.change()), (Some(428), Some(-40)));
        settings.panels.session = false;
        assert!(panel(Stage::Idle, Some(true), &settings, &games).is_none());
    }

    /// Writes `target/preview/session.bmp`.
    #[test]
    #[ignore = "writes a picture for looking at"]
    fn session_preview() {
        let (painter, cards) = (Painter::new().unwrap(), sample_cards());
        let mut picture = Picture::new(820, 340);
        let many: Vec<Game> = (1..=8)
            .map(|place| game(place, Some(90 - i32::from(place) * 20)))
            .collect();
        let mut left = 12;
        for (games, rating) in [
            (&many[..], Some(4568)),
            (&many[..2], None),
            (&[], Some(4568)),
        ] {
            let settings = Settings::default();
            let bitmap = Session::new(
                Stage::Idle,
                Some(true),
                &settings,
                &cards,
                games,
                false,
                rating,
                1.0,
            )
            .unwrap()
            .draw(&painter)
            .unwrap();
            picture.add(&bitmap, left, 12);
            left += bitmap.width + 12;
        }
        picture.save("session");
    }
}
