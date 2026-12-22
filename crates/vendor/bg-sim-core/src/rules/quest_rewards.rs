use crate::{CombatEffects, SideAvenge, SideAvengeEffect, SideStartEffect};
use bg_state_engine::{CombatSnapshot, EntityState, SideSnapshot};
use std::num::NonZeroU8;

pub(crate) const ECHOES_OF_ARGUS: &str = "BG27_Anomaly_802";
pub(crate) const CURSE_OF_AGGRAMAR: &str = "BG27_Anomaly_006";
pub(crate) const ELEVENTH_HOUR: &str = "BG27_Anomaly_575";
pub(crate) const INCUBATION_MUTATION: &str = "BG31_Anomaly_112";
pub(crate) const COLORFUL_CAMARADERIE: &str = "BG33_Anomaly_005";
pub(crate) const TURBULENT_TOMBS: &str = "BG27_Reward_803";
pub(crate) const TEMPORAL_TAMPERING: &str = "BG28_Reward_501";

pub(crate) const EVIL_TWIN: &str = "BG24_Reward_111";
pub(crate) const RIGHTEOUS_CHARGE: &str = "BG33_Reward_003";
pub(crate) const RITUAL_DAGGER: &str = "BG24_Reward_113";
pub(crate) const STAFF_OF_ORIGINATION: &str = "BG24_Reward_312";
pub(crate) const STOLEN_GOLD: &str = "BG24_Reward_109";
pub(crate) const THE_SMOKING_GUN: &str = "BG24_Reward_125";
pub(crate) const TUMBLING_DISASTER: &str = "BG28_Reward_505";
pub(crate) const VOLATILE_VENOM: &str = "BG24_Reward_364";
pub(crate) const VOLATILE_VENOM_ENCH: &str = "BG24_Reward_364e";
pub(crate) const BOOM_SQUAD: &str = "BG27_Reward_502";
pub(crate) const STABLE_AMALGAMATION: &str = "BG28_Reward_518";
pub(crate) const GILNEAN_WAR_HORN: &str = "BG27_Reward_802";
pub(crate) const RALLYING_CRY: &str = "BG33_Reward_021";

pub(crate) fn is_implemented(card_id: &str) -> bool {
    matches!(
        card_id,
        // Folded into `CombatEffects` and the damage cap by `observed::estimate`.
        ECHOES_OF_ARGUS
            | CURSE_OF_AGGRAMAR
            | ELEVENTH_HOUR
            | INCUBATION_MUTATION
            | COLORFUL_CAMARADERIE
            // The scenario can apply these opening anomalies; replay already has their results.
            | "BG27_Anomaly_726"
            | "BG27_Anomaly_560"
            | TURBULENT_TOMBS
            | TEMPORAL_TAMPERING
            | EVIL_TWIN
            | RIGHTEOUS_CHARGE
            | RITUAL_DAGGER
            | STAFF_OF_ORIGINATION
            | STOLEN_GOLD
            | THE_SMOKING_GUN
            | TUMBLING_DISASTER
            | VOLATILE_VENOM
            | VOLATILE_VENOM_ENCH
            | BOOM_SQUAD
            | STABLE_AMALGAMATION
            | GILNEAN_WAR_HORN
            | RALLYING_CRY
    )
}

fn count_card(entities: &[EntityState], card_id: &str) -> usize {
    entities
        .iter()
        .filter(|entity| entity.card_id.as_deref() == Some(card_id))
        .count()
}

fn count_side_card(side: &SideSnapshot, card_id: &str) -> usize {
    count_card(&side.quests, card_id) + count_card(&side.other, card_id)
}

pub(crate) fn apply_combat_effects(
    snapshot: &CombatSnapshot,
    side: &SideSnapshot,
    effects: &mut CombatEffects,
) {
    let echoes = count_card(&snapshot.anomalies, ECHOES_OF_ARGUS).min(1);
    let tombs = count_side_card(side, TURBULENT_TOMBS);
    effects.extra_deathrattle_triggers = effects
        .extra_deathrattle_triggers
        .saturating_add((echoes + tombs).min(8) as u8);
    effects.extra_battlecry_triggers = effects
        .extra_battlecry_triggers
        .saturating_add(count_side_card(side, GILNEAN_WAR_HORN).min(8) as u8);
    effects.extra_rally_triggers = effects
        .extra_rally_triggers
        .saturating_add(count_side_card(side, RALLYING_CRY).min(8) as u8);
    effects.tavern_spell_extra_casts = effects
        .tavern_spell_extra_casts
        .saturating_add(count_side_card(side, TEMPORAL_TAMPERING).min(8) as u8);

    if count_card(&snapshot.anomalies, INCUBATION_MUTATION) > 0 {
        effects.all_tribes_for_typeless = true;
    }
    if count_card(&snapshot.anomalies, COLORFUL_CAMARADERIE) > 0 {
        effects.all_tribes_for_buddies = true;
    }

    let smoking_gun = count_side_card(side, THE_SMOKING_GUN).min(8) as i32;
    effects.combat_aura.all_attack = effects
        .combat_aura
        .all_attack
        .saturating_add(4 * smoking_gun);

    let volatile_venom = count_side_card(side, VOLATILE_VENOM).min(8) as i32;
    if volatile_venom > 0 {
        effects.combat_aura.all_attack = effects
            .combat_aura
            .all_attack
            .saturating_add(7 * volatile_venom);
        effects.combat_aura.all_health = effects
            .combat_aura
            .all_health
            .saturating_add(7 * volatile_venom);
        effects.combat_aura.volatile_venom = true;
    }

    let tumbling = count_side_card(side, TUMBLING_DISASTER).min(8);
    if tumbling > 0 {
        let base = 4_u16.saturating_mul(tumbling as u16);
        effects.tumbling_disaster_bonus.0 = effects.tumbling_disaster_bonus.0.saturating_add(base);
        effects.tumbling_disaster_bonus.1 = effects.tumbling_disaster_bonus.1.saturating_add(base);
        effects.tumbling_disaster_avenge_stacks = effects
            .tumbling_disaster_avenge_stacks
            .saturating_add(tumbling as u8);
    }

    effects.ritual_dagger |= count_side_card(side, RITUAL_DAGGER) > 0;

    for entity in side.quests.iter().chain(&side.other) {
        let Some(card_id) = entity.card_id.as_deref() else {
            continue;
        };
        match card_id {
            EVIL_TWIN => effects.push_start_effect(SideStartEffect::EvilTwin),
            RIGHTEOUS_CHARGE => effects.push_start_effect(SideStartEffect::RighteousCharge),
            STAFF_OF_ORIGINATION => {
                effects.push_start_effect(SideStartEffect::StaffOfOrigination {
                    attack: 12,
                    health: 12,
                });
            }
            STOLEN_GOLD => effects.push_start_effect(SideStartEffect::StolenGold),
            BOOM_SQUAD => effects.push_side_avenge(SideAvenge {
                deaths: NonZeroU8::new(3).unwrap(),
                effect: SideAvengeEffect::DamageHighestHealthEnemy { damage: 10 },
            }),
            STABLE_AMALGAMATION => effects.push_side_avenge(SideAvenge {
                deaths: NonZeroU8::new(7).unwrap(),
                effect: SideAvengeEffect::SummonAmalgam5050,
            }),
            _ => {}
        }
    }
}

pub(crate) fn damage_cap_override(snapshot: &CombatSnapshot) -> Option<u8> {
    // Curse of Aggramar: heroes take 1 damage at a time.
    (count_card(&snapshot.anomalies, CURSE_OF_AGGRAMAR) > 0).then_some(1)
}
