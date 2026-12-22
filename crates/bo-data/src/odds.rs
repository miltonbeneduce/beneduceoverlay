//! Chances of a fight, and how lucky its result was.

use anyhow::Result;
use bg_card_db::Card;
use bg_sim_core::{Settings, Simulation, observed};
use bg_state_engine::Combat;
use serde::{Deserialize, Serialize};
use std::time::Duration;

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

    /// The chance of what really happened.
    pub fn chance_of(&self, damage: i16) -> f32 {
        match damage.signum() {
            1 => self.win,
            0 => self.tie,
            _ => self.loss,
        }
    }
}

/// Wins above or below what the odds promised.
pub fn luck<'a>(fights: impl IntoIterator<Item = (&'a Odds, i16)>) -> f32 {
    fights
        .into_iter()
        .filter(|(odds, _)| odds.unsure.is_empty())
        .map(|(odds, damage)| {
            let points = match damage.signum() {
                1 => 1.0,
                0 => 0.5,
                _ => 0.0,
            };
            points - odds.expected()
        })
        .sum()
}

/// Plays the fight out thousands of times, on a few background threads with low priority.
pub fn simulate(fight: &Combat, cards: &[Card]) -> Result<Odds> {
    let settings = Settings {
        iterations: 10_000,
        seed: 1,
        time_budget: Some(Duration::from_millis(1_500)),
        precision: Some(1.0),
    };
    let estimate = bg_sim_core::run_in_live_pool(|| {
        // Start from the boards as they entered the fight. Only if that cannot be done, or leaves
        // something out, may it start at the first attack.
        observed::estimate_from_start(fight, cards, settings)
            .ok()
            .filter(|estimate| estimate.unsupported_effects.is_empty())
            .map_or_else(
                || {
                    observed::estimate_for_overlay_with_teammate(fight, None, cards, settings)
                        .map(|(_, estimate)| estimate)
                },
                Ok,
            )
    })?;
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
        assert_eq!(luck([(&even, 5), (&sure, 9), (&guess, 9)]), 0.5);
        assert_eq!(luck([(&even, -5), (&even, 0)]), -0.5);
        assert_eq!(odds(0.2, 0.3, &[]).chance_of(0), 0.3);
    }
}
