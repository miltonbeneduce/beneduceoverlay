//! What is known about the other players: a small label beside each of them on the leaderboard, and
//! their last seen board while the mouse is on them.

use crate::{
    canvas::{Art, BACKGROUND, BORDER, Bitmap, Color, MUTED, Painter, TEXT, Text},
    odds::whole,
    pictures::{Key, RATIO},
};
use anyhow::Result;
use bo_core::{
    game::{MatchView, Opponent, SeenBoard, SeenMinion, Stage},
    layout::{LEADERBOARD_PITCH, LEADERBOARD_TILE, SEATS},
    settings::Settings,
};
use bo_data::{
    cards::{Cards, base_hero},
    ranks::Rank,
};
use std::{collections::BTreeMap, sync::Arc};

/// Width of the labels, in layout units.
pub const LABELS: f32 = 112.0;
const CARD: f32 = 104.0;
const GAP: f32 = 6.0;
const MARGIN: f32 = 12.0;
const HEADER: f32 = 50.0;
const STATS: f32 = 22.0;
const FOOTER: f32 = 26.0;

/// The minion type most of a board has, `Mixed` if there is none.
fn main_type(board: &SeenBoard, cards: &Cards) -> Option<&'static str> {
    let mut counts = BTreeMap::new();
    for minion in &board.minions {
        // Minions with every type say nothing about the plan.
        if let Some(card) = cards.normal(&minion.card)
            && !card.all_tribes
        {
            for &tribe in &card.tribes {
                *counts.entry(tribe).or_insert(0) += 1;
            }
        }
    }
    let most = counts.values().copied().max().unwrap_or(0);
    let mut leading = counts.iter().filter(|(_, count)| **count == most);
    match (leading.next(), leading.next()) {
        _ if board.minions.is_empty() => None,
        (Some((tribe, _)), None) if most >= 2 => Some(tribe.name()),
        _ => Some("Mixed"),
    }
}

/// Labels beside the leaderboard. Redrawing is skipped while this stays equal.
#[derive(Debug, Clone, PartialEq)]
pub struct Labels {
    /// Place, tavern tier and main type of each living opponent.
    rows: Vec<(u8, u8, Option<&'static str>)>,
    accent: [f32; 3],
    /// Pixels per unit of the leaderboard, which does not follow the user's scale.
    board: f32,
    scale: f32,
}

impl Labels {
    /// `None` means the panel should be hidden.
    pub fn new(
        view: &MatchView,
        stage: Stage,
        settings: &Settings,
        cards: &Cards,
        board: f32,
        scale: f32,
    ) -> Option<Self> {
        if !settings.panels.opponent_labels || !matches!(stage, Stage::Shop | Stage::Combat) {
            return None;
        }
        let rows: Vec<_> = view
            .opponents
            .iter()
            .filter(|opponent| opponent.health > 0 && (1..=SEATS).contains(&opponent.place))
            .filter_map(|opponent| {
                let seen = opponent.seen.as_ref();
                let main = seen.and_then(|board| main_type(board, cards));
                Some((opponent.place, opponent.tier?, main))
            })
            .collect();
        (!rows.is_empty()).then(|| Self {
            rows,
            accent: settings.accent_rgb(),
            board,
            scale,
        })
    }

