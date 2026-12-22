use crate::{CombatEffects, Deity, DeityKind, Keyword, Minion, rules};
use anyhow::{Context, Result, ensure};
use bg_card_db::Card;
use bg_state_engine::{Combat, CombatSide, Fighter};
use serde::Serialize;

pub struct ObservedMinion<'a> {
    pub name: &'a str,
    pub(super) card_id: Option<&'a str>,
    pub stats: Minion,
    pub tier: Option<u8>,
    pub(super) card_known: bool,
    script_num_1: Option<i64>,
    script_num_2: Option<i64>,
    pub(super) unmodeled_effects: Vec<String>,
}

impl ObservedMinion<'_> {
    pub(super) fn apply_season_15_card_rules(&mut self) {
        let Some(id) = self.card_id else {
            return;
        };
        crate::apply_season_15_card_rules(id, &mut self.stats);
        if matches!(id, "BG35_602" | "BG35_602_G")
            && let (Some(logged), Some(crate::OnSummonEffect::LurkingLeviathan { bonus, .. })) = (
                self.script_num_2
                    .and_then(|v| i32::try_from(v).ok())
                    .filter(|&v| v > 0),
                &mut self.stats.on_summon,
            )
        {
            *bonus = logged;
        }
        if matches!(id, "BG37_019" | "BG37_019_G")
            && let Some(crate::OnLoseShieldEffect::BuffWarband { attack, health }) =
                &mut self.stats.on_lose_shield
        {
            if let Some(a) = self
                .script_num_1
                .and_then(|v| u16::try_from(v).ok())
                .filter(|&v| v > 0)
            {
                *attack = a;
            }
            if let Some(h) = self
                .script_num_2
                .and_then(|v| u16::try_from(v).ok())
                .filter(|&v| v > 0)
            {
                *health = h;
            }
        }
        if matches!(id, "BG37_014" | "BG37_014_G")
            && let Some(crate::FriendlyDeathrattle::BuffElementalsByPlayed {
                base_attack,
                base_health,
                per_elemental_attack,
                per_elemental_health,
            }) = self
                .stats
                .deathrattle
                .as_mut()
                .and_then(|dr| dr.friendly_effect.as_mut())
        {
            if let Some(a) = self
                .script_num_1
                .and_then(|v| u16::try_from(v).ok())
                .filter(|&v| v > 0)
            {
                *base_attack = a;
                *per_elemental_attack = 0;
            }
            if let Some(h) = self
                .script_num_2
                .and_then(|v| u16::try_from(v).ok())
                .filter(|&v| v > 0)
            {
                *base_health = h;
                *per_elemental_health = 0;
            }
        }
        if matches!(id, "BG37_Giant_894" | "BG37_Giant_894_G")
            && let Some(crate::FriendlyDeathrattle::BuffEachTribe { attack, health }) = self
                .stats
                .deathrattle
                .as_mut()
                .and_then(|dr| dr.friendly_effect.as_mut())
        {
            if let Some(a) = self
                .script_num_1
                .and_then(|v| u16::try_from(v).ok())
                .filter(|&v| v > 0)
            {
                *attack = a;
            }
            if let Some(h) = self
                .script_num_2
                .and_then(|v| u16::try_from(v).ok())
                .filter(|&v| v > 0)
            {
                *health = h;
            }
        }
        if matches!(id, "BG37_400" | "BG37_400_G")
            && let Some(mission) = &mut self.stats.combat_mission
            && let Some(rem) = self.script_num_1.and_then(|v| u16::try_from(v).ok())
        {
            mission.remaining = rem;
        }
        if crate::has_season_15_combat_rule(id) {
            let has_dr = self.stats.deathrattle.is_some();
            let has_avenge = self.stats.avenge.is_some();
            let has_soc = self.stats.start_of_combat_rule.is_some();
            let has_mission = self.stats.combat_mission.is_some();
            let has_trigger = has_soc
                || has_mission
                || self.stats.on_summon.is_some()
                || self.stats.on_excess_summon.is_some()
                || self.stats.on_bonus_keyword_gained.is_some()
                || self.stats.on_lose_shield.is_some()
                || self.stats.on_attacked.is_some()
                || self.stats.on_ally_stat_gain.is_some()
                || self.stats.on_friendly_death.is_some()
                || self.stats.on_tavern_spell_cast.is_some()
                || self.stats.on_friendly_attack.is_some()
                || self.stats.shield_prevented_attack_mult > 0;
            self.unmodeled_effects
                .retain(|reason| match reason.as_str() {
                    "Deathrattle" => !has_dr,
                    "Avenge" | "Avenge activity unavailable" => !has_avenge,
                    "Opening sequence" => !has_soc,
                    "BACON_MISSION" => !has_mission,
                    "Triggered card effect" => !has_trigger,
                    _ => true,
                });
        }
    }
}

pub(super) const SECRET_DEITY: &str = "BG_OldGod";

/// The side's Secret Deity as the simulator models it, `Ok(None)` without one, or why it
/// cannot be modelled.
pub fn secret_deity(side: &bg_state_engine::SideSnapshot) -> Result<Option<Deity>, &'static str> {
    let Some(deity) = secret_deity_raw(side)? else {
        return Ok(None);
    };
    if deity.kind == DeityKind::YShaarj && deity.remaining < 4 {
        return Err("Aberrations died before the first attack; Y'Shaarj would copy them");
    }
    Ok(Some(deity))
}

pub(super) fn secret_deity_raw(
    side: &bg_state_engine::SideSnapshot,
) -> Result<Option<Deity>, &'static str> {
    let Some(secret) = side.other.iter().find(|entity| {
        entity.card_id.as_deref() == Some(SECRET_DEITY) && entity.zone.as_deref() == Some("SECRET")
    }) else {
        return Ok(None);
    };
    let dbf_id = secret
        .tag_i64("TAG_SCRIPT_DATA_NUM_6")
        .or_else(|| secret.tag_i64("BACON_EVOLUTION_CARD_ID"))
        .or_else(|| secret.tag_i64("2519"));
    let (kind, golden) = match dbf_id {
        Some(132532) => (DeityKind::YShaarj, false),
        Some(134634) => (DeityKind::YShaarj, true),
        Some(130610) => (DeityKind::CThun, false),
        Some(134633) => (DeityKind::CThun, true),
        Some(132510) => (DeityKind::NZoth, false),
        Some(135991) => (DeityKind::NZoth, true),
        _ => return Err("Deity of this Secret Deity is not modelled"),
    };
    let default_remaining = if kind == DeityKind::NZoth { 3 } else { 4 };
    let remaining = secret
        .tag_i64("TAG_SCRIPT_DATA_NUM_1")
        .unwrap_or(default_remaining);
    if remaining <= 0 || secret.tag_i64("EXHAUSTED") == Some(1) {
        // Already awakened this combat, before the first attack.
        return Ok(None);
    }
    let player = side.player.as_ref();
    let stat = |overwrite: &str, player_tags: &[&str], script: &str| {
        secret
            .tag_i64(overwrite)
            .filter(|&v| v > 0)
            .or_else(|| {
                player.and_then(|player| {
                    player_tags
                        .iter()
                        .find_map(|tag| player.tag_i64(tag))
                        .filter(|&v| v > 0)
                })
            })
            .or_else(|| secret.tag_i64(script).filter(|&v| v > 0))
            .unwrap_or(1)
    };
    let attack = stat(
        "BACON_EVOLUTION_CARD_OVERWRITE_ATK",
        &["BACON_OLD_GOD_ATTACK", "4914"],
        "TAG_SCRIPT_DATA_NUM_2",
    );
    let health = stat(
        "BACON_EVOLUTION_CARD_OVERWRITE_HEALTH",
        &["BACON_OLD_GOD_HEALTH", "4915"],
        "TAG_SCRIPT_DATA_NUM_3",
    );
    Ok(Some(Deity {
        kind,
        golden,
        remaining: remaining.min(4) as u8,
        attack: attack.clamp(0, i64::from(i32::MAX)) as i32,
        health: health.clamp(1, i64::from(i32::MAX)) as i32,
    }))
}

pub(super) fn has_card(entities: &[bg_state_engine::EntityState], card_id: &str) -> usize {
    entities
        .iter()
        .filter(|entity| entity.card_id.as_deref() == Some(card_id))
        .count()
}

/// Combat effects of one side read from the first-attack snapshot.
pub fn combat_effects(
    snapshot: &bg_state_engine::CombatSnapshot,
    side: &bg_state_engine::SideSnapshot,
) -> CombatEffects {
    let mut effects = CombatEffects::default();
    rules::quest_rewards::apply_combat_effects(snapshot, side, &mut effects);
    rules::hero_powers::apply_combat_effects(snapshot, side, &mut effects);
    rules::trinkets::apply_combat_effects(side, &mut effects);
    rules::spells_enchantments::apply_combat_effects(side, &mut effects);
    effects
}

pub(super) fn side_beetle_bonus(
    fighter: Fighter,
    side: Option<&bg_state_engine::SideSnapshot>,
) -> (u32, u32) {
    if let (Some(atk), Some(hp)) = (fighter.beetle_attack_bonus, fighter.beetle_health_bonus) {
        return (atk, hp);
    }
    if let Some(side) = side {
        for entity in side.minions.iter().chain(&side.other) {
            if matches!(
                entity.card_id.as_deref(),
                Some(
                    "BG31_801"
                        | "BG31_801_G"
                        | "BG31_803"
                        | "BG31_803_G"
                        | "BG31_809"
                        | "BG31_809_G"
                        | "BG36_209"
                        | "BG36_209_G"
                        | "BG28_603"
                )
            ) && let (Some(atk), Some(hp)) = (
                entity.tag_i64("TAG_SCRIPT_DATA_NUM_1"),
                entity.tag_i64("TAG_SCRIPT_DATA_NUM_2"),
            ) && atk >= 2
                && hp >= 2
            {
                return (
                    u32::try_from(atk - 2).unwrap_or_default(),
                    u32::try_from(hp - 2).unwrap_or_default(),
                );
            }
        }
    }
    (0, 0)
}

pub(super) fn side_tasty_lobster_level(side: Option<&bg_state_engine::SideSnapshot>) -> u32 {
    let Some(side) = side else {
        return 0;
    };
    if let Some(level) = side
        .player
        .as_ref()
        .and_then(|player| player.tag_i64("4803"))
        .and_then(|v| u32::try_from(v).ok())
    {
        return level;
    }
    for entity in &side.minions {
        let base_hp = match entity.card_id.as_deref() {
            Some("BG36_202") => 1_i64,
            Some("BG36_202_G") => 2_i64,
            _ => continue,
        };
        if let Some(hp) = entity
            .tag_i64("TAG_SCRIPT_DATA_NUM_2")
            .filter(|&v| v >= base_hp)
        {
            return u32::try_from((hp / base_hp).saturating_sub(1)).unwrap_or(0);
        }
    }
    0
}

