//! How strong the lobby is, at the start of a match.

use crate::{
    canvas::{BORDER, Bitmap, Color, MUTED, Painter, TEXT, Text},
    odds::whole,
};
use anyhow::Result;
use bo_core::{
    game::{MatchView, Stage},
    settings::Settings,
};
use bo_data::ranks::Rank;

const WIDTH: f32 = 250.0;
const MARGIN: f32 = 12.0;
const ROW: f32 = 20.0;
/// The panel makes room for others after these turns.
const TURNS: u32 = 2;

/// The players of a lobby and what the public leaderboard says about them.
#[derive(Debug, Clone, PartialEq)]
pub struct Lobby {
    /// Seat, name and rank. Only strong players have one.
    pub players: Vec<(u8, String, Option<Rank>)>,
    /// The lowest rating on the leaderboard.
    pub lowest: i32,
}

/// What the panel shows. Redrawing is skipped while this stays equal.
#[derive(Debug, Clone, PartialEq)]
pub struct Ratings {
    /// Name, rank and rating, best first. The player has no rank here.
    rows: Vec<(String, Option<u32>, i32)>,
    note: String,
    accent: [f32; 3],
    scale: f32,
}

impl Ratings {
    /// `None` means the panel should be hidden.
    pub fn new(
        view: &MatchView,
        stage: Stage,
        settings: &Settings,
        lobby: Option<Lobby>,
        own: Option<i32>,
        scale: f32,
    ) -> Option<Self> {
        let early = stage == Stage::HeroPick || (stage == Stage::Shop && view.turn <= TURNS);
        if !early || !settings.panels.ratings {
            return None;
        }
        let (lobby, own) = (lobby?, own?);
        let others = lobby
            .players
            .iter()
            .filter(|(seat, ..)| Some(*seat) != view.seat);
        let mut rows = Vec::new();
        let (mut opponents, mut unknown) = (Vec::new(), 0);
        for (seat, name, rank) in others {
            let partner = Some(*seat) == view.partner;
            if let Some(Rank { rank, rating }) = rank {
                // The number behind the name says nothing.
                let name = name.split('#').next().unwrap_or(name);
                let name = if partner {
                    format!("{name} (partner)")
                } else {
                    opponents.push(*rating);
                    name.to_owned()
                };
                rows.push((name, Some(*rank), *rating));
            } else if !partner {
                unknown += 1;
            }
        }
        let count = opponents.len();
        let note = if count == 0 && !rows.is_empty() {
            "No opponent has a public rating.".to_owned()
        } else if count == 0 {
            format!("No public ratings here. They start at {}.", lobby.lowest)
        } else {
            let average = opponents.iter().sum::<i32>() / count as i32;
            let compared = match own - average {
                0 => "as much as you".to_owned(),
                more if more > 0 => format!("{more} less than you"),
                less => format!("{} more than you", -less),
            };
            let of = match (count, unknown) {
                (_, 0) => "Average".to_owned(),
                (1, _) => "Only known rating".to_owned(),
                _ => format!("Average of the {count} known"),
            };
            format!("{of}: {average}, {compared}")
        };
        if !rows.is_empty() {
            rows.push(("You".to_owned(), None, own));
            rows.sort_by_key(|row| std::cmp::Reverse(row.2));
        }
        Some(Self {
            rows,
            note,
            accent: settings.accent_rgb(),
            scale,
        })
    }

