pub(crate) mod buddies;
pub(crate) mod hero_powers;
pub(crate) mod minions;
pub(crate) mod quest_rewards;
pub(crate) mod spells_enchantments;
pub(crate) mod trinkets;

use crate::{
    Avenge, BattlecryEffect, CombatStatDoubler, Deathrattle, EternalKnight, InHandStartOfCombat,
    OnAllyStatGainEffect, OnBattlecryEffect, OnBloodGemEffect, OnFriendlyAttackEffect,
    OnFriendlyDeathEffect, OnFriendlyKillEffect, OnFriendlyTauntAttackedEffect, OnHandAddEffect,
    OnLoseShieldEffect, OnRebornEffect, OnSelfKillEffect, OnSummonEffect, OnTakeDamageEffect,
    OnTavernSpellEffect, RallyEffect, SanlaynScribe, StartOfCombat, StartOfCombatRule, Tribe,
};

pub(crate) use spells_enchantments::INVULNERABILITY;

pub(crate) fn non_minion_implemented(card_id: &str) -> bool {
    trinkets::is_implemented(card_id)
        || hero_powers::is_implemented(card_id)
        || quest_rewards::is_implemented(card_id)
        || spells_enchantments::is_implemented(card_id)
}

pub(crate) fn start_of_combat(
    card_id: &str,
    script_num_1: Option<i64>,
    script_num_2: Option<i64>,
) -> Option<StartOfCombat> {
    minions::start_of_combat(card_id, script_num_1, script_num_2)
        .or_else(|| buddies::start_of_combat(card_id, script_num_1, script_num_2))
}

pub(crate) fn start_of_combat_rule(card_id: &str) -> Option<StartOfCombatRule> {
    minions::start_of_combat_rule(card_id).or_else(|| buddies::start_of_combat_rule(card_id))
}

pub(crate) fn start_of_combat_rule_with_tags(
    card_id: &str,
    script_num_1: Option<i64>,
    script_num_2: Option<i64>,
) -> Option<StartOfCombatRule> {
    if matches!(card_id, "BG31_810" | "BG31_810_G") {
        let base = if card_id.ends_with("_G") { 8 } else { 4 };
        let stat = |raw: Option<i64>| {
            raw.filter(|&v| v > 0)
                .map_or(base, |v| u16::try_from(v).unwrap_or(u16::MAX))
        };
        return Some(StartOfCombatRule::BuffTribe {
            tribe: Tribe::Elemental,
            attack: stat(script_num_1),
            health: stat(script_num_2),
            other_only: true,
        });
    }
    if matches!(card_id, "BG34_Giant_675" | "BG34_Giant_675_G") {
        let stat = |raw: Option<i64>| {
            raw.filter(|&v| v > 0)
                .map_or(0, |v| u16::try_from(v).unwrap_or(u16::MAX))
        };
        return Some(StartOfCombatRule::BuffSelf {
            attack: stat(script_num_1),
            health: stat(script_num_2),
        });
    }
    start_of_combat_rule(card_id)
}

pub(crate) fn has_start_of_combat(card_id: &str) -> bool {
    start_of_combat(card_id, None, None).is_some()
        || start_of_combat_rule(card_id).is_some()
        || in_hand_soc(card_id).is_some()
}

pub(crate) fn rally(card_id: &str) -> Option<RallyEffect> {
    minions::rally(card_id).or_else(|| buddies::rally(card_id))
}

pub(crate) fn rally_with_tags(
    card_id: &str,
    script_num_1: Option<i64>,
    script_num_2: Option<i64>,
) -> Option<RallyEffect> {
    minions::rally_with_tags(card_id, script_num_1, script_num_2)
        .or_else(|| buddies::rally(card_id))
}

/// Fixed on-death effects evaluated from the observed board at the first attack.
pub(crate) fn deathrattle(card_id: &str) -> Option<Deathrattle> {
    minions::deathrattle(card_id)
        .or_else(|| buddies::deathrattle(card_id))
        .or_else(|| hero_powers::token_deathrattle(card_id))
}

