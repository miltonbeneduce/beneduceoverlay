//! Every minion and spell that can be bought, by tier or by name.

use crate::{
    canvas::{Art, BORDER, Bitmap, Color, MUTED, Painter, TEXT, Text},
    comps::Large,
    odds::whole,
    pictures::{Key, RATIO},
};
use anyhow::Result;
use bo_core::{
    game::{MatchView, Stage},
    settings::Settings,
    tribe::Tribe,
};
use bo_data::cards::{Card, Cards};
use std::sync::Arc;

const HOVER: Color = [1.0, 1.0, 1.0, 0.09];
const DARK: Color = [0.075, 0.082, 0.094, 1.0];
const TIERS: u8 = 7;
/// Longest text that can be searched for.
const LONGEST: usize = 24;

/// What the browser shows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Open {
    Tier { tier: u8, spells: bool },
    Timewarp { second: bool, spells: bool },
    Search(String),
}

impl Open {
    /// Adds a typed character. Returns `false` if it should close the search.
    pub fn typed(&mut self, letter: char) -> bool {
        const BACKSPACE: char = '\u{8}';
        const ESCAPE: char = '\u{1b}';
        if let Self::Search(text) = self {
            match letter {
                ESCAPE => return false,
                BACKSPACE => {
                    text.pop();
                }
                _ if !letter.is_control() && text.chars().count() < LONGEST => text.push(letter),
                _ => {}
            }
        }
        true
    }

    /// Whether the same button opens both.
    pub fn same_button(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Tier { tier, .. }, Self::Tier { tier: other, .. }) => tier == other,
            (Self::Timewarp { .. }, Self::Timewarp { .. }) | (Self::Search(_), Self::Search(_)) => {
                true
            }
            _ => false,
        }
    }
}

fn during(stage: Stage) -> bool {
    matches!(stage, Stage::Shop | Stage::Combat)
}

fn label(text: impl Into<String>, size: f32, weight: i32, color: Color) -> Text {
    Text {
        text: text.into(),
        size,
        weight,
        color,
    }
}

/// The row of buttons that open the browser.
#[derive(Debug, Clone, PartialEq)]
pub struct Bar {
    buttons: Vec<Open>,
    open: Option<Open>,
    hover: Option<usize>,
    accent: [f32; 3],
    scale: f32,
}

const BUTTON: f32 = 26.0;
const WORD: f32 = 44.0;
const BAR: f32 = 34.0;
const EDGE: f32 = 4.0;

impl Bar {
    pub fn new(
        view: &MatchView,
        stage: Stage,
        settings: &Settings,
        open: Option<&Open>,
        mouse: Option<(i32, i32)>,
        scale: f32,
    ) -> Option<Self> {
        if !during(stage) || !settings.panels.browser {
            return None;
        }
        let tier = |tier| Open::Tier {
            tier,
            spells: false,
        };
        let mut buttons: Vec<Open> = (1..=TIERS).map(tier).collect();
        if view.timewarps {
            // The one that comes next.
            let second = view.turn > 6;
            buttons.push(Open::Timewarp {
                second,
                spells: false,
            });
        }
        if settings.panels.search {
            buttons.push(Open::Search(String::new()));
        }
        let mut bar = Self {
            buttons,
            open: open.cloned(),
            hover: None,
            accent: settings.accent_rgb(),
            scale,
        };
        bar.hover = mouse.and_then(|mouse| bar.target(mouse));
        Some(bar)
    }

    fn width(button: &Open) -> f32 {
        if matches!(button, Open::Tier { .. }) {
            BUTTON
        } else {
            WORD
        }
    }

    /// Left and right edge of every button.
    fn edges(&self) -> impl Iterator<Item = (f32, f32)> {
        self.buttons.iter().scan(EDGE, |x, button| {
            let left = *x;
            *x += Self::width(button);
            Some((left, *x))
        })
    }

    fn target(&self, (x, _): (i32, i32)) -> Option<usize> {
        let x = x as f32 / self.scale;
        self.edges()
            .position(|(left, right)| (left..right).contains(&x))
    }

    pub fn click(&self, mouse: (i32, i32)) -> Option<Open> {
        self.buttons.get(self.target(mouse)?).cloned()
    }