    pub fn draw(&self, painter: &Painter) -> Result<Bitmap> {
        let px = |units: f32| units * self.scale;
        let [r, g, b] = self.accent;
        let accent = [r, g, b, 1.0];
        let text = |text: &str, size: f32, weight: i32, color: Color| Text {
            text: text.into(),
            size: px(size),
            weight,
            color,
        };
        let note = text(&self.note, 12.0, 400, MUTED);
        let (left, right) = (px(MARGIN), px(WIDTH - MARGIN));
        let list = ROW * self.rows.len() as f32 + if self.rows.is_empty() { 0.0 } else { 9.0 };
        let height = px(29.0 + list) + painter.height(&note, right - left)? + px(9.0);
        let bitmap = Bitmap::new(px(WIDTH).ceil() as i32, height.ceil() as i32)?;
        painter.paint(&bitmap, |painter| {
            painter.panel(whole(&bitmap), px(8.0))?;
            let title = text("Lobby ratings", 13.0, 700, accent);
            painter.text(&title, left, px(7.0), px(27.0))?;
            let mut y = 29.0;
            for (name, rank, rating) in &self.rows {
                let (top, bottom) = (px(y), px(y + ROW));
                let color = if rank.is_none() { accent } else { TEXT };
                let rating = text(&rating.to_string(), 13.0, 700, color);
                let mut end = right - painter.measure(&rating)?;
                painter.text(&rating, end, top, bottom)?;
                if let Some(rank) = rank {
                    let rank = text(&format!("#{rank}"), 11.0, 400, MUTED);
                    end -= painter.measure(&rank)? + px(8.0);
                    painter.text(&rank, end, top, bottom)?;
                }
                let name = text(name, 13.0, 400, color);
                let name = painter.fit(name, end - left - px(8.0))?;
                painter.text(&name, left, top, bottom)?;
                y += ROW;
            }
            if !self.rows.is_empty() {
                painter.fill(
                    left,
                    px(y + 4.0),
                    right,
                    px(y + 4.0) + px(1.0).max(1.0),
                    BORDER,
                )?;
                y += 9.0;
            }
            painter.paragraph(&note, [left, px(y), right, bitmap.height as f32])
        })?;
        Ok(bitmap)
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use crate::canvas::Picture;

    /// Eight players, of whom these have a rating. The player sits at seat 3.
    pub fn lobby(ratings: &[(u8, i32)]) -> Lobby {
        let rank = |seat| {
            let (_, rating) = *ratings.iter().find(|(other, _)| *other == seat)?;
            let rank = (20_000 - rating) as u32 / 10;
            Some(Rank { rank, rating })
        };
        Lobby {
            players: (1..=8)
                .map(|seat| (seat, format!("Player {seat}#1234"), rank(seat)))
                .collect(),
            lowest: 8000,
        }
    }

    fn panel(view: &MatchView, lobby: Option<Lobby>, own: Option<i32>) -> Option<Ratings> {
        Ratings::new(view, view.stage, &Settings::default(), lobby, own, 1.0)
    }

    fn start(stage: Stage, turn: u32) -> MatchView {
        MatchView {
            stage,
            turn,
            seat: Some(3),
            ..Default::default()
        }
    }

    #[test]
    fn compares_the_lobby_with_the_player() {
        let view = start(Stage::HeroPick, 0);
        let known = lobby(&[(1, 9000), (3, 9999), (5, 8200)]);
        let shown = panel(&view, Some(known), Some(8500)).unwrap();
        let rows: Vec<_> = shown
            .rows
            .iter()
            .map(|row| (row.0.as_str(), row.2))
            .collect();
        let expected = [("Player 1", 9000), ("You", 8500), ("Player 5", 8200)];
        assert_eq!(rows, expected);
        assert_eq!(
            shown.note,
            "Average of the 2 known: 8600, 100 more than you"
        );

        let all: Vec<_> = (1..=8).map(|seat| (seat, 9000)).collect();
        let shown = panel(&view, Some(lobby(&all)), Some(9250)).unwrap();
        assert_eq!(shown.note, "Average: 9000, 250 less than you");

        // The partner is not an opponent.
        let mut duos = view.clone();
        (duos.duos, duos.partner) = (true, Some(5));
        let known = lobby(&[(1, 9000), (5, 8200)]);
        let shown = panel(&duos, Some(known), Some(8500)).unwrap();
        assert_eq!(shown.rows[2].0, "Player 5 (partner)");
        assert_eq!(shown.note, "Only known rating: 9000, 500 more than you");
        let shown = panel(&duos, Some(lobby(&[(5, 8200)])), Some(8500)).unwrap();
        assert_eq!(shown.note, "No opponent has a public rating.");

        let nobody = panel(&view, Some(lobby(&[])), Some(4568)).unwrap();
        assert!(nobody.rows.is_empty() && nobody.note.ends_with("start at 8000."));
    }

    #[test]
    fn shows_only_at_the_start_and_when_something_is_known() {
        let known = || Some(lobby(&[(1, 9000)]));
        let shown = |stage, turn| panel(&start(stage, turn), known(), Some(8500)).is_some();
        assert!(shown(Stage::HeroPick, 0) && shown(Stage::Shop, 2));
        assert!(!shown(Stage::Shop, 3) && !shown(Stage::Combat, 1) && !shown(Stage::Idle, 0));
        let view = start(Stage::HeroPick, 0);
        assert!(panel(&view, None, Some(8500)).is_none());
        assert!(panel(&view, known(), None).is_none());
    }

    /// Writes `target/preview/ratings.bmp`.
    #[test]
    #[ignore = "writes a picture for looking at"]
    fn ratings_preview() {
        let painter = Painter::new().unwrap();
        let mut picture = Picture::new(800, 250);
        let view = start(Stage::HeroPick, 0);
        let all = [
            (1, 9120),
            (2, 8790),
            (4, 10_433),
            (5, 8011),
            (6, 8320),
            (7, 9001),
            (8, 8555),
        ];
        for (index, known) in [&all[..], &all[..3], &[]].into_iter().enumerate() {
            let shown = panel(&view, Some(lobby(known)), Some(8630)).unwrap();
            picture.add(&shown.draw(&painter).unwrap(), 12 + index as i32 * 262, 12);
        }
        picture.save("ratings");
    }
}
