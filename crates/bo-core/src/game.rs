//! Follows one Battlegrounds match and exposes what the overlay may show.
//!
//! Hearthstone writes combat results to the log before it animates them. Everything here follows the
//! *visual* phase, so the overlay never reveals a result the player has not seen yet.

use crate::{
    apm::Apm,
    clock::{elapsed_ms, line_clock_ms},
    offer::HeroOffer,
    table::{self, Table},
};
use bg_state_engine::{Change, Combat, Minion, Phase, Snapshot, Tracker};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::Arc,
    time::Duration,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Stage {
    /// No supported match is running.
    #[default]
    Idle,
    HeroPick,
    Shop,
    Combat,
    GameOver,
}

/// A match that is over, for the history.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Finished {
    /// The game's own number for this match, the same whenever its log is read.
    pub key: String,
    pub hero: String,
    pub place: u8,
    pub rounds: Vec<Round>,
}

/// One fight of a finished match, with both boards as they entered it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Round {
    pub round: u32,
    pub damage: Option<i16>,
    pub opponent: Option<String>,
    pub tier: Option<u8>,
    pub opponent_tier: Option<u8>,
    pub board: Vec<SeenMinion>,
    pub opposing: Vec<SeenMinion>,
}

/// A fight exactly as it was first logged. Later the log fills in cards that were still hidden when
/// the fight began, and those must not be used for anything shown to the player.
#[derive(Debug, Clone)]
pub struct Fight(pub Arc<Combat>);

impl PartialEq for Fight {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

impl Eq for Fight {}

/// The result of a fight the player has finished watching.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Outcome {
    pub round: u32,
    /// Damage dealt, or taken if negative. Zero is a tie.
    pub damage: i16,
}

