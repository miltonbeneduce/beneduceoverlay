//! The comps that are possible in this lobby, and the cards of the one the player chose.

use crate::{
    canvas::{Art, BORDER, Bitmap, Color, MUTED, Painter, TEXT, Text},
    heroes::short,
    pictures::{Key, RATIO},
};
use anyhow::Result;
use bo_core::{game::Stage, layout::Rect, settings::Settings, tribe::Tribe};
use bo_data::{
    Bracket,
    cards::Card,
    comps::{self, Comp, CompCard},
    store::Data,
};
use std::sync::Arc;

// All sizes are layout units.
/// Fits beside the board on a 16:9 screen.
const WIDTH: f32 = 228.0;
const MARGIN: f32 = 10.0;
/// Title of the list, and the way back from a chosen comp.
const TOP: f32 = 32.0;
const NOTE: f32 = 18.0;
const ROW: f32 = 29.0;
const FOOTER: f32 = 26.0;
const CARD: f32 = 102.0;
const CARD_GAP: f32 = 5.0;
const SECTION: f32 = 22.0;
/// Where the cards of a chosen comp start.
const CARDS: f32 = 76.0;

const HOVER: Color = [1.0, 1.0, 1.0, 0.09];

/// Something that can be clicked.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Target {
    Row(usize),
    Back,
    Card(usize),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Click {
    Choose(String),
    Back,
}

#[derive(Debug, Clone, PartialEq)]
enum View {
    List(Vec<Comp>),
    /// The pictures are first all small ones, then all large ones, core cards first.
    Chosen(Comp, Vec<Option<Arc<Art>>>),
}

/// What the panel shows. Redrawing is skipped while this stays equal.
#[derive(Debug, Clone, PartialEq)]
pub struct Comps {
    view: View,
    lobby_known: bool,
    /// There are only statistics about Solo, so the panel says so in Duos.
    duos: bool,
    hover: Option<Target>,
    accent: [f32; 3],
    scale: f32,
    /// Most pixels the panel may be high.
    room: i32,
}

impl Comps {
    /// `None` means the panel should be hidden. `lobby` is empty while the types are unknown.
    pub fn new(
        stage: Stage,
        settings: &Settings,
        data: &Data,
        lobby: &[Tribe],
        duos: bool,
        scale: f32,
        room: i32,
    ) -> Option<Self> {
        if stage != Stage::Shop || !settings.panels.comps {
            return None;
        }
        let bracket = Bracket::valid(settings.bracket);
        let mut list = comps::available(&data.comps, &data.cards, lobby, bracket);
        let lobby_known = !lobby.is_empty();
        let fixed = TOP + if lobby_known { 0.0 } else { NOTE } + FOOTER;
        list.truncate(((room as f32 / scale - fixed) / ROW).max(1.0) as usize);
        (!list.is_empty()).then(|| Self {
            view: View::List(list),
            lobby_known,
            duos,
            hover: None,
            accent: settings.accent_rgb(),
            scale,
            room,
        })
    }

    /// Shows only the comp named `chosen`, if this lobby has it.
    pub fn choose(
        mut self,
        chosen: Option<&str>,
        pictures: impl FnOnce(Vec<Key>) -> Vec<Option<Arc<Art>>>,
    ) -> Self {
        if let View::List(list) = &mut self.view
            && let Some(index) = list
                .iter()
                .position(|comp| Some(comp.archetype.as_str()) == chosen)
        {
            let comp = list.swap_remove(index);
            let widths = [CARD, Large::WIDTH].map(|width| (width * self.scale).round() as u32);
            let keys = widths
                .iter()
                .flat_map(|width| cards(&comp).map(|card| (card.id.clone(), *width)));
            let pictures = pictures(keys.collect());
            self.view = View::Chosen(comp, pictures);
        } else {
            pictures(Vec::new());
        }
        self
    }

    /// The card under the mouse, and how far down it is in pixels.
    pub fn enlarged(&self) -> Option<(Large, i32)> {
        let (Some(Target::Card(index)), View::Chosen(comp, pictures)) = (self.hover, &self.view)
        else {
            return None;
        };
        let count = cards(comp).count();
        let card = cards(comp).nth(index)?;
        let large = Large {
            name: card.name.clone(),
            tier: card.tier,
            text: card.text.clone(),
            picture: pictures.get(count + index).cloned().flatten(),
            scale: self.scale,
        };
        Some((large, self.px(self.place(comp, index)?.1) as i32))
    }

    /// Left and top of a card, two in a row. `None` if it does not fit on the screen any more.
    fn place(&self, comp: &Comp, index: usize) -> Option<(f32, f32)> {
        let (core, row) = (comp.core.len(), CARD * RATIO + CARD_GAP);
        let (section, index) = if index < core {
            (CARDS + SECTION, index)
        } else {
            let above = if core > 0 {
                SECTION + row * core.div_ceil(2) as f32
            } else {
                0.0
            };
            (CARDS + above + SECTION, index - core)
        };
        let left = MARGIN + (index % 2) as f32 * (WIDTH - 2.0 * MARGIN - CARD);
        let top = section + row * (index / 2) as f32;
        (self.px(top + row + FOOTER) <= self.room as f32).then_some((left, top))
    }

