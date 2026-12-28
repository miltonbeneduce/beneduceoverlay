//! Numbers about the match that just ended: a panel between games, and a picture of the last board.

use crate::{
    canvas::{Art, BACKGROUND, BORDER, Bitmap, Color, MUTED, Painter, TEXT, Text},
    odds::whole,
    pictures::{self, RATIO},
};
use anyhow::{Context, Result};
use bo_core::{
    game::{Fight, FightId, Finished, SeenMinion, Stage, is_top},
    logo,
    settings::Settings,
};
use bo_data::{
    cards::Cards,
    comps::{classify, display_name},
    feedback::{Finding, Fought, review},
    odds::Odds,
    store::{Data, Store},
};
use std::{
    fs,
    path::{Path, PathBuf},
    sync::{Arc, Mutex, PoisonError},
    thread,
};
use windows::Win32::{
    System::Com::CoTaskMemFree,
    UI::Shell::{FOLDERID_Pictures, KF_FLAG_DEFAULT, SHGetKnownFolderPath},
};

const WIDTH: f32 = 250.0;
const MARGIN: f32 = 12.0;
const ROW: f32 = 19.0;
const HEAD: f32 = 56.0;
/// Text on the accent colour.
const INK: Color = [0.075, 0.082, 0.094, 1.0];

fn hero(game: &Finished, cards: &Cards) -> String {
    cards.hero_name(&game.hero)
}

fn size(minion: &SeenMinion) -> String {
    format!("{}/{}", minion.attack, minion.health)
}

/// Name and value of every number, in the order they are shown.
fn lines(game: &Finished, cards: &Cards) -> Vec<(&'static str, String)> {
    let name = |card: &str| cards.normal(card).map(|card| card.name.clone());
    let mut lines = game.totals.lines(name);
    if let Some(deity) = &game.deity {
        let end = lines.len() - usize::from(game.totals.biggest.is_some());
        lines.insert(end, ("Deity", format!("{}/{}", deity.attack, deity.health)));
    }
    lines
}