/// Another player, as far as the game shows them to everyone.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Opponent {
    pub seat: u8,
    pub hero: String,
    pub place: u8,
    pub tier: Option<u8>,
    pub triples: u16,
    pub health: i32,
    pub next: bool,
    /// The board from the last fight against them.
    pub seen: Option<Arc<SeenBoard>>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SeenBoard {
    pub round: u32,
    pub minions: Vec<SeenMinion>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SeenMinion {
    pub card: String,
    pub attack: i32,
    pub health: i32,
    pub golden: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MatchView {
    /// Different for every match since the program started.
    pub id: u64,
    pub stage: Stage,
    pub turn: u32,
    pub apm: Apm,
    /// The log says the match is over, although the last fight may still be playing on screen.
    pub log_complete: bool,
    /// Counts matches, so data from outside the log can be tied to one of them.
    pub match_number: u32,
    /// Offered heroes from left to right, until one is picked.
    pub offered: Arc<Vec<String>>,
    /// Every card seen in Bob's shop during this match.
    pub shop_seen: Arc<BTreeSet<String>>,
    /// The latest fight in the log. The screen may not have reached it yet: compare its round.
    pub fight: Option<Fight>,
    /// Results of the fights the player has watched.
    pub outcomes: Arc<Vec<Outcome>>,
    /// Living and defeated opponents by place. Updated in the shop only, so it reveals nothing.
    pub opponents: Arc<Vec<Opponent>>,
    /// The player's own side. Updated in the shop only.
    pub table: Arc<Table>,
    /// This match has the Timewarped Tavern.
    pub timewarps: bool,
    /// Set as soon as the log says the match is over, which may be before the player has seen it.
    pub finished: Option<Arc<Finished>>,
}

impl MatchView {
    /// The fight on screen.
    pub fn current_fight(&self) -> Option<&Arc<Combat>> {
        let fight = &self.fight.as_ref()?.0;
        (self.stage == Stage::Combat && fight.round == self.turn).then_some(fight)
    }
}

/// Leaving a match skips the last animations, so their end is never logged.
const LEFT_MATCH_AFTER: Duration = Duration::from_secs(10);
/// Belongs to the game itself while the Timewarped Tavern is part of a match.
const TIMEWARP_CARD: &[u8] = b"CardID=BG34_BlackMarket";
/// How often the opponents are looked at in the shop.
const OPPONENTS_EVERY_MS: u32 = 3_000;

impl MatchView {
    /// The stage to display, given how long the log has been quiet.
    pub fn stage_after(&self, quiet: Duration) -> Stage {
        if self.log_complete && quiet >= LEFT_MATCH_AFTER {
            Stage::GameOver
        } else {
            self.stage
        }
    }
}

#[derive(Default)]
pub struct Game {
    tracker: Tracker,
    offer: HeroOffer,
    view: MatchView,
    match_number: u32,
    counted_actions: usize,
    /// Where the log is, which may be ahead of the screen.
    log_phase: Option<Phase>,
    matches: u64,
    opponents_at: Option<u32>,
    boards: BTreeMap<u8, Arc<SeenBoard>>,
}

impl Game {
    /// Starts over for a new log file. `preceding` is the number of matches skipped in that file.
    pub fn reset(&mut self, preceding: u32) {
        let matches = self.matches + 1;
        *self = Self::default();
        self.matches = matches;
        self.view.id = matches;
        self.tracker.set_match_number(preceding);
        self.match_number = preceding;
    }

    pub fn view(&self) -> &MatchView {
        &self.view
    }

    pub fn snapshot(&self) -> Option<Snapshot> {
        self.tracker.snapshot()
    }

    /// Frees the finished match's data. The view stays; [`Self::snapshot`] becomes mostly empty.
    pub fn release_finished(&mut self) {
        if self.view.stage == Stage::GameOver {
            self.tracker.compact_completed_match();
        }
    }

    /// Feeds one log line. Returns `true` when the view changed.
    pub fn ingest(&mut self, line: &[u8]) -> bool {
        let changed = match self.tracker.ingest(line) {
            Change::Match | Change::Phase => self.phase_changed(line) | self.look_at_shop(),
            Change::Action => self.action_logged() | self.look_at_shop(),
            Change::Combat => self.fight_logged(),
            Change::None | Change::Triple => false,
        } | self.look_at_opponents(line);
        // Set up at the start of the first turn.
        let timewarps = self.view.turn <= 1
            && !self.view.timewarps
            && line
                .windows(TIMEWARP_CARD.len())
                .any(|part| part == TIMEWARP_CARD);
        self.view.timewarps |= timewarps;
        // Heroes are only offered before the first turn.
        let picking = self.view.turn == 0
            && std::str::from_utf8(line).is_ok_and(|line| self.offer.ingest(line));
        if picking {
            self.view.offered = Arc::new(self.offer.heroes().map(str::to_owned).collect());
        }
        changed || picking || timewarps
    }

    /// Looks at the player's own side. Call it when no more lines are waiting, because one action
    /// takes many lines. Returns `true` when the view changed.
    pub fn look_at_table(&mut self) -> bool {
        if self.view.stage != Stage::Shop || self.log_phase != Some(Phase::Recruit) {
            return false;
        }
        let raw = self.tracker.live_bg_counters();
        let board = self.tracker.live_friendly_state().map(|own| own.board);
        let table = Table {
            board: minions(&board.unwrap_or_default()),
            buffs: table::buffs(&raw),
            deity: table::deity(&raw),
        };
        let changed = *self.view.table != table;
        if changed {
            self.view.table = Arc::new(table);
        }
        changed
    }

    fn phase_changed(&mut self, line: &[u8]) -> bool {
        let Some(snapshot) = self.tracker.snapshot() else {
            return false;
        };
        self.log_phase = Some(snapshot.phase);
        let before = self.view.clone();
        if snapshot.match_number != self.match_number {
            self.match_number = snapshot.match_number;
            self.matches += 1;
            self.opponents_at = None;
            self.boards.clear();
            self.view = MatchView {
                id: self.matches,
                match_number: snapshot.match_number,
                ..Default::default()
            };
            self.offer = HeroOffer::default();
            self.counted_actions = 0;
        }
        // Duos is out of scope, so the overlay stays hidden there.
        let stage = if snapshot.mode.contains("DUO") {
            Stage::Idle
        } else {
            stage(snapshot.visual_phase, snapshot.phase)
        };
        if stage != self.view.stage
            && let Some(now) = line_clock_ms(line)
        {
            if stage == Stage::Shop {
                self.view.apm.shop_opened(now);
            } else if self.view.stage == Stage::Shop {
                self.view.apm.shop_closed(now);
            }
        }
        self.view.stage = stage;
        self.view.log_complete = snapshot.phase == Phase::GameOver;
        if self.view.log_complete && self.view.finished.is_none() {
            self.view.finished = finished(&snapshot).map(Arc::new);
        }
        if matches!(stage, Stage::Shop | Stage::Combat) {
            self.view.turn = visible_turn(stage, snapshot.phase, snapshot.round);
        }
        self.collect_outcomes();
        self.view != before
    }

    fn fight_logged(&mut self) -> bool {
        let Some(fight) = self.tracker.fights().last() else {
            return false;
        };
        let known = self.view.fight.as_ref().map(|known| known.0.round);
        let new = known != Some(fight.round);
        if new {
            self.view.fight = Some(Fight(Arc::new(fight.clone())));
        }
        self.collect_outcomes() | new
    }

    /// Adds results once the player has seen the fight end.
    fn collect_outcomes(&mut self) -> bool {
        let watched = match self.view.stage {
            Stage::Shop | Stage::Combat => self.view.turn.saturating_sub(1),
            Stage::GameOver => u32::MAX,
            Stage::Idle | Stage::HeroPick => return false,
        };
        let last = self.view.outcomes.last().map_or(0, |outcome| outcome.round);
        let new: Vec<Outcome> = self
            .tracker
            .fights()
            .iter()
            .filter(|fight| fight.round > last && fight.round <= watched)
            .filter_map(|fight| {
                Some(Outcome {
                    round: fight.round,
                    damage: fight.observed_damage?,
                })
            })
            .collect();
        if new.is_empty() {
            return false;
        }
        Arc::make_mut(&mut self.view.outcomes).extend(new);
        true
    }

    /// Looks at the other players every few seconds while the log and the screen are in the shop.
    fn look_at_opponents(&mut self, line: &[u8]) -> bool {
        if self.view.stage != Stage::Shop {
            self.opponents_at = None;
            return false;
        }
        let Some(now) = line_clock_ms(line) else {
            return false;
        };
        if self
            .opponents_at
            .is_some_and(|last| elapsed_ms(last, now) < OPPONENTS_EVERY_MS)
        {
            return false;
        }
        self.opponents_at = Some(now);
        let Some(snapshot) = self.tracker.snapshot() else {
            return false;
        };
        if snapshot.phase != Phase::Recruit {
            return false;
        }
        for fight in &snapshot.fights {
            // The ghost of a defeated player fights under another hero, and is of no interest.
            let hero = fight.observed_opponent_hero.as_deref();
            let seat = fight.observed_opponent_seat.or_else(|| {
                let same = |other: &&bg_state_engine::Hero| other.card_id.as_deref() == hero;
                snapshot.lobby_heroes.iter().find(same)?.seat
            });
            if let (Some(_), Some(seat)) = (hero, seat)
                && self.boards.get(&seat).is_none_or(|b| b.round < fight.round)
            {
                self.boards.insert(seat, Arc::new(seen_board(fight)));
            }
        }
        let opponents: Vec<Opponent> = snapshot
            .lobby_heroes
            .iter()
            .filter(|hero| hero.seat.is_some() && hero.seat != snapshot.local_seat)
            .filter_map(|hero| {
                let seat = hero.seat?;
                Some(Opponent {
                    seat,
                    hero: hero.card_id.clone()?,
                    place: hero
                        .visual_leaderboard_place
                        .unwrap_or(hero.leaderboard_place),
                    tier: hero.tavern_tier,
                    triples: hero.triples.unwrap_or(0),
                    health: hero.health.unwrap_or(0),
                    next: snapshot.next_opponent_seat == Some(seat),
                    seen: self.boards.get(&seat).cloned(),
                })
            })
            .collect();
        let changed = *self.view.opponents != opponents;
        if changed {
            self.view.opponents = Arc::new(opponents);
        }
        changed
    }

    /// Remembers the cards in Bob's shop. Returns `true` if there was a new one.
    fn look_at_shop(&mut self) -> bool {
        if self.view.stage != Stage::Shop {
            return false;
        }
        let before = self.view.shop_seen.len();
        for card in self.tracker.live_bg_counters().shop_card_ids {
            if !self.view.shop_seen.contains(&card) {
                Arc::make_mut(&mut self.view.shop_seen).insert(card);
            }
        }
        self.view.shop_seen.len() > before
    }

    fn action_logged(&mut self) -> bool {
        let Some(total) = self.tracker.observation().map(|o| o.action_count as usize) else {
            return false;
        };
        let new = total.saturating_sub(self.counted_actions);
        self.counted_actions = total;
        for _ in 0..new {
            self.view.apm.action();
        }
        new > 0 && self.view.stage == Stage::Shop
    }
}

/// `None` for a match without a known place, such as one that was left while it ran.
fn finished(snapshot: &Snapshot) -> Option<Finished> {
    if snapshot.mode.contains("DUO") {
        return None;
    }
    let rounds = snapshot.fights.iter().map(|fight| Round {
        round: fight.round,
        damage: fight.observed_damage,
        opponent: fight.observed_opponent_hero.clone(),
        tier: fight.setup.friendly.tavern_tier,
        opponent_tier: fight.setup.opposing.tavern_tier,
        board: minions(
            fight
                .start
                .as_ref()
                .map_or(&fight.friendly, |start| &start.friendly),
        ),
        opposing: seen_board(fight).minions,
    });
    Some(Finished {
        key: snapshot.game_seed?.to_string(),
        hero: snapshot.local_hero.clone()?,
        place: snapshot.observed_placement?,
        rounds: rounds.collect(),
    })
}

/// The opponent's board as it entered the fight.
fn seen_board(fight: &Combat) -> SeenBoard {
    let start = fight.start.as_ref();
    SeenBoard {
        round: fight.round,
        minions: minions(start.map_or(&fight.opposing, |start| &start.opposing)),
    }
}

fn minions(list: &[Minion]) -> Vec<SeenMinion> {
    let known = list.iter().filter_map(|minion| {
        Some(SeenMinion {
            card: minion.card_id.clone()?,
            attack: minion.attack.unwrap_or(0),
            health: minion.health.unwrap_or(0),
            golden: minion.golden == Some(true),
        })
    });
    known.collect()
}

fn stage(visual: Option<Phase>, logged: Phase) -> Stage {
    match visual.unwrap_or(logged) {
        Phase::Lobby => Stage::Idle,
        Phase::HeroSelect => Stage::HeroPick,
        Phase::Recruit => Stage::Shop,
        Phase::Combat => Stage::Combat,
        Phase::GameOver => Stage::GameOver,
    }
}

/// The log may already be in the next shop phase while the fight is still being animated.
fn visible_turn(stage: Stage, logged: Phase, round: u32) -> u32 {
    if stage == Stage::Combat && logged == Phase::Recruit {
        round.saturating_sub(1).max(1)
    } else {
        round.max(1)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn feed(game: &mut Game, lines: &[&str]) {
        for line in lines {
            game.ingest(line.as_bytes());
        }
    }

    const START: [&str; 5] = [
        "D 18:00:00.0000000 GameState.DebugPrintPower() - CREATE_GAME",
        "D 18:00:00.0000000 GameState.DebugPrintPower() -     GameEntity EntityID=1",
        "D 18:00:00.0000000 GameState.DebugPrintGame() - GameType=GT_BATTLEGROUNDS",
        "D 18:00:40.0000000 GameState.DebugPrintPower() - TAG_CHANGE Entity=GameEntity tag=TURN value=1 ",
        "D 18:00:40.0000000 PowerTaskList.DebugPrintPower() - TAG_CHANGE Entity=GameEntity tag=TURN value=1 ",
    ];

    #[test]
    fn opens_the_shop_on_turn_one() {
        let mut game = Game::default();
        feed(&mut game, &START);
        assert_eq!(game.view().stage, Stage::Shop);
        assert_eq!(game.view().turn, 1);
    }

    #[test]
    fn keeps_showing_combat_until_the_animation_ends() {
        let mut game = Game::default();
        feed(&mut game, &START);
        feed(
            &mut game,
            &[
                "D 18:01:20.0000000 GameState.DebugPrintPower() - TAG_CHANGE Entity=GameEntity tag=TURN value=2 ",
                "D 18:01:20.0000000 PowerTaskList.DebugPrintPower() - TAG_CHANGE Entity=GameEntity tag=TURN value=2 ",
                "D 18:01:21.0000000 GameState.DebugPrintPower() - TAG_CHANGE Entity=GameEntity tag=TURN value=3 ",
            ],
        );
        assert_eq!((game.view().stage, game.view().turn), (Stage::Combat, 1));
        feed(
            &mut game,
            &[
                "D 18:01:35.0000000 PowerTaskList.DebugPrintPower() - TAG_CHANGE Entity=GameEntity tag=TURN value=3 ",
            ],
        );
        assert_eq!((game.view().stage, game.view().turn), (Stage::Shop, 2));
    }

    #[test]
    fn leaving_early_ends_the_match_once_the_log_is_quiet() {
        let mut game = Game::default();
        feed(&mut game, &START);
        feed(
            &mut game,
            &[
                "D 18:01:00.0000000 GameState.DebugPrintPower() - TAG_CHANGE Entity=GameEntity tag=STATE value=COMPLETE ",
            ],
        );
        let view = game.view();
        assert!(view.log_complete);
        assert_eq!(view.stage_after(Duration::from_secs(1)), Stage::Shop);
        assert_eq!(view.stage_after(Duration::from_secs(10)), Stage::GameOver);
    }

    #[test]
    fn a_new_match_starts_clean_after_release() {
        let mut game = Game::default();
        feed(&mut game, &START);
        feed(
            &mut game,
            &[
                "D 18:01:00.0000000 GameState.DebugPrintPower() - TAG_CHANGE Entity=GameEntity tag=STATE value=COMPLETE ",
                "D 18:01:05.0000000 PowerTaskList.DebugPrintPower() - TAG_CHANGE Entity=GameEntity tag=STATE value=COMPLETE ",
            ],
        );
        assert_eq!(game.view().stage, Stage::GameOver);
        game.release_finished();
        feed(&mut game, &START);
        assert_eq!((game.view().stage, game.view().turn), (Stage::Shop, 1));
        assert!(!game.view().log_complete);
    }

    #[test]
    fn ignores_duos_and_other_modes() {
        for mode in ["GT_BATTLEGROUNDS_DUO", "GT_RANKED"] {
            let mut lines = START.map(str::to_owned);
            lines[2] = lines[2].replace("GT_BATTLEGROUNDS", mode);
            let mut game = Game::default();
            feed(&mut game, &lines.each_ref().map(String::as_str));
            assert_eq!(game.view().stage, Stage::Idle, "{mode}");
        }
    }
}
