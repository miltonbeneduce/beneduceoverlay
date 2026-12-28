//! Statistics for the offered heroes, one column per hero.

use crate::canvas::{BORDER, Bitmap, Color, MUTED, Painter, TEXT, Text};
use anyhow::Result;
use bo_core::{
    game::{MatchView, Stage, is_top, places},
    layout::{HERO_PITCH, Rect},
    settings::Settings,
    tribe::Tribe,
};
use bo_data::{
    Bracket,
    cards::base_hero,
    heroes::{Rating, Ratings, Tier},
    store::Data,
};

/// What the panel shows. Redrawing is skipped while this stays equal.
#[derive(Debug, Clone, PartialEq)]
pub struct Heroes {
    /// Name and statistics, from left to right.
    columns: Vec<(String, Option<Rating>)>,
    /// The player's own results with each hero, empty if there are none.
    own: Vec<String>,
    caption: String,
    duos: bool,
    accent: [f32; 3],
    scale: f32,
}

impl Heroes {
    /// `None` means the panel should be hidden. `lobby` is empty while the types are unknown.
    /// `own` gives the player's own games and average place with a hero.
    pub fn new(
        view: &MatchView,
        stage: Stage,
        settings: &Settings,
        data: &Data,
        lobby: &[Tribe],
        own: impl Fn(&str) -> Option<(u32, f64)>,
        scale: f32,
    ) -> Option<Self> {
        if stage != Stage::HeroPick || !settings.panels.heroes || view.offered.is_empty() {
            return None;
        }
        let heroes = data.heroes(view.duos);
        if heroes.is_empty() {
            return None;
        }
        let ratings = Ratings::new(heroes, lobby);
        let columns = view.offered.iter().map(|id| {
            let hero = base_hero(id);
            let name = data.cards.get(hero).map(|card| card.name.clone());
            (name.unwrap_or_default(), ratings.get(hero))
        });
        let own = |id: &String| match own(id) {
            Some((1, place)) => format!("You: {place:.0} in 1 game"),
            Some((games, average)) => format!("You: {average:.2} average in {games} games"),
            None => String::new(),
        };
        Some(Self {
            own: view.offered.iter().map(own).collect(),
            columns: columns.collect(),
            caption: caption(settings, lobby, view.duos),
            duos: view.duos,
            accent: settings.accent_rgb(),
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
        let [r, g, b] = self.accent;
        // One more line if the player has played any of these heroes.
        let extra = if self.own.iter().any(|own| !own.is_empty()) {
            17.0
        } else {
            0.0
        };
        let (pitch, column, height) = (px(HERO_PITCH), px(232.0), px(150.0 + extra));
        let caption = text(self.caption.clone(), 12.0, 400, MUTED);
        let caption_width = painter.measure(&caption)? + px(24.0);
        let width = (pitch * self.columns.len() as f32).max(caption_width);
        let bitmap = Bitmap::new(
            width.ceil() as i32,
            px(150.0 + extra + 6.0 + 24.0).ceil() as i32,
        )?;
        // All heroes share one scale, so their bars can be compared.
        let highest = self
            .columns
            .iter()
            .filter_map(|(_, rating)| rating.as_ref())
            .flat_map(|rating| rating.places)
            .fold(0.01, f64::max);

        painter.paint(&bitmap, |painter| {
            let first = (width - pitch * self.columns.len() as f32 + pitch - column) / 2.0;
            for (index, (name, rating)) in self.columns.iter().enumerate() {
                let left = (first + pitch * index as f32).round();
                let (inner, right) = (left + px(12.0), left + column - px(12.0));
                painter.panel(
                    Rect {
                        x: left as i32,
                        y: 0,
                        width: column as i32,
                        height: height as i32,
                    },
                    px(8.0),
                )?;
                let name = painter.fit(text(name.clone(), 13.0, 600, TEXT), right - inner)?;
                painter.text(&name, inner, px(8.0), px(26.0))?;
                if let Some(own) = self.own.get(index).filter(|own| !own.is_empty()) {
                    let own = text(own.clone(), 12.0, 600, [r, g, b, 1.0]);
                    painter.text(&own, inner, px(144.0), px(162.0))?;
                }
                let Some(rating) = rating else {
                    let none = text("No statistics yet".into(), 13.0, 400, MUTED);
                    painter.text(&none, inner, px(32.0), px(62.0))?;
                    continue;
                };

                let (letter, strength) = match rating.tier {
                    Tier::S => ("S", 1.0),
                    Tier::A => ("A", 0.75),
                    Tier::B => ("B", 0.45),
                    Tier::C => ("C", 0.25),
                    Tier::D => ("D", 0.10),
                };
                let badge = [inner, px(33.0), inner + px(30.0), px(63.0)];
                painter.round(badge, px(6.0), [r, g, b, strength])?;
                let ink = if strength > 0.5 {
                    [0.075, 0.082, 0.094, 1.0]
                } else {
                    TEXT
                };
                let letter = text(letter.into(), 18.0, 700, ink);
                painter.centered(&letter, inner + px(15.0), px(33.0), px(63.0))?;

                let average = text(format!("{:.2}", rating.average), 24.0, 700, TEXT);
                let x = inner + px(40.0);
                painter.text(&average, x, px(32.0), px(64.0))?;
                let x = x + painter.measure(&average)? + px(10.0);
                let picked = format!("picked {:.0}%", rating.pick_rate * 100.0);
                painter.text(&text(picked, 12.0, 400, MUTED), x, px(32.0), px(48.0))?;
                let games = format!("{} games", short(rating.games));
                painter.text(&text(games, 12.0, 400, MUTED), x, px(48.0), px(64.0))?;

                let (top, base) = (px(74.0), px(124.0).round());
                painter.fill(inner, base, right, base + px(1.0).max(1.0), BORDER)?;
                let count = places(self.duos);
                let slot = (right - inner) / f32::from(count);
                for (place, share) in (0..count).zip(rating.places) {
                    let middle = inner + slot * (f32::from(place) + 0.5);
                    let bar = (base - top) * (share / highest) as f32;
                    // The top half counts as a win.
                    let color = if is_top(place + 1, self.duos) {
                        [r, g, b, 1.0]
                    } else {
                        MUTED
                    };
                    let half = px(8.0);
                    let radius = px(3.0).min(bar / 2.0);
                    let area = [middle - half, base - bar, middle + half, base];
                    painter.round(area, radius, color)?;
                    // Square at the bottom, where the bar stands on the line.
                    painter.fill(area[0], base - bar / 2.0, area[2], base, color)?;
                    let label = text((place + 1).to_string(), 11.0, 400, MUTED);
                    painter.centered(&label, middle, px(127.0), px(143.0))?;
                }
            }
            let left = ((width - caption_width) / 2.0).round();
            painter.panel(
                Rect {
                    x: left as i32,
                    y: px(156.0 + extra) as i32,
                    width: caption_width as i32,
                    height: px(24.0) as i32,
                },
                px(6.0),
            )?;
            painter.text(
                &caption,
                left + px(12.0),
                px(156.0 + extra),
                px(180.0 + extra),
            )
        })?;
        Ok(bitmap)
    }
}

fn caption(settings: &Settings, lobby: &[Tribe], duos: bool) -> String {
    let adjusted = if lobby.is_empty() {
        "average of all lobbies".to_owned()
    } else {
        format!("adjusted for {}", names(lobby))
    };
    let players = Bracket::valid(settings.bracket).label();
    let mode = if duos { "Duos: " } else { "" };
    format!("{mode}{players}, {adjusted}. Statistics: Firestone")
}

pub fn names(tribes: &[Tribe]) -> String {
    let names: Vec<_> = tribes.iter().map(|tribe| tribe.name()).collect();
    names.join(", ")
}

/// `852`, `4.6k`, `59k`
pub fn short(count: u32) -> String {
    match count {
        0..1_000 => count.to_string(),
        1_000..9_950 => format!("{:.1}k", f64::from(count) / 1_000.0),
        _ => format!("{:.0}k", f64::from(count) / 1_000.0),
    }
}
