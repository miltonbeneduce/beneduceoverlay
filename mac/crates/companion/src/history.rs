//! All matches together: numbers, rating graph and averages.

use crate::{
    Shared,
    chart::{self, Point},
    theme::{self, MUTED, TEXT, muted, sign, strong},
};
use bo_core::game::is_top;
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

    fn of<'a, 'b>(self, games: &'b [&'a Game]) -> &'b [&'a Game] {
        let most = match self {
            Self::Last20 => 20,
            Self::Last100 => 100,
            Self::All => usize::MAX,
        };
        &games[..games.len().min(most)]
    }
}

/// What the page shows.
#[derive(Default)]
pub struct History {
    range: Range,
    /// Solo or Duos. `None` follows the newest match.
    duos: Option<bool>,
}

/// One row of a table: name, matches and average place.
#[derive(Debug, PartialEq)]
struct Row {
    name: String,
    games: usize,
    place: f32,
    /// Share of matches in the top half.
    top: f32,
}

/// Most played first.
fn averages(games: &[&Game], name: impl Fn(&Game) -> Option<String>) -> Vec<Row> {
    let mut rows: Vec<Row> = Vec::new();
    for game in games {
        let Some(name) = name(game) else { continue };
        let (place, top) = (
            f32::from(game.place),
            f32::from(u8::from(is_top(game.place, game.duos))),
        );
        // Both numbers are sums until the end.
        if let Some(row) = rows.iter_mut().find(|row| row.name == name) {
            row.games += 1;
            row.place += place;
            row.top += top;
        } else {
            rows.push(Row {
                name,
                games: 1,
                place,
                top,
            });
        }
    }
    for row in &mut rows {
        row.place /= row.games as f32;
        row.top /= row.games as f32;
    }
    rows.sort_by(|a, b| {
        let by_games = b.games.cmp(&a.games);
        by_games.then(a.place.total_cmp(&b.place))
    });
    rows
}

/// The rating after every match that has one, oldest first.
fn ratings(games: &[&Game], shared: &Shared) -> Vec<Point> {
    let point = |game: &&Game| {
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

impl History {
    /// Solo and Duos have ratings and places of their own, so they are never mixed.
    fn games<'a>(&self, shared: &'a Shared) -> (bool, Vec<&'a Game>) {
        let newest = shared.games.first().is_some_and(|game| game.duos);
        let duos = self.duos.filter(|_| shared.both_modes()).unwrap_or(newest);
        let games = shared.games.iter().filter(|game| game.duos == duos);
        (duos, games.collect())
    }

    pub fn show(&mut self, ui: &mut Ui, shared: &Shared, accent: Color32) {
        let (duos, games) = self.games(shared);
        ui.horizontal(|ui| {
            for (choice, name) in Range::ALL {
                ui.selectable_value(&mut self.range, choice, name);
            }
            if shared.both_modes() {
                ui.add_space(16.0);
                for (choice, name) in [(false, "Solo"), (true, "Duos")] {
                    if ui.selectable_label(duos == choice, name).clicked() {
                        self.duos = Some(choice);
                    }
                }
            }
        });
        let games = self.range.of(&games);
        if games.is_empty() {
            ui.add_space(20.0);
            ui.label("No matches yet. They appear here after your next one.");
            return;
        }
        ui.add_space(4.0);
        egui::ScrollArea::vertical().show(ui, |ui| page(ui, games, duos, shared, accent));
    }
}

fn top_name(duos: bool) -> &'static str {
    if duos { "Top two" } else { "Top four" }
}

fn page(ui: &mut Ui, games: &[&Game], duos: bool, shared: &Shared, accent: Color32) {
    tiles(ui, games, duos);
    ui.add_space(6.0);
    theme::card().show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.label(strong("Rating after each match", 14.0));
        let points = ratings(games, shared);
        if points.len() < 2 {
            ui.label(muted(format!(
                "The graph starts after two matches with a known rating. For that, the overlay \
                     must be allowed to read it ({}).",
                crate::os::MENU
            )));
        } else {
            chart::line(ui, &points, 220.0, accent);
        }
    });
    ui.add_space(6.0);
    ui.columns(2, |columns| {
        let heroes = averages(games, |game| Some(shared.hero(base_hero(&game.hero))));
        table(&mut columns[0], "Heroes", &heroes, duos);
        let comps = averages(games, |game| game.comp.as_deref().map(display_name));
        table(&mut columns[1], "Comps", &comps, duos);
    });
}

fn tiles(ui: &mut Ui, games: &[&Game], duos: bool) {
    let count = games.len() as f32;
    let share = |test: &dyn Fn(u8) -> bool| {
        let hits = games.iter().filter(|game| test(game.place)).count();
        format!("{:.0}%", hits as f32 / count * 100.0)
    };
    let average = games.iter().map(|game| f32::from(game.place)).sum::<f32>() / count;
    let luck = Luck::total(games.iter().filter_map(|game| game.luck));
    let changes: Vec<i32> = games
        .iter()
        .filter_map(|game| game.rating_change())
        .collect();
    let mut tiles = vec![
        ("Matches", games.len().to_string(), TEXT),
        ("Average place", format!("{average:.2}"), TEXT),
        (top_name(duos), share(&|place| is_top(place, duos)), TEXT),
        ("First places", share(&|place| place == 1), TEXT),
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

fn table(ui: &mut Ui, title: &str, rows: &[Row], duos: bool) {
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
                for head in ["", "Matches", "Average", top_name(duos)] {
                    ui.label(muted(head));
                }
                ui.end_row();
                for row in rows {
                    ui.label(row.name.as_str());
                    ui.label(row.games.to_string());
                    ui.label(strong(format!("{:.2}", row.place), 14.0));
                    let top = format!("{:.0}%", row.top * 100.0);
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
        let games: Vec<_> = games.iter().collect();
        let rows = averages(&games, |game| (game.hero != "C").then(|| game.hero.clone()));
        assert_eq!(rows.len(), 2);
        assert_eq!((rows[0].name.as_str(), rows[0].games), ("A", 2));
        assert_eq!((rows[0].place, rows[0].top), (3.5, 0.5));
    }

    #[test]
    fn the_graph_runs_from_old_to_new() {
        let mut games = [game("A", 1), game("B", 8), game("C", 5)];
        games[0].rating = Some(4500);
        games[0].rating_after = Some(4560);
        games[2].rating = Some(4520);
        let games: Vec<_> = games.iter().collect();
        let points = ratings(&games, &Shared::default());
        let values: Vec<_> = points.iter().map(|point| point.value).collect();
        assert_eq!(values, [4520, 4560]);
        assert_eq!(points[1].note[0], "4560 MMR (+60)");
        assert_eq!(Range::Last20.of(&games).len(), 3);
    }

    #[test]
    fn solo_and_duos_are_never_mixed() {
        let mut games = vec![game("A", 3), game("A", 3), game("A", 2)];
        games[0].duos = true;
        let shared = Shared {
            games,
            ..Default::default()
        };
        let mut history = History::default();
        let (duos, shown) = history.games(&shared);
        assert_eq!((duos, shown.len()), (true, 1), "the newest match was Duos");
        // Third of four teams is no win, third of eight players is.
        assert_eq!(averages(&shown, |_| Some("A".into()))[0].top, 0.0);
        history.duos = Some(false);
        let (duos, shown) = history.games(&shared);
        assert_eq!((duos, shown.len()), (false, 2));
        assert_eq!(averages(&shown, |_| Some("A".into()))[0].top, 1.0);
    }
}
