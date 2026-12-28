//! One match, turn by turn.

use crate::{
    Shared,
    feedback::Feedback,
    pictures::{LARGE, Pictures, RATIO, SMALL},
    theme::{
        self, BACKGROUND, DOWN, EVEN, LINE, MUTED, TEXT, UP, muted, sign, strong, strong_font,
    },
    trial::Trial,
};
use bo_core::{
    game::{FightId, SeenMinion},
    table::Deity,
    totals::Totals,
    tribe::Tribe,
};
use bo_data::{
    comps::display_name,
    odds::{Odds, percent},
};
use bo_store::{Game, Round};
use eframe::egui::{
    self, Align, Align2, Color32, CornerRadius, Image, Layout, Rect, RichText, Sense, Stroke, Ui,
    pos2, vec2,
};

#[derive(Default)]
pub struct Review {
    /// The open match and its fights.
    open: Option<(i64, Vec<Round>)>,
    turn: usize,
    /// The fight that is shown, to try another order in it. `None` inside if that is impossible.
    trial: Option<(FightId, Option<Trial>)>,
    filter: Filter,
    feedback: Feedback,
}

/// Which matches are listed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
enum Filter {
    #[default]
    All,
    Favorites,
    Solo,
    Duos,
}

impl Filter {
    fn shows(self, game: &Game) -> bool {
        match self {
            Self::All => true,
            Self::Favorites => game.favorite,
            Self::Solo => !game.duos,
            Self::Duos => game.duos,
        }
    }
}

/// How likely the result of this fight was.
fn chance(round: &Round) -> Option<String> {
    let (odds, result) = (round.odds.as_ref()?, round.result?);
    let sure = odds.unsure.is_empty();
    sure.then(|| format!("a {} chance", percent(odds.chance_of(result))))
}

/// Who won, in Duos also the whole round once its last fight is over.
fn result(round: &Round, duos: bool) -> (String, Color32) {
    let color = match round.result {
        Some(1..) => UP,
        Some(0) => TEXT,
        Some(_) => DOWN,
        None => MUTED,
    };
    let word = match round.result {
        Some(1..) => "Won",
        Some(0) => "Tie",
        Some(_) => "Lost",
        None => "Unknown",
    };
    let text = match round.damage {
        None => word.to_owned(),
        Some(0) if duos => format!("{word}  ·  round tied"),
        Some(damage) if duos && damage > 0 => format!("{word}  ·  round won by {damage}"),
        Some(damage) if duos => format!("{word}  ·  round lost by {}", -damage),
        Some(0) => word.to_owned(),
        Some(damage) if damage > 0 => format!("{word}, dealt {damage}"),
        Some(damage) => format!("{word}, took {}", -damage),
    };
    (text, color)
}

/// Whether nobody could step in after this fight. Before that, its damage means nothing.
fn deciding(rounds: &[Round], index: usize) -> bool {
    let now = &rounds[index];
    let mut before = rounds[..index]
        .iter()
        .filter(|old| old.round == now.round)
        .map(|old| (old.partner != now.partner, old.opponent != now.opponent));
    before.clone().any(|(own, _)| own) && before.any(|(_, other)| other)
}