    /// Highlights what is under the mouse. The position is in pixels inside the panel.
    pub fn hover(mut self, mouse: Option<(i32, i32)>) -> Self {
        self.hover = mouse.and_then(|mouse| self.target(mouse));
        self
    }

    pub fn click(&self, mouse: (i32, i32)) -> Option<Click> {
        match (self.target(mouse)?, &self.view) {
            (Target::Row(index), View::List(list)) => {
                Some(Click::Choose(list.get(index)?.archetype.clone()))
            }
            (Target::Back, View::Chosen(..)) => Some(Click::Back),
            _ => None,
        }
    }

    fn list_top(&self) -> f32 {
        TOP + if self.lobby_known { 0.0 } else { NOTE }
    }

    fn target(&self, (x, y): (i32, i32)) -> Option<Target> {
        let (x, y) = (x as f32 / self.scale, y as f32 / self.scale);
        match &self.view {
            View::List(list) => {
                let row = (y - self.list_top()) / ROW;
                (row >= 0.0 && row < list.len() as f32).then_some(Target::Row(row as usize))
            }
            View::Chosen(..) if (0.0..TOP).contains(&y) => Some(Target::Back),
            View::Chosen(comp, _) => (0..cards(comp).count())
                .find(|&index| {
                    self.place(comp, index).is_some_and(|(left, top)| {
                        (left..left + CARD).contains(&x) && (top..top + CARD * RATIO).contains(&y)
                    })
                })
                .map(Target::Card),
        }
    }

    pub fn draw(&self, painter: &Painter) -> Result<Bitmap> {
        match &self.view {
            View::List(list) => self.draw_list(painter, list),
            View::Chosen(comp, pictures) => self.draw_chosen(painter, comp, pictures),
        }
    }

    fn px(&self, units: f32) -> f32 {
        units * self.scale
    }

    fn text(&self, text: impl Into<String>, size: f32, weight: i32, color: Color) -> Text {
        Text {
            text: text.into(),
            size: self.px(size),
            weight,
            color,
        }
    }

    fn accent(&self) -> Color {
        let [r, g, b] = self.accent;
        [r, g, b, 1.0]
    }

    fn paint(
        &self,
        painter: &Painter,
        height: f32,
        content: impl FnOnce(&Painter) -> Result<()>,
    ) -> Result<Bitmap> {
        let bitmap = Bitmap::new(self.px(WIDTH).ceil() as i32, self.px(height).ceil() as i32)?;
        painter.paint(&bitmap, |painter| {
            painter.panel(
                Rect {
                    x: 0,
                    y: 0,
                    width: bitmap.width,
                    height: bitmap.height,
                },
                self.px(8.0),
            )?;
            content(painter)
        })?;
        Ok(bitmap)
    }

    fn draw_list(&self, painter: &Painter, list: &[Comp]) -> Result<Bitmap> {
        let px = |units: f32| self.px(units);
        let (left, right) = (px(MARGIN), px(WIDTH - MARGIN));
        let height = self.list_top() + ROW * list.len() as f32 + FOOTER;
        self.paint(painter, height, |painter| {
            let title = self.text("Comps", 14.0, 700, self.accent());
            painter.text(&title, left, 0.0, px(TOP))?;
            let place = self.text("avg. place", 11.0, 400, MUTED);
            let x = right - painter.measure(&place)?;
            painter.text(&place, x, 0.0, px(TOP))?;
            if !self.lobby_known {
                let note = self.text("Lobby types not known yet", 11.0, 400, MUTED);
                painter.text(&note, left, px(TOP - 4.0), px(TOP - 4.0 + NOTE))?;
            }
            for (index, comp) in list.iter().enumerate() {
                let top = px(self.list_top() + ROW * index as f32);
                let bottom = top + px(ROW);
                if self.hover == Some(Target::Row(index)) {
                    let row = [px(4.0), top, px(WIDTH - 4.0), bottom];
                    painter.round(row, px(5.0), HOVER)?;
                }
                let average = self.text(format!("{:.2}", comp.average), 14.0, 700, TEXT);
                let x = right - painter.measure(&average)?;
                painter.text(&average, x, top, bottom)?;
                let name = self.text(comp.name.as_str(), 13.0, 400, TEXT);
                let name = painter.fit(name, x - left - px(8.0))?;
                painter.text(&name, left, top, bottom)?;
            }
            let hint = if self.duos {
                "Solo statistics. Click for the cards"
            } else {
                "Click a comp to see its cards"
            };
            let hint = self.text(hint, 11.0, 400, MUTED);
            painter.text(&hint, left, px(height - FOOTER), px(height - 2.0))
        })
    }