pub(crate) fn extra_deathrattles(card_id: &str) -> u8 {
    minions::extra_deathrattles(card_id).max(buddies::extra_deathrattles(card_id))
}

pub(crate) fn shield_dependent_taunt(card_id: &str) -> bool {
    minions::shield_dependent_taunt(card_id)
}

pub(crate) fn eternal_knight(
    card_id: &str,
    deaths: u32,
    undead_attack_bonus: u32,
) -> Option<EternalKnight> {
    minions::eternal_knight(card_id, deaths, undead_attack_bonus)
}

pub(crate) fn eternal_tycoon(
    card_id: &str,
    deaths: u32,
    undead_attack_bonus: u32,
) -> Option<Avenge> {
    minions::eternal_tycoon(card_id, deaths, undead_attack_bonus)
}

pub(crate) fn avenge(card_id: &str) -> Option<Avenge> {
    minions::avenge(card_id).or_else(|| buddies::avenge(card_id))
}

/// Cards whose triggered text only acts after the fight ends ("permanently keep ... gained in
/// combat"); their remaining combat part is keywords, which the log shows as tags.
pub(crate) fn trigger_after_combat_only(card_id: &str) -> bool {
    minions::trigger_after_combat_only(card_id)
        || buddies::trigger_after_combat_only(card_id)
        || hero_powers::trigger_after_combat_only(card_id)
}

pub(crate) fn triggered_divine_shield(card_id: &str, attack: i32) -> bool {
    minions::triggered_divine_shield(card_id, attack)
}

pub(crate) fn shield_at_6_attack(card_id: &str) -> bool {
    minions::shield_at_6_attack(card_id)
}

pub(crate) fn enchantment_deathrattle(card_id: &str) -> Option<Deathrattle> {
    spells_enchantments::enchantment_deathrattle(card_id)
}

pub(crate) fn on_reborn(card_id: &str) -> Option<OnRebornEffect> {
    minions::on_reborn(card_id).or_else(|| buddies::on_reborn(card_id))
}

pub(crate) fn on_summon(card_id: &str, script_num_2: Option<i64>) -> Option<OnSummonEffect> {
    minions::on_summon(card_id, script_num_2).or_else(|| buddies::on_summon(card_id, script_num_2))
}

pub(crate) fn on_summon_with_tags(
    card_id: &str,
    script_num_1: Option<i64>,
    script_num_2: Option<i64>,
) -> Option<OnSummonEffect> {
    minions::on_summon_with_tags(card_id, script_num_1, script_num_2)
        .or_else(|| buddies::on_summon(card_id, script_num_2))
}

pub(crate) fn on_friendly_attack(card_id: &str) -> Option<OnFriendlyAttackEffect> {
    minions::on_friendly_attack(card_id).or_else(|| buddies::on_friendly_attack(card_id))
}

pub(crate) fn on_friendly_death(card_id: &str) -> Option<OnFriendlyDeathEffect> {
    minions::on_friendly_death(card_id).or_else(|| buddies::on_friendly_death(card_id))
}

pub(crate) fn on_lose_shield(card_id: &str) -> Option<OnLoseShieldEffect> {
    minions::on_lose_shield(card_id).or_else(|| buddies::on_lose_shield(card_id))
}

pub(crate) fn on_take_damage(card_id: &str) -> Option<OnTakeDamageEffect> {
    minions::on_take_damage(card_id).or_else(|| buddies::on_take_damage(card_id))
}

pub(crate) fn on_friendly_kill(card_id: &str) -> Option<OnFriendlyKillEffect> {
    minions::on_friendly_kill(card_id).or_else(|| buddies::on_friendly_kill(card_id))
}

pub(crate) fn on_ally_stat_gain(card_id: &str) -> Option<OnAllyStatGainEffect> {
    minions::on_ally_stat_gain(card_id).or_else(|| buddies::on_ally_stat_gain(card_id))
}

