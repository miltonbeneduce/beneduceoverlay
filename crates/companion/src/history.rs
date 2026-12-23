//! All matches together: numbers, rating graph and averages.

use crate::{
    Shared,
    chart::{self, Point},
    theme::{self, MUTED, TEXT, muted, sign, strong},
};
use bo_data::{cards::base_hero, comps::display_name, odds::Luck};
use bo_store::Game;
use eframe::egui::{self, Color32, RichText, Ui};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Range {
    Last20,
    Last100,
    #[default]
    All,
}

impl Range {
    const ALL: [(Self, &'static str); 3] = [
        (Self::All, "All matches"),
        (Self::Last100, "Last 100"),
        (Self::Last20, "Last 20"),
    ];

    fn of(self, games: &[Game]) -> &[Game] {
        let most = match self {
            Self::Last20 => 20,
            Self::Last100 => 100,
            Self::All => usize::MAX,
        };
        &games[..games.len().min(most)]
    }
}

/// One row of a table: name, matches and average place.
#[derive(Debug, PartialEq)]
struct Row {
    name: String,
    games: usize,
    place: f32,
    top_four: f32,
}

/// Most played first.
fn averages(games: &[Game], name: impl Fn(&Game) -> Option<String>) -> Vec<Row> {
    let mut rows: Vec<Row> = Vec::new();
    for game in games {
        let Some(name) = name(game) else { continue };
        let (place, top) = (f32::from(game.place), f32::from(u8::from(game.place <= 4)));
        // Both numbers are sums until the end.
        if let Some(row) = rows.iter_mut().find(|row| row.name == name) {
            row.games += 1;
            row.place += place;
            row.top_four += top;
        } else {
            rows.push(Row {
                name,
                games: 1,
                place,
                top_four: top,
            });
        }
    }
    for row in &mut rows {
        row.place /= row.games as f32;
        row.top_four /= row.games as f32;
    }
    rows.sort_by(|a, b| {
        let by_games = b.games.cmp(&a.games);
        by_games.then(a.place.total_cmp(&b.place))
    });
    rows
}

/// The rating after every match that has one, oldest first.
fn ratings(games: &[Game], shared: &Shared) -> Vec<Point> {
    let point = |game: &Game| {
        let value = game.rating_after.or(game.rating)?;
        let change = game
            .rating_change()
            .map_or_else(String::new, |change| format!(" ({change:+})"));
        Some(Point {
            value,
            note: vec![
                format!("{value} MMR{change}"),
                format!("{}. place with {}", game.place, shared.hero(&game.hero)),
                game.ended.chars().take(16).collect(),
            ],
        })
    };
    games.iter().rev().filter_map(point).collect()
}

pub fn show(ui: &mut Ui, shared: &Shared, range: &mut Range, accent: Color32) {
    ui.horizontal(|ui| {
        for (choice, name) in Range::ALL {
            ui.selectable_value(range, choice, name);
        }
    });
    let games = range.of(&shared.games);
    if games.is_empty() {
        ui.add_space(20.0);
        ui.label("No matches yet. They appear here after your next one.");
        return;
    }
    ui.add_space(4.0);
    egui::ScrollArea::vertical().show(ui, |ui| {
        tiles(ui, games);
        ui.add_space(6.0);
        theme::card().show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(strong("Rating after each match", 14.0));
            let points = ratings(games, shared);
            if points.len() < 2 {
                ui.label(muted(
                    "The graph starts after two matches with a known rating. For that, the overlay \
                     must be allowed to read it (tray menu).",
                ));
            } else {
                chart::line(ui, &points, 220.0, accent);
            }
        });
        ui.add_space(6.0);
        ui.columns(2, |columns| {
            let heroes = averages(games, |game| Some(shared.hero(base_hero(&game.hero))));
            table(&mut columns[0], "Heroes", &heroes);
            let comps = averages(games, |game| game.comp.as_deref().map(display_name));
            table(&mut columns[1], "Comps", &comps);
        });
    });
}

fn tiles(ui: &mut Ui, games: &[Game]) {
    let count = games.len() as f32;
    let share = |test: fn(u8) -> bool| {
        let hits = games.iter().filter(|game| test(game.place)).count();
        format!("{:.0}%", hits as f32 / count * 100.0)
    };
    let average = games.iter().map(|game| f32::from(game.place)).sum::<f32>() / count;
    let luck = Luck::total(games.iter().filter_map(|game| game.luck));
    let changes: Vec<i32> = games.iter().filter_map(Game::rating_change).collect();
    let mut tiles = vec![
        ("Matches", games.len().to_string(), TEXT),
        ("Average place", format!("{average:.2}"), TEXT),
        ("Top four", share(|place| place <= 4), TEXT),
        ("First places", share(|place| place == 1), TEXT),
    ];
    if let Some(luck) = &luck {
        tiles.push(("Luck in fights", luck.name().into(), theme::luck(luck)));
    }
    if !changes.is_empty() {
        let sum: i32 = changes.iter().sum();
        tiles.push(("Rating change", format!("{sum:+}"), sign(sum as f32)));
    }
    ui.columns(tiles.len(), |columns| {
        for (ui, (name, value, color)) in columns.iter_mut().zip(tiles) {
            let tile = theme::card().show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.label(muted(name));
                ui.label(strong(value, 22.0).color(color));
                // Every tile gets this line, so all have the same height.
                let detail = luck.filter(|_| name == "Luck in fights");
                ui.label(muted(detail.map_or(" ".into(), |luck| luck.detail())));
            });
            if name == "Luck in fights" {
                tile.response.on_hover_text(theme::LUCK);
            }
        }
    });
}

fn table(ui: &mut Ui, title: &str, rows: &[Row]) {
    theme::card().show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.label(strong(title, 14.0));
        if rows.is_empty() {
            ui.label(muted("No match ended with a board that fits a known comp."));
            return;
        }
        egui::Grid::new(title)
            .num_columns(4)
            .striped(false)
            .spacing([18.0, 6.0])
            .show(ui, |ui| {
                for head in ["", "Matches", "Average", "Top four"] {
                    ui.label(muted(head));
                }
                ui.end_row();
                for row in rows {
                    ui.label(row.name.as_str());
                    ui.label(row.games.to_string());
                    ui.label(strong(format!("{:.2}", row.place), 14.0));
                    let top = format!("{:.0}%", row.top_four * 100.0);
                    ui.label(RichText::new(top).color(MUTED));
                    ui.end_row();
                }
            });
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::game;

    #[test]
    fn averages_are_per_name() {
        let games = [game("A", 1), game("B", 8), game("A", 6), game("C", 2)];
        let rows = averages(&games, |game| (game.hero != "C").then(|| game.hero.clone()));
        assert_eq!(rows.len(), 2);
        assert_eq!((rows[0].name.as_str(), rows[0].games), ("A", 2));
        assert_eq!((rows[0].place, rows[0].top_four), (3.5, 0.5));
    }

    #[test]
    fn the_graph_runs_from_old_to_new() {
        let mut games = [game("A", 1), game("B", 8), game("C", 5)];
        games[0].rating = Some(4500);
        games[0].rating_after = Some(4560);
        games[2].rating = Some(4520);
        let points = ratings(&games, &Shared::default());
        let values: Vec<_> = points.iter().map(|point| point.value).collect();
        assert_eq!(values, [4520, 4560]);
        assert_eq!(points[1].note[0], "4560 MMR (+60)");
        assert_eq!(Range::Last20.of(&games).len(), 3);
    }
}