impl Review {
    pub fn show(
        &mut self,
        ui: &mut Ui,
        shared: &mut Shared,
        pictures: &mut Pictures,
        accent: Color32,
    ) {
        if shared.games.is_empty() {
            ui.add_space(20.0);
            ui.label("No matches yet. They appear here after your next one.");
            return;
        }
        if self.open.is_none() {
            self.open(&shared.games[0], shared, pictures);
        }
        // Saved at the end, because the list is in use until then.
        let mut star = None;
        egui::Panel::left("games")
            .resizable(false)
            .exact_size(262.0)
            .frame(egui::Frame::new())
            .show_separator_line(false)
            .show(ui, |ui| {
                self.filters(ui, shared);
                theme::beside_scroll_bar(ui);
                egui::ScrollArea::vertical().show(ui, |ui| {
                    let (mut empty, filter) = (true, self.filter);
                    for game in shared.games.iter().filter(|game| filter.shows(game)) {
                        empty = false;
                        let open = self.open.as_ref().is_some_and(|(id, _)| *id == game.id);
                        let (clicked, starred) = entry(ui, game, shared, open, accent);
                        if clicked && !open {
                            self.open(game, shared, pictures);
                        }
                        if starred {
                            star = Some((game.id, !game.favorite));
                        }
                    }
                    if empty {
                        ui.label(muted("Click the star of a match to keep it here."));
                    }
                });
            });
        let Some((id, rounds)) = &self.open else {
            return;
        };
        let Some(game) = shared.games.iter().find(|game| game.id == *id) else {
            return;
        };
        egui::Panel::left("turns")
            .resizable(false)
            .exact_size(264.0)
            .frame(egui::Frame::new())
            .show_separator_line(false)
            .show(ui, |ui| {
                theme::beside_scroll_bar(ui);
                egui::ScrollArea::vertical().show(ui, |ui| {
                    for (index, round) in rounds.iter().enumerate() {
                        if turn(ui, round, game.duos, shared, index == self.turn) {
                            self.turn = index;
                        }
                    }
                });
            });
        let mut chosen = None;
        egui::CentralPanel::default()
            .frame(egui::Frame::new())
            .show(ui, |ui| {
                egui::ScrollArea::vertical().show(ui, |ui| {
                    if header(ui, game, shared, pictures, accent) {
                        star = Some((game.id, !game.favorite));
                    }
                    ui.add_space(6.0);
                    chosen = self.feedback.show(ui, game, rounds, &shared.data, accent);
                    match rounds.get(self.turn) {
                        Some(round) => {
                            if self.trial.as_ref().is_none_or(|old| old.0 != round.id()) {
                                // Nobody can change the order of their partner.
                                let own = !round.partner;
                                let kept = own.then(|| shared.fight(*id, round.id())).flatten();
                                let trial = kept.and_then(Trial::new);
                                self.trial = Some((round.id(), trial));
                            }
                            let shown = Shown {
                                round,
                                game,
                                last: !game.duos || deciding(rounds, self.turn),
                            };
                            let trial = self.trial.as_mut().and_then(|(_, trial)| trial.as_mut());
                            fight(ui, &shown, trial, shared, pictures, accent);
                        }
                        None => {
                            ui.label("No fights were recorded for this match.");
                        }
                    }
                });
            });
        // The fight behind a sentence that was clicked, in the better order if there is one.
        if let Some(finding) = chosen
            && let Some(turn) = rounds.iter().position(|round| round.id() == finding.fight)
        {
            self.turn = turn;
            let kept = shared
                .fight(*id, finding.fight)
                .filter(|_| !rounds[turn].partner);
            let mut trial = kept.and_then(Trial::new);
            if let (Some(trial), Some(order)) = (&mut trial, &finding.order) {
                trial.arrange(order);
            }
            self.trial = Some((finding.fight, trial));
        }
        if let Some((id, favorite)) = star {
            shared.set_favorite(id, favorite);
        }
    }

    fn filters(&mut self, ui: &mut Ui, shared: &Shared) {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            let modes = [(Filter::Solo, "Solo"), (Filter::Duos, "Duos")];
            let modes = modes.into_iter().filter(|_| shared.both_modes());
            let always = [(Filter::All, "All"), (Filter::Favorites, "Favorites")];
            for (filter, name) in always.into_iter().chain(modes) {
                ui.selectable_value(&mut self.filter, filter, name);
            }
        });
        ui.add_space(4.0);
    }

    fn open(&mut self, game: &Game, shared: &Shared, pictures: &mut Pictures) {
        pictures.clear();
        let rounds = shared.rounds(game.id);
        self.turn = rounds.len().saturating_sub(1);
        self.open = Some((game.id, rounds));
        self.trial = None;
    }
}

/// A row that can be clicked. `draw` gets the inside of it.
fn row(ui: &mut Ui, height: f32, open: bool, draw: impl FnOnce(&mut Ui, Rect)) -> bool {
    let size = vec2(ui.available_width(), height);
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    if open || response.hovered() {
        let fill = if open { LINE } else { theme::CARD };
        ui.painter().rect_filled(rect, CornerRadius::same(6), fill);
    }
    draw(ui, rect.shrink2(vec2(8.0, 4.0)));
    response.clicked()
}

