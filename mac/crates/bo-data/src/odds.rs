//! Chances of a fight, and how lucky its result was.

use anyhow::{Context, Result};
use bg_card_db::Card;
use bg_sim_core::{
    Settings, Simulation,
    observed::{self, Estimate},
};
use bg_state_engine::{Combat, Minion};
use serde::{Deserialize, Serialize};
use std::{sync::Arc, time::Duration};

/// All chances are from 0 to 1.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Odds {
    pub win: f32,
    pub tie: f32,
    pub loss: f32,
    /// Chance to defeat the opponent, and to be defeated.
    pub kill: f32,
    pub die: f32,
    /// Average damage in the fights that are won, and in those that are lost.
    pub dealt: f32,
    pub taken: f32,
    /// Names of effects the simulator cannot play out. The odds are a guess if there are any.
    pub unsure: Vec<String>,
}

impl Odds {
    fn new(simulation: &Simulation, unsure: Vec<String>) -> Self {
        let chance = |count: u32| simulation.resolved_pct(count) / 100.0;
        let average = |sign: i16| {
            let hits = simulation.damage.distribution.iter();
            let (sum, count) = hits.filter(|bin| bin.damage.signum() == sign).fold(
                (0.0, 0.0),
                |(sum, count), bin| {
                    let trials = bin.trials as f32;
                    (sum + f32::from(bin.damage.abs()) * trials, count + trials)
                },
            );
            if count > 0.0 { sum / count } else { 0.0 }
        };
        Self {
            win: chance(simulation.wins),
            tie: chance(simulation.ties),
            loss: chance(simulation.losses),
            kill: chance(simulation.lethal),
            die: chance(simulation.death),
            dealt: average(1),
            taken: average(-1),
            unsure,
        }
    }

    /// Wins expected from this fight. A tie counts as half a win.
    pub fn expected(&self) -> f32 {
        self.win + self.tie / 2.0
    }

    /// The chance of what really happened: 1 for a win, 0 for a tie and -1 for a loss.
    pub fn chance_of(&self, result: i8) -> f32 {
        match result.signum() {
            1 => self.win,
            0 => self.tie,
            _ => self.loss,
        }
    }
}

/// Rounded, but only certain results are 0% or 100%.
pub fn percent(chance: f32) -> String {
    match chance * 100.0 {
        0.0 => "0%".into(),
        value if value < 1.0 => "<1%".into(),
        value if value > 99.0 && value < 100.0 => ">99%".into(),
        value => format!("{value:.0}%"),
    }
}

/// How the results of some fights compare with their odds.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Luck {
    /// Wins above what the odds promised. A tie counts as half a win.
    pub wins: f32,
    /// Variance of `wins`: how far it usually strays from zero, squared. The same number of extra
    /// wins means less the more fights there were.
    pub variance: f32,
}

impl Luck {
    /// `None` without a fight whose odds are known. Guesses do not count. Results are 1 for a win,
    /// 0 for a tie and -1 for a loss.
    pub fn of<'a>(fights: impl IntoIterator<Item = (&'a Odds, i8)>) -> Option<Self> {
        let sure = fights
            .into_iter()
            .filter(|(odds, _)| odds.unsure.is_empty());
        Self::total(sure.map(|(odds, result)| {
            let points = match result.signum() {
                1 => 1.0,
                0 => 0.5,
                _ => 0.0,
            };
            let expected = odds.expected();
            Self {
                wins: points - expected,
                variance: (odds.win + odds.tie / 4.0 - expected * expected).max(0.0),
            }
        }))
    }

    /// The luck of several matches together.
    pub fn total(parts: impl IntoIterator<Item = Self>) -> Option<Self> {
        parts.into_iter().reduce(|sum, part| Self {
            wins: sum.wins + part.wins,
            variance: sum.variance + part.variance,
        })
    }

    /// From -2 for very unlucky to 2 for very lucky. About half of all matches are 0.
    pub fn level(&self) -> i8 {
        if self.wins.round() == 0.0 {
            return 0;
        }
        let level = match self.wins.abs() / self.variance.sqrt() {
            usual if usual < 0.7 => 0,
            rare if rare > 1.6 => 2,
            _ => 1,
        };
        if self.wins < 0.0 { -level } else { level }
    }

    pub fn name(&self) -> &'static str {
        match self.level() {
            2.. => "Very lucky",
            1 => "Lucky",
            0 => "Average",
            -1 => "Unlucky",
            _ => "Very unlucky",
        }
    }

    /// The number behind the name, in words.
    pub fn detail(&self) -> String {
        let wins = self.wins.round() as i32;
        let more = if wins < 0 { "fewer" } else { "more" };
        match wins.abs() {
            0 => "as many wins as expected".into(),
            1 => format!("1 {more} win than expected"),
            count => format!("{count} {more} wins than expected"),
        }
    }
}

