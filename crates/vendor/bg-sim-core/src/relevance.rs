//! Combat relevance of every Battlegrounds card, generated from HearthstoneJSON text by
//! `tools/combat_relevance.py`. `Combat` means the card can change a fight that has already
//! started; the generator errs toward `Combat` when it cannot tell.

use std::{collections::HashMap, sync::OnceLock};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Relevance {
    Combat,
    /// Every combat clause starts with "Start of Combat" and finishes before the first attack,
    /// so a board captured at the first attack already contains the result.
    StartOfCombat,
    NoCombatEffect,
}

impl Relevance {
    /// Whether the effect still matters to a simulation that starts at the first attack.
    pub fn after_first_attack(self) -> bool {
        self == Self::Combat
    }
}

#[derive(Debug)]
pub struct Entry {
    pub kind: &'static str,
    pub relevance: Relevance,
    pub name: &'static str,
    pub reason: &'static str,
}

const TABLE: &str = include_str!("../data/combat_relevance.tsv");

pub fn lookup(card_id: &str) -> Option<&'static Entry> {
    static MAP: OnceLock<HashMap<&'static str, Entry>> = OnceLock::new();
    MAP.get_or_init(|| {
        TABLE
            .lines()
            .filter(|line| !line.starts_with('#'))
            .filter_map(|line| {
                let mut fields = line.split('\t');
                let id = fields.next()?;
                let kind = fields.next()?;
                let relevance = match fields.next()? {
                    "combat" => Relevance::Combat,
                    "start_of_combat" => Relevance::StartOfCombat,
                    "no_combat_effect" => Relevance::NoCombatEffect,
                    _ => return None,
                };
                let name = fields.next()?;
                let reason = fields.next().unwrap_or_default();
                Some((
                    id,
                    Entry {
                        kind,
                        relevance,
                        name,
                        reason,
                    },
                ))
            })
            .collect()
    })
    .get(card_id)
}

/// Non-minion entities whose combat effect the simulator models from the log.
pub fn implemented(card_id: &str) -> bool {
    crate::rules::non_minion_implemented(card_id)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn table_loads_and_classifies_known_cards() {
        let water = lookup("BG22_HERO_001p_t3").unwrap();
        assert_eq!(water.relevance, Relevance::StartOfCombat);
        let gold = lookup("BG30_MagicItem_998").unwrap();
        assert_eq!(gold.relevance, Relevance::NoCombatEffect);
        assert!(lookup("NOT_A_CARD").is_none());
        let lightning = lookup("BG22_HERO_001p_t4").unwrap();
        assert_eq!(lightning.relevance, Relevance::StartOfCombat);
        assert!(!lightning.relevance.after_first_attack());
        // Start of Combat attacks happen after the capture point, so they stay `Combat`.
        assert_eq!(lookup("BG28_904").unwrap().relevance, Relevance::Combat);
    }
}