    pub fn draw(&self, painter: &Painter) -> Result<Bitmap> {
        let px = |units: f32| units * self.scale;
        let [r, g, b] = self.accent;
        let height = self.board * LEADERBOARD_PITCH * f32::from(SEATS);
        let bitmap = Bitmap::new(px(LABELS).ceil() as i32, height.ceil() as i32)?;
        painter.paint(&bitmap, |painter| {
            for &(place, tier, main) in &self.rows {
                let tier = Text {
                    text: format!("★{tier}"),
                    size: px(13.0),
                    weight: 700,
                    color: [r, g, b, 1.0],
                };
                let main = Text {
                    text: main.unwrap_or_default().into(),
                    size: px(12.0),
                    weight: 600,
                    color: TEXT,
                };
                let (tier_width, main_width) = (painter.measure(&tier)?, painter.measure(&main)?);
                let gap = if main_width > 0.0 { px(5.0) } else { 0.0 };
                let right = bitmap.width as f32;
                let left = right - (px(16.0) + tier_width + gap + main_width);
                let tile = LEADERBOARD_PITCH * f32::from(place - 1) + LEADERBOARD_TILE / 2.0;
                let middle = tile * self.board;
                let (top, bottom) = (middle - px(12.0), middle + px(12.0));
                painter.round([left, top, right, bottom], px(6.0), BACKGROUND)?;
                painter.text(&tier, left + px(8.0), top, bottom)?;
                painter.text(&main, left + px(8.0) + tier_width + gap, top, bottom)?;
            }
            Ok(())
        })?;
        Ok(bitmap)
    }
}

/// The opponent under the mouse.
#[derive(Debug, Clone, PartialEq)]
pub struct Details {
    name: String,
    opponent: Opponent,
    main: Option<&'static str>,
    rank: Option<Rank>,
    turn: u32,
    /// Names, for as long as a picture is missing.
    names: Vec<String>,
    pictures: Vec<Option<Arc<Art>>>,
    accent: [f32; 3],
    scale: f32,
}

impl Details {
    #[allow(clippy::too_many_arguments)]
    /// `place` is where the mouse is on the leaderboard. `None` means the panel should be hidden.
    pub fn new(
        view: &MatchView,
        stage: Stage,
        settings: &Settings,
        cards: &Cards,
        place: Option<u8>,
        rank: impl FnOnce(u8) -> Option<Rank>,
        pictures: impl FnOnce(Vec<Key>) -> Vec<Option<Arc<Art>>>,
        scale: f32,
    ) -> Option<Self> {
        let opponent = place
            .filter(|_| settings.panels.opponents && matches!(stage, Stage::Shop | Stage::Combat))
            .and_then(|place| view.opponents.iter().find(|other| other.place == place));
        let Some(opponent) = opponent else {
            // Frees the pictures of the last one.
            pictures(Vec::new());
            return None;
        };
        let minions = opponent.seen.as_ref().map_or(&[][..], |seen| &seen.minions);
        // Only normal cards have a picture; golden ones are marked below it.
        let shown = |minion: &SeenMinion| match cards.normal(&minion.card) {
            Some(card) => (card.id.clone(), card.name.clone()),
            None => (minion.card.clone(), String::new()),
        };
        let (ids, names): (Vec<_>, Vec<_>) = minions.iter().map(shown).unzip();
        let width = (CARD * scale).round() as u32;
        let hero = cards.get(base_hero(&opponent.hero));
        Some(Self {
            name: hero.map_or_else(|| "Opponent".to_owned(), |hero| hero.name.clone()),
            main: opponent
                .seen
                .as_ref()
                .and_then(|board| main_type(board, cards)),
            rank: rank(opponent.seat),
            opponent: opponent.clone(),
            turn: view.turn,
            names,
            pictures: pictures(ids.into_iter().map(|id| (id, width)).collect()),
            accent: settings.accent_rgb(),
            scale,
        })
    }

    fn facts(&self) -> String {
        let mut facts = Vec::new();
        if self.opponent.health <= 0 {
            facts.push("Defeated".to_owned());
        }
        if let Some(tier) = self.opponent.tier {
            facts.push(format!("Tavern tier {tier}"));
        }
        facts.push(match self.opponent.triples {
            1 => "1 triple".to_owned(),
            triples => format!("{triples} triples"),
        });
        facts.extend(self.main.map(str::to_owned));
        if let Some((attack, health)) = self.opponent.seen.as_ref().and_then(|seen| seen.deity) {
            facts.push(format!("Deity {attack}/{health}"));
        }
        if let Some(Rank { rank, rating }) = self.rank {
            facts.push(format!("{rating} MMR, #{rank}"));
        }
        facts.join("  ·  ")
    }