/// One line of text that ends where the space does.
fn fitted(ui: &mut Ui, at: Rect, align: Align, text: RichText) {
    let mut ui = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(at)
            .layout(Layout::left_to_right(Align::Center).with_main_align(align)),
    );
    ui.add(egui::Label::new(text).truncate().selectable(false));
}

/// Whether the match and whether its star was clicked.
fn entry(ui: &mut Ui, game: &Game, shared: &Shared, open: bool, accent: Color32) -> (bool, bool) {
    let mut starred = false;
    let clicked = row(ui, 44.0, open, |ui, area| {
        let badge = Rect::from_min_size(area.left_top() + vec2(0.0, 8.0), vec2(22.0, 20.0));
        let mut inner = ui.new_child(egui::UiBuilder::new().max_rect(badge));
        theme::place(&mut inner, game.place, game.duos, accent);
        let star =
            Rect::from_center_size(pos2(area.right() - 8.0, area.center().y), vec2(18.0, 18.0));
        let id = ui.scope_id().with(("star", game.id));
        starred = theme::star(ui, id, star, game.favorite, accent);
        let mut right = star.left() - 6.0;
        if let Some(change) = game.rating_change() {
            let at = pos2(right, area.center().y);
            let color = sign(change as f32);
            let (align, font) = (Align2::RIGHT_CENTER, strong_font(13.0));
            let text = format!("{change:+}");
            right = ui.painter().text(at, align, text, font, color).left() - 6.0;
        }
        let text = |top: f32| {
            Rect::from_min_max(
                pos2(area.left() + 32.0, area.top() + top),
                pos2(right, area.top() + top + 18.0),
            )
        };
        let name = RichText::new(shared.hero(&game.hero));
        fitted(ui, text(0.0), Align::Min, name);
        let mut when: String = game.ended.chars().take(16).collect();
        if game.duos {
            when.push_str("  ·  Duos");
        }
        fitted(ui, text(18.0), Align::Min, muted(when));
    });
    (clicked, starred)
}

fn turn(ui: &mut Ui, round: &Round, duos: bool, shared: &Shared, open: bool) -> bool {
    row(ui, 52.0, open, |ui, area| {
        let line = |top: f32| {
            Rect::from_min_max(
                pos2(area.left(), area.top() + top),
                pos2(area.right(), area.top() + top + 18.0),
            )
        };
        let opponent = round.opponent.as_deref().map(|hero| shared.hero(hero));
        let side = match (duos, round.partner) {
            (false, _) => "",
            (true, false) => "You vs ",
            (true, true) => "Partner vs ",
        };
        let title = format!(
            "{}  {side}{}",
            round.round,
            opponent.as_deref().unwrap_or("Unknown opponent")
        );
        fitted(ui, line(0.0), Align::Min, RichText::new(title));
        let (text, color) = result(round, duos);
        fitted(
            ui,
            line(17.0),
            Align::Min,
            RichText::new(text).small().color(color),
        );
        if let Some(odds) = &round.odds {
            let at = line(17.0).right_center();
            let text = format!("{:.0}% to win", odds.win * 100.0);
            let font = egui::FontId::proportional(12.0);
            ui.painter()
                .text(at, Align2::RIGHT_CENTER, text, font, MUTED);
            let bar =
                Rect::from_min_size(area.left_top() + vec2(0.0, 38.0), vec2(area.width(), 4.0));
            segments(ui, bar, odds);
        }
    })
}

/// Win, tie and loss as parts of one bar.
fn segments(ui: &Ui, area: Rect, odds: &Odds) {
    let parts = [(odds.win, UP), (odds.tie, EVEN), (odds.loss, DOWN)];
    let mut left = area.left();
    for (share, color) in parts {
        let width = area.width() * share;
        if width > 2.0 {
            let rect =
                Rect::from_min_size(pos2(left, area.top()), vec2(width - 2.0, area.height()));
            ui.painter().rect_filled(rect, CornerRadius::same(2), color);
        }
        left += width;
    }
}

