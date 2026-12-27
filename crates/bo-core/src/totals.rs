//! Numbers about a whole match, for the summary after it.

use crate::game::{Round, SeenMinion};
use bg_state_engine::{ActionKind, Snapshot};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Totals {
    pub gold: Option<u32>,
    pub refreshes: u32,
    /// Minions and spells.
    pub bought: u32,
    pub sold: u32,
    pub triples: u32,
    /// The minion with the most attack and health together at the start of a fight.
    pub biggest: Option<SeenMinion>,
    /// Damage to other players, and from them.
    pub dealt: u32,
    pub taken: u32,
    pub won: u32,
    pub tied: u32,
    pub lost: u32,
    pub seconds: u32,
}

impl Totals {
    pub fn new(snapshot: &Snapshot, rounds: &[Round], seconds: u32) -> Self {
        let count = |kind: ActionKind| {
            let actions = snapshot.actions.iter();
            actions.filter(|action| action.kind == kind).count() as u32
        };
        // Nothing is spent after the last fight has begun.
        let gold = snapshot.fights.iter().rev().find_map(|fight| {
            let start = fight.start.as_ref()?.snapshot.as_ref()?;
            let player = start.friendly.player.as_ref()?;
            u32::try_from(player.tag_i64("NUM_RESOURCES_SPENT_THIS_GAME")?).ok()
        });
        // The game may list a hero again when it changes.
        let own = snapshot
            .lobby_heroes
            .iter()
            .filter(|hero| hero.seat.is_some() && hero.seat == snapshot.local_seat);
        let mut totals = Self {
            gold,
            refreshes: count(ActionKind::Refresh),
            bought: count(ActionKind::Buy),
            sold: count(ActionKind::Sell),
            triples: own
                .filter_map(|hero| hero.triples)
                .max()
                .unwrap_or(0)
                .into(),
            biggest: rounds
                .iter()
                .filter(|round| !round.partner)
                .flat_map(|round| &round.board)
                .max_by_key(|minion| i64::from(minion.attack) + i64::from(minion.health))
                .cloned(),
            seconds,
            ..Self::default()
        };
        for damage in rounds.iter().filter_map(|round| round.damage) {
            let amount = u32::from(damage.unsigned_abs());
            match damage.signum() {
                1 => (totals.won, totals.dealt) = (totals.won + 1, totals.dealt + amount),
                0 => totals.tied += 1,
                _ => (totals.lost, totals.taken) = (totals.lost + 1, totals.taken + amount),
            }
        }
        totals
    }

    /// Name and value of every number, the biggest minion last. `name` finds the name of a card.
    pub fn lines(&self, name: impl Fn(&str) -> Option<String>) -> Vec<(&'static str, String)> {
        let mut lines = Vec::new();
        if let Some(gold) = self.gold {
            lines.push(("Gold spent", gold.to_string()));
        }
        let mut fights = format!("{} won, {} lost", self.won, self.lost);
        if self.tied > 0 {
            fights += &format!(", {} tied", self.tied);
        }
        lines.extend([
            ("Refreshes", self.refreshes.to_string()),
            ("Cards bought", self.bought.to_string()),
            ("Minions sold", self.sold.to_string()),
            ("Triples", self.triples.to_string()),
            ("Fights", fights),
            ("Damage dealt", self.dealt.to_string()),
            ("Damage taken", self.taken.to_string()),
        ]);
        if self.seconds >= 60 {
            lines.push(("Duration", format!("{} min", self.seconds / 60)));
        }
        if let Some(SeenMinion {
            card,
            attack,
            health,
            ..
        }) = &self.biggest
        {
            let name = name(card).map_or_else(String::new, |name| format!(" {name}"));
            lines.push(("Biggest minion", format!("{attack}/{health}{name}")));
        }
        lines
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bg_state_engine::Tracker;

    #[test]
    fn adds_up_fights_and_finds_the_biggest_minion() {
        let minion = |attack, health| SeenMinion {
            card: format!("{attack}"),
            attack,
            health,
            golden: false,
        };
        let round = |damage, board| Round {
            round: 1,
            part: 1,
            partner: false,
            result: None,
            damage,
            opponent: None,
            tier: None,
            opponent_tier: None,
            board,
            opposing: vec![minion(999, 999)],
            fight: Vec::new(),
        };
        let rounds = [
            round(Some(5), vec![minion(3, 4)]),
            round(Some(-7), vec![minion(20, 1), minion(12, 10)]),
            round(Some(0), Vec::new()),
            round(Some(9), Vec::new()),
            round(None, vec![minion(2, 2)]),
        ];
        let mut tracker = Tracker::default();
        tracker.ingest(b"D 18:00:00.0000000 GameState.DebugPrintPower() - CREATE_GAME");
        tracker
            .ingest(b"D 18:00:00.0000000 GameState.DebugPrintGame() - GameType=GT_BATTLEGROUNDS");
        let totals = Totals::new(&tracker.snapshot().unwrap(), &rounds, 1_859);
        assert_eq!((totals.dealt, totals.taken), (14, 7));
        assert_eq!((totals.won, totals.tied, totals.lost), (2, 1, 1));
        assert_eq!(totals.biggest, Some(minion(12, 10)));
        let lines = totals.lines(|card| Some(format!("Card {card}")));
        assert_eq!(lines.last().unwrap().1, "12/10 Card 12");
        assert!(lines.contains(&("Fights", "2 won, 1 lost, 1 tied".into())));
        assert!(lines.contains(&("Duration", "30 min".into())));
        assert_eq!(lines[0].0, "Refreshes", "unknown gold is left out");
    }
}
