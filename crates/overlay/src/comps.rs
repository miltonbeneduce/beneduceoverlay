//! The comps that are possible in this lobby, and the cards of the one the player chose.

use crate::{
    canvas::{Art, BORDER, Bitmap, Color, MUTED, Painter, TEXT, Text},
    heroes::short,
};
use anyhow::Result;
use bo_core::{game::Stage, layout::Rect, settings::Settings, tribe::Tribe};
use bo_data::{
    Bracket,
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
const PICTURE: f32 = 54.0;
const SECTION: f32 = 22.0;
/// Where the cards of a chosen comp start.
const CARDS: f32 = 76.0;

const CARD_TEXT: Color = [0.80, 0.81, 0.82, 1.0];
const HOVER: Color = [1.0, 1.0, 1.0, 0.09];

/// Something that can be clicked.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Target {
    Row(usize),
    Back,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Click {
    Choose(String),
    Back,
}

#[derive(Debug, Clone, PartialEq)]
enum View {
    List(Vec<Comp>),
    /// The pictures belong to the core cards, followed by the others.
    Chosen(Comp, Vec<Option<Arc<Art>>>),
}

/// What the panel shows. Redrawing is skipped while this stays equal.
#[derive(Debug, Clone, PartialEq)]
pub struct Comps {
    view: View,
    lobby_known: bool,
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
            hover: None,
            accent: settings.accent_rgb(),
            scale,
            room,
        })
    }

    /// Shows only the comp named `chosen`, if this lobby has it. `pictures` gets the card ids and
    /// the size in pixels.
    pub fn choose(
        mut self,
        chosen: Option<&str>,
        pictures: impl FnOnce(&[&str], u32) -> Vec<Option<Arc<Art>>>,
    ) -> Self {
        let size = (PICTURE * self.scale).round() as u32;
        if let View::List(list) = &mut self.view
            && let Some(index) = list
                .iter()
                .position(|comp| Some(comp.archetype.as_str()) == chosen)
        {
            let comp = list.swap_remove(index);
            let ids: Vec<&str> = cards(&comp).map(|card| card.id.as_str()).collect();
            let pictures = pictures(&ids, size);
            self.view = View::Chosen(comp, pictures);
        } else {
            pictures(&[], size);
        }
        self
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

    fn target(&self, (_, y): (i32, i32)) -> Option<Target> {
        let y = y as f32 / self.scale;
        match &self.view {
            View::List(list) => {
                let row = (y - self.list_top()) / ROW;
                (row >= 0.0 && row < list.len() as f32).then_some(Target::Row(row as usize))
            }
            View::Chosen(..) => (0.0..TOP).contains(&y).then_some(Target::Back),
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
            let hint = self.text("Click a comp to see its cards", 11.0, 400, MUTED);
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
        let column = px(MARGIN + PICTURE + 8.0);

        // Text length decides how high each card is. Cards that do not fit are left out, least
        // important first.
        let mut rows = Vec::new();
        let mut y = CARDS;
        for (index, card) in cards(comp).enumerate() {
            let section = match index {
                0 if !comp.core.is_empty() => Some("Core cards"),
                _ if index == comp.core.len() => Some("Often added"),
                _ => None,
            };
            let top = y + if section.is_some() { SECTION } else { 0.0 };
            let text = self.text(card.text.as_str(), 11.0, 400, CARD_TEXT);
            let name = self.text(card.name.as_str(), 12.5, 600, TEXT);
            let name_height = painter.height(&name, right - column)?;
            let text_height = painter.height(&text, right - column)?;
            let height = PICTURE.max((name_height + text_height) / self.scale + 1.0);
            if px(top + height + FOOTER) > self.room as f32 && !rows.is_empty() {
                break;
            }
            rows.push((section, top, name, name_height, text, height, card.tier));
            y = top + height + 9.0;
        }

        let height = y + FOOTER - 5.0;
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

            for (index, (section, top, name, name_height, text, height, tier)) in
                rows.iter().enumerate()
            {
                if let Some(section) = section {
                    let label = self.text(*section, 11.0, 700, self.accent());
                    painter.text(&label, left, px(top - SECTION), px(top - 4.0))?;
                }
                let (x, y, size) = (left.round(), px(*top).round(), px(PICTURE).round());
                match pictures.get(index) {
                    Some(Some(art)) => painter.picture(art, x, y)?,
                    _ => painter.fill(x, y, x + size, y + size, BORDER)?,
                }
                if let Some(tier) = tier {
                    // Tavern tier on the corner of the picture.
                    let badge = [x, y + size - px(17.0), x + px(28.0), y + size];
                    painter.fill(
                        badge[0],
                        badge[1],
                        badge[2],
                        badge[3],
                        [0.05, 0.05, 0.06, 0.85],
                    )?;
                    let tier = self.text(format!("★ {tier}"), 11.0, 700, self.accent());
                    painter.centered(&tier, x + px(14.0), badge[1], badge[3])?;
                }
                painter.paragraph(
                    name,
                    [column, px(*top), right, px(*top) + name_height + 1.0],
                )?;
                let text_top = px(*top) + name_height;
                let bottom = px(top + height) + px(4.0);
                painter.paragraph(text, [column, text_top, right, bottom])?;
            }
            let credit = self.text("Statistics: Firestone", 10.0, 400, MUTED);
            painter.text(&credit, left, px(height - 21.0), px(height - 4.0))
        })
    }
}

fn cards(comp: &Comp) -> impl Iterator<Item = &CompCard> {
    comp.core.iter().chain(&comp.addons)
}
