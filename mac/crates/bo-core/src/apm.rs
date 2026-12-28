//! Actions per minute, counted over shop time only.

use crate::clock::elapsed_ms;

/// Short turns would otherwise show absurd values after the first click.
const MIN_WINDOW_MS: u32 = 10_000;

#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Apm {
    shop_started: Option<u32>,
    turn_actions: u32,
    last_turn: Option<u32>,
    past_actions: u32,
    past_ms: u32,
}

impl Apm {
    pub fn shop_opened(&mut self, now: u32) {
        self.shop_closed(now);
        self.shop_started = Some(now);
    }

    pub fn shop_closed(&mut self, now: u32) {
        if let Some(started) = self.shop_started.take() {
            let duration = elapsed_ms(started, now);
            self.last_turn = Some(rate(self.turn_actions, duration));
            self.past_actions += self.turn_actions;
            self.past_ms = self.past_ms.saturating_add(duration);
        }
        self.turn_actions = 0;
    }

    /// Counts one player action. Actions outside the shop phase are ignored.
    pub fn action(&mut self) {
        if self.shop_started.is_some() {
            self.turn_actions += 1;
        }
    }

    /// This turn's rate while shopping, otherwise the rate of the last shop phase.
    pub fn turn(&self, now: u32) -> Option<u32> {
        match self.shop_started {
            Some(started) => Some(rate(self.turn_actions, elapsed_ms(started, now))),
            None => self.last_turn,
        }
    }

    /// Average over the whole match so far.
    pub fn average(&self, now: u32) -> Option<u32> {
        let current = self.shop_started.map_or(0, |start| elapsed_ms(start, now));
        let total = self.past_ms.saturating_add(current);
        (total > 0).then(|| rate(self.past_actions + self.turn_actions, total))
    }

    pub fn total_actions(&self) -> u32 {
        self.past_actions + self.turn_actions
    }
}

fn rate(actions: u32, duration_ms: u32) -> u32 {
    let window = u64::from(duration_ms.max(MIN_WINDOW_MS));
    ((u64::from(actions) * 60_000 + window / 2) / window) as u32
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counts_only_shop_time() {
        let mut apm = Apm::default();
        apm.action();
        assert_eq!(apm.turn(0), None);
        apm.shop_opened(0);
        for _ in 0..15 {
            apm.action();
        }
        assert_eq!(apm.turn(30_000), Some(30));
        apm.shop_closed(30_000);
        apm.action();
        // A minute of combat changes neither number.
        assert_eq!(apm.turn(90_000), Some(30));
        assert_eq!(apm.average(90_000), Some(30));
        apm.shop_opened(90_000);
        for _ in 0..45 {
            apm.action();
        }
        assert_eq!(apm.turn(120_000), Some(90));
        assert_eq!(apm.average(120_000), Some(60));
        assert_eq!(apm.total_actions(), 60);
    }

    #[test]
    fn first_click_does_not_spike() {
        let mut apm = Apm::default();
        apm.shop_opened(0);
        apm.action();
        assert_eq!(apm.turn(100), Some(6));
    }
}