/// Returns `true` if the star was clicked.
fn header(
    ui: &mut Ui,
    game: &Game,
    shared: &Shared,
    pictures: &mut Pictures,
    accent: Color32,
) -> bool {
    let mut starred = false;
    theme::card().show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.horizontal(|ui| {
            theme::place(ui, game.place, game.duos, accent);
            ui.label(strong(shared.hero(&game.hero), 18.0));
            if let Some(comp) = &game.comp {
                ui.label(RichText::new(display_name(comp)).color(MUTED));
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let (area, _) = ui.allocate_exact_size(vec2(22.0, 22.0), Sense::hover());
                let id = ui.scope_id().with("star");
                starred = theme::star(ui, id, area, game.favorite, accent);
                if game.favorite {
                    ui.label(muted("Favorite"));
                }
            });
        });
        let mut facts = vec![format!("{} turns", game.turns)];
        if game.duos {
            let partner = game.partner.as_deref().map(|hero| shared.hero(hero));
            facts.insert(
                0,
                partner.map_or_else(|| "Duos".into(), |hero| format!("Duos with {hero}")),
            );
        }
        if let Some(rating) = game.rating_after.or(game.rating) {
            facts.push(format!("{rating} MMR"));
        }
        let tribes: Vec<_> = game.tribes.iter().map(|tribe| tribe.name()).collect();
        if !tribes.is_empty() {
            facts.push(tribes.join(", "));
        }
        ui.label(muted(facts.join("  ·  ")));
        ui.horizontal(|ui| {
            if let Some(luck) = &game.luck {
                ui.label(muted("Luck"));
                ui.label(strong(luck.name(), 14.0).color(theme::luck(luck)))
                    .on_hover_text(theme::LUCK);
                ui.label(muted(luck.detail()));
                ui.add_space(16.0);
            }
            if let Some(size) = &game.deity {
                deity(ui, size, shared, pictures, accent);
            } else if game.tribes.contains(&Tribe::Aberration) {
                ui.label(muted("Deity: its size was not recorded"));
            }
        });
        if let Some(numbers) = &game.totals {
            totals(ui, numbers, shared);
        }
    });
    starred
}

/// The numbers of the whole match, side by side.
fn totals(ui: &mut Ui, totals: &Totals, shared: &Shared) {
    let name = |card: &str| {
        let card = shared.data.cards.normal(card);
        card.map(|card| card.name.clone())
    };
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().interact_size.y = 18.0;
        ui.spacing_mut().item_spacing.y = 3.0;
        for (name, value) in totals.lines(name) {
            // One piece, so a line never ends between them.
            let mut text = egui::text::LayoutJob::default();
            let part = |font, color| egui::TextFormat::simple(font, color);
            let small = part(egui::FontId::proportional(12.0), MUTED);
            text.append(&format!("{name}  "), 0.0, small);
            text.append(&value, 0.0, part(strong_font(13.0), TEXT));
            ui.add(egui::Label::new(text).extend());
            ui.add_space(8.0);
        }
    });
}

/// The deity as it was at the end of the match. The mouse on it shows its card.
fn deity(ui: &mut Ui, deity: &Deity, shared: &Shared, pictures: &mut Pictures, accent: Color32) {
    let card = shared.data.cards.by_dbf(deity.dbf);
    ui.label(muted("Deity"));
    let size = strong(format!("{}/{}", deity.attack, deity.health), 14.0);
    let size = ui.label(size.color(accent));
    if let Some(card) = card {
        let name = ui.label(muted(card.name.as_str()));
        (size | name).on_hover_ui(|ui| {
            ui.label(strong(card.name.as_str(), 14.0));
            if let Some(texture) = pictures.get(&card.id, LARGE) {
                let size = vec2(210.0, 210.0 * RATIO);
                ui.add(Image::new(&texture).fit_to_exact_size(size));
            } else {
                ui.label(card.text.as_str());
            }
        });
    }
}

/// The open fight.
struct Shown<'a> {
    round: &'a Round,
    game: &'a Game,
    /// Whether nobody could step in afterwards, so its damage counts.
    last: bool,
}