/// What the panel shows. Redrawing is skipped while this stays equal.
#[derive(Debug, Clone, PartialEq)]
pub struct Recap {
    place: u8,
    duos: bool,
    hero: String,
    lines: Vec<(&'static str, String)>,
    /// Title and text of what stood out.
    findings: Vec<(String, String)>,
    accent: [f32; 3],
    scale: f32,
}

impl Recap {
    /// `on_screen` says whether the Battlegrounds screen is open, `None` if that is unknown.
    pub fn new(
        game: Option<&Arc<Finished>>,
        stage: Stage,
        on_screen: Option<bool>,
        settings: &Settings,
        cards: &Cards,
        findings: &[Finding],
        scale: f32,
    ) -> Option<Self> {
        let shown = settings.panels.recap && stage == Stage::GameOver && on_screen != Some(false);
        let game = game.filter(|_| shown)?;
        Some(Self {
            place: game.place,
            duos: game.duos,
            hero: hero(game, cards),
            lines: lines(game, cards),
            findings: findings
                .iter()
                .filter(|_| settings.panels.feedback)
                .map(|finding| (finding.title.clone(), finding.text.clone()))
                .collect(),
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
        let numbers = HEAD + ROW * self.lines.len() as f32 + 8.0;
        let mut height = px(numbers);
        let mut findings = Vec::new();
        for (title, detail) in &self.findings {
            let detail = text(detail, 12.0, 400, TEXT);
            let needed = painter.height(&detail, px(WIDTH - 2.0 * MARGIN))?.ceil();
            findings.push((text(title, 12.0, 700, accent), detail, needed));
            height += px(ROW) + needed + px(6.0);
        }
        if !findings.is_empty() {
            height += px(8.0);
        }
        let bitmap = Bitmap::new(px(WIDTH).ceil() as i32, height.ceil() as i32)?;
        painter.paint(&bitmap, |painter| {
            painter.panel(whole(&bitmap), px(8.0))?;
            let (left, right) = (px(MARGIN), px(WIDTH - MARGIN));
            let title = text("Last match", 13.0, 700, accent);
            painter.text(&title, left, px(7.0), px(27.0))?;
            let badge = [left, px(30.0), left + px(20.0), px(48.0)];
            place(painter, (self.place, self.duos), badge, accent, px(12.0))?;
            let x = left + px(28.0);
            let hero = painter.fit(text(&self.hero, 13.0, 600, TEXT), right - x)?;
            painter.text(&hero, x, px(29.0), px(49.0))?;
            let mut y = HEAD;
            for (name, value) in &self.lines {
                let (top, bottom) = (px(y), px(y + ROW));
                let name = text(name, 12.0, 400, MUTED);
                painter.text(&name, left, top, bottom)?;
                let room = right - left - painter.measure(&name)? - px(10.0);
                let value = painter.fit(text(value, 12.0, 600, TEXT), room)?;
                painter.text(&value, right - painter.measure(&value)?, top, bottom)?;
                y += ROW;
            }
            let mut y = px(numbers);
            if !findings.is_empty() {
                painter.fill(left, y, right, y + 1.0, BORDER)?;
                y += px(6.0);
            }
            for (title, detail, needed) in &findings {
                painter.text(title, left, y, y + px(ROW))?;
                y += px(ROW);
                painter.paragraph(detail, [left, y, right, y + needed])?;
                y += needed + px(6.0);
            }
            Ok(())
        })?;
        Ok(bitmap)
    }
}

/// A match and what stood out in it. `None` before the first one.
type Found = Option<(u64, Vec<Finding>)>;

/// Works out what stood out in the match that just ended, once, on a thread of its own.
pub struct Coach {
    /// The match that was looked at last.
    asked: Option<u64>,
    found: Arc<Mutex<Found>>,
}

impl Coach {
    pub fn new() -> Self {
        Self {
            asked: None,
            found: Arc::default(),
        }
    }

    /// Call it when the player has seen the end of the match.
    pub fn follow(
        &mut self,
        id: u64,
        game: &Arc<Finished>,
        odds: impl Fn(FightId) -> Option<Odds>,
        data: &Arc<Data>,
        wake: impl FnOnce() + Send + 'static,
    ) {
        if self.asked == Some(id) || data.sim_cards.is_empty() {
            return;
        }
        self.asked = Some(id);
        let fights = game.rounds.iter().map(|round| {
            let id = (round.round, round.part);
            Fought {
                id,
                partner: round.partner,
                result: round.result,
                odds: odds(id),
            }
        });
        let fights: Vec<_> = fights.collect();
        let (game, data, found) = (game.clone(), data.clone(), self.found.clone());
        thread::spawn(move || {
            let load = |id| {
                let mut rounds = game.rounds.iter();
                let round = rounds.find(|round| (round.round, round.part) == id)?;
                Fight::unpack(&round.fight).ok()
            };
            let findings = review(&fights, load, &data).unwrap_or_default();
            *found.lock().unwrap_or_else(PoisonError::into_inner) = Some((id, findings));
            wake();
        });
    }

    /// Empty until it is known.
    pub fn findings(&self, id: u64) -> Vec<Finding> {
        let found = self.found.lock().unwrap_or_else(PoisonError::into_inner);
        let found = found.as_ref().filter(|(known, _)| *known == id);
        found
            .map(|(_, findings)| findings.clone())
            .unwrap_or_default()
    }
}

/// The place in a coloured box. The top half counts as a win.
fn place(
    painter: &Painter,
    (place, duos): (u8, bool),
    area: [f32; 4],
    accent: Color,
    size: f32,
) -> Result<()> {
    let (fill, color) = if is_top(place, duos) {
        (accent, INK)
    } else {
        (BORDER, TEXT)
    };
    painter.round(area, size / 3.0, fill)?;
    let number = Text {
        text: place.to_string(),
        size,
        weight: 700,
        color,
    };
    painter.centered(&number, (area[0] + area[2]) / 2.0, area[1], area[3])
}

/// Everything on the picture of the last board.
pub struct Photo {
    pub game: Arc<Finished>,
    pub data: Arc<Data>,
    /// Local time as `2026-12-22 23:27:00`.
    pub ended: String,
    pub accent: [f32; 3],
}

impl Photo {
    /// Draws and saves the picture on a thread of its own, because it may have to download cards.
    pub fn save(self) {
        thread::spawn(move || {
            let saved = (|| {
                let cards = Store::new(Store::default_folder().context("no place for cards")?);
                let folder = pictures_folder()?.join("Beneduce Overlay");
                self.save_in(&folder, &cards)
            })();
            if let Err(error) = saved {
                eprintln!("the picture of the board was not saved: {error:#}");
            }
        });
    }

    fn save_in(&self, folder: &Path, cards: &Store) -> Result<PathBuf> {
        let width = (Self::CARD * Self::SCALE).round() as u32;
        let ids = self.game.last_board().iter().map(|minion| {
            let card = self.data.cards.normal(&minion.card);
            card.map_or(minion.card.as_str(), |card| card.id.as_str())
        });
        let arts = pictures::load_all(cards, ids, width)?;
        let bitmap = self.draw(&Painter::new()?, &arts)?;
        fs::create_dir_all(folder)?;
        let file = folder.join(self.file_name());
        pictures::save(&bitmap, &file)?;
        Ok(file)
    }

    /// `2026-12-22 23.27, place 2, Hero.png`
    fn file_name(&self) -> String {
        let time: String = self.ended.chars().take(16).collect();
        let name = hero(&self.game, &self.data.cards);
        let name = format!("{time}, place {}, {name}.png", self.game.place);
        name.replace(':', ".")
            .replace(['<', '>', '"', '/', '\\', '|', '?', '*'], "")
    }

    const SCALE: f32 = 1.5;
    const CARD: f32 = 132.0;
    const GAP: f32 = 8.0;
    const EDGE: f32 = 24.0;
    /// Always room for seven minions.
    const WIDTH: f32 = 7.0 * Self::CARD + 6.0 * Self::GAP + 2.0 * Self::EDGE;
    const TOP: f32 = 92.0;
    const STATS: f32 = 30.0;
    const COLUMNS: usize = 6;
    const CELL: f32 = 46.0;

    fn draw(&self, painter: &Painter, arts: &[Option<Art>]) -> Result<Bitmap> {
        let px = |units: f32| units * Self::SCALE;
        let [r, g, b] = self.accent;
        let accent = [r, g, b, 1.0];
        let text = |text: &str, size: f32, weight: i32, color: Color| Text {
            text: text.into(),
            size: px(size),
            weight,
            color,
        };
        let cards = &self.data.cards;
        let lines = lines(&self.game, cards);
        let board = self.game.last_board();
        let below = Self::TOP + Self::CARD * RATIO + Self::STATS + 22.0;
        let rows = lines.len().div_ceil(Self::COLUMNS) as f32;
        let height = below + rows * Self::CELL + 14.0;
        let bitmap = Bitmap::new(px(Self::WIDTH).ceil() as i32, px(height).ceil() as i32)?;
        painter.paint(&bitmap, |painter| {
            let (left, right) = (px(Self::EDGE), px(Self::WIDTH - Self::EDGE));
            let [red, green, blue, _] = BACKGROUND;
            let (wide, high) = (bitmap.width as f32, bitmap.height as f32);
            painter.fill(0.0, 0.0, wide, high, [red, green, blue, 1.0])?;

            let badge = [left, px(22.0), left + px(42.0), px(62.0)];
            let rank = (self.game.place, self.game.duos);
            place(painter, rank, badge, accent, px(24.0))?;
            let x = left + px(56.0);
            painter.text(
                &text(&hero(&self.game, cards), 24.0, 700, TEXT),
                x,
                px(16.0),
                px(48.0),
            )?;
            let mut facts = vec![self.ended.chars().take(16).collect::<String>()];
            facts.push(format!("{} turns", self.game.turns()));
            if let Some(partner) = &self.game.partner {
                facts.push(format!("Duos with {}", cards.hero_name(partner)));
            }
            let ids = board.iter().map(|minion| minion.card.as_str());
            facts.extend(classify(&self.data.comps, cards, ids).map(display_name));
            let facts = text(&facts.join("  ·  "), 13.0, 400, MUTED);
            painter.text(&facts, x, px(47.0), px(68.0))?;

            let name = text("Beneduce Overlay", 15.0, 700, accent);
            let start = right - painter.measure(&name)?;
            painter.text(&name, start, px(22.0), px(62.0))?;
            let sign = sign(px(44.0) as u32, self.accent);
            let start = start - px(8.0) - sign.width as f32;
            painter.picture(&sign, start.round(), px(20.0))?;

            let count = board.len() as f32;
            let used = Self::CARD * count + Self::GAP * (count - 1.0);
            let first = (Self::WIDTH - used) / 2.0;
            for (index, minion) in board.iter().enumerate() {
                let x = px(first + index as f32 * (Self::CARD + Self::GAP)).round();
                let (top, right) = (px(Self::TOP).round(), x + px(Self::CARD));
                let bottom = top + px(Self::CARD * RATIO);
                if let Some(Some(art)) = arts.get(index) {
                    painter.picture(art, x, top)?;
                } else {
                    painter.round([x, top, right, bottom], px(6.0), BORDER)?;
                    let name = cards.normal(&minion.card).map(|card| card.name.as_str());
                    let name = text(name.unwrap_or("Unknown card"), 14.0, 600, TEXT);
                    let inside = [x + px(8.0), top + px(8.0), right - px(8.0), bottom];
                    painter.paragraph(&name, inside)?;
                }
                // Golden minions have no picture of their own.
                let (fill, color) = if minion.golden {
                    (accent, INK)
                } else {
                    (BORDER, TEXT)
                };
                let (top, bottom) = (bottom + px(4.0), bottom + px(4.0 + 24.0));
                painter.round([x, top, right, bottom], px(5.0), fill)?;
                let size = text(&size(minion), 15.0, 700, color);
                let size = painter.fit(size, px(Self::CARD - 8.0))?;
                painter.centered(&size, (x + right) / 2.0, top, bottom)?;
            }

            let wide = (Self::WIDTH - 2.0 * Self::EDGE) / Self::COLUMNS as f32;
            for (index, (name, value)) in lines.iter().enumerate() {
                let x = left + px((index % Self::COLUMNS) as f32 * wide);
                let y = below + (index / Self::COLUMNS) as f32 * Self::CELL;
                let name = text(name, 12.0, 400, MUTED);
                painter.text(&name, x, px(y), px(y + 17.0))?;
                // The last one is the longest and has room to its right.
                let room = if index + 1 == lines.len() {
                    right - x
                } else {
                    px(wide - 10.0)
                };
                let value = painter.fit(text(value, 16.0, 700, TEXT), room)?;
                painter.text(&value, x, px(y + 16.0), px(y + 38.0))?;
            }
            Ok(())
        })?;
        Ok(bitmap)
    }
}

/// The sign of this program, ready to draw.
fn sign(size: u32, accent: [f32; 3]) -> Art {
    let pixels = logo::draw(size as usize, accent).into_iter();
    let premultiplied = pixels.flat_map(|[r, g, b, a]| {
        let part = |color: u8| (u16::from(color) * u16::from(a) / 255) as u8;
        [part(b), part(g), part(r), a]
    });
    Art {
        width: size,
        height: size,
        pixels: premultiplied.collect(),
    }
}

/// Where Windows keeps this user's pictures, which may be in OneDrive.
fn pictures_folder() -> Result<PathBuf> {
    // SAFETY: the returned string is copied and then freed once.
    unsafe {
        let path = SHGetKnownFolderPath(&FOLDERID_Pictures, KF_FLAG_DEFAULT, None)?;
        let folder = path.to_string();
        CoTaskMemFree(Some(path.0.cast_const().cast()));
        Ok(folder?.into())
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use crate::{canvas::Picture, opponents::tests::sample_cards};
    use bo_core::{game::Round, table::Deity, totals::Totals};
    use bo_data::Bracket;

    pub fn finished(hero: &str, board: &[(&str, i32, i32, bool)]) -> Arc<Finished> {
        let minion = |&(card, attack, health, golden): &(&str, i32, i32, bool)| SeenMinion {
            card: card.into(),
            attack,
            health,
            golden,
        };
        let board: Vec<_> = board.iter().map(minion).collect();
        let round = |(round, board)| Round {
            round,
            part: 1,
            partner: false,
            result: Some(1),
            damage: Some(5),
            opponent: None,
            tier: None,
            opponent_tier: None,
            board,
            opposing: Vec::new(),
            fight: Vec::new(),
        };
        Arc::new(Finished {
            key: "1".into(),
            hero: hero.into(),
            place: 2,
            duos: false,
            partner: None,
            totals: Totals {
                gold: Some(196),
                refreshes: 54,
                bought: 42,
                sold: 35,
                triples: 2,
                biggest: board.iter().max_by_key(|own| own.attack).cloned(),
                dealt: 63,
                taken: 68,
                won: 5,
                tied: 6,
                lost: 4,
                seconds: 1792,
            },
            // The player had nothing left in the last fights.
            rounds: std::iter::once(board)
                .chain(vec![Vec::new(); 14])
                .zip(1..)
                .map(|(board, number)| round((number, board)))
                .collect(),
            deity: Some(Deity {
                dbf: 130_610,
                attack: 1049,
                health: 916,
            }),
        })
    }

    const SIM_CARD: bg_card_db::Card = bg_card_db::Card {
        id: String::new(),
        dbf_id: 1,
        name: String::new(),
        kind: String::new(),
        tier: None,
        attack: None,
        health: None,
        cost: None,
        pool_minion: false,
        pool_spell: false,
        duos_exclusive: false,
        buddy: false,
        hero_dbf_id: None,
        normal_dbf_id: None,
        golden_dbf_id: None,
        races: Vec::new(),
        mechanics: Vec::new(),
    };

    /// Feedback about a made-up match.
    fn found() -> Vec<Finding> {
        let fights = [1.0, 0.9, 0.1, 0.0, 0.2, 0.0].into_iter().zip(1..);
        let fights = fights.map(|(win, round)| Fought {
            id: (round, 1),
            partner: false,
            result: Some(if win > 0.0 && round != 2 { 1 } else { -1 }),
            odds: Some(Odds {
                win,
                loss: 1.0 - win,
                ..Odds::default()
            }),
        });
        review(&fights.collect::<Vec<_>>(), |_| None, &Data::default()).unwrap()
    }

    #[test]
    fn a_match_is_looked_at_once() {
        let game = finished("HERO_A", &[("BEAST", 12, 34, true)]);
        let odds = |(round, _): FightId| {
            let win = if round < 5 { 1.0 } else { 0.0 };
            Some(Odds {
                win,
                loss: 1.0 - win,
                ..Odds::default()
            })
        };
        let mut coach = Coach::new();
        // The cards are still loading.
        coach.follow(
            7,
            &game,
            odds,
            &Arc::new(Data::default()),
            || unreachable!(),
        );
        let (sender, receiver) = std::sync::mpsc::channel();
        let data = Arc::new(Data {
            // Any card will do, because no fight is simulated here.
            sim_cards: Arc::new(vec![SIM_CARD]),
            ..Data::default()
        });
        coach.follow(7, &game, odds, &data, move || sender.send(()).unwrap());
        receiver.recv().unwrap();
        assert!(!coach.findings(7).is_empty());
        assert!(coach.findings(8).is_empty());
        coach.follow(7, &game, odds, &data, || unreachable!());
    }

    #[test]
    fn follows_the_match_that_just_ended() {
        let (cards, mut settings) = (sample_cards(), Settings::default());
        let game = finished("HERO_A_SKIN_C", &[("BEAST", 12, 34, true)]);
        let findings = found();
        let panel = |stage, screen, settings: &Settings| {
            Recap::new(Some(&game), stage, screen, settings, &cards, &findings, 1.0)
        };
        let shown = panel(Stage::GameOver, Some(true), &settings).unwrap();
        assert_eq!((shown.hero.as_str(), shown.lines.len()), ("Hero A", 11));
        assert!(
            shown
                .lines
                .contains(&("Biggest minion", "12/34 Beast".into()))
        );
        let height = |panel: &Recap| panel.draw(&Painter::new().unwrap()).unwrap().height;
        assert!(height(&shown) > 200);
        settings.panels.feedback = false;
        let short = panel(Stage::GameOver, Some(true), &settings).unwrap();
        assert!(short.findings.is_empty() && height(&short) + 100 < height(&shown));
        assert!(panel(Stage::GameOver, None, &settings).is_some());
        assert!(panel(Stage::GameOver, Some(false), &settings).is_none());
        assert!(panel(Stage::HeroPick, Some(true), &settings).is_none());
        settings.panels.recap = false;
        assert!(panel(Stage::GameOver, Some(true), &settings).is_none());
    }

    #[test]
    fn saves_a_picture_even_without_card_pictures() {
        let folder = tempfile::tempdir().unwrap();
        let data = Data {
            cards: sample_cards(),
            ..Data::default()
        };
        let photo = Photo {
            game: finished("HERO_A", &[("BEAST", 12, 34, true), ("X", 1, 2, false)]),
            data: Arc::new(data),
            ended: "2026-12-22 23:27:00".into(),
            accent: [0.9, 0.6, 0.2],
        };
        // The empty board of the last fight is skipped.
        assert_eq!(photo.game.last_board().len(), 2);
        let file = folder.path().join("new").join(photo.file_name());
        assert!(file.ends_with("2026-12-22 23.27, place 2, Hero A.png"));
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        let bitmap = photo.draw(&Painter::new().unwrap(), &[]).unwrap();
        pictures::save(&bitmap, &file).unwrap();
        let bytes = fs::read(&file).unwrap();
        assert!(bytes.starts_with(b"\x89PNG") && bytes.len() > 5_000);
    }

    /// Writes `target/preview/recap.bmp` and a real picture beside it.
    #[test]
    #[ignore = "writes pictures for looking at, and downloads cards"]
    fn recap_preview() {
        let folder = concat!(env!("CARGO_MANIFEST_DIR"), "/../../target/preview");
        let store = Store::new(PathBuf::from(folder).join("cache"));
        let (data, errors) = store.load(Bracket(100));
        assert!(errors.is_empty(), "{errors:?}");
        let game = finished(
            "BG20_HERO_280",
            &[
                ("BG37_514_G", 648, 121, true),
                ("BG33_883_G", 512, 498, true),
                ("BG33_884", 77, 61, false),
                ("BG35_883", 1204, 988, false),
                ("BG26_867_G", 45, 45, true),
                ("BG37_052", 15, 8, false),
            ],
        );
        let settings = Settings::default();
        let screen = Some(true);
        let panel = Recap::new(
            Some(&game),
            Stage::GameOver,
            screen,
            &settings,
            &data.cards,
            &found(),
            1.0,
        );
        let mut picture = Picture::new(274, 500);
        let panel = panel.unwrap().draw(&Painter::new().unwrap()).unwrap();
        picture.add(&panel, 12, 12);
        picture.save("recap");
        let photo = Photo {
            game,
            data: Arc::new(data),
            ended: "2026-12-23 15:54:00".into(),
            accent: settings.accent_rgb(),
        };
        println!(
            "{}",
            photo.save_in(Path::new(folder), &store).unwrap().display()
        );
    }
}