pub(super) fn side_deathrattles_triggered(side: Option<&bg_state_engine::SideSnapshot>) -> u32 {
    let Some(side) = side else {
        return 0;
    };
    side.minions
        .iter()
        .chain(&side.other)
        .flat_map(|entity| &entity.enchantments)
        .filter_map(|effect| {
            matches!(
                effect.card_id.as_deref(),
                Some("BG36_MidGameEffect_000t29e" | "BG36_MidGameEffect_000t29te")
            )
            .then(|| effect.script_num(2))
            .flatten()
            .and_then(|value| u32::try_from(value).ok())
        })
        .max()
        .unwrap_or(0)
}

fn lookup_card<'a>(cards: &'a [Card], card_id: &str) -> Option<&'a Card> {
    cards
        .binary_search_by_key(&card_id, |card| card.id.as_str())
        .ok()
        .map(|index| &cards[index])
}

fn lookup_golden_card<'a>(cards: &'a [Card], card: &'a Card) -> Option<&'a Card> {
    let golden_dbf = card.golden_dbf_id?;
    let suffixed = format!("{}_G", card.id);
    if let Some(exact) =
        lookup_card(cards, &suffixed).filter(|candidate| candidate.dbf_id == golden_dbf)
    {
        return Some(exact);
    }
    cards
        .iter()
        .find(|candidate| candidate.dbf_id == golden_dbf)
}

pub(super) fn enchantment_deathrattle_with_trinket_drs(
    card_id: &str,
) -> Option<crate::Deathrattle> {
    crate::rules::enchantment_deathrattle(card_id)
}

fn is_whelp_minion(id: Option<&str>, card: Option<&Card>) -> bool {
    let cid = id.unwrap_or_default();
    crate::rules::is_whelp(cid, card.map(|c| (c.name.as_str(), c.races.as_slice())))
}

fn is_sky_pirate_minion(id: Option<&str>, card: Option<&Card>) -> bool {
    crate::rules::is_sky_pirate(id.unwrap_or_default(), card.map(|c| c.name.as_str()))
}

fn is_fishbait_minion(id: Option<&str>, card: Option<&Card>) -> bool {
    crate::rules::is_fishbait(id.unwrap_or_default(), card.map(|c| c.name.as_str()))
}

fn cannot_be_salvaged_minion(id: Option<&str>) -> bool {
    id.is_some_and(crate::rules::cannot_be_salvaged)
}

fn minion_has_battlecry(
    card: Option<&Card>,
    entity: Option<&bg_state_engine::EntityState>,
) -> bool {
    crate::rules::has_battlecry(
        card.is_some_and(|c| c.mechanics.iter().any(|tag| tag == "BATTLECRY")),
        entity.is_some_and(|e| e.tag_i64("BATTLECRY") == Some(1)),
    )
}

fn is_golden_minion(
    observed_golden: Option<bool>,
    id: Option<&str>,
    card: Option<&Card>,
    entity: Option<&bg_state_engine::EntityState>,
) -> bool {
    observed_golden == Some(true)
        || entity.is_some_and(|entity| entity.tag_i64("PREMIUM") == Some(1))
        || card.is_some_and(|card| card.normal_dbf_id.is_some())
        || id.is_some_and(|id| {
            id.ends_with("_G") || id.ends_with("_Gt") || id.starts_with("TB_BaconUps_")
        })
}

fn blood_gem_stats_from_enchantments(enchantments: &[bg_state_engine::EntityState]) -> (i32, i32) {
    let mut attack = 0_i32;
    let mut health = 0_i32;
    for effect in enchantments {
        if matches!(effect.card_id.as_deref(), Some("BG20_GEMe2" | "BG20_GEMe")) {
            let atk = effect
                .script_num(1)
                .and_then(|value| i32::try_from(value).ok())
                .unwrap_or(0)
                .max(0);
            let hp = effect
                .script_num(2)
                .and_then(|value| i32::try_from(value).ok())
                .unwrap_or(0)
                .max(0);
            attack = attack.saturating_add(atk);
            health = health.saturating_add(hp);
        }
    }
    (attack, health)
}

#[derive(Clone, Copy)]
struct HookContext<'a> {
    cards: &'a [Card],
    fighter: Fighter,
    entity: Option<&'a bg_state_engine::EntityState>,
    enchantments: &'a [bg_state_engine::EntityState],
    has_aura: bool,
    check_avenge: bool,
    check_rally: bool,
    require_knight_deaths_for_dr: bool,
    has_deathrattle: bool,
}

pub(super) const CUNNING_DR_ENCH: &str = "BG37_321e";
pub(super) const FADING_REFLECTION_ENCH: &str = "BG37_Giant_825e";
pub(super) const FADING_REFLECTION_GOLDEN_ENCH: &str = "BG37_Giant_825_Ge";

/// Resolves the copied Deathrattle card and modeled effect from a `Cunning` (`BG37_321e`) enchantment.
pub(super) fn resolve_cunning_deathrattle<'a>(
    effect: &bg_state_engine::EntityState,
    cards: &'a [Card],
) -> Option<(&'a Card, Option<crate::Deathrattle>)> {
    if effect.card_id.as_deref() != Some(CUNNING_DR_ENCH) {
        return None;
    }
    let dbf = effect
        .script_num(2)
        .and_then(|v| u32::try_from(v).ok())
        .filter(|&v| v > 0)?;
    let copied = cards.iter().find(|c| c.dbf_id == dbf)?;
    let mut probe = crate::Minion {
        deathrattle: crate::rules::deathrattle(&copied.id),
        ..Default::default()
    };
    crate::apply_season_15_card_rules(&copied.id, &mut probe);
    Some((copied, probe.deathrattle))
}

/// Resolves the summoned minion Deathrattle from a `Fading Reflection` (`BG37_Giant_825e` / `_Ge`)
/// enchantment attached to Timewarped Graverobber.
pub(super) fn resolve_fading_reflection_deathrattle<'a>(
    carrier: Option<&bg_state_engine::EntityState>,
    effect: &bg_state_engine::EntityState,
    cards: &'a [Card],
) -> Option<(&'a Card, crate::Deathrattle)> {
    let count = match effect.card_id.as_deref() {
        Some(FADING_REFLECTION_ENCH) => 1_u8,
        Some(FADING_REFLECTION_GOLDEN_ENCH) => 2_u8,
        _ => return None,
    };
    let dbf = carrier
        .and_then(|entity| entity.tag_i64("BACON_EVOLUTION_CARD_ID"))
        .or_else(|| effect.tag_i64("BACON_EVOLUTION_CARD_ID"))
        .or_else(|| effect.script_num(2))
        .and_then(|v| u32::try_from(v).ok())
        .filter(|&v| v > 0)?;
    let copied = cards.iter().find(|c| c.dbf_id == dbf)?;
    let mut probe = crate::Minion {
        golden: copied.normal_dbf_id.is_some()
            || copied.id.ends_with("_G")
            || copied.id.starts_with("TB_BaconUps_"),
        deathrattle: crate::rules::deathrattle(&copied.id),
        ..Default::default()
    };
    crate::apply_season_15_card_rules(&copied.id, &mut probe);
    let changes = crate::season_15::card_changes(&copied.id, probe.golden);
    let attack = changes.attack.or(copied.attack).unwrap_or(1).max(0);
    let health = changes.health.or(copied.health).unwrap_or(1).max(1);
    let tier = changes
        .tier
        .or(copied.tier)
        .filter(|&t| t <= 7)
        .unwrap_or(1);
    let mut keywords = Vec::new();
    for mechanic in &copied.mechanics {
        let kw = match mechanic.as_str() {
            "TAUNT" => Keyword::Taunt,
            "DIVINE_SHIELD" => Keyword::DivineShield,
            "REBORN" => Keyword::Reborn,
            "VENOMOUS" => Keyword::Venomous,
            "POISONOUS" => Keyword::Poisonous,
            "WINDFURY" => Keyword::Windfury,
            "STEALTH" => Keyword::Stealth,
            "RESILIENT" => Keyword::Resilient,
            "CLEAVE" => Keyword::Cleave,
            _ => continue,
        };
        if !keywords.contains(&kw) {
            keywords.push(kw);
        }
    }
    let dr = crate::Deathrattle {
        attack,
        health,
        tier,
        count,
        tribes: copied
            .races
            .iter()
            .filter_map(|race| crate::Tribe::from_catalog(race))
            .collect(),
        keywords,
        summoned_deathrattle: probe.deathrattle.map(Box::new),
        ..crate::Deathrattle::default()
    };
    Some((copied, dr))
}

struct DecodedCardRules {
    deathrattle: Option<crate::Deathrattle>,
    extra_deathrattles: Vec<crate::Deathrattle>,
    deathrattle_extra_triggers: u8,
    avenge: Option<crate::Avenge>,
    rally: Option<crate::RallyEffect>,
    start_of_combat: Option<crate::StartOfCombat>,
    start_of_combat_rule: Option<crate::StartOfCombatRule>,
    extra_start_of_combat_rule: Option<crate::StartOfCombatRule>,
    taunt_while_shielded: bool,
    eternal_knight: Option<crate::EternalKnight>,
    on_reborn: Option<crate::OnRebornEffect>,
    on_summon: Option<crate::OnSummonEffect>,
    on_friendly_attack: Option<crate::OnFriendlyAttackEffect>,
    on_friendly_death: Option<crate::OnFriendlyDeathEffect>,
    on_lose_shield: Option<crate::OnLoseShieldEffect>,
    on_take_damage: Option<crate::OnTakeDamageEffect>,
    on_friendly_kill: Option<crate::OnFriendlyKillEffect>,
    on_ally_stat_gain: Option<crate::OnAllyStatGainEffect>,
    on_friendly_taunt_attacked: Option<crate::OnFriendlyTauntAttackedEffect>,
    on_card_added_to_hand: Option<crate::OnHandAddEffect>,
    on_battlecry_triggered: Option<crate::OnBattlecryEffect>,
    on_tavern_spell_cast: Option<crate::OnTavernSpellEffect>,
    on_self_kill: Option<crate::OnSelfKillEffect>,
    combat_stat_doubler: Option<crate::CombatStatDoubler>,
    tavern_spell_aura: (u16, u16),
    targeted_spell_extra_casts: u8,
    tavern_spell_scaling: Option<(u16, u16)>,
    extra_rally: Option<crate::RallyEffect>,
    deathrattle_scaling: Option<(u16, u16)>,
    deathrattle_warband_scaling: Option<(u16, u16)>,
    other_tribe_attack_aura: Option<(crate::Tribe, u16)>,
    excess_damage_cleave: u8,
    shield_at_6_attack: bool,
    untagged_cleave: bool,
    innate_attack_immunity: bool,
    is_beetle: bool,
    is_whelp: bool,
    is_sky_pirate: bool,
    is_fishbait: bool,
    cannot_be_salvaged: bool,
    has_battlecry: bool,
    is_scrapsmith: bool,
    is_automaton: bool,
    is_volumizer: bool,
    is_buddy: bool,
    is_flighty_scout: bool,
    is_brann: bool,
    battlecry_extra_triggers: u8,
    spell_extra_casts: u8,
    remembered_elements: u8,
    sanlayn_scribe: Option<crate::SanlaynScribe>,
    on_blood_gem_effect: Option<crate::OnBloodGemEffect>,
    battlecry_effect: Option<crate::BattlecryEffect>,
    in_hand_soc: Option<crate::InHandStartOfCombat>,
    on_blood_gem: u8,
    on_demon_damage: u8,
    fish_copies: u8,
}

