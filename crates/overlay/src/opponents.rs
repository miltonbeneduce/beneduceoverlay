//! What is known about the other players: a small label beside each of them on the leaderboard, and
//! their last seen board while the mouse is on them.

use crate::{
    canvas::{Art, BACKGROUND, BORDER, Bitmap, Color, MUTED, Painter, TEXT, Text},
    odds::whole,
    pictures::{Key, RATIO},
};
use anyhow::Result;
use bo_core::{
    game::{MatchView, Opponent, SeenBoard, Stage, places},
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

fn name(opponent: &Opponent, cards: &Cards) -> String {
    let hero = cards.get(base_hero(&opponent.hero));
    hero.map_or_else(|| "Opponent".to_owned(), |hero| hero.name.clone())
}

/// The place that belongs to a portrait on the leaderboard. In Duos partners share a place and
/// stand below each other.
pub fn place_of(portrait: u8, duos: bool) -> u8 {
    portrait.div_ceil(SEATS / places(duos))
}

#[derive(Debug, Clone, PartialEq)]
struct Row {
    place: u8,
    tier: u8,
    main: Option<&'static str>,
    /// Only in Duos, where it is not known which of two partners stands on top.
    name: Option<String>,
}

/// Labels beside the leaderboard. Redrawing is skipped while this stays equal.
#[derive(Debug, Clone, PartialEq)]
pub struct Labels {
    /// One for each living opponent.
    rows: Vec<Row>,
    duos: bool,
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
            .filter(|opponent| opponent.health > 0 && (1..=view.places()).contains(&opponent.place))
            .filter_map(|opponent| {
                let seen = opponent.seen.as_ref();
                let main = seen.and_then(|board| main_type(board, cards));
                Some(Row {
                    place: opponent.place,
                    tier: opponent.tier?,
                    main,
                    name: view.duos.then(|| name(opponent, cards)),
                })
            })
            .collect();
        (!rows.is_empty()).then(|| Self {
            rows,
            duos: view.duos,
            accent: settings.accent_rgb(),
            board,
            scale,
        })
    }

    /// Middle of everything at this place, in pixels.
    fn middle(&self, place: u8) -> f32 {
        let portraits = f32::from(SEATS / places(self.duos));
        let first = LEADERBOARD_PITCH * portraits * f32::from(place - 1);
        let last = first + LEADERBOARD_PITCH * (portraits - 1.0) + LEADERBOARD_TILE;
        (first + last) / 2.0 * self.board
    }

    /// Both partners in one box between their portraits, each with a name above the facts.
    fn draw_teams(&self, painter: &Painter, width: f32) -> Result<()> {
        const LINE: f32 = 17.0;
        let px = |units: f32| units * self.scale;
        let [r, g, b] = self.accent;
        for place in 1..=places(self.duos) {
            let team: Vec<_> = self.rows.iter().filter(|row| row.place == place).collect();
            if team.is_empty() {
                continue;
            }
            let lines = team.len() as f32 * (2.0 * LINE + 6.0) + 6.0;
            let top = self.middle(place) - px(lines / 2.0);
            let area = [0.0, top, width, top + px(lines)];
            painter.round(area, px(6.0), BACKGROUND)?;
            let (left, right) = (px(8.0), width - px(6.0));
            for (index, row) in team.into_iter().enumerate() {
                let y = top + px(6.0 + index as f32 * (2.0 * LINE + 6.0));
                let text = |text: String, size: f32, weight: i32, color: Color| Text {
                    text,
                    size: px(size),
                    weight,
                    color,
                };
                let name = text(row.name.clone().unwrap_or_default(), 11.0, 400, MUTED);
                let name = painter.fit(name, right - left)?;
                painter.text(&name, left, y, y + px(LINE))?;
                let (y, bottom) = (y + px(LINE - 2.0), y + px(2.0 * LINE));
                let tier = text(format!("★{}", row.tier), 13.0, 700, [r, g, b, 1.0]);
                painter.text(&tier, left, y, bottom)?;
                let x = left + painter.measure(&tier)? + px(5.0);
                let main = text(row.main.unwrap_or_default().into(), 12.0, 600, TEXT);
                painter.text(&main, x, y, bottom)?;
            }
        }
        Ok(())
    }

    pub fn draw(&self, painter: &Painter) -> Result<Bitmap> {
        let px = |units: f32| units * self.scale;
        let [r, g, b] = self.accent;
        let height = self.board * LEADERBOARD_PITCH * f32::from(SEATS);
        let bitmap = Bitmap::new(px(LABELS).ceil() as i32, height.ceil() as i32)?;
        painter.paint(&bitmap, |painter| {
            if self.duos {
                return self.draw_teams(painter, bitmap.width as f32);
            }
            for row in &self.rows {
                let tier = Text {
                    text: format!("★{}", row.tier),
                    size: px(13.0),
                    weight: 700,
                    color: [r, g, b, 1.0],
                };
                let main = Text {
                    text: row.main.unwrap_or_default().into(),
                    size: px(12.0),
                    weight: 600,
                    color: TEXT,
                };
                let (tier_width, main_width) = (painter.measure(&tier)?, painter.measure(&main)?);
                let gap = if main_width > 0.0 { px(5.0) } else { 0.0 };
                let right = bitmap.width as f32;
                let left = right - (px(16.0) + tier_width + gap + main_width);
                let middle = self.middle(row.place);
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

/// What is known about one opponent.
#[derive(Debug, Clone, PartialEq)]
struct Section {
    name: String,
    opponent: Opponent,
    main: Option<&'static str>,
    rank: Option<Rank>,
    /// Names, for as long as a picture is missing.
    names: Vec<String>,
    pictures: Vec<Option<Arc<Art>>>,
}

/// The opponent under the mouse, in Duos together with their partner.
#[derive(Debug, Clone, PartialEq)]
pub struct Details {
    sections: Vec<Section>,
    turn: u32,
    accent: [f32; 3],
    scale: f32,
}

impl Section {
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

    fn seen(&self, turn: u32) -> String {
        let Some(seen) = &self.opponent.seen else {
            return "You have not fought them yet".into();
        };
        let ago = match turn.saturating_sub(seen.round) {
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

    /// In layout units.
    fn height(&self) -> f32 {
        let board = if self.names.is_empty() {
            0.0
        } else {
            CARD * RATIO + STATS
        };
        HEADER + board + FOOTER
    }
}

impl Details {
    #[allow(clippy::too_many_arguments)]
    /// `portrait` is where the mouse is on the leaderboard. `None` means the panel should be hidden.
    pub fn new(
        view: &MatchView,
        stage: Stage,
        settings: &Settings,
        cards: &Cards,
        portrait: Option<u8>,
        rank: impl Fn(u8) -> Option<Rank>,
        pictures: impl FnOnce(Vec<Key>) -> Vec<Option<Arc<Art>>>,
        scale: f32,
    ) -> Option<Self> {
        let place = portrait
            .filter(|_| settings.panels.opponents && matches!(stage, Stage::Shop | Stage::Combat))
            .map(|portrait| place_of(portrait, view.duos));
        let opponents = view.opponents.iter();
        let opponents = opponents.filter(|other| Some(other.place) == place);
        let width = (CARD * scale).round() as u32;
        let mut wanted = Vec::new();
        let mut sections: Vec<Section> = opponents
            .map(|opponent| {
                let minions = opponent.seen.as_ref().map_or(&[][..], |seen| &seen.minions);
                // Only normal cards have a picture; golden ones are marked below it.
                let names = minions.iter().map(|minion| {
                    let card = cards.normal(&minion.card);
                    let id = card.map_or(&minion.card, |card| &card.id);
                    wanted.push((id.clone(), width));
                    card.map_or_else(String::new, |card| card.name.clone())
                });
                Section {
                    names: names.collect(),
                    name: name(opponent, cards),
                    main: opponent
                        .seen
                        .as_ref()
                        .and_then(|board| main_type(board, cards)),
                    rank: rank(opponent.seat),
                    opponent: opponent.clone(),
                    pictures: Vec::new(),
                }
            })
            .collect();
        // Without anyone under the mouse this frees the pictures of the last one.
        let mut pictures = pictures(wanted).into_iter();
        for section in &mut sections {
            section.pictures = pictures.by_ref().take(section.names.len()).collect();
        }
        (!sections.is_empty()).then(|| Self {
            sections,
            turn: view.turn,
            accent: settings.accent_rgb(),
            scale,
        })
    }

    pub fn draw(&self, painter: &Painter) -> Result<Bitmap> {
        let px = |units: f32| units * self.scale;
        let mut width = 0.0f32;
        for section in &self.sections {
            width = width.max((CARD + GAP) * section.names.len() as f32 - GAP);
            for line in self.lines(section) {
                width = width.max(painter.measure(&line)? / self.scale);
            }
        }
        let width = width + 2.0 * MARGIN;
        let height: f32 = self.sections.iter().map(Section::height).sum();
        let bitmap = Bitmap::new(px(width).ceil() as i32, px(height).ceil() as i32)?;
        painter.paint(&bitmap, |painter| {
            painter.panel(whole(&bitmap), px(8.0))?;
            let mut top = 0.0;
            for section in &self.sections {
                if top > 0.0 {
                    let (y, right) = (px(top).round(), bitmap.width as f32 - px(MARGIN));
                    painter.fill(px(MARGIN), y, right, y + px(1.0).max(1.0), BORDER)?;
                }
                self.draw_section(painter, section, top)?;
                top += section.height();
            }
            Ok(())
        })?;
        Ok(bitmap)
    }

    fn text(&self, text: String, size: f32, weight: i32, color: Color) -> Text {
        Text {
            text,
            size: size * self.scale,
            weight,
            color,
        }
    }

    /// Name, facts, and when the board was seen.
    fn lines(&self, section: &Section) -> [Text; 3] {
        [
            self.text(section.name.clone(), 16.0, 700, TEXT),
            self.text(section.facts(), 12.0, 600, MUTED),
            self.text(section.seen(self.turn), 11.0, 400, MUTED),
        ]
    }

    /// `top` is in layout units.
    fn draw_section(&self, painter: &Painter, section: &Section, top: f32) -> Result<()> {
        let px = |units: f32| units * self.scale;
        let [r, g, b] = self.accent;
        let [name, facts, seen] = self.lines(section);
        painter.text(&name, px(MARGIN), px(top + 6.0), px(top + 28.0))?;
        painter.text(&facts, px(MARGIN), px(top + 27.0), px(top + 45.0))?;
        let minions = section.opponent.seen.as_ref().map(|seen| &seen.minions);
        for (index, minion) in minions.into_iter().flatten().enumerate() {
            let x = px(MARGIN + index as f32 * (CARD + GAP)).round();
            let (y, right) = (px(top + HEADER).round(), x + px(CARD));
            let bottom = y + px(CARD * RATIO);
            if let Some(Some(art)) = section.pictures.get(index) {
                painter.picture(art, x, y)?;
            } else {
                painter.round([x, y, right, bottom], px(6.0), BORDER)?;
                let inset = px(8.0);
                let area = [x + inset, y + inset, right - inset, bottom - inset];
                let name = section.names.get(index).cloned().unwrap_or_default();
                painter.paragraph(&self.text(name, 12.0, 600, TEXT), area)?;
            }
            // The card shows its printed numbers; these are the ones it fought with.
            let color = if minion.golden { [r, g, b, 1.0] } else { TEXT };
            let stats = format!("{}/{}", minion.attack, minion.health);
            let stats = painter.fit(self.text(stats, 14.0, 700, color), px(CARD))?;
            painter.centered(&stats, (x + right) / 2.0, bottom, bottom + px(STATS))?;
        }
        let bottom = top + section.height();
        painter.text(&seen, px(MARGIN), px(bottom - FOOTER), px(bottom - 4.0))
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use bo_core::game::SeenMinion;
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
        let rows: Vec<_> = shown.rows.iter().map(|row| (row.place, row.main)).collect();
        assert_eq!(rows, [(1, Some("Demon")), (3, None)]);
        assert!(shown.rows.iter().all(|row| row.name.is_none()));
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
        let seen = |shown: &Details| shown.sections[0].seen(shown.turn);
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
        assert_eq!(first.sections[0].name, "Hero A");
        assert_eq!(
            first.sections[0].facts(),
            "Tavern tier 4  ·  1 triple  ·  Demon  ·  Deity 466/397"
        );
        assert_eq!(seen(&first), "Board on turn 5, 3 turns ago");
        assert_eq!(first.draw(&painter).unwrap().width, 348);
        let second = details(Some(2)).unwrap();
        assert!(second.sections[0].facts().starts_with("Defeated"));
        assert!(second.sections[0].facts().ends_with("9886 MMR, #976"));
        assert_eq!(seen(&second), "You have not fought them yet");
        second.draw(&painter).unwrap();
        assert!(details(Some(1)).is_some() && details(Some(5)).is_none());
        assert_eq!(asked, [], "pictures are freed");
    }

    #[test]
    fn partners_of_duos_are_shown_together() {
        assert_eq!(
            [1, 2, 7, 8].map(|portrait| place_of(portrait, true)),
            [1, 1, 4, 4]
        );
        assert_eq!(
            [1, 2, 7, 8].map(|portrait| place_of(portrait, false)),
            [1, 2, 7, 8]
        );
        let (cards, painter) = (sample_cards(), Painter::new().unwrap());
        let settings = Settings::default();
        let mut view = shop(vec![
            opponent(1, 30, Some(board(&["DEMON", "DEMON"]))),
            opponent(1, 30, Some(board(&["BEAST", "BEAST", "BEAST"]))),
            opponent(3, 0, None),
            opponent(3, 0, None),
        ]);
        view.duos = true;
        let labels = Labels::new(&view, Stage::Shop, &settings, &cards, 1.0, 1.0).unwrap();
        assert_eq!(labels.rows.len(), 2);
        assert_eq!(labels.rows[0].name.as_deref(), Some("Hero A"));
        let bitmap = labels.draw(&painter).unwrap();
        let alpha = |y: f32| bitmap.pixels()[((y as i32 * bitmap.width + 60) * 4 + 3) as usize];
        // The box is centred between both portraits.
        let between = (LEADERBOARD_PITCH + LEADERBOARD_TILE) / 2.0;
        assert!(alpha(between - 35.0) > 200 && alpha(between + 35.0) > 200);
        assert_eq!(alpha(between + LEADERBOARD_PITCH * 2.0), 0);

        let details = |portrait, pictures: &mut Vec<Key>| {
            let load = |keys: Vec<Key>| {
                *pictures = keys;
                Vec::new()
            };
            let stage = Stage::Combat;
            let portrait = Some(portrait);
            Details::new(
                &view,
                stage,
                &settings,
                &cards,
                portrait,
                |_| None,
                load,
                1.0,
            )
        };
        let mut pictures = Vec::new();
        let shown = details(2, &mut pictures).unwrap();
        assert_eq!((shown.sections.len(), pictures.len()), (2, 5));
        assert_eq!(Some(&shown), details(1, &mut pictures).as_ref());
        assert!(shown.draw(&painter).unwrap().height > 400);
        assert!(details(3, &mut pictures).is_none() && pictures.is_empty());
    }
}
