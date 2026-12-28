//! Trying another order of the player's minions in a fight that is over.

use bo_core::game::{Fight, SeenMinion};
use bo_data::{
    odds::{Odds, simulate_order},
    store::Data,
};
use eframe::egui::Context;
use std::{
    collections::HashMap,
    sync::{Arc, Mutex, PoisonError},
    thread,
};

/// `None` while it is simulated, then the odds or why there are none.
type Answer = Option<Result<Odds, String>>;

pub struct Trial {
    fight: Fight,
    minions: Vec<SeenMinion>,
    /// Old indexes of the minions, from left to right.
    order: Vec<usize>,
    answers: Arc<Mutex<HashMap<Vec<usize>, Answer>>>,
}

impl Trial {
    /// `None` if the fight has nothing to move.
    pub fn new(fight: Fight) -> Option<Self> {
        let own = &fight.0.start.as_ref()?.friendly;
        let minions: Vec<_> = own
            .iter()
            .map(|minion| SeenMinion {
                card: minion.card_id.clone().unwrap_or_default(),
                attack: minion.attack.unwrap_or(0),
                health: minion.health.unwrap_or(0),
                golden: minion.golden == Some(true),
            })
            .collect();
        (minions.len() > 1).then(|| Self {
            order: (0..minions.len()).collect(),
            minions,
            fight,
            answers: Arc::default(),
        })
    }

    /// The minions in their new order.
    pub fn board(&self) -> Vec<SeenMinion> {
        let minions = self.order.iter().map(|&index| self.minions[index].clone());
        minions.collect()
    }

    pub fn changed(&self) -> bool {
        !self.order.is_sorted()
    }

    pub fn reset(&mut self) {
        self.order.sort_unstable();
    }

    /// Shows another order: old indexes from left to right.
    pub fn arrange(&mut self, order: &[usize]) {
        let mut sorted = order.to_vec();
        sorted.sort_unstable();
        if sorted.iter().copied().eq(0..self.minions.len()) {
            self.order = order.to_vec();
        }
    }

    /// Moves the minion at `from` so that it ends up at `to`.
    pub fn shift(&mut self, from: usize, to: usize) {
        if from < self.order.len() && to < self.order.len() {
            let minion = self.order.remove(from);
            self.order.insert(to, minion);
        }
    }

    /// The odds of the order that was played, and of the new one. Both are simulated the same way,
    /// so they can be compared.
    pub fn odds(&self, data: &Arc<Data>, ctx: &Context) -> [Answer; 2] {
        let played = (0..self.order.len()).collect();
        [played, self.order.clone()].map(|order| self.answer(order, data, ctx))
    }

    fn answer(&self, order: Vec<usize>, data: &Arc<Data>, ctx: &Context) -> Answer {
        if data.sim_cards.is_empty() {
            return None;
        }
        let mut answers = self.answers.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(answer) = answers.get(&order) {
            return answer.clone();
        }
        answers.insert(order.clone(), None);
        let (fight, data, ctx) = (self.fight.clone(), data.clone(), ctx.clone());
        let answers = self.answers.clone();
        thread::spawn(move || {
            let odds = simulate_order(&fight.0, &order, &data.sim_cards);
            let answer = Some(odds.map_err(|error| format!("{error:#}")));
            let mut answers = answers.lock().unwrap_or_else(PoisonError::into_inner);
            answers.insert(order, answer);
            ctx.request_repaint();
        });
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fight(own: usize) -> Fight {
        let minion = |id: usize| {
            serde_json::json!({"entity_id": id, "card_id": format!("M{id}"), "position": id + 1,
                "attack": 1, "health": 1, "keywords": [], "golden": false})
        };
        let own: Vec<_> = (0..own).map(minion).collect();
        let side = serde_json::json!({"tavern_tier": 1});
        let fight = serde_json::json!({
            "round": 1, "clock": "", "expected_opponent_seat": null,
            "observed_opponent_seat": null, "observed_opponent_hero": null,
            "observed_ghost": null, "friendly": [], "opposing": [],
            "start": {"clock": "", "friendly": own, "opposing": [], "setup": {
                "friendly": side, "opposing": side, "damage_cap": null, "first_attacker": null}}
        });
        Fight(serde_json::from_value(fight).unwrap())
    }

    #[test]
    fn minions_move_and_go_back() {
        let mut trial = Trial::new(fight(4)).unwrap();
        let cards = |trial: &Trial| {
            let board = trial.board().into_iter().map(|minion| minion.card);
            board.collect::<Vec<_>>().concat()
        };
        trial.shift(0, 3);
        assert_eq!(
            (cards(&trial).as_str(), trial.changed()),
            ("M1M2M3M0", true)
        );
        trial.shift(2, 0);
        assert_eq!(cards(&trial), "M3M1M2M0");
        trial.shift(2, 9);
        trial.reset();
        assert_eq!(
            (cards(&trial).as_str(), trial.changed()),
            ("M0M1M2M3", false)
        );
        trial.arrange(&[1, 0, 3, 2]);
        assert_eq!(cards(&trial), "M1M0M3M2");
        // Not an order of these minions.
        trial.arrange(&[1, 1, 3, 2]);
        trial.arrange(&[1, 0]);
        assert_eq!(cards(&trial), "M1M0M3M2");
        assert!(Trial::new(fight(1)).is_none());
        // Nothing can be simulated before the cards are loaded.
        assert_eq!(
            trial.odds(&Arc::default(), &Context::default()),
            [None, None]
        );
    }
}