const SETTINGS: Settings = Settings {
    iterations: 10_000,
    seed: 1,
    time_budget: Some(Duration::from_millis(1_500)),
    precision: Some(1.0),
};

/// Plays the fight out thousands of times, on a few background threads with low priority.
pub fn simulate(fight: &Combat, cards: &[Card]) -> Result<Odds> {
    let estimate = bg_sim_core::run_in_live_pool(|| {
        // Start from the boards as they entered the fight. Only if that cannot be done, or leaves
        // something out, may it start at the first attack.
        observed::estimate_from_start(fight, cards, SETTINGS)
            .ok()
            .filter(|estimate| estimate.unsupported_effects.is_empty())
            .map_or_else(
                || {
                    observed::estimate_for_overlay_with_teammate(fight, None, cards, SETTINGS)
                        .map(|(_, estimate)| estimate)
                },
                Ok,
            )
    })?;
    odds(estimate)
}

/// The same with the player's minions in another order. `order` names them by their old index, from
/// left to right.
pub fn simulate_order(fight: &Combat, order: &[usize], cards: &[Card]) -> Result<Odds> {
    let fight = reordered(fight, order)?;
    odds(bg_sim_core::run_in_live_pool(|| {
        observed::estimate_from_start(&fight, cards, SETTINGS)
    })?)
}

fn reordered(fight: &Combat, order: &[usize]) -> Result<Combat> {
    let mut fight = Combat {
        // It shows the old order.
        snapshot: None,
        ..fight.clone()
    };
    let start = fight.start.as_mut().context("the start is not known")?;
    let start = Arc::make_mut(start);
    let mut sorted = order.to_vec();
    sorted.sort_unstable();
    anyhow::ensure!(
        sorted.iter().copied().eq(0..start.friendly.len()),
        "not an order of these minions"
    );
    let moved = order.iter().zip(1..).map(|(&index, position)| Minion {
        position,
        ..start.friendly[index].clone()
    });
    start.friendly = moved.collect();
    if let Some(snapshot) = &mut start.snapshot {
        let places: Vec<u32> = start.friendly.iter().map(|own| own.entity_id).collect();
        let place = |id: u32| places.iter().position(|&own| own == id);
        let minions = &mut Arc::make_mut(snapshot).friendly.minions;
        minions.sort_by_key(|minion| place(minion.entity_id));
        for minion in minions {
            if let Some(place) = place(minion.entity_id) {
                let position = (place + 1).to_string();
                minion.tags.insert("ZONE_POSITION".into(), position);
            }
        }
    }
    Ok(fight)
}

fn odds(estimate: Estimate) -> Result<Odds> {
    anyhow::ensure!(
        estimate.simulation.completed > 0,
        "no fight could be played to the end"
    );
    let mut unsure: Vec<String> = estimate
        .unsupported_effects
        .into_iter()
        .map(|effect| effect.name)
        .collect();
    unsure.sort_unstable();
    unsure.dedup();
    Ok(Odds::new(&estimate.simulation, unsure))
}

#[cfg(test)]
mod tests {
    use super::*;
    use bg_state_engine::CombatSetup;

    fn odds(win: f32, tie: f32, unsure: &[&str]) -> Odds {
        Odds {
            win,
            tie,
            loss: 1.0 - win - tie,
            unsure: unsure.iter().map(|&name| name.to_owned()).collect(),
            ..Default::default()
        }
    }

