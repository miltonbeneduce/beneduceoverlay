//! The player's own side: large minion stats, collected buffs, and deity with timewarps.

use crate::{
    canvas::{Bitmap, Color, MUTED, Painter, TEXT, Text},
    odds::whole,
};
use anyhow::Result;
use bo_core::{
    game::{MatchView, Stage},
    layout,
    settings::Settings,
    table::{Buff, next_timewarp},
};
use bo_data::cards::Cards;

const HEALTH: Color = [0.95, 0.55, 0.50, 1.0];

fn text(text: impl Into<String>, size: f32, weight: i32, color: Color) -> Text {
    Text {
        text: text.into(),
        size,
        weight,
        color,
    }
}

/// Attack and health of every minion, in the order of the board.
#[derive(Debug, Clone, PartialEq)]
pub struct Stats {
    minions: Vec<(i32, i32)>,
    accent: [f32; 3],
    /// Follows the size of the board, not the user's scale.
    board: f32,
}

impl Stats {
    pub fn new(view: &MatchView, stage: Stage, settings: &Settings, board: f32) -> Option<Self> {
        let minions = &view.table.board;
        // During a fight the log is ahead of the screen, so this would give the result away.
        if stage != Stage::Shop || !settings.panels.minion_stats || minions.is_empty() {
            return None;
        }
        Some(Self {
            minions: minions.iter().map(|m| (m.attack, m.health)).collect(),
            accent: settings.accent_rgb(),
            board,
        })
    }

    pub fn draw(&self, painter: &Painter) -> Result<Bitmap> {
        let px = |units: f32| units * self.board;
        let pitch = layout::MINION_PITCH;
        let [r, g, b] = self.accent;
        let width = px(pitch) * self.minions.len() as f32;
        let bitmap = Bitmap::new(width.ceil() as i32, px(26.0).ceil() as i32)?;
        painter.paint(&bitmap, |painter| {
            for (index, (attack, health)) in self.minions.iter().enumerate() {
                let digits = attack.to_string().len() + health.to_string().len();
                // Shrinks only for really large numbers.
                let size = px((190.0 / digits as f32).min(20.0));
                let parts = [
                    text(attack.to_string(), size, 700, [r, g, b, 1.0]),
                    text("/", size, 400, MUTED),
                    text(health.to_string(), size, 700, HEALTH),
                ];
                let widths = parts
                    .iter()
                    .map(|part| painter.measure(part))
                    .collect::<Result<Vec<_>>>()?;
                let gap = px(3.0);
                let total = widths.iter().sum::<f32>() + 2.0 * gap;
                let middle = px(pitch) * (index as f32 + 0.5);
                let mut x = middle - total / 2.0;
                let (left, right) = (x - px(8.0), x + total + px(8.0));
                let area = bo_core::layout::Rect {
                    x: left.floor() as i32,
                    y: 0,
                    width: (right - left).ceil() as i32,
                    height: bitmap.height,
                };
                painter.panel(area, px(7.0))?;
                for (part, width) in parts.iter().zip(widths) {
                    painter.text(part, x, 0.0, px(25.0))?;
                    x += width + gap;
                }
            }
            Ok(())
        })?;
        Ok(bitmap)
    }
}

/// Buffs per column, so the panel stays above the player's hand.
const PER_COLUMN: usize = 6;

#[derive(Debug, Clone, PartialEq)]
pub struct Buffs {
    list: Vec<Buff>,
    scale: f32,
}

impl Buffs {
    pub fn new(view: &MatchView, stage: Stage, settings: &Settings, scale: f32) -> Option<Self> {
        let list = &view.table.buffs;
        (stage == Stage::Shop && settings.panels.buffs && !list.is_empty()).then(|| Self {
            list: list.clone(),
            scale,
        })
    }

    pub fn draw(&self, painter: &Painter) -> Result<Bitmap> {
        let px = |units: f32| units * self.scale;
        // Label, value and width of every column.
        let mut columns = Vec::new();
        for column in self.list.chunks(PER_COLUMN) {
            let mut rows = Vec::new();
            let (mut names, mut values) = (0.0_f32, 0.0_f32);
            for buff in column {
                let name = text(buff.name, px(12.0), 400, MUTED);
                let value = text(buff.value.as_str(), px(14.0), 700, TEXT);
                let width = painter.measure(&value)?;
                names = names.max(painter.measure(&name)?);
                values = values.max(width);
                rows.push((name, value, width));
            }
            columns.push((rows, names + px(12.0) + values));
        }
        let gap = px(20.0);
        let width = columns.iter().map(|(_, width)| width + gap).sum::<f32>() - gap;
        let rows = self.list.len().min(PER_COLUMN) as f32;
        let bitmap = Bitmap::new(
            (width + px(24.0)).ceil() as i32,
            px(rows * 21.0 + 10.0).ceil() as i32,
        )?;
        painter.paint(&bitmap, |painter| {
            painter.panel(whole(&bitmap), px(8.0))?;
            let mut left = px(12.0);
            for (rows, width) in &columns {
                for (index, (name, value, measured)) in rows.iter().enumerate() {
                    let top = px(5.0 + 21.0 * index as f32);
                    let bottom = top + px(21.0);
                    painter.text(name, left, top, bottom)?;
                    painter.text(value, left + width - measured, top, bottom)?;
                }
                left += width + gap;
            }
            Ok(())
        })?;
        Ok(bitmap)
    }
}