    fn seen(&self) -> String {
        let Some(seen) = &self.opponent.seen else {
            return "You have not fought them yet".into();
        };
        let ago = match self.turn.saturating_sub(seen.round) {
            0 => "this turn".to_owned(),
            1 => "last turn".to_owned(),
            turns => format!("{turns} turns ago"),
        };
        if seen.minions.is_empty() {
            format!("Empty board on turn {}, {ago}", seen.round)
        } else {
            format!("Board on turn {}, {ago}", seen.round)
        }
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
        let name = text(self.name.clone(), 16.0, 700, TEXT);
        let facts = text(self.facts(), 12.0, 600, MUTED);
        let seen = text(self.seen(), 11.0, 400, MUTED);
        let count = self.names.len() as f32;
        let mut width = (CARD + GAP) * count - GAP;
        for line in [&name, &facts, &seen] {
            width = width.max(painter.measure(line)? / self.scale);
        }
        let board = if self.names.is_empty() {
            0.0
        } else {
            CARD * RATIO + STATS
        };
        let (width, height) = (width + 2.0 * MARGIN, HEADER + board + FOOTER);
        let bitmap = Bitmap::new(px(width).ceil() as i32, px(height).ceil() as i32)?;
        let minions = self.opponent.seen.as_ref().map(|seen| &seen.minions);
        painter.paint(&bitmap, |painter| {
            painter.panel(whole(&bitmap), px(8.0))?;
            painter.text(&name, px(MARGIN), px(6.0), px(28.0))?;
            painter.text(&facts, px(MARGIN), px(27.0), px(45.0))?;
            for (index, minion) in minions.into_iter().flatten().enumerate() {
                let x = px(MARGIN + index as f32 * (CARD + GAP)).round();
                let (y, right) = (px(HEADER).round(), x + px(CARD));
                let bottom = y + px(CARD * RATIO);
                if let Some(Some(art)) = self.pictures.get(index) {
                    painter.picture(art, x, y)?;
                } else {
                    painter.round([x, y, right, bottom], px(6.0), BORDER)?;
                    let inset = px(8.0);
                    let area = [x + inset, y + inset, right - inset, bottom - inset];
                    let name = self.names.get(index).cloned().unwrap_or_default();
                    painter.paragraph(&text(name, 12.0, 600, TEXT), area)?;
                }
                // The card shows its printed numbers; these are the ones it fought with.
                let color = if minion.golden { accent } else { TEXT };
                let stats = format!("{}/{}", minion.attack, minion.health);
                let stats = painter.fit(text(stats, 14.0, 700, color), px(CARD))?;
                painter.centered(&stats, (x + right) / 2.0, bottom, bottom + px(STATS))?;
            }
            let bottom = bitmap.height as f32;
            painter.text(&seen, px(MARGIN), bottom - px(FOOTER), bottom - px(4.0))
        })?;
        Ok(bitmap)
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use bo_data::cards;

    pub fn sample_cards() -> Cards {
        let file = r#"[{"id":"HERO_A","dbfId":1,"name":"Hero A","type":"HERO","battlegroundsHero":true},
            {"id":"DEMON","dbfId":2,"name":"Demon","type":"MINION","techLevel":2,"race":"DEMON"},
            {"id":"BEAST","dbfId":3,"name":"Beast","type":"MINION","techLevel":2,"race":"BEAST"},
            {"id":"ALL","dbfId":4,"name":"All","type":"MINION","techLevel":2,"race":"ALL"}]"#;
        Cards::split(cards::parse(file.as_bytes()).unwrap()).0
    }

    pub fn board(cards: &[&str]) -> Arc<SeenBoard> {
        let minion = |&card: &&str| SeenMinion {
            card: card.to_owned(),
            attack: 12,
            health: 34,
            golden: card == "BEAST",
        };
        Arc::new(SeenBoard {
            round: 5,
            minions: cards.iter().map(minion).collect(),
            deity: Some((466, 397)),
        })
    }