fn decode_card_rules(
    id: Option<&str>,
    card: Option<&Card>,
    ctx: HookContext<'_>,
) -> DecodedCardRules {
    let knight_deaths = ctx.fighter.eternal_knight_deaths;
    let knight_deaths_or_zero = knight_deaths.unwrap_or_default();
    let undead_bonus = ctx.fighter.undead_attack_bonus.unwrap_or_default();
    let script_num_1 = ctx.entity.and_then(|entity| entity.script_num(1));
    let script_num_2 = ctx.entity.and_then(|entity| entity.script_num(2));
    let deathrattle = id
        .filter(|_| ctx.has_deathrattle)
        .and_then(crate::rules::deathrattle)
        .and_then(|mut effect| {
            if let Some(knight) = &mut effect.summoned_knight {
                knight.previous_deaths = if ctx.require_knight_deaths_for_dr {
                    knight_deaths?
                } else {
                    knight_deaths_or_zero
                };
                knight.undead_attack_bonus = undead_bonus;
            }
            if matches!(id, Some("BG37_Giant_820" | "BG37_Giant_820_G"))
                && let Some(val) = script_num_1.and_then(|v| u16::try_from(v).ok())
                && val > 0
                && let Some(crate::FriendlyDeathrattle::BuffOtherMinions { health, .. }) =
                    &mut effect.friendly_effect
            {
                *health = val;
            }
            Some(effect)
        })
        .filter(|effect| {
            !matches!(
                effect.friendly_effect,
                Some(crate::FriendlyDeathrattle::ImproveBloodGems { .. })
            ) || ctx.fighter.blood_gem.is_some()
        });
    let mut extra_deathrattles: Vec<crate::Deathrattle> = ctx
        .enchantments
        .iter()
        .filter_map(|effect| effect.card_id.as_deref())
        .filter_map(enchantment_deathrattle_with_trinket_drs)
        .collect();
    for effect in ctx.enchantments {
        if let Some((_, Some(mut dr))) = resolve_cunning_deathrattle(effect, ctx.cards) {
            if let Some(knight) = &mut dr.summoned_knight {
                knight.previous_deaths = knight_deaths_or_zero;
                knight.undead_attack_bonus = undead_bonus;
            }
            extra_deathrattles.push(dr);
        } else if let Some((_, dr)) =
            resolve_fading_reflection_deathrattle(ctx.entity, effect, ctx.cards)
        {
            extra_deathrattles.push(dr);
        }
    }
    let eternal_knight = id
        .filter(|_| ctx.has_aura)
        .and_then(|id| crate::rules::eternal_knight(id, knight_deaths_or_zero, undead_bonus));
    let deathrattle_extra_triggers = id
        .filter(|_| ctx.has_aura)
        .map_or(0, crate::rules::extra_deathrattles);
    let taunt_while_shielded = ctx.has_aura && id.is_some_and(crate::rules::shield_dependent_taunt);
    let avenge = id.filter(|_| ctx.check_avenge).and_then(|id| {
        crate::rules::avenge(id).or_else(|| {
            if ctx.require_knight_deaths_for_dr {
                knight_deaths
                    .and_then(|deaths| crate::rules::eternal_tycoon(id, deaths, undead_bonus))
            } else {
                Some(knight_deaths_or_zero)
                    .and_then(|deaths| crate::rules::eternal_tycoon(id, deaths, undead_bonus))
            }
        })
    });
    let mut deathrattle_scaling: Option<(u16, u16)> =
        id.and_then(crate::rules::deathrattle_scaling);
    for effect in ctx.enchantments {
        if let Some((a, h)) = effect
            .card_id
            .as_deref()
            .and_then(crate::rules::deathrattle_scaling)
        {
            let entry = deathrattle_scaling.get_or_insert((0, 0));
            entry.0 = entry.0.saturating_add(a);
            entry.1 = entry.1.saturating_add(h);
        }
    }
    let sanlayn_deaths = ctx.fighter.sanlayn_scribe_deaths.unwrap_or_default();
    let sanlayn_scribe = id
        .filter(|_| ctx.has_aura)
        .and_then(|id| crate::rules::sanlayn_scribe(id, sanlayn_deaths));
    let mut remembered_elements = 0_u8;
    let mut ench_combat_stat_doubler = None;
    let mut ench_tavern_spell_scaling: Option<(u16, u16)> = None;
    let mut ench_tavern_spell_aura = (0_u16, 0_u16);
    let mut extra_rally = None;
    let mut extra_start_of_combat_rule = None;
    for effect in ctx.enchantments {
        match effect.card_id.as_deref() {
            Some("BG22_HERO_001_Buddy_e1") => {
                remembered_elements |= crate::BrukanElement::Earth.bit()
            }
            Some("BG22_HERO_001_Buddy_e2") => {
                remembered_elements |= crate::BrukanElement::Fire.bit()
            }
            Some("BG22_HERO_001_Buddy_e3") => {
                remembered_elements |= crate::BrukanElement::Water.bit()
            }
            Some("BG22_HERO_001_Buddy_e4") => {
                remembered_elements |= crate::BrukanElement::Lightning.bit();
            }
            Some("BG35_341e" | "BG35_341_Ge") => {
                let default_val = if effect.card_id.as_deref() == Some("BG35_341_Ge") {
                    2_u16
                } else {
                    1_u16
                };
                let atk = effect
                    .script_num(1)
                    .and_then(|v| u16::try_from(v).ok())
                    .filter(|&v| v > 0)
                    .unwrap_or(default_val);
                let hp = effect
                    .script_num(2)
                    .and_then(|v| u16::try_from(v).ok())
                    .filter(|&v| v > 0)
                    .unwrap_or(default_val);
                ench_tavern_spell_aura.0 = ench_tavern_spell_aura.0.saturating_add(atk);
                ench_tavern_spell_aura.1 = ench_tavern_spell_aura.1.saturating_add(hp);
            }
            Some(eid) => {
                if let Some(doubler) = crate::rules::combat_stat_doubler(eid) {
                    ench_combat_stat_doubler = Some(doubler);
                }
                if let Some((a, h)) = crate::rules::tavern_spell_scaling(eid) {
                    let entry = ench_tavern_spell_scaling.get_or_insert((0, 0));
                    entry.0 = entry.0.saturating_add(a);
                    entry.1 = entry.1.saturating_add(h);
                }
                if let Some(rally) = crate::rules::enchantment_rally(eid) {
                    extra_rally = Some(rally);
                }
                if let Some(soc_rule) = crate::rules::enchantment_start_of_combat_rule(eid) {
                    extra_start_of_combat_rule = Some(soc_rule);
                }
            }
            _ => {}
        }
    }
    let mut tavern_spell_scaling = id.and_then(crate::rules::tavern_spell_scaling);
    if let Some((a, h)) = ench_tavern_spell_scaling {
        let entry = tavern_spell_scaling.get_or_insert((0, 0));
        entry.0 = entry.0.saturating_add(a);
        entry.1 = entry.1.saturating_add(h);
    }
    let base_tavern_spell_aura = id.map_or((0, 0), crate::rules::tavern_spell_aura);
    let tavern_spell_aura = (
        base_tavern_spell_aura
            .0
            .saturating_add(ench_tavern_spell_aura.0),
        base_tavern_spell_aura
            .1
            .saturating_add(ench_tavern_spell_aura.1),
    );
    DecodedCardRules {
        deathrattle,
        extra_deathrattles,
        deathrattle_extra_triggers,
        avenge,
        rally: id
            .filter(|_| ctx.check_rally)
            .and_then(|id| crate::rules::rally_with_tags(id, script_num_1, script_num_2))
            .filter(|effect| {
                !matches!(
                    effect,
                    crate::RallyEffect::PlayBloodGems { .. }
                        | crate::RallyEffect::ImproveBloodGems { .. }
                ) || ctx.fighter.blood_gem.is_some()
            }),
        start_of_combat: id
            .and_then(|id| crate::rules::start_of_combat(id, script_num_1, script_num_2)),
        start_of_combat_rule: id.and_then(|id| {
            crate::rules::start_of_combat_rule_with_tags(id, script_num_1, script_num_2)
        }),
        extra_start_of_combat_rule,
        taunt_while_shielded,
        eternal_knight,
        on_reborn: id.and_then(crate::rules::on_reborn),
        on_summon: id
            .and_then(|id| crate::rules::on_summon_with_tags(id, script_num_1, script_num_2)),
        on_friendly_attack: id
            .and_then(crate::rules::on_friendly_attack)
            .filter(|effect| {
                !matches!(
                    effect,
                    crate::OnFriendlyAttackEffect::ProdigiousTusker { .. }
                ) || ctx.fighter.blood_gem.is_some()
            }),
        on_friendly_death: id.and_then(crate::rules::on_friendly_death),
        on_lose_shield: id.and_then(crate::rules::on_lose_shield),
        on_take_damage: id.and_then(crate::rules::on_take_damage),
        on_friendly_kill: id.and_then(crate::rules::on_friendly_kill),
        on_ally_stat_gain: id.and_then(crate::rules::on_ally_stat_gain),
        on_friendly_taunt_attacked: id.and_then(crate::rules::on_friendly_taunt_attacked),
        on_card_added_to_hand: id.and_then(crate::rules::on_card_added_to_hand),
        on_battlecry_triggered: id.and_then(crate::rules::on_battlecry_triggered),
        on_tavern_spell_cast: id.and_then(crate::rules::on_tavern_spell_cast),
        on_self_kill: id.and_then(crate::rules::on_self_kill),
        combat_stat_doubler: id
            .and_then(crate::rules::combat_stat_doubler)
            .or(ench_combat_stat_doubler),
        tavern_spell_aura,
        targeted_spell_extra_casts: id.map_or(0, crate::rules::targeted_spell_extra_casts),
        tavern_spell_scaling,
        extra_rally,
        deathrattle_scaling,
        deathrattle_warband_scaling: id.and_then(|id| {
            crate::rules::deathrattle_warband_scaling(id, script_num_1, script_num_2)
        }),
        other_tribe_attack_aura: id
            .filter(|_| ctx.has_aura)
            .and_then(crate::rules::other_tribe_attack_aura),
        excess_damage_cleave: id.map_or(0, crate::rules::excess_damage_cleave),
        shield_at_6_attack: id.is_some_and(crate::rules::shield_at_6_attack),
        untagged_cleave: id.is_some_and(crate::rules::untagged_cleave),
        innate_attack_immunity: id.is_some_and(crate::rules::immune_while_attacking),
        is_beetle: id.is_some_and(crate::rules::is_beetle),
        is_whelp: is_whelp_minion(id, card),
        is_sky_pirate: is_sky_pirate_minion(id, card),
        is_fishbait: is_fishbait_minion(id, card),
        cannot_be_salvaged: cannot_be_salvaged_minion(id),
        has_battlecry: minion_has_battlecry(card, ctx.entity),
        is_scrapsmith: id.is_some_and(crate::rules::is_scrapsmith),
        is_automaton: id.is_some_and(crate::rules::is_automaton),
        is_volumizer: id.is_some_and(crate::rules::is_volumizer),
        is_buddy: id.is_some_and(crate::rules::is_buddy),
        is_flighty_scout: id.is_some_and(crate::rules::is_flighty_scout),
        is_brann: id.is_some_and(crate::rules::is_brann),
        battlecry_extra_triggers: id.map_or(0, crate::rules::battlecry_extra_triggers),
        spell_extra_casts: id.map_or(0, crate::rules::spell_extra_casts),
        remembered_elements,
        sanlayn_scribe,
        on_blood_gem_effect: if ctx.fighter.blood_gem.is_some() {
            id.and_then(crate::rules::on_blood_gem_effect)
        } else {
            None
        },
        battlecry_effect: id.and_then(crate::rules::battlecry_effect),
        in_hand_soc: id.and_then(crate::rules::in_hand_soc),
        on_blood_gem: if ctx.fighter.blood_gem.is_some() {
            id.map_or(0, crate::rules::on_blood_gem)
        } else {
            0
        },
        on_demon_damage: id.map_or(0, crate::rules::on_demon_damage),
        fish_copies: id.map_or(0, crate::rules::fish_copies),
    }
}