pub(crate) fn on_friendly_taunt_attacked(card_id: &str) -> Option<OnFriendlyTauntAttackedEffect> {
    minions::on_friendly_taunt_attacked(card_id)
        .or_else(|| buddies::on_friendly_taunt_attacked(card_id))
}

pub(crate) fn on_card_added_to_hand(card_id: &str) -> Option<OnHandAddEffect> {
    minions::on_card_added_to_hand(card_id).or_else(|| buddies::on_card_added_to_hand(card_id))
}

pub(crate) fn on_battlecry_triggered(card_id: &str) -> Option<OnBattlecryEffect> {
    minions::on_battlecry_triggered(card_id).or_else(|| buddies::on_battlecry_triggered(card_id))
}

pub(crate) fn on_tavern_spell_cast(card_id: &str) -> Option<OnTavernSpellEffect> {
    minions::on_tavern_spell_cast(card_id)
}

pub(crate) fn on_self_kill(card_id: &str) -> Option<OnSelfKillEffect> {
    minions::on_self_kill(card_id)
}

pub(crate) fn combat_stat_doubler(card_id: &str) -> Option<CombatStatDoubler> {
    minions::combat_stat_doubler(card_id)
        .or_else(|| spells_enchantments::combat_stat_doubler(card_id))
}

pub(crate) fn tavern_spell_aura(card_id: &str) -> (u16, u16) {
    minions::tavern_spell_aura(card_id)
}

pub(crate) fn targeted_spell_extra_casts(card_id: &str) -> u8 {
    minions::targeted_spell_extra_casts(card_id)
}

pub(crate) fn tavern_spell_scaling(card_id: &str) -> Option<(u16, u16)> {
    minions::tavern_spell_scaling(card_id)
        .or_else(|| spells_enchantments::tavern_spell_scaling(card_id))
}

pub(crate) fn is_buddy(card_id: &str) -> bool {
    card_id.contains("_Buddy")
}

pub(crate) fn is_flighty_scout(card_id: &str) -> bool {
    matches!(card_id, "BG32_330" | "BG32_330_G")
}

pub(crate) fn is_brann(card_id: &str) -> bool {
    matches!(card_id, "BG_LOE_077" | "TB_BaconUps_045")
}

pub(crate) fn is_magnetic(card_id: &str) -> bool {
    matches!(
        card_id.strip_suffix("_G").unwrap_or(card_id),
        "BG26_146" | "BG26_147" | "BG35_341" | "BGDUO31_211" | "BG_BOT_911" | "BG_DEEP_015"
    )
}

pub(crate) fn enchantment_rally(card_id: &str) -> Option<RallyEffect> {
    spells_enchantments::enchantment_rally(card_id)
}

pub(crate) fn enchantment_start_of_combat_rule(card_id: &str) -> Option<StartOfCombatRule> {
    spells_enchantments::enchantment_start_of_combat_rule(card_id)
}

pub(crate) fn deathrattle_scaling(card_id: &str) -> Option<(u16, u16)> {
    minions::deathrattle_scaling(card_id)
        .or_else(|| buddies::deathrattle_scaling(card_id))
        .or_else(|| spells_enchantments::deathrattle_scaling(card_id))
}

pub(crate) fn deathrattle_warband_scaling(
    card_id: &str,
    script_num_1: Option<i64>,
    script_num_2: Option<i64>,
) -> Option<(u16, u16)> {
    minions::deathrattle_warband_scaling(card_id, script_num_1, script_num_2)
}

pub(crate) fn other_tribe_attack_aura(card_id: &str) -> Option<(Tribe, u16)> {
    minions::other_tribe_attack_aura(card_id)
}

pub(crate) fn untagged_cleave(card_id: &str) -> bool {
    minions::untagged_cleave(card_id)
}

