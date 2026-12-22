//! Follows one Battlegrounds match and exposes what the overlay may show.
//!
//! Hearthstone writes combat results to the log before it animates them. Everything here follows the
//! *visual* phase, so the overlay never reveals a result the player has not seen yet.

use crate::{apm::Apm, clock::line_clock_ms, offer::HeroOffer};
use bg_state_engine::{Change, Phase, Snapshot, Tracker};
use std::{collections::BTreeSet, sync::Arc, time::Duration};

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

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MatchView {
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
}

/// Leaving a match skips the last animations, so their end is never logged.
const LEFT_MATCH_AFTER: Duration = Duration::from_secs(10);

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
}

impl Game {
    /// Starts over for a new log file. `preceding` is the number of matches skipped in that file.
    pub fn reset(&mut self, preceding: u32) {
        *self = Self::default();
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
            Change::None | Change::Combat | Change::Triple => false,
        };
        // Heroes are only offered before the first turn.
        let picking = self.view.turn == 0
            && std::str::from_utf8(line).is_ok_and(|line| self.offer.ingest(line));
        if picking {
            self.view.offered = Arc::new(self.offer.heroes().map(str::to_owned).collect());
        }
        changed || picking
    }

    fn phase_changed(&mut self, line: &[u8]) -> bool {
        let Some(snapshot) = self.tracker.snapshot() else {
            return false;
        };
        let before = self.view.clone();
        if snapshot.match_number != self.match_number {
            self.match_number = snapshot.match_number;
            self.view = MatchView {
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
        if matches!(stage, Stage::Shop | Stage::Combat) {
            self.view.turn = visible_turn(stage, snapshot.phase, snapshot.round);
        }
        self.view != before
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