fn fight(
    ui: &mut Ui,
    &Shown { round, game, last }: &Shown,
    mut trial: Option<&mut Trial>,
    shared: &Shared,
    pictures: &mut Pictures,
    accent: Color32,
) {
    theme::card().show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.horizontal(|ui| {
            let mut title = format!("Turn {}", round.round);
            if game.duos {
                title.push_str(&format!(", fight {}", round.part));
            }
            ui.label(strong(title, 16.0));
            let (text, color) = result(round, game.duos);
            ui.label(RichText::new(text).color(color));
            if let Some(chance) = chance(round) {
                ui.label(muted(chance));
            }
        });
        let changed = trial.as_ref().filter(|trial| trial.changed());
        match (changed, &round.odds) {
            (Some(trial), _) => compare(ui, trial, last, shared),
            (None, Some(odds)) => chances(ui, odds, last),
            (None, None) => {
                ui.label(muted("The odds of this fight were not recorded."));
            }
        }
        ui.add_space(8.0);
        let opponent = round.opponent.as_deref().map(|hero| shared.hero(hero));
        let tier = |ui: &mut Ui, tier: Option<u8>| {
            if let Some(tier) = tier {
                ui.label(muted(format!("Tavern tier {tier}")));
            }
        };
        ui.horizontal(|ui| {
            ui.label(strong(opponent.unwrap_or_else(|| "Opponent".into()), 14.0));
            tier(ui, round.opponent_tier);
        });
        board(ui, &round.opposing, false, shared, pictures, accent);
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            let partner = game.partner.as_deref().filter(|_| round.partner);
            let own = match (round.partner, partner) {
                (false, _) => "You".to_owned(),
                (true, Some(hero)) => format!("Your partner, {}", shared.hero(hero)),
                (true, None) => "Your partner".to_owned(),
            };
            ui.label(strong(own, 14.0));
            tier(ui, round.tier);
            ui.with_layout(
                Layout::right_to_left(Align::Center),
                |ui| match &mut trial {
                    Some(trial) if trial.changed() => {
                        if ui.button("Back to your order").clicked() {
                            trial.reset();
                        }
                    }
                    Some(_) => {
                        ui.label(muted("What if? Drag your minions into another order."));
                    }
                    None if round.board.len() > 1 && !round.partner => {
                        ui.label(muted(if round.part > 1 {
                            "Another order can only be tried in the first fight of a turn."
                        } else {
                            "The details of this fight were not kept, so its order is fixed."
                        }));
                    }
                    None => {}
                },
            );
        });
        let Some(trial) = trial else {
            board(ui, &round.board, false, shared, pictures, accent);
            return;
        };
        if let Some((from, to)) = board(ui, &trial.board(), true, shared, pictures, accent) {
            trial.shift(from, to);
        }
    });
}

/// Below this, two results only differ by chance.
const NOISE: f32 = 0.015;

/// The odds with the new order beside those of the order that was played.
fn compare(ui: &mut Ui, trial: &Trial, last: bool, shared: &Shared) {
    let [played, new] = trial.odds(&shared.data, ui.ctx());
    ui.horizontal(|ui| {
        ui.label(strong("With this order", 14.0));
        if let (Some(Ok(played)), Some(Ok(new))) = (&played, &new) {
            let change = new.win - played.win;
            let before = percent(played.win);
            if change.abs() < NOISE {
                ui.label(format!("about the same as yours ({before} to win)"));
            } else {
                let points = format!("{:+.0}%", change * 100.0);
                ui.label(strong(points, 14.0).color(sign(change)));
                ui.label(format!("to win, compared with your {before}"));
            }
        }
    });
    match &new {
        Some(Ok(odds)) => chances(ui, odds, last),
        Some(Err(error)) => {
            ui.label(muted(format!("This fight cannot be simulated: {error}")));
        }
        None => {
            ui.label(muted("Playing it out…"));
        }
    }
}

