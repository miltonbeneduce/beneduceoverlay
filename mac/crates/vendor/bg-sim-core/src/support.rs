//! One support status per Battlegrounds card for a simulation that starts at the first attack.

use crate::{
    coverage::{Status, is_recruit_mechanic, mechanic_status_by_id},
    relevance::{self, Relevance},
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Support {
    /// Every combat effect of the card is simulated.
    Implemented,
    /// Some combat effects are simulated, others are not.
    Partial,
    /// Start of Combat only: already applied to the board captured at the first attack.
    BeforeFirstAttack,
    /// Nothing on the card can change a fight once it started.
    NoCombatEffect,
    /// The card has a combat effect the simulator leaves out.
    Missing,
}

impl Support {
    pub fn label(self) -> &'static str {
        match self {
            Self::Implemented => "implemented",
            Self::Partial => "partial",
            Self::BeforeFirstAttack => "applied before first attack",
            Self::NoCombatEffect => "no_combat_effect",
            Self::Missing => "missing",
        }
    }

    /// Whether a fight with this card can enter the audit gate.
    pub fn simulated(self) -> bool {
        matches!(
            self,
            Self::Implemented | Self::BeforeFirstAttack | Self::NoCombatEffect
        )
    }
}

/// Status and a short reason. `kind` is the HearthstoneJSON `type`.
pub fn status(card_id: &str, kind: &str, mechanics: &[String]) -> (Support, String) {
    let Some(entry) = relevance::lookup(card_id) else {
        return (Support::Missing, "not classified".into());
    };
    if kind != "MINION" && relevance::implemented(card_id) {
        return (Support::Implemented, entry.reason.into());
    }
    if entry.relevance == Relevance::NoCombatEffect {
        return (Support::NoCombatEffect, entry.reason.into());
    }
    if kind != "MINION" {
        if entry.relevance == Relevance::StartOfCombat {
            return (Support::BeforeFirstAttack, entry.reason.into());
        }
        if card_id == crate::observed::WINGMEN {
            return (
                Support::Partial,
                "Replay support requires matching opening boards, attributable edge buffs and a confirmed opening attack or empty enemy board".into(),
            );
        }
        if card_id == crate::observed::FRAGRANT_PHYLACTERY {
            return (
                Support::Partial,
                "The combat estimate requires the logged Impending Sacrifice carrier and its stats"
                    .into(),
            );
        }
        if card_id == crate::observed::TENTACULAR {
            return (
                Support::Partial,
                "Replays require a ready power with a logged size on a full board, or a linked Tentacle after the summon".into(),
            );
        }
        if card_id == crate::observed::LOCK_AND_LOAD {
            return (
                Support::Partial,
                "Replays and pre-combat simulation require the stored target entity in the snapshot or an already-fired opener".into(),
            );
        }
        if card_id == crate::rules::hero_powers::BROODMOTHER {
            return (
                Support::Partial,
                "Combat Avenge (4) summoning is simulated, but multi-turn permanent scaling tags are not decoded".into(),
            );
        }
        if card_id == crate::rules::trinkets::SOUL_FERMENTER {
            return (
                Support::Partial,
                "Pre-combat Start of Combat destruction and resummon is simulated, but first-attack snapshots require carryover reconstruction".into(),
            );
        }
        return (Support::Missing, entry.reason.into());
    }
    if crate::rules::untagged_cleave(card_id) || crate::rules::immune_while_attacking(card_id) {
        return (Support::Implemented, entry.reason.into());
    }
    let effects: Vec<_> = mechanics
        .iter()
        .filter(|mechanic| !is_recruit_mechanic(mechanic))
        .map(|mechanic| (mechanic.as_str(), mechanic_status_by_id(card_id, mechanic)))
        .collect();
    if effects.is_empty() {
        if entry.relevance == Relevance::StartOfCombat {
            return (
                if crate::rules::has_start_of_combat(card_id) {
                    Support::Implemented
                } else {
                    Support::BeforeFirstAttack
                },
                entry.reason.into(),
            );
        }
        return (
            Support::Missing,
            format!("untagged combat text: {}", entry.reason),
        );
    }
    let list = |status: Status| {
        effects
            .iter()
            .filter(|(_, effect)| *effect == status)
            .map(|(mechanic, _)| *mechanic)
            .collect::<Vec<_>>()
            .join(", ")
    };
    let supported = list(Status::Supported);
    let partial = list(Status::Partial);
    let missing = list(Status::Unsupported);
    if missing.is_empty() && partial.is_empty() {
        return (Support::Implemented, format!("simulated: {supported}"));
    }
    if entry.relevance == Relevance::StartOfCombat {
        return (Support::BeforeFirstAttack, entry.reason.into());
    }
    let support = if supported.is_empty() && partial.is_empty() {
        Support::Missing
    } else {
        Support::Partial
    };
    let mut detail = Vec::new();
    for (label, tags) in [
        ("simulated", supported),
        ("partial", partial),
        ("missing", missing),
    ] {
        if !tags.is_empty() {
            detail.push(format!("{label}: {tags}"));
        }
    }
    if support != Support::Implemented {
        detail.push(entry.reason.to_owned());
    }
    (support, detail.join(" · "))
}