fn build_golden_upgrade(golden_card: &Card, fighter: Fighter) -> Minion {
    let rules = decode_card_rules(
        Some(&golden_card.id),
        Some(golden_card),
        HookContext {
            cards: &[],
            fighter,
            entity: None,
            enchantments: &[],
            has_aura: true,
            check_avenge: true,
            check_rally: true,
            require_knight_deaths_for_dr: false,
            has_deathrattle: true,
        },
    );
    let attack = golden_card.attack.unwrap_or(0).max(0);
    let health = golden_card.health.unwrap_or(1).max(1);
    let mut keywords = Vec::new();
    for mechanic in &golden_card.mechanics {
        let kw = match mechanic.as_str() {
            "TAUNT" if !rules.taunt_while_shielded => Keyword::Taunt,
            "DIVINE_SHIELD" => Keyword::DivineShield,
            "REBORN" => Keyword::Reborn,
            "VENOMOUS" => Keyword::Venomous,
            "POISONOUS" => Keyword::Poisonous,
            "WINDFURY" => Keyword::Windfury,
            "STEALTH" => Keyword::Stealth,
            "RESILIENT" => Keyword::Resilient,
            "CLEAVE" => Keyword::Cleave,
            _ => continue,
        };
        if !keywords.contains(&kw) {
            keywords.push(kw);
        }
    }
    if rules.untagged_cleave && !keywords.contains(&Keyword::Cleave) {
        keywords.push(Keyword::Cleave);
    }
    if rules.innate_attack_immunity && !keywords.contains(&Keyword::ImmuneWhileAttacking) {
        keywords.push(Keyword::ImmuneWhileAttacking);
    }
    if crate::rules::triggered_divine_shield(&golden_card.id, attack)
        && !keywords.contains(&Keyword::DivineShield)
    {
        keywords.push(Keyword::DivineShield);
    }
    Minion {
        tribes: golden_card
            .races
            .iter()
            .filter_map(|race| crate::Tribe::from_catalog(race))
            .collect(),
        attack,
        health,
        tier: golden_card.tier.filter(|&t| t <= 7).unwrap_or(1),
        keywords,
        golden: true,
        base_attack: golden_card.attack.filter(|&a| a >= 0),
        base_health: golden_card.health.filter(|&h| h > 0),
        golden_upgrade: None,
        reborn_attack: golden_card.attack.filter(|&a| a >= 0),
        deathrattle: rules.deathrattle,
        extra_deathrattles: rules.extra_deathrattles,
        deathrattle_extra_triggers: rules.deathrattle_extra_triggers,
        avenge: rules.avenge,
        rally: rules.rally,
        start_of_combat: rules.start_of_combat,
        start_of_combat_rule: rules.start_of_combat_rule,
        extra_start_of_combat_rule: rules.extra_start_of_combat_rule,
        taunt_while_shielded: rules.taunt_while_shielded,
        eternal_knight: rules.eternal_knight,
        on_reborn: rules.on_reborn,
        on_summon: rules.on_summon,
        on_friendly_attack: rules.on_friendly_attack,
        on_friendly_death: rules.on_friendly_death,
        on_lose_shield: rules.on_lose_shield,
        on_take_damage: rules.on_take_damage,
        on_friendly_kill: rules.on_friendly_kill,
        on_ally_stat_gain: rules.on_ally_stat_gain,
        on_friendly_taunt_attacked: rules.on_friendly_taunt_attacked,
        on_card_added_to_hand: rules.on_card_added_to_hand,
        on_battlecry_triggered: rules.on_battlecry_triggered,
        on_tavern_spell_cast: rules.on_tavern_spell_cast,
        on_self_kill: rules.on_self_kill,
        combat_stat_doubler: rules.combat_stat_doubler,
        tavern_spell_aura: rules.tavern_spell_aura,
        targeted_spell_extra_casts: rules.targeted_spell_extra_casts,
        tavern_spell_scaling: rules.tavern_spell_scaling,
        extra_rally: rules.extra_rally,
        deathrattle_scaling: rules.deathrattle_scaling,
        deathrattle_warband_scaling: rules.deathrattle_warband_scaling,
        other_tribe_attack_aura: rules.other_tribe_attack_aura,
        excess_damage_cleave: rules.excess_damage_cleave,
        shield_at_6_attack: rules.shield_at_6_attack,
        is_beetle: rules.is_beetle,
        is_whelp: rules.is_whelp,
        is_sky_pirate: rules.is_sky_pirate,
        is_fishbait: rules.is_fishbait,
        cannot_be_salvaged: rules.cannot_be_salvaged,
        has_battlecry: rules.has_battlecry,
        is_scrapsmith: rules.is_scrapsmith,
        is_automaton: rules.is_automaton,
        is_volumizer: rules.is_volumizer,
        is_buddy: rules.is_buddy,
        is_flighty_scout: rules.is_flighty_scout,
        is_brann: rules.is_brann,
        battlecry_extra_triggers: rules.battlecry_extra_triggers,
        spell_extra_casts: rules.spell_extra_casts,
        remembered_elements: rules.remembered_elements,
        sanlayn_scribe: rules.sanlayn_scribe,
        on_blood_gem_effect: rules.on_blood_gem_effect,
        battlecry_effect: rules.battlecry_effect,
        in_hand_soc: rules.in_hand_soc,
        on_blood_gem: rules.on_blood_gem,
        on_demon_damage: rules.on_demon_damage,
        fish_copies: rules.fish_copies,
        ..Minion::default()
    }
}

fn is_innate_keyword(card: Option<&Card>, tag: &str) -> bool {
    tag == "REBORN" || card.is_none_or(|card| card.mechanics.iter().any(|mechanic| mechanic == tag))
}