pub(crate) fn immune_while_attacking(card_id: &str) -> bool {
    minions::immune_while_attacking(card_id)
        || buddies::immune_while_attacking(card_id)
        || hero_powers::token_immune_while_attacking(card_id)
}

pub(crate) fn excess_damage_cleave(card_id: &str) -> u8 {
    minions::excess_damage_cleave(card_id)
}

pub(crate) fn is_beetle(card_id: &str) -> bool {
    spells_enchantments::is_beetle(card_id)
}

pub(crate) fn on_blood_gem(card_id: &str) -> u8 {
    minions::on_blood_gem(card_id)
}

pub(crate) fn on_demon_damage(card_id: &str) -> u8 {
    minions::on_demon_damage(card_id)
}

pub(crate) fn fish_copies(card_id: &str) -> u8 {
    hero_powers::fish_copies(card_id)
}

pub(crate) fn is_whelp(card_id: &str, name_and_races: Option<(&str, &[String])>) -> bool {
    matches!(
        card_id,
        "BG22_HERO_305t"
            | "BG22_HERO_305t_G"
            | "BG24_300"
            | "BG24_300_G"
            | "BG33_924"
            | "BG33_924_G"
            | "BG34_402"
            | "BG34_402_G"
            | "BG34_630t"
            | "BG34_630_Gt"
            | "BG34_631"
            | "BG34_631_G"
            | "BG34_Giant_091"
            | "BG34_Giant_091_G"
    ) || name_and_races.is_some_and(|(name, races)| {
        races.iter().any(|race| race == "DRAGON")
            && name.contains("Whelp")
            && !name.contains("Smuggler")
            && !matches!(card_id, "BG22_HERO_305_Buddy" | "BG22_HERO_305_Buddy_G")
    })
}

pub(crate) fn is_sky_pirate(card_id: &str, name: Option<&str>) -> bool {
    matches!(card_id, "BGS_061t" | "TB_BaconUps_141t") || name == Some("Sky Pirate")
}

pub(crate) fn is_fishbait(card_id: &str, name: Option<&str>) -> bool {
    matches!(card_id, "BG36_205" | "BG36_205_G") || name == Some("Fishbait")
}

pub(crate) fn cannot_be_salvaged(card_id: &str) -> bool {
    matches!(card_id, "BG31_999" | "BG31_999_G")
}

pub(crate) fn is_scrapsmith(card_id: &str) -> bool {
    matches!(card_id, "BG24_707" | "BG24_707_G")
}

pub(crate) fn is_automaton(card_id: &str) -> bool {
    matches!(card_id, "BG_TTN_401" | "BG_TTN_401_G")
}

pub(crate) fn is_volumizer(card_id: &str) -> bool {
    matches!(
        card_id,
        "BG34_170t" | "BG34_170t_G" | "BG34_170t2" | "BG34_170t2_G" | "BG34_170t3" | "BG34_170t3_G"
    )
}

pub(crate) fn has_battlecry(catalog_has_battlecry: bool, entity_has_battlecry: bool) -> bool {
    catalog_has_battlecry || entity_has_battlecry
}

pub(crate) fn battlecry_extra_triggers(card_id: &str) -> u8 {
    minions::battlecry_extra_triggers(card_id)
}

pub(crate) fn spell_extra_casts(card_id: &str) -> u8 {
    minions::spell_extra_casts(card_id)
}

pub(crate) fn sanlayn_scribe(card_id: &str, deaths: u32) -> Option<SanlaynScribe> {
    minions::sanlayn_scribe(card_id, deaths)
}

pub(crate) fn on_blood_gem_effect(card_id: &str) -> Option<OnBloodGemEffect> {
    minions::on_blood_gem_effect(card_id)
}

pub(crate) fn battlecry_effect(card_id: &str) -> Option<BattlecryEffect> {
    minions::battlecry_effect(card_id)
}

pub(crate) fn in_hand_soc(card_id: &str) -> Option<InHandStartOfCombat> {
    minions::in_hand_soc(card_id)
}