    pub fn draw(&self, painter: &Painter) -> Result<Bitmap> {
        let px = |units: f32| units * self.scale;
        let [r, g, b] = self.accent;
        let width = self.edges().last().map_or(0.0, |(_, right)| right) + EDGE;
        let bitmap = Bitmap::new(px(width).ceil() as i32, px(BAR).ceil() as i32)?;
        painter.paint(&bitmap, |painter| {
            painter.panel(whole(&bitmap), px(8.0))?;
            for (index, (button, (left, right))) in
                self.buttons.iter().zip(self.edges()).enumerate()
            {
                let area = [px(left + 1.0), px(EDGE), px(right - 1.0), px(BAR - EDGE)];
                let open = self
                    .open
                    .as_ref()
                    .is_some_and(|open| open.same_button(button));
                if open {
                    painter.round(area, px(5.0), [r, g, b, 1.0])?;
                } else if self.hover == Some(index) {
                    painter.round(area, px(5.0), HOVER)?;
                }
                let color = if open { DARK } else { TEXT };
                let text = match button {
                    Open::Tier { tier, .. } => label(tier.to_string(), px(15.0), 700, color),
                    Open::Timewarp { .. } => label("Warp", px(12.0), 600, color),
                    Open::Search(_) => label("Find", px(12.0), 600, color),
                };
                painter.centered(&text, px((left + right) / 2.0), 0.0, px(BAR))?;
            }
            Ok(())
        })?;
        Ok(bitmap)
    }
}

const COLUMNS: usize = 5;
const CARD: f32 = 82.0;
/// Room for the outlines of two groups.
const GAP: f32 = 8.0;
const MARGIN: f32 = 8.0;
const WIDTH: f32 = COLUMNS as f32 * (CARD + GAP) - GAP + 2.0 * MARGIN;
const ROW: f32 = CARD * RATIO + GAP;
const HEAD: f32 = 38.0;
const FOOT: f32 = 28.0;
const TAB: f32 = 62.0;
const CLOSE: f32 = 30.0;
/// From the middle between two cards to the outline of a group.
const INSET: f32 = 1.75;