/// `last` is false if somebody could step in, and then the damage of this fight means nothing.
fn chances(ui: &mut Ui, odds: &Odds, last: bool) {
    let size = vec2(ui.available_width(), 8.0);
    let (area, _) = ui.allocate_exact_size(size, Sense::hover());
    segments(ui, area, odds);
    ui.horizontal(|ui| {
        for (name, share, color) in [
            ("Win", odds.win, UP),
            ("Tie", odds.tie, EVEN),
            ("Loss", odds.loss, DOWN),
        ] {
            let (dot, _) = ui.allocate_exact_size(vec2(8.0, 14.0), Sense::hover());
            ui.painter().circle_filled(dot.center(), 4.0, color);
            ui.label(format!("{name} {:.1}%", share * 100.0));
            ui.add_space(4.0);
        }
    });
    let mut facts = Vec::new();
    if odds.win > 0.0 {
        facts.push(format!("{:.1} damage on a win", odds.dealt));
    }
    if odds.loss > 0.0 {
        facts.push(format!("{:.1} damage on a loss", odds.taken));
    }
    if odds.kill > 0.0 {
        facts.push(format!("{:.1}% to defeat them", odds.kill * 100.0));
    }
    if odds.die > 0.0 {
        facts.push(format!("{:.1}% to be defeated", odds.die * 100.0));
    }
    if !last {
        facts = vec!["Only for these two boards. A partner could still step in.".into()];
    }
    ui.label(muted(facts.join("  ·  ")));
    if !odds.unsure.is_empty() {
        let cards = odds.unsure.join(", ");
        let text = format!("Only a guess, because this cannot be simulated: {cards}");
        ui.label(RichText::new(text).small().color(DOWN));
    }
}

/// Minions side by side. The mouse on one shows its card large. If they are `movable`, this returns
/// the old and new place of one that was dragged.
fn board(
    ui: &mut Ui,
    minions: &[SeenMinion],
    movable: bool,
    shared: &Shared,
    pictures: &mut Pictures,
    accent: Color32,
) -> Option<(usize, usize)> {
    if minions.is_empty() {
        ui.label(muted("No minions"));
        return None;
    }
    // Room for seven.
    let gap = 6.0;
    let width = ((ui.available_width() - 6.0 * gap) / 7.0).clamp(50.0, 110.0);
    let size = vec2(width, width * RATIO + 24.0);
    let mut moved = None;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = gap;
        let left = ui.cursor().left();
        for (index, minion) in minions.iter().enumerate() {
            let sense = if movable {
                Sense::drag()
            } else {
                Sense::hover()
            };
            let (rect, response) = ui.allocate_exact_size(size, sense);
            let pointer = response.interact_pointer_pos();
            if let Some(pointer) = pointer.filter(|_| response.dragged() || response.drag_stopped())
            {
                // The gap between two minions that is closest to the mouse.
                let gaps = ((pointer.x - left) / (width + gap)).round();
                let target = (gaps.max(0.0) as usize).min(minions.len());
                let place = if target > index { target - 1 } else { target };
                if response.drag_stopped() {
                    moved = (place != index).then_some((index, place));
                }
                if place != index {
                    let x = left + target as f32 * (width + gap) - gap / 2.0;
                    let stroke = Stroke::new(3.0, accent);
                    ui.painter().vline(x, rect.y_range(), stroke);
                }
                ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
                let layer = egui::LayerId::new(egui::Order::Tooltip, response.id);
                let lifted = Rect::from_center_size(pointer, size);
                ui.scope_builder(egui::UiBuilder::new().layer_id(layer), |ui| {
                    tile(ui, lifted, minion, shared, pictures, accent);
                });
                ui.painter()
                    .rect_filled(rect, CornerRadius::same(6), theme::CARD);
                continue;
            }
            tile(ui, rect, minion, shared, pictures, accent);
            let response = if movable {
                response.on_hover_cursor(egui::CursorIcon::Grab)
            } else {
                response
            };
            response.on_hover_ui(|ui| enlarged(ui, minion, shared, pictures));
        }
    });
    moved
}

/// Id of the normal version of a card and its name.
fn known<'a>(minion: &'a SeenMinion, shared: &'a Shared) -> (&'a str, &'a str) {
    let card = shared.data.cards.normal(&minion.card);
    card.map_or((minion.card.as_str(), "Unknown card"), |card| {
        (card.id.as_str(), card.name.as_str())
    })
}