pub(super) fn entity_to_minion(
    entity: &bg_state_engine::EntityState,
    cards: &[Card],
    fighter: Fighter,
    season_15: bool,
) -> Option<Minion> {
    let card_id = entity.card_id.as_deref()?;
    let card = lookup_card(cards, card_id);
    let is_minion = match entity.card_type.as_deref() {
        Some("MINION") => true,
        Some(_) => false,
        None => card.is_some_and(|c| c.kind == "MINION"),
    };
    if !is_minion {
        return None;
    }
    let attack = entity
        .tag_i64("ATK")
        .and_then(|v| i32::try_from(v).ok())
        .or_else(|| card.and_then(|c| c.attack))
        .unwrap_or(0)
        .max(0);
    let health = entity
        .tag_i64("HEALTH")
        .and_then(|v| i32::try_from(v).ok())
        .or_else(|| card.and_then(|c| c.health))
        .unwrap_or(1)
        .max(1);
    let tier = entity
        .tag_i64("TECH_LEVEL")
        .and_then(|v| u8::try_from(v).ok())
        .or_else(|| card.and_then(|c| c.tier))
        .filter(|&t| t <= 7)
        .unwrap_or(1);
    let golden = is_golden_minion(None, Some(card_id), card, Some(entity));
    let golden_upgrade = (!golden)
        .then_some(card)
        .flatten()
        .and_then(|card| lookup_golden_card(cards, card))
        .map(|golden_card| Box::new(build_golden_upgrade(golden_card, fighter)));
    let rules = decode_card_rules(
        Some(card_id),
        card,
        HookContext {
            cards,
            fighter,
            entity: Some(entity),
            enchantments: &entity.enchantments,
            has_aura: true,
            check_avenge: true,
            check_rally: true,
            require_knight_deaths_for_dr: false,
            has_deathrattle: true,
        },
    );
    let mut keywords = Vec::new();
    let mut temporary_keywords = Vec::new();
    for (tag, kw) in [
        ("TAUNT", Keyword::Taunt),
        ("DIVINE_SHIELD", Keyword::DivineShield),
        ("REBORN", Keyword::Reborn),
        ("VENOMOUS", Keyword::Venomous),
        ("POISONOUS", Keyword::Poisonous),
        ("WINDFURY", Keyword::Windfury),
        ("STEALTH", Keyword::Stealth),
        ("RESILIENT", Keyword::Resilient),
        ("CLEAVE", Keyword::Cleave),
    ] {
        if entity.tag_i64(tag) == Some(1)
            || (kw == Keyword::Resilient
                && (entity.tag_i64("BACON_RESILIENT") == Some(1)
                    || entity.tag_i64("KEYWORD_RESILIENT") == Some(1)
                    || entity.tag_i64("4983") == Some(1)))
        {
            if kw == Keyword::Taunt && rules.taunt_while_shielded {
                continue;
            }
            if is_innate_keyword(card, tag) {
                keywords.push(kw);
            } else {
                temporary_keywords.push(kw);
            }
        }
    }
    if rules.untagged_cleave && !keywords.contains(&Keyword::Cleave) {
        temporary_keywords.retain(|&kw| kw != Keyword::Cleave);
        keywords.push(Keyword::Cleave);
    }
    if rules.innate_attack_immunity && !keywords.contains(&Keyword::ImmuneWhileAttacking) {
        temporary_keywords.retain(|&kw| kw != Keyword::ImmuneWhileAttacking);
        keywords.push(Keyword::ImmuneWhileAttacking);
    }
    if has_card(&entity.enchantments, crate::rules::INVULNERABILITY) > 0
        && !keywords.contains(&Keyword::ImmuneWhileAttacking)
        && !temporary_keywords.contains(&Keyword::ImmuneWhileAttacking)
    {
        temporary_keywords.push(Keyword::ImmuneWhileAttacking);
    }
    if entity
        .enchantments
        .iter()
        .any(|effect| effect.card_id.as_deref() == Some("BG36_MidGameEffect_000t15e"))
    {
        temporary_keywords.push(Keyword::TorethShield);
    }
    let mut minion = Minion {
        tribes: card
            .into_iter()
            .flat_map(|card| &card.races)
            .filter_map(|race| crate::Tribe::from_catalog(race))
            .collect(),
        attack,
        health,
        tier,
        keywords,
        temporary_keywords,
        golden,
        base_attack: card.and_then(|c| c.attack).filter(|&a| a >= 0),
        base_health: card.and_then(|c| c.health).filter(|&h| h > 0),
        golden_upgrade,
        reborn_attack: card.and_then(|c| c.attack).filter(|&a| a >= 0),
        deathrattle: rules.deathrattle,
        extra_deathrattles: rules.extra_deathrattles,
        deathrattle_extra_triggers: rules.deathrattle_extra_triggers,
        avenge: rules.avenge,
        rally: rules.rally,
        start_of_combat: rules.start_of_combat,
        start_of_combat_rule: rules.start_of_combat_rule,
        extra_start_of_combat_rule: rules.extra_start_of_combat_rule,
        taunt_while_shielded: rules.taunt_while_shielded,
        eternal_knight: rules.eternal_knight,
        on_reborn: rules.on_reborn,
        on_summon: rules.on_summon,
        on_friendly_attack: rules.on_friendly_attack,
        on_friendly_death: rules.on_friendly_death,
        on_lose_shield: rules.on_lose_shield,
        on_take_damage: rules.on_take_damage,
        on_friendly_kill: rules.on_friendly_kill,
        on_ally_stat_gain: rules.on_ally_stat_gain,
        on_friendly_taunt_attacked: rules.on_friendly_taunt_attacked,
        on_card_added_to_hand: rules.on_card_added_to_hand,
        on_battlecry_triggered: rules.on_battlecry_triggered,
        on_tavern_spell_cast: rules.on_tavern_spell_cast,
        on_self_kill: rules.on_self_kill,
        combat_stat_doubler: rules.combat_stat_doubler,
        tavern_spell_aura: rules.tavern_spell_aura,
        targeted_spell_extra_casts: rules.targeted_spell_extra_casts,
        tavern_spell_scaling: rules.tavern_spell_scaling,
        extra_rally: rules.extra_rally,
        deathrattle_scaling: rules.deathrattle_scaling,
        deathrattle_warband_scaling: rules.deathrattle_warband_scaling,
        other_tribe_attack_aura: rules.other_tribe_attack_aura,
        excess_damage_cleave: rules.excess_damage_cleave,
        shield_at_6_attack: rules.shield_at_6_attack,
        is_beetle: rules.is_beetle,
        is_whelp: rules.is_whelp,
        is_sky_pirate: rules.is_sky_pirate,
        is_fishbait: rules.is_fishbait,
        cannot_be_salvaged: rules.cannot_be_salvaged,
        has_battlecry: rules.has_battlecry,
        is_scrapsmith: rules.is_scrapsmith,
        is_automaton: rules.is_automaton,
        is_volumizer: rules.is_volumizer,
        is_buddy: rules.is_buddy,
        is_flighty_scout: rules.is_flighty_scout,
        is_brann: rules.is_brann,
        battlecry_extra_triggers: rules.battlecry_extra_triggers,
        spell_extra_casts: rules.spell_extra_casts,
        remembered_elements: rules.remembered_elements,
        sanlayn_scribe: rules.sanlayn_scribe,
        on_blood_gem_effect: rules.on_blood_gem_effect,
        battlecry_effect: rules.battlecry_effect,
        in_hand_soc: rules.in_hand_soc,
        blood_gem_stats_applied: blood_gem_stats_from_enchantments(&entity.enchantments),
        on_blood_gem: rules.on_blood_gem,
        on_demon_damage: rules.on_demon_damage,
        fish_copies: rules.fish_copies,
        ..Minion::default()
    };
    if season_15 {
        let changes = crate::season_15::card_changes(card_id, golden);
        if let Some(attack) = changes.attack
            && entity.tag_i64("ATK").is_none()
        {
            minion.attack = attack;
        }
        if let Some(health) = changes.health
            && entity.tag_i64("HEALTH").is_none()
        {
            minion.health = health;
        }
        crate::apply_season_15_card_rules(card_id, &mut minion);
    }
    Some(minion)
}

pub(super) fn hand_minions(
    side: &bg_state_engine::SideSnapshot,
    cards: &[Card],
    fighter: Fighter,
    season_15: bool,
) -> (Vec<Minion>, bool) {
    let mut has_hidden = false;
    let mut minions = Vec::new();
    for entity in &side.hand {
        if entity.card_id.is_none() {
            has_hidden = true;
            continue;
        }
        if let Some(minion) = entity_to_minion(entity, cards, fighter, season_15) {
            minions.push(minion);
        }
    }
    (minions, has_hidden)
}

pub fn board_minions<'a>(
    board: &'a [bg_state_engine::Minion],
    cards: &'a [Card],
    fighter: Fighter,
) -> Result<Vec<ObservedMinion<'a>>> {
    board_minions_with_carrier(board, cards, fighter, None, None)
}

pub(super) fn board_minions_with_carrier<'a>(
    board: &'a [bg_state_engine::Minion],
    cards: &'a [Card],
    fighter: Fighter,
    phylactery_carrier: Option<u32>,
    snapshot_minions: Option<&[bg_state_engine::EntityState]>,
) -> Result<Vec<ObservedMinion<'a>>> {
    board_minions_with_mode(
        board,
        cards,
        fighter,
        phylactery_carrier,
        snapshot_minions,
        crate::StartMode::FirstAttackSnapshot,
    )
}