/// The player's deity, and when the next Timewarped Tavern opens.
#[derive(Debug, Clone, PartialEq)]
pub struct Season {
    deity: Option<(String, String)>,
    timewarp: Option<u32>,
    accent: [f32; 3],
    scale: f32,
}

impl Season {
    pub fn new(
        view: &MatchView,
        stage: Stage,
        settings: &Settings,
        cards: &Cards,
        scale: f32,
    ) -> Option<Self> {
        if !matches!(stage, Stage::Shop | Stage::Combat) || !settings.panels.deity {
            return None;
        }
        let deity = view.table.deity.map(|deity| {
            let name = cards.by_dbf(deity.dbf).map_or("Deity", |card| &card.name);
            (
                name.to_owned(),
                format!("{}/{}", deity.attack, deity.health),
            )
        });
        let timewarp = view.timewarps.then(|| next_timewarp(view.turn)).flatten();
        (deity.is_some() || timewarp.is_some()).then(|| Self {
            deity,
            timewarp,
            accent: settings.accent_rgb(),
            scale,
        })
    }

    pub fn draw(&self, painter: &Painter) -> Result<Bitmap> {
        let px = |units: f32| units * self.scale;
        let [r, g, b] = self.accent;
        let mut parts = Vec::new();
        if let Some((name, stats)) = &self.deity {
            parts.push(text(name.as_str(), px(12.0), 600, MUTED));
            parts.push(text(stats.as_str(), px(15.0), 700, TEXT));
        }
        if let Some(turns) = self.timewarp {
            let (when, color) = match turns {
                0 => ("this turn".to_owned(), [r, g, b, 1.0]),
                1 => ("next turn".to_owned(), TEXT),
                _ => (format!("in {turns} turns"), TEXT),
            };
            parts.push(text("Timewarp", px(12.0), 600, MUTED));
            parts.push(text(when, px(13.0), 700, color));
        }
        let mut placed = Vec::new();
        let mut x = px(12.0);
        for (index, part) in parts.into_iter().enumerate() {
            // Label and value belong together.
            x += match index {
                0 => 0.0,
                _ if index % 2 == 0 => px(16.0),
                _ => px(6.0),
            };
            let width = painter.measure(&part)?;
            placed.push((x, part));
            x += width;
        }
        let bitmap = Bitmap::new((x + px(12.0)).ceil() as i32, px(30.0).ceil() as i32)?;
        painter.paint(&bitmap, |painter| {
            painter.panel(whole(&bitmap), px(8.0))?;
            for (x, part) in &placed {
                painter.text(part, *x, 0.0, px(30.0))?;
            }
            Ok(())
        })?;
        Ok(bitmap)
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use bo_core::{
        game::SeenMinion,
        table::{Deity, Table},
    };
    use std::sync::Arc;

    pub fn view() -> MatchView {
        let minion = |(attack, health)| SeenMinion {
            card: "X".into(),
            attack,
            health,
            golden: false,
        };
        let buff = |(name, value): (&'static str, &str)| Buff {
            name,
            value: value.into(),
        };
        let board = [(3, 2), (145, 93), (1559, 800), (28_400, 31_250), (12, 640)];
        let buffs = [
            ("Blood Gems", "+4/+4"),
            ("Tavern spells", "+21/+3"),
            ("Shop minions", "+70/+70"),
            ("Shop Elementals", "+9/+9"),
            ("Beetles", "14/12"),
            ("Naga spells", "×6 (2/3)"),
            ("Gold next turn", "+2, +5 if you win"),
            ("Free refreshes", "3"),
        ];
        MatchView {
            stage: Stage::Shop,
            turn: 7,
            timewarps: true,
            table: Arc::new(Table {
                board: board.map(minion).into(),
                buffs: buffs.map(buff).into(),
                deity: Some(Deity {
                    dbf: 130_610,
                    attack: 145,
                    health: 93,
                }),
            }),
            ..Default::default()
        }
    }

    #[test]
    fn follow_stage_and_switches() {
        let (painter, cards) = (Painter::new().unwrap(), Cards::default());
        let (mut view, mut settings) = (view(), Settings::default());
        let stats = Stats::new(&view, Stage::Shop, &settings, 1.0).unwrap();
        let bitmap = stats.draw(&painter).unwrap();
        assert_eq!(bitmap.width, (layout::MINION_PITCH * 5.0).ceil() as i32);
        assert!(Buffs::new(&view, Stage::Shop, &settings, 1.0).is_some());
        // Never while the log is ahead of the screen.
        assert!(Stats::new(&view, Stage::Combat, &settings, 1.0).is_none());
        assert!(Buffs::new(&view, Stage::Combat, &settings, 1.0).is_none());

        let season = |view: &MatchView, settings: &Settings| {
            Season::new(view, Stage::Combat, settings, &cards, 1.0)
        };
        assert_eq!(season(&view, &settings).unwrap().timewarp, Some(2));
        view.turn = 10;
        let shown = season(&view, &settings).unwrap();
        assert_eq!(
            (shown.timewarp, shown.deity.unwrap().0),
            (None, "Deity".into())
        );
        view.table = Arc::default();
        assert!(season(&view, &settings).is_none());
        view.turn = 6;
        assert!(season(&view, &settings).is_some());
        settings.panels.deity = false;
        assert!(season(&view, &settings).is_none());
        settings.panels.minion_stats = false;
        settings.panels.buffs = false;
        let view = super::tests::view();
        assert!(Stats::new(&view, Stage::Shop, &settings, 1.0).is_none());
        assert!(Buffs::new(&view, Stage::Shop, &settings, 1.0).is_none());
    }
}