/// A card with the numbers it fought with.
fn tile(
    ui: &mut Ui,
    area: Rect,
    minion: &SeenMinion,
    shared: &Shared,
    pictures: &mut Pictures,
    accent: Color32,
) {
    let (id, name) = known(minion, shared);
    let width = area.width();
    let picture = Rect::from_min_size(area.min, vec2(width, width * RATIO));
    if let Some(texture) = pictures.get(id, SMALL) {
        Image::new(&texture).paint_at(ui, picture);
    } else {
        let radius = CornerRadius::same(6);
        ui.painter().rect_filled(picture, radius, LINE);
        fitted(ui, picture.shrink(4.0), Align::Center, muted(name));
    }
    // Golden minions have no picture of their own.
    let stats = Rect::from_min_max(pos2(area.left(), picture.bottom() + 3.0), area.max);
    let radius = CornerRadius::same(5);
    ui.painter().rect_filled(stats, radius, BACKGROUND);
    if minion.golden {
        let stroke = Stroke::new(1.5, accent);
        let inside = egui::StrokeKind::Inside;
        ui.painter().rect_stroke(stats, radius, stroke, inside);
    }
    let text = format!("{}/{}", minion.attack, minion.health);
    let font = strong_font(
        (width / 7.0)
            .min(100.0 / text.len() as f32)
            .clamp(9.0, 14.0),
    );
    let center = Align2::CENTER_CENTER;
    ui.painter().text(stats.center(), center, text, font, TEXT);
}

fn enlarged(ui: &mut Ui, minion: &SeenMinion, shared: &Shared, pictures: &mut Pictures) {
    let (id, name) = known(minion, shared);
    let golden = if minion.golden { "Golden " } else { "" };
    ui.label(strong(format!("{golden}{name}"), 14.0));
    ui.label(format!(
        "{} attack, {} health",
        minion.attack, minion.health
    ));
    if let Some(texture) = pictures.get(id, LARGE) {
        let size = vec2(210.0, 210.0 * RATIO);
        ui.add(Image::new(&texture).fit_to_exact_size(size));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_chance_needs_odds_and_a_result() {
        let mut round = round();
        assert_eq!(chance(&round), None);
        round.odds = Some(Odds {
            win: 0.5,
            tie: 0.25,
            loss: 0.25,
            ..Default::default()
        });
        assert_eq!(chance(&round).as_deref(), Some("a 50% chance"));
        round.odds.as_mut().unwrap().unsure.push("Card".into());
        assert_eq!(chance(&round), None);
        (round.result, round.damage) = (Some(-1), Some(-7));
        assert_eq!(result(&round, false).0, "Lost, took 7");
    }

    fn round() -> Round {
        Round {
            round: 3,
            part: 1,
            partner: false,
            result: Some(1),
            damage: Some(5),
            opponent: None,
            tier: None,
            opponent_tier: None,
            board: Vec::new(),
            opposing: Vec::new(),
            odds: None,
        }
    }

    #[test]
    fn a_round_of_duos_ends_with_its_last_fight() {
        let mut rounds = vec![round(), round(), round()];
        let sides = [(false, "A"), (true, "A"), (true, "B")];
        for (round, (partner, opponent)) in rounds.iter_mut().zip(sides) {
            round.partner = partner;
            round.opponent = Some(opponent.into());
        }
        (rounds[0].result, rounds[0].damage) = (Some(-1), None);
        assert_eq!(result(&rounds[0], true).0, "Lost");
        (rounds[2].result, rounds[2].damage) = (Some(0), Some(-3));
        assert_eq!(result(&rounds[2], true).0, "Tie  ·  round lost by 3");
        let last: Vec<_> = (0..3).map(|index| deciding(&rounds, index)).collect();
        assert_eq!(last, [false, false, true]);
        // A new turn starts over.
        rounds[2].round = 4;
        assert!(!deciding(&rounds, 2));
    }

    #[test]
    fn the_list_can_be_filtered() {
        let mut game = crate::tests::game("A", 1);
        let shows = |game: &Game| {
            [Filter::All, Filter::Favorites, Filter::Solo, Filter::Duos]
                .map(|filter| filter.shows(game))
        };
        assert_eq!(shows(&game), [true, false, true, false]);
        (game.favorite, game.duos) = (true, true);
        assert_eq!(shows(&game), [true, true, false, true]);
    }
}