pub(super) fn board_minions_with_mode<'a>(
    board: &'a [bg_state_engine::Minion],
    cards: &'a [Card],
    fighter: Fighter,
    phylactery_carrier: Option<u32>,
    snapshot_minions: Option<&[bg_state_engine::EntityState]>,
    start_mode: crate::StartMode,
) -> Result<Vec<ObservedMinion<'a>>> {
    let mut previous = 0;
    board
        .iter()
        .map(|minion| {
            ensure!(
                (1..=7).contains(&minion.position) && minion.position > previous,
                "The recorded board has ambiguous minion positions."
            );
            previous = minion.position;
            let (attack, health) = minion
                .attack
                .zip(minion.health)
                .filter(|&(attack, health)| attack >= 0 && health > 0)
                .context("The recorded board is missing usable minion stats.")?;
            let id = minion.card_id.as_deref();
            let card = id.and_then(|id| lookup_card(cards, id));
            let tier = minion
                .tavern_tier
                .or_else(|| card.and_then(|card| card.tier))
                .filter(|&tier| tier <= 7);
            let snap_entity = snapshot_minions.and_then(|entities| {
                entities
                    .iter()
                    .find(|entity| entity.entity_id == minion.entity_id)
            });
            let initial_damage = snap_entity
                .and_then(|entity| entity.tag_i64("DAMAGE"))
                .and_then(|value| i32::try_from(value).ok())
                .unwrap_or(0)
                .max(0);
            let enchantments = snap_entity
                .map(|entity| entity.enchantments.as_slice())
                .unwrap_or(&minion.enchantments);
            let has_deathrattle = minion.keywords.iter().any(|tag| tag == "DEATHRATTLE");
            let has_aura = minion.keywords.iter().any(|tag| tag == "AURA");
            let check_avenge = minion.keywords.iter().any(|tag| tag == "AVENGE")
                || card.is_some_and(|card| card.mechanics.iter().any(|tag| tag == "AVENGE"));
            let check_rally = minion.keywords.iter().any(|tag| tag == "BACON_RALLY")
                || card.is_some_and(|card| card.mechanics.iter().any(|tag| tag == "BACON_RALLY"));
            let rules = decode_card_rules(
                id,
                card,
                HookContext {
                    cards,
                    fighter,
                    entity: snap_entity,
                    enchantments,
                    has_aura,
                    check_avenge,
                    check_rally,
                    require_knight_deaths_for_dr: true,
                    has_deathrattle,
                },
            );
            let conditional_taunt = rules.taunt_while_shielded
                && minion.keywords.iter().any(|tag| tag == "DIVINE_SHIELD");
            let golden = is_golden_minion(minion.golden, id, card, snap_entity);
            let golden_upgrade = (!golden)
                .then_some(card)
                .flatten()
                .and_then(|card| lookup_golden_card(cards, card))
                .map(|golden_card| Box::new(build_golden_upgrade(golden_card, fighter)));
            let mut unmodeled_effects = Vec::new();
            if let Some(card) = card {
                for mechanic in &card.mechanics {
                    if crate::coverage::is_recruit_mechanic(mechanic) {
                        continue;
                    }
                    // Active keyword tags are handled below. Catalog-only combat mechanics
                    // can be missing from the observed tags, including opening triggers.
                    match mechanic.as_str() {
                        "AVENGE" | "BACON_RALLY" | "AURA"
                            if !(minion.keywords.contains(mechanic)
                                || (mechanic == "AVENGE" && rules.avenge.is_some())
                                || (mechanic == "BACON_RALLY"
                                    && (rules.rally.is_some() || rules.extra_rally.is_some()))
                                || (mechanic == "AURA"
                                    && (rules.on_friendly_death.is_some()
                                        || rules.on_ally_stat_gain.is_some()
                                        || rules.on_battlecry_triggered.is_some()
                                        || rules.deathrattle_scaling.is_some()
                                        || rules.deathrattle_warband_scaling.is_some()
                                        || rules.other_tribe_attack_aura.is_some()
                                        || rules.battlecry_extra_triggers > 0
                                        || rules.spell_extra_casts > 0
                                        || rules.combat_stat_doubler.is_some()
                                        || rules.on_tavern_spell_cast.is_some()
                                        || rules.on_self_kill.is_some()
                                        || rules.tavern_spell_aura != (0, 0)
                                        || rules.targeted_spell_extra_casts > 0
                                        || rules.tavern_spell_scaling.is_some()
                                        || rules.sanlayn_scribe.is_some()
                                        || rules.is_automaton
                                        || rules.start_of_combat_rule.is_some()))) =>
                        {
                            let label = match mechanic.as_str() {
                                "AVENGE" => "Avenge activity unavailable",
                                "BACON_RALLY" => "Rally activity unavailable",
                                _ => "Aura activity unavailable",
                            };
                            unmodeled_effects.push(label.into());
                        }
                        "AVENGE" | "BACON_RALLY" | "AURA" | "DEATHRATTLE" => {}
                        "BACON_MISSION" if rules.shield_at_6_attack => {}
                        "START_OF_COMBAT"
                            if rules.on_lose_shield.is_some()
                                || rules.start_of_combat.is_some()
                                || rules.start_of_combat_rule.is_some()
                                || rules.in_hand_soc.is_some()
                                || matches!(card.id.as_str(), "BG34_Giant_680" | "BG34_Giant_680_G")
                                || (start_mode == crate::StartMode::FirstAttackSnapshot
                                    && (matches!(card.id.as_str(), "BG36_849" | "BG36_849_G")
                                        || crate::relevance::lookup(&card.id).is_some_and(
                                            |entry| !entry.relevance.after_first_attack(),
                                        ))) => {}
                        "START_OF_COMBAT" => unmodeled_effects.push("Opening sequence".into()),
                        // Eternal Knight / San'layn Scribe death counter.
                        "InvisibleDeathrattle"
                            if rules.eternal_knight.is_some() || rules.sanlayn_scribe.is_some() => {
                        }
                        "TRIGGER_VISUAL"
                            if crate::rules::trigger_after_combat_only(&card.id)
                                || rules.innate_attack_immunity
                                || rules.shield_at_6_attack
                                || rules.on_reborn.is_some()
                                || rules.on_summon.is_some()
                                || rules.on_friendly_attack.is_some()
                                || rules.excess_damage_cleave > 0
                                || rules.on_blood_gem > 0
                                || rules.on_blood_gem_effect.is_some()
                                || rules.on_demon_damage > 0
                                || rules.on_lose_shield.is_some()
                                || rules.on_take_damage.is_some()
                                || rules.on_friendly_kill.is_some()
                                || rules.on_ally_stat_gain.is_some()
                                || rules.deathrattle_warband_scaling.is_some()
                                || rules.on_friendly_death.is_some()
                                || rules.on_friendly_taunt_attacked.is_some()
                                || rules.on_card_added_to_hand.is_some()
                                || rules.on_tavern_spell_cast.is_some()
                                || rules.on_self_kill.is_some()
                                || rules.combat_stat_doubler.is_some()
                                || rules.tavern_spell_aura != (0, 0)
                                || rules.targeted_spell_extra_casts > 0
                                || rules.tavern_spell_scaling.is_some()
                                || rules.extra_rally.is_some()
                                || rules.on_battlecry_triggered.is_some()
                                || rules.battlecry_extra_triggers > 0
                                || rules.spell_extra_casts > 0
                                || rules.start_of_combat.is_some()
                                || rules.start_of_combat_rule.is_some()
                                || crate::rules::has_start_of_combat(&card.id)
                                || (start_mode == crate::StartMode::FirstAttackSnapshot
                                    && matches!(
                                        card.id.as_str(),
                                        "BG36_849" | "BG36_849_G" | "BG26_963" | "BG26_963_G"
                                    ))
                                || rules.fish_copies > 0
                                || rules
                                    .deathrattle
                                    .as_ref()
                                    .and_then(|dr| dr.friendly_effect)
                                    .is_some_and(|e| {
                                        matches!(
                                            e,
                                            crate::FriendlyDeathrattle::ReplayRememberedElements { .. }
                                                | crate::FriendlyDeathrattle::ShowyCyclist { .. }
                                        )
                                    }) => {}
                        "TRIGGER_VISUAL" => unmodeled_effects.push("Triggered card effect".into()),
                        _ if crate::coverage::mechanic_status(card, mechanic)
                            == crate::coverage::Status::Unsupported =>
                        {
                            unmodeled_effects.push(mechanic.clone());
                        }
                        _ => {}
                    }
                }
            }
            let mut keywords = Vec::new();
            let mut temporary_keywords = Vec::new();
            for tag in &minion.keywords {
                let (kw, innate) = match tag.as_str() {
                    "TAUNT" if conditional_taunt => continue,
                    "TAUNT" => (Keyword::Taunt, is_innate_keyword(card, "TAUNT")),
                    "DIVINE_SHIELD" => (
                        Keyword::DivineShield,
                        is_innate_keyword(card, "DIVINE_SHIELD"),
                    ),
                    "REBORN" => (Keyword::Reborn, true),
                    "VENOMOUS" => (Keyword::Venomous, is_innate_keyword(card, "VENOMOUS")),
                    "POISONOUS" => (Keyword::Poisonous, is_innate_keyword(card, "POISONOUS")),
                    "WINDFURY" => (Keyword::Windfury, is_innate_keyword(card, "WINDFURY")),
                    "STEALTH" => (Keyword::Stealth, is_innate_keyword(card, "STEALTH")),
                    "RESILIENT" => (
                        Keyword::Resilient,
                        is_innate_keyword(card, "RESILIENT")
                            || is_innate_keyword(card, "KEYWORD_RESILIENT"),
                    ),
                    "CLEAVE" => (Keyword::Cleave, is_innate_keyword(card, "CLEAVE")),
                    "DEATHRATTLE"
                        if rules.deathrattle.is_some()
                            || (!rules.extra_deathrattles.is_empty()
                                && card.is_none_or(|card| {
                                    !card.mechanics.iter().any(|tag| tag == "DEATHRATTLE")
                                })) =>
                    {
                        continue;
                    }
                    "DEATHRATTLE"
                        if phylactery_carrier == Some(minion.entity_id)
                            && card.is_some_and(|card| {
                                !card.mechanics.iter().any(|tag| tag == "DEATHRATTLE")
                            }) =>
                    {
                        continue;
                    }
                    "AURA"
                        if rules.deathrattle_extra_triggers > 0
                            || rules.taunt_while_shielded
                            || rules.eternal_knight.is_some()
                            || rules.on_friendly_death.is_some()
                            || rules.on_ally_stat_gain.is_some()
                            || rules.on_battlecry_triggered.is_some()
                            || rules.deathrattle_scaling.is_some()
                            || rules.deathrattle_warband_scaling.is_some()
                            || rules.other_tribe_attack_aura.is_some()
                            || rules.battlecry_extra_triggers > 0
                            || rules.spell_extra_casts > 0
                            || rules.combat_stat_doubler.is_some()
                            || rules.on_tavern_spell_cast.is_some()
                            || rules.on_self_kill.is_some()
                            || rules.tavern_spell_aura != (0, 0)
                            || rules.targeted_spell_extra_casts > 0
                            || rules.tavern_spell_scaling.is_some()
                            || rules.sanlayn_scribe.is_some()
                            || rules.is_automaton
                            || rules.start_of_combat_rule.is_some() =>
                    {
                        continue;
                    }
                    "AVENGE" if rules.avenge.is_some() => continue,
                    "BACON_RALLY" if rules.rally.is_some() || rules.extra_rally.is_some() => {
                        continue;
                    }
                    _ => {
                        let label = match tag.as_str() {
                            "BACON_RALLY" => "Rally",
                            "AVENGE" => "Avenge",
                            "AURA" => "Aura",
                            "DEATHRATTLE" => "Deathrattle",
                            _ => tag,
                        };
                        unmodeled_effects.push(label.into());
                        continue;
                    }
                };
                if innate {
                    if !keywords.contains(&kw) {
                        keywords.push(kw);
                    }
                } else if !temporary_keywords.contains(&kw) {
                    temporary_keywords.push(kw);
                }
            }
            if rules.untagged_cleave && !keywords.contains(&Keyword::Cleave) {
                temporary_keywords.retain(|&kw| kw != Keyword::Cleave);
                keywords.push(Keyword::Cleave);
            }
            if rules.innate_attack_immunity && !keywords.contains(&Keyword::ImmuneWhileAttacking) {
                temporary_keywords.retain(|&kw| kw != Keyword::ImmuneWhileAttacking);
                keywords.push(Keyword::ImmuneWhileAttacking);
            }
            if has_card(enchantments, crate::rules::INVULNERABILITY) > 0
                && !keywords.contains(&Keyword::ImmuneWhileAttacking)
                && !temporary_keywords.contains(&Keyword::ImmuneWhileAttacking)
            {
                temporary_keywords.push(Keyword::ImmuneWhileAttacking);
            }
            if id.is_some_and(|id| crate::rules::triggered_divine_shield(id, attack))
                && !keywords.contains(&Keyword::DivineShield)
            {
                temporary_keywords.retain(|&kw| kw != Keyword::DivineShield);
                keywords.push(Keyword::DivineShield);
            }
            if enchantments
                .iter()
                .any(|effect| effect.card_id.as_deref() == Some("BG36_MidGameEffect_000t15e"))
            {
                temporary_keywords.push(Keyword::TorethShield);
            }
            if let Some(card) = card
                && !rules.untagged_cleave
                && !rules.innate_attack_immunity
                && rules.start_of_combat.is_none()
                && rules.start_of_combat_rule.is_none()
                && rules.combat_stat_doubler.is_none()
                && rules.on_tavern_spell_cast.is_none()
                && rules.on_self_kill.is_none()
                && rules.tavern_spell_aura == (0, 0)
                && rules.targeted_spell_extra_casts == 0
                && rules.tavern_spell_scaling.is_none()
                && !card
                    .mechanics
                    .iter()
                    .any(|mechanic| !crate::coverage::is_recruit_mechanic(mechanic))
                && let Some(entry) = crate::relevance::lookup(&card.id)
                && (entry.relevance.after_first_attack()
                    || (start_mode == crate::StartMode::PreCombat
                        && entry.relevance == crate::relevance::Relevance::StartOfCombat))
            {
                unmodeled_effects.push(format!("Untagged combat text: {}", entry.reason));
            }
            // In first-attack replay mode, recruit-only or resolved Start of Combat effects
            // already occurred before the board was captured, so tagged mechanics change nothing.
            if let Some(entry) = id.and_then(crate::relevance::lookup)
                && (entry.relevance == crate::relevance::Relevance::NoCombatEffect
                    || (start_mode == crate::StartMode::FirstAttackSnapshot
                        && !entry.relevance.after_first_attack()))
            {
                unmodeled_effects.clear();
            }
            let reborn_attack = card
                .and_then(|card| card.attack)
                .filter(|&attack| attack >= 0);
            if reborn_attack.is_none()
                && (minion.keywords.iter().any(|tag| tag == "REBORN")
                    || rules
                        .avenge
                        .is_some_and(|avenge| avenge.effect.grants_reborn()))
            {
                unmodeled_effects.push("Reborn base Attack unavailable".into());
            }
            if rules.sanlayn_scribe.is_some() && fighter.sanlayn_scribe_deaths.is_none() {
                unmodeled_effects.push("San'layn Scribe death counter unavailable".into());
            }
            unmodeled_effects.sort_unstable();
            unmodeled_effects.dedup();
            Ok(ObservedMinion {
                card_id: id,
                script_num_1: snap_entity.and_then(|entity| entity.script_num(1)),
                script_num_2: snap_entity.and_then(|entity| entity.script_num(2)),
                name: card
                    .map(|card| card.name.as_str())
                    .or(id)
                    .unwrap_or("Unknown card"),
                stats: Minion {
                    tribes: card
                        .into_iter()
                        .flat_map(|card| &card.races)
                        .filter_map(|race| crate::Tribe::from_catalog(race))
                        .collect(),
                    attack,
                    health,
                    tier: tier.unwrap_or_default(),
                    keywords,
                    temporary_keywords,
                    golden,
                    base_attack: card.and_then(|c| c.attack).filter(|&a| a >= 0),
                    base_health: card.and_then(|c| c.health).filter(|&h| h > 0),
                    golden_upgrade,
                    reborn_attack,
                    deathrattle: rules.deathrattle.or_else(|| {
                        let has_logged_dr = rules.extra_deathrattles.is_empty()
                            && minion.keywords.iter().any(|tag| tag == "DEATHRATTLE")
                            && id.is_none_or(|cid| crate::rules::deathrattle(cid).is_none())
                            && !matches!(
                                id,
                                Some("BGFYM_009" | "BGFYM_009_G" | "BGFYM_011" | "BGFYM_011_G")
                            );
                        has_logged_dr.then(|| crate::Deathrattle {
                            count: 0,
                            friendly_effect: Some(crate::FriendlyDeathrattle::NoOp),
                            ..crate::Deathrattle::default()
                        })
                    }),
                    extra_deathrattles: rules.extra_deathrattles,
                    deathrattle_extra_triggers: rules.deathrattle_extra_triggers,
                    avenge: rules.avenge,
                    rally: rules.rally,
                    start_of_combat: rules.start_of_combat,
                    start_of_combat_rule: rules.start_of_combat_rule,
        extra_start_of_combat_rule: rules.extra_start_of_combat_rule,
                    taunt_while_shielded: rules.taunt_while_shielded,
                    eternal_knight: rules.eternal_knight,
                    on_reborn: rules.on_reborn,
                    on_summon: rules.on_summon,
                    on_friendly_attack: rules.on_friendly_attack,
                    on_friendly_death: rules.on_friendly_death,
                    on_lose_shield: rules.on_lose_shield,
                    on_take_damage: rules.on_take_damage,
                    on_friendly_kill: rules.on_friendly_kill,
                    on_ally_stat_gain: rules.on_ally_stat_gain,
                    on_friendly_taunt_attacked: rules.on_friendly_taunt_attacked,
                    on_card_added_to_hand: rules.on_card_added_to_hand,
                    on_battlecry_triggered: rules.on_battlecry_triggered,
                    on_tavern_spell_cast: rules.on_tavern_spell_cast,
                    on_self_kill: rules.on_self_kill,
                    combat_stat_doubler: rules.combat_stat_doubler,
                    tavern_spell_aura: rules.tavern_spell_aura,
                    targeted_spell_extra_casts: rules.targeted_spell_extra_casts,
                    tavern_spell_scaling: rules.tavern_spell_scaling,
                    extra_rally: rules.extra_rally,
                    deathrattle_scaling: rules.deathrattle_scaling,
                    deathrattle_warband_scaling: rules.deathrattle_warband_scaling,
                    other_tribe_attack_aura: rules.other_tribe_attack_aura,
                    excess_damage_cleave: rules.excess_damage_cleave,
                    shield_at_6_attack: rules.shield_at_6_attack,
                    is_beetle: rules.is_beetle,
                    is_whelp: rules.is_whelp,
                    is_sky_pirate: rules.is_sky_pirate,
                    is_fishbait: rules.is_fishbait,
                    cannot_be_salvaged: rules.cannot_be_salvaged,
                    has_battlecry: rules.has_battlecry,
                    is_scrapsmith: rules.is_scrapsmith,
                    is_automaton: rules.is_automaton,
                    is_volumizer: rules.is_volumizer,
                    is_buddy: rules.is_buddy,
                    is_flighty_scout: rules.is_flighty_scout,
                    is_brann: rules.is_brann,
                    battlecry_extra_triggers: rules.battlecry_extra_triggers,
                    spell_extra_casts: rules.spell_extra_casts,
                    remembered_elements: rules.remembered_elements,
                    sanlayn_scribe: rules.sanlayn_scribe,
                    on_blood_gem_effect: rules.on_blood_gem_effect,
                    battlecry_effect: rules.battlecry_effect,
                    in_hand_soc: rules.in_hand_soc,
                    blood_gem_stats_applied: blood_gem_stats_from_enchantments(enchantments),
                    initial_damage,
                    on_blood_gem: rules.on_blood_gem,
                    on_demon_damage: rules.on_demon_damage,
                    fish_copies: rules.fish_copies,
                    ..Minion::default()
                },
                tier,
                card_known: card.is_some(),
                unmodeled_effects,
            })
        })
        .collect()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum EffectSource {
    Minion,
    MinionEnchantment,
    Hero,
    HeroPower,
    Trinket,
    Quest,
    Anomaly,
    Secret,
    PlayerEffect,
    LobbyEffect,
    Other,
    MissingSnapshot,
}

