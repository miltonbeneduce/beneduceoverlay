//! Coverage of logged combat effects for the current catalog.

use crate::rules;
use bg_card_db::Card;

struct IdOnly<'a> {
    id: &'a str,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    Supported,
    Partial,
    Unsupported,
}

pub fn mechanic_status(card: &Card, mechanic: &str) -> Status {
    mechanic_status_by_id(&card.id, mechanic)
}

pub fn mechanic_status_by_id(card_id: &str, mechanic: &str) -> Status {
    use Status::*;
    let card = IdOnly { id: card_id };
    match mechanic {
        "TAUNT" | "DIVINE_SHIELD" | "REBORN" | "VENOMOUS" | "POISONOUS" | "WINDFURY"
        | "STEALTH" | "CLEAVE" | "RESILIENT" | "KEYWORD_RESILIENT" | "BACON_RESILIENT" => Supported,
        "DEATHRATTLE" => {
            if rules::deathrattle(card.id).is_some() || crate::has_season_15_combat_rule(card.id) {
                Supported
            } else {
                Unsupported
            }
        }
        "BACON_RALLY" => match rules::rally(card.id) {
            Some(_) => Supported,
            None => Unsupported,
        },
        "START_OF_COMBAT"
            if rules::has_start_of_combat(card.id)
                || crate::has_season_15_combat_rule(card.id)
                || matches!(card.id, "BG34_Giant_680" | "BG34_Giant_680_G") =>
        {
            Supported
        }
        "BACON_MISSION"
            if crate::has_season_15_combat_rule(card.id) || rules::shield_at_6_attack(card.id) =>
        {
            Supported
        }
        "TRIGGER_VISUAL"
            if crate::has_season_15_combat_rule(card.id)
                || rules::trigger_after_combat_only(card.id)
                || rules::immune_while_attacking(card.id)
                || rules::shield_at_6_attack(card.id)
                || rules::has_start_of_combat(card.id)
                || rules::on_reborn(card.id).is_some()
                || rules::on_summon(card.id, None).is_some()
                || rules::on_friendly_attack(card.id).is_some()
                || rules::on_friendly_death(card.id).is_some()
                || rules::on_friendly_kill(card.id).is_some()
                || rules::on_lose_shield(card.id).is_some()
                || rules::on_ally_stat_gain(card.id).is_some()
                || rules::on_friendly_taunt_attacked(card.id).is_some()
                || rules::on_take_damage(card.id).is_some()
                || rules::on_card_added_to_hand(card.id).is_some()
                || rules::on_battlecry_triggered(card.id).is_some()
                || rules::on_tavern_spell_cast(card.id).is_some()
                || rules::combat_stat_doubler(card.id).is_some()
                || rules::on_self_kill(card.id).is_some()
                || rules::on_blood_gem_effect(card.id).is_some()
                || rules::battlecry_extra_triggers(card.id) > 0
                || rules::spell_extra_casts(card.id) > 0
                || rules::excess_damage_cleave(card.id) > 0
                || rules::on_blood_gem(card.id) > 0
                || rules::on_demon_damage(card.id) > 0
                || rules::fish_copies(card.id) > 0
                || matches!(
                    rules::deathrattle(card.id).and_then(|dr| dr.friendly_effect),
                    Some(
                        crate::FriendlyDeathrattle::ReplayRememberedElements { .. }
                            | crate::FriendlyDeathrattle::ShowyCyclist { .. }
                    )
                ) =>
        {
            Supported
        }
        "InvisibleDeathrattle"
            if rules::eternal_knight(card.id, 0, 0).is_some()
                || rules::sanlayn_scribe(card.id, 0).is_some() =>
        {
            Supported
        }
        "AVENGE"
            if crate::has_season_15_combat_rule(card.id)
                || rules::avenge(card.id).is_some()
                || rules::eternal_tycoon(card.id, 0, 0).is_some() =>
        {
            Supported
        }
        "AURA"
            if rules::extra_deathrattles(card.id) > 0
                || rules::shield_dependent_taunt(card.id)
                || rules::on_friendly_death(card.id).is_some()
                || rules::deathrattle_scaling(card.id).is_some()
                || rules::battlecry_extra_triggers(card.id) > 0
                || rules::spell_extra_casts(card.id) > 0
                || rules::eternal_knight(card.id, 0, 0).is_some()
                || rules::is_automaton(card.id)
                || rules::sanlayn_scribe(card.id, 0).is_some()
                || rules::tavern_spell_aura(card.id) != (0, 0)
                || rules::targeted_spell_extra_casts(card.id) > 0
                || rules::tavern_spell_scaling(card.id).is_some() =>
        {
            Supported
        }
        _ => Unsupported,
    }
}

pub fn is_recruit_mechanic(mechanic: &str) -> bool {
    matches!(
        mechanic,
        "BATTLECRY"
            | "END_OF_TURN"
            | "END_OF_TURN_TRIGGER"
            | "BACON_SPELLCRAFT_ID"
            | "MAGNETIC"
            | "CHOOSE_ONE"
            | "DISCOVER"
            | "HAS_ACTIVATE_POWER"
            | "BACON_ELEMENTAL_INVOCATION"
            | "BACON_TIMEWARPED"
    )
}