    pub fn opponent(place: u8, health: i32, seen: Option<Arc<SeenBoard>>) -> Opponent {
        Opponent {
            seat: place,
            hero: "HERO_A_SKIN_B".into(),
            place,
            tier: Some(4),
            triples: 1,
            health,
            next: false,
            seen,
        }
    }

    pub fn shop(opponents: Vec<Opponent>) -> MatchView {
        MatchView {
            stage: Stage::Shop,
            turn: 8,
            opponents: Arc::new(opponents),
            ..Default::default()
        }
    }

    #[test]
    fn main_type_needs_a_clear_majority() {
        let cards = sample_cards();
        let main = |list: &[&str]| main_type(&board(list), &cards);
        assert_eq!(main(&[]), None);
        assert_eq!(main(&["DEMON", "BEAST", "DEMON"]), Some("Demon"));
        assert_eq!(main(&["DEMON", "BEAST"]), Some("Mixed"));
        assert_eq!(main(&["DEMON"]), Some("Mixed"));
        assert_eq!(main(&["ALL", "ALL", "UNKNOWN"]), Some("Mixed"));
    }

    #[test]
    fn labels_skip_the_defeated() {
        let (cards, mut settings) = (sample_cards(), Settings::default());
        let view = shop(vec![
            opponent(1, 30, Some(board(&["DEMON", "DEMON"]))),
            opponent(3, 12, None),
            opponent(8, 0, None),
        ]);
        let labels =
            |stage, settings: &Settings| Labels::new(&view, stage, settings, &cards, 1.0, 1.0);
        let shown = labels(Stage::Shop, &settings).unwrap();
        assert_eq!(shown.rows, [(1, 4, Some("Demon")), (3, 4, None)]);
        let bitmap = shown.draw(&Painter::new().unwrap()).unwrap();
        let alpha =
            |x: i32, y: f32| bitmap.pixels()[((y as i32 * bitmap.width + x) * 4 + 3) as usize];
        let tile = |place: f32| LEADERBOARD_PITCH * (place - 1.0) + LEADERBOARD_TILE / 2.0;
        assert!(alpha(100, tile(1.0)) > 200 && alpha(100, tile(3.0)) > 200);
        assert_eq!(alpha(100, tile(2.0)), 0);
        assert!(labels(Stage::HeroPick, &settings).is_none());
        settings.panels.opponent_labels = false;
        assert!(labels(Stage::Shop, &settings).is_none());
    }

    #[test]
    fn details_follow_the_mouse() {
        let (cards, painter) = (sample_cards(), Painter::new().unwrap());
        let settings = Settings::default();
        let view = shop(vec![
            opponent(1, 30, Some(board(&["DEMON", "BEAST", "DEMON"]))),
            opponent(2, -3, None),
        ]);
        let mut asked = Vec::new();
        let mut details = |place| {
            let pictures = |wanted: Vec<Key>| {
                asked = wanted;
                vec![None; asked.len()]
            };
            let rank = |seat| {
                let rating = 9_886;
                (seat == 2).then_some(Rank { rank: 976, rating })
            };
            Details::new(
                &view,
                Stage::Shop,
                &settings,
                &cards,
                place,
                rank,
                pictures,
                1.0,
            )
        };
        let first = details(Some(1)).unwrap();
        assert_eq!(first.name, "Hero A");
        assert_eq!(
            first.facts(),
            "Tavern tier 4  ·  1 triple  ·  Demon  ·  Deity 466/397"
        );
        assert_eq!(first.seen(), "Board on turn 5, 3 turns ago");
        assert_eq!(first.draw(&painter).unwrap().width, 348);
        let second = details(Some(2)).unwrap();
        assert!(second.facts().starts_with("Defeated"));
        assert!(second.facts().ends_with("9886 MMR, #976"));
        assert_eq!(second.seen(), "You have not fought them yet");
        second.draw(&painter).unwrap();
        assert!(details(Some(1)).is_some() && details(Some(5)).is_none());
        assert_eq!(asked, [], "pictures are freed");
    }
}