    #[test]
    fn luck_adds_up_and_skips_guesses() {
        let (even, sure, guess) = (
            odds(0.5, 0.0, &[]),
            odds(1.0, 0.0, &[]),
            odds(0.0, 0.0, &["X"]),
        );
        let wins = |fights: &[(&Odds, i8)]| Luck::of(fights.iter().copied()).map(|l| l.wins);
        assert_eq!(wins(&[(&even, 1), (&sure, 1), (&guess, 1)]), Some(0.5));
        assert_eq!(wins(&[(&even, -1), (&even, 0)]), Some(-0.5));
        assert_eq!(wins(&[(&guess, 1)]), None);
        assert_eq!(odds(0.2, 0.3, &[]).chance_of(0), 0.3);
    }

    #[test]
    fn luck_in_words_depends_on_the_number_of_fights() {
        let even = odds(0.5, 0.0, &[]);
        let words = |won: usize, lost: usize| {
            let results = std::iter::repeat_n(1, won).chain(std::iter::repeat_n(-1, lost));
            let luck = Luck::of(results.map(|result| (&even, result))).unwrap();
            format!("{}, {}", luck.name(), luck.detail())
        };
        assert_eq!(words(5, 5), "Average, as many wins as expected");
        assert_eq!(words(7, 3), "Lucky, 2 more wins than expected");
        assert_eq!(words(9, 1), "Very lucky, 4 more wins than expected");
        assert_eq!(words(4, 6), "Average, 1 fewer win than expected");
        assert_eq!(words(1, 9), "Very unlucky, 4 fewer wins than expected");
        // About the same among a hundred fights are nothing special.
        assert_eq!(words(53, 47), "Average, 3 more wins than expected");
        // What was certain and happened is not luck.
        let sure = odds(1.0, 0.0, &[]);
        assert_eq!(Luck::of([(&sure, 1)]).unwrap().level(), 0);
        assert_eq!(Luck::of([(&sure, -1)]).unwrap().level(), -2);
    }

    #[test]
    fn another_order_moves_every_copy_of_a_minion() {
        let minion = |id: u32, position: u8| {
            serde_json::json!({"entity_id": id, "card_id": "X", "position": position,
                "attack": id, "health": 1, "keywords": [], "golden": false})
        };
        let entity = |id: u32| serde_json::json!({"entity_id": id});
        let side = |ids: &[u32]| {
            let minions: Vec<_> = ids.iter().map(|&id| entity(id)).collect();
            serde_json::json!({"seat": 1, "player": null, "hero": null, "minions": minions})
        };
        let fight: Combat = serde_json::from_value(serde_json::json!({
            "round": 7, "clock": "", "expected_opponent_seat": null,
            "observed_opponent_seat": null, "observed_opponent_hero": null,
            "observed_ghost": null, "friendly": [], "opposing": [],
            "start": {
                "clock": "", "opposing": [], "setup": CombatSetup::default(),
                "friendly": [minion(10, 1), minion(20, 2), minion(30, 3)],
                "snapshot": {"clock": "", "game": null, "friendly": side(&[10, 20, 30]),
                    "opposing": side(&[])}
            }
        }))
        .unwrap();
        let start = reordered(&fight, &[2, 0, 1]).unwrap().start.unwrap();
        let places = start
            .friendly
            .iter()
            .map(|own| (own.entity_id, own.position));
        assert!(places.eq([(30, 1), (10, 2), (20, 3)]));
        let minions = &start.snapshot.as_ref().unwrap().friendly.minions;
        let places = minions
            .iter()
            .map(|own| (own.entity_id, own.tag_i64("ZONE_POSITION")));
        assert!(places.eq([(30, Some(1)), (10, Some(2)), (20, Some(3))]));
        for wrong in [&[0, 1][..], &[0, 1, 1], &[1, 2, 3]] {
            assert!(reordered(&fight, wrong).is_err());
        }
    }

    #[test]
    fn only_certain_results_are_0_or_100_percent() {
        let texts = [0.0, 0.001, 0.284, 0.999, 1.0].map(percent);
        assert_eq!(texts, ["0%", "<1%", "28%", ">99%", "100%"]);
    }
}