    fn draw_chosen(
        &self,
        painter: &Painter,
        comp: &Comp,
        pictures: &[Option<Arc<Art>>],
    ) -> Result<Bitmap> {
        let px = |units: f32| self.px(units);
        let (left, right) = (px(MARGIN), px(WIDTH - MARGIN));
        let placed: Vec<_> = cards(comp)
            .enumerate()
            .map_while(|(index, card)| Some((index, card, self.place(comp, index)?)))
            .collect();
        let bottom = placed
            .last()
            .map_or(CARDS, |(.., (_, top))| top + CARD * RATIO);
        let height = bottom + FOOTER;
        self.paint(painter, height, |painter| {
            if self.hover == Some(Target::Back) {
                let area = [px(4.0), px(4.0), px(WIDTH - 4.0), px(TOP - 2.0)];
                painter.round(area, px(5.0), HOVER)?;
            }
            let back = self.text("‹  All comps", 12.0, 600, self.accent());
            painter.text(&back, left, px(2.0), px(TOP - 2.0))?;
            let name = self.text(comp.name.as_str(), 15.0, 700, TEXT);
            let name = painter.fit(name, right - left)?;
            painter.text(&name, left, px(TOP), px(TOP + 21.0))?;
            let numbers = format!(
                "{:.2} average, {:.0}% top 4, {} games",
                comp.average,
                comp.top_four * 100.0,
                short(comp.games)
            );
            let numbers = painter.fit(self.text(numbers, 11.0, 400, MUTED), right - left)?;
            painter.text(&numbers, left, px(TOP + 21.0), px(TOP + 37.0))?;

            for &(index, card, (x, top)) in &placed {
                let section = match index {
                    _ if index == comp.core.len() => Some("Often added"),
                    0 => Some("Core cards"),
                    _ => None,
                };
                if let Some(section) = section {
                    let label = self.text(section, 11.0, 700, self.accent());
                    painter.text(&label, left, px(top - SECTION), px(top - 3.0))?;
                }
                let (x, y) = (px(x).round(), px(top).round());
                if let Some(Some(art)) = pictures.get(index) {
                    painter.picture(art, x, y)?;
                } else {
                    // Until the picture is there, and when it cannot be downloaded.
                    let (right, bottom) = (x + px(CARD), y + px(CARD * RATIO));
                    painter.round([x, y, right, bottom], px(6.0), BORDER)?;
                    let inset = px(8.0);
                    let area = [x + inset, y + inset, right - inset, bottom - inset];
                    let name = self.text(card.name.as_str(), 12.0, 600, TEXT);
                    painter.paragraph(&name, area)?;
                }
            }
            let credit = if self.duos {
                "Statistics from Solo: Firestone"
            } else {
                "Statistics: Firestone"
            };
            let credit = self.text(credit, 10.0, 400, MUTED);
            painter.text(&credit, left, px(height - 21.0), px(height - 4.0))
        })
    }
}

fn cards(comp: &Comp) -> impl Iterator<Item = &CompCard> {
    comp.core.iter().chain(&comp.addons)
}

/// The large card beside the panel.
#[derive(Debug, Clone, PartialEq)]
pub struct Large {
    name: String,
    tier: Option<u8>,
    text: String,
    picture: Option<Arc<Art>>,
    scale: f32,
}

impl Large {
    /// Of the picture.
    pub const WIDTH: f32 = 290.0;

    pub fn new(card: &Card, picture: Option<Arc<Art>>, scale: f32) -> Self {
        Self {
            name: card.name.clone(),
            tier: card.tier,
            text: card.text.clone(),
            picture,
            scale,
        }
    }

    pub fn draw(&self, painter: &Painter) -> Result<Bitmap> {
        if let Some(art) = &self.picture {
            let bitmap = Bitmap::new(art.width as i32, art.height as i32)?;
            painter.paint(&bitmap, |painter| painter.picture(art, 0.0, 0.0))?;
            return Ok(bitmap);
        }
        // Without a picture, show what the card says.
        let px = |units: f32| units * self.scale;
        let text = |text: String, size: f32, weight: i32| Text {
            text,
            size: px(size),
            weight,
            color: TEXT,
        };
        let tier = self
            .tier
            .map_or_else(String::new, |tier| format!("  ★ {tier}"));
        let name = text(format!("{}{tier}", self.name), 15.0, 700);
        let body = text(self.text.clone(), 13.0, 400);
        let (margin, right) = (px(12.0), px(Large::WIDTH - 12.0));
        let name_bottom = margin + painter.height(&name, right - margin)?;
        let bottom = name_bottom + painter.height(&body, right - margin)? + 1.0;
        let bitmap = Bitmap::new(
            px(Large::WIDTH).ceil() as i32,
            (bottom + margin).ceil() as i32,
        )?;
        painter.paint(&bitmap, |painter| {
            let area = Rect {
                x: 0,
                y: 0,
                width: bitmap.width,
                height: bitmap.height,
            };
            painter.panel(area, px(8.0))?;
            painter.paragraph(&name, [margin, margin, right, name_bottom + 1.0])?;
            painter.paragraph(&body, [margin, name_bottom, right, bottom + 1.0])
        })?;
        Ok(bitmap)
    }
}