/// The corners of the areas that the cards `first..=last` fill, clockwise. Cards that continue in
/// the next row without touching the first ones need two areas. Points are in units of cells, with
/// the side of the area each lies on: -1 for left or top, 1 for right or bottom.
fn areas(first: usize, last: usize) -> Vec<Vec<[(usize, f32); 2]>> {
    const LEFT: f32 = -1.0;
    const RIGHT: f32 = 1.0;
    let (top, bottom) = (first / COLUMNS, last / COLUMNS);
    let (start, end) = (first % COLUMNS, last % COLUMNS + 1);
    let area = |start, end, top, bottom| {
        vec![
            [(start, LEFT), (top, LEFT)],
            [(end, RIGHT), (top, LEFT)],
            [(end, RIGHT), (bottom, RIGHT)],
            [(start, LEFT), (bottom, RIGHT)],
        ]
    };
    if top == bottom {
        return vec![area(start, end, top, top + 1)];
    }
    if top + 1 == bottom && end <= start {
        return vec![
            area(start, COLUMNS, top, top + 1),
            area(0, end, bottom, bottom + 1),
        ];
    }
    let mut corners = vec![
        [(start, LEFT), (top, LEFT)],
        [(COLUMNS, RIGHT), (top, LEFT)],
    ];
    if end < COLUMNS {
        // The last row is shorter.
        corners.push([(COLUMNS, RIGHT), (bottom, RIGHT)]);
        corners.push([(end, RIGHT), (bottom, RIGHT)]);
    }
    let right = end.min(COLUMNS);
    corners.push([(right, RIGHT), (bottom + 1, RIGHT)]);
    corners.push([(0, LEFT), (bottom + 1, RIGHT)]);
    if start > 0 {
        // The first row begins later.
        corners.push([(0, LEFT), (top + 1, LEFT)]);
        corners.push([(start, LEFT), (top + 1, LEFT)]);
    }
    vec![corners]
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Target {
    Tab(usize),
    Close,
    Card(usize),
    Back,
    Next,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Click {
    Open(Open),
    Page(usize),
    Close,
}

/// The cards themselves.
#[derive(Debug, Clone, PartialEq)]
pub struct Browser {
    open: Open,
    cards: Vec<Card>,
    /// The type each card is listed under. Empty for a search, which is not sorted by type.
    groups: Vec<Option<Tribe>>,
    /// Small ones, then the large one of the card under the mouse.
    pictures: Vec<Option<Arc<Art>>>,
    total: usize,
    page: usize,
    pages: usize,
    lobby_known: bool,
    /// Whether typed text arrives here.
    typing: bool,
    hover: Option<Target>,
    accent: [f32; 3],
    scale: f32,
}

impl Browser {
    /// `lobby` is empty while the types are unknown. `room` is the most pixels it may be high.
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        stage: Stage,
        settings: &Settings,
        cards: &Cards,
        lobby: &[Tribe],
        duos: bool,
        (open, page): (&Open, usize),
        typing: bool,
        scale: f32,
        room: i32,
    ) -> Option<Self> {
        if !during(stage) {
            return None;
        }
        let found = match open {
            Open::Tier { tier, spells } => cards.shop(*tier, *spells, lobby, duos),
            Open::Timewarp { second, spells } => cards.timewarps(*second, *spells, lobby, duos),
            Open::Search(text) => cards.search(text, lobby, duos),
        };
        let rows = ((room as f32 / scale - HEAD - FOOT) / ROW).max(1.0) as usize;
        let per_page = rows * COLUMNS;
        let pages = found.len().div_ceil(per_page).max(1);
        let page = page.min(pages - 1);
        let shown = found.iter().skip(page * per_page).take(per_page);
        let cards: Vec<Card> = shown.map(|&card| card.clone()).collect();
        let groups = match open {
            Open::Search(_) => Vec::new(),
            _ => cards.iter().map(|card| card.group(lobby)).collect(),
        };
        Some(Self {
            open: open.clone(),
            cards,
            groups,
            pictures: Vec::new(),
            total: found.len(),
            page,
            pages,
            lobby_known: !lobby.is_empty(),
            typing,
            hover: None,
            accent: settings.accent_rgb(),
            scale,
        })
    }

    /// Highlights what is under the mouse, then asks for the pictures.
    pub fn hover(
        mut self,
        mouse: Option<(i32, i32)>,
        pictures: impl FnOnce(Vec<Key>) -> Vec<Option<Arc<Art>>>,
    ) -> Self {
        self.hover = mouse.and_then(|mouse| self.target(mouse));
        let key = |card: &Card, width: f32| (card.id.clone(), (width * self.scale).round() as u32);
        let mut keys: Vec<Key> = self.cards.iter().map(|card| key(card, CARD)).collect();
        if let Some(Target::Card(index)) = self.hover {
            keys.push(key(&self.cards[index], Large::WIDTH));
        }
        self.pictures = pictures(keys);
        self
    }

    /// The card under the mouse, and how far down it is in pixels.
    pub fn enlarged(&self) -> Option<(Large, i32)> {
        let Some(Target::Card(index)) = self.hover else {
            return None;
        };
        let picture = self.pictures.get(self.cards.len()).cloned().flatten();
        let large = Large::new(&self.cards[index], picture, self.scale);
        Some((large, (self.place(index).1 * self.scale) as i32))
    }

    fn place(&self, index: usize) -> (f32, f32) {
        let (column, row) = (index % COLUMNS, index / COLUMNS);
        let left = MARGIN + column as f32 * (CARD + GAP);
        (left, HEAD + row as f32 * ROW)
    }

    fn height(&self) -> f32 {
        HEAD + self.cards.len().div_ceil(COLUMNS).max(1) as f32 * ROW + FOOT
    }

    /// What the tabs open, and which of them are chosen.
    fn tabs(&self) -> Vec<(&'static str, Open, bool)> {
        match self.open {
            Open::Tier { tier, spells } => [("Minions", false), ("Spells", true)]
                .map(|(name, to)| (name, Open::Tier { tier, spells: to }, spells == to))
                .into(),
            Open::Timewarp { second, spells } => {
                let to = |second, spells| Open::Timewarp { second, spells };
                vec![
                    ("Turn 6", to(false, spells), !second),
                    ("Turn 9", to(true, spells), second),
                    ("Minions", to(second, false), !spells),
                    ("Spells", to(second, true), spells),
                ]
            }
            Open::Search(_) => Vec::new(),
        }
    }

    fn tabs_left(&self) -> f32 {
        WIDTH - CLOSE - TAB * self.tabs().len() as f32
    }

    fn target(&self, (x, y): (i32, i32)) -> Option<Target> {
        let (x, y) = (x as f32 / self.scale, y as f32 / self.scale);
        if y < HEAD {
            return if x >= WIDTH - CLOSE {
                Some(Target::Close)
            } else {
                let tab = (x - self.tabs_left()) / TAB;
                (tab >= 0.0).then_some(Target::Tab(tab as usize))
            };
        }
        if y >= self.height() - FOOT {
            return match x < WIDTH / 2.0 {
                true if self.page > 0 => Some(Target::Back),
                false if self.page + 1 < self.pages => Some(Target::Next),
                _ => None,
            };
        }
        (0..self.cards.len())
            .find(|&index| {
                let (left, top) = self.place(index);
                (left..left + CARD).contains(&x) && (top..top + CARD * RATIO).contains(&y)
            })
            .map(Target::Card)
    }

    pub fn click(&self, mouse: (i32, i32)) -> Option<Click> {
        match self.target(mouse)? {
            Target::Tab(index) => Some(Click::Open(self.tabs().get(index)?.1.clone())),
            Target::Close => Some(Click::Close),
            Target::Back => self.turned(false),
            Target::Next => self.turned(true),
            Target::Card(_) => None,
        }
    }

    /// The page after or before this one.
    pub fn turned(&self, forward: bool) -> Option<Click> {
        let page = if forward {
            self.page + 1
        } else {
            self.page.checked_sub(1)?
        };
        (page < self.pages).then_some(Click::Page(page))
    }

    /// Surrounds the cards of each type and names it. Cards without a type stay as they are.
    fn draw_groups(&self, painter: &Painter) -> Result<()> {
        let px = |units: f32| units * self.scale;
        let [r, g, b] = self.accent;
        let mut first = 0;
        for group in self.groups.chunk_by(|a, b| a == b) {
            let last = first + group.len() - 1;
            if let Some(tribe) = group[0] {
                for area in areas(first, last) {
                    let corner = |[(column, x), (row, y)]: [(usize, f32); 2]| {
                        let (middle, inset) = (GAP / 2.0, INSET);
                        (
                            px(MARGIN - middle + column as f32 * (CARD + GAP) - x * inset),
                            px(HEAD - middle + row as f32 * ROW - y * inset),
                        )
                    };
                    let corners: Vec<_> = area.into_iter().map(corner).collect();
                    let line = px(1.5).max(1.0);
                    painter.outline(&corners, px(7.0), line, [r, g, b, 1.0])?;
                    let (left, top) = corners[0];
                    let name = label(tribe.name(), px(10.0), 700, DARK);
                    let half = painter.measure(&name)? / 2.0 + px(5.0);
                    let middle = left + px((CARD + GAP) / 2.0 - INSET);
                    let (top, bottom) = (top - px(4.0), top + px(9.0));
                    let tag = [middle - half, top, middle + half, bottom];
                    painter.round(tag, px(4.0), [r, g, b, 1.0])?;
                    painter.centered(&name, middle, top - px(0.5), bottom)?;
                }
            }
            first = last + 1;
        }
        Ok(())
    }

    pub fn draw(&self, painter: &Painter) -> Result<Bitmap> {
        let px = |units: f32| units * self.scale;
        let [r, g, b] = self.accent;
        let accent = [r, g, b, 1.0];
        let height = self.height();
        let bitmap = Bitmap::new(px(WIDTH).ceil() as i32, px(height).ceil() as i32)?;
        painter.paint(&bitmap, |painter| {
            painter.panel(whole(&bitmap), px(8.0))?;
            let title = match &self.open {
                Open::Tier { tier, .. } => format!("Tier {tier}"),
                Open::Timewarp { .. } => "Timewarp".into(),
                Open::Search(text) if self.typing => format!("Find: {text}|"),
                Open::Search(text) => format!("Find: {text}"),
            };
            let left = px(MARGIN + 3.0);
            let title = label(title, px(14.0), 700, accent);
            let title = painter.fit(title, px(self.tabs_left()) - left)?;
            painter.text(&title, left, 0.0, px(HEAD))?;
            for (index, (name, _, chosen)) in self.tabs().into_iter().enumerate() {
                let x = self.tabs_left() + TAB * index as f32;
                let area = [px(x + 2.0), px(7.0), px(x + TAB - 2.0), px(HEAD - 7.0)];
                if chosen {
                    painter.round(area, px(5.0), BORDER)?;
                } else if self.hover == Some(Target::Tab(index)) {
                    painter.round(area, px(5.0), HOVER)?;
                }
                let color = if chosen { TEXT } else { MUTED };
                let name = label(name, px(12.0), 600, color);
                painter.centered(&name, px(x + TAB / 2.0), 0.0, px(HEAD))?;
            }
            let color = if self.hover == Some(Target::Close) {
                TEXT
            } else {
                MUTED
            };
            let close = label("✕", px(14.0), 600, color);
            painter.centered(&close, px(WIDTH - CLOSE / 2.0), 0.0, px(HEAD))?;

            for (index, card) in self.cards.iter().enumerate() {
                let (x, y) = self.place(index);
                let (x, y) = (px(x).round(), px(y).round());
                if let Some(Some(art)) = self.pictures.get(index) {
                    painter.picture(art, x, y)?;
                } else {
                    let (right, bottom) = (x + px(CARD), y + px(CARD * RATIO));
                    painter.round([x, y, right, bottom], px(6.0), BORDER)?;
                    let inset = px(6.0);
                    let area = [x + inset, y + inset, right - inset, bottom - inset];
                    let name = label(card.name.as_str(), px(11.0), 600, TEXT);
                    painter.paragraph(&name, area)?;
                }
            }
            self.draw_groups(painter)?;
            if self.cards.is_empty() {
                let text = match &self.open {
                    Open::Search(text) if text.trim().is_empty() => {
                        "Type a name or a word from the card. Esc closes."
                    }
                    Open::Search(_) => "No card found",
                    _ => "Nothing here in this lobby",
                };
                let text = label(text, px(13.0), 400, MUTED);
                painter.text(&text, left, px(HEAD), px(HEAD + 24.0))?;
            }

            let (top, bottom) = (px(height - FOOT), px(height - 2.0));
            let note = match (&self.open, self.total) {
                (Open::Search(_), 0) => String::new(),
                (Open::Search(_), _) | (_, 0) => format!("{} cards", self.total),
                _ if self.lobby_known => format!("{} in this lobby", self.total),
                _ => format!("{}, lobby types not known yet", self.total),
            };
            let note = if self.pages > 1 {
                format!("{}/{}  ·  {note}", self.page + 1, self.pages)
            } else {
                note
            };
            let note = label(note, px(11.0), 400, MUTED);
            painter.centered(&note, px(WIDTH / 2.0), top, bottom)?;
            let step = |target, text: &str| {
                let color = if self.hover == Some(target) {
                    TEXT
                } else {
                    accent
                };
                label(text, px(12.0), 600, color)
            };
            if self.page > 0 {
                painter.text(&step(Target::Back, "‹ Back"), left, top, bottom)?;
            }
            if self.page + 1 < self.pages {
                let next = step(Target::Next, "Next ›");
                let x = px(WIDTH - MARGIN - 3.0) - painter.measure(&next)?;
                painter.text(&next, x, top, bottom)?;
            }
            Ok(())
        })?;
        Ok(bitmap)
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;

    /// Twelve tier 1 minions, seven of them Beasts, and one spell.
    pub fn many() -> Cards {
        let mut list: Vec<String> = (0..12)
            .map(|n| {
                let race = if n < 7 { r#""race":"BEAST","# } else { "" };
                format!(
                    r#"{{"id":"M{n}","dbfId":{n},"name":"Minion {n}","type":"MINION",{race}
                    "techLevel":1,"isBattlegroundsPoolMinion":true}}"#
                )
            })
            .collect();
        list.push(
            r#"{"id":"S","dbfId":50,"name":"Coin","type":"BATTLEGROUND_SPELL","techLevel":1,
            "isBattlegroundsPoolSpell":true}"#
                .into(),
        );
        let file = format!("[{}]", list.join(","));
        Cards::split(bo_data::cards::parse(file.as_bytes()).unwrap()).0
    }

    pub const FIRST: Open = Open::Tier {
        tier: 1,
        spells: false,
    };

    #[test]
    fn buttons_open_tiers_timewarps_and_the_search() {
        let mut settings = Settings::default();
        let mut view = MatchView {
            turn: 7,
            ..Default::default()
        };
        let bar = |view: &MatchView, settings: &Settings| {
            Bar::new(view, Stage::Shop, settings, None, None, 2.0)
        };
        let shown = bar(&view, &settings).unwrap();
        assert_eq!(shown.click((10, 10)), Some(FIRST));
        assert_eq!(shown.click((380, 10)), Some(Open::Search(String::new())));
        assert_eq!(shown.click((4, 10)), None);
        view.timewarps = true;
        let warp = Open::Timewarp {
            second: true,
            spells: false,
        };
        assert_eq!(bar(&view, &settings).unwrap().click((380, 10)), Some(warp));
        settings.panels.browser = false;
        assert!(bar(&view, &settings).is_none());
    }

    #[test]
    fn pages_tabs_and_large_cards() {
        let (cards, settings) = (many(), Settings::default());
        // Room for two rows.
        let browser = |open: &Open, page| {
            Browser::new(
                Stage::Shop,
                &settings,
                &cards,
                &[],
                false,
                (open, page),
                false,
                1.0,
                320,
            )
        };
        let first = browser(&FIRST, 0).unwrap();
        assert_eq!((first.cards.len(), first.pages), (10, 2));
        let bottom = first.height() as i32 - 10;
        assert_eq!(first.click((400, bottom)), Some(Click::Page(1)));
        assert_eq!(first.click((20, bottom)), None);
        assert_eq!(first.click((430, 10)), Some(Click::Close));
        let spells = Open::Tier {
            tier: 1,
            spells: true,
        };
        assert_eq!(first.click((390, 10)), Some(Click::Open(spells.clone())));
        assert_eq!(browser(&spells, 0).unwrap().cards[0].id, "S");
        // A page that does not exist any more becomes the last one.
        let last = browser(&FIRST, 9).unwrap();
        assert_eq!((last.cards.len(), last.page), (2, 1));
        assert_eq!(last.turned(true), None);
        assert_eq!(last.turned(false), Some(Click::Page(0)));

        let mut asked = Vec::new();
        let hovered = first.hover(Some((100, 180)), |keys| {
            asked = keys;
            Vec::new()
        });
        assert_eq!(asked.len(), 11);
        assert_eq!(asked[10], (asked[6].0.clone(), 290));
        assert_eq!(hovered.enlarged().unwrap().1, 160);
        assert!(
            Browser::new(
                Stage::Idle,
                &settings,
                &cards,
                &[],
                false,
                (&FIRST, 0),
                false,
                1.0,
                310
            )
            .is_none()
        );
    }

    #[test]
    fn a_group_is_surrounded_without_its_neighbours() {
        // Part of one row: a rectangle around the cells 1 to 3.
        let one = areas(1, 3);
        assert_eq!((one.len(), one[0].len()), (1, 4));
        assert_eq!(one[0][0], [(1, -1.0), (0, -1.0)]);
        assert_eq!(one[0][2], [(4, 1.0), (1, 1.0)]);
        // The end of a row and the start of the next do not touch.
        assert_eq!(areas(3, 5).iter().map(Vec::len).collect::<Vec<_>>(), [4, 4]);
        assert_eq!(areas(3, 7).len(), 2);
        // Now they share a column.
        assert_eq!(areas(3, 8).iter().map(Vec::len).collect::<Vec<_>>(), [8]);
        // Whole rows, with only one end that is shorter.
        for (first, last, corners) in [(0, 9, 4), (0, 11, 6), (2, 14, 6), (2, 11, 8)] {
            let areas = areas(first, last);
            assert_eq!(
                (areas.len(), areas[0].len()),
                (1, corners),
                "{first} {last}"
            );
            // Sides are straight.
            let area = &areas[0];
            for (index, corner) in area.iter().enumerate() {
                let next = area[(index + 1) % area.len()];
                assert!((corner[0] == next[0]) != (corner[1] == next[1]));
            }
        }
    }

    #[test]
    fn typing_changes_the_search() {
        let mut open = Open::Search(String::new());
        for letter in "co\u{8}oin\r".chars() {
            assert!(open.typed(letter));
        }
        assert_eq!(open, Open::Search("coin".into()));
        assert!(!open.typed('\u{1b}'));
        for _ in 0..50 {
            open.typed('é');
        }
        assert!(matches!(open, Open::Search(text) if text.chars().count() == LONGEST));
    }
}