impl EffectSource {
    pub fn label(self) -> &'static str {
        match self {
            Self::Minion => "Minion",
            Self::MinionEnchantment => "Enchantment",
            Self::Hero => "Hero",
            Self::HeroPower => "Hero Power",
            Self::Trinket => "Trinket",
            Self::Quest => "Quest",
            Self::Anomaly => "Anomaly",
            Self::Secret => "Secret",
            Self::PlayerEffect => "Player effect",
            Self::LobbyEffect => "Lobby effect",
            Self::Other => "Active effect",
            Self::MissingSnapshot => "Snapshot",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct UnsupportedEffect {
    pub side: Option<CombatSide>,
    pub source: EffectSource,
    pub card_id: Option<String>,
    pub name: String,
    /// Minion that carries an enchantment, when the effect sits on one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub carrier: Option<String>,
    pub detail: String,
    pub count: u32,
}

impl UnsupportedEffect {
    fn same_effect(&self, other: &Self) -> bool {
        self.side == other.side
            && self.source == other.source
            && self.card_id == other.card_id
            && self.name == other.name
            && self.carrier == other.carrier
            && self.detail == other.detail
    }

    pub fn describe(&self) -> String {
        let side = match self.side {
            Some(CombatSide::Friendly) => "You · ",
            Some(CombatSide::Opposing) => "Opponent · ",
            None => "",
        };
        let carrier = self
            .carrier
            .as_deref()
            .map_or_else(String::new, |carrier| format!(" on {carrier}"));
        let count = if self.count > 1 {
            format!(" ×{}", self.count)
        } else {
            String::new()
        };
        format!(
            "{side}{} · {}{carrier}{count}: {}",
            self.source.label(),
            self.name,
            self.detail
        )
    }
}

pub(super) fn push_unsupported(list: &mut Vec<UnsupportedEffect>, effect: UnsupportedEffect) {
    if let Some(existing) = list
        .iter_mut()
        .find(|existing| existing.same_effect(&effect))
    {
        existing.count += effect.count;
    } else {
        list.push(effect);
    }
}

fn is_generic_relevance_detail(effect: &UnsupportedEffect) -> bool {
    effect
        .card_id
        .as_deref()
        .and_then(crate::relevance::lookup)
        .is_some_and(|entry| effect.detail == entry.reason)
}

pub(super) fn dedup_unsupported_effects(list: &mut Vec<UnsupportedEffect>) {
    let mut deduped: Vec<UnsupportedEffect> = Vec::with_capacity(list.len());
    for effect in list.drain(..) {
        if let Some(existing) = deduped.iter_mut().find(|existing| {
            existing.side == effect.side
                && existing.source == effect.source
                && existing.card_id == effect.card_id
                && existing.carrier == effect.carrier
                && (effect.card_id.is_some() || existing.name == effect.name)
        }) {
            if existing.detail == effect.detail {
                existing.count = existing.count.saturating_add(effect.count);
            } else {
                existing.count = existing.count.max(effect.count);
                let existing_generic = is_generic_relevance_detail(existing);
                let new_generic = is_generic_relevance_detail(&effect);
                if (existing_generic && !new_generic)
                    || (existing_generic == new_generic
                        && effect.detail.len() >= existing.detail.len())
                {
                    existing.detail = effect.detail;
                }
                if existing.card_id.as_deref() == Some(existing.name.as_str())
                    && effect.card_id.as_deref() != Some(effect.name.as_str())
                {
                    existing.name = effect.name;
                }
            }
        } else {
            deduped.push(effect);
        }
    }
    *list = deduped;
}

/// Classifies one logged non-minion entity. Unknown cards count as unsupported.
#[cfg_attr(not(test), allow(dead_code))]
pub(super) fn classify_entity(
    list: &mut Vec<UnsupportedEffect>,
    side: Option<CombatSide>,
    source: EffectSource,
    entity: &bg_state_engine::EntityState,
    carrier: Option<&str>,
) {
    classify_entity_for_mode(
        list,
        side,
        source,
        entity,
        carrier,
        crate::StartMode::FirstAttackSnapshot,
    );
}

pub(super) fn classify_entity_for_mode(
    list: &mut Vec<UnsupportedEffect>,
    side: Option<CombatSide>,
    source: EffectSource,
    entity: &bg_state_engine::EntityState,
    carrier: Option<&str>,
    start_mode: crate::StartMode,
) {
    let Some(card_id) = entity.card_id.as_deref() else {
        push_unsupported(
            list,
            UnsupportedEffect {
                side,
                source,
                card_id: None,
                name: format!("Entity {}", entity.entity_id),
                carrier: carrier.map(str::to_owned),
                detail: "Active entity has no logged card ID".into(),
                count: 1,
            },
        );
        return;
    };
    if crate::relevance::implemented(card_id)
        || matches!(card_id, "BG30_MagicItem_411e" | "BG30_MagicItem_917e")
    {
        return;
    }
    let (name, detail) = match crate::relevance::lookup(card_id) {
        Some(entry) if entry.relevance == crate::relevance::Relevance::NoCombatEffect => return,
        Some(entry)
            if start_mode == crate::StartMode::FirstAttackSnapshot
                && !entry.relevance.after_first_attack() =>
        {
            return;
        }
        Some(entry) if card_id == rules::hero_powers::FRAGRANT_PHYLACTERY => (
            entry.name.to_owned(),
            "Requires one logged Impending Sacrifice carrier with usable stats".to_owned(),
        ),
        Some(entry) => (entry.name.to_owned(), entry.reason.to_owned()),
        None => (
            card_id.to_owned(),
            "Unknown card, effect not classified".to_owned(),
        ),
    };
    push_unsupported(
        list,
        UnsupportedEffect {
            side,
            source,
            card_id: Some(card_id.to_owned()),
            name,
            carrier: carrier.map(str::to_owned),
            detail,
            count: 1,
        },
    );
}

/// Lists everything in the logged combat that the simulator leaves out.
pub fn unsupported_effects(
    combat: &Combat,
    coverage_warnings: &[CoverageWarning],
) -> Vec<UnsupportedEffect> {
    unsupported_effects_for_snapshot(
        combat.snapshot.as_deref(),
        coverage_warnings,
        crate::StartMode::FirstAttackSnapshot,
    )
}

pub(super) fn unsupported_effects_for_snapshot(
    snapshot: Option<&bg_state_engine::CombatSnapshot>,
    coverage_warnings: &[CoverageWarning],
    start_mode: crate::StartMode,
) -> Vec<UnsupportedEffect> {
    let mut list = Vec::new();
    for warning in coverage_warnings {
        let side = Some(warning.side);
        if warning.catalog_entry_missing {
            push_unsupported(
                &mut list,
                UnsupportedEffect {
                    side,
                    source: EffectSource::Minion,
                    card_id: warning.card_id.clone(),
                    name: warning.minion.clone(),
                    carrier: None,
                    detail: "Card catalog entry missing".into(),
                    count: 1,
                },
            );
        }
        for effect in &warning.unmodeled_effects {
            push_unsupported(
                &mut list,
                UnsupportedEffect {
                    side,
                    source: EffectSource::Minion,
                    card_id: warning.card_id.clone(),
                    name: warning.minion.clone(),
                    carrier: None,
                    detail: effect.clone(),
                    count: 1,
                },
            );
        }
    }
    let Some(snapshot) = snapshot else {
        list.push(UnsupportedEffect {
            side: None,
            source: EffectSource::MissingSnapshot,
            card_id: None,
            name: "Combat snapshot".into(),
            carrier: None,
            detail: "Not recorded for this fight; hero powers, trinkets, quests and enchantments were not checked".into(),
            count: 1,
        });
        return list;
    };
    for effect in snapshot_unsupported_effects_for_mode(snapshot, start_mode) {
        push_unsupported(&mut list, effect);
    }
    list
}

fn side_script_targets(state: &bg_state_engine::SideSnapshot) -> Vec<u32> {
    let mut targets = Vec::new();
    for entity in state
        .player
        .iter()
        .chain(state.hero.iter())
        .chain(&state.hero_powers)
        .chain(&state.trinkets)
        .chain(&state.quests)
        .chain(&state.minions)
        .chain(&state.hand)
        .chain(&state.other)
    {
        for id in [entity.script_entity(1), entity.script_entity(2)]
            .into_iter()
            .flatten()
        {
            targets.push(id);
        }
        for enchantment in &entity.enchantments {
            for id in [enchantment.script_entity(1), enchantment.script_entity(2)]
                .into_iter()
                .flatten()
            {
                targets.push(id);
            }
        }
    }
    targets
}

pub(super) fn snapshot_unsupported_effects_for_mode(
    snapshot: &bg_state_engine::CombatSnapshot,
    start_mode: crate::StartMode,
) -> Vec<UnsupportedEffect> {
    let mut list = Vec::new();
    for entity in snapshot.anomalies.iter() {
        classify_entity_for_mode(
            &mut list,
            None,
            EffectSource::Anomaly,
            entity,
            None,
            start_mode,
        );
        for enchantment in &entity.enchantments {
            classify_entity_for_mode(
                &mut list,
                None,
                EffectSource::LobbyEffect,
                enchantment,
                None,
                start_mode,
            );
        }
    }
    for entity in &snapshot.unassigned_effects {
        push_unsupported(
            &mut list,
            UnsupportedEffect {
                side: None,
                source: EffectSource::LobbyEffect,
                card_id: entity.card_id.clone(),
                name: entity
                    .card_id
                    .clone()
                    .unwrap_or_else(|| format!("Entity {}", entity.entity_id)),
                carrier: None,
                detail: "Active effect has no attributable controller or carrier".into(),
                count: 1,
            },
        );
    }
    if let Some(game) = &snapshot.game {
        for enchantment in &game.enchantments {
            classify_entity_for_mode(
                &mut list,
                None,
                EffectSource::LobbyEffect,
                enchantment,
                None,
                start_mode,
            );
        }
    }
    for (side, state) in [
        (CombatSide::Friendly, &snapshot.friendly),
        (CombatSide::Opposing, &snapshot.opposing),
    ] {
        let side = Some(side);
        let script_targets = side_script_targets(state);
        for hero in state.hero.iter() {
            classify_entity_for_mode(&mut list, side, EffectSource::Hero, hero, None, start_mode);
            for enchantment in &hero.enchantments {
                classify_entity_for_mode(
                    &mut list,
                    side,
                    EffectSource::PlayerEffect,
                    enchantment,
                    None,
                    start_mode,
                );
            }
        }
        for player in state.player.iter() {
            for enchantment in &player.enchantments {
                classify_entity_for_mode(
                    &mut list,
                    side,
                    EffectSource::PlayerEffect,
                    enchantment,
                    None,
                    start_mode,
                );
            }
        }
        for (source, entities) in [
            (EffectSource::HeroPower, &state.hero_powers),
            (EffectSource::Trinket, &state.trinkets),
            (EffectSource::Quest, &state.quests),
            (EffectSource::Other, &state.other),
        ] {
            for entity in entities {
                if source == EffectSource::Other
                    && ((script_targets.contains(&entity.entity_id)
                        && (entity
                            .zone
                            .as_deref()
                            .is_some_and(|zone| !matches!(zone, "PLAY" | "SECRET"))
                            || entity.card_type.as_deref() == Some("MINION")))
                        || (entity
                            .zone
                            .as_deref()
                            .is_some_and(|zone| !matches!(zone, "PLAY" | "SECRET"))
                            && state.hero_powers.iter().any(|power| {
                                power.card_id.as_deref() == Some(super::LOCK_AND_LOAD)
                                    && power.entity_id != 0
                                    && entity.tag_i64("CREATOR") == Some(i64::from(power.entity_id))
                            })))
                {
                    // Stored script targets preserved in `side.other` (e.g. Lock and Load,
                    // Rapid Reanimation) are not independent active side effects.
                    continue;
                }
                let source = if entity.zone.as_deref() == Some("SECRET") {
                    EffectSource::Secret
                } else {
                    source
                };
                if entity.card_id.as_deref() == Some(SECRET_DEITY) {
                    if let Err(reason) = secret_deity(state) {
                        push_unsupported(
                            &mut list,
                            UnsupportedEffect {
                                side,
                                source,
                                card_id: Some(SECRET_DEITY.into()),
                                name: "Secret Deity".into(),
                                carrier: None,
                                detail: reason.into(),
                                count: 1,
                            },
                        );
                    }
                    continue;
                }
                classify_entity_for_mode(&mut list, side, source, entity, None, start_mode);
                for enchantment in &entity.enchantments {
                    classify_entity_for_mode(
                        &mut list,
                        side,
                        source,
                        enchantment,
                        None,
                        start_mode,
                    );
                }
            }
        }
        for minion in &state.minions {
            let carrier = minion
                .card_id
                .as_deref()
                .and_then(crate::relevance::lookup)
                .map_or_else(
                    || {
                        minion
                            .card_id
                            .clone()
                            .unwrap_or_else(|| "Unknown minion".into())
                    },
                    |entry| entry.name.to_owned(),
                );
            for enchantment in &minion.enchantments {
                classify_entity_for_mode(
                    &mut list,
                    side,
                    EffectSource::MinionEnchantment,
                    enchantment,
                    Some(&carrier),
                    start_mode,
                );
            }
        }
    }
    list
}

pub(super) fn opening_only_effects(
    combat: &Combat,
    cards: &[Card],
    after_effects: &[UnsupportedEffect],
) -> Vec<UnsupportedEffect> {
    let Some(before) = combat
        .start
        .as_ref()
        .and_then(|start| start.snapshot.as_ref())
    else {
        return Vec::new();
    };
    let Some(after) = combat.snapshot.as_ref() else {
        return Vec::new();
    };
    if before.friendly.seat != after.friendly.seat || before.opposing.seat != after.opposing.seat {
        return Vec::new();
    }
    let mut opening =
        snapshot_unsupported_effects_for_mode(before, crate::StartMode::FirstAttackSnapshot);
    for (side, previous, current) in [
        (CombatSide::Friendly, &before.friendly, &after.friendly),
        (CombatSide::Opposing, &before.opposing, &after.opposing),
    ] {
        for minion in &previous.minions {
            if !current
                .minions
                .iter()
                .any(|unit| unit.entity_id == minion.entity_id && unit.card_id == minion.card_id)
            {
                let supported_minion = minion.card_id.as_deref().is_some_and(|id| {
                    lookup_card(cards, id).is_some_and(|card| {
                        crate::support::status(id, "MINION", &card.mechanics)
                            .0
                            .simulated()
                    })
                });
                if !supported_minion {
                    classify_entity_for_mode(
                        &mut opening,
                        Some(side),
                        EffectSource::Minion,
                        minion,
                        None,
                        crate::StartMode::FirstAttackSnapshot,
                    );
                }
            }
        }
    }
    opening.retain_mut(|effect| {
        if let Some(current) = after_effects
            .iter()
            .find(|current| effect.same_effect(current))
        {
            effect.count = effect.count.saturating_sub(current.count);
        }
        if effect.count == 0 {
            return false;
        }
        effect.detail = format!("Before the first logged attack: {}", effect.detail);
        true
    });
    opening
}

#[derive(Debug, Serialize)]
pub struct CoverageWarning {
    pub side: CombatSide,
    pub minion: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub card_id: Option<String>,
    pub catalog_entry_missing: bool,
    pub unmodeled_effects: Vec<String>,
}
